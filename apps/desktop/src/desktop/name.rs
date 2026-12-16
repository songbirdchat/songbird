//! What this computer is called, as this account's other devices show it when a call moves
//! here or away ("Moved to Radu's MacBook", D-0319): the name the person gave the computer in
//! its own settings. macOS: the Computer Name of Sharing settings; Windows: the PC's name;
//! Linux: the pretty hostname systemd keeps, else the hostname.

/// This computer's name, read once at startup: `None` when the system doesn't say.
#[must_use]
pub fn this_computer() -> Option<String> {
    #[cfg(feature = "dev-tls")]
    if let Some(name) = std::env::var("SONGBIRD_DEVICE_NAME")
        .ok()
        .filter(|n| !n.trim().is_empty())
    {
        // Two development copies on one computer tell themselves apart.
        return Some(name.trim().to_owned());
    }
    imp::name()
        .map(|n| n.trim().to_owned())
        .filter(|n| !n.is_empty())
}

#[cfg(target_os = "macos")]
mod imp {
    /// The Computer Name, as the person typed it in Sharing settings ("Radu's MacBook Pro"),
    /// not the network's "Radus-MacBook-Pro": System Configuration's own reader of it.
    pub fn name() -> Option<String> {
        let out = std::process::Command::new("/usr/sbin/scutil")
            .args(["--get", "ComputerName"])
            .output()
            .ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    }
}

#[cfg(target_os = "windows")]
mod imp {
    /// The PC's name, as Settings → System → About shows it.
    pub fn name() -> Option<String> {
        std::env::var("COMPUTERNAME").ok()
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod imp {
    /// systemd's pretty hostname ("Radu's ThinkPad"), set by GNOME's and KDE's About pages,
    /// else the hostname.
    pub fn name() -> Option<String> {
        let pretty = std::fs::read_to_string("/etc/machine-info")
            .ok()
            .and_then(|info| {
                info.lines().find_map(|line| {
                    let value = line.strip_prefix("PRETTY_HOSTNAME=")?;
                    let value = value.trim().trim_matches('"').trim_matches('\'');
                    (!value.is_empty()).then(|| value.to_owned())
                })
            });
        pretty.or_else(|| {
            std::fs::read_to_string("/proc/sys/kernel/hostname")
                .or_else(|_| std::fs::read_to_string("/etc/hostname"))
                .ok()
        })
    }
}
