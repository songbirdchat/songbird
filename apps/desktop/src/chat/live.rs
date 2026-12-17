//! Live scenes (D-0340, D-0343): a short muted video behind a chat, looped, as the phones play
//! it, and a longer one trimmed to its first seconds before it becomes one.
//!
//! On macOS AVFoundation does all of it. The video plays in a layer of its own under the
//! window's GPUI content (a GPUI native view), so the system decodes it in hardware and
//! composites it without the app drawing a frame: the window isn't redrawn while it plays.
//! It plays only while it is shown (the view is hidden when GPUI doesn't paint it, and the
//! window isn't covered or minimised), and rests on its first frame under Reduce Motion (the
//! app's or the system's) and in Low Power Mode. Trimming is AVFoundation's export, as on
//! iPhones: the picture of the first 15 seconds, re-encoded as H.264, without sound or
//! metadata.
//!
//! Windows and Linux have no player yet (Media Foundation and GStreamer would be theirs): they
//! show the chat's theme behind a live scene and don't make one.

#[cfg(target_os = "macos")]
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::{App, Div, Window};
use songbird_design_tokens as dt;
use songbird_session::SceneFrame;

use super::scene::Art;

/// Whether this computer plays live scenes and makes them.
pub const PLAYS: bool = cfg!(target_os = "macos");

/// A live scene here: its first frame, shown while it can't move, and the file it plays from.
#[derive(Clone)]
pub struct Clip {
    pub still: Art,
    /// The video's upright size in pixels.
    pub size: (u32, u32),
    pub file: Arc<PathBuf>,
}

/// Where live scenes' files are kept for the player: among the files written for the system,
/// which the next launch takes away (`rich::files::sweep`).
#[cfg(target_os = "macos")]
fn dir() -> PathBuf {
    crate::core::config::data_dir()
        .join("opened")
        .join("scenes")
}

/// The video `bytes` of a scene as a clip at most `side` pixels a side for its still, its
/// file named `name` (written once). `None` where this computer can't play videos, or when
/// it isn't one AVFoundation reads.
#[must_use]
pub fn clip(bytes: &[u8], name: &str, side: u32) -> Option<Clip> {
    #[cfg(target_os = "macos")]
    {
        let ext = if super::scene::is_quicktime(bytes) {
            "mov"
        } else {
            "mp4"
        };
        let file = dir().join(format!("{name}.{ext}"));
        if !file.exists() {
            write_private(&file, bytes)?;
        }
        clip_of(&file, side)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (bytes, name, side);
        None
    }
}

/// The clip of the video at `file`.
#[cfg(target_os = "macos")]
fn clip_of(file: &Path, side: u32) -> Option<Clip> {
    let (w, h, bgra) = mac::first_frame(file)?;
    let still = Art::of_bgra(w, h, bgra, side)?;
    Some(Clip {
        still,
        size: (w, h),
        file: Arc::new(file.to_owned()),
    })
}

/// Writes `bytes` to `file`, readable by this account only, whole or not at all.
#[cfg(target_os = "macos")]
fn write_private(file: &Path, bytes: &[u8]) -> Option<()> {
    use std::io::Write as _;
    use std::os::unix::fs::OpenOptionsExt as _;

    let parent = file.parent()?;
    std::fs::create_dir_all(parent).ok()?;
    let part = file.with_extension("part");
    let written = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&part)
        .and_then(|mut f| f.write_all(bytes));
    if let Err(e) = written.and_then(|()| std::fs::rename(&part, file)) {
        log::warn!("a live scene couldn't be kept for the player: {e}");
        let _ = std::fs::remove_file(&part);
        return None;
    }
    Some(())
}

/// A video from the computer made a live scene: the picture of its first `secs` seconds,
/// without sound or metadata, at most `most` bytes. Answers its bytes, its upright size and
/// the clip for the framing editor; or what to tell the person.
///
/// # Errors
/// What the person reads when it can't be made.
pub fn trim(path: &std::path::Path, secs: u32, most: usize) -> Result<(Vec<u8>, Clip), String> {
    #[cfg(target_os = "macos")]
    {
        let out = dir().join(format!("trimmed-{}.mp4", nonce()));
        if std::fs::create_dir_all(dir()).is_err() {
            return Err("Songbird couldn't prepare that video.".to_owned());
        }
        let made = mac::trim(path, &out, secs, most);
        // The exporter writes with the default mode; the clip is the person's alone.
        {
            use std::os::unix::fs::PermissionsExt as _;
            let _ = std::fs::set_permissions(&out, std::fs::Permissions::from_mode(0o600));
        }
        let bytes = made?;
        let clip = clip_of(&out, 2048)
            .ok_or_else(|| "Songbird couldn't prepare that video.".to_owned())?;
        Ok((bytes, clip))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (path, secs, most);
        Err(
            "Moving scenes are made on your phone or a Mac for now. Choose a picture, or \
             set the video from your phone."
                .to_owned(),
        )
    }
}

