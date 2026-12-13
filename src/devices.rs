use std::collections::HashSet;
#[cfg(all(not(target_arch = "wasm32"), not(target_os = "windows")))]
use std::path::Path;
#[cfg(all(not(target_arch = "wasm32"), not(target_os = "windows")))]
use std::process::Command;
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug)]
pub struct BluetoothDevice {
    pub mac: String,
    pub name: String,
    pub connected: bool,
    pub paired: bool,
    pub battery_pct: Option<u8>,
    pub icon_kind: String,
}

#[derive(Clone, Debug)]
pub struct UsbDevice {
    pub port: String,
    pub name: String,
    pub manufacturer: String,
    pub speed_label: String,
}

#[derive(Clone, Debug)]
pub struct RemovableDrive {
    pub device: String,
    pub parent_disk: String,
    pub model: String,
    pub size: String,
    pub mount_point: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct DevicesSnapshot {
    pub bt_available: bool,
    pub bt_powered: bool,
    pub bt_scanning: bool,
    pub bt_devices: Vec<BluetoothDevice>,
    pub usb_devices: Vec<UsbDevice>,
    pub removable_drives: Vec<RemovableDrive>,
    pub last_feedback: Option<(bool, String)>,
}

pub enum DeviceAction {
    Refresh,
    BtSetPower(bool),
    BtScan,
    BtConnect(String),
    BtDisconnect(String),
    BtPairAndConnect(String),
    BtRemove(String),
    MountDrive(String),
    EjectDrive { device: String, parent_disk: String },
    OpenPath(String),
}

pub struct DeviceManager {
    state: Arc<Mutex<DevicesSnapshot>>,
}

#[cfg(not(target_arch = "wasm32"))]
impl DeviceManager {
    pub fn new() -> Self {
        let mgr = Self {
            state: Arc::new(Mutex::new(DevicesSnapshot::default())),
        };
        mgr.refresh_async();
        mgr
    }

