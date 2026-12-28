use egui::Color32;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const APP_NAME: &str = "Universal Android Profiler";
pub const APP_SHORT: &str = "UAP";
pub const APP_VERSION: &str = "2.1.1";
pub const APP_AUTHOR: &str = "Timothy Kenneth";
pub const GITHUB_REPO: &str = "tkpch04/universal-android-profiler";
pub const GITHUB_URL: &str = "https://github.com/tkpch04/universal-android-profiler";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AccentTheme {
    ForgeGold,
    CyberCyan,
    HyperGreen,
    CrimsonRed,
    Ultraviolet,
}

#[allow(dead_code)]
impl AccentTheme {
    pub const ALL: &'static [AccentTheme] = &[
        AccentTheme::ForgeGold,
        AccentTheme::CyberCyan,
        AccentTheme::HyperGreen,
        AccentTheme::CrimsonRed,
        AccentTheme::Ultraviolet,
    ];

    pub fn name(&self) -> &'static str {
        match self {
            AccentTheme::ForgeGold => "Forge Gold",
            AccentTheme::CyberCyan => "Cyber Cyan",
            AccentTheme::HyperGreen => "Hyper Green",
            AccentTheme::CrimsonRed => "Crimson Red",
            AccentTheme::Ultraviolet => "Ultraviolet",
        }
    }

    pub fn color(&self) -> Color32 {
        match self {
            AccentTheme::ForgeGold => Color32::from_rgb(250, 204, 21), // #FACC15 POCO Yellow
            AccentTheme::CyberCyan => Color32::from_rgb(56, 189, 248),
            AccentTheme::HyperGreen => Color32::from_rgb(34, 197, 94),
            AccentTheme::CrimsonRed => Color32::from_rgb(244, 63, 94),
            AccentTheme::Ultraviolet => Color32::from_rgb(168, 85, 247),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub dark_mode: bool,
    pub ui_scale: f32,
    pub accent: AccentTheme,
    pub poll_interval_ms: u64,
    pub chart_window_sec: usize,
    pub auto_refresh_on_start: bool,
    pub auto_save_on_stop: bool,
    pub custom_adb_path: String,
    pub export_dir: String,
    pub target_refresh_hz: u32,
    pub show_welcome: bool,
}

pub fn default_output_dir() -> PathBuf {
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let docs = PathBuf::from(profile).join("Documents").join("UAP");
        return docs;
    }
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("UAP_Data")))
        .unwrap_or_else(|| PathBuf::from("UAP_Data"))
}

impl Default for AppConfig {
    fn default() -> Self {
        let default_export = default_output_dir();
        Self {
            dark_mode: true,
            ui_scale: 1.05,
            accent: AccentTheme::ForgeGold,
            poll_interval_ms: 500,
            chart_window_sec: 180,
            auto_refresh_on_start: true,
            auto_save_on_stop: false,
            custom_adb_path: String::new(),
            export_dir: default_export.display().to_string(),
            target_refresh_hz: 0, // 0 = auto-detect panel max Hz
            show_welcome: true,
        }
    }
}

impl AppConfig {
    pub fn output_root(&self) -> PathBuf {
        let raw = self.export_dir.trim();
        let root = if raw.is_empty() {
            default_output_dir()
        } else {
            PathBuf::from(raw)
        };
        let _ = std::fs::create_dir_all(&root);
        root
    }

    pub fn reports_dir(&self) -> PathBuf {
        let d = self.output_root().join("reports");
        let _ = std::fs::create_dir_all(&d);
        d
    }

    pub fn screenshots_dir(&self) -> PathBuf {
        let d = self.output_root().join("screenshots");
        let _ = std::fs::create_dir_all(&d);
        d
    }

    pub fn snapshots_dir(&self) -> PathBuf {
        let d = self.output_root().join("snapshots");
        let _ = std::fs::create_dir_all(&d);
        d
    }
    pub fn config_path() -> PathBuf {
        if let Ok(appdata) = std::env::var("APPDATA") {
            let dir = PathBuf::from(&appdata).join("UAP");
            let _ = std::fs::create_dir_all(&dir);
            return dir.join("config.json");
        }
        PathBuf::from("uap_config.json")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(txt) = std::fs::read_to_string(&path) {
            if let Ok(cfg) = serde_json::from_str::<AppConfig>(&txt) {
                return cfg;
            }
        }
        // Seamless one-time migration from legacy HyperForge config if present
        if let Ok(appdata) = std::env::var("APPDATA") {
            let legacy = PathBuf::from(appdata).join("HyperForge").join("config.json");
            if let Ok(txt) = std::fs::read_to_string(&legacy) {
                if let Ok(cfg) = serde_json::from_str::<AppConfig>(&txt) {
                    let _ = cfg.save();
                    return cfg;
                }
            }
        }
        Self::default()
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(&path, json).map_err(|e| e.to_string())
    }
}
