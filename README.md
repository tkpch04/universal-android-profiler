# Universal Android Profiler (UAP)

**Zero-Root Android Hardware Profiler, Per-Frame FPS Telemetry & HyperOS Optimizer**

[![Rust](https://img.shields.io/badge/Rust-Native%20Desktop-orange?logo=rust)](https://www.rust-lang.org/)
[![Platform](https://img.shields.io/badge/Windows-x64%20Portable-0078D6?logo=windows)](https://github.com/tkpch04/universal-android-profiler/releases)
[![Zero Root](https://img.shields.io/badge/Android-Zero--Root%20ADB-22C55E?logo=android)](#safety-first-zero-root--100-reversible)
[![License: MIT](https://img.shields.io/badge/License-MIT-FACC15.svg)](LICENSE)

Universal Android Profiler (**UAP**) is a lightweight, native Rust (`egui` / `eframe`) desktop utility for real-time Android frame-pacing analysis, hardware telemetry, and non-root system optimization. Built to work across **Snapdragon, MediaTek, Exynos, and Google Tensor** devices with zero APK installation on the phone, plus an auto-detected **HyperOS / MIUI** optimization module for Xiaomi, Redmi, and POCO phones.

---

## Visual Showcase

> **[View Interactive HTML Benchmark Report Live Demo](https://tkpch04.github.io/universal-android-profiler/demo/report.html)**
> *(Self-contained offline report with synchronized crosshairs across FPS, CPU/GPU thermals, battery power, and sensor provenance.)*

| Dashboard & Profiles | Hardware Sensors & Provenance |
| :---: | :---: |
| ![UAP Dashboard](docs/screenshots/dashboard.png) | ![UAP Hardware Sensors](docs/screenshots/sensors.png) |

---

## Telemetry Engineering & Provenance

Unlike generic overlay counters, UAP separates **hardware-measured values**, **derived metrics**, and **restricted sensors**:

- **True Per-Frame SurfaceFlinger Pacing:** Captures raw individual `actualPresentTime` frame deltas via `dumpsys SurfaceFlinger --latency <layer>` (ignoring HyperOS/SystemUI/GameTurbo overlays). Computes **true per-frame 1% Low, 0.1% Low, P95, and P99 frame times** from the full session frame array rather than tick averages.
- **Refresh-Rate-Aware Stutter Detection:** Reads the exact panel refresh period from SurfaceFlinger line 0 and combines it with a rolling 3-frame median cadence to separate **Missed Deadlines**, **Stutters (Janks)**, and **Severe Stutters (Big Janks)** accurately at 60Hz, 90Hz, 120Hz, and 144Hz without false positives on 60 FPS games running on 120Hz displays.
- **Sensor Provenance Badges (`HAL` / `Sysfs` / `Cluster` / `N/A`):**
  - Prioritizes Android `ThermalHAL` (`dumpsys thermalservice`, live HAL section only) and backfills from `/sys/class/thermal/`.
  - Covers **Qualcomm Snapdragon**, **MediaTek Dimensity/Helio**, **Samsung Exynos**, and **Google Tensor** thermal zone naming.
  - Never fabricates fake per-core temperatures from cluster zones, and renders SELinux-restricted sysfs counters (such as KGSL GPU load on non-root Android 16) honestly as `--` instead of `0%`.
- **Battery Power & Charging State Awareness:** Reads hardware fuel-gauge `ibat`/`vbat` or `/sys/class/power_supply/battery/`, preserves signed current direction, detects USB/AC/Wireless charging via `dumpsys battery`, and clearly flags when external power makes battery current a net flow (use 1-click **Wireless ADB** for true unplugged discharge wattage).

---

## Safety First: Zero-Root & 100% Reversible

- **No Root & No Bootloader Unlock:** Every read and tweak runs purely in ADB userspace (`settings put`, `pm`, `dumpsys`, `cmd`). No APK or daemon is ever installed on your phone.
- **OEM Auto-Detection:** Standard Android profiler, sensor, and AOSP tweaks work on any Android device. HyperOS-specific tweaks (`ram_expand_size`, `speed_mode`, `MSA`, `PowerKeeper`) are automatically gated to Xiaomi/Redmi/POCO devices.
- **Bootloop Guardrails:** Critical packages (`com.xiaomi.joyose`, `com.miui.powerkeeper`, `com.xiaomi.finddevice`, `com.xiaomi.xmsf`, `com.miui.packageinstaller`, `com.android.systemui`) are hard-protected from removal.
- **1-Click Undo & Banking Safe Exit:** Undo tweaks via **Revert All to Stock**, and turn off Developer Options + USB/Wireless Debugging in one click via **Exit Dev Mode (Safe)** when done so banking, e-wallet, and anti-cheat apps work normally again.

---

## Key Features

- **Live Monitor:** Real-time FPS, frame time, true per-frame 1% Low, missed deadlines/janks, CPU load, SoC thermals, battery wattage, RAM/Game PSS, and Before-vs-After baseline pinning.
- **Hardware Sensors:** Per-core CPU0-CPU7 load/clock/temp (or honest cluster zones), GPU/NPU/DDR/Modem/Skin/Battery thermals, live GPU VRAM (`dumpsys gpu`), ZRAM breakdown, Per-Core Graphs, and Thermal Map.
- **Offline Interactive HTML + CSV Export:** Self-contained dark-mode HTML benchmark report with synchronized crosshairs, peak/avg/1% Low reference lines, sensor provenance table, and raw CSV export.
- **Tweaks, Profiles & Debloater:** Universal Android tweaks (refresh rate lock, 0.5x animations, blur reduction, App Freezer, Fixed Perf Mode, low-latency touch, per-game `cmd game` scale/FPS override) + HyperOS ad/telemetry debloater with JSON backup/restore.
- **Toolbox & Wireless ADB:** 1-click auto Wi-Fi IPv4/IPv6 ADB connect, APK sideloader, ART speed-profile compiler, `fstrim`, screenshot capture, and built-in ADB shell.

---

## Quick Start (Users)

1. **Download:** Grab `UAP-vX.Y.Z-windows-x64.zip` from the [Releases](https://github.com/tkpch04/universal-android-profiler/releases) page and extract it anywhere (Google Platform-Tools `adb/` is already bundled).
2. **Enable USB Debugging:** On your phone, go to `Settings > About phone`, tap `Build number` (or `OS version` on HyperOS) 7 times, then enable **USB debugging** in Developer Options *(on HyperOS, also enable **USB debugging (Security settings)**)*.
3. **Run `UAP.exe`:** Plug in your phone via USB, tap **Allow** on the prompt, and UAP connects automatically. For accurate unplugged wattage profiling, use **Toolbox > Auto-Connect Wi-Fi** and unplug USB.

---

## Build from Source (Developers)

Requires [Rust stable](https://rustup.rs/) on Windows:

```powershell
git clone https://github.com/tkpch04/universal-android-profiler.git
cd universal-android-profiler/rust-app
cargo test
cargo build --release
```

The standalone binary is built at `rust-app/target/release/UAP.exe`. Place Google Platform-Tools (`adb.exe`, `AdbWinApi.dll`, `AdbWinUsbApi.dll`) in an `adb/` folder next to `UAP.exe` (or have `adb` on your `PATH`).

---

## Credits & License

Created and maintained by **Timothy Kenneth** ([@tkpch04](https://github.com/tkpch04)).

Licensed under the **MIT License**. See [LICENSE](LICENSE) for details.
