//! The core's photo metadata filter (D-0186), which replaced the NSH camera's (`jpeg_strip`,
//! removed with `apps/camera` in M6): it never panics; anything that isn't a JPEG or a PNG goes
//! as it was; and what it returns is stable, so a second pass finds nothing more to take out.
#![no_main]
use libfuzzer_sys::fuzz_target;
use songbird_app_core::metadata::strip;

fuzz_target!(|data: &[u8]| {
    let out = strip(data);
    let image = data.starts_with(&[0xFF, 0xD8]) || data.starts_with(b"\x89PNG\r\n\x1a\n");
    if !image {
        assert_eq!(out, data);
    }
    assert_eq!(strip(&out), out, "a second pass changed what the first returned");
});
