#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod ui;
use gpui_kit::*;

fn main() {
    application().with_assets(QuasarAssets).run(|cx| {
        init(cx);
        component::Theme::change(component::ThemeMode::Dark, None, cx);
        let theme = component::Theme::global_mut(cx);
        theme.colors.primary = rgb(0xb9a4ff).into();
        theme.colors.primary_foreground = rgb(0x19191c).into();
        theme.colors.primary_hover = rgb(0xc9baff).into();
        theme.colors.primary_active = rgb(0xa58ae8).into();
        theme.colors.ring = rgb(0xb9a4ff).into();
        theme.colors.button_primary = rgb(0xb9a4ff).into();
        theme.colors.button_primary_foreground = rgb(0x19191c).into();
        theme.colors.button_primary_hover = rgb(0xc9baff).into();
        theme.colors.button_primary_active = rgb(0xa58ae8).into();
        theme.font_size = px(14.);
        theme.focus_ring = false;
        theme.radius = px(8.);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(1280.), px(840.)),
                cx,
            ))),
            titlebar: Some(TitlebarOptions {
                title: Some("Quasar".into()),
                ..Default::default()
            }),
            window_min_size: Some(size(px(920.), px(620.))),
            ..Default::default()
        };
        if let Err(error) = open_window(options, cx, |window, cx| {
            cx.new(|cx| ui::Shell::new(window, cx))
        }) {
            eprintln!("Не удалось открыть Quasar: {error:#}");
            cx.quit();
        }
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.activate(true);
    });
}

struct QuasarAssets;
impl AssetSource for QuasarAssets {
    fn load(&self, path: &str) -> Result<Option<std::borrow::Cow<'static, [u8]>>> {
        if path == "quasar.png" {
            Ok(Some(std::borrow::Cow::Borrowed(include_bytes!(
                "../assets/quasar.png"
            ))))
        } else {
            assets::AllAssets.load(path)
        }
    }
    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        assets::AllAssets.list(path)
    }
}
