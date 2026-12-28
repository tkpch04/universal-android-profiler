use crate::config::AppConfig;
use eframe::egui::{self, Color32, CornerRadius, Stroke, Vec2};

pub const POCO_YELLOW: Color32 = Color32::from_rgb(250, 204, 21); // #FACC15
pub const SUCCESS: Color32 = Color32::from_rgb(34, 197, 94);       // #22C55E
pub const WARNING: Color32 = Color32::from_rgb(245, 158, 11);      // #F59E0B
pub const DANGER: Color32 = Color32::from_rgb(239, 68, 68);        // #EF4444

// Restrained multi-series chart strokes (used ONLY on multi-line plots, never rainbow labels)
pub const SERIES_A: Color32 = Color32::from_rgb(250, 204, 21); // Primary: POCO Yellow
pub const SERIES_B: Color32 = Color32::from_rgb(228, 228, 231); // Crisp light neutral
pub const SERIES_C: Color32 = Color32::from_rgb(148, 163, 184); // Muted slate
pub const SERIES_D: Color32 = Color32::from_rgb(100, 116, 139); // Deep slate
pub const SERIES_E: Color32 = Color32::from_rgb(161, 161, 170); // Zinc 400
pub const SERIES_F: Color32 = Color32::from_rgb(82, 82, 91);    // Zinc 600

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg_main: Color32,        // #0D0E11
    pub bg_sidebar: Color32,     // #101216
    pub bg_card: Color32,        // #14161A
    pub bg_hover: Color32,       // #1C1F26
    pub border: Color32,         // #23262E
    pub border_strong: Color32,  // #323642
    pub text_primary: Color32,   // #F4F4F5
    pub text_secondary: Color32, // #A1A1AA
    pub text_muted: Color32,     // #71717A
    pub plot_bg: Color32,        // #101216
    pub series_a: Color32,
    pub series_b: Color32,
    pub series_c: Color32,
    pub series_d: Color32,
    pub series_e: Color32,
    pub series_f: Color32,
}

impl Palette {
    pub fn dark() -> Self {
        Self {
            bg_main: Color32::from_rgb(13, 14, 17),
            bg_sidebar: Color32::from_rgb(16, 18, 22),
            bg_card: Color32::from_rgb(20, 22, 26),
            bg_hover: Color32::from_rgb(28, 31, 38),
            border: Color32::from_rgb(35, 38, 46),
            border_strong: Color32::from_rgb(50, 54, 66),
            text_primary: Color32::from_rgb(244, 244, 245),
            text_secondary: Color32::from_rgb(161, 161, 170),
            text_muted: Color32::from_rgb(113, 113, 122),
            plot_bg: Color32::from_rgb(16, 18, 22),
            series_a: SERIES_A,
            series_b: SERIES_B,
            series_c: SERIES_C,
            series_d: SERIES_D,
            series_e: SERIES_E,
            series_f: SERIES_F,
        }
    }

    pub fn light() -> Self {
        Self {
            bg_main: Color32::from_rgb(250, 250, 252),
            bg_sidebar: Color32::from_rgb(244, 244, 245),
            bg_card: Color32::from_rgb(255, 255, 255),
            bg_hover: Color32::from_rgb(236, 236, 240),
            border: Color32::from_rgb(228, 228, 231),
            border_strong: Color32::from_rgb(200, 200, 208),
            text_primary: Color32::from_rgb(24, 24, 27),
            text_secondary: Color32::from_rgb(82, 82, 91),
            text_muted: Color32::from_rgb(113, 113, 122),
            plot_bg: Color32::from_rgb(244, 244, 246),
            series_a: Color32::from_rgb(180, 83, 9),   // High-contrast deep amber
            series_b: Color32::from_rgb(24, 24, 27),   // Charcoal
            series_c: Color32::from_rgb(51, 65, 85),   // Slate 700
            series_d: Color32::from_rgb(15, 118, 110), // Deep teal
            series_e: Color32::from_rgb(100, 116, 139),// Slate 500
            series_f: Color32::from_rgb(63, 63, 70),   // Zinc 700
        }
    }

    pub fn for_mode(dark: bool) -> Self {
        if dark { Self::dark() } else { Self::light() }
    }
}

/// Strictly semantic temperature text color:
/// Normal (<60C) = neutral crisp primary text (NO rainbow colors!),
/// Elevated (60-74.9C) = Amber, Throttling/Critical (>=75C) = Red.
pub fn semantic_temp_text(p: Palette, temp_c: f32) -> Color32 {
    if temp_c >= 75.0 {
        DANGER
    } else if temp_c >= 60.0 {
        WARNING
    } else {
        p.text_primary
    }
}

/// Strictly semantic thermal progress bar fill:
/// Cool/Normal (<55C) = Green, Elevated (55-74.9C) = Amber, Critical (>=75C) = Red.
pub fn semantic_temp_bar(temp_c: f32) -> Color32 {
    if temp_c >= 75.0 {
        DANGER
    } else if temp_c >= 55.0 {
        WARNING
    } else {
        SUCCESS
    }
}

/// Strictly semantic utilization bar fill (neutral unless high/critical).
pub fn semantic_load_bar(p: Palette, pct: f32) -> Color32 {
    if pct >= 90.0 {
        DANGER
    } else if pct >= 75.0 {
        WARNING
    } else {
        p.text_secondary
    }
}

