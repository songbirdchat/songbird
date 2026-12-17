//! Smart select on macOS: Vision's foreground instance masks (macOS 14+). Each subject comes
//! back as a mask of its own, so a click keeps or drops one. Runs off the main thread; the
//! picture never leaves the computer.

use objc2::AnyThread as _;
use objc2::rc::Retained;
use objc2_core_video::{
    CVPixelBuffer, CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow,
    CVPixelBufferGetHeight, CVPixelBufferGetPixelFormatType, CVPixelBufferGetWidth,
    CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress,
    kCVPixelFormatType_OneComponent32Float,
};
use objc2_foundation::{NSArray, NSData, NSDictionary, NSIndexSet};
use objc2_vision::{
    VNGenerateForegroundInstanceMaskRequest, VNImageRequestHandler, VNInstanceMaskObservation,
    VNRequest,
};

/// Foundation's NSNotFound (NSIntegerMax).
const NOT_FOUND: usize = isize::MAX.unsigned_abs();
/// The most subjects kept apart.
const MOST: usize = 12;

/// Each subject of the picture `png` (`width × height`) as a mask of that size, 0 to 255; empty
/// when Vision found none, `None` when it can't run (before macOS 14).
pub fn subjects(png: &[u8], width: u32, height: u32) -> Option<Vec<Vec<u8>>> {
    let data = NSData::with_bytes(png);
    let options = NSDictionary::new();
    let handler = VNImageRequestHandler::initWithData_options(
        VNImageRequestHandler::alloc(),
        &data,
        &options,
    );
    // SAFETY: a plain request with no handler, made and used on this thread.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let request = unsafe { VNGenerateForegroundInstanceMaskRequest::new() };
    let as_request: Retained<VNRequest> =
        Retained::into_super(Retained::into_super(Retained::clone(&request)));
    let requests = NSArray::from_retained_slice(&[as_request]);
    handler.performRequests_error(&requests).ok()?;
    // SAFETY: read after the request ran, on the same thread.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let results = unsafe { request.results() }?;
    let Some(observation): Option<Retained<VNInstanceMaskObservation>> = results.firstObject()
    else {
        return Some(Vec::new());
    };
    // SAFETY: the observation came from this handler's request.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let all = unsafe { observation.allInstances() };
    let mut out = Vec::new();
    let mut index = all.firstIndex();
    // Past the last index Foundation answers NSNotFound, which is NSIntegerMax.
    while index < NOT_FOUND && out.len() < MOST {
        let one = NSIndexSet::indexSetWithIndex(index);
        // SAFETY: as above; the handler is the one the request ran in.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let mask = unsafe {
            observation
                .generateScaledMaskForImageForInstances_fromRequestHandler_error(&one, &handler)
        };
        if let Ok(mask) = mask
            && let Some(read) = read_mask(&mask, width, height)
        {
            out.push(read);
        }
        index = all.indexGreaterThanIndex(index);
    }
    Some(out)
}

/// A float mask as bytes, `width × height` (scaled by nearest pixel if Vision's size differs).
fn read_mask(buffer: &CVPixelBuffer, width: u32, height: u32) -> Option<Vec<u8>> {
    if CVPixelBufferGetPixelFormatType(buffer) != kCVPixelFormatType_OneComponent32Float {
        return None;
    }
    // SAFETY: locked read-only around the reads below, and unlocked after.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    if unsafe { CVPixelBufferLockBaseAddress(buffer, CVPixelBufferLockFlags::ReadOnly) } != 0 {
        return None;
    }
    let (w, h) = (
        CVPixelBufferGetWidth(buffer),
        CVPixelBufferGetHeight(buffer),
    );
    let row = CVPixelBufferGetBytesPerRow(buffer);
    let base = CVPixelBufferGetBaseAddress(buffer).cast::<u8>();
    let mut out = None;
    if !base.is_null() && w > 0 && h > 0 {
        // SAFETY: the buffer is locked and holds `row × h` bytes from `base`.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let bytes = unsafe { std::slice::from_raw_parts(base, row * h) };
        let (tw, th) = (width as usize, height as usize);
        let mut mask = vec![0_u8; tw * th];
        for y in 0..th {
            let sy = y * h / th;
            for x in 0..tw {
                let sx = x * w / tw;
                let at = sy * row + sx * 4;
                let v = bytes
                    .get(at..at + 4)
                    .and_then(|b| <[u8; 4]>::try_from(b).ok())
                    .map_or(0., f32::from_ne_bytes);
                mask[y * tw + x] = super::cut::byte(v);
            }
        }
        out = Some(mask);
    }
    // SAFETY: unlocks the lock taken above.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    unsafe { CVPixelBufferUnlockBaseAddress(buffer, CVPixelBufferLockFlags::ReadOnly) };
    out
}

#[cfg(test)]
mod tests {
    /// Runs Vision on the PNG named by `SONGBIRD_VISION_PHOTO` and says what it found: a check
    /// on a real photo, by hand.
    #[test]
    #[ignore = "needs a photo, and macOS 14"]
    fn subjects_of_a_photo() {
        let path = std::env::var("SONGBIRD_VISION_PHOTO").expect("a photo's path");
        let mut bytes = std::fs::read(path).expect("the photo");
        let mut p = image::load_from_memory(&bytes)
            .expect("a picture")
            .into_rgba8();
        // A second photo goes beside the first: two subjects in one picture.
        if let Ok(second) = std::env::var("SONGBIRD_VISION_PHOTO2") {
            let q = image::open(second).expect("the second photo").into_rgba8();
            let mut both = image::RgbaImage::new(p.width() + q.width(), p.height().max(q.height()));
            image::imageops::overlay(&mut both, &p, 0, 0);
            image::imageops::overlay(&mut both, &q, i64::from(p.width()), 0);
            bytes.clear();
            both.write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .expect("a PNG");
            p = both;
        }
        let found = super::subjects(&bytes, p.width(), p.height()).expect("Vision runs");
        for (i, m) in found.iter().enumerate() {
            let kept = m.iter().filter(|v| **v >= 128).count();
            println!("subject {i}: {kept} of {} pixels", m.len());
        }
        assert!(!found.is_empty());
    }
}
