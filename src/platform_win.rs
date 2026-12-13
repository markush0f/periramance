use std::collections::HashSet;
use std::ffi::OsStr;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::ptr;

use windows_sys::Win32::Foundation::{CloseHandle, ERROR_BUFFER_OVERFLOW, ERROR_SUCCESS, INVALID_HANDLE_VALUE};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_INCLUDE_PREFIX, GetAdaptersAddresses,
    IP_ADAPTER_ADDRESSES_LH,
};
use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows_sys::Win32::Networking::WinSock::{
    AF_INET, AF_INET6, AF_UNSPEC, SOCKADDR, SOCKADDR_IN, SOCKADDR_IN6,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Ioctl::{
    FSCTL_DISMOUNT_VOLUME, FSCTL_LOCK_VOLUME, IOCTL_STORAGE_EJECT_MEDIA,
    IOCTL_STORAGE_MEDIA_REMOVAL,
};
use windows_sys::Win32::System::Performance::{
    PDH_FMT_COUNTERVALUE, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_MORE_DATA,
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhGetFormattedCounterValue, PdhOpenQueryW,
};
use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows_sys::Win32::System::Registry::{
    HKEY_LOCAL_MACHINE, RRF_RT_REG_QWORD, RRF_RT_REG_SZ, RegGetValueW,
};

use crate::devices::{BluetoothDevice, RemovableDrive, UsbDevice};
use crate::monitor::{BatteryInfo, GpuMetrics, NetworkAddress, format_bytes};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const IF_TYPE_SOFTWARE_LOOPBACK: u32 = 24;
const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

unsafe fn pwstr_to_string(ptr: *const u16) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    unsafe {
        while *ptr.add(len) != 0 {
            len += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len))
    }
}

pub fn hidden_command(bin: &str) -> Command {
    let mut cmd = Command::new(bin);
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

pub fn open_path(path: &str) {
    let _ = Command::new("explorer.exe").arg(path).spawn();
}

pub fn open_bluetooth_settings() {
    let _ = Command::new("explorer.exe")
        .arg("ms-settings:bluetooth")
        .spawn();
}

pub fn run_powershell(script: &str) -> Result<String, String> {
    let full = format!(
        "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; $ProgressPreference = 'SilentlyContinue'; {script}"
    );
    let output = hidden_command("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            &full,
        ])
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

pub fn read_battery_info() -> Option<BatteryInfo> {
    let mut st: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    let ok = unsafe { GetSystemPowerStatus(&mut st) };
    if ok == 0 {
        return None;
    }
    // 128 = No system battery; 255 = Unknown status
    if (st.BatteryFlag & 128) != 0 || st.BatteryFlag == 255 || st.BatteryLifePercent == 255 {
        return None;
    }

    let capacity_pct = st.BatteryLifePercent.min(100);
    let status = if (st.BatteryFlag & 8) != 0 {
        "Cargando".to_string()
    } else if st.ACLineStatus == 1 {
        "Conectado".to_string()
    } else {
        "Batería".to_string()
    };

    let remaining_mins = if st.BatteryLifeTime != u32::MAX && st.BatteryLifeTime > 0 {
        Some((st.BatteryLifeTime + 30) / 60)
    } else {
        None
    };

    Some(BatteryInfo {
        capacity_pct,
        status,
        power_watts: None,
        remaining_mins,
    })
}

fn reg_read_string(subkey: &str, value: &str) -> String {
    let sub_w = to_wide(subkey);
    let val_w = to_wide(value);
    let mut size: u32 = 0;
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            sub_w.as_ptr(),
            val_w.as_ptr(),
            RRF_RT_REG_SZ,
            ptr::null_mut(),
            ptr::null_mut(),
            &mut size,
        )
    };
    if status != ERROR_SUCCESS || size == 0 {
        return String::new();
    }
    let mut buf = vec![0u16; (size as usize).div_ceil(2)];
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            sub_w.as_ptr(),
            val_w.as_ptr(),
            RRF_RT_REG_SZ,
            ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if status != ERROR_SUCCESS {
        return String::new();
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len]).trim().to_string()
}

fn reg_read_qword(subkey: &str, value: &str) -> Option<u64> {
    let sub_w = to_wide(subkey);
    let val_w = to_wide(value);
    let mut data: u64 = 0;
    let mut size: u32 = std::mem::size_of::<u64>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            sub_w.as_ptr(),
            val_w.as_ptr(),
            RRF_RT_REG_QWORD,
            ptr::null_mut(),
            (&mut data as *mut u64).cast(),
            &mut size,
        )
    };
    if status == ERROR_SUCCESS {
        Some(data)
    } else {
        None
    }
}

