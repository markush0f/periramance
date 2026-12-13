use std::collections::VecDeque;
#[cfg(not(target_arch = "wasm32"))]
use std::collections::{HashMap, HashSet};
#[cfg(not(target_arch = "wasm32"))]
use std::ffi::OsString;
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;
#[cfg(not(target_arch = "wasm32"))]
use std::process::Command;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::{Arc, Mutex};
#[cfg(not(target_arch = "wasm32"))]
use std::time::{Duration, Instant};
#[cfg(not(target_arch = "wasm32"))]
use sysinfo::{
    CpuRefreshKind, Disks, MemoryRefreshKind, Pid, ProcessRefreshKind, ProcessStatus,
    ProcessesToUpdate, RefreshKind, Signal, System, UpdateKind,
};

#[cfg(target_arch = "wasm32")]
#[path = "monitor_mock.rs"]
mod mock_monitor;
#[cfg(target_arch = "wasm32")]
pub use mock_monitor::SystemMonitor;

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
        self.samples.push_back(value.max(0.0));
    }

    pub fn iter(&self) -> impl Iterator<Item = f32> + '_ {
        self.samples.iter().copied()
    }

    pub fn len(&self) -> usize {
        self.samples.len()
    }

    pub fn stats(&self) -> (f32, f32) {
        if self.samples.is_empty() {
            return (0.0, 0.0);
        }
        let mut sum = 0.0_f32;
        let mut peak = 0.0_f32;
        for &v in &self.samples {
            sum += v;
            if v > peak {
                peak = v;
            }
        }
        (sum / self.samples.len() as f32, peak)
    }
}

