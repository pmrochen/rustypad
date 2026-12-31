//! rustypad's look: rustyfiles' palette (Windows 11 Fluent surfaces over Mica, soft corners, calm
//! secondary text), the window material, and the gpui-component theme kept in step with both.

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::*;
use rp_core::settings::{BackdropPref, ThemePref};

pub const RADIUS: Pixels = px(8.);
pub const RADIUS_SM: Pixels = px(6.);
/// Height of the title bar that holds the tabs. rustyfiles has 40, and 32 in the compact window; what
/// is more here makes the gap above the tabs 10 px, and 3 px in the compact tab strip.
pub const TITLEBAR_H: f32 = 41.;
pub const TITLEBAR_H_COMPACT: f32 = 34.;

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub dark: bool,
    /// Window background drawn over the material (see-through so Mica shows).
    pub window_bg: Hsla,
    pub titlebar_bg: Hsla,
    /// The editor's surface.
    pub content_bg: Hsla,
    /// Opaque surface for menus, dialogs and popups.
    pub card_bg: Hsla,
    pub tile_bg: Hsla,
    pub border: Hsla,
    pub divider: Hsla,
    pub text: Hsla,
    pub text_secondary: Hsla,
    pub text_tertiary: Hsla,
    pub accent: Hsla,
    pub accent_text: Hsla,
    pub hover: Hsla,
    pub pressed: Hsla,
    pub selection: Hsla,
    pub tab_active: Hsla,
    pub danger: Hsla,
    // change markers (Notepad Pro's colours)
    pub added: Hsla,
    pub modified: Hsla,
    pub removed: Hsla,
}

fn hex(c: u32) -> Hsla {
    rgb(c).into()
}

fn hexa(c: u32, a: f32) -> Hsla {
    let mut h: Hsla = rgb(c).into();
    h.a = a;
    h
}

/// 0xRRGGBB from "#rrggbb".
pub fn parse_hex(s: &str) -> Option<u32> {
    let s = s.trim().strip_prefix('#')?;
    (s.len() == 6).then(|| u32::from_str_radix(s, 16).ok()).flatten()
}

/// The accent: the colour chosen in Settings, else Windows' accent, else Fluent blue.
pub fn accent(dark: bool, s: &rp_core::settings::Settings) -> Hsla {
    let chosen = parse_hex(&s.accent_color);
    match chosen.or_else(rp_win::system::accent_color) {
        // a lighter tone on dark surfaces, a deeper one on light ones (Fluent's light2 / dark1)
        Some(c) => {
            let mut h = hex(c);
            if dark {
                h.l = (h.l + 0.18).min(0.82);
            } else {
                h.l = (h.l - 0.06).max(0.25);
            }
            h
        }
        None => hex(if dark { 0x60CDFF } else { 0x005FB8 }),
    }
}

impl Palette {
    pub fn light(accent: Hsla) -> Self {
        Self {
            dark: false,
            window_bg: hexa(0xF3F3F3, 0.30),
            titlebar_bg: hexa(0xEBEBEB, 0.0),
            content_bg: hexa(0xFFFFFF, 0.62),
            card_bg: hex(0xF9F9F9),
            tile_bg: hexa(0xFFFFFF, 0.70),
            border: hexa(0x000000, 0.07),
            divider: hexa(0x000000, 0.07),
            text: hexa(0x000000, 0.90),
            text_secondary: hexa(0x000000, 0.62),
            text_tertiary: hexa(0x000000, 0.45),
            accent,
            accent_text: hex(0xFFFFFF),
            hover: hexa(0x000000, 0.04),
            pressed: hexa(0x000000, 0.07),
            selection: hexa(0x000000, 0.06),
            tab_active: hexa(0xFFFFFF, 0.70),
            danger: hex(0xC42B1C),
            added: hex(0x34A048),
            modified: hex(0xDC8214),
            removed: hex(0xD23C3C),
        }
    }