pub fn read_bios_info() -> (String, String, String, String) {
    const KEY: &str = r"HARDWARE\DESCRIPTION\System\BIOS";
    (
        reg_read_string(KEY, "SystemManufacturer"),
        reg_read_string(KEY, "SystemProductName"),
        reg_read_string(KEY, "BaseBoardProduct"),
        reg_read_string(KEY, "BIOSVersion"),
    )
}

/// Reads primary GPU name and exact 64-bit dedicated VRAM from the Windows Display Class registry.
pub fn read_registry_primary_gpu() -> Option<(String, u64)> {
    const BASE: &str = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
    let mut best: Option<(String, u64)> = None;
    for idx in 0..8 {
        let subkey = format!(r"{BASE}\{idx:04}");
        let name = reg_read_string(&subkey, "DriverDesc");
        if name.is_empty() {
            continue;
        }
        let vram = reg_read_qword(&subkey, "HardwareInformation.qwMemorySize").unwrap_or(0);
        // Prefer discrete GPU (larger VRAM) if multiple adapters exist
        if best.as_ref().is_none_or(|(_, prev)| vram > *prev) {
            best = Some((name, vram));
        }
    }
    best
}

pub fn read_registry_gpu_names() -> Vec<String> {
    const BASE: &str = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
    let mut gpus = Vec::new();
    let mut seen = HashSet::new();
    for idx in 0..8 {
        let subkey = format!(r"{BASE}\{idx:04}");
        let name = reg_read_string(&subkey, "DriverDesc");
        if !name.is_empty() && seen.insert(name.clone()) {
            gpus.push(name);
        }
    }
    gpus
}

/// Native Win32 PDH counter for live total disk Read/Write bytes/sec (zero subprocesses).
pub struct DiskIoCounter {
    query: isize,
    read_counter: isize,
    write_counter: isize,
}

unsafe impl Send for DiskIoCounter {}

impl DiskIoCounter {
    pub fn new() -> Option<Self> {
        let mut query: isize = 0;
        let mut read_counter: isize = 0;
        let mut write_counter: isize = 0;

        unsafe {
            if PdhOpenQueryW(ptr::null(), 0, &mut query) != 0 {
                return None;
            }
            let read_path = to_wide(r"\PhysicalDisk(_Total)\Disk Read Bytes/sec");
            let write_path = to_wide(r"\PhysicalDisk(_Total)\Disk Write Bytes/sec");
            if PdhAddEnglishCounterW(query, read_path.as_ptr(), 0, &mut read_counter) != 0
                || PdhAddEnglishCounterW(query, write_path.as_ptr(), 0, &mut write_counter) != 0
            {
                PdhCloseQuery(query);
                return None;
            }
            let _ = PdhCollectQueryData(query);
        }

        Some(Self {
            query,
            read_counter,
            write_counter,
        })
    }

    pub fn sample(&mut self) -> Option<(f32, f32)> {
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return None;
            }
            let mut r_val: PDH_FMT_COUNTERVALUE = std::mem::zeroed();
            let mut w_val: PDH_FMT_COUNTERVALUE = std::mem::zeroed();
            let r_ok = PdhGetFormattedCounterValue(
                self.read_counter,
                PDH_FMT_DOUBLE,
                ptr::null_mut(),
                &mut r_val,
            ) == 0;
            let w_ok = PdhGetFormattedCounterValue(
                self.write_counter,
                PDH_FMT_DOUBLE,
                ptr::null_mut(),
                &mut w_val,
            ) == 0;
            let read_bps = if r_ok {
                r_val.Anonymous.doubleValue.max(0.0) as f32
            } else {
                0.0
            };
            let write_bps = if w_ok {
                w_val.Anonymous.doubleValue.max(0.0) as f32
            } else {
                0.0
            };
            Some((read_bps, write_bps))
        }
    }
}

impl Drop for DiskIoCounter {
    fn drop(&mut self) {
        if self.query != 0 {
            unsafe {
                PdhCloseQuery(self.query);
            }
        }
    }
}

/// Cross-vendor (AMD / Intel / NVIDIA) Windows GPU telemetry via Win32 PDH GPU Engine & Adapter Memory counters.
pub struct PdhGpuCounter {
    query: isize,
    util_counter: isize,
    vram_counter: isize,
    gpu_name: String,
    vram_total_bytes: u64,
}