#[derive(Clone, Debug)]
pub struct DiskEntry {
    pub device: String,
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

#[derive(Clone, Copy, Debug, Default)]
pub struct ProcessGpuUsage {
    pub sm_percent: f32,
    pub vram_bytes: u64,
}

#[derive(Clone, Debug)]
pub struct NetInterface {
    pub name: String,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub rx_bps: f32,
    pub tx_bps: f32,
}

#[derive(Clone, Debug)]
pub struct BatteryInfo {
    pub capacity_pct: u8,
    pub status: String,
    pub power_watts: Option<f32>,
    pub remaining_mins: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct ProcessEntry {
    pub pid: u32,
    pub name: String,
    pub group_name: String,
    pub display_name: String,
    pub detail: String,
    pub cmd_line: String,
    pub cwd: String,
    pub run_time_secs: u64,
    pub cpu_usage: f32,
    pub gpu_percent: f32,
    pub gpu_vram_bytes: u64,
    pub memory_bytes: u64,
    pub disk_read_bytes: u64,
    pub disk_written_bytes: u64,
    pub uid: Option<String>,
    pub is_zombie: bool,
    pub status_label: String,
    pub has_exe: bool,
}

#[derive(Clone, Debug)]
pub struct GpuMetrics {
    pub name: String,
    pub usage_percent: f32,
    pub vram_used_bytes: u64,
    pub vram_total_bytes: u64,
    pub temp_celsius: Option<f32>,
    pub power_watts: Option<f32>,
}

impl GpuMetrics {
    pub fn vram_percent(&self) -> f32 {
        if self.vram_total_bytes == 0 {
            return 0.0;
        }
        (self.vram_used_bytes as f64 / self.vram_total_bytes as f64 * 100.0) as f32
    }
}

#[derive(Clone, Debug)]
pub struct NetworkAddress {
    pub iface: String,
    pub state: String,
    pub ipv4: Vec<String>,
    pub ipv6: Vec<String>,
    pub mac: String,
}

#[derive(Clone, Debug)]
pub struct SystemInfo {
    pub hostname: String,
    pub os_name: String,
    pub kernel: String,
    pub arch: String,
    pub user: String,
    pub shell: String,
    pub desktop_env: String,
    pub session_type: String,
    pub vendor: String,
    pub model: String,
    pub board: String,
    pub bios_version: String,
    pub cpu_brand: String,
    pub physical_cores: usize,
    pub logical_cores: usize,
    pub gpus: Vec<String>,
    pub storage_models: Vec<(String, String)>,
    pub usb_devices: Vec<String>,
    pub ip_addresses: Vec<NetworkAddress>,
    pub gateway: Option<String>,
    pub dns_servers: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct SystemSnapshot {
    pub global_cpu: f32,
    pub per_core_cpu: Vec<f32>,
    pub cpu_freq_ghz: f32,
    pub cpu_temp_celsius: Option<f32>,
    pub load_avg: (f64, f64, f64),
    pub uptime_secs: u64,
    pub gpu: Option<GpuMetrics>,
    pub used_memory: u64,
    pub available_memory: u64,
    pub total_memory: u64,
    pub used_swap: u64,
    pub total_swap: u64,
    pub disks: Vec<DiskEntry>,
    pub disk_read_bps: f32,
    pub disk_write_bps: f32,
    pub nvme_temp_celsius: Option<f32>,
    pub net_interfaces: Vec<NetInterface>,
    pub net_rx_bps: f32,
    pub net_tx_bps: f32,
    pub session_rx_bytes: u64,
    pub session_tx_bytes: u64,
    pub battery: Option<BatteryInfo>,
    pub processes: Vec<ProcessEntry>,
    pub current_uid: Option<String>,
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

#[cfg(not(target_arch = "wasm32"))]
mod native_monitor {
use super::*;

#[derive(Clone, Default)]
struct GpuPollState {
    metrics: Option<GpuMetrics>,
    per_pid: HashMap<u32, ProcessGpuUsage>,
}

pub struct SystemMonitor {
    sys: System,
    disks: Disks,
    #[cfg(target_os = "windows")]
    networks: sysinfo::Networks,
    #[cfg(target_os = "windows")]
    disk_io_counter: Option<crate::platform_win::DiskIoCounter>,
    #[cfg(target_os = "windows")]
    hw_inventory: Arc<Mutex<Option<crate::platform_win::WindowsHardwareInventory>>>,
    #[cfg(target_os = "windows")]
    hw_inventory_applied: bool,
    pub info: SystemInfo,
    pub cpu_history: HistoryBuffer,
    pub gpu_history: HistoryBuffer,
    pub gpu_vram_history: HistoryBuffer,
    pub mem_history: HistoryBuffer,
    pub disk_read_history: HistoryBuffer,
    pub disk_write_history: HistoryBuffer,
    pub net_rx_history: HistoryBuffer,
    pub net_tx_history: HistoryBuffer,
    gpu_shared: Arc<Mutex<GpuPollState>>,
    #[cfg(not(target_os = "windows"))]
    last_disk_io: Option<(u64, u64, Instant)>,
    last_net_io: Option<(HashMap<String, (u64, u64)>, Instant)>,
    session_rx_bytes: u64,
    session_tx_bytes: u64,
    tick_count: u64,
    cached_disks: Vec<DiskEntry>,
    self_pid: u32,
    current_uid: Option<String>,
    home_dir: Option<String>,
}

impl SystemMonitor {
    pub fn new() -> Self {
        let refresh = RefreshKind::nothing()
            .with_cpu(CpuRefreshKind::nothing().with_cpu_usage().with_frequency())
            .with_memory(MemoryRefreshKind::nothing().with_ram().with_swap())
            .with_processes(process_refresh_kind());

        let sys = System::new_with_specifics(refresh);
        let disks = Disks::new_with_refreshed_list();
        let self_pid = std::process::id();
        let current_uid = sys
            .process(Pid::from_u32(self_pid))
            .and_then(|p| p.user_id())
            .map(|u| u.to_string());

        let cached_disks = collect_disks(&disks);
        let initial_gpu = GpuPollState {
            metrics: read_gpu_metrics(),
            per_pid: read_nvidia_process_gpu(),
        };
        let gpu_shared = Arc::new(Mutex::new(initial_gpu));
        let gpu_bg = Arc::clone(&gpu_shared);

        // Background thread prevents nvidia-smi (~20ms) / PDH queries from stalling the UI thread.
        std::thread::spawn(move || {
            #[cfg(target_os = "windows")]
            let mut pdh_gpu = crate::platform_win::PdhGpuCounter::new();

            loop {
                std::thread::sleep(Duration::from_millis(1500));
                #[cfg(target_os = "windows")]
                let metrics = read_nvidia_gpu().or_else(|| pdh_gpu.as_mut().and_then(|c| c.sample()));
                #[cfg(not(target_os = "windows"))]
                let metrics = read_gpu_metrics();

                let sample = GpuPollState {
                    metrics,
                    per_pid: read_nvidia_process_gpu(),
                };
                if let Ok(mut guard) = gpu_bg.lock() {
                    *guard = sample;
                }
            }
        });

        #[cfg(target_os = "windows")]
        let networks = sysinfo::Networks::new_with_refreshed_list();
        #[cfg(target_os = "windows")]
        let disk_io_counter = crate::platform_win::DiskIoCounter::new();
        #[cfg(target_os = "windows")]
        let last_net_io = Some((read_windows_net_totals(&networks), Instant::now()));
        #[cfg(target_os = "windows")]
        let hw_inventory: Arc<Mutex<Option<crate::platform_win::WindowsHardwareInventory>>> =
            Arc::new(Mutex::new(None));
        #[cfg(target_os = "windows")]
        {
            let hw_bg = Arc::clone(&hw_inventory);
            std::thread::spawn(move || {
                let inv = crate::platform_win::read_hardware_inventory();
                if let Ok(mut guard) = hw_bg.lock() {
                    *guard = Some(inv);
                }
            });
        }

        #[cfg(not(target_os = "windows"))]
        let last_disk_io = read_diskstats_totals().map(|(r, w)| (r, w, Instant::now()));
        #[cfg(not(target_os = "windows"))]
        let last_net_io = read_net_dev().map(|m| (m, Instant::now()));
        let info = collect_system_info(&sys);

        Self {
            sys,
            disks,
            #[cfg(target_os = "windows")]
            networks,
            #[cfg(target_os = "windows")]
            disk_io_counter,
            #[cfg(target_os = "windows")]
            hw_inventory,
            #[cfg(target_os = "windows")]
            hw_inventory_applied: false,
            info,
            cpu_history: HistoryBuffer::new(HISTORY_CAPACITY),
            gpu_history: HistoryBuffer::new(HISTORY_CAPACITY),
            gpu_vram_history: HistoryBuffer::new(HISTORY_CAPACITY),
            mem_history: HistoryBuffer::new(HISTORY_CAPACITY),
            disk_read_history: HistoryBuffer::new(HISTORY_CAPACITY),
            disk_write_history: HistoryBuffer::new(HISTORY_CAPACITY),
            net_rx_history: HistoryBuffer::new(HISTORY_CAPACITY),
            net_tx_history: HistoryBuffer::new(HISTORY_CAPACITY),
            gpu_shared,
            #[cfg(not(target_os = "windows"))]
            last_disk_io,
            last_net_io,
            session_rx_bytes: 0,
            session_tx_bytes: 0,
            tick_count: 0,
            cached_disks,
            self_pid,
            current_uid,
            home_dir: std::env::var("HOME")
                .or_else(|_| std::env::var("USERPROFILE"))
                .ok(),
        }
    }

    pub fn refresh(&mut self) -> SystemSnapshot {
        self.sys
            .refresh_cpu_specifics(CpuRefreshKind::nothing().with_cpu_usage().with_frequency());
        self.sys
            .refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram().with_swap());
        self.sys.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            process_refresh_kind(),
        );

        // Disks & network addresses change slowly; refresh every 5 ticks.
        if self.tick_count > 0 && self.tick_count % 5 == 0 {
            self.disks.refresh(true);
            self.cached_disks = collect_disks(&self.disks);
            self.refresh_network_info();
        }
        #[cfg(target_os = "windows")]
        if !self.hw_inventory_applied
            && let Ok(mut guard) = self.hw_inventory.lock()
            && let Some(inv) = guard.take()
        {
            if self.info.gpus.is_empty() && !inv.gpus.is_empty() {
                self.info.gpus = inv.gpus;
            }
            self.info.storage_models = inv.storage_models;
            self.info.usb_devices = inv.usb_names;
            self.hw_inventory_applied = true;
        }
        self.tick_count = self.tick_count.wrapping_add(1);

        let global_cpu = self.sys.global_cpu_usage();
        let cpus = self.sys.cpus();
        let per_core_cpu: Vec<f32> = cpus.iter().map(|c| c.cpu_usage()).collect();
        let cpu_freq_ghz = if cpus.is_empty() {
            0.0
        } else {
            let avg_mhz =
                cpus.iter().map(|c| c.frequency() as f64).sum::<f64>() / cpus.len() as f64;
            (avg_mhz / 1000.0) as f32
        };
        let cpu_temp_celsius = read_named_hwmon_temp(&["coretemp", "k10temp", "zenpower", "acpitz"]);
        let nvme_temp_celsius = read_named_hwmon_temp(&["nvme", "drivetemp"]);
        let load = System::load_average();

        let total_memory = self.sys.total_memory();
        let used_memory = self.sys.used_memory();
        let available_memory = self.sys.available_memory();
        let total_swap = self.sys.total_swap();
        let used_swap = self.sys.used_swap();

        let gpu_state = self
            .gpu_shared
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        let gpu = gpu_state.metrics;
        self.cpu_history.push(global_cpu.clamp(0.0, 100.0));
        self.gpu_history
            .push(gpu.as_ref().map(|g| g.usage_percent).unwrap_or(0.0));
        self.gpu_vram_history
            .push(gpu.as_ref().map(|g| g.vram_percent()).unwrap_or(0.0));
        let mem_pct = if total_memory > 0 {
            (used_memory as f64 / total_memory as f64 * 100.0) as f32
        } else {
            0.0
        };
        self.mem_history.push(mem_pct.clamp(0.0, 100.0));

        // Compute live disk read/write bytes/sec
        #[cfg(target_os = "windows")]
        let (disk_read_bps, disk_write_bps) = self
            .disk_io_counter
            .as_mut()
            .and_then(|c| c.sample())
            .unwrap_or((0.0, 0.0));

        #[cfg(not(target_os = "windows"))]
        let (mut disk_read_bps, mut disk_write_bps) = (0.0_f32, 0.0_f32);
        #[cfg(not(target_os = "windows"))]
        if let Some((cur_r, cur_w)) = read_diskstats_totals() {
            let now = Instant::now();
            if let Some((prev_r, prev_w, prev_t)) = self.last_disk_io {
                let dt = now.duration_since(prev_t).as_secs_f64();
                if dt > 0.05 {
                    disk_read_bps = (cur_r.saturating_sub(prev_r) as f64 / dt) as f32;
                    disk_write_bps = (cur_w.saturating_sub(prev_w) as f64 / dt) as f32;
                }
            }
            self.last_disk_io = Some((cur_r, cur_w, now));
        }
        self.disk_read_history.push(disk_read_bps / (1024.0 * 1024.0));
        self.disk_write_history
            .push(disk_write_bps / (1024.0 * 1024.0));

        // Live network rx/tx
        let (mut net_rx_bps, mut net_tx_bps) = (0.0_f32, 0.0_f32);
        let mut net_interfaces = Vec::new();
        #[cfg(target_os = "windows")]
        let cur_net_opt = {
            self.networks.refresh(true);
            Some(read_windows_net_totals(&self.networks))
        };
        #[cfg(not(target_os = "windows"))]
        let cur_net_opt = read_net_dev();

        if let Some(cur_net) = cur_net_opt {
            let now = Instant::now();
            let dt = self
                .last_net_io
                .as_ref()
                .map(|(_, t)| now.duration_since(*t).as_secs_f64())
                .unwrap_or(0.0);

            for (iface, &(rx, tx)) in &cur_net {
                let (mut rx_rate, mut tx_rate) = (0.0_f32, 0.0_f32);
                if dt > 0.05
                    && let Some((prev_map, _)) = &self.last_net_io
                    && let Some(&(prx, ptx)) = prev_map.get(iface)
                {
                    let drx = rx.saturating_sub(prx);
                    let dtx = tx.saturating_sub(ptx);
                    rx_rate = (drx as f64 / dt) as f32;
                    tx_rate = (dtx as f64 / dt) as f32;
                    self.session_rx_bytes = self.session_rx_bytes.saturating_add(drx);
                    self.session_tx_bytes = self.session_tx_bytes.saturating_add(dtx);
                    net_rx_bps += rx_rate;
                    net_tx_bps += tx_rate;
                }
                net_interfaces.push(NetInterface {
                    name: iface.clone(),
                    rx_bytes: rx,
                    tx_bytes: tx,
                    rx_bps: rx_rate,
                    tx_bps: tx_rate,
                });
            }
            net_interfaces.sort_by(|a, b| a.name.cmp(&b.name));
            self.last_net_io = Some((cur_net, now));
        }
        self.net_rx_history.push(net_rx_bps / (1024.0 * 1024.0));
        self.net_tx_history.push(net_tx_bps / (1024.0 * 1024.0));

        let battery = read_battery_info();

        let core_count = per_core_cpu.len().max(1) as f32;
        let home = self.home_dir.as_deref();
        let processes: Vec<ProcessEntry> = self
            .sys
            .processes()
            .values()
            // Exclude OS threads (e.g. ThreadPoolForeg) that duplicate parent RSS
            .filter(|p| p.thread_kind().is_none())
            .map(|p| {
                let pid = p.pid().as_u32();
                let status = p.status();
                let raw_name = p.name().to_string_lossy().into_owned();
                let (group_name, display_name, detail) =
                    build_process_labels(&raw_name, p.exe(), p.cmd(), home);
                let cmd_line = p
                    .cmd()
                    .iter()
                    .map(|a| a.to_string_lossy())
                    .collect::<Vec<_>>()
                    .join(" ");
                let cwd = p
                    .cwd()
                    .map(|c| shorten_home(&c.to_string_lossy(), home))
                    .unwrap_or_default();
                let p_gpu = gpu_state.per_pid.get(&pid).copied().unwrap_or_default();
                let disk_io = p.disk_usage();
                ProcessEntry {
                    pid,
                    name: raw_name,
                    group_name,
                    display_name,
                    detail,
                    cmd_line,
                    cwd,
                    run_time_secs: p.run_time(),
                    // Normalize to 0..100% of total machine capacity
                    cpu_usage: (p.cpu_usage() / core_count).clamp(0.0, 100.0),
                    gpu_percent: p_gpu.sm_percent,
                    gpu_vram_bytes: p_gpu.vram_bytes,
                    memory_bytes: p.memory(),
                    disk_read_bytes: disk_io.read_bytes,
                    disk_written_bytes: disk_io.written_bytes,
                    uid: p.user_id().map(|u| u.to_string()),
                    is_zombie: matches!(status, ProcessStatus::Zombie),
                    status_label: format_status(status),
                    has_exe: p.exe().is_some(),
                }
            })
            .collect();

        SystemSnapshot {
            global_cpu,
            per_core_cpu,
            cpu_freq_ghz,
            cpu_temp_celsius,
            load_avg: (load.one, load.five, load.fifteen),
            uptime_secs: System::uptime(),
            gpu,
            used_memory,
            available_memory,
            total_memory,
            used_swap,
            total_swap,
            disks: self.cached_disks.clone(),
            disk_read_bps,
            disk_write_bps,
            nvme_temp_celsius,
            net_interfaces,
            net_rx_bps,
            net_tx_bps,
            session_rx_bytes: self.session_rx_bytes,
            session_tx_bytes: self.session_tx_bytes,
            battery,
            processes,
            current_uid: self.current_uid.clone(),
            self_pid: self.self_pid,
        }
    }

    pub fn refresh_network_info(&mut self) {
        #[cfg(target_os = "windows")]
        {
            let (addrs, gateway, dns) = crate::platform_win::read_network_config();
            self.info.ip_addresses = addrs;
            self.info.gateway = gateway;
            self.info.dns_servers = dns;
        }
        #[cfg(not(target_os = "windows"))]
        {
            self.info.ip_addresses = read_ip_addresses();
            self.info.gateway = read_default_gateway();
            self.info.dns_servers = read_dns_servers();
            self.info.usb_devices = read_usb_devices();
        }
    }

    pub fn terminate_processes(&self, pids: &[u32], force: bool) -> Result<String, String> {
        if pids.len() == 1 {
            return self.terminate_process(pids[0], force);
        }
        let sig_name = if cfg!(target_os = "windows") {
            if force { "cierre forzado" } else { "cierre" }
        } else if force {
            "SIGKILL"
        } else {
            "SIGTERM"
        };
        let mut ok_count = 0usize;
        let mut fail_count = 0usize;
        for &pid in pids {
            match self.terminate_process(pid, force) {
                Ok(_) => ok_count += 1,
                Err(_) => fail_count += 1,
            }
        }
        if ok_count > 0 && fail_count == 0 {
            Ok(format!("Señal de {sig_name} enviada a {ok_count} procesos."))
        } else if ok_count > 0 {
            Ok(format!(
                "Señal de {sig_name} enviada a {ok_count} procesos ({fail_count} sin permiso o ya cerrados)."
            ))
        } else {
            Err(format!("No se pudo cerrar ninguno de los {fail_count} procesos."))
        }
    }

    pub fn terminate_process(&self, pid: u32, force: bool) -> Result<String, String> {
        let Some(proc) = self.sys.process(Pid::from_u32(pid)) else {
            return Err(format!("El proceso PID {pid} ya no existe."));
        };

        let name = proc.name().to_string_lossy().into_owned();

        #[cfg(target_os = "windows")]
        {
            if !force {
                let output = crate::platform_win::hidden_command("taskkill")
                    .args(["/PID", &pid.to_string()])
                    .output();
                return match output {
                    Ok(out) if out.status.success() => Ok(format!(
                        "Solicitud de cierre enviada a {name} (PID {pid})."
                    )),
                    _ => Err(format!(
                        "No se pudo cerrar suavemente {name} (PID {pid}). Usa FORZAR CIERRE si no responde."
                    )),
                };
            }
            return match proc.kill_with(Signal::Kill) {
                Some(true) => Ok(format!(
                    "Proceso {name} (PID {pid}) terminado forzadamente."
                )),
                _ => Err(format!(
                    "No se pudo cerrar {name} (PID {pid}): permiso denegado o proceso protegido."
                )),
            };
        }

        #[cfg(not(target_os = "windows"))]
        {
            let signal = if force { Signal::Kill } else { Signal::Term };
            let sig_name = if force { "SIGKILL" } else { "SIGTERM" };

            match proc.kill_with(signal) {
                Some(true) => Ok(format!("Señal {sig_name} enviada a {name} (PID {pid}).")),
                Some(false) => Err(format!(
                    "No se pudo cerrar {name} (PID {pid}): permiso denegado o proceso protegido."
                )),
                None => Err(format!("Señal {sig_name} no soportada en este sistema.")),
            }
        }
    }
}

fn process_refresh_kind() -> ProcessRefreshKind {
    ProcessRefreshKind::nothing()
        .with_cpu()
        .with_memory()
        .with_disk_usage()
        .with_user(UpdateKind::OnlyIfNotSet)
        .with_exe(UpdateKind::OnlyIfNotSet)
        .with_cmd(UpdateKind::OnlyIfNotSet)
        .with_cwd(UpdateKind::OnlyIfNotSet)
}

pub fn build_process_labels(
    comm: &str,
    exe: Option<&Path>,
    cmd: &[OsString],
    home_dir: Option<&str>,
) -> (String, String, String) {
    let exe_str = exe.map(|p| p.to_string_lossy().into_owned());
    let base_name = exe
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| comm.to_string());

