use super::{
    BatteryInfo, DiskEntry, GpuMetrics, HISTORY_CAPACITY, HistoryBuffer, NetInterface,
    NetworkAddress, ProcessEntry, SystemInfo, SystemSnapshot,
};

struct MockProcTemplate {
    pid: u32,
    name: &'static str,
    group_name: &'static str,
    display_name: &'static str,
    detail: &'static str,
    cmd_line: &'static str,
    cwd: &'static str,
    base_cpu: f32,
    cpu_amp: f32,
    base_gpu: f32,
    gpu_vram_mib: u64,
    base_mem_mib: u64,
    uid: Option<u32>,
    phase: f32,
}

pub struct SystemMonitor {
    pub info: SystemInfo,
    pub cpu_history: HistoryBuffer,
    pub gpu_history: HistoryBuffer,
    pub gpu_vram_history: HistoryBuffer,
    pub mem_history: HistoryBuffer,
    pub disk_read_history: HistoryBuffer,
    pub disk_write_history: HistoryBuffer,
    pub net_rx_history: HistoryBuffer,
    pub net_tx_history: HistoryBuffer,
    tick: u64,
    uptime_secs: u64,
    session_rx_bytes: u64,
    session_tx_bytes: u64,
    alive_pids: Vec<u32>,
    self_pid: u32,
}

