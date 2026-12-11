//! What only the system knows about a call: whether this app may use the microphone and the
//! camera (CL-4), which cameras there are (CL-12), and the camera's frames (CL-2).
//!
//! macOS answers through AVFoundation. Windows and Linux have no per-app permission for an
//! app that isn't sandboxed, so there the microphone counts as allowed; their camera capture
//! (Media Foundation, V4L2) isn't written yet, so [`CAMERA`] is false there and the call
//! screen offers no camera.

/// Whether this app may use a capture device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// The system hasn't asked the person yet: it asks at the device's first use.
    #[cfg_attr(
        not(target_os = "macos"),
        expect(
            dead_code,
            reason = "only macOS asks per app; elsewhere access is Allowed"
        )
    )]
    NotAsked,
    /// The person, or a policy, said no.
    Denied,
    /// Allowed.
    Allowed,
}

/// A camera the system lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CameraInfo {
    /// The system's id for it.
    pub id: String,
    /// Its name.
    pub name: String,
}

/// Where a camera's frames go: width, height, the BGRA bytes and the bytes in one row. Called
/// on the camera's own thread.
pub type Frames = Box<dyn Fn(u32, u32, &[u8], u32) + Send + Sync>;

/// Whether this build can capture a camera.
pub const CAMERA: bool = cfg!(target_os = "macos");

#[cfg(target_os = "macos")]
pub use mac::{Camera, camera_access, cameras, mic_access};

#[cfg(not(target_os = "macos"))]
pub use other::{Camera, camera_access, cameras, mic_access};

#[cfg(not(target_os = "macos"))]
mod other {
    use super::{Access, CameraInfo, Frames};

    /// Whether this app may use the microphone: nothing stands between an app that isn't
    /// sandboxed and the microphone here.
    #[must_use]
    pub fn mic_access() -> Access {
        Access::Allowed
    }

    /// Whether this app may use the camera.
    #[must_use]
    pub fn camera_access() -> Access {
        Access::Allowed
    }

    /// The cameras: none this build can capture.
    #[must_use]
    pub fn cameras() -> Vec<CameraInfo> {
        Vec::new()
    }

    /// A camera being captured: never, in this build.
    pub struct Camera;

    impl Camera {
        /// Starts capturing: not in this build.
        #[must_use]
        pub fn start(_id: Option<&str>, _frames: Frames) -> Option<Self> {
            None
        }
    }
}