    let args: Vec<String> = cmd
        .iter()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();

    let mut display_name = base_name.clone();
    let lower = base_name.to_ascii_lowercase();
    let runtime_stem = lower.strip_suffix(".exe").unwrap_or(&lower);

    // Show Chromium/Electron subprocess role (e.g. "chrome · renderer", "code.exe · gpu-process")
    if let Some(role) = args
        .iter()
        .find_map(|a| a.strip_prefix("--type="))
        .filter(|r| !r.is_empty())
    {
        display_name = format!("{base_name} · {role}");
    } else if matches!(
        runtime_stem,
        "node"
            | "python"
            | "python3"
            | "pythonw"
            | "ruby"
            | "java"
            | "deno"
            | "bun"
            | "bash"
            | "zsh"
            | "sh"
            | "powershell"
            | "pwsh"
            | "cmd"
    ) {
        // Show the target script/entry file for generic runtimes
        if let Some(target) = args.iter().find(|a| !a.starts_with('-') && !a.is_empty()) {
            let short = Path::new(target)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| target.clone());
            display_name = format!("{base_name} · {short}");
        }
    }

    let raw_path = exe_str
        .or_else(|| cmd.first().map(|c| c.to_string_lossy().into_owned()))
        .unwrap_or_default();
    let detail = shorten_home(&raw_path, home_dir);