const TEMPLATES: &[MockProcTemplate] = &[
    MockProcTemplate {
        pid: 1,
        name: "systemd",
        group_name: "systemd",
        display_name: "systemd",
        detail: "Sistema de inicio",
        cmd_line: "/sbin/init splash",
        cwd: "/",
        base_cpu: 0.3,
        cpu_amp: 0.2,
        base_gpu: 0.0,
        gpu_vram_mib: 0,
        base_mem_mib: 18,
        uid: Some(0),
        phase: 0.1,
    },
    MockProcTemplate {
        pid: 812,
        name: "pipewire",
        group_name: "pipewire",
        display_name: "PipeWire Audio",
        detail: "Servidor multimedia",
        cmd_line: "/usr/bin/pipewire",
        cwd: "/home/demo",
        base_cpu: 1.1,
        cpu_amp: 0.6,
        base_gpu: 0.0,
        gpu_vram_mib: 0,
        base_mem_mib: 42,
        uid: Some(1000),
        phase: 0.4,
    },
    MockProcTemplate {
        pid: 1044,
        name: "gnome-shell",
        group_name: "gnome-shell",
        display_name: "GNOME Shell",
        detail: "Compositor Wayland",
        cmd_line: "/usr/bin/gnome-shell",
        cwd: "/home/demo",
        base_cpu: 3.4,
        cpu_amp: 1.8,
        base_gpu: 4.5,
        gpu_vram_mib: 410,
        base_mem_mib: 512,
        uid: Some(1000),
        phase: 0.9,
    },
    MockProcTemplate {
        pid: 2105,
        name: "firefox",
        group_name: "Firefox",
        display_name: "Firefox",
        detail: "Navegador web (12 pestañas)",
        cmd_line: "/usr/lib/firefox/firefox --new-window",
        cwd: "/home/demo",
        base_cpu: 11.5,
        cpu_amp: 6.2,
        base_gpu: 8.0,
        gpu_vram_mib: 780,
        base_mem_mib: 2460,
        uid: Some(1000),
        phase: 1.3,
    },
    MockProcTemplate {
        pid: 2490,
        name: "code",
        group_name: "VS Code",
        display_name: "VS Code",
        detail: "periramance — workspace",
        cmd_line: "/usr/share/code/code --unity-launch",
        cwd: "~/projects/periramance",
        base_cpu: 6.8,
        cpu_amp: 3.5,
        base_gpu: 3.2,
        gpu_vram_mib: 320,
        base_mem_mib: 1680,
        uid: Some(1000),
        phase: 1.8,
    },
    MockProcTemplate {
        pid: 2612,
        name: "rust-analyzer",
        group_name: "rust-analyzer",
        display_name: "rust-analyzer",
        detail: "LSP · periramance",
        cmd_line: "rust-analyzer --log-file /tmp/ra.log",
        cwd: "~/projects/periramance",
        base_cpu: 9.2,
        cpu_amp: 8.5,
        base_gpu: 0.0,
        gpu_vram_mib: 0,
        base_mem_mib: 1420,
        uid: Some(1000),
        phase: 2.2,
    },
    MockProcTemplate {
        pid: 3011,
        name: "obs",
        group_name: "OBS Studio",
        display_name: "OBS Studio",
        detail: "NVENC 1080p60",
        cmd_line: "/usr/bin/obs --minimize-to-tray",
        cwd: "~/Videos",
        base_cpu: 7.4,
        cpu_amp: 2.8,
        base_gpu: 18.5,
        gpu_vram_mib: 1340,
        base_mem_mib: 890,
        uid: Some(1000),
        phase: 2.7,
    },
    MockProcTemplate {
        pid: 3340,
        name: "blender",
        group_name: "Blender",
        display_name: "Blender 4.2",
        detail: "Viewport Cycles CUDA",
        cmd_line: "/usr/bin/blender scene_demo.blend",
        cwd: "~/3D",
        base_cpu: 14.0,
        cpu_amp: 7.5,
        base_gpu: 29.0,
        gpu_vram_mib: 2860,
        base_mem_mib: 3120,
        uid: Some(1000),
        phase: 3.1,
    },
    MockProcTemplate {
        pid: 3820,
        name: "node",
        group_name: "Node.js",
        display_name: "astro dev",
        detail: "localhost:4321",
        cmd_line: "node ./node_modules/.bin/astro dev",
        cwd: "~/projects/web-astro",
        base_cpu: 2.6,
        cpu_amp: 1.9,
        base_gpu: 0.0,
        gpu_vram_mib: 0,
        base_mem_mib: 340,
        uid: Some(1000),
        phase: 3.6,
    },
    MockProcTemplate {
        pid: 4102,
        name: "postgres",
        group_name: "PostgreSQL",
        display_name: "PostgreSQL 16",
        detail: "Base de datos local",
        cmd_line: "/usr/lib/postgresql/16/bin/postgres -D /var/lib/postgresql",
        cwd: "/var/lib/postgresql",
        base_cpu: 1.4,
        cpu_amp: 0.9,
        base_gpu: 0.0,
        gpu_vram_mib: 0,
        base_mem_mib: 295,
        uid: Some(1000),
        phase: 4.1,
    },
    MockProcTemplate {
        pid: 4418,
        name: "dockerd",
        group_name: "Docker",
        display_name: "dockerd",
        detail: "3 contenedores activos",
        cmd_line: "/usr/bin/dockerd -H fd://",
        cwd: "/var/lib/docker",
        base_cpu: 1.8,
        cpu_amp: 1.1,
        base_gpu: 0.0,
        gpu_vram_mib: 0,
        base_mem_mib: 410,
        uid: Some(0),
        phase: 4.6,
    },
    MockProcTemplate {
        pid: 4990,
        name: "spotify",
        group_name: "Spotify",
        display_name: "Spotify",
        detail: "Reproducción de audio",
        cmd_line: "/usr/share/spotify/spotify",
        cwd: "/home/demo",
        base_cpu: 1.9,
        cpu_amp: 0.7,
        base_gpu: 1.2,
        gpu_vram_mib: 145,
        base_mem_mib: 480,
        uid: Some(1000),
        phase: 5.0,
    },
    MockProcTemplate {
        pid: 5120,
        name: "periramance",
        group_name: "Periramance",
        display_name: "Periramance",
        detail: "Demo WebAssembly",
        cmd_line: "/home/demo/.local/bin/periramance",
        cwd: "~/projects/periramance",
        base_cpu: 1.2,
        cpu_amp: 0.4,
        base_gpu: 1.8,
        gpu_vram_mib: 96,
        base_mem_mib: 78,
        uid: Some(1000),
        phase: 5.5,
    },
];