#[cfg(target_os = "macos")]
#[allow(
    unsafe_code,
    reason = "AVFoundation is Objective-C and CoreVideo is C: objc2 marks every send and call unsafe"
)]
mod mac {
    use std::ffi::{c_char, c_void};

    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, NSObject, NSObjectProtocol};
    use objc2::{AllocAnyThread, DefinedClass, define_class, msg_send};
    use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString};

    use super::{Access, CameraInfo, Frames};

    #[link(name = "AVFoundation", kind = "framework")]
    unsafe extern "C" {
        static AVMediaTypeAudio: &'static NSString;
        static AVMediaTypeVideo: &'static NSString;
        static AVCaptureSessionPreset1280x720: &'static NSString;
    }

    #[link(name = "CoreMedia", kind = "framework")]
    unsafe extern "C" {
        fn CMSampleBufferGetImageBuffer(buffer: *mut c_void) -> *mut c_void;
    }

    #[link(name = "CoreVideo", kind = "framework")]
    unsafe extern "C" {
        static kCVPixelBufferPixelFormatTypeKey: &'static NSString;
        fn CVPixelBufferLockBaseAddress(buffer: *mut c_void, flags: u64) -> i32;
        fn CVPixelBufferUnlockBaseAddress(buffer: *mut c_void, flags: u64) -> i32;
        fn CVPixelBufferGetBaseAddress(buffer: *mut c_void) -> *const u8;
        fn CVPixelBufferGetBytesPerRow(buffer: *mut c_void) -> usize;
        fn CVPixelBufferGetWidth(buffer: *mut c_void) -> usize;
        fn CVPixelBufferGetHeight(buffer: *mut c_void) -> usize;
    }

    unsafe extern "C" {
        fn dispatch_queue_create(label: *const c_char, attr: *const c_void) -> *mut AnyObject;
    }

    /// `kCVPixelFormatType_32BGRA`.
    const BGRA: u32 = 0x4247_5241;
    /// `kCVPixelBufferLock_ReadOnly`.
    const READ_ONLY: u64 = 1;

    fn access(media: &NSString) -> Access {
        let Some(device) = AnyClass::get(c"AVCaptureDevice") else {
            return Access::Denied;
        };
        // SAFETY: `+[AVCaptureDevice authorizationStatusForMediaType:]` takes a media type and
        // answers an `NSInteger`.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let status: isize = unsafe { msg_send![device, authorizationStatusForMediaType: media] };
        match status {
            0 => Access::NotAsked,
            3 => Access::Allowed,
            // Restricted (a policy) or denied (the person).
            _ => Access::Denied,
        }
    }

    /// Whether this app may use the microphone, as the system's privacy settings have it.
    #[must_use]
    pub fn mic_access() -> Access {
        // SAFETY: a constant of AVFoundation, which is linked.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        access(unsafe { AVMediaTypeAudio })
    }

    /// Whether this app may use the camera, as the system's privacy settings have it.
    #[must_use]
    pub fn camera_access() -> Access {
        // SAFETY: a constant of AVFoundation, which is linked.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        access(unsafe { AVMediaTypeVideo })
    }

    /// The cameras the system lists, the default one first.
    #[must_use]
    pub fn cameras() -> Vec<CameraInfo> {
        let Some(device) = AnyClass::get(c"AVCaptureDevice") else {
            return Vec::new();
        };
        let info = |d: &AnyObject| {
            // SAFETY: an `AVCaptureDevice`'s `uniqueID` and `localizedName` are strings.
            let (id, name): (Retained<NSString>, Retained<NSString>) =
                // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
                unsafe { (msg_send![d, uniqueID], msg_send![d, localizedName]) };
            CameraInfo {
                id: id.to_string(),
                name: name.to_string(),
            }
        };
        // SAFETY: both class methods take a media type; one answers an array of devices, the
        // other a device or nil.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let (all, first): (Retained<NSArray<AnyObject>>, Option<Retained<AnyObject>>) = unsafe {
            (
                msg_send![device, devicesWithMediaType: AVMediaTypeVideo],
                msg_send![device, defaultDeviceWithMediaType: AVMediaTypeVideo],
            )
        };
        let mut out: Vec<CameraInfo> = first.iter().map(|d| info(d)).collect();
        for d in all.iter() {
            let d = info(&d);
            if !out.contains(&d) {
                out.push(d);
            }
        }
        out
    }

    /// What the frame receiver keeps.
    struct Ivars {
        frames: Frames,
    }

    define_class!(
        // SAFETY: `NSObject` has no subclassing requirements, and `Receiver` has no `Drop`.
        #[unsafe(super(NSObject))]
        #[name = "SongbirdCameraFrames"]
        #[ivars = Ivars]
        struct Receiver;

        impl Receiver {
            /// `AVCaptureVideoDataOutputSampleBufferDelegate`: one frame, on the camera's queue.
            #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
            fn frame(&self, _output: *mut AnyObject, buffer: *mut c_void, _connection: *mut AnyObject) {
                // SAFETY: `buffer` is the sample buffer AVFoundation hands its delegate; its
                // image buffer is locked for reading while the bytes are borrowed, and they
                // are `stride * height` long as CoreVideo says.
                unsafe {
                    let image = CMSampleBufferGetImageBuffer(buffer);
                    if image.is_null() || CVPixelBufferLockBaseAddress(image, READ_ONLY) != 0 {
                        return;
                    }
                    let base = CVPixelBufferGetBaseAddress(image);
                    let stride = CVPixelBufferGetBytesPerRow(image);
                    let width = u32::try_from(CVPixelBufferGetWidth(image)).unwrap_or(0);
                    let height = CVPixelBufferGetHeight(image);
                    if let (false, Ok(stride32), Ok(height32)) =
                        (base.is_null(), u32::try_from(stride), u32::try_from(height))
                        && width > 0
                        && height32 > 0
                    {
                        let bytes = std::slice::from_raw_parts(base, stride * height);
                        (self.ivars().frames)(width, height32, bytes, stride32);
                    }
                    CVPixelBufferUnlockBaseAddress(image, READ_ONLY);
                }
            }
        }

        unsafe impl NSObjectProtocol for Receiver {}
    );

    impl Receiver {
        fn new(frames: Frames) -> Retained<Self> {
            let this = Self::alloc().set_ivars(Ivars { frames });
            // SAFETY: `NSObject`'s `init`.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            unsafe { msg_send![super(this), init] }
        }
    }

    /// A capture session handed to the thread that starts or stops it.
    struct Session(Retained<AnyObject>);

    // SAFETY: `AVCaptureSession` may be started and stopped from any thread; Apple asks for
    // it off the main one, since both block.
    unsafe impl Send for Session {}

    /// A camera being captured. Dropping it stops the capture.
    pub struct Camera {
        session: Retained<AnyObject>,
        _receiver: Retained<Receiver>,
    }

    impl Camera {
        /// Starts capturing camera `id` (the default one with `None`) as 32-bit BGRA, 1280 by
        /// 720 where the camera can. The system asks the person the first time. `None` when
        /// there is no such camera or it can't be opened.
        #[must_use]
        pub fn start(id: Option<&str>, frames: Frames) -> Option<Self> {
            let device_class = AnyClass::get(c"AVCaptureDevice")?;
            // SAFETY: every message below is AVFoundation's documented capture set-up, sent
            // to the class or object it belongs to with the argument types it declares.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            unsafe {
                let device: Option<Retained<AnyObject>> = match id {
                    Some(id) => {
                        msg_send![device_class, deviceWithUniqueID: &*NSString::from_str(id)]
                    }
                    None => msg_send![device_class, defaultDeviceWithMediaType: AVMediaTypeVideo],
                };
                let device = device?;
                let input: Option<Retained<AnyObject>> = msg_send![
                    AnyClass::get(c"AVCaptureDeviceInput")?,
                    deviceInputWithDevice: &*device,
                    error: std::ptr::null_mut::<*mut AnyObject>(),
                ];
                let input = input?;
                let (session, output, receiver) = pipeline(frames)?;
                let fits: bool = msg_send![&*session, canAddInput: &*input];
                if !fits {
                    return None;
                }
                let () = msg_send![&*session, addInput: &*input];
                let fits: bool = msg_send![&*session, canAddOutput: &*output];
                if !fits {
                    return None;
                }
                let () = msg_send![&*session, addOutput: &*output];
                let starting = Session(session.clone());
                std::thread::spawn(move || {
                    let starting = starting;
                    let () = msg_send![&*starting.0, startRunning];
                });
                Some(Self {
                    session,
                    _receiver: receiver,
                })
            }
        }
    }

    impl Drop for Camera {
        fn drop(&mut self) {
            let stopping = Session(self.session.clone());
            std::thread::spawn(move || {
                let stopping = stopping;
                // SAFETY: `-[AVCaptureSession stopRunning]`, which blocks until the camera is
                // off.
                // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
                let () = unsafe { msg_send![&*stopping.0, stopRunning] };
            });
        }
    }

    /// A capture session with its frame output and the receiver the frames go to, before any
    /// camera is put in.
    ///
    /// # Safety
    /// AVFoundation must be linked.
    unsafe fn pipeline(
        frames: Frames,
    ) -> Option<(Retained<AnyObject>, Retained<AnyObject>, Retained<Receiver>)> {
        // SAFETY: AVFoundation's documented set-up of a session and a video data output.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe {
            let session: Retained<AnyObject> = msg_send![AnyClass::get(c"AVCaptureSession")?, new];
            let fits: bool =
                msg_send![&*session, canSetSessionPreset: AVCaptureSessionPreset1280x720];
            if fits {
                let () = msg_send![&*session, setSessionPreset: AVCaptureSessionPreset1280x720];
            }
            let output: Retained<AnyObject> =
                msg_send![AnyClass::get(c"AVCaptureVideoDataOutput")?, new];
            let format = NSNumber::new_u32(BGRA);
            let settings = NSDictionary::<NSString, NSNumber>::from_slices(
                &[kCVPixelBufferPixelFormatTypeKey],
                &[&*format],
            );
            let () = msg_send![&*output, setVideoSettings: &*settings];
            let () = msg_send![&*output, setAlwaysDiscardsLateVideoFrames: true];
            let queue = Retained::from_raw(dispatch_queue_create(
                c"chat.songbird.camera".as_ptr(),
                std::ptr::null(),
            ))?;
            let receiver = Receiver::new(frames);
            let () = msg_send![&*output, setSampleBufferDelegate: &*receiver, queue: &*queue];
            Some((session, output, receiver))
        }
    }

    #[cfg(test)]
    mod tests {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicU32, Ordering};

        use super::*;

        #[link(name = "CoreVideo", kind = "framework")]
        unsafe extern "C" {
            fn CVPixelBufferCreate(
                allocator: *const c_void,
                width: usize,
                height: usize,
                format: u32,
                attributes: *const c_void,
                out: *mut *mut c_void,
            ) -> i32;
            fn CVPixelBufferRelease(buffer: *mut c_void);
        }

        #[link(name = "CoreMedia", kind = "framework")]
        unsafe extern "C" {
            fn CMVideoFormatDescriptionCreateForImageBuffer(
                allocator: *const c_void,
                image: *mut c_void,
                out: *mut *mut c_void,
            ) -> i32;
            fn CMSampleBufferCreateReadyWithImageBuffer(
                allocator: *const c_void,
                image: *mut c_void,
                format: *mut c_void,
                timing: *const Timing,
                out: *mut *mut c_void,
            ) -> i32;
        }

        #[link(name = "CoreFoundation", kind = "framework")]
        unsafe extern "C" {
            fn CFRelease(object: *const c_void);
        }

        /// `CMTime`.
        #[repr(C)]
        struct Time {
            value: i64,
            timescale: i32,
            flags: u32,
            epoch: i64,
        }

        /// `CMSampleTimingInfo`.
        #[repr(C)]
        struct Timing {
            duration: Time,
            presentation: Time,
            decode: Time,
        }

        #[test]
        fn the_system_answers_about_access_and_cameras() {
            // Whatever the answers are on this machine, asking must not fail or prompt.
            let _mic = mic_access();
            let _camera = camera_access();
            let _cameras = cameras();
        }

        #[test]
        fn a_frame_reaches_the_receiver_as_bgra() {
            let seen = Arc::new(AtomicU32::new(0));
            let frames: Frames = {
                let seen = Arc::clone(&seen);
                Box::new(move |width, height, bytes, stride| {
                    assert!(stride >= width * 4);
                    assert_eq!(bytes.len(), usize::try_from(stride * height).unwrap());
                    seen.store(width * 10_000 + height, Ordering::SeqCst);
                })
            };
            // SAFETY: the session, output and receiver are built as the capture builds them;
            // the frame is a real pixel buffer in a real sample buffer, released after use.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            unsafe {
                let (_session, _output, receiver) = pipeline(frames).expect("AVFoundation");
                let mut image = std::ptr::null_mut();
                assert_eq!(
                    CVPixelBufferCreate(
                        std::ptr::null(),
                        64,
                        48,
                        BGRA,
                        std::ptr::null(),
                        &mut image
                    ),
                    0
                );
                let mut format = std::ptr::null_mut();
                assert_eq!(
                    CMVideoFormatDescriptionCreateForImageBuffer(
                        std::ptr::null(),
                        image,
                        &mut format
                    ),
                    0
                );
                let at = || Time {
                    value: 0,
                    timescale: 30,
                    flags: 1,
                    epoch: 0,
                };
                let timing = Timing {
                    duration: at(),
                    presentation: at(),
                    decode: at(),
                };
                let mut sample = std::ptr::null_mut();
                assert_eq!(
                    CMSampleBufferCreateReadyWithImageBuffer(
                        std::ptr::null(),
                        image,
                        format,
                        &timing,
                        &mut sample,
                    ),
                    0
                );
                let nobody: *mut AnyObject = std::ptr::null_mut();
                let () = msg_send![
                    &*receiver,
                    captureOutput: nobody,
                    didOutputSampleBuffer: sample,
                    fromConnection: nobody,
                ];
                CFRelease(sample.cast_const());
                CFRelease(format.cast_const());
                CVPixelBufferRelease(image);
            }
            assert_eq!(seen.load(Ordering::SeqCst), 64 * 10_000 + 48);
        }
    }
}
