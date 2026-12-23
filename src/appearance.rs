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
    pub elevated: u32,
    pub border: u32,
    pub border_subtle: u32,
    pub text: u32,
    pub muted: u32,
    pub accent: u32,
    pub on_accent: u32,
    pub selected: u32,
    pub brand: u32,
    pub brand_soft: u32,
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
    bg: 0x0e1015,
    panel: 0x0a0b0f,
    card: 0x14171f,
    elevated: 0x1a1e28,
    border: 0x262a36,
    border_subtle: 0x1b1e28,
    text: 0xd5d2cb,
    muted: 0x86858f,
    accent: 0x9b87f0,
    on_accent: 0x0b0c10,
    selected: 0x1d202b,
    brand: 0x9b87f0,
    brand_soft: 0x211936,
    error_bg: 0x241416,
    error_text: 0xe08080,
    warning: 0xdca95a,
    green: 0x76bc90,
    green_bg: 0x112118,
    cyan: 0x76aec4,
    cyan_bg: 0x111f26,
    blue: 0x84a0c6,
    purple: 0xb096df,
    purple_bg: 0x1c1528,
    amber_bg: 0x241c10,
    emerald: 0x6db096,
};
const PAPER: Palette = Palette {
    bg: 0xf6f3ed,
    panel: 0xebe7e0,
    card: 0xfffdf9,
    elevated: 0xffffff,
    border: 0xd4cdc2,
    border_subtle: 0xe3ddd3,
    text: 0x26282a,
    muted: 0x64686d,
    accent: 0x5c46c2,
    on_accent: 0xfffdf9,
    selected: 0xe3def5,
    brand: 0x6348c7,
    brand_soft: 0xefeafd,
    error_bg: 0xfbe9e7,
    error_text: 0xb91c1c,
    warning: 0xb45309,
    green: 0x15803d,
    green_bg: 0xe4f5ea,
    cyan: 0x0e7490,
    cyan_bg: 0xe2f2f8,
    blue: 0x1d4ed8,
    purple: 0x6d3fd6,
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
        c.primary_hover = rgb(if light { 0x4f3aae } else { 0xb19ff7 }).into();
        c.primary_active = rgb(if light { 0x433096 } else { 0x8771e6 }).into();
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
        c.scrollbar_thumb = rgb(if light { p.border } else { 0x2a2d36 }).into();
        c.scrollbar_thumb_hover = rgb(if light { p.muted } else { 0x43464f }).into();
    });
}