    (base_name, display_name, detail)
}

fn shorten_home(path: &str, home_dir: Option<&str>) -> String {
    if let Some(home) = home_dir
        && !home.is_empty()
    {
        if let Some(rest) = path.strip_prefix(home) {
            return format!("~{rest}");
        }
        #[cfg(target_os = "windows")]
        if path.len() >= home.len()
            && path.is_char_boundary(home.len())
            && path[..home.len()].eq_ignore_ascii_case(home)
        {
            return format!("~{}", &path[home.len()..]);
        }
    }
    path.to_string()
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
        let raw_name = disk.name().to_string_lossy().into_owned();
        let device = if raw_name.trim().is_empty() {
            format!("Disco local ({})", mount_point.trim_end_matches('\\'))
        } else {
            raw_name
        };
        entries.push(DiskEntry {
            device,
            mount_point,
            fs_type,
            total_bytes,
            used_bytes,
        });
    }

    entries.sort_by(|a, b| a.mount_point.cmp(&b.mount_point));
    entries
}

pub fn parse_nvidia_smi_line(line: &str) -> Option<GpuMetrics> {
    let parts: Vec<&str> = line.split(',').map(|s| s.trim()).collect();
    if parts.len() < 4 {
        return None;
    }
    let name = parts[0]
        .trim_start_matches("NVIDIA ")
        .trim_start_matches("GeForce ")
        .to_string();
    let usage_percent = parts[1].parse::<f32>().ok()?.clamp(0.0, 100.0);
    let vram_used_mib = parts[2].parse::<u64>().ok()?;
    let vram_total_mib = parts[3].parse::<u64>().ok()?;
    let temp_celsius = parts.get(4).and_then(|s| s.parse::<f32>().ok());
    let power_watts = parts.get(5).and_then(|s| s.parse::<f32>().ok());

    Some(GpuMetrics {
        name,
        usage_percent,
        vram_used_bytes: vram_used_mib * 1024 * 1024,
        vram_total_bytes: vram_total_mib * 1024 * 1024,
        temp_celsius,
        power_watts,
    })
}

fn read_named_hwmon_temp(preferred_names: &[&str]) -> Option<f32> {
    let entries = std::fs::read_dir("/sys/class/hwmon").ok()?;
    let mut found: HashMap<String, f32> = HashMap::new();
    for entry in entries.flatten() {
        let dir = entry.path();
        let Ok(name) = std::fs::read_to_string(dir.join("name")) else {
            continue;
        };
        if let Ok(raw) = std::fs::read_to_string(dir.join("temp1_input"))
            && let Ok(millideg) = raw.trim().parse::<f32>()
        {
            found.insert(name.trim().to_string(), millideg / 1000.0);
        }
    }
    for &wanted in preferred_names {
        if let Some(&temp) = found.get(wanted) {
            return Some(temp);
        }
    }
    None
}

