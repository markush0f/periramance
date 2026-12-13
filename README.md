<p align="center">
  <img src="assets/periramance.png" alt="Periramance Logo" width="140" />
</p>

<h1 align="center">Periramance</h1>

<p align="center">
  Native Linux & Windows system & performance monitor built in Rust with <code>eframe</code> / <code>egui</code>.
</p>

---

## Features

- **Overview** — Real-time CPU, GPU, RAM/swap, and battery telemetry with rolling 60-sample charts and configurable refresh intervals (plus pause/resume).
- **Processes** — Searchable, sortable process table (CPU, GPU, Memory, Name, PID, Status) with graceful & forced termination, confirmation dialogs, and built-in protection against killing critical system or kernel processes (`systemd`, `pipewire`, `csrss.exe`, `dwm.exe`, `lsass.exe`, etc.).
- **Storage** — Mounted disks, live disk read/write throughput, capacity/usage breakdown, and quick access to mount points.
- **Network** — Active interfaces, IP addresses, gateway/DNS, and live RX/TX throughput graphs.
- **Devices** — Bluetooth control (power, scan/settings, device inventory, battery levels), USB device inventory, and removable drive management (mount/open/safe eject).
- **System** — Hardware, GPU, BIOS, kernel/build, and OS details at a glance.
- **Lightweight & Native** — Compiled with LTO and symbol stripping into a single native binary with a dark technical UI and embedded assets.

## Requirements

- **OS:** Linux (X11 or Wayland) or Windows 10 / 11 (x64)
- **Build:** Rust toolchain with Edition 2024 support (`rustc` / `cargo` 1.85+)
  - On Windows: Visual Studio Build Tools with MSVC (`x86_64-pc-windows-msvc`)
- **Optional runtime tools:**
  - `nvidia-smi` for NVIDIA GPU utilization, VRAM, temperature, power, and per-process GPU metrics (Linux & Windows; AMD/Intel GPUs are monitored natively via sysfs on Linux and PDH/Registry on Windows)
  - Linux only: `bluetoothctl` / `udisksctl` for Bluetooth and removable drive actions, `lspci`, `ip`, `xdg-open`

## Installation

### Linux

Clone the repository and run the installer script:

```bash
git clone https://github.com/markush0f/periramance.git
cd periramance
./install.sh
```

`install.sh` builds the release binary (if not already built), installs it to `~/.local/bin/periramance`, installs the application icon to `~/.local/share/icons/hicolor/256x256/apps/periramance.png`, and registers `Periramance` in your desktop application menu (`~/.local/share/applications/periramance.desktop`).

Make sure `~/.local/bin` is in your `PATH` if you want to launch `periramance` from the terminal.

### Windows

Clone the repository and run the PowerShell installer:

```powershell
git clone https://github.com/markush0f/periramance.git
cd periramance
.\install.ps1
```

`install.ps1` builds `target\release\periramance.exe` (with the embedded Windows icon and GUI subsystem), installs it to `%LOCALAPPDATA%\Programs\Periramance\`, adds it to your user `PATH`, and creates a Start Menu shortcut.

Optional flags:
- `.\install.ps1 -DesktopShortcut` — also creates a Desktop shortcut
- `.\install.ps1 -NoPath` — skips adding the install folder to user `PATH`
- `.\install.ps1 -Rebuild` — forces a fresh release build
- `.\install.ps1 -Uninstall` — removes the installed binary, shortcuts, and `PATH` entry

### Run without installing

```bash
cargo run --release
```

### Web Demo (WASM / Docker)

You can also run the interactive WebAssembly demo with simulated telemetry:

```bash
docker compose up --build
```

## Development

Run the test suite:

```bash
cargo test
```

### Project Structure

| Path | Description |
| --- | --- |
| `src/main.rs` | Application entry point, window setup, and refresh loop |
| `src/ui.rs` | `egui` layout, tabs, process table, and interactive actions |
| `src/monitor.rs` | CPU, GPU, memory, disk, network, battery, and process telemetry |
| `src/monitor_mock.rs` | Simulated telemetry backend for the WebAssembly demo |
| `src/platform_win.rs` | Native Windows Win32/PDH/IPHelper/Registry/CIM telemetry & device control |
| `src/devices.rs` | Bluetooth, USB, and removable storage inspection/control |
| `src/advisor.rs` | Protected system/kernel process classification (Linux & Windows) |
| `src/theme.rs` | Dark technical theme, custom vector icons, and embedded logo |
| `build.rs` | Generates `.ico` and embeds Windows executable icon/version metadata |
| `assets/periramance.png` | Transparent 256×256 RGBA application logo |
| `install.sh` | Local Linux binary, icon, and `.desktop` installer |
| `install.ps1` | Local Windows binary, Start Menu shortcut, and `PATH` installer |
