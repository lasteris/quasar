use gpui_kit::{
    component::{Theme, ThemeMode},
    *,
};
use std::borrow::Cow;

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: u32,
    pub panel: u32,
    pub card: u32,
    pub border: u32,
    pub text: u32,
    pub muted: u32,
    pub accent: u32,
    pub on_accent: u32,
    pub selected: u32,
    pub error_bg: u32,
    pub error_text: u32,
    pub warning: u32,
    pub green: u32,
    pub green_bg: u32,
    pub cyan: u32,
    pub cyan_bg: u32,
    pub blue: u32,
    pub purple: u32,
    pub purple_bg: u32,
    pub amber_bg: u32,
    pub emerald: u32,
}

const GRAPHITE: Palette = Palette {
    bg: 0x08090c,
    panel: 0x040406,
    card: 0x0e1015,
    border: 0x1a1d26,
    text: 0xe2e6ee,
    muted: 0x768094,
    accent: 0x7aa2f7,
    on_accent: 0x040406,
    selected: 0x161922,
    error_bg: 0x200d11,
    error_text: 0xf87171,
    warning: 0xfbbf24,
    green: 0x4ade80,
    green_bg: 0x0a1c13,
    cyan: 0x38bdf8,
    cyan_bg: 0x091924,
    blue: 0x60a5fa,
    purple: 0xc084fc,
    purple_bg: 0x160e21,
    amber_bg: 0x1d1509,
    emerald: 0x34d399,
};
const PAPER: Palette = Palette {
    bg: 0xf6f3ed,
    panel: 0xeae6df,
    card: 0xfffdf9,
    border: 0xd4cdc2,
    text: 0x292b2a,
    muted: 0x626961,
    accent: 0x3d6652,
    on_accent: 0xfffdf9,
    selected: 0xd9e3d9,
    error_bg: 0xfbe9e7,
    error_text: 0xb91c1c,
    warning: 0xb45309,
    green: 0x15803d,
    green_bg: 0xe4f5ea,
    cyan: 0x0e7490,
    cyan_bg: 0xe2f2f8,
    blue: 0x1d4ed8,
    purple: 0x7c3aed,
    purple_bg: 0xf1e8fe,
    amber_bg: 0xfdf2d6,
    emerald: 0x0f766e,
};

struct UiFont(SharedString);
impl Global for UiFont {}

pub fn init(cx: &mut App) {
    let result = cx.text_system().add_fonts(vec![
        Cow::Borrowed(include_bytes!("../assets/fonts/Inter.ttf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/Inter-Italic.ttf")),
    ]);
    let family = match result {
        Ok(()) => "Inter",
        Err(error) => {
            eprintln!("Не удалось загрузить Inter: {error:#}");
            "Segoe UI"
        }
    };
    cx.set_global(UiFont(family.into()));
    apply(false, cx);
}

pub fn palette(cx: &App) -> Palette {
    if Theme::global(cx).is_dark() {
        GRAPHITE
    } else {
        PAPER
    }
}

pub fn apply(light: bool, cx: &mut App) {
    // Theme::update synchronizes legacy colors, component tokens and GPUI Base.
    Theme::change(
        if light {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        },
        None,
        cx,
    );
    let p = if light { PAPER } else { GRAPHITE };
    let font = cx.global::<UiFont>().0.clone();
    Theme::update(cx, |theme| {
        theme.font_family = font;
        theme.font_size = px(14.);
        theme.mono_font_size = px(13.);
        theme.radius = px(8.);
        theme.radius_lg = px(14.);
        theme.focus_ring = false;
        let c = &mut theme.colors;
        c.background = rgb(p.bg).into();
        c.foreground = rgb(p.text).into();
        c.border = rgb(p.border).into();
        c.input = rgb(p.border).into();
        c.caret = rgb(p.text).into();
        c.muted = rgb(p.card).into();
        c.muted_foreground = rgb(p.muted).into();
        c.accent = rgb(p.selected).into();
        c.accent_foreground = rgb(p.text).into();
        c.primary = rgb(p.accent).into();
        c.primary_foreground = rgb(p.on_accent).into();
        c.primary_hover = rgb(if light { 0x315442 } else { 0x93b8ff }).into();
        c.primary_active = rgb(if light { 0x294735 } else { 0x5b8ef0 }).into();
        c.ring = rgb(p.accent).into();
        c.button_primary = c.primary;
        c.button_primary_foreground = c.primary_foreground;
        c.button_primary_hover = c.primary_hover;
        c.button_primary_active = c.primary_active;
        c.button = rgb(p.card).into();
        c.button_foreground = rgb(p.text).into();
        c.button_hover = rgb(p.selected).into();
        c.button_active = rgb(p.selected).into();
        c.secondary = c.button;
        c.secondary_foreground = c.button_foreground;
        c.secondary_hover = c.button_hover;
        c.secondary_active = c.button_active;
        c.button_secondary = c.secondary;
        c.button_secondary_foreground = c.secondary_foreground;
        c.button_secondary_hover = c.secondary_hover;
        c.button_secondary_active = c.secondary_active;
        c.popover = rgb(p.card).into();
        c.popover_foreground = rgb(p.text).into();
        c.sidebar = rgb(p.panel).into();
        c.sidebar_foreground = rgb(p.text).into();
        c.sidebar_border = rgb(p.border).into();
        c.sidebar_accent = rgb(p.selected).into();
        c.sidebar_accent_foreground = rgb(p.text).into();
        c.sidebar_primary = rgb(p.accent).into();
        c.sidebar_primary_foreground = rgb(p.on_accent).into();
        c.list = rgb(p.card).into();
        c.list_head = rgb(p.panel).into();
        c.list_hover = rgb(p.selected).into();
        c.list_active = rgb(p.selected).into();
        c.list_active_border = rgb(p.border).into();
        c.list_highlight_foreground = rgb(p.accent).into();
        c.drag_border = rgb(p.accent).into();
        c.drop_target = rgb(p.selected).into();
        c.selection = Hsla {
            a: 0.22,
            ..rgb(p.accent).into()
        };
        c.link = rgb(p.accent).into();
        c.link_hover = c.link;
        c.link_active = c.link;
        c.scrollbar = Hsla::transparent_black();
        c.scrollbar_thumb = rgb(if light { p.border } else { 0x1e222d }).into();
        c.scrollbar_thumb_hover = rgb(if light { p.muted } else { 0x363d4f }).into();
    });
}