unsafe impl Send for PdhGpuCounter {}

impl PdhGpuCounter {
    pub fn new() -> Option<Self> {
        let (gpu_name, vram_total_bytes) = read_registry_primary_gpu()?;
        let mut query: isize = 0;
        let mut util_counter: isize = 0;
        let mut vram_counter: isize = 0;

        unsafe {
            if PdhOpenQueryW(ptr::null(), 0, &mut query) != 0 {
                return None;
            }
            let util_path = to_wide(r"\GPU Engine(*)\Utilization Percentage");
            let vram_path = to_wide(r"\GPU Adapter Memory(*)\Dedicated Usage");
            let has_util =
                PdhAddEnglishCounterW(query, util_path.as_ptr(), 0, &mut util_counter) == 0;
            let has_vram =
                PdhAddEnglishCounterW(query, vram_path.as_ptr(), 0, &mut vram_counter) == 0;
            if !has_util && !has_vram {
                PdhCloseQuery(query);
                return None;
            }
            let _ = PdhCollectQueryData(query);
        }

        Some(Self {
            query,
            util_counter,
            vram_counter,
            gpu_name,
            vram_total_bytes,
        })
    }

    pub fn sample(&mut self) -> Option<GpuMetrics> {
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return None;
            }
        }
        let util = if self.util_counter != 0 {
            sum_pdh_array_double(self.util_counter).clamp(0.0, 100.0) as f32
        } else {
            0.0
        };
        let vram_used = if self.vram_counter != 0 {
            sum_pdh_array_double(self.vram_counter).max(0.0) as u64
        } else {
            0
        };

        Some(GpuMetrics {
            name: self.gpu_name.clone(),
            usage_percent: util,
            vram_used_bytes: vram_used,
            vram_total_bytes: self.vram_total_bytes,
            temp_celsius: None,
            power_watts: None,
        })
    }
}

impl Drop for PdhGpuCounter {
    fn drop(&mut self) {
        if self.query != 0 {
            unsafe {
                PdhCloseQuery(self.query);
            }
        }
    }
}

fn sum_pdh_array_double(counter: isize) -> f64 {
    let mut buf_size: u32 = 0;
    let mut item_count: u32 = 0;
    let status = unsafe {
        PdhGetFormattedCounterArrayW(
            counter,
            PDH_FMT_DOUBLE,
            &mut buf_size,
            &mut item_count,
            ptr::null_mut(),
        )
    };
    if status != PDH_MORE_DATA || buf_size == 0 || item_count == 0 {
        return 0.0;
    }

    let mut raw = vec![0u8; buf_size as usize];
    let items_ptr = raw.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
    let status = unsafe {
        PdhGetFormattedCounterArrayW(
            counter,
            PDH_FMT_DOUBLE,
            &mut buf_size,
            &mut item_count,
            items_ptr,
        )
    };
    if status != 0 {
        return 0.0;
    }

    let mut sum = 0.0_f64;
    let items = unsafe { std::slice::from_raw_parts(items_ptr, item_count as usize) };
    for item in items {
        if item.FmtValue.CStatus == 0 {
            let v = unsafe { item.FmtValue.Anonymous.doubleValue };
            if v.is_finite() && v > 0.0 {
                sum += v;
            }
        }
    }
    sum
}

unsafe fn format_sockaddr(sa: *const SOCKADDR) -> Option<(bool, String)> {
    if sa.is_null() {
        return None;
    }
    let family = unsafe { (*sa).sa_family };
    if family == AF_INET {
        let sin = unsafe { &*(sa as *const SOCKADDR_IN) };
        let b = unsafe { sin.sin_addr.S_un.S_un_b };
        let ip = Ipv4Addr::new(b.s_b1, b.s_b2, b.s_b3, b.s_b4);
        Some((false, ip.to_string()))
    } else if family == AF_INET6 {
        let sin6 = unsafe { &*(sa as *const SOCKADDR_IN6) };
        let bytes = unsafe { sin6.sin6_addr.u.Byte };
        let ip = Ipv6Addr::from(bytes);
        Some((true, ip.to_string()))
    } else {
        None
    }
}