impl SystemMonitor {
    pub fn new() -> Self {
        let info = SystemInfo {
            hostname: "ira-workstation".into(),
            os_name: "Ubuntu 24.04.1 LTS (Demo Web)".into(),
            kernel: "6.8.0-49-generic".into(),
            arch: "x86_64".into(),
            user: "demo".into(),
            shell: "/usr/bin/zsh".into(),
            desktop_env: "GNOME".into(),
            session_type: "wayland".into(),
            vendor: "ASUS".into(),
            model: "ROG Strix B650E-F".into(),
            board: "ROG STRIX B650E-F GAMING WIFI".into(),
            bios_version: "3042".into(),
            cpu_brand: "AMD Ryzen 7 7800X3D 8-Core Processor".into(),
            physical_cores: 8,
            logical_cores: 16,
            gpus: vec!["NVIDIA GeForce RTX 4070 Ti SUPER (16 GiB)".into()],
            storage_models: vec![
                ("nvme0n1".into(), "Samsung 990 PRO 1TB".into()),
                ("nvme1n1".into(), "WD_BLACK SN850X 2TB".into()),
            ],
            usb_devices: vec![
                "Realtek USB-C Dock Gigabit Ethernet".into(),
                "Logitech Logi Bolt Receiver".into(),
                "SanDisk Extreme Portable SSD".into(),
            ],
            ip_addresses: vec![
                NetworkAddress {
                    iface: "enp6s0".into(),
                    state: "UP".into(),
                    ipv4: vec!["192.168.1.42/24".into()],
                    ipv6: vec!["fe80::a4c1:38ff:fe91:4b12/64".into()],
                    mac: "A4:C1:38:91:4B:12".into(),
                },
                NetworkAddress {
                    iface: "wlp5s0".into(),
                    state: "UP".into(),
                    ipv4: vec!["192.168.1.88/24".into()],
                    ipv6: Vec::new(),
                    mac: "74:D8:3E:22:09:AF".into(),
                },
            ],
            gateway: Some("192.168.1.1".into()),
            dns_servers: vec!["1.1.1.1".into(), "9.9.9.9".into()],
        };

        let mut monitor = Self {
            info,
            cpu_history: HistoryBuffer::new(HISTORY_CAPACITY),
            gpu_history: HistoryBuffer::new(HISTORY_CAPACITY),
            gpu_vram_history: HistoryBuffer::new(HISTORY_CAPACITY),
            mem_history: HistoryBuffer::new(HISTORY_CAPACITY),
            disk_read_history: HistoryBuffer::new(HISTORY_CAPACITY),
            disk_write_history: HistoryBuffer::new(HISTORY_CAPACITY),
            net_rx_history: HistoryBuffer::new(HISTORY_CAPACITY),
            net_tx_history: HistoryBuffer::new(HISTORY_CAPACITY),
            tick: 0,
            uptime_secs: 18_420,
            session_rx_bytes: 1_420_000_000,
            session_tx_bytes: 318_000_000,
            alive_pids: TEMPLATES.iter().map(|t| t.pid).collect(),
            self_pid: 5120,
        };

        // Pre-seed history so charts look alive immediately on load
        for _ in 0..42 {
            let _ = monitor.refresh();
        }
        monitor
    }

