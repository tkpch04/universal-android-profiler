# HyperForge

**Universal HyperOS Optimizer & Real-Time Telemetry Suite for Xiaomi, Redmi & POCO**

[![Built with Rust](https://img.shields.io/badge/Rust-egui%20%2F%20eframe-orange?logo=rust)](https://www.rust-lang.org/)
[![Platform](https://img.shields.io/badge/Platform-Windows%20x64-0078D6?logo=windows)](https://github.com/tkpch04/hyperforge/releases)
[![Zero Root](https://img.shields.io/badge/ADB-Zero--Root%20%26%20Reversible-22C55E)](#safety-first-zero-root--100-reversible)
[![Devices](https://img.shields.io/badge/HyperOS-Snapdragon%20%26%20MediaTek-FACC15)](#key-features)
[![License: MIT](https://img.shields.io/badge/License-MIT-71717A.svg)](LICENSE)

> Native ~6 MB Windows executable written in Rust + OpenGL. Zero Electron, zero MS Edge WebView2, zero Python runtime, and bundled Google Platform-Tools ADB out of the box.

---

## Visual Showcase

| Dashboard & Profiles | Hardware Sensors (Snapdragon & MediaTek) |
|---|---|
| ![HyperForge Dashboard](docs/screenshots/dashboard.png) | ![HyperForge Hardware Sensors](docs/screenshots/sensors.png) |

**[View Interactive HTML Benchmark Report Live Demo (GitHub Pages)](https://tkpch04.github.io/hyperforge/demo/report.html)**  
*(Offline self-contained benchmark export with Peak / Avg / 1% Low reference lines, synchronized crosshair, and per-core thermal tables.)*

---

## Safety First: Zero-Root & 100% Reversible

HyperForge operates strictly in standard Android ADB userspace (`settings put`, `cmd`, `pm`) without touching system partitions:

- **No Root & No Bootloader Unlock Required:** Your bootloader stays locked, OTA updates stay intact, and warranty-sensitive partitions are never modified.
- **Hard Bootloop & System Protection:** Critical HyperOS packages (`com.xiaomi.joyose`, `com.miui.powerkeeper`, `com.xiaomi.finddevice`, `com.xiaomi.xmsf`, `com.miui.packageinstaller`, `com.miui.home`, `com.miui.securitycenter`) are hard-blocked from removal so Game Turbo, refresh rate switching, and system boot remain safe.
- **One-Click Full Restore:** Every tweak and user-0 package removal can be undone anytime via **Revert All to Stock** or **Restore Selected**.
- **Banking & Anti-Cheat Safe Exit:** Sensitive apps (mobile banking, digital wallets, government ID apps, and anti-cheat games) often detect active Developer Options or Wireless ADB. Click **Exit Dev Mode (Safe)** when finished to turn off Wireless Debugging, USB Debugging, and Developer Options in one click. *(If you used Wireless ADB `TCP/IP 5555`, restart your phone once afterward to close the port.)*

---

## Key Features

### Dashboard & One-Click Optimization Profiles
- Auto-detects connected Xiaomi, Redmi, or POCO model, codename, HyperOS/Android version, SoC, and display panel max refresh rate (`60 / 90 / 120 / 144 Hz`).
- **4 Universal Profiles:** *Balanced Daily*, *Max Gaming*, *Mid-Range Boost* (eliminates Control Center blur/transparency stutters on Redmi & mid-range devices), and *Battery Focus*.
- **Notification Fixer:** One-click Doze whitelist for WhatsApp, Telegram, Discord, Gmail, or any package to stop delayed HyperOS notifications.
- **Advanced & Experimental Controls (Reversible):** Safe PowerKeeper thermal cap cache reset (`pm clear`, keeps Game Turbo intact), Phantom Process Killer bypass, HyperOS Speed Mode + Graphics Driver override, low-latency touch thresholds, and per-game Android Game Mode / render downscaler (`0.65x` - `1.0x`, `60/90/120 FPS`).

### Live Performance Monitor
- Real-time **SurfaceFlinger FPS** locked to the foreground game surface (automatically filters out HyperOS system overlays like Game Turbo, NotificationShade, and StatusBar).
- Live **Frame Time (`Avg`, `P95`, `P99`)**, **1% Low**, **0.1% Low**, **Janks (`>33.4ms`)**, **Big Janks (`>50ms`)**, and **FPS/Watt** efficiency.
- **Pin Baseline:** Snapshot a before-tweak run to track live `+/- FPS`, `+/- C`, and `+/- W` deltas side by side.
- Live-adjustable sampling intervals (`250ms` to `5s`) and rolling chart windows (`60s` to `600s`).

### Hardware Sensors (Snapdragon & MediaTek)
- **Vendor-Agnostic Thermal Engine:** Prioritizes `dumpsys thermalservice` (resilient on Android 15/16 SELinux policies) with `/sys/class/thermal/` fallback across both **Qualcomm Snapdragon** (`cpuss`, `gpuss`, `nsphmx/hvx`, `skin-msm`, `ddr`, `mdmss`) and **MediaTek Dimensity/Helio** (`mtktscpu`, `soc_max`, `mtktsgpu`, `mtktsAP`, `mdla/apu`).
- **Normalized Power Telemetry:** Automatically normalizes discharging current magnitude (`.abs()`) and microampere/milliampere (`uA`/`mA`) & microvolt/millivolt (`uV`/`mV`) units into accurate live **Watts**, **mA**, and **Volts**.
- **Per-Core CPU0-CPU7** load, live/max clocks, and individual thermal graphs, plus **Memory / ZRAM / Multi-Process Game PSS** breakdown and **Graceful GPU Fallbacks** (never reports fake `0%` when sysfs nodes are restricted).
- **1-Click Wireless ADB (IPv4 & IPv6):** Pulls your phone's Wi-Fi IP over USB and connects wirelessly so you can measure true unplugged battery wattage.

### Offline Interactive HTML + CSV Benchmark Export
- Exports a standalone `.html` report (zero external CDN required) alongside raw `.csv` telemetry data.
- Includes Peak, Average, 1% Low, and 0.1% Low chart reference lines, synchronized hover crosshair across FPS/Thermal/Power charts, FPS stability distribution bar, and per-core / GPU peak summary tables.

---

## Quick Start (For Users)

1. **Download:** Grab the latest `HyperForge-v*-windows-x64.zip` from [GitHub Releases](https://github.com/tkpch04/hyperforge/releases) and extract it anywhere (ADB is already bundled inside `adb/`).
2. **Enable USB Debugging on your phone:**
   - Open *Settings > About phone* and tap **OS version** 7 times to unlock Developer Options.
   - Open *Additional settings > Developer options* and enable **USB debugging** AND **USB debugging (Security settings)**.
3. **Run `HyperForge.exe`:** Plug in your phone via USB, tap **Allow** on the RSA prompt, and HyperForge connects automatically.

---

## Build from Source (For Developers)

Requirements: [Rust stable toolchain](https://rustup.rs/) (Windows x64).

```bash
git clone https://github.com/tkpch04/hyperforge.git
cd hyperforge/rust-app
cargo test
cargo build --release
```

The standalone binary is built at `rust-app/target/release/HyperForge.exe`. Place Google Platform-Tools (`adb.exe`, `AdbWinApi.dll`, `AdbWinUsbApi.dll`) in an `adb/` folder next to `HyperForge.exe` (or ensure `adb` is in your system `PATH`).

---

## Credits & License

Created by **Timothy Kenneth**.  
Not affiliated with Xiaomi Corporation.

Licensed under the [MIT License](LICENSE).
