//! Open at login (DT-8): a real login item, read from the system each time it is asked.
//!
//! - macOS: `SMAppService.mainApp` (macOS 13 and later), which needs the app to run from its
//!   bundle (Songbird.app): a bare binary has nothing the system can start;
//! - Windows: the `Run` key of the person's registry;
//! - Linux: an XDG autostart entry in `~/.config/autostart`.
//!
//! When the system refuses, the words it gives are said plainly; nothing is pretended.

/// Where the login item stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// Songbird opens at login.
    On,
    /// It doesn't.
    Off,
    /// It is registered, but the person has to allow it in the system's settings first.
    NeedsApproval,
    /// This copy of the app can't be a login item; the words say why.
    Unavailable(String),
}

impl Status {
    /// Whether the switch shows on.
    #[must_use]
    pub fn is_on(&self) -> bool {
        matches!(self, Status::On | Status::NeedsApproval)
    }
}

/// Where the login item stands now.
#[must_use]
pub fn status() -> Status {
    imp::status()
}

/// Makes Songbird open at login, or not. Answers where it then stands, or the system's
/// refusal.
pub fn set(on: bool) -> Result<Status, String> {
    imp::set(on)
}

/// Opens the system's own list of login items (where a pending one is allowed).
pub fn open_system_settings() {
    imp::open_system_settings();
}

/// What the development driver's `state` says.
#[cfg(feature = "dev-tls")]
#[must_use]
pub fn describe() -> String {
    format!("login={:?}", status())
}

#[cfg(target_os = "macos")]
#[allow(
    unsafe_code,
    reason = "SMAppService is sent Objective-C messages by name; objc2 marks every send unsafe"
)]
mod imp {
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2::{msg_send, sel};
    use objc2_foundation::{NSBundle, NSError};

    use super::Status;

    // SMAppService lives in ServiceManagement, which nothing else links.
    #[link(name = "ServiceManagement", kind = "framework")]
    unsafe extern "C" {}

    /// `SMAppService.mainApp`, when this macOS has it and the app runs from its bundle.
    fn service() -> Result<Retained<AnyObject>, String> {
        if NSBundle::mainBundle().bundleIdentifier().is_none() {
            return Err("Open at login works in the installed Songbird app.".to_owned());
        }
        let Some(class) = AnyClass::get(c"SMAppService") else {
            return Err("Open at login needs macOS 13 or later.".to_owned());
        };
        // SAFETY: `mainAppService` is a class property of SMAppService returning an object.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let service: Option<Retained<AnyObject>> = unsafe { msg_send![class, mainAppService] };
        service.ok_or_else(|| "macOS has no login item for Songbird.".to_owned())
    }

    pub fn status() -> Status {
        match service() {
            // SAFETY: `status` is an NSInteger property (SMAppServiceStatus).
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            Ok(service) => match unsafe { msg_send![&*service, status] } {
                1_isize => Status::On,
                2 => Status::NeedsApproval,
                _ => Status::Off,
            },
            Err(why) => Status::Unavailable(why),
        }
    }

    pub fn set(on: bool) -> Result<Status, String> {
        let service = service()?;
        // SAFETY: both are `- (BOOL)…AndReturnError:(NSError **)` methods of SMAppService.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let done: Result<(), Retained<NSError>> = unsafe {
            if on {
                msg_send![&*service, registerAndReturnError: _]
            } else {
                msg_send![&*service, unregisterAndReturnError: _]
            }
        };
        match done {
            Ok(()) => Ok(status()),
            // Registering one already pending approval says so as an error: it is where it
            // should be.
            Err(_) if on && status() == Status::NeedsApproval => Ok(Status::NeedsApproval),
            Err(e) => Err(e.localizedDescription().to_string()),
        }
    }

    pub fn open_system_settings() {
        let Some(class) = AnyClass::get(c"SMAppService") else {
            return;
        };
        if class.responds_to(sel!(openSystemSettingsLoginItems)) {
            // SAFETY: a class method taking nothing and returning nothing (macOS 13).
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            let () = unsafe { msg_send![class, openSystemSettingsLoginItems] };
        }
    }
}

#[cfg(target_os = "windows")]
mod imp {
    use std::process::Command;

    use super::Status;

    const KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    const VALUE: &str = "Songbird";

    pub fn status() -> Status {
        match Command::new("reg")
            .args(["query", KEY, "/v", VALUE])
            .output()
        {
            Ok(out) if out.status.success() => Status::On,
            Ok(_) => Status::Off,
            Err(e) => Status::Unavailable(e.to_string()),
        }
    }

    pub fn set(on: bool) -> Result<Status, String> {
        let out = if on {
            // nosemgrep: rust.lang.security.current-exe.current-exe
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let data = format!("\"{}\"", exe.display());
            Command::new("reg")
                .args(["add", KEY, "/v", VALUE, "/t", "REG_SZ", "/d", &data, "/f"])
                .output()
        } else {
            Command::new("reg")
                .args(["delete", KEY, "/v", VALUE, "/f"])
                .output()
        }
        .map_err(|e| e.to_string())?;
        if out.status.success() {
            Ok(status())
        } else {
            Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
        }
    }

    pub fn open_system_settings() {
        let _opened = Command::new("cmd")
            .args(["/C", "start", "ms-settings:startupapps"])
            .spawn();
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod imp {
    use std::path::PathBuf;

    use super::Status;

    fn entry() -> Option<PathBuf> {
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
        Some(
            config
                .join("autostart")
                .join(format!("{}.desktop", crate::core::config::APP_ID)),
        )
    }

    pub fn status() -> Status {
        match entry() {
            Some(path) if path.exists() => Status::On,
            Some(_) => Status::Off,
            None => Status::Unavailable("There is no home folder to start from.".to_owned()),
        }
    }

    pub fn set(on: bool) -> Result<Status, String> {
        let path = entry().ok_or("There is no home folder to start from.")?;
        if on {
            // nosemgrep: rust.lang.security.current-exe.current-exe
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let text = format!(
                "[Desktop Entry]\nType=Application\nName=Songbird\nExec=\"{}\"\nX-GNOME-Autostart-enabled=true\n",
                exe.display()
            );
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            std::fs::write(&path, text).map_err(|e| e.to_string())?;
        } else if path.exists() {
            std::fs::remove_file(&path).map_err(|e| e.to_string())?;
        }
        Ok(status())
    }

    pub fn open_system_settings() {}
}
