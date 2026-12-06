use std::collections::{HashSet, VecDeque};
use sysinfo::{
    CpuRefreshKind, Disks, MemoryRefreshKind, Pid, ProcessRefreshKind, ProcessStatus,
    ProcessesToUpdate, RefreshKind, Signal, System, UpdateKind,
};

pub const HISTORY_CAPACITY: usize = 60;

#[derive(Clone, Debug)]
pub struct HistoryBuffer {
    samples: VecDeque<f32>,
    capacity: usize,
}

impl HistoryBuffer {
    pub fn new(capacity: usize) -> Self {
        Self {
            samples: VecDeque::with_capacity(capacity),
            capacity,
        }
    }

    pub fn push(&mut self, value: f32) {
        if self.samples.len() == self.capacity {
            self.samples.pop_front();
        }
        self.samples.push_back(value.clamp(0.0, 100.0));
    }

    pub fn as_slices(&self) -> (&[f32], &[f32]) {
        self.samples.as_slices()
    }

    pub fn iter(&self) -> impl Iterator<Item = f32> + '_ {
        self.samples.iter().copied()
    }

    pub fn len(&self) -> usize {
        self.samples.len()
    }
}

#[derive(Clone, Debug)]
pub struct DiskEntry {
    pub name: String,
    pub mount_point: String,
    pub fs_type: String,
    pub total_bytes: u64,
    pub used_bytes: u64,
}

impl DiskEntry {
    pub fn usage_percent(&self) -> f32 {
        if self.total_bytes == 0 {
            return 0.0;
        }
        (self.used_bytes as f64 / self.total_bytes as f64 * 100.0) as f32
    }

    pub fn free_bytes(&self) -> u64 {
        self.total_bytes.saturating_sub(self.used_bytes)
    }
}

#[derive(Clone, Debug)]
pub struct ProcessEntry {
    pub pid: u32,
    pub name: String,
    pub cpu_usage: f32,
    pub memory_bytes: u64,
    pub uid: Option<u32>,
    pub is_zombie: bool,
    pub status_label: String,
    pub has_exe: bool,
}

#[derive(Clone, Debug)]
pub struct SystemSnapshot {
    pub global_cpu: f32,
    pub per_core_cpu: Vec<f32>,
    pub load_avg: (f64, f64, f64),
    pub used_memory: u64,
    pub total_memory: u64,
    pub used_swap: u64,
    pub total_swap: u64,
    pub disks: Vec<DiskEntry>,
    pub processes: Vec<ProcessEntry>,
    pub current_uid: Option<u32>,
    pub self_pid: u32,
}

impl SystemSnapshot {
    pub fn memory_percent(&self) -> f32 {
        if self.total_memory == 0 {
            return 0.0;
        }
        (self.used_memory as f64 / self.total_memory as f64 * 100.0) as f32
    }

    pub fn swap_percent(&self) -> f32 {
        if self.total_swap == 0 {
            return 0.0;
        }
        (self.used_swap as f64 / self.total_swap as f64 * 100.0) as f32
    }
}

pub struct SystemMonitor {
    sys: System,
    disks: Disks,
    pub cpu_history: HistoryBuffer,
    pub mem_history: HistoryBuffer,
    tick_count: u64,
    cached_disks: Vec<DiskEntry>,
    self_pid: u32,
    current_uid: Option<u32>,
}

impl SystemMonitor {
    pub fn new() -> Self {
        let refresh = RefreshKind::nothing()
            .with_cpu(CpuRefreshKind::nothing().with_cpu_usage())
            .with_memory(MemoryRefreshKind::nothing().with_ram().with_swap())
            .with_processes(process_refresh_kind());

        let sys = System::new_with_specifics(refresh);
        let disks = Disks::new_with_refreshed_list();
        let self_pid = std::process::id();
        let current_uid = sys
            .process(Pid::from_u32(self_pid))
            .and_then(|p| p.user_id())
            .map(|u| **u);

        let cached_disks = collect_disks(&disks);

        Self {
            sys,
            disks,
            cpu_history: HistoryBuffer::new(HISTORY_CAPACITY),
            mem_history: HistoryBuffer::new(HISTORY_CAPACITY),
            tick_count: 0,
            cached_disks,
            self_pid,
            current_uid,
        }
    }

