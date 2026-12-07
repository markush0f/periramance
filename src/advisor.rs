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

pub fn is_protected(proc: &ProcessEntry, self_pid: u32) -> bool {
    if proc.pid <= 1 || proc.pid == self_pid {
        return true;
    }

    if let Some(uid) = proc.uid
        && uid < 1000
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

    fn make_proc(pid: u32, name: &str, uid: Option<u32>) -> ProcessEntry {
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
            uid,
            is_zombie: false,
            status_label: "Activo".to_string(),
            has_exe: true,
        }
    }

    #[test]
    fn protects_critical_and_system_processes() {
        assert!(is_protected(&make_proc(1, "systemd", Some(0)), 5000));
        assert!(is_protected(&make_proc(100, "kwin_wayland", Some(1000)), 5000));
        assert!(is_protected(&make_proc(5000, "periramance", Some(1000)), 5000));
        assert!(is_protected(&make_proc(200, "root_daemon", Some(0)), 5000));
        assert!(!is_protected(&make_proc(300, "firefox", Some(1000)), 5000));
    }
}
