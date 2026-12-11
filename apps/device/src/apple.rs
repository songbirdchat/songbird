//! macOS: the Keychain, LocalAuthentication, passkeys, the Dock's icon and screen capture
//! (D-0172).
//!
//! `unsafe` here: Objective-C messages to `LAContext` (objc2 marks every framework method
//! unsafe); each block says why it holds.

#![allow(
    unsafe_code,
    reason = "D-0172: LocalAuthentication through objc2; each block says why it holds"
)]

use std::sync::Mutex;

use block2::RcBlock;
use objc2::{rc::Retained, runtime::Bool};
use objc2_foundation::{NSError, NSString};
use objc2_local_authentication::{LABiometryType, LAContext, LAPolicy};
use security_framework::access_control::{ProtectionMode, SecAccessControl};
use security_framework::passwords::{
    PasswordOptions, delete_generic_password_options, generic_password,
    set_generic_password_options,
};
use zeroize::Zeroizing;

use crate::{
    biometrics::{Done, Failure, Kind},
    secure::{Error, fresh},
};

const SERVICE: &str = "chat.songbird.app";
const ACCOUNT: &str = "vault";
/// `errSecItemNotFound`.
const NOT_FOUND: i32 = -25300;
/// `errSecMissingEntitlement`: the data-protection keychain needs the signed app's
/// application identifier, which an unsigned or ad-hoc signed build doesn't have.
const MISSING_ENTITLEMENT: i32 = -34018;

/// The vault key's item in the login keychain (local, unlocked with the session, never synced).
fn login() -> PasswordOptions {
    let mut o = PasswordOptions::new_generic_password(SERVICE, ACCOUNT);
    o.set_access_synchronized(Some(false));
    o
}

/// The vault key's item in the data-protection keychain, as on iOS: this device only, readable
/// after the first unlock, never synced or backed up. `make` adds the item's protection, which
/// is set when it is written and isn't part of a search.
fn protected(make: bool) -> PasswordOptions {
    let mut o = PasswordOptions::new_generic_password(SERVICE, ACCOUNT);
    o.use_protected_keychain();
    if make
        && let Ok(access) = SecAccessControl::create_with_protection(
            Some(ProtectionMode::AccessibleAfterFirstUnlockThisDeviceOnly),
            0,
        )
    {
        o.set_access_control(access);
    }
    o
}

fn key_of(bytes: Vec<u8>) -> Result<Zeroizing<[u8; 32]>, Error> {
    let bytes = Zeroizing::new(bytes);
    let k: [u8; 32] = bytes.as_slice().try_into().map_err(|_| Error::Refused)?;
    Ok(Zeroizing::new(k))
}

/// The vault key: in the data-protection keychain where the signed app may use it (PHX-M6),
/// moved there from the login keychain the first time; in the login keychain for a build
/// without the entitlement. A failed read never makes a new key.
pub(crate) fn vault_key() -> Result<Zeroizing<[u8; 32]>, Error> {
    match generic_password(protected(false)) {
        Ok(v) => key_of(v),
        Err(e) if e.code() == MISSING_ENTITLEMENT => login_key(),
        Err(e) if e.code() == NOT_FOUND => {
            // Kept in the login keychain by an earlier build: moved, then removed there once
            // the new item reads back the same.
            match generic_password(login()) {
                Ok(v) => {
                    let k = key_of(v)?;
                    let kept = set_generic_password_options(&k[..], protected(true)).is_ok()
                        && generic_password(protected(false))
                            .is_ok_and(|back| Zeroizing::new(back).as_slice() == &k[..]);
                    if kept {
                        let _ = delete_generic_password_options(login());
                    }
                    Ok(k)
                }
                Err(e) if e.code() == NOT_FOUND => {
                    let k = fresh()?;
                    set_generic_password_options(&k[..], protected(true))
                        .map_err(|_| Error::Unavailable)?;
                    Ok(k)
                }
                Err(_) => Err(Error::Unavailable),
            }
        }
        Err(_) => Err(Error::Unavailable),
    }
}

