use super::*;

fn probe(bytes: &[u8]) -> Result<Info, String> {
    open(bytes).map(|input| input.info)
}

fn edit() -> Edit {
    Edit {
        start_ms: 0,
        end_ms: 2_000,
        turns: 0,
        crop: Crop::Original,
        filter: Filter::None,
        muted: false,
    }
}

#[test]
fn rejects_playlists_bad_metadata_and_unbounded_work() {
    assert!(probe(b"#EXTM3U\n#EXTINF:4,\nhttps://invalid.invalid/track").is_err());
    assert!(probe(b"not a movie").is_err());
    assert!(probe(b"\0\0\0\x18ftypisomfake").is_err());
    for bad in [
        r#"{"streams":[{"codec_type":"video","width":8192,"height":8192,"duration":"1"}]}"#,
        r#"{"streams":[{"codec_type":"video","width":0,"height":200,"duration":"1"}]}"#,
        r#"{"streams":[{"codec_type":"video","width":10,"height":10,"duration":"NaN"}]}"#,
        r#"{"streams":[{"codec_type":"video","width":10,"height":10,"duration":"999999"}]}"#,
        r#"{"streams":[{"codec_type":"video","width":10,"height":10,"duration":"5","disposition":{"attached_pic":1}}]}"#,
    ] {
        assert!(parse_info(bad.as_bytes()).is_err());
    }
    assert!(edit().validate(1_000, false).is_err());
    assert!(
        Edit {
            start_ms: 2_000,
            ..edit()
        }
        .validate(2_000, false)
        .is_err()
    );
    assert!(
        Edit {
            end_ms: 60_001,
            ..edit()
        }
        .validate(61_000, true)
        .is_err()
    );

    assert!(!local_tool(Path::new("ffmpeg")));
}

fn available() -> bool {
    if tool("ffmpeg").is_ok() && tool("ffprobe").is_ok() {
        return true;
    }
    assert!(std::env::var_os("SONGBIRD_REQUIRE_VIDEO_TOOLS").is_none());
    eprintln!("Skipped: desktop video tools are not installed.");
    false
}

// Full FFmpeg can generate a test source and inspect raw PCM. The shipped
// helper intentionally lacks those muxers and synthetic inputs. Production
// operations in these tests always use the selected application helpers.
fn fixture_command(dir: &Path) -> Command {
    if let Some(path) = std::env::var_os("SONGBIRD_FIXTURE_FFMPEG") {
        assert!(local_tool(Path::new(&path)));
        let mut cmd = Command::new(path);
        cmd.current_dir(dir)
            .env_clear()
            .args(["-nostdin", "-v", "error"]);
        return cmd;
    }
    command("ffmpeg", dir).unwrap()
}

fn fixture() -> Vec<u8> {
    let dir = scratch().unwrap();
    let mut make = fixture_command(dir.path());
    make.args([
        "-f",
        "lavfi",
        "-i",
        "color=c=red:s=320x180:d=2:r=30,drawbox=color=blue:t=fill:enable='gte(t,1)'",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:duration=2",
        "-metadata",
        "title=redacted-title",
        "-metadata",
        "location=+49.0000+012.0000/",
        "-metadata:s:v:0",
        "handler_name=private-handler",
        "-c:v",
        "libx264",
        "-c:a",
        "aac",
        "fixture.mp4",
    ]);
    run(&mut make, Duration::from_secs(20), None).unwrap();
    let bytes = fs::read(dir.path().join("fixture.mp4")).unwrap();
    assert!(bytes.windows(14).any(|s| s == b"redacted-title"));
    bytes
}

#[test]
fn real_export_honours_trim_crop_audio_and_removes_location() {
    if !available() {
        return;
    }
    let bytes = fixture();
    let input_video = open(&bytes).unwrap();
    let info = input_video.info;
    assert_eq!(
        (info.width, info.height, info.duration_ms, info.has_audio),
        (320, 180, 2000, true)
    );
    let cut = Edit {
        start_ms: 1_100,
        end_ms: 1_900,
        crop: Crop::Square,
        ..edit()
    };
    let encoded = export(&input_video, &cut, true).unwrap();
    let info = probe(&encoded).unwrap();
    assert_eq!((info.width, info.height, info.has_audio), (180, 180, true));
    assert!(info.duration_ms.abs_diff(800) <= 35);
    // GPS may be stored in a binary MP4 box, so inspect tags instead of scanning bytes.
    let tags = |input_bytes: &[u8]| {
        let dir = scratch().unwrap();
        fs::write(dir.path().join("input.mp4"), input_bytes).unwrap();
        let mut probe = command("ffprobe", dir.path()).unwrap();
        let path = dir.path().join("tags.json");
        probe
            .args(["-of", "json", "-show_entries", "format_tags:stream_tags"])
            .stdout(fs::File::create(&path).unwrap());
        input(&mut probe, "input.mp4");
        run(&mut probe, Duration::from_secs(8), Some((&path, 65536))).unwrap();
        drop(probe);
        String::from_utf8(read(&path, 65536).unwrap()).unwrap()
    };
    let before = tags(&bytes);
    let after = tags(&encoded);
    for marker in ["redacted-title", "private-handler", "location"] {
        assert!(before.contains(marker), "missing fixture marker {marker}");
        assert!(!after.contains(marker), "export retained {marker}");
    }
    // A surviving audio track must decode to more than silence.
    let dir = scratch().unwrap();
    fs::write(dir.path().join("encoded.mp4"), &encoded).unwrap();
    let mut decode = fixture_command(dir.path());
    input(&mut decode, "encoded.mp4").args([
        "-vn",
        "-ac",
        "1",
        "-ar",
        "8000",
        "-f",
        "s16le",
        "signal.pcm",
    ]);
    run(&mut decode, Duration::from_secs(8), None).unwrap();
    let signal = read(&dir.path().join("signal.pcm"), 20_000).unwrap();
    assert!(
        signal
            .as_chunks::<2>()
            .0
            .iter()
            .filter(|pair| i16::from_le_bytes(**pair).unsigned_abs() > 1000)
            .count()
            > 2000
    );
    let blue = preview(
        &open(&encoded).unwrap(),
        &Edit {
            end_ms: info.duration_ms,
            ..edit()
        },
        0,
    )
    .unwrap();
    let pixel = image::load_from_memory(&blue)
        .unwrap()
        .to_rgb8()
        .get_pixel(80, 80)
        .0;
    assert!(pixel[2] > 200 && pixel[0] < 30);
    let muted = export(
        &input_video,
        &Edit {
            muted: true,
            turns: 1,
            crop: Crop::Portrait,
            ..edit()
        },
        false,
    )
    .unwrap();
    let info = probe(&muted).unwrap();
    assert_eq!((info.width, info.height, info.has_audio), (180, 320, false));
}