/// Native Win32 `GetAdaptersAddresses`: locale-independent IPv4/IPv6, MAC, state, gateway, and DNS.
pub fn read_network_config() -> (Vec<NetworkAddress>, Option<String>, Vec<String>) {
    let flags = GAA_FLAG_INCLUDE_PREFIX | GAA_FLAG_INCLUDE_GATEWAYS;
    let mut buf_len: u32 = 16 * 1024;
    let mut buf = vec![0u8; buf_len as usize];

    for _ in 0..3 {
        let ret = unsafe {
            GetAdaptersAddresses(
                AF_UNSPEC as u32,
                flags,
                ptr::null_mut(),
                buf.as_mut_ptr().cast(),
                &mut buf_len,
            )
        };
        if ret == ERROR_SUCCESS {
            break;
        }
        if ret == ERROR_BUFFER_OVERFLOW {
            buf.resize(buf_len as usize, 0);
        } else {
            return (Vec::new(), None, Vec::new());
        }
    }

    let mut adapters = Vec::new();
    let mut gateway: Option<String> = None;
    let mut dns_servers = Vec::new();
    let mut dns_seen = HashSet::new();

    let mut cur = buf.as_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
    while !cur.is_null() {
        let a = unsafe { &*cur };
        cur = a.Next;

        if a.IfType == IF_TYPE_SOFTWARE_LOOPBACK {
            continue;
        }

        let iface = unsafe { pwstr_to_string(a.FriendlyName) };
        let is_up = a.OperStatus == IfOperStatusUp;
        let state = if is_up { "UP" } else { "DOWN" }.to_string();

        let mac_len = (a.PhysicalAddressLength as usize).min(a.PhysicalAddress.len());
        let mac = if mac_len > 0 {
            a.PhysicalAddress[..mac_len]
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<Vec<_>>()
                .join(":")
        } else {
            String::new()
        };

        let mut ipv4 = Vec::new();
        let mut ipv6 = Vec::new();
        let mut uc = a.FirstUnicastAddress;
        while !uc.is_null() {
            let u = unsafe { &*uc };
            uc = u.Next;
            if let Some((is_v6, ip)) = unsafe { format_sockaddr(u.Address.lpSockaddr) } {
                let entry = format!("{ip}/{}", u.OnLinkPrefixLength);
                if is_v6 {
                    ipv6.push(entry);
                } else {
                    ipv4.push(entry);
                }
            }
        }

        if is_up {
            let mut gw = a.FirstGatewayAddress;
            while !gw.is_null() {
                let g = unsafe { &*gw };
                gw = g.Next;
                if let Some((is_v6, ip)) = unsafe { format_sockaddr(g.Address.lpSockaddr) }
                    && !is_v6
                    && gateway.is_none()
                {
                    gateway = Some(ip);
                }
            }

            let mut dns = a.FirstDnsServerAddress;
            while !dns.is_null() {
                let d = unsafe { &*dns };
                dns = d.Next;
                if let Some((_, ip)) = unsafe { format_sockaddr(d.Address.lpSockaddr) }
                    && !ip.starts_with("fec0:0:0:ffff::")
                    && dns_seen.insert(ip.clone())
                {
                    dns_servers.push(ip);
                }
            }
        }

        if is_up || !ipv4.is_empty() || !ipv6.is_empty() {
            adapters.push(NetworkAddress {
                iface,
                state,
                ipv4,
                ipv6,
                mac,
            });
        }
    }

    adapters.sort_by(|a, b| {
        (b.state == "UP")
            .cmp(&(a.state == "UP"))
            .then_with(|| a.iface.cmp(&b.iface))
    });

    (adapters, gateway, dns_servers)
}

#[derive(Clone, Debug, Default)]
pub struct WindowsHardwareInventory {
    pub gpus: Vec<String>,
    pub storage_models: Vec<(String, String)>,
    pub usb_names: Vec<String>,
}

pub fn read_hardware_inventory() -> WindowsHardwareInventory {
    let mut inv = WindowsHardwareInventory {
        gpus: read_registry_gpu_names(),
        storage_models: Vec::new(),
        usb_names: Vec::new(),
    };

    let script = r#"
Get-CimInstance Win32_DiskDrive -ErrorAction SilentlyContinue | Sort-Object Index | ForEach-Object {
    "DISK`tDisk$($_.Index)`t$($_.Model)"
}
Get-CimInstance Win32_PnPEntity -Filter "DeviceID LIKE 'USB\\%' AND Status='OK'" -ErrorAction SilentlyContinue | ForEach-Object {
    if ($_.Name) { "USB`t$($_.Name)" }
}
"#;
    if let Ok(out) = run_powershell(script) {
        let mut usb_seen = HashSet::new();
        for line in out.lines() {
            let parts: Vec<&str> = line.split('\t').collect();
            match parts.first().copied() {
                Some("DISK") if parts.len() >= 3 => {
                    let dev = parts[1].trim().to_string();
                    let model = parts[2].trim().to_string();
                    if !dev.is_empty() && !model.is_empty() {
                        inv.storage_models.push((dev, model));
                    }
                }
                Some("USB") if parts.len() >= 2 => {
                    let name = parts[1].trim().to_string();
                    if is_interesting_usb_name(&name) && usb_seen.insert(name.clone()) {
                        inv.usb_names.push(name);
                    }
                }
                _ => {}
            }
        }
        inv.usb_names.sort();
    }

    inv
}

