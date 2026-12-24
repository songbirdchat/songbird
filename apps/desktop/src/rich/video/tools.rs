//! Pick a complete installed toolchain once, off the UI thread, before processing user data.
use super::{TOOLS, env, fs, local_tool, process, read, run, scratch};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

#[cfg(windows)]
const SYSTEM: &[&str] = &[
    r"C:\Program Files\FFmpeg\bin",
    r"C:\Program Files\ffmpeg\full_build\bin",
];
#[cfg(target_os = "macos")]
const SYSTEM: &[&str] = &["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin"];
#[cfg(not(any(windows, target_os = "macos")))]
const SYSTEM: &[&str] = &["/usr/bin", "/usr/local/bin"];

struct Pair {
    encoder: PathBuf,
    probe: PathBuf,
}

fn select(
    roots: &[&str],
    bundled: Option<&Path>,
    compatible: impl Fn(&Pair) -> bool,
) -> Option<Pair> {
    roots
        .iter()
        .find_map(|root| {
            let path = |name| {
                let file = Path::new(root).join(format!("{name}{}", env::consts::EXE_SUFFIX));
                local_tool(&file).then_some(file)
            };
            let pair = Pair {
                encoder: path("ffmpeg")?,
                probe: path("ffprobe")?,
            };
            compatible(&pair).then_some(pair)
        })
        .or_else(|| {
            let dir = bundled?;
            Some(Pair {
                encoder: bundled_tool(dir, "ffmpeg")?,
                probe: bundled_tool(dir, "ffprobe")?,
            })
        })
}

fn compatible(pair: &Pair) -> bool {
    let Ok(dir) = scratch() else { return false };
    let start = Instant::now();
    let output = dir.path().join("capabilities");
    let list = |path: &Path, flag: &str| -> Option<String> {
        let mut cmd = process(path, dir.path());
        cmd.args(["-hide_banner", "-v", "error", flag])
            .stdout(fs::File::create(&output).ok()?);
        let budget = Duration::from_secs(3).checked_sub(start.elapsed())?;
        run(&mut cmd, budget, Some((&output, 262144))).ok()?;
        drop(cmd);
        String::from_utf8(read(&output, 262144).ok()?).ok()
    };
    let version = |path: &Path| -> Option<String> {
        let line = list(path, "-version")?;
        let release = line.split_whitespace().nth(2)?;
        (release.split('.').next()?.parse::<u32>().ok()? >= 6).then(|| release.to_owned())
    };
    let Some(release) = version(&pair.encoder) else {
        return false;
    };
    if version(&pair.probe).as_ref() != Some(&release) {
        return false;
    }
    let has = |flag, required: &[&str]| {
        list(&pair.encoder, flag).is_some_and(|text| {
            required.iter().all(|item| {
                text.lines().any(|line| {
                    line.split_whitespace()
                        .nth(1)
                        .is_some_and(|names| names.split(',').any(|name| name == *item))
                })
            })
        })
    };
    has("-encoders", &["libx264", "aac", "mjpeg"])
        && has("-decoders", &["h264", "hevc", "aac"])
        && has("-muxers", &["mp4", "image2"])
        && has(
            "-filters",
            &[
                "crop",
                "scale",
                "setsar",
                "transpose",
                "hflip",
                "vflip",
                "eq",
                "hue",
                "colorbalance",
                "fps",
                "aresample",
                "format",
            ],
        )
}

fn resolve() -> Option<Pair> {
    #[cfg(any(test, feature = "dev-shots"))]
    if env::var_os("SONGBIRD_FFMPEG").is_some() || env::var_os("SONGBIRD_FFPROBE").is_some() {
        let encoder = PathBuf::from(env::var_os("SONGBIRD_FFMPEG")?);
        let probe = PathBuf::from(env::var_os("SONGBIRD_FFPROBE")?);
        return (local_tool(&encoder) && local_tool(&probe)).then_some(Pair { encoder, probe });
    }
    select(SYSTEM, installed_helpers().as_deref(), compatible)
}

pub(super) fn tool(name: &str) -> Result<&'static Path, String> {
    static TOOLS_CACHE: OnceLock<Option<Pair>> = OnceLock::new();
    let pair = TOOLS_CACHE.get_or_init(resolve).as_ref().ok_or(TOOLS)?;
    match name {
        "ffmpeg" => Ok(&pair.encoder),
        "ffprobe" => Ok(&pair.probe),
        _ => Err(TOOLS.into()),
    }
}

/// Resolve the signed app bundle on macOS. Elsewhere the installer owns a
/// fixed, administrator-managed directory. Never derive a command from the
/// location of the running executable, argv, PATH or the working directory.
fn installed_helpers() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        let bundle = objc2_foundation::NSBundle::mainBundle();
        let root = PathBuf::from(bundle.bundlePath().to_string());
        (root.extension()? == "app").then(|| root.join("Contents/Helpers"))
    }
    #[cfg(not(target_os = "macos"))]
    {
        #[cfg(windows)]
        let default = r"C:\Program Files\Songbird";
        #[cfg(not(windows))]
        let default = "/opt/Songbird/lib/songbird";
        let root = PathBuf::from(option_env!("SONGBIRD_INSTALL_HELPERS").unwrap_or(default));
        root.is_absolute().then_some(root)
    }
}

fn bundled_tool(helpers: &Path, name: &str) -> Option<PathBuf> {
    if !helpers.is_absolute() || !matches!(name, "ffmpeg" | "ffprobe") {
        return None;
    }
    let path = helpers.join(format!("{name}{}", env::consts::EXE_SUFFIX));
    if !local_tool(&path) || !fs::symlink_metadata(&path).ok()?.is_file() {
        return None;
    }
    Some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_complete_compatible_system_pair_takes_priority() {
        let system = scratch().unwrap();
        let fallback = scratch().unwrap();
        let roots = &[system.path().to_str().unwrap()];
        let file = |dir: &Path, name: &str| dir.join(format!("{name}{}", env::consts::EXE_SUFFIX));
        let folder = Some(fallback.path());
        let installed = file(system.path(), "ffmpeg");
        let bundled = file(fallback.path(), "ffmpeg");
        assert!(select(roots, folder, |_| true).is_none());
        for path in [&installed, &bundled, &file(fallback.path(), "ffprobe")] {
            fs::write(path, b"marker").unwrap();
        }
        assert_eq!(select(roots, folder, |_| true).unwrap().encoder, bundled);
        fs::write(file(system.path(), "ffprobe"), b"marker").unwrap();
        assert_eq!(select(roots, folder, |_| false).unwrap().encoder, bundled);
        let chosen = select(roots, folder, |_| true).unwrap();
        assert_eq!(chosen.encoder, installed);
        assert_eq!(chosen.probe, file(system.path(), "ffprobe"));
        assert!(select(roots, None, |_| false).is_none());
    }
    #[test]
    fn helper_lookup_requires_an_installed_regular_file() {
        let dir = scratch().unwrap();
        let helpers = dir.path();
        assert!(bundled_tool(helpers, "ffprobe").is_none());
        let expected = helpers.join(format!("ffprobe{}", env::consts::EXE_SUFFIX));
        fs::write(&expected, b"synthetic location marker").unwrap();
        assert_eq!(bundled_tool(helpers, "ffprobe").as_ref(), Some(&expected));
        assert!(bundled_tool(Path::new("."), "ffprobe").is_none());
        assert!(bundled_tool(helpers, "./ffprobe").is_none());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&expected, helpers.join("ffmpeg")).unwrap();
            assert!(bundled_tool(helpers, "ffmpeg").is_none());
        }
    }
}