    pub fn snapshot(&self) -> DevicesSnapshot {
        self.state.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn take_feedback(&self) -> Option<(bool, String)> {
        self.state.lock().ok()?.last_feedback.take()
    }

    pub fn refresh_async(&self) {
        let state = Arc::clone(&self.state);
        std::thread::spawn(move || {
            let (bt_available, bt_powered, bt_devices) = read_bluetooth_state();
            let usb_devices = read_usb_devices();
            let removable_drives = read_removable_drives();
            if let Ok(mut guard) = state.lock() {
                guard.bt_available = bt_available;
                guard.bt_powered = bt_powered;
                guard.bt_devices = bt_devices;
                guard.usb_devices = usb_devices;
                guard.removable_drives = removable_drives;
            }
        });
    }

    pub fn dispatch(&self, action: DeviceAction) {
        match action {
            DeviceAction::Refresh => self.refresh_async(),
            DeviceAction::OpenPath(path) => {
                #[cfg(target_os = "windows")]
                crate::platform_win::open_path(&path);
                #[cfg(not(target_os = "windows"))]
                {
                    let _ = Command::new("xdg-open").arg(path).spawn();
                }
            }
            DeviceAction::BtSetPower(on) => {
                let state = Arc::clone(&self.state);
                std::thread::spawn(move || {
                    #[cfg(target_os = "windows")]
                    let res = crate::platform_win::set_bluetooth_power(on);
                    #[cfg(not(target_os = "windows"))]
                    let res = run_cmd("bluetoothctl", &["power", if on { "on" } else { "off" }])
                        .map(|_| ());
                    let msg = match res {
                        Ok(_) => (
                            true,
                            if on {
                                "Bluetooth encendido.".into()
                            } else {
                                "Bluetooth apagado.".into()
                            },
                        ),
                        Err(e) => (false, format!("Error Bluetooth: {e}")),
                    };
                    update_after_action(&state, msg);
                });
            }
            DeviceAction::BtScan => {
                if let Ok(mut guard) = self.state.lock() {
                    if guard.bt_scanning {
                        return;
                    }
                    guard.bt_scanning = true;
                }
                let state = Arc::clone(&self.state);
                std::thread::spawn(move || {
                    #[cfg(target_os = "windows")]
                    {
                        crate::platform_win::open_bluetooth_settings();
                        if let Ok(mut guard) = state.lock() {
                            guard.bt_scanning = false;
                        }
                        update_after_action(
                            &state,
                            (
                                true,
                                "Configuración Bluetooth de Windows abierta. Lista actualizada."
                                    .into(),
                            ),
                        );
                    }
                    #[cfg(not(target_os = "windows"))]
                    {
                        let _ = run_cmd("bluetoothctl", &["--timeout", "8", "scan", "on"]);
                        if let Ok(mut guard) = state.lock() {
                            guard.bt_scanning = false;
                        }
                        update_after_action(
                            &state,
                            (true, "Escaneo Bluetooth completado.".into()),
                        );
                    }
                });
            }
            DeviceAction::BtConnect(mac) => {
                let state = Arc::clone(&self.state);
                std::thread::spawn(move || {
                    #[cfg(target_os = "windows")]
                    let msg = {
                        crate::platform_win::open_bluetooth_settings();
                        (
                            true,
                            format!(
                                "Abre Configuración de Windows para conectar {mac}."
                            ),
                        )
                    };
                    #[cfg(not(target_os = "windows"))]
                    let msg = match run_cmd("bluetoothctl", &["connect", &mac]) {
                        Ok(_) => (true, format!("Conectado a {mac}.")),
                        Err(e) => (false, format!("No se pudo conectar a {mac}: {e}")),
                    };
                    update_after_action(&state, msg);
                });
            }
            DeviceAction::BtDisconnect(mac) => {
                let state = Arc::clone(&self.state);
                std::thread::spawn(move || {
                    #[cfg(target_os = "windows")]
                    let msg = {
                        crate::platform_win::open_bluetooth_settings();
                        (
                            true,
                            format!(
                                "Abre Configuración de Windows para desconectar {mac}."
                            ),
                        )
                    };
                    #[cfg(not(target_os = "windows"))]
                    let msg = match run_cmd("bluetoothctl", &["disconnect", &mac]) {
                        Ok(_) => (true, format!("Desconectado de {mac}.")),
                        Err(e) => (false, format!("Error al desconectar {mac}: {e}")),
                    };
                    update_after_action(&state, msg);
                });
            }
            DeviceAction::BtPairAndConnect(mac) => {
                let state = Arc::clone(&self.state);
                std::thread::spawn(move || {
                    #[cfg(target_os = "windows")]
                    let msg = {
                        crate::platform_win::open_bluetooth_settings();
                        (
                            true,
                            format!(
                                "Abre Configuración de Windows para emparejar {mac}."
                            ),
                        )
                    };
                    #[cfg(not(target_os = "windows"))]
                    let msg = {
                        let _ = run_cmd("bluetoothctl", &["pair", &mac]);
                        let _ = run_cmd("bluetoothctl", &["trust", &mac]);
                        match run_cmd("bluetoothctl", &["connect", &mac]) {
                            Ok(_) => (true, format!("Emparejado y conectado a {mac}.")),
                            Err(e) => (false, format!("No se pudo emparejar/conectar {mac}: {e}")),
                        }
                    };
                    update_after_action(&state, msg);
                });
            }
            DeviceAction::BtRemove(mac) => {
                let state = Arc::clone(&self.state);
                std::thread::spawn(move || {
                    #[cfg(target_os = "windows")]
                    let msg = {
                        crate::platform_win::open_bluetooth_settings();
                        (
                            true,
                            format!(
                                "Abre Configuración de Windows para quitar {mac}."
                            ),
                        )
                    };
                    #[cfg(not(target_os = "windows"))]
                    let msg = match run_cmd("bluetoothctl", &["remove", &mac]) {
                        Ok(_) => (true, format!("Dispositivo {mac} olvidado.")),
                        Err(e) => (false, format!("Error al olvidar {mac}: {e}")),
                    };
                    update_after_action(&state, msg);
                });
            }
            DeviceAction::MountDrive(dev) => {
                let state = Arc::clone(&self.state);
                std::thread::spawn(move || {
                    #[cfg(target_os = "windows")]
                    let msg = match crate::platform_win::mount_removable_drive(&dev) {
                        Ok(out) => (true, out),
                        Err(e) => (false, format!("No se pudo montar {dev}: {e}")),
                    };
                    #[cfg(not(target_os = "windows"))]
                    let msg = {
                        let dev_path = format!("/dev/{dev}");
                        match run_cmd("udisksctl", &["mount", "-b", &dev_path]) {
                            Ok(out) => (true, out.trim().to_string()),
                            Err(e) => (false, format!("No se pudo montar {dev_path}: {e}")),
                        }
                    };
                    update_after_action(&state, msg);
                });
            }
            DeviceAction::EjectDrive {
                device,
                parent_disk,
            } => {
                let state = Arc::clone(&self.state);
                std::thread::spawn(move || {
                    #[cfg(target_os = "windows")]
                    let msg = {
                        let _ = parent_disk;
                        match crate::platform_win::eject_removable_drive(&device) {
                            Ok(m) => (true, m),
                            Err(e) => (false, e),
                        }
                    };
                    #[cfg(not(target_os = "windows"))]
                    let msg = {
                        let dev_path = format!("/dev/{device}");
                        let parent_path = format!("/dev/{parent_disk}");
                        let _ = run_cmd("udisksctl", &["unmount", "-b", &dev_path]);
                        match run_cmd("udisksctl", &["power-off", "-b", &parent_path]) {
                            Ok(_) => (true, format!("Unidad {dev_path} expulsada con seguridad.")),
                            Err(e) => (false, format!("No se pudo expulsar {dev_path}: {e}")),
                        }
                    };
                    update_after_action(&state, msg);
                });
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn update_after_action(state: &Arc<Mutex<DevicesSnapshot>>, feedback: (bool, String)) {
    let (bt_available, bt_powered, bt_devices) = read_bluetooth_state();
    let usb_devices = read_usb_devices();
    let removable_drives = read_removable_drives();
    if let Ok(mut guard) = state.lock() {
        guard.bt_available = bt_available;
        guard.bt_powered = bt_powered;
        guard.bt_devices = bt_devices;
        guard.usb_devices = usb_devices;
        guard.removable_drives = removable_drives;
        guard.last_feedback = Some(feedback);
    }
}

#[cfg(all(not(target_arch = "wasm32"), not(target_os = "windows")))]
fn run_cmd(bin: &str, args: &[&str]) -> Result<String, String> {
    let output = Command::new(bin)
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    if output.status.success() {
        Ok(stdout)
    } else {
        let msg = if !stderr.trim().is_empty() {
            stderr.trim().to_string()
        } else if !stdout.trim().is_empty() {
            stdout.trim().to_string()
        } else {
            format!("código de salida {:?}", output.status.code())
        };
        Err(msg)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn read_bluetooth_state() -> (bool, bool, Vec<BluetoothDevice>) {
    #[cfg(target_os = "windows")]
    {
        return crate::platform_win::read_bluetooth_state();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let Ok(show) = run_cmd("bluetoothctl", &["show"]) else {
            return (false, false, Vec::new());
        };
        let powered = show
            .lines()
            .any(|l| l.trim().eq_ignore_ascii_case("Powered: yes"));

        let Ok(dev_list) = run_cmd("bluetoothctl", &["devices"]) else {
            return (true, powered, Vec::new());
        };
        let mut devices = Vec::new();
        for (mac, name) in parse_bluetooth_devices(&dev_list) {
            let info_out = run_cmd("bluetoothctl", &["info", &mac]).unwrap_or_default();
            let dev = parse_bluetooth_info(&mac, &name, &info_out);
            devices.push(dev);
        }
        devices.sort_by(|a, b| {
            b.connected
                .cmp(&a.connected)
                .then_with(|| b.paired.cmp(&a.paired))
                .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
        });
        (true, powered, devices)
    }
}

#[cfg_attr(target_os = "windows", allow(dead_code))]
pub fn parse_bluetooth_devices(output: &str) -> Vec<(String, String)> {
    let mut list = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix("Device ") else {
            continue;
        };
        let mut parts = rest.splitn(2, ' ');
        let Some(mac) = parts.next() else {
            continue;
        };
        let name = parts.next().unwrap_or(mac).trim().to_string();
        if mac.len() == 17 && mac.contains(':') {
            list.push((mac.to_string(), name));
        }
    }
    list
}

#[cfg_attr(target_os = "windows", allow(dead_code))]
pub fn parse_bluetooth_info(mac: &str, fallback_name: &str, info: &str) -> BluetoothDevice {
    let mut name = fallback_name.to_string();
    let mut connected = false;
    let mut paired = false;
    let mut battery_pct = None;
    let mut icon_kind = "Bluetooth".to_string();

    for line in info.lines() {
        let t = line.trim();
        if let Some(v) = t.strip_prefix("Alias:") {
            let v = v.trim();
            if !v.is_empty() {
                name = v.to_string();
            }
        } else if let Some(v) = t.strip_prefix("Connected:") {
            connected = v.trim() == "yes";
        } else if let Some(v) = t.strip_prefix("Paired:") {
            paired = v.trim() == "yes";
        } else if let Some(v) = t.strip_prefix("Icon:") {
            icon_kind = match v.trim() {
                "audio-headset" | "audio-headphones" | "audio-card" => "Audio".into(),
                "input-keyboard" => "Teclado".into(),
                "input-mouse" => "Ratón".into(),
                "input-gaming" => "Mando".into(),
                "phone" => "Móvil".into(),
                other => other.to_string(),
            };
        } else if let Some(v) = t.strip_prefix("Battery Percentage:") {
            // Format: "0x55 (85)"
            if let Some(start) = v.find('(')
                && let Some(end) = v.find(')')
                && let Ok(pct) = v[start + 1..end].trim().parse::<u8>()
            {
                battery_pct = Some(pct.min(100));
            }
        }
    }

    BluetoothDevice {
        mac: mac.to_string(),
        name,
        connected,
        paired,
        battery_pct,
        icon_kind,
    }
}

#[cfg_attr(target_os = "windows", allow(dead_code))]
pub fn format_usb_speed(mbps: &str) -> String {
    match mbps.trim() {
        "1.5" | "12" => format!("USB 1.1 ({mbps} Mbps)"),
        "480" => "USB 2.0 (480 Mbps)".into(),
        "5000" => "USB 3.0 (5 Gbps)".into(),
        "10000" => "USB 3.2 (10 Gbps)".into(),
        "20000" => "USB 3.2x2 (20 Gbps)".into(),
        other if !other.is_empty() => format!("{other} Mbps"),
        _ => "USB".into(),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn read_usb_devices() -> Vec<UsbDevice> {
    #[cfg(target_os = "windows")]
    {
        return crate::platform_win::read_usb_devices_detailed();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let Ok(entries) = std::fs::read_dir("/sys/bus/usb/devices") else {
            return Vec::new();
        };
        let mut seen = HashSet::new();
        let mut list = Vec::new();

        for entry in entries.flatten() {
            let dir = entry.path();
            let port = entry.file_name().to_string_lossy().into_owned();
            if port.contains(':') {
                continue;
            }
            let Ok(prod) = std::fs::read_to_string(dir.join("product")) else {
                continue;
            };
            let name = prod.trim().to_string();
            let lower = name.to_ascii_lowercase();
            if name.is_empty() || lower.contains("host controller") || lower.contains("root hub") {
                continue;
            }
            let manufacturer = std::fs::read_to_string(dir.join("manufacturer"))
                .map(|s| s.trim().to_string())
                .unwrap_or_default();
            let speed = std::fs::read_to_string(dir.join("speed")).unwrap_or_default();

            if seen.insert((port.clone(), name.clone())) {
                list.push(UsbDevice {
                    port,
                    name,
                    manufacturer,
                    speed_label: format_usb_speed(&speed),
                });
            }
        }
        list.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
        list
    }
}

#[cfg_attr(target_os = "windows", allow(dead_code))]
fn extract_kv(line: &str, key: &str) -> String {
    let needle = format!("{key}=\"");
    let Some(start) = line.find(&needle) else {
        return String::new();
    };
    let rest = &line[start + needle.len()..];
    let Some(end) = rest.find('"') else {
        return String::new();
    };
    rest[..end].trim().to_string()
}

#[cfg_attr(target_os = "windows", allow(dead_code))]
pub fn parse_lsblk_removable(output: &str) -> Vec<RemovableDrive> {
    let mut drives = Vec::new();
    let mut usb_disks: HashSet<String> = HashSet::new();
    let mut disk_models: std::collections::HashMap<String, String> = std::collections::HashMap::new();

    for line in output.lines() {
        let name = extract_kv(line, "NAME");
        let kind = extract_kv(line, "TYPE");
        let tran = extract_kv(line, "TRAN");
        let rm = extract_kv(line, "RM");
        let model = extract_kv(line, "MODEL");
        if kind == "disk" && (tran == "usb" || rm == "1") {
            usb_disks.insert(name.clone());
            if !model.is_empty() {
                disk_models.insert(name, model);
            }
        }
    }

    for line in output.lines() {
        let name = extract_kv(line, "NAME");
        let kind = extract_kv(line, "TYPE");
        let pkname = extract_kv(line, "PKNAME");
        let size = extract_kv(line, "SIZE");
        let mp = extract_kv(line, "MOUNTPOINT");

        if kind == "part" && usb_disks.contains(&pkname) {
            let model = disk_models
                .get(&pkname)
                .cloned()
                .unwrap_or_else(|| "Unidad USB".into());
            drives.push(RemovableDrive {
                device: name,
                parent_disk: pkname,
                model,
                size,
                mount_point: if mp.is_empty() { None } else { Some(mp) },
            });
        }
    }

    // Fallback: whole-disk USB without partition table
    for disk in usb_disks {
        if !drives.iter().any(|d| d.parent_disk == disk)
            && let Some(line) = output
                .lines()
                .find(|l| extract_kv(l, "NAME") == disk && extract_kv(l, "TYPE") == "disk")
        {
            let mp = extract_kv(line, "MOUNTPOINT");
            let size = extract_kv(line, "SIZE");
            let model = disk_models
                .get(&disk)
                .cloned()
                .unwrap_or_else(|| "Unidad USB".into());
            drives.push(RemovableDrive {
                device: disk.clone(),
                parent_disk: disk,
                model,
                size,
                mount_point: if mp.is_empty() { None } else { Some(mp) },
            });
        }
    }

    drives.sort_by(|a, b| a.device.cmp(&b.device));
    drives
}

#[cfg(not(target_arch = "wasm32"))]
fn read_removable_drives() -> Vec<RemovableDrive> {
    #[cfg(target_os = "windows")]
    {
        return crate::platform_win::read_removable_drives();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let Ok(out) = run_cmd(
            "lsblk",
            &["-P", "-o", "NAME,PKNAME,TYPE,MODEL,SIZE,TRAN,RM,MOUNTPOINT"],
        ) else {
            return Vec::new();
        };
        parse_lsblk_removable(&out)
    }
}

#[cfg(all(not(target_arch = "wasm32"), not(target_os = "windows")))]
#[allow(dead_code)]
fn _path_exists(p: &str) -> bool {
    Path::new(p).exists()
}

#[cfg(target_arch = "wasm32")]
impl DeviceManager {
    pub fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(mock_devices_snapshot())),
        }
    }

    pub fn snapshot(&self) -> DevicesSnapshot {
        self.state.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn take_feedback(&self) -> Option<(bool, String)> {
        self.state.lock().ok()?.last_feedback.take()
    }

    pub fn dispatch(&self, action: DeviceAction) {
        let Ok(mut g) = self.state.lock() else {
            return;
        };
        match action {
            DeviceAction::Refresh => {
                g.bt_scanning = false;
                g.last_feedback = Some((true, "Dispositivos demo actualizados.".into()));
            }
            DeviceAction::OpenPath(path) => {
                g.last_feedback = Some((true, format!("Demo web: ruta simulada ({path}).")));
            }
            DeviceAction::BtSetPower(on) => {
                g.bt_powered = on;
                if !on {
                    for d in &mut g.bt_devices {
                        d.connected = false;
                    }
                    g.bt_scanning = false;
                }
                g.last_feedback = Some((
                    true,
                    if on {
                        "Bluetooth encendido (demo).".into()
                    } else {
                        "Bluetooth apagado (demo).".into()
                    },
                ));
            }
            DeviceAction::BtScan => {
                g.bt_scanning = !g.bt_scanning;
                g.last_feedback = Some((
                    true,
                    if g.bt_scanning {
                        "Escaneando dispositivos cercanos (demo)...".into()
                    } else {
                        "Escaneo detenido.".into()
                    },
                ));
            }
            DeviceAction::BtConnect(mac) => {
                if let Some(d) = g.bt_devices.iter_mut().find(|d| d.mac == mac) {
                    d.connected = true;
                    d.paired = true;
                    g.last_feedback = Some((true, format!("{} conectado.", d.name)));
                }
            }
            DeviceAction::BtDisconnect(mac) => {
                if let Some(d) = g.bt_devices.iter_mut().find(|d| d.mac == mac) {
                    d.connected = false;
                    g.last_feedback = Some((true, format!("{} desconectado.", d.name)));
                }
            }
            DeviceAction::BtPairAndConnect(mac) => {
                if let Some(d) = g.bt_devices.iter_mut().find(|d| d.mac == mac) {
                    d.paired = true;
                    d.connected = true;
                    g.last_feedback = Some((true, format!("{} emparejado y conectado.", d.name)));
                }
            }
            DeviceAction::BtRemove(mac) => {
                g.bt_devices.retain(|d| d.mac != mac);
                g.last_feedback = Some((true, "Dispositivo eliminado.".into()));
            }
            DeviceAction::MountDrive(dev) => {
                if let Some(d) = g.removable_drives.iter_mut().find(|d| d.device == dev) {
                    d.mount_point = Some(format!("/media/demo/{dev}"));
                    g.last_feedback = Some((true, format!("{} montado en /media/demo/{dev}.", d.model)));
                }
            }
            DeviceAction::EjectDrive { device, .. } => {
                if let Some(d) = g.removable_drives.iter_mut().find(|d| d.device == device) {
                    d.mount_point = None;
                    g.last_feedback = Some((true, format!("{} expulsado de forma segura.", d.model)));
                }
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn mock_devices_snapshot() -> DevicesSnapshot {
    DevicesSnapshot {
        bt_available: true,
        bt_powered: true,
        bt_scanning: false,
        bt_devices: vec![
            BluetoothDevice {
                mac: "AC:80:0A:4F:19:C2".into(),
                name: "Sony WH-1000XM5".into(),
                connected: true,
                paired: true,
                battery_pct: Some(84),
                icon_kind: "Audio".into(),
            },
            BluetoothDevice {
                mac: "E4:5F:01:88:2B:10".into(),
                name: "Logitech MX Master 3S".into(),
                connected: true,
                paired: true,
                battery_pct: Some(67),
                icon_kind: "Mouse".into(),
            },
            BluetoothDevice {
                mac: "D8:3A:DD:11:7E:04".into(),
                name: "Keychron K3 Pro".into(),
                connected: false,
                paired: true,
                battery_pct: Some(92),
                icon_kind: "Teclado".into(),
            },
            BluetoothDevice {
                mac: "7C:2E:BD:55:A0:91".into(),
                name: "DualSense Wireless Controller".into(),
                connected: false,
                paired: false,
                battery_pct: None,
                icon_kind: "Gamepad".into(),
            },
        ],
        usb_devices: vec![
            UsbDevice {
                port: "1-2".into(),
                name: "USB-C Dock Gigabit Ethernet".into(),
                manufacturer: "Realtek".into(),
                speed_label: "USB 3.0 (5 Gbps)".into(),
            },
            UsbDevice {
                port: "1-4".into(),
                name: "Logi Bolt Receiver".into(),
                manufacturer: "Logitech".into(),
                speed_label: "USB 1.1 (12 Mbps)".into(),
            },
            UsbDevice {
                port: "2-1".into(),
                name: "Extreme Portable SSD".into(),
                manufacturer: "SanDisk".into(),
                speed_label: "USB 3.2 (10 Gbps)".into(),
            },
            UsbDevice {
                port: "3-3".into(),
                name: "HD Pro Webcam C920".into(),
                manufacturer: "Logitech".into(),
                speed_label: "USB 2.0 (480 Mbps)".into(),
            },
        ],
        removable_drives: vec![
            RemovableDrive {
                device: "sda1".into(),
                parent_disk: "sda".into(),
                model: "SanDisk Extreme SSD".into(),
                size: "931.5G".into(),
                mount_point: Some("/media/demo/extreme-ssd".into()),
            },
            RemovableDrive {
                device: "sdb1".into(),
                parent_disk: "sdb".into(),
                model: "Samsung FIT Plus".into(),
                size: "119.5G".into(),
                mount_point: None,
            },
        ],
        last_feedback: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bluetooth_list_and_info() {
        let list = "Device AA:BB:CC:DD:EE:FF Sony WH-1000XM5\nDevice 11:22:33:44:55:66 MX Master 3\n";
        let parsed = parse_bluetooth_devices(list);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0], ("AA:BB:CC:DD:EE:FF".into(), "Sony WH-1000XM5".into()));

        let info = "\
Device AA:BB:CC:DD:EE:FF (public)
\tAlias: Sony WH-1000XM5
\tIcon: audio-headphones
\tPaired: yes
\tConnected: yes
\tBattery Percentage: 0x55 (85)
";
        let dev = parse_bluetooth_info("AA:BB:CC:DD:EE:FF", "Sony", info);
        assert!(dev.connected);
        assert!(dev.paired);
        assert_eq!(dev.battery_pct, Some(85));
        assert_eq!(dev.icon_kind, "Audio");
    }

    #[test]
    fn parses_lsblk_usb_removable_drives() {
        let sample = "\
NAME=\"nvme0n1\" PKNAME=\"\" TYPE=\"disk\" MODEL=\"KINGSTON\" SIZE=\"953.9G\" TRAN=\"nvme\" RM=\"0\" MOUNTPOINT=\"\"
NAME=\"sda\" PKNAME=\"\" TYPE=\"disk\" MODEL=\"SanDisk Ultra\" SIZE=\"57.3G\" TRAN=\"usb\" RM=\"1\" MOUNTPOINT=\"\"
NAME=\"sda1\" PKNAME=\"sda\" TYPE=\"part\" MODEL=\"\" SIZE=\"57.3G\" TRAN=\"\" RM=\"1\" MOUNTPOINT=\"/media/usb\"
";
        let drives = parse_lsblk_removable(sample);
        assert_eq!(drives.len(), 1);
        assert_eq!(drives[0].device, "sda1");
        assert_eq!(drives[0].parent_disk, "sda");
        assert_eq!(drives[0].model, "SanDisk Ultra");
        assert_eq!(drives[0].mount_point.as_deref(), Some("/media/usb"));
        assert_eq!(format_usb_speed("5000"), "USB 3.0 (5 Gbps)");
    }
}