fn is_interesting_usb_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    !name.is_empty()
        && !lower.contains("root hub")
        && !lower.contains("host controller")
        && !lower.contains("generic usb hub")
        && !lower.contains("usb composite device")
        && !lower.contains("dispositivo compuesto usb")
        && !lower.contains("concentrador")
}

pub fn read_usb_devices_detailed() -> Vec<UsbDevice> {
    let script = r#"
Get-CimInstance Win32_PnPEntity -Filter "DeviceID LIKE 'USB\\%' AND Status='OK'" -ErrorAction SilentlyContinue | ForEach-Object {
    $id = if ($_.DeviceID) { $_.DeviceID } else { '' }
    $name = if ($_.Name) { $_.Name } else { '' }
    $mfr = if ($_.Manufacturer) { $_.Manufacturer } else { '' }
    "$id`t$name`t$mfr"
}
"#;
    let Ok(out) = run_powershell(script) else {
        return Vec::new();
    };
    parse_windows_usb_tsv(&out)
}

pub fn parse_windows_usb_tsv(output: &str) -> Vec<UsbDevice> {
    let mut seen = HashSet::new();
    let mut list = Vec::new();

    for line in output.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() < 2 {
            continue;
        }
        let dev_id = parts[0].trim();
        let name = parts[1].trim().to_string();
        if !is_interesting_usb_name(&name) {
            continue;
        }
        let raw_mfr = parts.get(2).copied().unwrap_or("").trim();
        let manufacturer = if raw_mfr.starts_with('(') || raw_mfr.eq_ignore_ascii_case("microsoft")
        {
            String::new()
        } else {
            raw_mfr.to_string()
        };
        let port = extract_usb_port_label(dev_id);

        if seen.insert((name.clone(), port.clone())) {
            list.push(UsbDevice {
                port,
                name,
                manufacturer,
                speed_label: "USB".into(),
            });
        }
    }
    list.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
    list
}

fn extract_usb_port_label(device_id: &str) -> String {
    // Example: USB\VID_046D&PID_C548\6&1A2B3C4D&0&4 -> VID_046D:PID_C548
    let mut segs = device_id.split('\\');
    let _ = segs.next();
    if let Some(vid_pid) = segs.next() {
        let clean = vid_pid
            .split('&')
            .take(2)
            .collect::<Vec<_>>()
            .join(":");
        if !clean.is_empty() {
            return clean;
        }
    }
    "USB".to_string()
}

pub fn read_removable_drives() -> Vec<RemovableDrive> {
    let script = r#"
Get-CimInstance Win32_DiskDrive -ErrorAction SilentlyContinue | Where-Object {
    $_.InterfaceType -eq 'USB' -or ($_.MediaType -and $_.MediaType -like '*Removable*')
} | ForEach-Object {
    $disk = $_
    $model = if ($disk.Model) { $disk.Model.Trim() } else { 'Unidad USB' }
    $size = if ($disk.Size) { [uint64]$disk.Size } else { 0 }
    $parent = "Disk$($disk.Index)"
    $parts = Get-CimAssociatedInstance -InputObject $disk -ResultClassName Win32_DiskPartition -ErrorAction SilentlyContinue
    $found = $false
    foreach ($p in $parts) {
        $vols = Get-CimAssociatedInstance -InputObject $p -ResultClassName Win32_LogicalDisk -ErrorAction SilentlyContinue
        foreach ($v in $vols) {
            $found = $true
            $letter = $v.DeviceID
            $vsize = if ($v.Size) { [uint64]$v.Size } else { $size }
            "$letter`t$parent`t$model`t$vsize`t$letter\"
        }
    }
    if (-not $found) {
        "$parent`t$parent`t$model`t$size`t"
    }
}
"#;
    let Ok(out) = run_powershell(script) else {
        return Vec::new();
    };
    parse_windows_removable_tsv(&out)
}