    pub fn dark(accent: Hsla) -> Self {
        Self {
            dark: true,
            window_bg: hexa(0x202020, 0.40),
            titlebar_bg: hexa(0x1C1C1C, 0.0),
            content_bg: hexa(0x141414, 0.45),
            card_bg: hex(0x2C2C2C),
            tile_bg: hexa(0xFFFFFF, 0.0512),
            border: hexa(0xFFFFFF, 0.08),
            divider: hexa(0xFFFFFF, 0.07),
            text: hexa(0xFFFFFF, 0.94),
            text_secondary: hexa(0xFFFFFF, 0.70),
            text_tertiary: hexa(0xFFFFFF, 0.46),
            accent,
            accent_text: hexa(0x000000, 0.90),
            hover: hexa(0xFFFFFF, 0.06),
            pressed: hexa(0xFFFFFF, 0.10),
            selection: hexa(0xFFFFFF, 0.085),
            tab_active: hexa(0xFFFFFF, 0.06),
            danger: hex(0xFF99A4),
            added: hex(0x60AA60),
            modified: hex(0xE0963C),
            removed: hex(0xE05C5C),
        }
    }

    /// Pure black for OLED screens: every surface black and opaque.
    pub fn black(accent: Hsla) -> Self {
        Self {
            window_bg: hex(0x000000),
            content_bg: hex(0x000000),
            card_bg: hex(0x0A0A0A),
            tile_bg: hexa(0xFFFFFF, 0.04),
            border: hexa(0xFFFFFF, 0.14),
            divider: hexa(0xFFFFFF, 0.12),
            text: hex(0xFFFFFF),
            text_secondary: hexa(0xFFFFFF, 0.72),
            text_tertiary: hexa(0xFFFFFF, 0.50),
            hover: hexa(0xFFFFFF, 0.08),
            pressed: hexa(0xFFFFFF, 0.12),
            selection: hexa(0xFFFFFF, 0.11),
            tab_active: hexa(0xFFFFFF, 0.08),
            ..Self::dark(accent)
        }
    }

    /// The palette for a window, from the theme setting and the system's light/dark mode.
    pub fn for_window(window: &Window, cx: &App) -> Self {
        let theme = crate::settings::get(cx).theme;
        let dark = match theme {
            ThemePref::Light => false,
            ThemePref::Dark | ThemePref::Black => true,
            ThemePref::System => matches!(window.appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark),
        };
        let a = accent(dark, crate::settings::get(cx));
        let mut p = match theme {
            ThemePref::Black => return Self::black(a),
            _ if dark => Self::dark(a),
            _ => Self::light(a),
        };
        if solid(cx) {
            // no material: Windows 11's plain window colour
            p.window_bg = if p.dark { hex(0x202020) } else { hex(0xF3F3F3) };
            p.content_bg = if p.dark { hex(0x1C1C1C) } else { hex(0xFBFBFB) };
        }
        p
    }

    pub fn selection_bg(&self) -> Hsla {
        self.accent.opacity(if self.dark { 0.38 } else { 0.28 })
    }
}

/// Whether windows are drawn without a material (chosen, black theme, or not available).
pub fn solid(cx: &App) -> bool {
    let s = crate::settings::get(cx);
    s.backdrop == BackdropPref::Solid || s.theme == ThemePref::Black || !materials_available()
}

pub fn materials_available() -> bool {
    rp_win::system::materials_available()
}

/// The window background GPUI asks the system for.
pub fn background_appearance(cx: &App) -> WindowBackgroundAppearance {
    if solid(cx) {
        return WindowBackgroundAppearance::Opaque;
    }
    match crate::settings::get(cx).backdrop {
        BackdropPref::Mica => WindowBackgroundAppearance::MicaBackdrop,
        BackdropPref::MicaAlt => WindowBackgroundAppearance::MicaAltBackdrop,
        BackdropPref::Acrylic => WindowBackgroundAppearance::Blurred,
        BackdropPref::Solid => WindowBackgroundAppearance::Opaque,
    }
}

/// The editor font: the first installed family of the chosen one (a family or a stack, see
/// `rp_core::settings::DEFAULT_FONT`), else of the default stack.
pub fn editor_font(fonts: &TextSystem, chosen: &str) -> String {
    use std::sync::OnceLock;
    static NAMES: OnceLock<Vec<String>> = OnceLock::new();
    let names = NAMES.get_or_init(|| fonts.all_font_names());
    let installed = |n: &str| names.iter().find(|f| f.eq_ignore_ascii_case(n)).cloned();
    // the chosen family or stack, then the default stack for when none of it is installed
    let mut stack = rp_core::settings::font_stack(chosen);
    stack.extend(rp_core::settings::font_stack(rp_core::settings::DEFAULT_FONT));
    stack
        .iter()
        .find_map(|family| match family.to_ascii_lowercase().as_str() {
            // CSS's generic names: the system's UI monospace (macOS only), the system's monospace
            "ui-monospace" => {
                if cfg!(target_os = "macos") {
                    installed("SF Mono")
                } else {
                    None
                }
            }
            "monospace" => system_monospace(&installed),
            _ => installed(family),
        })
        .unwrap_or_else(|| stack.first().cloned().unwrap_or_default())
}

