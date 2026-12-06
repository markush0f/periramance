use crate::monitor::{ProcessEntry, SystemSnapshot, format_bytes};

const HIGH_RAM_BYTES: u64 = 300 * 1024 * 1024; // 300 MiB
const HIGH_RAM_PERCENT: f32 = 5.0;
const HIGH_CPU_PERCENT: f32 = 25.0;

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

#[derive(Clone, Debug)]
pub struct SuggestedProcess {
    pub process: ProcessEntry,
    pub reason: String,
    pub impact_score: f32,
}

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

    // Processes without an executable path on Linux are almost always kernel threads.
    if !proc.has_exe && !proc.is_zombie {
        return true;
    }

    false
}

pub fn suggest_closable(snapshot: &SystemSnapshot) -> Vec<SuggestedProcess> {
    let total_mem = snapshot.total_memory.max(1) as f64;
    let mut suggestions = Vec::new();

    for proc in &snapshot.processes {
        if is_protected(proc, snapshot.self_pid) {
            continue;
        }

        // Only suggest processes owned by the current user when UID is known.
        if let (Some(cur_uid), Some(proc_uid)) = (snapshot.current_uid, proc.uid)
            && cur_uid != proc_uid
        {
            continue;
        }

        let mem_pct = (proc.memory_bytes as f64 / total_mem * 100.0) as f32;
        let high_ram = proc.memory_bytes >= HIGH_RAM_BYTES || mem_pct >= HIGH_RAM_PERCENT;
        let high_cpu = proc.cpu_usage >= HIGH_CPU_PERCENT;

        if !high_ram && !high_cpu && !proc.is_zombie {
            continue;
        }

        let mut reasons = Vec::new();
        if proc.is_zombie {
            reasons.push("Proceso zombie".to_string());
        }
        if high_ram {
            reasons.push(format!("RAM alta ({})", format_bytes(proc.memory_bytes)));
        }
        if high_cpu {
            reasons.push(format!("CPU alta ({:.1}%)", proc.cpu_usage));
        }

        let impact_score = mem_pct + proc.cpu_usage + if proc.is_zombie { 5.0 } else { 0.0 };
        suggestions.push(SuggestedProcess {
            process: proc.clone(),
            reason: reasons.join(" · "),
            impact_score,
        });
    }

    suggestions.sort_by(|a, b| {
        b.impact_score
            .partial_cmp(&a.impact_score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    suggestions
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_proc(
        pid: u32,
        name: &str,
        cpu: f32,
        mem_mb: u64,
        uid: Option<u32>,
        is_zombie: bool,
    ) -> ProcessEntry {
        ProcessEntry {
            pid,
            name: name.to_string(),
            cpu_usage: cpu,
            memory_bytes: mem_mb * 1024 * 1024,
            uid,
            is_zombie,
            status_label: if is_zombie { "Zombie" } else { "Activo" }.to_string(),
            has_exe: true,
        }
    }

    fn base_snapshot(processes: Vec<ProcessEntry>) -> SystemSnapshot {
        SystemSnapshot {
            global_cpu: 20.0,
            per_core_cpu: vec![20.0],
            load_avg: (0.5, 0.5, 0.5),
            gpu: None,
            used_memory: 4 * 1024 * 1024 * 1024,
            total_memory: 16 * 1024 * 1024 * 1024,
            used_swap: 0,
            total_swap: 0,
            disks: vec![],
            processes,
            current_uid: Some(1000),
            self_pid: 5000,
        }
    }

    #[test]
    fn never_suggests_protected_or_system_processes() {
        let snap = base_snapshot(vec![
            make_proc(1, "systemd", 50.0, 1024, Some(0), false),
            make_proc(100, "kwin_wayland", 40.0, 900, Some(1000), false),
            make_proc(5000, "periramance", 60.0, 800, Some(1000), false),
            make_proc(200, "root_heavy", 80.0, 2000, Some(0), false),
            make_proc(300, "other_user_app", 80.0, 2000, Some(1001), false),
        ]);

        assert!(suggest_closable(&snap).is_empty());
    }

    #[test]
    fn suggests_and_ranks_heavy_user_processes() {
        let snap = base_snapshot(vec![
            make_proc(101, "light_app", 1.0, 50, Some(1000), false),
            make_proc(102, "chrome", 10.0, 1200, Some(1000), false),
            make_proc(103, "heavy_build", 65.0, 500, Some(1000), false),
            make_proc(104, "defunct_child", 0.0, 0, Some(1000), true),
        ]);

        let suggested = suggest_closable(&snap);
        let names: Vec<&str> = suggested.iter().map(|s| s.process.name.as_str()).collect();
        assert_eq!(names, vec!["heavy_build", "chrome", "defunct_child"]);
        assert!(suggested[0].reason.contains("CPU alta"));
        assert!(suggested[1].reason.contains("RAM alta"));
        assert!(suggested[2].reason.contains("Zombie") || suggested[2].reason.contains("zombie"));
    }
}