/// A name no other trimmed video has.
#[cfg(target_os = "macos")]
fn nonce() -> String {
    let mut bytes = [0u8; 8];
    if aws_lc_rs::rand::fill(&mut bytes).is_err() {
        // The time is enough to keep two trims of one run apart.
        return format!(
            "{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        );
    }
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// What one view keeps to play a clip: the player of its window, made the first time the
/// clip shows and let go when another does, when it may not move, or with the view.
#[derive(Default)]
pub struct Slot {
    #[cfg(target_os = "macos")]
    player: Option<mac::Player>,
}

/// The colour under a scene: the chat's canvas, with the wallpaper's tint over it.
#[derive(Debug, Clone, Copy)]
pub struct Under {
    pub canvas: dt::Rgba,
    pub tint: Option<dt::Rgba>,
}

impl Under {
    /// Red, green and blue, 0 to 1, of the tint laid over the canvas.
    #[must_use]
    pub fn rgb(self) -> [f64; 3] {
        let [r, g, b, _] = self.canvas.channels().map(|v| f64::from(v) / 255.);
        let Some(tint) = self.tint else {
            return [r, g, b];
        };
        let [tr, tg, tb, ta] = tint.channels().map(|v| f64::from(v) / 255.);
        [
            tr * ta + r * (1. - ta),
            tg * ta + g * (1. - ta),
            tb * ta + b * (1. - ta),
        ]
    }
}

/// `clip` over the whole of its parent (which is `relative`), framed, at its strength, its
/// corners rounded by `radius`: playing where it may, its still otherwise (under the app's
/// own Reduce Motion among them).
pub fn backdrop(
    slot: &mut Slot,
    clip: &Clip,
    frame: SceneFrame,
    radius: f32,
    under: Under,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    #[cfg(target_os = "macos")]
    {
        let reduced = !crate::core::model::model(cx).read(cx).settings.animations;
        if !reduced && !mac::system_still(cx) {
            if let Some(shown) = mac::shown(slot, clip, frame, radius, under, window, cx) {
                return shown;
            }
        } else {
            slot.player = None;
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (slot, under, window, cx);
    super::scene::backdrop(clip.still.clone(), frame, radius)
}

#[cfg(target_os = "macos")]
#[allow(
    unsafe_code,
    reason = "AVFoundation and AppKit are Objective-C, CoreGraphics is C: objc2 marks every \
              send and call unsafe, and GPUI's native views take a raw NSView"
)]
mod mac {
    use std::cell::Cell;
    use std::ffi::c_void;
    use std::path::Path;
    use std::ptr::{NonNull, null_mut};

    use block2::RcBlock;
    use gpui_kit::{App, Div, Global, NativeView, Window, div, prelude::*};
    use objc2::encode::{Encode, Encoding, RefEncode};
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Bool, Sel};
    use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
    use objc2_app_kit::{NSResponder, NSView};
    use objc2_foundation::{
        NSNotification, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString, NSURL,
    };
    use songbird_session::SceneFrame;

    use super::{Clip, Slot, Under};
    use crate::chat::scene::{place, strength};

    #[link(name = "AVFoundation", kind = "framework")]
    unsafe extern "C" {
        static AVMediaTypeVideo: &'static NSString;
        static AVLayerVideoGravityResize: &'static NSString;
        static AVFileTypeMPEG4: &'static NSString;
        static AVAssetExportPreset1920x1080: &'static NSString;
        static AVAssetExportPreset1280x720: &'static NSString;
        static AVAssetExportPreset960x540: &'static NSString;
    }

    #[link(name = "AppKit", kind = "framework")]
    unsafe extern "C" {
        static NSWindowDidChangeOcclusionStateNotification: &'static NSString;
        static NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification: &'static NSString;
    }

    #[link(name = "Foundation", kind = "framework")]
    unsafe extern "C" {
        static NSProcessInfoPowerStateDidChangeNotification: &'static NSString;
    }

    #[link(name = "CoreMedia", kind = "framework")]
    unsafe extern "C" {
        static kCMTimeZero: Time;
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGImageGetWidth(image: *mut CGImage) -> usize;
        fn CGImageGetHeight(image: *mut CGImage) -> usize;
        fn CGImageRelease(image: *mut CGImage);
        fn CGColorSpaceCreateDeviceRGB() -> *mut c_void;
        fn CGColorSpaceRelease(space: *mut c_void);
        fn CGBitmapContextCreate(
            data: *mut c_void,
            width: usize,
            height: usize,
            bits_per_component: usize,
            bytes_per_row: usize,
            space: *mut c_void,
            info: u32,
        ) -> *mut c_void;
        fn CGContextDrawImage(context: *mut c_void, rect: NSRect, image: *mut CGImage);
        fn CGContextRelease(context: *mut c_void);
        fn CGColorCreateSRGB(red: f64, green: f64, blue: f64, alpha: f64) -> *mut CGColor;
        fn CGColorRelease(color: *mut CGColor);
    }

    /// `kCGImageAlphaPremultipliedFirst | kCGBitmapByteOrder32Little`: BGRA in memory.
    const BGRA_INFO: u32 = 2 | (2 << 12);
    /// `AVAssetExportSessionStatusCompleted`.
    const EXPORTED: isize = 3;
    /// `NSWindowOcclusionStateVisible`.
    const WINDOW_VISIBLE: usize = 1 << 1;

    /// `CMTime`.
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Time {
        value: i64,
        timescale: i32,
        flags: u32,
        epoch: i64,
    }

    // SAFETY: `CMTime`'s layout and its Objective-C encoding (an anonymous struct).
    unsafe impl Encode for Time {
        const ENCODING: Encoding = Encoding::Struct(
            "?",
            &[i64::ENCODING, i32::ENCODING, u32::ENCODING, i64::ENCODING],
        );
    }

    // SAFETY: a pointer to a `CMTime`.
    unsafe impl RefEncode for Time {
        const ENCODING_REF: Encoding = Encoding::Pointer(&Self::ENCODING);
    }

    impl Time {
        /// `kCMTimeFlags_Valid`.
        const VALID: u32 = 1;

        fn seconds(self) -> f64 {
            if self.flags & Self::VALID == 0 || self.timescale <= 0 {
                return 0.;
            }
            #[allow(clippy::cast_precision_loss, reason = "a video's length")]
            let secs = self.value as f64 / f64::from(self.timescale);
            secs
        }

        fn of_seconds(secs: u32) -> Self {
            Self {
                value: i64::from(secs) * 600,
                timescale: 600,
                flags: Self::VALID,
                epoch: 0,
            }
        }
    }

    /// `CMTimeRange`.
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct TimeRange {
        start: Time,
        duration: Time,
    }

    // SAFETY: `CMTimeRange`'s layout and encoding.
    unsafe impl Encode for TimeRange {
        const ENCODING: Encoding = Encoding::Struct("?", &[Time::ENCODING, Time::ENCODING]);
    }

    /// `CGAffineTransform`.
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Transform([f64; 6]);

    // SAFETY: `CGAffineTransform`'s layout and encoding.
    unsafe impl Encode for Transform {
        const ENCODING: Encoding = Encoding::Struct(
            "CGAffineTransform",
            &[
                f64::ENCODING,
                f64::ENCODING,
                f64::ENCODING,
                f64::ENCODING,
                f64::ENCODING,
                f64::ENCODING,
            ],
        );
    }

    /// `CGImage`, only ever behind a pointer.
    #[repr(C)]
    struct CGImage {
        _opaque: [u8; 0],
    }

    // SAFETY: `CGImageRef`'s encoding.
    unsafe impl RefEncode for CGImage {
        const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("CGImage", &[]));
    }

    /// `CGColor`, only ever behind a pointer.
    #[repr(C)]
    struct CGColor {
        _opaque: [u8; 0],
    }

    // SAFETY: `CGColorRef`'s encoding.
    unsafe impl RefEncode for CGColor {
        const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("CGColor", &[]));
    }

    fn class(name: &std::ffi::CStr) -> Option<&'static AnyClass> {
        AnyClass::get(name)
    }

    fn file_url(path: &Path) -> Retained<NSURL> {
        NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()))
    }

    /// The video at `file` as AVFoundation opens it.
    fn asset(file: &Path) -> Option<Retained<AnyObject>> {
        let url = file_url(file);
        // SAFETY: `+[AVURLAsset URLAssetWithURL:options:]` takes a URL and an optional
        // dictionary, and answers an asset.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe {
            msg_send![
                class(c"AVURLAsset")?,
                URLAssetWithURL: &*url,
                options: null_mut::<AnyObject>()
            ]
        }
    }

    /// The first frame of the video at `file`, turned as it plays: its width, height and
    /// BGRA pixels.
    pub(super) fn first_frame(file: &Path) -> Option<(u32, u32, Vec<u8>)> {
        let asset = asset(file)?;
        // SAFETY: AVAssetImageGenerator's documented use; the image it copies is released
        // here, and the bitmap context draws into a buffer of `4 * w * h` bytes it doesn't
        // outlive.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe {
            let generator: Retained<AnyObject> = msg_send![
                class(c"AVAssetImageGenerator")?,
                assetImageGeneratorWithAsset: &*asset
            ];
            let () = msg_send![&*generator, setAppliesPreferredTrackTransform: true];
            let image: *mut CGImage = msg_send![
                &*generator,
                copyCGImageAtTime: kCMTimeZero,
                actualTime: null_mut::<Time>(),
                error: null_mut::<*mut AnyObject>()
            ];
            if image.is_null() {
                return None;
            }
            let (w, h) = (CGImageGetWidth(image), CGImageGetHeight(image));
            let sized = (u32::try_from(w), u32::try_from(h));
            let (Ok(w32), Ok(h32)) = sized else {
                CGImageRelease(image);
                return None;
            };
            if w == 0 || h == 0 || w > 16_384 || h > 16_384 {
                CGImageRelease(image);
                return None;
            }
            let mut pixels = vec![0u8; w * h * 4];
            let space = CGColorSpaceCreateDeviceRGB();
            let context =
                CGBitmapContextCreate(pixels.as_mut_ptr().cast(), w, h, 8, w * 4, space, BGRA_INFO);
            CGColorSpaceRelease(space);
            if context.is_null() {
                CGImageRelease(image);
                return None;
            }
            #[allow(clippy::cast_precision_loss, reason = "at most 16,384 pixels")]
            let rect = NSRect::new(NSPoint::new(0., 0.), NSSize::new(w as f64, h as f64));
            CGContextDrawImage(context, rect, image);
            CGContextRelease(context);
            CGImageRelease(image);
            Some((w32, h32, pixels))
        }
    }

    /// The picture of the first `secs` seconds of the video at `from`, written to `to` as an
    /// MPEG-4 without sound or metadata, at the largest size that fits in `most` bytes;
    /// its bytes.
    pub(super) fn trim(from: &Path, to: &Path, secs: u32, most: usize) -> Result<Vec<u8>, String> {
        let unreadable = || "Songbird couldn't read that video.".to_owned();
        let asset = asset(from).ok_or_else(unreadable)?;
        // SAFETY: AVFoundation's documented composition of one track's time range, sent to
        // the objects they belong to with the argument types they declare.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let composition = unsafe {
            let tracks: Retained<objc2_foundation::NSArray<AnyObject>> =
                msg_send![&*asset, tracksWithMediaType: AVMediaTypeVideo];
            let track = tracks.firstObject().ok_or_else(unreadable)?;
            let duration: Time = msg_send![&*asset, duration];
            let length = if duration.seconds() > f64::from(secs) {
                Time::of_seconds(secs)
            } else {
                duration
            };
            if length.seconds() <= 0. {
                return Err(unreadable());
            }
            let range = TimeRange {
                start: kCMTimeZero,
                duration: length,
            };
            let composition: Retained<AnyObject> = msg_send![
                class(c"AVMutableComposition").ok_or_else(unreadable)?,
                composition
            ];
            let picture: Option<Retained<AnyObject>> = msg_send![
                &*composition,
                addMutableTrackWithMediaType: AVMediaTypeVideo,
                preferredTrackID: 0i32
            ];
            let picture = picture.ok_or_else(unreadable)?;
            let inserted: Bool = msg_send![
                &*picture,
                insertTimeRange: range,
                ofTrack: &*track,
                atTime: kCMTimeZero,
                error: null_mut::<*mut AnyObject>()
            ];
            if !inserted.as_bool() {
                return Err(unreadable());
            }
            let turned: Transform = msg_send![&*track, preferredTransform];
            let () = msg_send![&*picture, setPreferredTransform: turned];
            composition
        };
        // SAFETY: AVAssetExportSession's documented use; the completion handler only sends
        // on a channel, and the session is kept until it has run.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let presets = unsafe {
            [
                AVAssetExportPreset1920x1080,
                AVAssetExportPreset1280x720,
                AVAssetExportPreset960x540,
            ]
        };
        for preset in presets {
            let _ = std::fs::remove_file(to);
            if !export(&composition, preset, to) {
                let _ = std::fs::remove_file(to);
                return Err("Songbird couldn't prepare that video.".to_owned());
            }
            let bytes = std::fs::read(to).map_err(|_| unreadable())?;
            if bytes.len() <= most {
                return Ok(bytes);
            }
        }
        let _ = std::fs::remove_file(to);
        Err(
            "That video is too large for a scene, even made smaller. Choose a calmer or \
             shorter one."
                .to_owned(),
        )
    }

    /// Exports `composition` at `preset` to `to`; whether it was written.
    fn export(composition: &AnyObject, preset: &NSString, to: &Path) -> bool {
        let url = file_url(to);
        // SAFETY: as in `trim`.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe {
            let Some(session_class) = class(c"AVAssetExportSession") else {
                return false;
            };
            let session: Option<Retained<AnyObject>> = msg_send![
                msg_send![session_class, alloc],
                initWithAsset: composition,
                presetName: preset
            ];
            let Some(session) = session else {
                return false;
            };
            let none = objc2_foundation::NSArray::<AnyObject>::new();
            let () = msg_send![&*session, setOutputURL: &*url];
            let () = msg_send![&*session, setOutputFileType: AVFileTypeMPEG4];
            let () = msg_send![&*session, setMetadata: &*none];
            let sharing: Option<Retained<AnyObject>> = msg_send![
                class(c"AVMetadataItemFilter").map_or(std::ptr::null(), |c| c as *const _),
                metadataItemFilterForSharing
            ];
            if let Some(sharing) = sharing {
                let () = msg_send![&*session, setMetadataItemFilter: &*sharing];
            }
            let () = msg_send![&*session, setShouldOptimizeForNetworkUse: true];
            let (done, finished) = std::sync::mpsc::channel::<()>();
            let handler = RcBlock::new(move || {
                let _ = done.send(());
            });
            let () = msg_send![&*session, exportAsynchronouslyWithCompletionHandler: &*handler];
            if finished.recv().is_err() {
                return false;
            }
            let status: isize = msg_send![&*session, status];
            status == EXPORTED
        }
    }

    /// Whether the system asks for stillness: Reduce Motion, or Low Power Mode. Watched
    /// from the first ask, so every window is drawn again when either changes.
    pub(super) fn system_still(cx: &mut App) -> bool {
        watch(cx);
        // SAFETY: `+[NSWorkspace sharedWorkspace]`, `-accessibilityDisplayShouldReduceMotion`,
        // `+[NSProcessInfo processInfo]` and `-isLowPowerModeEnabled` (macOS 12) take nothing
        // and answer an object or a `BOOL`.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe {
            let reduce = class(c"NSWorkspace").is_some_and(|ws| {
                let shared: Retained<AnyObject> = msg_send![ws, sharedWorkspace];
                let on: Bool = msg_send![&*shared, accessibilityDisplayShouldReduceMotion];
                on.as_bool()
            });
            let info = objc2_foundation::NSProcessInfo::processInfo();
            let low_sel = sel!(isLowPowerModeEnabled);
            let responds: Bool = msg_send![&*info, respondsToSelector: low_sel];
            let low = responds.as_bool() && {
                let on: Bool = msg_send![&*info, isLowPowerModeEnabled];
                on.as_bool()
            };
            reduce || low
        }
    }

    /// The system's notices of Reduce Motion and Low Power Mode, kept for the app's life.
    struct Watching {
        _observers: Vec<Retained<AnyObject>>,
    }

    impl Global for Watching {}

    fn watch(cx: &mut App) {
        if cx.has_global::<Watching>() {
            return;
        }
        let (tell, told) = tokio::sync::mpsc::unbounded_channel::<()>();
        let mut kept = Vec::new();
        // SAFETY: `-addObserverForName:object:queue:usingBlock:` with the main queue: the
        // block runs on the main thread and only sends on a channel.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe {
            let main: Option<Retained<AnyObject>> =
                class(c"NSOperationQueue").map(|q| msg_send![q, mainQueue]);
            let centers: [(Option<Retained<AnyObject>>, &NSString); 2] = [
                (
                    class(c"NSWorkspace").map(|ws| {
                        let shared: Retained<AnyObject> = msg_send![ws, sharedWorkspace];
                        msg_send![&*shared, notificationCenter]
                    }),
                    NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification,
                ),
                (
                    class(c"NSNotificationCenter").map(|c| msg_send![c, defaultCenter]),
                    NSProcessInfoPowerStateDidChangeNotification,
                ),
            ];
            for (center, name) in centers {
                let Some(center) = center else { continue };
                let tell = tell.clone();
                let block = RcBlock::new(move |_: NonNull<NSNotification>| {
                    let _ = tell.send(());
                });
                let token: Option<Retained<AnyObject>> = msg_send![
                    &*center,
                    addObserverForName: name,
                    object: null_mut::<AnyObject>(),
                    queue: main.as_deref(),
                    usingBlock: &*block
                ];
                kept.extend(token);
            }
        }
        cx.set_global(Watching { _observers: kept });
        let mut told = told;
        cx.spawn(async move |cx| {
            while told.recv().await.is_some() {
                cx.update(gpui_kit::App::refresh_windows);
            }
        })
        .detach();
    }

    /// What the scene's view holds.
    pub(super) struct Ivars {
        player: Retained<AnyObject>,
        looper: Retained<AnyObject>,
        layer: Retained<AnyObject>,
        /// The video's upright size.
        size: (f32, f32),
        frame: Cell<SceneFrame>,
        playing: Cell<bool>,
        watched: Cell<bool>,
    }

    define_class!(
        // SAFETY: `NSView` may be subclassed; `SceneView` overrides only what it calls
        // `super` for, and has no `Drop`.
        #[unsafe(super(NSView, NSResponder, NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "SongbirdSceneView"]
        #[ivars = Ivars]
        pub(super) struct SceneView;

        impl SceneView {
            #[unsafe(method(isFlipped))]
            fn is_flipped(&self) -> bool {
                true
            }

            /// The scene never takes the keyboard.
            #[unsafe(method(acceptsFirstResponder))]
            fn accepts_first_responder(&self) -> bool {
                false
            }

            /// Nor the mouse: what is over it in the window has it.
            #[unsafe(method(hitTest:))]
            fn hit_test(&self, _point: NSPoint) -> *mut AnyObject {
                null_mut()
            }

            #[unsafe(method(setFrameSize:))]
            fn set_frame_size(&self, size: NSSize) {
                // SAFETY: `NSView`'s own `setFrameSize:`.
                // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
                let () = unsafe { msg_send![super(self), setFrameSize: size] };
                self.lay_out();
            }

            #[unsafe(method(viewDidHide))]
            fn did_hide(&self) {
                // SAFETY: `NSView`'s own.
                // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
                let () = unsafe { msg_send![super(self), viewDidHide] };
                self.update();
            }

            #[unsafe(method(viewDidUnhide))]
            fn did_unhide(&self) {
                // SAFETY: `NSView`'s own.
                // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
                let () = unsafe { msg_send![super(self), viewDidUnhide] };
                self.update();
            }

            #[unsafe(method(viewDidMoveToWindow))]
            fn did_move_to_window(&self) {
                // SAFETY: `NSView`'s own.
                // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
                let () = unsafe { msg_send![super(self), viewDidMoveToWindow] };
                self.watch_window();
                self.update();
            }

            #[unsafe(method(sceneWindowOcclusionChanged:))]
            fn occlusion_changed(&self, _note: &NSNotification) {
                self.update();
            }
        }

        unsafe impl NSObjectProtocol for SceneView {}
    );

    impl SceneView {
        fn new(clip: &Clip, mtm: MainThreadMarker) -> Option<Retained<Self>> {
            let url = file_url(&clip.file);
            // SAFETY: AVFoundation's documented set-up of a muted, looping player and its
            // layer, and `NSView`'s `initWithFrame:`.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            unsafe {
                let item: Retained<AnyObject> =
                    msg_send![class(c"AVPlayerItem")?, playerItemWithURL: &*url];
                let player: Retained<AnyObject> = msg_send![class(c"AVQueuePlayer")?, new];
                let () = msg_send![&*player, setMuted: true];
                let () = msg_send![&*player, setPreventsDisplaySleepDuringVideoPlayback: false];
                let looper: Retained<AnyObject> = msg_send![
                    class(c"AVPlayerLooper")?,
                    playerLooperWithPlayer: &*player,
                    templateItem: &*item
                ];
                let layer: Retained<AnyObject> =
                    msg_send![class(c"AVPlayerLayer")?, playerLayerWithPlayer: &*player];
                let () = msg_send![&*layer, setVideoGravity: AVLayerVideoGravityResize];
                let this = Self::alloc(mtm).set_ivars(Ivars {
                    player,
                    looper,
                    layer,
                    size: (clip.still.width, clip.still.height),
                    frame: Cell::new(SceneFrame::default()),
                    playing: Cell::new(false),
                    watched: Cell::new(false),
                });
                let this: Retained<Self> = msg_send![
                    super(this),
                    initWithFrame: NSRect::new(NSPoint::new(0., 0.), NSSize::new(1., 1.))
                ];
                this.setWantsLayer(true);
                let own: Option<Retained<AnyObject>> = msg_send![&*this, layer];
                let own = own?;
                let () = msg_send![&*own, setMasksToBounds: true];
                let () = msg_send![&*own, addSublayer: &*this.ivars().layer];
                Some(this)
            }
        }

        /// The frame, the corners and the colour under the video.
        fn set_look(&self, frame: SceneFrame, radius: f32, under: Under) {
            let changed = self.ivars().frame.replace(frame) != frame;
            let [r, g, b] = under.rgb();
            // SAFETY: `CALayer`'s `setCornerRadius:`, `setBackgroundColor:` (a `CGColor`
            // it retains, released here) and `setOpacity:`; `CATransaction` keeps the
            // changes from animating.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            unsafe {
                let Some(transaction) = class(c"CATransaction") else {
                    return;
                };
                let () = msg_send![transaction, begin];
                let () = msg_send![transaction, setDisableActions: true];
                let own: Option<Retained<AnyObject>> = msg_send![self, layer];
                if let Some(own) = own {
                    let () = msg_send![&*own, setCornerRadius: f64::from(radius)];
                    let colour = CGColorCreateSRGB(r, g, b, 1.);
                    if !colour.is_null() {
                        let () = msg_send![&*own, setBackgroundColor: colour];
                        CGColorRelease(colour);
                    }
                }
                let () = msg_send![&*self.ivars().layer, setOpacity: strength(frame)];
                let () = msg_send![transaction, commit];
            }
            if changed {
                self.lay_out();
            }
        }

        /// Places the video in the view as the frame says.
        fn lay_out(&self) {
            let bounds = self.bounds();
            let (iw, ih) = self.ivars().size;
            #[allow(clippy::cast_possible_truncation, reason = "a view's size in points")]
            let [left, top, w, h] = place(
                bounds.size.width as f32,
                bounds.size.height as f32,
                iw,
                ih,
                self.ivars().frame.get(),
            );
            let at = NSRect::new(
                NSPoint::new(f64::from(left), f64::from(top)),
                NSSize::new(f64::from(w), f64::from(h)),
            );
            // SAFETY: `CALayer`'s `setFrame:`, without animating.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            unsafe {
                let Some(transaction) = class(c"CATransaction") else {
                    return;
                };
                let () = msg_send![transaction, begin];
                let () = msg_send![transaction, setDisableActions: true];
                let () = msg_send![&*self.ivars().layer, setFrame: at];
                let () = msg_send![transaction, commit];
            }
        }

        /// Hears when the window it is in is covered, uncovered or minimised.
        fn watch_window(&self) {
            // SAFETY: `NSNotificationCenter`'s selector observers, for this view, which takes
            // itself off before it observes another window (and AppKit takes it off when it
            // goes).
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            unsafe {
                let Some(center_class) = class(c"NSNotificationCenter") else {
                    return;
                };
                let center: Retained<AnyObject> = msg_send![center_class, defaultCenter];
                if self.ivars().watched.replace(false) {
                    let () = msg_send![&*center, removeObserver: self];
                }
                let Some(window) = self.window() else {
                    return;
                };
                let selector: Sel = sel!(sceneWindowOcclusionChanged:);
                let () = msg_send![
                    &*center,
                    addObserver: self,
                    selector: selector,
                    name: NSWindowDidChangeOcclusionStateNotification,
                    object: &*window
                ];
                self.ivars().watched.set(true);
            }
        }

        /// Plays while the view is shown and its window can be seen; pauses otherwise.
        fn update(&self) {
            let seen = !self.isHiddenOrHasHiddenAncestor()
                && self.window().is_some_and(|w| {
                    // SAFETY: `-[NSWindow occlusionState]` answers an `NSUInteger` of flags.
                    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
                    let state: usize = unsafe { msg_send![&*w, occlusionState] };
                    state & WINDOW_VISIBLE != 0
                });
            if self.ivars().playing.replace(seen) == seen {
                return;
            }
            log::info!("live scene {}", if seen { "plays" } else { "rests" });
            // SAFETY: `-[AVPlayer play]` and `-pause`.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            unsafe {
                if seen {
                    let () = msg_send![&*self.ivars().player, play];
                } else {
                    let () = msg_send![&*self.ivars().player, pause];
                }
            }
        }

        /// Stops for good: nothing decodes after the view goes.
        fn stop(&self) {
            // SAFETY: `-[AVPlayerLooper disableLooping]`, `-[AVPlayer pause]`,
            // `-removeAllItems` and `-[AVPlayerLayer setPlayer:]` with nil.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            unsafe {
                let () = msg_send![&*self.ivars().looper, disableLooping];
                let () = msg_send![&*self.ivars().player, pause];
                let () = msg_send![&*self.ivars().player, removeAllItems];
                let () = msg_send![&*self.ivars().layer, setPlayer: null_mut::<AnyObject>()];
                if self.ivars().watched.replace(false)
                    && let Some(center_class) = class(c"NSNotificationCenter")
                {
                    let center: Retained<AnyObject> = msg_send![center_class, defaultCenter];
                    let () = msg_send![&*center, removeObserver: self];
                }
            }
        }
    }

    /// A clip playing in one window.
    pub(super) struct Player {
        file: std::sync::Arc<std::path::PathBuf>,
        view: Retained<SceneView>,
        native: NativeView,
    }

    impl Drop for Player {
        fn drop(&mut self) {
            self.view.stop();
        }
    }

    /// `clip` playing in its own view, `None` when this window can't show one.
    pub(super) fn shown(
        slot: &mut Slot,
        clip: &Clip,
        frame: SceneFrame,
        radius: f32,
        under: Under,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Div> {
        if slot
            .player
            .as_ref()
            .is_none_or(|p| !std::sync::Arc::ptr_eq(&p.file, &clip.file) && p.file != clip.file)
        {
            slot.player = None;
            let mtm = MainThreadMarker::new()?;
            let view = SceneView::new(clip, mtm)?;
            let raw = NonNull::from(&*view).cast::<c_void>();
            // SAFETY: `view` is a live `NSView` in no other hierarchy; GPUI retains it and
            // decides its frame and whether it shows, which `SceneView` leaves alone.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            let native = match unsafe { NativeView::new(raw, window, cx) } {
                Ok(native) => native,
                Err(e) => {
                    log::warn!("a live scene can't be shown in this window: {e}");
                    view.stop();
                    return None;
                }
            };
            slot.player = Some(Player {
                file: std::sync::Arc::clone(&clip.file),
                view,
                native,
            });
        }
        let player = slot.player.as_ref()?;
        player.view.set_look(frame, radius, under);
        let [r, g, b] = under.rgb();
        #[allow(clippy::cast_possible_truncation, reason = "colour channels")]
        player.native.set_background(
            gpui_kit::Rgba {
                r: r as f32,
                g: g as f32,
                b: b as f32,
                a: 1.,
            },
            cx,
        );
        Some(
            div()
                .absolute()
                .inset_0()
                .overflow_hidden()
                .child(player.native.clone()),
        )
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// 20 s of a 320 by 180 picture turned a quarter (upright 180 by 320), with sound, a title
        /// and where it was filmed.
        const VIDEO: &[u8] = include_bytes!("fixtures/live-20s.mp4");

        fn scratch(name: &str) -> std::path::PathBuf {
            let dir = std::env::temp_dir().join(format!("songbird-live-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join(name);
            std::fs::write(&path, VIDEO).unwrap();
            path
        }

        fn facts(file: &Path) -> (f64, usize, usize) {
            let asset = asset(file).unwrap();
            // SAFETY: an asset's `duration` and `tracksWithMediaType:`.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            unsafe {
                let duration: Time = msg_send![&*asset, duration];
                let video: Retained<objc2_foundation::NSArray<AnyObject>> =
                    msg_send![&*asset, tracksWithMediaType: AVMediaTypeVideo];
                let audio_type = NSString::from_str("soun");
                let audio: Retained<objc2_foundation::NSArray<AnyObject>> =
                    msg_send![&*asset, tracksWithMediaType: &*audio_type];
                (duration.seconds(), video.count(), audio.count())
            }
        }

        #[test]
        fn a_videos_first_frame_is_upright() {
            let file = scratch("first.mp4");
            let (w, h, pixels) = first_frame(&file).unwrap();
            assert_eq!((w, h), (180, 320));
            assert_eq!(pixels.len(), 180 * 320 * 4);
            assert!(pixels.chunks(4).any(|p| p[..3] != [0, 0, 0]));
        }

        #[test]
        fn a_long_video_is_trimmed_to_its_picture_alone() {
            let from = scratch("long.mp4");
            let (seconds, video, audio) = facts(&from);
            assert!(seconds > 19.);
            assert_eq!((video, audio), (1, 1));
            let to = from.with_file_name("trimmed.mp4");
            let bytes = trim(&from, &to, 15, 12 << 20).unwrap();
            assert_eq!(bytes, std::fs::read(&to).unwrap());
            let (seconds, video, audio) = facts(&to);
            assert!((14.5..=15.1).contains(&seconds), "{seconds} s");
            assert_eq!((video, audio), (1, 0));
            // Where it was filmed stays behind.
            assert!(!bytes.windows(8).any(|w| w == b"+45.7489"));
            assert!(VIDEO.windows(8).any(|w| w == b"+45.7489"));
            assert!(!bytes.windows(14).any(|w| w == b"filmed-at-home"));
            // Still upright.
            let (w, h, _) = first_frame(&to).unwrap();
            assert_eq!((w, h), (180, 320));
        }

        #[test]
        fn a_video_too_large_even_made_smaller_is_refused() {
            let from = scratch("large.mp4");
            let to = from.with_file_name("large-out.mp4");
            let said = trim(&from, &to, 15, 1_000).unwrap_err();
            assert!(said.contains("too large"), "{said}");
            assert!(!to.exists());
        }

        #[test]
        fn what_isnt_a_video_is_said() {
            let dir = std::env::temp_dir().join(format!("songbird-live-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let from = dir.join("not.mp4");
            std::fs::write(&from, b"\0\0\0\x18ftypmp42 and nothing else").unwrap();
            assert!(trim(&from, &dir.join("not-out.mp4"), 15, 12 << 20).is_err());
            assert!(first_frame(&from).is_none());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_colour_under_a_scene_is_the_tint_over_the_canvas() {
        let plain = Under {
            canvas: dt::Rgba(0x1020_30ff),
            tint: None,
        };
        let [r, g, b] = plain.rgb();
        assert!((r - 16. / 255.).abs() < 1e-9 && (g - 32. / 255.).abs() < 1e-9);
        assert!((b - 48. / 255.).abs() < 1e-9);
        let half = Under {
            canvas: dt::Rgba(0x0000_00ff),
            tint: Some(dt::Rgba(0xffff_ff80)),
        };
        let [r, g, b] = half.rgb();
        let a = 128. / 255.;
        assert!((r - a).abs() < 1e-9 && (g - a).abs() < 1e-9 && (b - a).abs() < 1e-9);
    }
}