/// Never display raw "null", "undefined", "unknown", or empty ADB strings.
/// Returns (sanitized_display, is_muted_default).
pub fn sanitize_setting(raw: &str, fallback: &str) -> (String, bool) {
    let t = raw.trim();
    if t.is_empty()
        || t.eq_ignore_ascii_case("null")
        || t.eq_ignore_ascii_case("undefined")
        || t.eq_ignore_ascii_case("unknown")
        || t == "--"
    {
        (fallback.to_string(), true)
    } else {
        (t.to_string(), false)
    }
}

pub fn apply_visuals(ctx: &egui::Context, cfg: &AppConfig) {
    // Use zoom_factor instead of set_pixels_per_point so Windows native DPI (100%/125%/150%/200%
    // across 1080p/1440p/4K monitors) is preserved automatically with zero layout overhead.
    ctx.set_zoom_factor(cfg.ui_scale.clamp(0.85, 1.5));
    let pal = Palette::for_mode(cfg.dark_mode);
    let theme = if cfg.dark_mode { egui::Theme::Dark } else { egui::Theme::Light };
    ctx.set_theme(if cfg.dark_mode {
        egui::ThemePreference::Dark
    } else {
        egui::ThemePreference::Light
    });

    let mut style = egui::Style::default();
    style.interaction.selectable_labels = false;
    style.spacing.item_spacing = Vec2::new(10.0, 8.0);
    style.spacing.button_padding = Vec2::new(12.0, 6.0);
    style.spacing.window_margin = egui::Margin::same(16);
    style.spacing.scroll = egui::style::ScrollStyle::thin();

    let mut visuals = if cfg.dark_mode {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.override_text_color = Some(pal.text_primary);
    visuals.panel_fill = pal.bg_main;
    visuals.window_fill = pal.bg_card;
    visuals.window_stroke = Stroke::new(1.0_f32, pal.border);
    visuals.extreme_bg_color = pal.plot_bg;
    visuals.faint_bg_color = pal.bg_card;

    visuals.widgets.noninteractive.bg_fill = pal.bg_main;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, pal.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, pal.text_primary);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(6);

    visuals.widgets.inactive.bg_fill = pal.bg_card;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, pal.border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, pal.text_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(6);

    visuals.widgets.hovered.bg_fill = pal.bg_hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, POCO_YELLOW.linear_multiply(0.75));
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, pal.text_primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(6);

    visuals.widgets.active.bg_fill = POCO_YELLOW;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(13, 14, 17));
    visuals.widgets.active.corner_radius = CornerRadius::same(6);

    visuals.selection.bg_fill = POCO_YELLOW.linear_multiply(0.24);
    visuals.selection.stroke = Stroke::new(1.0_f32, POCO_YELLOW);

    style.visuals = visuals;
    ctx.set_style_of(theme, style);
}

#[cfg(windows)]
pub fn apply_windows_titlebar(window_title: &str, dark: bool) -> bool {
    use std::ffi::{c_char, c_void};
    type Hwnd = *mut c_void;
    type Hmodule = *mut c_void;
    type DwmSetWindowAttributeFn = unsafe extern "system" fn(
        hwnd: Hwnd,
        dw_attribute: u32,
        pv_attribute: *const c_void,
        cb_attribute: u32,
    ) -> i32;

    #[link(name = "user32")]
    extern "system" {
        fn FindWindowW(lp_class_name: *const u16, lp_window_name: *const u16) -> Hwnd;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryA(lp_lib_file_name: *const c_char) -> Hmodule;
        fn GetProcAddress(h_module: Hmodule, lp_proc_name: *const c_char) -> *const c_void;
    }

    let wide: Vec<u16> = window_title
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), wide.as_ptr());
        if hwnd.is_null() {
            return false;
        }
        let dwm = LoadLibraryA(c"dwmapi.dll".as_ptr());
        if dwm.is_null() {
            return false;
        }
        let proc_ptr = GetProcAddress(dwm, c"DwmSetWindowAttribute".as_ptr());
        if proc_ptr.is_null() {
            return false;
        }
        let set_attr: DwmSetWindowAttributeFn = std::mem::transmute(proc_ptr);

        let use_dark: i32 = if dark { 1 } else { 0 };
        // DWMWA_USE_IMMERSIVE_DARK_MODE = 20 (Win11 / Win10 20H1+) & 19 (older Win10)
        let _ = set_attr(hwnd, 20, &use_dark as *const i32 as *const c_void, 4);
        let _ = set_attr(hwnd, 19, &use_dark as *const i32 as *const c_void, 4);
        // DWMWA_BORDER_COLOR = 34 (COLORREF = 0x00BBGGRR)
        let border_col: u32 = if dark { 0x002E_2623 } else { 0x00D8_D4D4 };
        let _ = set_attr(hwnd, 34, &border_col as *const u32 as *const c_void, 4);
        // DWMWA_CAPTION_COLOR = 35: Dark #0D0E11 -> 0x00110E0D | Light #F4F4F5 -> 0x00F5F4F4
        let caption: u32 = if dark { 0x0011_0E0D } else { 0x00F5_F4F4 };
        let _ = set_attr(hwnd, 35, &caption as *const u32 as *const c_void, 4);
        // DWMWA_TEXT_COLOR = 36
        let text_col: u32 = if dark { 0x00F5_F4F4 } else { 0x001B_1818 };
        let _ = set_attr(hwnd, 36, &text_col as *const u32 as *const c_void, 4);
        true
    }
}

#[cfg(not(windows))]
pub fn apply_windows_titlebar(_window_title: &str, _dark: bool) -> bool {
    true
}

pub fn app_icon() -> egui::IconData {
    egui::IconData {
        rgba: include_bytes!("../../assets/icon_64.rgba").to_vec(),
        width: 64,
        height: 64,
    }
}