/// The login keychain's key, made there when there is none.
fn login_key() -> Result<Zeroizing<[u8; 32]>, Error> {
    match generic_password(login()) {
        Ok(v) => key_of(v),
        Err(e) if e.code() == NOT_FOUND => {
            let k = fresh()?;
            set_generic_password_options(&k[..], login()).map_err(|_| Error::Unavailable)?;
            Ok(k)
        }
        Err(_) => Err(Error::Unavailable),
    }
}

pub(crate) fn biometrics() -> Option<Kind> {
    // SAFETY: a fresh context, used on this thread only; `canEvaluatePolicy` has no side effect.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let ctx = unsafe { LAContext::new() };
    // SAFETY: as above.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    unsafe { ctx.canEvaluatePolicy_error(LAPolicy::DeviceOwnerAuthenticationWithBiometrics) }
        .ok()?;
    // SAFETY: as above; read after `canEvaluatePolicy`, as the documentation asks.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    match unsafe { ctx.biometryType() } {
        LABiometryType::FaceID => Some(Kind::FaceId),
        LABiometryType::TouchID => Some(Kind::TouchId),
        LABiometryType::OpticID => Some(Kind::OpticId),
        _ => None,
    }
}

pub(crate) fn authenticate(reason: &str, done: Done) {
    // SAFETY: a fresh context.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    let ctx = unsafe { LAContext::new() };
    // The system offers its own "Enter passcode" fallback otherwise; the app's passcode is the
    // fallback here, so the button is hidden (an empty title).
    // SAFETY: setting a property on our own context.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    unsafe { ctx.setLocalizedFallbackTitle(Some(&NSString::from_str(""))) };
    // The reply holds the context: it must live until the reply, and the framework holds the
    // reply until then.
    let keep: Retained<LAContext> = ctx.clone();
    let done = Mutex::new(Some(done));
    let reply = RcBlock::new(move |ok: Bool, err: *mut NSError| {
        let _alive = &keep;
        let result = if ok.as_bool() {
            Ok(())
        } else {
            // SAFETY: the framework passes a valid error or null, alive for this call.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            let code = unsafe { err.as_ref() }.map_or(0, NSError::code);
            Err(match code {
                -1 => Failure::NotRecognised,
                -2 | -3 | -4 | -9 => Failure::Cancelled,
                _ => Failure::Unavailable,
            })
        };
        if let Some(d) = done.lock().ok().and_then(|mut d| d.take()) {
            d(result);
        }
    });
    let reason = if reason.is_empty() {
        "unlock Songbird"
    } else {
        reason
    };
    // SAFETY: the reply keeps the context alive until it runs; the reason is non-empty, as
    // the method requires; the block is `Send`-safe (it only touches a Mutex and a `Send`
    // callback).
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    unsafe {
        ctx.evaluatePolicy_localizedReason_reply(
            LAPolicy::DeviceOwnerAuthenticationWithBiometrics,
            &NSString::from_str(reason),
            &reply,
        );
    }
}

/// Runs `f` on the main thread, where AppKit takes calls: a call from another thread is queued
/// on the main queue; one already on the main thread runs at once.
pub(crate) fn on_main(f: impl FnOnce(objc2::MainThreadMarker) + Send + 'static) {
    if let Some(mtm) = objc2::MainThreadMarker::new() {
        return f(mtm);
    }
    dispatch2::DispatchQueue::main().exec_async(move || {
        if let Some(mtm) = objc2::MainThreadMarker::new() {
            f(mtm);
        }
    });
}

/// macOS: every window of the app out of screen capture, or back in.
#[cfg(target_os = "macos")]
pub(crate) fn protect_windows(on: bool) {
    use objc2_app_kit::{NSApplication, NSWindowSharingType};
    on_main(move |mtm| {
        let sharing = if on {
            NSWindowSharingType::None
        } else {
            NSWindowSharingType::ReadOnly
        };
        let windows = NSApplication::sharedApplication(mtm).windows();
        for i in 0..windows.count() {
            windows.objectAtIndex(i).setSharingType(sharing);
        }
    });
}
// ---------------------------------------------------------------- passkeys (D-0177)

