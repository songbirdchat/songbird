//! Blocking local MP4/MOV editing. Only fixed private filenames enter FFmpeg.
//! Call from a background worker, never from GPUI's foreground executor.

use std::{
    env, fs,
    io::Read,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use serde_json::Value;
use songbird_session::MAX_FILE;
use std::sync::Arc;
use tempfile::TempDir;

const CHAT_LIMIT: u64 = 100 << 20;
const STORY_LIMIT: u64 = 16 << 20;
const MAX_MS: u32 = 2 * 60 * 60 * 1000;
const MAX_PIXELS: u64 = 16_777_216;
const BAD_VIDEO: &str = "Choose a playable MP4 or MOV video up to 100 MB.";
const BAD_RANGE: &str = "Choose a valid part of the video.";
const TOO_BIG: &str = "This clip is too large. Try a shorter selection.";
const IO_ERROR: &str = "Couldn't prepare the video. Check available disk space.";
const TOOLS: &str =
    "Songbird’s video tools are unavailable. Reinstall the desktop app to restore them.";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Crop {
    Original,
    Square,
    Portrait,
    Wide,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Filter {
    None,
    Pop,
    Mono,
    Cool,
    Chrome,
    Film,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Edit {
    pub start_ms: u32,
    pub end_ms: u32,
    pub turns: u8,
    pub crop: Crop,
    pub filter: Filter,
    pub muted: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Info {
    pub duration_ms: u32,
    pub has_audio: bool,
    pub width: u32,
    pub height: u32,
}

pub(crate) fn load_video(path: &std::path::Path) -> Option<Arc<Vec<u8>>> {
    if !path.metadata().ok()?.is_file() {
        return None;
    }
    let source = std::fs::File::open(path).ok()?;
    let meta = source.metadata().ok()?;
    let len = usize::try_from(meta.len()).ok()?;
    if !meta.is_file() || !(1..=MAX_FILE).contains(&len) {
        return None;
    }
    let mut data = Vec::with_capacity(len);
    source
        .take((MAX_FILE + 1) as u64)
        .read_to_end(&mut data)
        .ok()?;
    (data.len() == len).then(|| Arc::new(data))
}

fn local_tool(path: &Path) -> bool {
    if !path.is_absolute() {
        return false;
    }
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        if !matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
            || !path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        {
            return false;
        }
    }
    path.is_file()
}

mod tools;
use tools::tool;

fn process(path: &Path, dir: &Path) -> Command {
    let mut cmd = Command::new(path);
    // Do not inherit FFREPORT, external library paths or a user-controlled PATH.
    cmd.current_dir(dir)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        if let Some(root) = env::var_os("SystemRoot") {
            cmd.env("SystemRoot", root);
        }
    }
    cmd
}

fn command(name: &str, dir: &Path) -> Result<Command, String> {
    let mut cmd = process(tool(name)?, dir);
    cmd.args(["-hide_banner", "-v", "error", "-max_alloc", "67108864"]);
    if name == "ffmpeg" {
        cmd.args(["-nostdin", "-xerror", "-filter_threads", "2"]);
    }
    Ok(cmd)
}

fn scratch() -> Result<TempDir, String> {
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    builder
        .prefix("songbird-video-")
        .tempdir()
        .map_err(|_| IO_ERROR.into())
}

/// No pipe can block the waiter. On any failure kill and reap before the
/// scratch directory is dropped (also necessary on Windows).
fn run(cmd: &mut Command, timeout: Duration, output: Option<(&Path, u64)>) -> Result<(), String> {
    let mut child = cmd.spawn().map_err(|_| TOOLS)?;
    let start = Instant::now();
    let error = loop {
        if start.elapsed() >= timeout {
            break "Video processing timed out. Try a shorter clip.";
        }
        if let Some((path, limit)) = output
            && path.metadata().is_ok_and(|m| m.len() > limit)
        {
            break TOO_BIG;
        }
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(_)) => {
                return Err(
                    "Couldn’t process this video. Try an H.264 or HEVC clip with AAC sound.".into(),
                );
            }
            Ok(None) => thread::sleep(Duration::from_millis(10)),
            Err(_) => break IO_ERROR,
        }
    };
    let _ = child.kill();
    let _ = child.wait();
    Err(error.into())
}

