# Universal Android Profiler (UAP)

Zero-root Android hardware profiler, per-frame FPS monitor, and HyperOS optimizer built in Rust (`egui` / `eframe`).

[![Rust](https://img.shields.io/badge/Rust-Native-orange?logo=rust)](https://www.rust-lang.org/)
[![Windows](https://img.shields.io/badge/Windows-x64-0078D6?logo=windows)](https://github.com/tkpch04/universal-android-profiler/releases)
[![Zero Root](https://img.shields.io/badge/ADB-Zero%20Root-22C55E?logo=android)](#usage)
[![License: MIT](https://img.shields.io/badge/License-MIT-FACC15.svg)](LICENSE)

> **[Live HTML Report Demo](https://tkpch04.github.io/universal-android-profiler/demo/report.html)**

| Dashboard | Hardware Sensors |
| :---: | :---: |
| ![Dashboard](docs/screenshots/dashboard.png) | ![Hardware Sensors](docs/screenshots/sensors.png) |

## What It Measures

- **FPS & Frame Pacing (`SurfaceFlinger --latency`):** Captures raw per-frame `actualPresentTime` deltas (ignoring SystemUI/GameTurbo overlays). Computes true per-frame **1% Low**, **0.1% Low**, **P95/P99**, and refresh-rate-aware **Missed / Jank / Big Jank** counters.
- **Thermals & Provenance (`HAL` / `Sysfs` / `Cluster` / `N/A`):** Reads live `ThermalHAL` (`dumpsys thermalservice`) with `/sys/class/thermal/` fallback across Snapdragon, MediaTek, Exynos, and Tensor. Tags every sensor domain by source and never fabricates per-core temps from cluster zones.
- **CPU, GPU, RAM & Battery Power:** Per-core CPU load & clock (`/proc/stat`, `scaling_cur_freq`), GPU VRAM (`dumpsys gpu`), RAM/ZRAM (`/proc/meminfo`), multi-process Game PSS (`dumpsys meminfo`), and fuel-gauge battery power (`ibat`/`vbat` or `power_supply/battery`) with charging-state detection.
- **Offline Reports & 1-Click Auto-Save:** Saves self-contained HTML + CSV reports, PNG screenshots, and JSON snapshots directly to your configured output folder (`reports/`, `screenshots/`, `snapshots/`).
- **Zero-Root Tweaks & HyperOS Module:** Standard AOSP tweaks (refresh rate, animation scale, blurs, App Freezer, Fixed Perf Mode, `cmd game` scale/FPS override, Wireless ADB, 1-click Exit Dev Mode) on any Android device, plus auto-detected HyperOS/MIUI tweaks and protected debloater on Xiaomi, Redmi, and POCO.

## Usage

1. Download `UAP-vX.Y.Z-windows-x64.zip` from [Releases](https://github.com/tkpch04/universal-android-profiler/releases) and extract it (Google Platform-Tools `adb/` is bundled).
2. Enable **USB debugging** in Android Developer Options *(on HyperOS, also enable **USB debugging (Security settings)**)*.
3. Run `UAP.exe`, pick your output folder, and plug in your device. For accurate unplugged battery wattage, use **Toolbox > Auto-Connect Wi-Fi** and unplug USB.

All tweaks run in ADB userspace and can be undone via **Revert All to Stock**.

## Build from Source

```powershell
git clone https://github.com/tkpch04/universal-android-profiler.git
cd universal-android-profiler/rust-app
cargo test
cargo build --release
```

Binary output: `rust-app/target/release/UAP.exe`.

## Author & License

Created by **Timothy Kenneth** ([@tkpch04](https://github.com/tkpch04)). MIT License ([LICENSE](LICENSE)).