pub(crate) mod passkeys {
    use std::cell::RefCell;

    use objc2::{
        AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
        rc::Retained, runtime::AnyObject,
    };
    use objc2_authentication_services::{
        ASAuthorizationController, ASAuthorizationPlatformPublicKeyCredentialDescriptor,
        ASAuthorizationPlatformPublicKeyCredentialProvider, ASAuthorizationRequest,
    };
    use objc2_foundation::{NSArray, NSData, NSError, NSObject, NSString};

    use crate::passkeys::{AssertDone, Assertion, CreateDone, Created, Failure};

    enum Done {
        Create(CreateDone),
        Assert(AssertDone),
    }

    pub(crate) struct Ivars {
        done: RefCell<Option<Done>>,
    }

    thread_local! {
        static LIVE: RefCell<Vec<(Retained<Delegate>, Retained<ASAuthorizationController>)>> =
            const { RefCell::new(Vec::new()) };
    }

    fn data(obj: &AnyObject, sel: objc2::runtime::Sel) -> Vec<u8> {
        // SAFETY: the credential's documented `NSData` properties, looked up by selector.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let d: Option<Retained<NSData>> = unsafe { msg_send![obj, performSelector: sel] };
        d.map(|d| d.to_vec()).unwrap_or_default()
    }

    define_class!(
        // SAFETY: a plain NSObject; the controller calls it on the main thread.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "SongbirdPasskeyDelegate"]
        #[ivars = Ivars]
        pub(crate) struct Delegate;

        impl Delegate {
            #[unsafe(method(authorizationController:didCompleteWithAuthorization:))]
            fn done_ok(&self, _c: &ASAuthorizationController, auth: &AnyObject) {
                // SAFETY: `credential` of the ASAuthorization handed over.
                let cred: Retained<AnyObject> = unsafe { msg_send![auth, credential] };
                let id = data(&cred, objc2::sel!(credentialID));
                let client = data(&cred, objc2::sel!(rawClientDataJSON));
                match self.ivars().done.borrow_mut().take() {
                    Some(Done::Create(d)) => d(Ok(Created {
                        credential_id: id,
                        client_data_json: client,
                        attestation_object: data(&cred, objc2::sel!(rawAttestationObject)),
                    })),
                    Some(Done::Assert(d)) => d(Ok(Assertion {
                        credential_id: id,
                        authenticator_data: data(&cred, objc2::sel!(rawAuthenticatorData)),
                        client_data_json: client,
                        signature: data(&cred, objc2::sel!(signature)),
                    })),
                    None => {}
                }
            }

            #[unsafe(method(authorizationController:didCompleteWithError:))]
            fn done_err(&self, _c: &ASAuthorizationController, err: &NSError) {
                // ASAuthorizationErrorCanceled is 1001.
                let f = if err.code() == 1001 {
                    Failure::Cancelled
                } else {
                    Failure::NotAllowed
                };
                match self.ivars().done.borrow_mut().take() {
                    Some(Done::Create(d)) => d(Err(f)),
                    Some(Done::Assert(d)) => d(Err(f)),
                    None => {}
                }
            }

            #[unsafe(method_id(presentationAnchorForAuthorizationController:))]
            fn anchor(&self, _c: &ASAuthorizationController) -> Retained<AnyObject> {
                window()
            }
        }
    );

    /// The window the system's sheet shows over.
    fn window() -> Retained<AnyObject> {
        let mtm = MainThreadMarker::new().expect("main thread");
        let app = objc2_app_kit::NSApplication::sharedApplication(mtm);
        let w = app.keyWindow().or_else(|| app.mainWindow()).or_else(|| {
            let ws = app.windows();
            (ws.count() > 0).then(|| ws.objectAtIndex(0))
        });
        Retained::into_super(Retained::into_super(Retained::into_super(
            w.expect("a window"),
        )))
    }