#[cfg_attr(target_os = "windows", allow(dead_code))]
fn is_whole_block_disk(name: &str) -> bool {
    if let Some(rest) = name.strip_prefix("nvme") {
        // nvme0n1 is whole disk; nvme0n1p1 is a partition
        return rest.contains('n') && !rest.contains('p');
    }
    if (name.starts_with("sd") || name.starts_with("vd") || name.starts_with("hd"))
        && name.len() == 3
    {
        return name.as_bytes()[2].is_ascii_lowercase();
    }
    false
}

#[cfg_attr(target_os = "windows", allow(dead_code))]
pub fn parse_diskstats_totals(content: &str) -> (u64, u64) {
    let mut read_sectors = 0u64;
    let mut write_sectors = 0u64;
    for line in content.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 10 || !is_whole_block_disk(parts[2]) {
            continue;
        }
        if let Ok(r) = parts[5].parse::<u64>() {
            read_sectors = read_sectors.saturating_add(r);
        }
        if let Ok(w) = parts[9].parse::<u64>() {
            write_sectors = write_sectors.saturating_add(w);
        }
    }
    (read_sectors.saturating_mul(512), write_sectors.saturating_mul(512))
}

#[cfg(not(target_os = "windows"))]
fn read_diskstats_totals() -> Option<(u64, u64)> {
    let content = std::fs::read_to_string("/proc/diskstats").ok()?;
    Some(parse_diskstats_totals(&content))
}

fn new_command(bin: &str) -> Command {
    #[cfg(target_os = "windows")]
    {
        crate::platform_win::hidden_command(bin)
    }
    #[cfg(not(target_os = "windows"))]
    {
        Command::new(bin)
    }
}

#[cfg(target_os = "windows")]
fn read_windows_net_totals(networks: &sysinfo::Networks) -> HashMap<String, (u64, u64)> {
    let mut map = HashMap::new();
    for (name, data) in networks {
        let lower = name.to_ascii_lowercase();
        if lower.contains("loopback") {
            continue;
        }
        map.insert(
            name.clone(),
            (data.total_received(), data.total_transmitted()),
        );
    }
    map
}

fn read_gpu_metrics() -> Option<GpuMetrics> {
    if let Some(nv) = read_nvidia_gpu() {
        return Some(nv);
    }
    #[cfg(target_os = "windows")]
    {
        if let Some((name, vram_total_bytes)) = crate::platform_win::read_registry_primary_gpu() {
            return Some(GpuMetrics {
                name,
                usage_percent: 0.0,
                vram_used_bytes: 0,
                vram_total_bytes,
                temp_celsius: None,
                power_watts: None,
            });
        }
        return None;
    }
    #[cfg(not(target_os = "windows"))]
    {
        if let Some(amd) = read_amd_sysfs_gpu() {
            return Some(amd);
        }
        read_intel_sysfs_gpu()
    }
}

fn read_nvidia_gpu() -> Option<GpuMetrics> {
    let output = new_command("nvidia-smi")
        .args([
            "--query-gpu=name,utilization.gpu,memory.used,memory.total,temperature.gpu,power.draw",
            "--format=csv,noheader,nounits",
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    text.lines().next().and_then(parse_nvidia_smi_line)
}

pub fn parse_nvidia_pmon(output: &str) -> HashMap<u32, ProcessGpuUsage> {
    let mut map: HashMap<u32, ProcessGpuUsage> = HashMap::new();
    let mut pid_idx = None;
    let mut sm_idx = None;
    let mut fb_idx = None;

    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(header) = trimmed.strip_prefix('#') {
            let cols: Vec<&str> = header.split_whitespace().collect();
            if cols.contains(&"pid") {
                pid_idx = cols.iter().position(|&c| c == "pid");
                sm_idx = cols.iter().position(|&c| c == "sm");
                fb_idx = cols.iter().position(|&c| c == "fb");
            }
            continue;
        }
        let Some(pi) = pid_idx else {
            continue;
        };
        let parts: Vec<&str> = trimmed.split_whitespace().collect();
        let Some(pid) = parts.get(pi).and_then(|s| s.parse::<u32>().ok()) else {
            continue;
        };
        let sm = sm_idx
            .and_then(|i| parts.get(i))
            .and_then(|s| s.parse::<f32>().ok())
            .unwrap_or(0.0)
            .clamp(0.0, 100.0);
        let fb_mb = fb_idx
            .and_then(|i| parts.get(i))
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);

        let entry = map.entry(pid).or_default();
        entry.sm_percent = (entry.sm_percent + sm).clamp(0.0, 100.0);
        entry.vram_bytes = entry.vram_bytes.saturating_add(fb_mb * 1024 * 1024);
    }

    map
}

fn read_nvidia_process_gpu() -> HashMap<u32, ProcessGpuUsage> {
    let Ok(output) = new_command("nvidia-smi")
        .args(["pmon", "-c", "1", "-s", "um"])
        .output()
    else {
        return HashMap::new();
    };
    if !output.status.success() {
        return HashMap::new();
    }
    parse_nvidia_pmon(&String::from_utf8_lossy(&output.stdout))
}

#[cfg(not(target_os = "windows"))]
fn drm_card_paths() -> Vec<std::path::PathBuf> {
    let Ok(entries) = std::fs::read_dir("/sys/class/drm") else {
        return Vec::new();
    };
    let mut cards: Vec<std::path::PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("card") && !n.contains('-'))
        })
        .collect();
    cards.sort();
    cards
}

#[cfg(not(target_os = "windows"))]
fn read_hwmon_temp(device_dir: &std::path::Path) -> Option<f32> {
    let hwmon_dir = device_dir.join("hwmon");
    let entries = std::fs::read_dir(hwmon_dir).ok()?;
    for entry in entries.flatten() {
        let temp_path = entry.path().join("temp1_input");
        if let Ok(raw) = std::fs::read_to_string(temp_path)
            && let Ok(millideg) = raw.trim().parse::<f32>()
        {
            return Some(millideg / 1000.0);
        }
    }
    None
}

#[cfg(not(target_os = "windows"))]
fn read_amd_sysfs_gpu() -> Option<GpuMetrics> {
    for card in drm_card_paths() {
        let dev = card.join("device");
        let Ok(busy_str) = std::fs::read_to_string(dev.join("gpu_busy_percent")) else {
            continue;
        };
        let Ok(usage_percent) = busy_str.trim().parse::<f32>() else {
            continue;
        };
        let vram_used_bytes = std::fs::read_to_string(dev.join("mem_info_vram_used"))
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(0);
        let vram_total_bytes = std::fs::read_to_string(dev.join("mem_info_vram_total"))
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(0);
        let temp_celsius = read_hwmon_temp(&dev);
        let card_name = card
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("card");
        return Some(GpuMetrics {
            name: format!("AMD Radeon ({card_name})"),
            usage_percent: usage_percent.clamp(0.0, 100.0),
            vram_used_bytes,
            vram_total_bytes,
            temp_celsius,
            power_watts: None,
        });
    }
    None
}