/// The system's own monospace font (CSS's `monospace`): Consolas on Windows and Menlo on macOS, as
/// browsers have it; on Linux the family fontconfig gives for `monospace` (asked once, only when
/// no font of the stack is installed), else a family most distributions ship.
fn system_monospace(installed: &impl Fn(&str) -> Option<String>) -> Option<String> {
    if cfg!(windows) {
        return installed("Consolas").or_else(|| installed("Courier New"));
    }
    if cfg!(target_os = "macos") {
        return installed("Menlo").or_else(|| installed("Courier"));
    }
    static FONTCONFIG: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    let asked = FONTCONFIG.get_or_init(|| {
        let out = std::process::Command::new("fc-match").args(["--format=%{family[0]}", "monospace"]).output().ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string()).filter(|f| !f.is_empty())
    });
    asked.as_deref().and_then(installed).or_else(|| {
        ["DejaVu Sans Mono", "Noto Sans Mono", "Liberation Mono", "Ubuntu Sans Mono", "Ubuntu Mono"].into_iter().find_map(installed)
    })
}

/// The menus' solid background (Settings › Appearance › Popup menu material), where the material
/// itself cannot be shown: menus drawn inside the window, or popups without materials (Windows 10,
/// the Black theme). A material shows as the solid colour Windows itself uses for it when
/// transparency effects are off (WinUI's fallback colours); Automatic and Acrylic are the flyouts'
/// acrylic one. Independent of the window's own Background material.
pub fn menu_bg(p: &Palette, cx: &App) -> Hsla {
    use rp_core::settings::MenuMaterial;
    if crate::settings::get(cx).theme == ThemePref::Black {
        return p.card_bg;
    }
    match (crate::settings::get(cx).menu_material, p.dark) {
        (MenuMaterial::Mica, false) => hex(0xF3F3F3),
        (MenuMaterial::Mica, true) => hex(0x202020),
        (MenuMaterial::MicaAlt, false) => hex(0xDADADA),
        (MenuMaterial::MicaAlt, true) => hex(0x0A0A0A),
        (MenuMaterial::Solid, false) => hex(0xFFFFFF),
        (MenuMaterial::Solid, true) => hex(0x1C1C1C),
        (MenuMaterial::Automatic | MenuMaterial::Acrylic, _) => p.card_bg,
    }
}

/// The colour of the menus' popup frame: the dividers' between their rows, laid over the menu's
/// background. Windows draws the frame of a popup level in one opaque colour (`rp_win::popup`),
/// so the divider's see-through colour is worked out here against the colour under it.
///
/// A menu on Acrylic is a window that is never active (the main window keeps the keyboard), and
/// Windows draws an inactive window's Acrylic as one flat colour whatever is behind it: #D3D3D3
/// in Light and #545454 in Dark, measured on Windows 11 (build 26300, December 2026; the dividers
/// over them, #C4C4C4 and #606060, matched a frame worked out from these). Mica's colours are
/// `menu_bg`'s.
pub fn menu_frame(p: &Palette, cx: &App) -> Hsla {
    use rp_core::settings::MenuMaterial;
    let s = crate::settings::get(cx);
    let acrylic =
        materials_available() && s.theme != ThemePref::Black && matches!(s.menu_material, MenuMaterial::Automatic | MenuMaterial::Acrylic);
    let under = if acrylic { hex(if p.dark { 0x545454 } else { 0xD3D3D3 }) } else { menu_bg(p, cx) };
    let (over, under) = (p.divider.to_rgb(), under.to_rgb());
    let mix = |a: f32, b: f32| a * over.a + b * (1. - over.a);
    Rgba { r: mix(over.r, under.r), g: mix(over.g, under.g), b: mix(over.b, under.b), a: 1. }.into()
}

/// Whether to animate (Settings › Appearance › Animations, or Windows' own setting).
pub fn animate(cx: &App) -> bool {
    match crate::settings::get(cx).animations {
        rp_core::settings::AnimPref::On => true,
        rp_core::settings::AnimPref::Off => false,
        rp_core::settings::AnimPref::System => rp_win::system::animations_enabled(),
    }
}