pub fn parse_windows_removable_tsv(output: &str) -> Vec<RemovableDrive> {
    let mut drives = Vec::new();
    for line in output.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() < 4 {
            continue;
        }
        let device = parts[0].trim().to_string();
        let parent_disk = parts[1].trim().to_string();
        let model = parts[2].trim().to_string();
        let size_bytes = parts[3].trim().parse::<u64>().unwrap_or(0);
        let mp = parts.get(4).copied().unwrap_or("").trim().to_string();
        if device.is_empty() {
            continue;
        }
        drives.push(RemovableDrive {
            device,
            parent_disk,
            model: if model.is_empty() {
                "Unidad USB".into()
            } else {
                model
            },
            size: format_bytes(size_bytes),
            mount_point: if mp.is_empty() { None } else { Some(mp) },
        });
    }
    drives.sort_by(|a, b| a.device.cmp(&b.device));
    drives
}

/// Safely locks, dismounts, and ejects a Windows removable volume (e.g. "E:") via Win32 DeviceIoControl.
pub fn eject_removable_drive(device: &str) -> Result<String, String> {
    let trimmed = device.trim().trim_end_matches('\\');
    if !trimmed.ends_with(':') || trimmed.len() != 2 {
        return Err(format!(
            "No se puede expulsar {device}: unidad sin letra asignada."
        ));
    }

    let vol_path = to_wide(&format!(r"\\.\{trimmed}"));
    unsafe {
        let handle = CreateFileW(
            vol_path.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            ptr::null(),
            OPEN_EXISTING,
            0,
            ptr::null_mut(),
        );
        if handle == INVALID_HANDLE_VALUE {
            return Err(format!(
                "No se pudo abrir el volumen {trimmed} (puede estar en uso o requerir permisos)."
            ));
        }

        let mut bytes_returned: u32 = 0;
        let locked = DeviceIoControl(
            handle,
            FSCTL_LOCK_VOLUME,
            ptr::null(),
            0,
            ptr::null_mut(),
            0,
            &mut bytes_returned,
            ptr::null_mut(),
        );
        if locked == 0 {
            CloseHandle(handle);
            return Err(format!(
                "La unidad {trimmed} está en uso por otra aplicación."
            ));
        }

        let _ = DeviceIoControl(
            handle,
            FSCTL_DISMOUNT_VOLUME,
            ptr::null(),
            0,
            ptr::null_mut(),
            0,
            &mut bytes_returned,
            ptr::null_mut(),
        );

        let allow_removal: u8 = 0; // PREVENT_MEDIA_REMOVAL { PreventMediaRemoval: FALSE }
        let _ = DeviceIoControl(
            handle,
            IOCTL_STORAGE_MEDIA_REMOVAL,
            (&allow_removal as *const u8).cast(),
            1,
            ptr::null_mut(),
            0,
            &mut bytes_returned,
            ptr::null_mut(),
        );

        let ejected = DeviceIoControl(
            handle,
            IOCTL_STORAGE_EJECT_MEDIA,
            ptr::null(),
            0,
            ptr::null_mut(),
            0,
            &mut bytes_returned,
            ptr::null_mut(),
        );
        CloseHandle(handle);

        if ejected != 0 {
            Ok(format!("Unidad {trimmed} expulsada con seguridad."))
        } else {
            Ok(format!("Volumen {trimmed} desmontado con seguridad."))
        }
    }
}

pub fn mount_removable_drive(parent_disk: &str) -> Result<String, String> {
    let idx: u32 = parent_disk
        .trim_start_matches("Disk")
        .parse()
        .map_err(|_| format!("Disco inválido: {parent_disk}"))?;
    let script = format!(
        "$p = Get-Partition -DiskNumber {idx} -ErrorAction Stop | Where-Object {{ -not $_.DriveLetter -and $_.Type -ne 'Reserved' }} | Select-Object -First 1; \
         if (-not $p) {{ throw 'No se encontró partición montable.' }}; \
         Add-PartitionAccessPath -DiskNumber {idx} -PartitionNumber $p.PartitionNumber -AssignDriveLetter -ErrorAction Stop; \
         $p2 = Get-Partition -DiskNumber {idx} -PartitionNumber $p.PartitionNumber; \
         \"Montado en $($p2.DriveLetter):\\\""
    );
    run_powershell(&script).map(|s| s.trim().to_string())
}