#[cfg_attr(target_os = "windows", allow(dead_code))]
pub fn freq_ratio_percent(act_mhz: f32, max_mhz: f32) -> f32 {
    if max_mhz <= 0.0 {
        return 0.0;
    }
    (act_mhz / max_mhz * 100.0).clamp(0.0, 100.0)
}

#[cfg(not(target_os = "windows"))]
fn read_intel_sysfs_gpu() -> Option<GpuMetrics> {
    for card in drm_card_paths() {
        let dev = card.join("device");
        let vendor = std::fs::read_to_string(dev.join("vendor")).unwrap_or_default();
        if vendor.trim() != "0x8086" {
            continue;
        }
        let act = std::fs::read_to_string(card.join("gt_act_freq_mhz"))
            .or_else(|_| std::fs::read_to_string(card.join("gt/gt0/rps_act_freq_mhz")))
            .ok()
            .and_then(|s| s.trim().parse::<f32>().ok());
        let max = std::fs::read_to_string(card.join("gt_max_freq_mhz"))
            .or_else(|_| std::fs::read_to_string(card.join("gt/gt0/rps_max_freq_mhz")))
            .ok()
            .and_then(|s| s.trim().parse::<f32>().ok());
        if let (Some(act_mhz), Some(max_mhz)) = (act, max) {
            return Some(GpuMetrics {
                name: "Intel Graphics".to_string(),
                usage_percent: freq_ratio_percent(act_mhz, max_mhz),
                vram_used_bytes: 0,
                vram_total_bytes: 0,
                temp_celsius: read_hwmon_temp(&dev),
                power_watts: None,
            });
        }
    }
    None
}

#[cfg_attr(target_os = "windows", allow(dead_code))]
pub fn parse_proc_net_dev(content: &str) -> HashMap<String, (u64, u64)> {
    let mut map = HashMap::new();
    for line in content.lines().skip(2) {
        let Some((iface_part, data_part)) = line.split_once(':') else {
            continue;
        };
        let iface = iface_part.trim();
        if iface.is_empty() || iface == "lo" {
            continue;
        }
        let cols: Vec<&str> = data_part.split_whitespace().collect();
        if cols.len() < 9 {
            continue;
        }
        if let (Ok(rx), Ok(tx)) = (cols[0].parse::<u64>(), cols[8].parse::<u64>()) {
            map.insert(iface.to_string(), (rx, tx));
        }
    }
    map
}

#[cfg(not(target_os = "windows"))]
fn read_net_dev() -> Option<HashMap<String, (u64, u64)>> {
    let content = std::fs::read_to_string("/proc/net/dev").ok()?;
    Some(parse_proc_net_dev(&content))
}

#[cfg(not(target_os = "windows"))]
fn read_sys_u64(path: &Path) -> Option<u64> {
    std::fs::read_to_string(path).ok()?.trim().parse::<u64>().ok()
}

fn read_battery_info() -> Option<BatteryInfo> {
    #[cfg(target_os = "windows")]
    {
        crate::platform_win::read_battery_info()
    }
    #[cfg(not(target_os = "windows"))]
    {
        read_linux_battery_info()
    }
}

#[cfg(not(target_os = "windows"))]
fn read_linux_battery_info() -> Option<BatteryInfo> {
    let entries = std::fs::read_dir("/sys/class/power_supply").ok()?;
    let mut bats: Vec<std::path::PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("BAT"))
        })
        .collect();
    bats.sort();
    let dir = bats.into_iter().next()?;

    let capacity_pct = read_sys_u64(&dir.join("capacity"))?.min(100) as u8;
    let raw_status = std::fs::read_to_string(dir.join("status"))
        .unwrap_or_default()
        .trim()
        .to_string();
    let status = match raw_status.as_str() {
        "Charging" => "Cargando".to_string(),
        "Discharging" => "Batería".to_string(),
        "Full" | "Not charging" => "Conectado".to_string(),
        other => other.to_string(),
    };

    let power_watts = if let Some(p_uw) = read_sys_u64(&dir.join("power_now")) {
        Some(p_uw as f32 / 1_000_000.0)
    } else if let (Some(c_ua), Some(v_uv)) = (
        read_sys_u64(&dir.join("current_now")),
        read_sys_u64(&dir.join("voltage_now")),
    ) {
        Some((c_ua as f64 * v_uv as f64 / 1e12) as f32)
    } else {
        None
    };

    let remaining_mins = match raw_status.as_str() {
        "Discharging" => {
            if let (Some(e_now), Some(p_uw)) = (
                read_sys_u64(&dir.join("energy_now")),
                read_sys_u64(&dir.join("power_now")).filter(|&v| v > 0),
            ) {
                Some(((e_now as f64 / p_uw as f64) * 60.0).round() as u32)
            } else if let (Some(c_now), Some(i_now)) = (
                read_sys_u64(&dir.join("charge_now")),
                read_sys_u64(&dir.join("current_now")).filter(|&v| v > 0),
            ) {
                Some(((c_now as f64 / i_now as f64) * 60.0).round() as u32)
            } else {
                None
            }
        }
        "Charging" => {
            if let (Some(e_now), Some(e_full), Some(p_uw)) = (
                read_sys_u64(&dir.join("energy_now")),
                read_sys_u64(&dir.join("energy_full")),
                read_sys_u64(&dir.join("power_now")).filter(|&v| v > 0),
            ) {
                Some(((e_full.saturating_sub(e_now) as f64 / p_uw as f64) * 60.0).round() as u32)
            } else if let (Some(c_now), Some(c_full), Some(i_now)) = (
                read_sys_u64(&dir.join("charge_now")),
                read_sys_u64(&dir.join("charge_full")),
                read_sys_u64(&dir.join("current_now")).filter(|&v| v > 0),
            ) {
                Some(((c_full.saturating_sub(c_now) as f64 / i_now as f64) * 60.0).round() as u32)
            } else {
                None
            }
        }
        _ => None,
    };

    Some(BatteryInfo {
        capacity_pct,
        status,
        power_watts,
        remaining_mins,
    })
}

