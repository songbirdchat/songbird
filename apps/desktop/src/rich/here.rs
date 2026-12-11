//! Where this computer is: one fix, asked of the system when the person opens the location
//! sheet (D-0174). The system asks permission (while using the app only) at that moment.
//! Nothing tracks, nothing runs in the background, and the position goes only where the
//! person sends it.
//!
//! macOS reads CoreLocation here (`songbird-device` leaves macOS to the desktop); Windows and
//! Linux use `songbird-device`'s Geolocator and GeoClue.

use std::time::Duration;

use gpui_kit::AsyncApp;
use songbird_device::location::{Failure, Position};

/// How long a fix may take before the sheet says it isn't available.
const WAIT: Duration = Duration::from_secs(20);

/// One position of this computer, or why there is none. Call it from the main thread.
pub async fn fix(cx: &mut AsyncApp) -> Result<Position, Failure> {
    let (tell, told) = tokio::sync::oneshot::channel();
    let done: songbird_device::location::Done = Box::new(move |found| {
        let _gone = tell.send(found);
    });
    cx.update(move |_| current(done));
    let timer = cx.background_executor().timer(WAIT);
    futures_util::pin_mut!(told);
    futures_util::pin_mut!(timer);
    match futures_util::future::select(told, timer).await {
        futures_util::future::Either::Left((Ok(found), _)) => found,
        _ => Err(Failure::Unavailable),
    }
}

/// The settings page where the person allows Songbird to use the location, where the system
/// has one.
#[must_use]
pub const fn settings_url() -> Option<&'static str> {
    if cfg!(target_os = "macos") {
        Some("x-apple.systempreferences:com.apple.preference.security?Privacy_LocationServices")
    } else if cfg!(target_os = "windows") {
        Some("ms-settings:privacy-location")
    } else {
        None
    }
}

#[cfg(not(target_os = "macos"))]
fn current(done: songbird_device::location::Done) {
    songbird_device::location::current(done);
}

#[cfg(target_os = "macos")]
fn current(done: songbird_device::location::Done) {
    mac::current(done);
}

#[cfg(target_os = "macos")]
#[allow(
    unsafe_code,
    reason = "CoreLocation's calls are unsafe in objc2: each is a plain Objective-C message on \
              the main thread, to objects this module keeps alive"
)]
mod mac {
    use std::cell::{Cell, RefCell};

    use objc2::rc::Retained;
    use objc2::runtime::ProtocolObject;
    use objc2::{DefinedClass as _, MainThreadMarker, MainThreadOnly, define_class, msg_send};
    use objc2_core_location::{
        CLAuthorizationStatus, CLLocation, CLLocationManager, CLLocationManagerDelegate,
    };
    use objc2_foundation::{NSArray, NSError, NSObject, NSObjectProtocol};
    use songbird_device::location::{Done, Failure, Position};

    /// CoreLocation's `kCLErrorDenied`.
    const DENIED: isize = 1;

    pub struct Ivars {
        done: RefCell<Option<Done>>,
        /// The fix has been asked for (permission was there).
        asked: Cell<bool>,
    }

    define_class!(
        // SAFETY: NSObject has no subclassing requirements, and the class implements no Drop.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "SongbirdOneFix"]
        #[ivars = Ivars]
        pub struct OneFix;

        unsafe impl NSObjectProtocol for OneFix {}

        unsafe impl CLLocationManagerDelegate for OneFix {
            #[unsafe(method(locationManager:didUpdateLocations:))]
            fn did_update(&self, manager: &CLLocationManager, locations: &NSArray<CLLocation>) {
                let Some(last) = locations.lastObject() else {
                    return;
                };
                // SAFETY: plain getters of a location CoreLocation handed over.
                let (at, accuracy) = unsafe { (last.coordinate(), last.horizontalAccuracy()) };
                // SAFETY: the manager calling its delegate, on the main thread.
                unsafe { manager.stopUpdatingLocation() };
                self.answer(Ok(Position {
                    latitude: at.latitude,
                    longitude: at.longitude,
                    accuracy_m: accuracy.max(0.),
                }));
            }

            #[unsafe(method(locationManager:didFailWithError:))]
            fn did_fail(&self, _manager: &CLLocationManager, error: &NSError) {
                self.answer(Err(if error.code() == DENIED {
                    Failure::Denied
                } else {
                    Failure::Unavailable
                }));
            }

            #[unsafe(method(locationManagerDidChangeAuthorization:))]
            fn did_change(&self, manager: &CLLocationManager) {
                self.proceed(manager);
            }
        }
    );

    impl OneFix {
        fn new(done: Done, mtm: MainThreadMarker) -> Retained<Self> {
            let this = Self::alloc(mtm).set_ivars(Ivars {
                done: RefCell::new(Some(done)),
                asked: Cell::new(false),
            });
            // SAFETY: NSObject's `init` on a freshly allocated object.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            unsafe { msg_send![super(this), init] }
        }

        fn answer(&self, found: Result<Position, Failure>) {
            if let Some(done) = self.ivars().done.borrow_mut().take() {
                done(found);
            }
        }

        /// Asks permission when it was never asked; asks for the fix once it is given.
        fn proceed(&self, manager: &CLLocationManager) {
            // SAFETY: the manager's own state, on the main thread.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            let status = unsafe { manager.authorizationStatus() };
            if status == CLAuthorizationStatus::NotDetermined {
                // SAFETY: as above; the answer comes to `did_change`.
                // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
                unsafe { manager.requestWhenInUseAuthorization() };
            } else if status == CLAuthorizationStatus::Denied
                || status == CLAuthorizationStatus::Restricted
            {
                self.answer(Err(Failure::Denied));
            } else if !self.ivars().asked.replace(true) {
                // SAFETY: as above; the answer comes to `did_update` or `did_fail`.
                // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
                unsafe { manager.requestLocation() };
            }
        }
    }

    thread_local! {
        /// The manager and its delegate (which the manager holds weakly), kept until the next
        /// ask.
        static ASKING: RefCell<Option<(Retained<CLLocationManager>, Retained<OneFix>)>> =
            const { RefCell::new(None) };
    }

    pub fn current(done: Done) {
        let Some(mtm) = MainThreadMarker::new() else {
            done(Err(Failure::Unavailable));
            return;
        };
        // SAFETY: a class method with no arguments.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        if !unsafe { CLLocationManager::locationServicesEnabled_class() } {
            done(Err(Failure::Unavailable));
            return;
        }
        let delegate = OneFix::new(done, mtm);
        // SAFETY: a new manager on the main thread, whose delegate stays alive in `ASKING`.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let manager = unsafe { CLLocationManager::new() };
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe { manager.setDelegate(Some(ProtocolObject::from_ref(&*delegate))) };
        delegate.proceed(&manager);
        ASKING.with(|asking| {
            // The previous ask's pair, if any, is let go: its answer was given or abandoned.
            if let Some((old, _)) = asking.replace(Some((manager, delegate))) {
                // SAFETY: as above.
                // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
                unsafe {
                    old.stopUpdatingLocation();
                    old.setDelegate(None);
                }
            }
        });
    }
}