pub fn read_bluetooth_state() -> (bool, bool, Vec<BluetoothDevice>) {
    let script = r#"
try {
    Add-Type -AssemblyName System.Runtime.WindowsRuntime | Out-Null
    $asTaskGeneric = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {
        $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1'
    })[0]
    function AwaitOp($op, $resultType) {
        $task = $asTaskGeneric.MakeGenericMethod($resultType).Invoke($null, @($op))
        $task.Wait() | Out-Null
        $task.Result
    }
    [Windows.Devices.Radios.Radio,Windows.System.Devices,ContentType=WindowsRuntime] | Out-Null
    $radios = AwaitOp ([Windows.Devices.Radios.Radio]::GetRadiosAsync()) ([System.Collections.Generic.IReadOnlyList[Windows.Devices.Radios.Radio]])
    $bt = $radios | Where-Object { $_.Kind -eq 'Bluetooth' } | Select-Object -First 1
    if ($bt) {
        "RADIO`tYES`t$($bt.State)"
    } else {
        "RADIO`tNO`tOff"
    }
} catch {
    $adapters = Get-PnpDevice -Class Bluetooth -ErrorAction SilentlyContinue | Where-Object { $_.InstanceId -like 'USB\*' -or $_.InstanceId -like 'PCI\*' }
    if ($adapters) {
        $on = ($adapters | Where-Object { $_.Status -eq 'OK' }).Count -gt 0
        "RADIO`tYES`t$(if ($on) { 'On' } else { 'Off' })"
    } else {
        "RADIO`tNO`tOff"
    }
}
Get-PnpDevice -Class Bluetooth -ErrorAction SilentlyContinue | Where-Object {
    $_.InstanceId -like 'BTHENUM\DEV_*' -or $_.InstanceId -like 'BTHLE\DEV_*'
} | ForEach-Object {
    $id = $_.InstanceId
    $name = if ($_.FriendlyName) { $_.FriendlyName } else { $_.Name }
    $connProp = Get-PnpDeviceProperty -InstanceId $id -KeyName '{83DA6326-97A6-4088-9453-A1923F573B29} 15' -ErrorAction SilentlyContinue
    $connected = if ($connProp -and $connProp.Data -eq $true) { '1' } else { '0' }
    $batProp = Get-PnpDeviceProperty -InstanceId $id -KeyName '{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2' -ErrorAction SilentlyContinue
    $bat = if ($batProp -and $null -ne $batProp.Data) { "$($batProp.Data)" } else { '' }
    "DEV`t$id`t$name`t$connected`t$bat"
}
"#;
    let Ok(out) = run_powershell(script) else {
        return (false, false, Vec::new());
    };
    parse_windows_bluetooth_tsv(&out)
}

pub fn parse_windows_bluetooth_tsv(output: &str) -> (bool, bool, Vec<BluetoothDevice>) {
    let mut available = false;
    let mut powered = false;
    let mut seen = HashSet::new();
    let mut devices = Vec::new();

    for line in output.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        match parts.first().copied() {
            Some("RADIO") if parts.len() >= 3 => {
                available = parts[1].trim().eq_ignore_ascii_case("YES");
                powered = parts[2].trim().eq_ignore_ascii_case("On");
            }
            Some("DEV") if parts.len() >= 4 => {
                let id = parts[1].trim();
                let name = parts[2].trim().to_string();
                let connected = parts[3].trim() == "1";
                let battery_pct = parts
                    .get(4)
                    .and_then(|s| s.trim().parse::<u8>().ok())
                    .map(|p| p.min(100));
                let mac = extract_bt_mac(id).unwrap_or_else(|| id.to_string());
                if name.is_empty() || !seen.insert(mac.clone()) {
                    continue;
                }
                let icon_kind = guess_bt_kind(&name);
                devices.push(BluetoothDevice {
                    mac,
                    name,
                    connected,
                    paired: true,
                    battery_pct,
                    icon_kind,
                });
            }
            _ => {}
        }
    }

    devices.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then_with(|| b.paired.cmp(&a.paired))
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });

    (available, powered, devices)
}

fn extract_bt_mac(instance_id: &str) -> Option<String> {
    let idx = instance_id.find("DEV_")?;
    let hex: String = instance_id[idx + 4..]
        .chars()
        .take_while(|c| c.is_ascii_hexdigit())
        .collect();
    if hex.len() != 12 {
        return None;
    }
    let upper = hex.to_ascii_uppercase();
    Some(format!(
        "{}:{}:{}:{}:{}:{}",
        &upper[0..2],
        &upper[2..4],
        &upper[4..6],
        &upper[6..8],
        &upper[8..10],
        &upper[10..12]
    ))
}