#[cfg_attr(target_os = "windows", allow(dead_code))]
fn read_trimmed(path: &str) -> String {
    std::fs::read_to_string(path)
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

fn collect_system_info(sys: &System) -> SystemInfo {
    let cpu_brand = sys
        .cpus()
        .first()
        .map(|c| c.brand().trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Desconocido".to_string());

    #[cfg(target_os = "windows")]
    {
        let (vendor, model, board, bios_version) = crate::platform_win::read_bios_info();
        let (ip_addresses, gateway, dns_servers) = crate::platform_win::read_network_config();
        let mut gpus = crate::platform_win::read_registry_gpu_names();
        if gpus.is_empty()
            && let Some(g) = read_gpu_metrics()
        {
            gpus.push(g.name);
        }
        let shell = if std::env::var_os("PSModulePath").is_some() {
            "PowerShell".to_string()
        } else {
            std::env::var("COMSPEC")
                .ok()
                .and_then(|s| {
                    Path::new(&s)
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                })
                .unwrap_or_else(|| "cmd.exe".into())
        };
        let session_type = match std::env::var("SESSIONNAME").ok().as_deref() {
            Some(s) if s.to_ascii_uppercase().starts_with("RDP") => "RDP".to_string(),
            _ => "Win32 / DWM".to_string(),
        };

        return SystemInfo {
            hostname: System::host_name().unwrap_or_else(|| "—".into()),
            os_name: System::long_os_version()
                .or_else(System::name)
                .unwrap_or_else(|| "Windows".into()),
            kernel: System::kernel_version().unwrap_or_else(|| "—".into()),
            arch: std::env::consts::ARCH.to_string(),
            user: std::env::var("USERNAME")
                .or_else(|_| std::env::var("USER"))
                .unwrap_or_else(|_| "—".into()),
            shell,
            desktop_env: "Windows Desktop".into(),
            session_type,
            vendor,
            model,
            board,
            bios_version,
            cpu_brand,
            physical_cores: sys.physical_core_count().unwrap_or(0),
            logical_cores: sys.cpus().len(),
            gpus,
            storage_models: Vec::new(),
            usb_devices: Vec::new(),
            ip_addresses,
            gateway,
            dns_servers,
        };
    }

    #[cfg(not(target_os = "windows"))]
    SystemInfo {
        hostname: System::host_name().unwrap_or_else(|| "—".into()),
        os_name: System::long_os_version()
            .or_else(System::name)
            .unwrap_or_else(|| "Linux".into()),
        kernel: System::kernel_version().unwrap_or_else(|| "—".into()),
        arch: std::env::consts::ARCH.to_string(),
        user: std::env::var("USER").unwrap_or_else(|_| "—".into()),
        shell: std::env::var("SHELL")
            .ok()
            .and_then(|s| Path::new(&s).file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_else(|| "—".into()),
        desktop_env: std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_else(|_| "—".into()),
        session_type: std::env::var("XDG_SESSION_TYPE").unwrap_or_else(|_| "—".into()),
        vendor: read_trimmed("/sys/devices/virtual/dmi/id/sys_vendor"),
        model: read_trimmed("/sys/devices/virtual/dmi/id/product_name"),
        board: read_trimmed("/sys/devices/virtual/dmi/id/board_name"),
        bios_version: read_trimmed("/sys/devices/virtual/dmi/id/bios_version"),
        cpu_brand,
        physical_cores: sys.physical_core_count().unwrap_or(0),
        logical_cores: sys.cpus().len(),
        gpus: read_gpu_list(),
        storage_models: read_storage_models(),
        usb_devices: read_usb_devices(),
        ip_addresses: read_ip_addresses(),
        gateway: read_default_gateway(),
        dns_servers: read_dns_servers(),
    }
}

#[cfg(not(target_os = "windows"))]
fn read_gpu_list() -> Vec<String> {
    let mut gpus = Vec::new();
    if let Ok(out) = Command::new("lspci").output()
        && out.status.success()
    {
        let text = String::from_utf8_lossy(&out.stdout);
        for line in text.lines() {
            let lower = line.to_ascii_lowercase();
            if lower.contains("vga compatible") || lower.contains("3d controller") {
                if let Some((_, desc)) = line.split_once(": ") {
                    gpus.push(desc.trim().to_string());
                }
            }
        }
    }
    if gpus.is_empty()
        && let Some(g) = read_gpu_metrics()
    {
        gpus.push(g.name);
    }
    gpus
}

#[cfg(not(target_os = "windows"))]
fn read_storage_models() -> Vec<(String, String)> {
    let Ok(entries) = std::fs::read_dir("/sys/block") else {
        return Vec::new();
    };
    let mut list = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !is_whole_block_disk(&name) {
            continue;
        }
        let model = std::fs::read_to_string(entry.path().join("device/model"))
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|_| "Disco".to_string());
        list.push((name, model));
    }
    list.sort_by(|a, b| a.0.cmp(&b.0));
    list
}

#[cfg(not(target_os = "windows"))]
fn read_usb_devices() -> Vec<String> {
    let Ok(entries) = std::fs::read_dir("/sys/bus/usb/devices") else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut devices = Vec::new();
    for entry in entries.flatten() {
        let Ok(prod) = std::fs::read_to_string(entry.path().join("product")) else {
            continue;
        };
        let clean = prod.trim().to_string();
        let lower = clean.to_ascii_lowercase();
        if clean.is_empty() || lower.contains("host controller") || lower.contains("root hub") {
            continue;
        }
        if seen.insert(clean.clone()) {
            devices.push(clean);
        }
    }
    devices.sort();
    devices
}

#[cfg_attr(target_os = "windows", allow(dead_code))]
pub fn parse_ip_brief_addr(output: &str) -> Vec<NetworkAddress> {
    let mut list = Vec::new();
    for line in output.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 2 {
            continue;
        }
        let iface = parts[0].to_string();
        if iface == "lo" {
            continue;
        }
        let state = parts[1].to_string();
        let mut ipv4 = Vec::new();
        let mut ipv6 = Vec::new();
        for &addr in &parts[2..] {
            if addr.contains(':') {
                ipv6.push(addr.to_string());
            } else if addr.contains('.') {
                ipv4.push(addr.to_string());
            }
        }
        let mac = read_trimmed(&format!("/sys/class/net/{iface}/address"));
        list.push(NetworkAddress {
            iface,
            state,
            ipv4,
            ipv6,
            mac,
        });
    }
    list
}

#[cfg(not(target_os = "windows"))]
fn read_ip_addresses() -> Vec<NetworkAddress> {
    let Ok(out) = Command::new("ip").args(["-brief", "addr"]).output() else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    parse_ip_brief_addr(&String::from_utf8_lossy(&out.stdout))
}

#[cfg_attr(target_os = "windows", allow(dead_code))]
pub fn parse_proc_net_route_gateway(content: &str) -> Option<String> {
    for line in content.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() >= 3 && cols[1] == "00000000" {
            if let Ok(hex) = u32::from_str_radix(cols[2], 16) {
                let b = hex.to_le_bytes();
                return Some(format!("{}.{}.{}.{}", b[0], b[1], b[2], b[3]));
            }
        }
    }
    None
}

#[cfg(not(target_os = "windows"))]
fn read_default_gateway() -> Option<String> {
    let content = std::fs::read_to_string("/proc/net/route").ok()?;
    parse_proc_net_route_gateway(&content)
}

#[cfg_attr(target_os = "windows", allow(dead_code))]
pub fn parse_resolv_conf(content: &str) -> Vec<String> {
    content
        .lines()
        .filter_map(|l| l.trim().strip_prefix("nameserver"))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

#[cfg(not(target_os = "windows"))]
fn read_dns_servers() -> Vec<String> {
    std::fs::read_to_string("/etc/resolv.conf")
        .map(|c| parse_resolv_conf(&c))
        .unwrap_or_default()
}
}

