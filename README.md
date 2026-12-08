<p align="center">
  <img src="assets/periramance.png" alt="Periramance Logo" width="140" />
</p>

<h1 align="center">Periramance</h1>

<p align="center">
  Native Linux system & performance monitor built in Rust with <code>eframe</code> / <code>egui</code>.
</p>

---

## Features

- **Overview** — Real-time CPU, GPU, RAM/swap, and battery telemetry with rolling 60-sample charts and configurable refresh intervals (plus pause/resume).
- **Processes** — Searchable, sortable process table (CPU, GPU, Memory, Name, PID, Status) with batch termination (`SIGTERM` / `SIGKILL`), confirmation dialogs, and built-in protection against killing critical system or kernel processes (`systemd`, display managers, `pipewire`, etc.).
- **Storage** — Mounted disks, capacity/usage breakdown, and quick access to mount points.
- **Network** — Active interfaces, IP addresses, and live RX/TX throughput graphs.
- **Devices** — Bluetooth control (power, scan, connect/disconnect, battery levels), USB device inventory, and removable drive management.
- **System** — Hardware, GPU, kernel, and OS details at a glance.
- **Lightweight & Native** — Compiled with LTO and symbol stripping into a single native binary with a dark technical UI and embedded assets.

## Requirements

- **OS:** Linux (X11 or Wayland)
- **Build:** Rust toolchain with Edition 2024 support (`rustc` / `cargo` 1.85+)
- **Optional runtime tools:**
  - `nvidia-smi` for NVIDIA GPU utilization, VRAM, and per-process GPU metrics
  - `bluetoothctl` / `udisksctl` for Bluetooth and removable drive actions
  - `lspci`, `ip`, `xdg-open` for hardware/network inspection and opening paths

## Installation

Clone the repository and run the installer script:

```bash
git clone https://github.com/markush0f/periramance.git
cd periramance
./install.sh
```

`install.sh` builds the release binary (if not already built), installs it to `~/.local/bin/periramance`, installs the application icon to `~/.local/share/icons/hicolor/256x256/apps/periramance.png`, and registers `Periramance` in your desktop application menu (`~/.local/share/applications/periramance.desktop`).

Make sure `~/.local/bin` is in your `PATH` if you want to launch `periramance` from the terminal.

### Run without installing

```bash
cargo run --release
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
| `src/devices.rs` | Bluetooth, USB, and removable storage inspection/control |
| `src/advisor.rs` | Protected system/kernel process classification |
| `src/theme.rs` | Dark technical theme, custom vector icons, and embedded logo |
| `assets/periramance.png` | Transparent 256×256 RGBA application logo |
| `install.sh` | Local Linux binary, icon, and `.desktop` installer |