    fn run(mtm: MainThreadMarker, request: Retained<ASAuthorizationRequest>, done: Done) {
        let delegate: Retained<Delegate> = {
            let this = Delegate::alloc(mtm).set_ivars(Ivars {
                done: RefCell::new(Some(done)),
            });
            // SAFETY: NSObject's designated initializer.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            unsafe { msg_send![super(this), init] }
        };
        // SAFETY: a controller for one request, its delegate and presentation provider ours,
        // both kept alive (LIVE) until the next request.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe {
            let controller = ASAuthorizationController::initWithAuthorizationRequests(
                ASAuthorizationController::alloc(),
                &NSArray::from_retained_slice(&[request]),
            );
            let _: () = msg_send![&*controller, setDelegate: &*delegate];
            let _: () = msg_send![&*controller, setPresentationContextProvider: &*delegate];
            controller.performRequests();
            LIVE.with_borrow_mut(|l| {
                l.retain(|(d, _)| d.ivars().done.borrow().is_some());
                l.push((delegate, controller));
            });
        }
    }

    fn provider(rp_id: &str) -> Retained<ASAuthorizationPlatformPublicKeyCredentialProvider> {
        // SAFETY: a provider for the relying party.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        unsafe {
            ASAuthorizationPlatformPublicKeyCredentialProvider::initWithRelyingPartyIdentifier(
                ASAuthorizationPlatformPublicKeyCredentialProvider::alloc(),
                &NSString::from_str(rp_id),
            )
        }
    }

    pub(crate) fn create(
        rp_id: &str,
        user_id: &[u8],
        name: &str,
        challenge: &[u8],
        done: CreateDone,
    ) {
        let (rp_id, user_id, name, challenge) = (
            rp_id.to_owned(),
            user_id.to_vec(),
            name.to_owned(),
            challenge.to_vec(),
        );
        super::on_main(move |mtm| {
            // SAFETY: a registration request from our provider.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            let req = unsafe {
                provider(&rp_id).createCredentialRegistrationRequestWithChallenge_name_userID(
                    &NSData::with_bytes(&challenge),
                    &NSString::from_str(&name),
                    &NSData::with_bytes(&user_id),
                )
            };
            run(mtm, Retained::into_super(req), Done::Create(done));
        });
    }

    pub(crate) fn assert(rp_id: &str, challenge: &[u8], allow: &[Vec<u8>], done: AssertDone) {
        let (rp_id, challenge, allow) = (rp_id.to_owned(), challenge.to_vec(), allow.to_vec());
        super::on_main(move |mtm| assert_on_main(mtm, &rp_id, &challenge, &allow, done));
    }

    fn assert_on_main(
        mtm: MainThreadMarker,
        rp_id: &str,
        challenge: &[u8],
        allow: &[Vec<u8>],
        done: AssertDone,
    ) {
        // SAFETY: an assertion request from our provider, its allowed credentials set before use.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let req = unsafe {
            let r = provider(rp_id)
                .createCredentialAssertionRequestWithChallenge(&NSData::with_bytes(challenge));
            if !allow.is_empty() {
                let list: Vec<_> = allow
                    .iter()
                    .map(|id| {
                        ASAuthorizationPlatformPublicKeyCredentialDescriptor::initWithCredentialID(
                            ASAuthorizationPlatformPublicKeyCredentialDescriptor::alloc(),
                            &NSData::with_bytes(id),
                        )
                    })
                    .collect();
                r.setAllowedCredentials(&NSArray::from_retained_slice(&list));
            }
            r
        };
        run(mtm, Retained::into_super(req), Done::Assert(done));
    }
}
// ---------------------------------------------------------------- the app's icon (D-0179)
/// macOS: the Dock's icon while the app runs.
#[cfg(target_os = "macos")]
pub(crate) mod icon {
    use objc2::AnyThread as _;
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::NSData;

    pub(crate) fn set(png: &'static [u8], done: crate::icon::Done) {
        super::on_main(move |mtm| {
            let Some(image) = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(png))
            else {
                return done(false);
            };
            // SAFETY: the setter is unsafe only because it may take `None`; this passes an image.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            unsafe { NSApplication::sharedApplication(mtm).setApplicationIconImage(Some(&image)) };
            done(true);
        });
    }
}