fn guess_bt_kind(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    if lower.contains("headphone")
        || lower.contains("buds")
        || lower.contains("airpods")
        || lower.contains("audio")
        || lower.contains("wh-")
        || lower.contains("wf-")
        || lower.contains("speaker")
        || lower.contains("headset")
    {
        "Audio".into()
    } else if lower.contains("keyboard") || lower.contains("keychron") || lower.contains("teclado") {
        "Teclado".into()
    } else if lower.contains("mouse") || lower.contains("mx master") || lower.contains("ratón") {
        "Ratón".into()
    } else if lower.contains("controller")
        || lower.contains("dualsense")
        || lower.contains("xbox")
        || lower.contains("gamepad")
    {
        "Mando".into()
    } else if lower.contains("iphone") || lower.contains("galaxy") || lower.contains("pixel") {
        "Móvil".into()
    } else {
        "Bluetooth".into()
    }
}

pub fn set_bluetooth_power(on: bool) -> Result<(), String> {
    let state_enum = if on { "On" } else { "Off" };
    let script = format!(
        "Add-Type -AssemblyName System.Runtime.WindowsRuntime | Out-Null; \
         $asTaskGeneric = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {{ $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' }})[0]; \
         function AwaitOp($op, $resultType) {{ $t = $asTaskGeneric.MakeGenericMethod($resultType).Invoke($null, @($op)); $t.Wait() | Out-Null; $t.Result }}; \
         [Windows.Devices.Radios.Radio,Windows.System.Devices,ContentType=WindowsRuntime] | Out-Null; \
         $radios = AwaitOp ([Windows.Devices.Radios.Radio]::GetRadiosAsync()) ([System.Collections.Generic.IReadOnlyList[Windows.Devices.Radios.Radio]]); \
         $bt = $radios | Where-Object {{ $_.Kind -eq 'Bluetooth' }} | Select-Object -First 1; \
         if (-not $bt) {{ throw 'Adaptador Bluetooth no encontrado.' }}; \
         $res = AwaitOp ($bt.SetStateAsync([Windows.Devices.Radios.RadioState]::{state_enum})) ([Windows.Devices.Radios.RadioAccessStatus]); \
         if ($res -ne 'Allowed') {{ throw \"Windows denegó el cambio de estado ($res).\" }}"
    );
    run_powershell(&script).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_windows_bluetooth_and_mac() {
        let sample = "\
RADIO\tYES\tOn
DEV\tBTHENUM\\DEV_AC800A4F19C2\\8&1234&0&BLUETOOTHDEVICE_AC800A4F19C2\tSony WH-1000XM5\t1\t84
DEV\tBTHLE\\DEV_E45F01882B10\\7&5678&0&0000\tLogitech MX Master 3S\t0\t67
";
        let (avail, powered, devs) = parse_windows_bluetooth_tsv(sample);
        assert!(avail);
        assert!(powered);
        assert_eq!(devs.len(), 2);
        assert_eq!(devs[0].mac, "AC:80:0A:4F:19:C2");
        assert!(devs[0].connected);
        assert_eq!(devs[0].battery_pct, Some(84));
        assert_eq!(devs[0].icon_kind, "Audio");
        assert_eq!(devs[1].mac, "E4:5F:01:88:2B:10");
        assert!(!devs[1].connected);
        assert_eq!(devs[1].icon_kind, "Ratón");
    }

    #[test]
    fn parses_windows_usb_and_removable_tsv() {
        let usb_sample = "\
USB\\VID_046D&PID_C548\\6&1A2B3C4D&0&4\tLogi Bolt Receiver\tLogitech
USB\\ROOT_HUB30\\4&1234&0&0\tUSB Root Hub (USB 3.0)\t(Standard USB HUBs)
";
        let usbs = parse_windows_usb_tsv(usb_sample);
        assert_eq!(usbs.len(), 1);
        assert_eq!(usbs[0].name, "Logi Bolt Receiver");
        assert_eq!(usbs[0].manufacturer, "Logitech");
        assert_eq!(usbs[0].port, "VID_046D:PID_C548");

        let rem_sample = "E:\tDisk1\tSanDisk Ultra\t61500000000\tE:\\\n";
        let drives = parse_windows_removable_tsv(rem_sample);
        assert_eq!(drives.len(), 1);
        assert_eq!(drives[0].device, "E:");
        assert_eq!(drives[0].parent_disk, "Disk1");
        assert_eq!(drives[0].mount_point.as_deref(), Some("E:\\"));
    }
}
