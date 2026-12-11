//! Check that photo metadata stripping is idempotent and preserves non-JPEG and non-PNG inputs.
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