#[test]
fn rotated_phone_video_and_previews_use_the_same_geometry() {
    if !available() {
        return;
    }
    let mut bytes = fixture();
    // Give the first track the quarter-turn display matrix used by phone recordings.
    let tkhd = bytes.windows(4).position(|s| s == b"tkhd").unwrap();
    assert_eq!(bytes[tkhd + 4], 0);
    for (n, value) in [0_i32, 65536, 0, -65536, 0, 0, 0, 0, 1 << 30]
        .iter()
        .enumerate()
    {
        let at = tkhd + 44 + 4 * n;
        bytes[at..at + 4].copy_from_slice(&value.to_be_bytes());
    }
    let input_video = open(&bytes).unwrap();
    let info = input_video.info;
    assert_eq!((info.width, info.height), (180, 320));
    let encoded = export(&input_video, &edit(), false).unwrap();
    let upright = probe(&encoded).unwrap();
    assert_eq!((upright.width, upright.height), (180, 320));
    for filter in [
        Filter::None,
        Filter::Pop,
        Filter::Mono,
        Filter::Cool,
        Filter::Chrome,
        Filter::Film,
    ] {
        let jpg = preview(
            &input_video,
            &Edit {
                turns: 1,
                crop: Crop::Wide,
                filter,
                ..edit()
            },
            1200,
        )
        .unwrap();
        let image = image::load_from_memory(&jpg).unwrap();
        assert_eq!((image.width(), image.height()), (320, 180));
    }
    let strip = filmstrip(&input_video, &edit()).unwrap();
    assert_eq!(strip.len(), 6);
    assert_ne!(strip.first(), strip.last());
    assert_eq!(
        preview_strip(&input_video, &edit(), 0, 8, 12)
            .unwrap()
            .len(),
        12
    );
}

#[test]
fn timeout_reaps_the_child_and_drops_private_files() {
    if !available() {
        return;
    }
    let dir = scratch().unwrap();
    let path = dir.path().to_owned();
    let mut process = command("ffmpeg", &path).unwrap();
    process.args(["-f", "lavfi", "-i", "color=s=64x64", "-f", "null", "-"]);
    assert!(run(&mut process, Duration::ZERO, None).is_err());
    drop(dir);
    assert!(!path.exists());
}

#[test]
fn long_source_uses_six_seeks_and_story_honours_the_exact_boundary() {
    if !available() {
        return;
    }
    let dir = scratch().unwrap();
    let mut make = fixture_command(dir.path());
    make.args([
        "-f",
        "lavfi",
        "-i",
        "testsrc2=s=160x90:r=15:d=61",
        "-c:v",
        "libx264",
        "input.mp4",
    ]);
    run(&mut make, Duration::from_secs(30), None).unwrap();
    let source = read(&dir.path().join("input.mp4"), CHAT_LIMIT).unwrap();
    let full = Edit {
        end_ms: 61_000,
        ..edit()
    };
    let source = open(&source).unwrap();
    assert!(preview_strip(&source, &edit(), 0, 0, 1).is_err());
    assert!(preview_strip(&source, &edit(), 0, 8, u32::MAX).is_err());
    let strip = filmstrip(&source, &full).unwrap();
    assert_eq!(strip.len(), 6);
    assert_ne!(strip.first(), strip.last());
    assert!(export(&source, &full, true).is_err());
    let story = export(
        &source,
        &Edit {
            start_ms: 1000,
            ..full
        },
        true,
    )
    .unwrap();
    assert!(story.len() as u64 <= STORY_LIMIT);
    let info = probe(&story).unwrap();
    assert_eq!(info.duration_ms, 60000);
    assert!(!info.has_audio);
}

#[test]
fn read_limits_reject_oversized_temporary_output() {
    let dir = scratch().unwrap();
    let path = dir.path().join("frame.jpg");
    fs::write(&path, [0; 17]).unwrap();
    assert_eq!(read(&path, 16).unwrap_err(), TOO_BIG);
    assert_eq!(read(&path, 17).unwrap().len(), 17);
}
