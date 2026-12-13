use crate::monitor::ProcessEntry;

const PROTECTED_NAMES: &[&str] = &[
    "systemd",
    "init",
    "dbus-daemon",
    "dbus-broker",
    "pipewire",
    "wireplumber",
    "pulseaudio",
    "networkmanager",
    "wpa_supplicant",
    "login",
    "sshd",
    "gdm",
    "gdm-session-worker",
    "sddm",
    "lightdm",
    "xorg",
    "xwayland",
    "sway",
    "hyprland",
    "gnome-shell",
    "kwin_wayland",
    "kwin_x11",
    "plasmashell",
    "mutter",
    "waybar",
    "polkitd",
    "udevd",
    "systemd-journald",
    "systemd-udevd",
    "systemd-logind",
    "xdg-desktop-portal",
    // Windows critical system processes
    "system",
    "system idle process",
    "registry",
    "memory compression",
    "secure system",
    "ntoskrnl.exe",
    "smss.exe",
    "csrss.exe",
    "wininit.exe",
    "services.exe",
    "lsass.exe",
    "lsaiso.exe",
    "winlogon.exe",
    "svchost.exe",
    "dwm.exe",
    "fontdrvhost.exe",
    "msmpeng.exe",
    "audiodg.exe",
    "explorer.exe",
    "sihost.exe",
    "taskhostw.exe",
    "ctfmon.exe",
    "runtimebroker.exe",
    "spoolsv.exe",
    "wlanext.exe",
    "wudfhost.exe",
];

const KERNEL_PREFIXES: &[&str] = &[
    "kworker",
    "ksoftirqd",
    "migration",
    "rcu_",
    "kthreadd",
    "watchdog",
    "cpuhp",
    "kswapd",
];

fn is_system_uid(uid: &str) -> bool {
    if let Ok(numeric) = uid.parse::<u32>() {
        return numeric < 1000;
    }
    // Windows well-known system / service / DWM SIDs
    matches!(uid, "S-1-5-18" | "S-1-5-19" | "S-1-5-20")
        || uid.starts_with("S-1-5-80-")
        || uid.starts_with("S-1-5-90-")
}

pub fn is_protected(proc: &ProcessEntry, self_pid: u32) -> bool {
    if proc.pid <= 1 || proc.pid == self_pid {
        return true;
    }
    #[cfg(target_os = "windows")]
    if proc.pid == 4 {
        return true;
    }

    if let Some(uid) = proc.uid.as_deref()
        && is_system_uid(uid)
    {
        return true;
    }

    let lower = proc.name.to_ascii_lowercase();
    if KERNEL_PREFIXES.iter().any(|p| lower.starts_with(p)) {
        return true;
    }
    if PROTECTED_NAMES.iter().any(|&p| lower == p) {
        return true;
    }

    if !proc.has_exe && !proc.is_zombie {
        return true;
    }

    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_proc(pid: u32, name: &str, uid: Option<&str>) -> ProcessEntry {
        ProcessEntry {
            pid,
            name: name.to_string(),
            group_name: name.to_string(),
            display_name: name.to_string(),
            detail: format!("/usr/bin/{name}"),
            cmd_line: format!("/usr/bin/{name}"),
            cwd: "/home/user".to_string(),
            run_time_secs: 60,
            cpu_usage: 10.0,
            gpu_percent: 0.0,
            gpu_vram_bytes: 0,
            memory_bytes: 100 * 1024 * 1024,
            disk_read_bytes: 0,
            disk_written_bytes: 0,
            uid: uid.map(str::to_string),
            is_zombie: false,
            status_label: "Activo".to_string(),
            has_exe: true,
        }
    }

    #[test]
    fn protects_critical_and_system_processes() {
        assert!(is_protected(&make_proc(1, "systemd", Some("0")), 5000));
        assert!(is_protected(
            &make_proc(100, "kwin_wayland", Some("1000")),
            5000
        ));
        assert!(is_protected(
            &make_proc(5000, "periramance", Some("1000")),
            5000
        ));
        assert!(is_protected(
            &make_proc(200, "root_daemon", Some("0")),
            5000
        ));
        assert!(!is_protected(&make_proc(300, "firefox", Some("1000")), 5000));
    }

    #[test]
    fn protects_windows_critical_and_system_sids() {
        assert!(is_protected(
            &make_proc(600, "csrss.exe", Some("S-1-5-18")),
            5000
        ));
        assert!(is_protected(
            &make_proc(900, "dwm.exe", Some("S-1-5-90-0-1")),
            5000
        ));
        assert!(is_protected(
            &make_proc(1200, "explorer.exe", Some("S-1-5-21-123-1001")),
            5000
        ));
        assert!(!is_protected(
            &make_proc(2400, "notepad.exe", Some("S-1-5-21-123-1001")),
            5000
        ));
    }
}
