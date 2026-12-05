#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod appearance;
mod ui;
mod window_layout;
use gpui_kit::*;

fn main() {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--quasar-cli-hook")) {
        if let Some(path) = std::env::args_os().nth(2) {
            quasar::cli::hooks::entry(std::path::Path::new(&path));
        }
        return;
    }
    application().with_assets(QuasarAssets).run(|cx| {
        init(cx);
        appearance::init(cx);
        let display = cx.primary_display();
        let work_area = display
            .as_ref()
            .map(|display| display.visible_bounds())
            .unwrap_or_else(|| Bounds::new(point(px(0.), px(0.)), size(px(1280.), px(900.))));
        let (bounds, minimum_size) = window_layout::startup_geometry(work_area);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            display_id: display.map(|display| display.id()),
            titlebar: Some(TitlebarOptions {
                title: Some("Quasar".into()),
                ..Default::default()
            }),
            window_min_size: Some(minimum_size),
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
