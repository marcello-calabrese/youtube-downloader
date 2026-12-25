//! The app's colours, fonts and corner radii, for the light and dark themes.

use gpui_kit::component::{ActiveTheme, Theme, ThemeMode};
use gpui_kit::{App, Hsla, Window, px, rgb};
use youtube_downloader::store::ThemeChoice;

/// One theme's colours as `0xRRGGBB`.
struct Palette {
    background: u32,
    card: u32,
    border: u32,
    foreground: u32,
    muted: u32,
    muted_foreground: u32,
    primary: u32,
    primary_hover: u32,
    primary_active: u32,
    on_primary: u32,
    switch_off: u32,
    error: u32,
    warning: u32,
}

const LIGHT: Palette = Palette {
    background: 0xF4F7F6,
    card: 0xFFFFFF,
    border: 0xDCE4E2,
    foreground: 0x14201F,
    muted: 0xE9EFED,
    muted_foreground: 0x586968,
    primary: 0x0F766E,
    primary_hover: 0x0C625C,
    primary_active: 0x0A524D,
    on_primary: 0xFFFFFF,
    switch_off: 0xC3CFCC,
    error: 0xB42318,
    warning: 0x8A5A00,
};

const DARK: Palette = Palette {
    background: 0x0F1416,
    card: 0x182022,
    border: 0x2A3538,
    foreground: 0xE8EEEE,
    muted: 0x222C2F,
    muted_foreground: 0x9AA9AB,
    primary: 0x2DD4BF,
    primary_hover: 0x5EE0D0,
    primary_active: 0x20B8A5,
    on_primary: 0x06231F,
    switch_off: 0x3A474A,
    error: 0xFF8A7A,
    warning: 0xF2C14E,
};

/// Shows the light or dark theme for `choice`, following Windows for `System`.
pub fn apply(choice: ThemeChoice, window: &mut Window, cx: &mut App) {
    let mode = match choice {
        ThemeChoice::System => ThemeMode::from(window.appearance()),
        ThemeChoice::Light => ThemeMode::Light,
        ThemeChoice::Dark => ThemeMode::Dark,
    };
    Theme::change(mode, Some(window), cx);
    // `Theme::change` reloads the default colours, so ours go on afterwards.
    let palette = if cx.theme().is_dark() { DARK } else { LIGHT };
    Theme::update(cx, |theme| {
        theme.font_family = "Segoe UI Variable Text".into();
        theme.radius = px(8.);
        theme.radius_lg = px(14.);

        let color = |hex: u32| -> Hsla { rgb(hex).into() };
        let p = &palette;
        let k = &mut theme.colors;
        k.background = color(p.background);
        k.foreground = color(p.foreground);
        k.border = color(p.border);
        k.input = color(p.border);
        k.popover = color(p.card);
        k.popover_foreground = color(p.foreground);
        k.group_box = color(p.card);
        k.muted = color(p.muted);
        k.muted_foreground = color(p.muted_foreground);
        k.secondary = color(p.muted);
        k.secondary_foreground = color(p.foreground);
        k.accent = color(p.muted);
        k.accent_foreground = color(p.foreground);
        k.skeleton = color(p.muted);
        k.primary = color(p.primary);
        k.primary_hover = color(p.primary_hover);
        k.primary_active = color(p.primary_active);
        k.primary_foreground = color(p.on_primary);
        k.button_primary = color(p.primary);
        k.button_primary_hover = color(p.primary_hover);
        k.button_primary_active = color(p.primary_active);
        k.button_primary_foreground = color(p.on_primary);
        k.ring = color(p.primary);
        k.caret = color(p.foreground);
        k.selection = color(p.primary).opacity(0.3);
        k.progress_bar = color(p.primary);
        k.switch = color(p.switch_off);
        k.switch_thumb = color(0xFFFFFF);
        k.title_bar = color(p.background);
        k.title_bar_border = color(p.background);
        k.tab_bar_segmented = color(p.muted);
        k.tab_active = color(p.card);
        k.tab_active_foreground = color(p.foreground);
        k.tab_foreground = color(p.muted_foreground);
        k.danger = color(p.error);
        k.warning = color(p.warning);
    });
}