    pub fn refresh(&mut self) -> SystemSnapshot {
        self.tick += 1;
        self.uptime_secs += 1;
        let t = self.tick as f32 * 0.22;

        let mut processes = Vec::with_capacity(self.alive_pids.len());
        let mut total_proc_cpu = 0.0_f32;
        let mut total_proc_gpu = 0.0_f32;
        let mut total_vram_mib = 620_u64;
        let mut total_mem_mib = 2_100_u64; // kernel + page cache baseline

        for tpl in TEMPLATES {
            if !self.alive_pids.contains(&tpl.pid) {
                continue;
            }
            let wave = (t + tpl.phase).sin() * 0.65 + (t * 1.7 + tpl.phase * 2.0).cos() * 0.35;
            let cpu_usage = (tpl.base_cpu + tpl.cpu_amp * wave).max(0.1);
            let gpu_percent = if tpl.base_gpu > 0.0 {
                (tpl.base_gpu + tpl.base_gpu * 0.18 * (t * 0.9 + tpl.phase).sin()).clamp(0.0, 99.0)
            } else {
                0.0
            };
            let mem_mib = ((tpl.base_mem_mib as f32) * (1.0 + 0.015 * wave)).max(12.0) as u64;

            total_proc_cpu += cpu_usage;
            total_proc_gpu += gpu_percent;
            total_vram_mib += tpl.gpu_vram_mib;
            total_mem_mib += mem_mib;

            processes.push(ProcessEntry {
                pid: tpl.pid,
                name: tpl.name.into(),
                group_name: tpl.group_name.into(),
                display_name: tpl.display_name.into(),
                detail: tpl.detail.into(),
                cmd_line: tpl.cmd_line.into(),
                cwd: tpl.cwd.into(),
                run_time_secs: self.uptime_secs.saturating_sub(tpl.pid as u64 * 2),
                cpu_usage,
                gpu_percent,
                gpu_vram_bytes: tpl.gpu_vram_mib * 1024 * 1024,
                memory_bytes: mem_mib * 1024 * 1024,
                disk_read_bytes: (tpl.pid as u64 * 92_000) + self.tick * 16_384,
                disk_written_bytes: (tpl.pid as u64 * 41_000) + self.tick * 8_192,
                uid: tpl.uid.map(|u| u.to_string()),
                is_zombie: false,
                status_label: if cpu_usage > 2.5 {
                    "Activo".into()
                } else {
                    "En espera".into()
                },
                has_exe: true,
            });
        }

        let global_cpu = (total_proc_cpu / 1.55).clamp(4.0, 96.0);
        let per_core_cpu: Vec<f32> = (0..16)
            .map(|i| {
                let f = i as f32;
                let offset = (t * 1.1 + f * 0.73).sin() * 14.0 + (t * 0.5 - f * 0.4).cos() * 8.0;
                (global_cpu + offset).clamp(1.0, 99.0)
            })
            .collect();

        let gpu_usage = total_proc_gpu.clamp(2.0, 97.0);
        let vram_total_bytes = 16_u64 * 1024 * 1024 * 1024;
        let vram_used_bytes = (total_vram_mib * 1024 * 1024).min(vram_total_bytes - 256 * 1024 * 1024);
        let gpu = GpuMetrics {
            name: "NVIDIA GeForce RTX 4070 Ti SUPER".into(),
            usage_percent: gpu_usage,
            vram_used_bytes,
            vram_total_bytes,
            temp_celsius: Some(46.0 + gpu_usage * 0.28 + (t * 0.4).sin() * 1.5),
            power_watts: Some(38.0 + gpu_usage * 2.1 + (t * 0.7).cos() * 4.0),
        };

        let total_memory = 32_u64 * 1024 * 1024 * 1024;
        let used_memory = (total_mem_mib * 1024 * 1024).min(total_memory - 2 * 1024 * 1024 * 1024);
        let available_memory = total_memory.saturating_sub(used_memory);
        let total_swap = 8_u64 * 1024 * 1024 * 1024;
        let used_swap = 512_u64 * 1024 * 1024;

        let disk_read_bps = ((24.0 + 18.0 * (t * 0.8).sin().abs() + 9.0 * (t * 2.1).cos().abs())
            * 1024.0
            * 1024.0) as f32;
        let disk_write_bps = ((11.0 + 12.0 * (t * 0.6 + 1.2).sin().abs()) * 1024.0 * 1024.0) as f32;

        let eth_rx = ((8.5 + 7.2 * (t * 0.75).sin().abs() + 3.5 * (t * 1.9).cos().abs())
            * 1024.0
            * 1024.0) as f32;
        let eth_tx = ((1.9 + 1.6 * (t * 0.9 + 0.5).sin().abs()) * 1024.0 * 1024.0) as f32;
        let wifi_rx = (0.35 + 0.25 * (t * 0.5).cos().abs()) * 1024.0 * 1024.0;
        let wifi_tx = (0.12 + 0.08 * (t * 0.6).sin().abs()) * 1024.0 * 1024.0;

        let net_rx_bps = eth_rx + wifi_rx;
        let net_tx_bps = eth_tx + wifi_tx;
        self.session_rx_bytes += net_rx_bps as u64;
        self.session_tx_bytes += net_tx_bps as u64;

        self.cpu_history.push(global_cpu);
        self.gpu_history.push(gpu.usage_percent);
        self.gpu_vram_history.push(gpu.vram_percent());
        self.mem_history
            .push((used_memory as f64 / total_memory as f64 * 100.0) as f32);
        self.disk_read_history.push(disk_read_bps / (1024.0 * 1024.0));
        self.disk_write_history
            .push(disk_write_bps / (1024.0 * 1024.0));
        self.net_rx_history.push(net_rx_bps / (1024.0 * 1024.0));
        self.net_tx_history.push(net_tx_bps / (1024.0 * 1024.0));

        SystemSnapshot {
            global_cpu,
            per_core_cpu,
            cpu_freq_ghz: 4.55 + 0.45 * (t * 0.5).sin().abs(),
            cpu_temp_celsius: Some(51.0 + global_cpu * 0.32 + (t * 0.3).cos() * 1.2),
            load_avg: (
                (global_cpu as f64 / 22.0).max(0.35),
                (global_cpu as f64 / 25.0).max(0.30),
                (global_cpu as f64 / 28.0).max(0.28),
            ),
            uptime_secs: self.uptime_secs,
            gpu: Some(gpu),
            used_memory,
            available_memory,
            total_memory,
            used_swap,
            total_swap,
            disks: vec![
                DiskEntry {
                    device: "/dev/nvme0n1p2".into(),
                    mount_point: "/".into(),
                    fs_type: "ext4".into(),
                    total_bytes: 950_u64 * 1024 * 1024 * 1024,
                    used_bytes: 418_u64 * 1024 * 1024 * 1024,
                },
                DiskEntry {
                    device: "/dev/nvme1n1p1".into(),
                    mount_point: "/mnt/data".into(),
                    fs_type: "btrfs".into(),
                    total_bytes: 1_860_u64 * 1024 * 1024 * 1024,
                    used_bytes: 1_120_u64 * 1024 * 1024 * 1024,
                },
            ],
            disk_read_bps,
            disk_write_bps,
            nvme_temp_celsius: Some(39.0 + (t * 0.25).sin() * 1.5),
            net_interfaces: vec![
                NetInterface {
                    name: "enp6s0".into(),
                    rx_bytes: self.session_rx_bytes,
                    tx_bytes: self.session_tx_bytes,
                    rx_bps: eth_rx,
                    tx_bps: eth_tx,
                },
                NetInterface {
                    name: "wlp5s0".into(),
                    rx_bytes: 84_000_000 + self.tick * 120_000,
                    tx_bytes: 19_000_000 + self.tick * 32_000,
                    rx_bps: wifi_rx,
                    tx_bps: wifi_tx,
                },
            ],
            net_rx_bps,
            net_tx_bps,
            session_rx_bytes: self.session_rx_bytes,
            session_tx_bytes: self.session_tx_bytes,
            battery: Some(BatteryInfo {
                capacity_pct: 86,
                status: "Discharging".into(),
                power_watts: Some(18.4),
                remaining_mins: Some(265),
            }),
            processes,
            current_uid: Some("1000".to_string()),
            self_pid: self.self_pid,
        }
    }

    pub fn terminate_processes(&mut self, pids: &[u32], force: bool) -> Result<String, String> {
        let mut killed = 0usize;
        for &pid in pids {
            if pid == self.self_pid {
                continue;
            }
            if let Some(pos) = self.alive_pids.iter().position(|&p| p == pid) {
                self.alive_pids.remove(pos);
                killed += 1;
            }
        }
        if killed == 0 {
            Err("No se cerró ningún proceso (protegido o ya cerrado).".into())
        } else {
            let sig = if force { "SIGKILL" } else { "SIGTERM" };
            Ok(format!(
                "Demo: {killed} proceso(s) finalizado(s) con {sig}."
            ))
        }
    }
}