/// The colour of a pop-up that stands over the window, or on its own. The window's colour is see-through over a
/// material (Mica); the pop-up takes the colour of a window without one (Windows 11's plain window colour).
pub fn popup_bg(p: &Palette) -> Hsla {
    if p.window_bg.a >= 1. { p.window_bg } else { hex(if p.dark { 0x202020 } else { 0xF3F3F3 }) }
}

/// Puts the palette, font and zoom into gpui-component's theme, and the material behind the window.
pub fn apply(window: &mut Window, cx: &mut App) {
    let p = apply_colors(window, cx);
    window.set_background_appearance(background_appearance(cx));
    // The material's light/dark variant follows the app's theme, not Windows' setting. GPUI sets it
    // from Windows' setting when the window opens and when that setting changes, the second time
    // after the appearance observers have run, so it is set here once now and once more on the next
    // frame (after GPUI's own).
    if let Some(hwnd) = native_hwnd(window) {
        let dark = p.dark;
        rp_win::system::set_window_dark(hwnd, dark);
        window.on_next_frame(move |_, _| rp_win::system::set_window_dark(hwnd, dark));
    }
}

/// Puts the palette, font and zoom into gpui-component's theme (menus, inputs, the editor).
pub fn apply_colors(window: &mut Window, cx: &mut App) -> Palette {
    let p = Palette::for_window(window, cx);
    let s = crate::settings::get(cx).clone();
    let mode = if p.dark { ThemeMode::Dark } else { ThemeMode::Light };
    if Theme::global(cx).mode != mode {
        Theme::change(mode, None, cx);
    }
    let popover = menu_bg(&p, cx);
    Theme::update(cx, |t| {
        t.mono_font_family = editor_font(window.text_system(), &s.font_family).into();
        t.mono_font_size = px(s.zoomed_font_size());
        t.radius = RADIUS_SM;
        t.radius_lg = RADIUS;
        t.background = p.window_bg;
        t.foreground = p.text;
        t.muted_foreground = p.text_secondary;
        t.border = p.border;
        t.popover = popover;
        t.popover_foreground = p.text;
        t.accent = p.hover;
        t.accent_foreground = p.text;
        t.primary = p.accent;
        t.primary_hover = p.accent.opacity(0.9);
        t.primary_active = p.accent.opacity(0.8);
        t.primary_foreground = p.accent_text;
        // Fluent's accent button (dialogs' main button)
        t.button_primary = p.accent;
        t.button_primary_hover = p.accent.opacity(0.9);
        t.button_primary_active = p.accent.opacity(0.8);
        t.button_primary_foreground = p.accent_text;
        t.ring = p.accent;
        t.slider_bar = p.accent;
        t.caret = p.text;
        t.selection = p.selection_bg();
        t.title_bar = p.titlebar_bg;
        t.title_bar_border = gpui_kit::transparent_black();
        t.list_hover = p.hover;
        t.list_active = p.selection;
        t.list_active_border = p.accent;
        t.switch = p.text_tertiary;
        t.input = p.border;
        t.window_border = p.border;
        // how much a dialog dims the window under it: as the Print dialog and the Settings pop-up do
        t.overlay = black().opacity(0.35);
        t.link = p.accent;
        // The editor's own colours: the current line's band (Highlight the current line; off: no colour
        // at all), and for the rest none, so that the editor takes them from the theme above. Since 1.1
        // gpui-component's syntect build reads its stock theme's `editor.*` colours, which are not the
        // palette's (a white strip behind the line numbers in the Light theme).
        let band = s.highlight_current_line.then_some(p.hover);
        let style = &t.highlight_theme.style;
        if style.editor_active_line != band || style.editor_background.is_some() {
            let mut highlight = (*t.highlight_theme).clone();
            let style = &mut highlight.style;
            style.editor_active_line = band;
            style.editor_background = None;
            style.editor_foreground = None;
            style.editor_line_number = None;
            style.editor_active_line_number = None;
            style.editor_invisible = None;
            style.editor_gutter_background = None;
            t.highlight_theme = std::sync::Arc::new(highlight);
        }
    });
    p
}

/// The window's Win32 handle (Windows only).
pub fn native_hwnd(window: &Window) -> Option<isize> {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        // (GPUI's own `window_handle` is another thing: the trait's is the native one)
        if let Ok(handle) = HasWindowHandle::window_handle(window)
            && let RawWindowHandle::Win32(w) = handle.as_raw()
        {
            return Some(w.hwnd.get());
        }
        None
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        None
    }
}