#[cfg(not(target_arch = "wasm32"))]
pub use native_monitor::*;

pub fn format_duration(secs: u64) -> String {
    if secs >= 86400 {
        format!("{}d {}h", secs / 86400, (secs % 86400) / 3600)
    } else if secs >= 3600 {
        format!("{}h {}m", secs / 3600, (secs % 3600) / 60)
    } else if secs >= 60 {
        format!("{}m {}s", secs / 60, secs % 60)
    } else {
        format!("{secs}s")
    }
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
        buf.push(40.0);
        let vals: Vec<f32> = buf.iter().collect();
        assert_eq!(vals, vec![20.0, 30.0, 40.0]);
        assert_eq!(buf.len(), 3);
        assert_eq!(buf.stats(), (30.0, 40.0));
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

    #[test]
    fn parses_nvidia_smi_csv_line() {
        let gpu =
            parse_nvidia_smi_line("NVIDIA GeForce RTX 5060 Laptop GPU, 25, 1406, 8151, 65, 18.5")
                .expect("valid nvidia-smi line");
        assert_eq!(gpu.name, "RTX 5060 Laptop GPU");
        assert_eq!(gpu.usage_percent, 25.0);
        assert_eq!(gpu.vram_used_bytes, 1406 * 1024 * 1024);
        assert_eq!(gpu.vram_total_bytes, 8151 * 1024 * 1024);
        assert_eq!(gpu.temp_celsius, Some(65.0));
        assert_eq!(gpu.power_watts, Some(18.5));
    }

    #[test]
    fn parses_diskstats_whole_disks_only() {
        let sample = "\
 259 0 nvme0n1 10 0 100 0 20 0 200 0 0 0 0
 259 1 nvme0n1p1 5 0 50 0 10 0 100 0 0 0 0
   8 0 sda 1 0 20 0 2 0 40 0 0 0 0
   8 1 sda1 1 0 20 0 2 0 40 0 0 0 0
";
        assert_eq!(parse_diskstats_totals(sample), (120 * 512, 240 * 512));
    }

    #[test]
    fn computes_intel_freq_ratio_percent() {
        assert_eq!(freq_ratio_percent(750.0, 1500.0), 50.0);
        assert_eq!(freq_ratio_percent(0.0, 1500.0), 0.0);
        assert_eq!(freq_ratio_percent(100.0, 0.0), 0.0);
    }

    #[test]
    fn builds_specific_process_labels_and_short_home_path() {
        let (group, name, path) = build_process_labels(
            "node",
            Some(Path::new("/home/markus/app/node")),
            &[
                OsString::from("node"),
                OsString::from("--watch"),
                OsString::from("/home/markus/app/server.js"),
            ],
            Some("/home/markus"),
        );
        assert_eq!(group, "node");
        assert_eq!(name, "node · server.js");
        assert_eq!(path, "~/app/node");

        let (chrome_group, chrome_name, chrome_path) = build_process_labels(
            "chrome",
            Some(Path::new("/opt/google/chrome/chrome")),
            &[OsString::from("chrome"), OsString::from("--type=renderer")],
            Some("/home/markus"),
        );
        assert_eq!(chrome_group, "chrome");
        assert_eq!(chrome_name, "chrome · renderer");
        assert_eq!(chrome_path, "/opt/google/chrome/chrome");

        let (win_group, win_name, win_path) = build_process_labels(
            "node.exe",
            Some(Path::new(r"C:\Users\Demo\app\node.exe")),
            &[
                OsString::from("node.exe"),
                OsString::from(r"C:\Users\Demo\app\index.js"),
            ],
            Some(r"C:\Users\Demo"),
        );
        assert_eq!(win_group, "node.exe");
        assert_eq!(win_name, "node.exe · index.js");
        assert_eq!(win_path, r"~\app\node.exe");
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_live_monitor_collects_telemetry() {
        let mut monitor = SystemMonitor::new();
        let snap = monitor.refresh();
        assert!(!monitor.info.hostname.is_empty());
        assert!(monitor.info.os_name.to_ascii_lowercase().contains("windows"));
        assert!(monitor.info.logical_cores > 0);
        assert!(snap.total_memory > 0);
        assert!(!snap.processes.is_empty());
        assert!(!snap.disks.is_empty());
        assert!(snap.current_uid.is_some());
    }

    #[test]
    fn parses_nvidia_pmon_per_process_usage() {
        let sample = "\
# gpu         pid   type     sm    mem    enc    dec    jpg    ofa     fb   ccpm    command
# Idx           #    C/G      %      %      %      %      %      %     MB     MB    name
    0        4201      G     18      5      0      0      0      0    512      0    chrome
    0        4202      C      -      -      -      -      -      -   1024      0    python3
";
        let map = parse_nvidia_pmon(sample);
        let p1 = map.get(&4201).expect("pid 4201");
        assert_eq!(p1.sm_percent, 18.0);
        assert_eq!(p1.vram_bytes, 512 * 1024 * 1024);
        let p2 = map.get(&4202).expect("pid 4202");
        assert_eq!(p2.sm_percent, 0.0);
        assert_eq!(p2.vram_bytes, 1024 * 1024 * 1024);
    }

    #[test]
    fn parses_proc_net_dev_skips_loopback() {
        let sample = "\
Inter-|   Receive | Transmit
 face |bytes packets errs drop fifo frame compressed multicast|bytes packets errs drop fifo colls carrier compressed
    lo: 999 0 0 0 0 0 0 0 999 0 0 0 0 0 0 0
 wlan0: 123456 10 0 0 0 0 0 0 654321 20 0 0 0 0 0 0
";
        let map = parse_proc_net_dev(sample);
        assert!(!map.contains_key("lo"));
        assert_eq!(map.get("wlan0"), Some(&(123456, 654321)));
        assert_eq!(format_duration(3665), "1h 1m");
        assert_eq!(format_duration(45), "45s");
    }

    #[test]
    fn parses_ip_gateway_and_dns() {
        let ip_out = "\
lo               UNKNOWN        127.0.0.1/8 ::1/128
wlan0            UP             192.168.1.42/24 fe80::1/64
";
        let addrs = parse_ip_brief_addr(ip_out);
        assert_eq!(addrs.len(), 1);
        assert_eq!(addrs[0].iface, "wlan0");
        assert_eq!(addrs[0].ipv4, vec!["192.168.1.42/24"]);
        assert_eq!(addrs[0].ipv6, vec!["fe80::1/64"]);

        let route = "Iface\tDestination\tGateway\nwl0\t00000000\t0101A8C0\n";
        assert_eq!(
            parse_proc_net_route_gateway(route),
            Some("192.168.1.1".to_string())
        );

        let resolv = "# comment\nnameserver 1.1.1.1\nnameserver 8.8.8.8\n";
        assert_eq!(parse_resolv_conf(resolv), vec!["1.1.1.1", "8.8.8.8"]);
    }
}