fn read(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let file = fs::File::open(path).map_err(|_| BAD_VIDEO)?;
    let len = file.metadata().map_err(|_| IO_ERROR)?.len();
    if len == 0 {
        return Err(BAD_VIDEO.into());
    }
    if len > limit {
        return Err(TOO_BIG.into());
    }
    let mut bytes = Vec::with_capacity(len as usize);
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| IO_ERROR)?;
    if bytes.len() as u64 != len {
        return Err(IO_ERROR.into());
    }
    Ok(bytes)
}

fn input<'a>(cmd: &'a mut Command, name: &str) -> &'a mut Command {
    cmd.args([
        "-protocol_whitelist",
        "file",
        "-f",
        "mov",
        "-enable_drefs",
        "0",
        "-use_absolute_path",
        "0",
        "-max_streams",
        "16",
        "-probesize",
        "8388608",
        "-analyzeduration",
        "5000000",
        "-threads",
        "2",
        "-max_pixels",
    ])
    .arg(MAX_PIXELS.to_string())
    .args(["-i", name])
}

fn parse_info(json: &[u8]) -> Result<Info, String> {
    let obj: Value = serde_json::from_slice(json).map_err(|_| BAD_VIDEO)?;
    let streams = obj["streams"].as_array().ok_or(BAD_VIDEO)?;
    let video = streams
        .iter()
        .find(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"] != 1)
        .ok_or(BAD_VIDEO)?;
    let dimension = |name: &str| {
        video[name]
            .as_u64()
            .filter(|n| (2..=8192).contains(n))
            .ok_or(BAD_VIDEO)
    };
    let (mut width, mut height) = (dimension("width")?, dimension("height")?);
    if width * height > MAX_PIXELS {
        return Err(BAD_VIDEO.into());
    }
    let rotation = video["side_data_list"]
        .as_array()
        .and_then(|list| list.iter().find_map(|s| s["rotation"].as_i64()))
        .unwrap_or(0);
    match rotation.rem_euclid(360) {
        90 | 270 => std::mem::swap(&mut width, &mut height),
        0 | 180 => {}
        _ => return Err(BAD_VIDEO.into()),
    }
    let duration_ms = video["duration"]
        .as_str()
        .or_else(|| obj["format"]["duration"].as_str())
        .and_then(|v| v.parse::<f64>().ok())
        .map(|s| (s * 1000.).round())
        .filter(|ms| (1.0..=f64::from(MAX_MS)).contains(ms))
        .ok_or(BAD_VIDEO)?;
    Ok(Info {
        duration_ms: duration_ms as u32,
        width: width as u32,
        height: height as u32,
        has_audio: streams.iter().any(|s| s["codec_type"] == "audio"),
    })
}

fn inspect(dir: &Path, name: &str) -> Result<Info, String> {
    let path = dir.join("probe.json");
    let mut probe = command("ffprobe", dir)?;
    probe.args(["-of","json","-show_entries",
        "stream=codec_type,width,height,duration:stream_disposition=attached_pic:stream_side_data=rotation:format=duration"])
        .stdout(fs::File::create(&path).map_err(|_|IO_ERROR)?);
    input(&mut probe, name);
    run(&mut probe, Duration::from_secs(8), Some((&path, 65536)))?;
    drop(probe);
    parse_info(&read(&path, 65536)?)
}

/// One private source and probe per open editor, including playback. Workers
/// get separate output directories and never rewrite the source while seeking.
pub(crate) struct Source {
    dir: TempDir,
    pub info: Info,
}

impl Source {
    fn job(&self) -> Result<(TempDir, Info), String> {
        let dir = tempfile::tempdir_in(self.dir.path()).map_err(|_| IO_ERROR)?;
        Ok((dir, self.info))
    }
}

pub(crate) fn open(bytes: &[u8]) -> Result<Source, String> {
    // Only ISO BMFF/QuickTime files, never a URL, concat list, HLS or other playlist.
    if bytes.len() as u64 > CHAT_LIMIT
        || !matches!(
            bytes.get(4..8),
            Some(b"ftyp" | b"moov" | b"mdat" | b"wide" | b"free")
        )
    {
        return Err(BAD_VIDEO.into());
    }
    tool("ffmpeg")?;
    let dir = scratch()?;
    fs::write(dir.path().join("input.mov"), bytes).map_err(|_| IO_ERROR)?;
    let info = inspect(dir.path(), "input.mov")?;
    Ok(Source { dir, info })
}

impl Edit {
    fn validate(&self, duration: u32, story: bool) -> Result<u32, String> {
        if self.start_ms >= self.end_ms || self.end_ms > duration || self.turns > 3 {
            return Err(BAD_RANGE.into());
        }
        let length = self.end_ms - self.start_ms;
        if story && length > 60000 {
            return Err("Trim your story to 60 seconds or less.".into());
        }
        Ok(length)
    }

    /// FFmpeg first applies the phone's display matrix, then the user's
    /// clockwise turns. Crop in that space and round to even H.264 dimensions.
    fn filters(&self, info: Info, max: u32) -> Result<String, String> {
        let mut steps = Vec::new();
        let (mut w, mut h) = (info.width, info.height);
        if !self.turns.is_multiple_of(2) {
            std::mem::swap(&mut w, &mut h);
        }
        match self.turns {
            1 => steps.push("transpose=clock".to_string()),
            2 => steps.push("hflip,vflip".to_string()),
            3 => steps.push("transpose=cclock".to_string()),
            _ => {}
        }
        let (x, y) = match self.crop {
            Crop::Original => (w, h),
            Crop::Portrait => (9, 16),
            Crop::Wide => (16, 9),
            Crop::Square => (1, 1),
        };
        let (cw, ch) = (w.min(h * x / y) & !1, h.min(w * y / x) & !1);
        let divisor = cw.max(ch).max(max);
        let (ow, oh) = ((cw * max / divisor) & !1, (ch * max / divisor) & !1);
        if ow < 2 || oh < 2 {
            return Err(BAD_VIDEO.into());
        }
        steps.push(format!("crop={cw}:{ch},scale={ow}:{oh},setsar=1"));
        match self.filter {
            Filter::None => {}
            Filter::Pop => steps.push("eq=contrast=1.12:saturation=1.24".into()),
            Filter::Mono => steps.push("hue=s=0".into()),
            Filter::Cool => steps.push("colorbalance=rs=-0.08:bs=0.1:bm=0.06".into()),
            Filter::Chrome => {
                steps.push("eq=contrast=1.24:saturation=1.36:brightness=-0.03".into())
            }
            Filter::Film => steps.push(
                "eq=contrast=0.87:brightness=0.04:saturation=0.8,colorbalance=rm=0.06:bm=-0.06"
                    .into(),
            ),
        }
        Ok(steps.join(","))
    }
}

fn encode(dir: &Path, begin: u32, length: u32) -> Result<Command, String> {
    let mut cmd = command("ffmpeg", dir)?;
    cmd.args(["-ss", &format!("{begin}ms"), "-t", &format!("{length}ms")]);
    input(&mut cmd, "../input.mov").args([
        "-map",
        "0:V:0",
        "-sn",
        "-dn",
        "-map_metadata",
        "-1",
        "-map_metadata:s",
        "-1",
        "-map_chapters",
        "-1",
        "-threads:v",
        "2",
    ]);
    Ok(cmd)
}

pub(crate) fn export(source: &Source, edit: &Edit, story: bool) -> Result<Vec<u8>, String> {
    let (dir, info) = source.job()?;
    let length = edit.validate(info.duration_ms, story)?;
    let limit = if story { STORY_LIMIT } else { CHAT_LIMIT };
    let audio = info.has_audio && !edit.muted;
    let mut cmd = encode(dir.path(), edit.start_ms, length)?;
    if audio {
        cmd.args([
            "-map", "0:a:0", "-c:a", "aac", "-ac", "2", "-b:a", "128k", "-ar", "48000",
        ]);
    } else {
        cmd.arg("-an");
    }
    // Reserve room for audio, rate-control bursts and MP4 tables. Refuse an
    // incomplete encode even when FFmpeg returns success after reaching -fs.
    let rate = (limit * 7 * 1000 / u64::from(length))
        .saturating_sub(if audio { 128000 } else { 0 })
        .clamp(128000, 8000000);
    cmd.args([
        "-vf",
        &edit.filters(info, if story { 1280 } else { 1920 })?,
        "-c:v",
        "libx264",
        "-preset",
        "veryfast",
        "-crf",
        "21",
        "-pix_fmt",
        "yuv420p",
        "-fpsmax",
        "30",
        "-maxrate",
        &rate.to_string(),
        "-bufsize",
        &rate.to_string(),
        "-metadata:s:v:0",
        "rotate=0",
        "-write_tmcd",
        "0",
        "-a53cc",
        "0",
        "-movflags",
        "+faststart",
        "-fs",
        &(limit + 1).to_string(),
        "-t",
        &format!("{length}ms"),
        "-f",
        "mp4",
        "out.mp4",
    ]);
    let path = dir.path().join("out.mp4");
    run(
        &mut cmd,
        Duration::from_secs(if story { 120 } else { 300 }),
        Some((&path, limit)),
    )?;
    let output = inspect(dir.path(), "out.mp4")?;
    if output.duration_ms.abs_diff(length) > 100
        || output.has_audio != audio
        || (story && output.duration_ms > 60000)
    {
        return Err("Couldn't finish the selected video. Try a shorter clip.".into());
    }
    read(&path, limit)
}

fn frames(
    source: &Source,
    edit: &Edit,
    at: u32,
    count: u32,
    rate: Option<String>,
    size: u32,
) -> Result<Vec<Vec<u8>>, String> {
    let (dir, info) = source.job()?;
    edit.validate(info.duration_ms, false)?;
    let start = at.clamp(edit.start_ms, edit.end_ms - 1);
    let mut cmd = encode(dir.path(), start, edit.end_ms - start)?;
    let mut filters = edit.filters(info, size)?;
    if let Some(rate) = rate {
        filters = format!("fps={rate}:start_time=0:round=up,{filters}");
    }
    cmd.args([
        "-an",
        "-vf",
        &filters,
        "-frames:v",
        &count.to_string(),
        "-c:v",
        "mjpeg",
        "-q:v",
        "3",
        "-f",
        "image2",
        "frame%02d.jpg",
    ]);
    run(&mut cmd, Duration::from_secs(25), None)?;
    let mut result = Vec::new();
    for i in 1..=count {
        let path = dir.path().join(format!("frame{i:02}.jpg"));
        if !path.is_file() {
            break;
        }
        result.push(read(&path, if count == 1 { 4 << 20 } else { 512 << 10 })?);
    }
    if result.is_empty() {
        return Err(BAD_VIDEO.into());
    }
    Ok(result)
}

pub(crate) fn preview(source: &Source, edit: &Edit, at_ms: u32) -> Result<Vec<u8>, String> {
    let at = at_ms
        .min(edit.end_ms.saturating_sub(100))
        .max(edit.start_ms);
    frames(source, edit, at, 1, None, 1024)?
        .pop()
        .ok_or_else(|| BAD_VIDEO.into())
}

pub(crate) fn filmstrip(source: &Source, edit: &Edit) -> Result<Vec<Vec<u8>>, String> {
    let length = edit
        .end_ms
        .checked_sub(edit.start_ms)
        .filter(|n| *n > 0)
        .ok_or(BAD_RANGE)?;
    // A long timeline needs six keyframe seeks, not a full decode. Use one
    // input copy and one decoder at a time even for high-resolution clips.
    if length > 12_000 {
        let (dir, info) = source.job()?;
        edit.validate(info.duration_ms, false)?;
        let filters = edit.filters(info, 240)?;
        let start = Instant::now();
        return (0..6)
            .map(|i| {
                let at = edit.start_ms + length * (2 * i + 1) / 12;
                let name = format!("thumb{i}.jpg");
                let mut cmd = encode(dir.path(), at, edit.end_ms - at)?;
                cmd.args([
                    "-an",
                    "-vf",
                    &filters,
                    "-frames:v",
                    "1",
                    "-c:v",
                    "mjpeg",
                    "-q:v",
                    "3",
                    "-f",
                    "image2",
                    "-update",
                    "1",
                    &name,
                ]);
                let remaining = Duration::from_secs(25).saturating_sub(start.elapsed());
                run(&mut cmd, remaining, None)?;
                read(&dir.path().join(name), 512 << 10)
            })
            .collect();
    }
    let mut strip = frames(
        source,
        edit,
        edit.start_ms,
        6,
        Some(format!("6000/{length}")),
        240,
    )?;
    while strip.len() < 6 {
        let last = strip.last().ok_or(BAD_VIDEO)?.clone();
        strip.push(last);
    }
    Ok(strip)
}

pub(crate) fn preview_strip(
    source: &Source,
    edit: &Edit,
    start_ms: u32,
    fps: u32,
    count: u32,
) -> Result<Vec<Vec<u8>>, String> {
    if !(1..=12).contains(&fps) || !(1..=48).contains(&count) || start_ms >= edit.end_ms {
        return Err(BAD_RANGE.into());
    }
    frames(source, edit, start_ms, count, Some(fps.to_string()), 384)
}

#[cfg(test)]
#[path = "video/tests.rs"]
mod tests;