    pub fn refresh(&mut self) -> SystemSnapshot {
        self.sys.refresh_cpu_usage();
        self.sys
            .refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram().with_swap());
        self.sys.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            process_refresh_kind(),
        );

        // Disks change slowly; refresh every 5 ticks to keep overhead minimal.
        if self.tick_count > 0 && self.tick_count % 5 == 0 {
            self.disks.refresh(true);
            self.cached_disks = collect_disks(&self.disks);
        }
        self.tick_count = self.tick_count.wrapping_add(1);

        let global_cpu = self.sys.global_cpu_usage();
        let per_core_cpu: Vec<f32> = self.sys.cpus().iter().map(|c| c.cpu_usage()).collect();
        let load = System::load_average();

        let total_memory = self.sys.total_memory();
        let used_memory = self.sys.used_memory();
        let total_swap = self.sys.total_swap();
        let used_swap = self.sys.used_swap();

        self.cpu_history.push(global_cpu);
        let mem_pct = if total_memory > 0 {
            (used_memory as f64 / total_memory as f64 * 100.0) as f32
        } else {
            0.0
        };
        self.mem_history.push(mem_pct);

        let core_count = per_core_cpu.len().max(1) as f32;
        let processes: Vec<ProcessEntry> = self
            .sys
            .processes()
            .values()
            .map(|p| {
                let status = p.status();
                ProcessEntry {
                    pid: p.pid().as_u32(),
                    name: p.name().to_string_lossy().into_owned(),
                    // Normalize to 0..100% of total machine capacity
                    cpu_usage: (p.cpu_usage() / core_count).clamp(0.0, 100.0),
                    memory_bytes: p.memory(),
                    uid: p.user_id().map(|u| **u),
                    is_zombie: matches!(status, ProcessStatus::Zombie),
                    status_label: format_status(status),
                    has_exe: p.exe().is_some(),
                }
            })
            .collect();

        SystemSnapshot {
            global_cpu,
            per_core_cpu,
            load_avg: (load.one, load.five, load.fifteen),
            used_memory,
            total_memory,
            used_swap,
            total_swap,
            disks: self.cached_disks.clone(),
            processes,
            current_uid: self.current_uid,
            self_pid: self.self_pid,
        }
    }

    pub fn terminate_process(&self, pid: u32, force: bool) -> Result<String, String> {
        let Some(proc) = self.sys.process(Pid::from_u32(pid)) else {
            return Err(format!("El proceso PID {pid} ya no existe."));
        };

        let signal = if force { Signal::Kill } else { Signal::Term };
        let sig_name = if force { "SIGKILL" } else { "SIGTERM" };
        let name = proc.name().to_string_lossy().into_owned();

        match proc.kill_with(signal) {
            Some(true) => Ok(format!("Señal {sig_name} enviada a {name} (PID {pid}).")),
            Some(false) => Err(format!(
                "No se pudo cerrar {name} (PID {pid}): permiso denegado o proceso protegido."
            )),
            None => Err(format!("Señal {sig_name} no soportada en este sistema.")),
        }
    }
}

fn process_refresh_kind() -> ProcessRefreshKind {
    ProcessRefreshKind::nothing()
        .with_cpu()
        .with_memory()
        .with_user(UpdateKind::OnlyIfNotSet)
        .with_exe(UpdateKind::OnlyIfNotSet)
}

fn format_status(status: ProcessStatus) -> String {
    match status {
        ProcessStatus::Run => "Activo".to_string(),
        ProcessStatus::Sleep | ProcessStatus::Idle => "Espera".to_string(),
        ProcessStatus::Stop => "Detenido".to_string(),
        ProcessStatus::Zombie => "Zombie".to_string(),
        other => format!("{other:?}"),
    }
}

pub fn should_include_disk(mount_point: &str, fs_type: &str, total_bytes: u64) -> bool {
    if total_bytes == 0 {
        return false;
    }
    if mount_point.starts_with("/snap/")
        || mount_point.starts_with("/run/")
        || mount_point.starts_with("/sys")
        || mount_point.starts_with("/proc")
    {
        return false;
    }
    !matches!(
        fs_type,
        "tmpfs" | "devtmpfs" | "squashfs" | "overlay" | "proc" | "sysfs" | "efivarfs"
    )
}

fn collect_disks(disks: &Disks) -> Vec<DiskEntry> {
    let mut seen = HashSet::new();
    let mut entries = Vec::new();

    for disk in disks.list() {
        let mount_point = disk.mount_point().to_string_lossy().into_owned();
        let fs_type = disk.file_system().to_string_lossy().into_owned();
        let total_bytes = disk.total_space();

        if !should_include_disk(&mount_point, &fs_type, total_bytes) {
            continue;
        }
        if !seen.insert(mount_point.clone()) {
            continue;
        }

        let used_bytes = total_bytes.saturating_sub(disk.available_space());
        entries.push(DiskEntry {
            name: disk.name().to_string_lossy().into_owned(),
            mount_point,
            fs_type,
            total_bytes,
            used_bytes,
        });
    }

    entries.sort_by(|a, b| a.mount_point.cmp(&b.mount_point));
    entries
}

pub fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    const TIB: f64 = GIB * 1024.0;

    let b = bytes as f64;
    if b >= TIB {
        format!("{:.2} TiB", b / TIB)
    } else if b >= GIB {
        format!("{:.2} GiB", b / GIB)
    } else if b >= MIB {
        format!("{:.1} MiB", b / MIB)
    } else if b >= KIB {
        format!("{:.0} KiB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_buffer_caps_at_capacity() {
        let mut buf = HistoryBuffer::new(3);
        buf.push(10.0);
        buf.push(20.0);
        buf.push(30.0);
        buf.push(150.0); // clamped to 100
        let vals: Vec<f32> = buf.iter().collect();
        assert_eq!(vals, vec![20.0, 30.0, 100.0]);
        assert_eq!(buf.len(), 3);
    }

    #[test]
    fn format_bytes_human_readable() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2 KiB");
        assert_eq!(format_bytes(10 * 1024 * 1024), "10.0 MiB");
        assert_eq!(format_bytes(2 * 1024 * 1024 * 1024), "2.00 GiB");
    }

    #[test]
    fn filters_virtual_and_snap_disks() {
        assert!(should_include_disk("/", "ext4", 100_000));
        assert!(should_include_disk("/home", "btrfs", 500_000));
        assert!(!should_include_disk("/snap/core/123", "squashfs", 50_000));
        assert!(!should_include_disk("/run/user/1000", "tmpfs", 50_000));
        assert!(!should_include_disk("/mnt/empty", "ext4", 0));
    }
}
