use crate::ui::syntax::highlight_lines;
use crate::ui::*;
use gpui_kit::StyledText;
use gpui_kit::assets::IconName;
use gpui_kit::base::TextView;
use std::path::Path;

const MAX_PREVIEW_BYTES: u64 = 256 * 1024;
const MAX_PREVIEW_LINES: usize = 600;

#[derive(Clone)]
pub(super) struct FileHistoryEntry {
    pub path: String,
    pub line: Option<usize>,
    pub raw_mode: bool,
}

pub(super) struct FileViewerState {
    pub open: bool,
    pub filter_input: Entity<InputState>,
    pub selected: usize,
    pub list_scroll: ScrollHandle,
    pub body_scroll: ScrollHandle,
    pub active_path: Option<String>,
    pub active_display: String,
    pub target_line: Option<usize>,
    pub content: Option<String>,
    pub raw_mode: bool,
    pub truncated: bool,
    pub error: Option<String>,
    pub history: Vec<FileHistoryEntry>,
    pub forward_history: Vec<FileHistoryEntry>,
}

impl FileViewerState {
    pub fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        let filter_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Найти файл в проекте…"));
        Self {
            open: false,
            filter_input,
            selected: 0,
            list_scroll: ScrollHandle::new(),
            body_scroll: ScrollHandle::new(),
            active_path: None,
            active_display: String::new(),
            target_line: None,
            content: None,
            raw_mode: false,
            truncated: false,
            error: None,
            history: Vec::new(),
            forward_history: Vec::new(),
        }
    }
}

pub(in crate::ui) fn build_file_context_menu(
    mut menu: PopupMenu,
    owner: WeakEntity<Shell>,
    path: String,
    line: Option<usize>,
    include_preview: bool,
) -> PopupMenu {
    if include_preview {
        let o = owner.clone();
        let p = path.clone();
        menu = menu.item(PopupMenuItem::new("Открыть в предпросмотре").on_click(
            move |_, window, cx| {
                let _ = o.update(cx, |this, cx| {
                    this.open_file_preview(&p, line, window, cx);
                });
            },
        ));
    }
    let o_ide = owner.clone();
    let p_ide = path.clone();
    let o_exp = owner.clone();
    let p_exp = path.clone();
    let o_copy = owner.clone();
    let p_copy = path.clone();
    let o_comp = owner;
    let p_comp = path;
    menu.item(
        PopupMenuItem::new("Открыть в IDE").on_click(move |_, window, cx| {
            let _ = o_ide.update(cx, |this, cx| {
                let folder = this
                    .workspace
                    .selected_chat
                    .as_ref()
                    .and_then(|id| this.workspace.chats.iter().find(|c| &c.id == id))
                    .and_then(|c| c.folders.first())
                    .map(String::as_str)
                    .unwrap_or("");
                workspace_tools::open_file_at_line_in_editor(
                    folder,
                    &p_ide,
                    line,
                    &this.workspace.settings.editor_command,
                );
                let name = Path::new(&p_ide)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| p_ide.clone());
                this.show_toast(format!("Открыт в IDE: {name}"), false, window, cx);
            });
        }),
    )
    .item(
        PopupMenuItem::new("Показать в Проводнике")
            .icon(IconName::FolderOpen)
            .on_click(move |_, _, cx| {
                let _ = o_exp.update(cx, |this, _| {
                    let folder = this
                        .workspace
                        .selected_chat
                        .as_ref()
                        .and_then(|id| this.workspace.chats.iter().find(|c| &c.id == id))
                        .and_then(|c| c.folders.first())
                        .map(String::as_str)
                        .unwrap_or("");
                    workspace_tools::reveal_file_in_explorer(folder, &p_exp);
                });
            }),
    )
    .separator()
    .item(
        PopupMenuItem::new("Копировать путь")
            .icon(IconName::Copy)
            .on_click(move |_, window, cx| {
                let copy_val = match line {
                    Some(ln) => format!("{p_copy}:{ln}"),
                    None => p_copy.clone(),
                };
                cx.write_to_clipboard(ClipboardItem::new_string(copy_val));
                let _ = o_copy.update(cx, |this, cx| {
                    this.show_toast("Путь к файлу скопирован", false, window, cx);
                });
            }),
    )
    .item(
        PopupMenuItem::new("@В Composer").on_click(move |_, window, cx| {
            let _ = o_comp.update(cx, |this, cx| {
                let root = this
                    .workspace
                    .selected_chat
                    .as_ref()
                    .and_then(|id| this.workspace.chats.iter().find(|c| &c.id == id))
                    .and_then(|c| c.folders.first())
                    .map(PathBuf::from);
                let rel = root
                    .as_ref()
                    .and_then(|r| Path::new(&p_comp).strip_prefix(r).ok())
                    .map(|p| p.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_else(|| p_comp.replace('\\', "/"));
                let current = this.composer.read(cx).value().to_string();
                let next = if current.is_empty() {
                    format!("@{rel} ")
                } else if current.ends_with(char::is_whitespace) {
                    format!("{current}@{rel} ")
                } else {
                    format!("{current} @{rel} ")
                };
                this.file_viewer.open = false;
                this.open_composer_popup_with(&next, window, cx);
            });
        }),
    )
}

fn is_markdown_path(path: &str) -> bool {
    matches!(
        Path::new(path)
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("md" | "markdown" | "mdx")
    )
}

fn is_svg_path(path: &str) -> bool {
    matches!(
        Path::new(path)
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("svg")
    )
}

fn is_raster_image_path(path: &str) -> bool {
    matches!(
        Path::new(path)
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("png" | "jpg" | "jpeg" | "webp" | "gif" | "ico" | "bmp")
    )
}

fn lang_for_extension(path: &str) -> &'static str {
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "rs" => "rust",
        "js" | "mjs" | "cjs" => "javascript",
        "ts" | "mts" | "cts" => "typescript",
        "tsx" => "tsx",
        "jsx" => "jsx",
        "java" => "java",
        "kt" | "kts" => "kotlin",
        "py" => "python",
        "go" => "go",
        "json" => "json",
        "toml" => "toml",
        "yaml" | "yml" => "yaml",
        "xml" | "html" | "svg" => "xml",
        "css" | "scss" => "css",
        "sql" => "sql",
        "sh" | "bash" | "zsh" => "bash",
        "ps1" => "powershell",
        "md" => "markdown",
        "c" | "h" => "c",
        "cpp" | "hpp" | "cc" => "cpp",
        _ => "text",
    }
}

fn read_file_preview(path: &Path) -> std::result::Result<(String, bool), String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("Не удалось открыть файл: {e}"))?;
    if !meta.is_file() {
        return Err("Указанный путь не является файлом.".into());
    }
    let bytes = std::fs::read(path).map_err(|e| format!("Не удалось прочитать файл: {e}"))?;
    let is_too_big = meta.len() > MAX_PREVIEW_BYTES || bytes.len() as u64 > MAX_PREVIEW_BYTES;
    let slice = if bytes.len() as u64 > MAX_PREVIEW_BYTES {
        &bytes[..MAX_PREVIEW_BYTES as usize]
    } else {
        &bytes[..]
    };
    if slice.iter().take(4096).any(|&b| b == 0) {
        return Err("Бинарный файл — откройте его во внешнем редакторе.".into());
    }
    let text = String::from_utf8_lossy(slice).into_owned();
    let total_lines = text.lines().count();
    if total_lines > MAX_PREVIEW_LINES {
        let head: String = text
            .lines()
            .take(MAX_PREVIEW_LINES)
            .collect::<Vec<_>>()
            .join("\n");
        Ok((head, true))
    } else {
        Ok((text, is_too_big))
    }
}

impl Shell {
    pub(super) fn open_file_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.file_viewer.open = true;
        self.file_viewer.active_path = None;
        self.file_viewer.active_display.clear();
        self.file_viewer.target_line = None;
        self.file_viewer.content = None;
        self.file_viewer.raw_mode = false;
        self.file_viewer.truncated = false;
        self.file_viewer.error = None;
        self.file_viewer.history.clear();
        self.file_viewer.forward_history.clear();
        self.file_viewer.selected = 0;
        self.file_viewer.list_scroll.scroll_to_item(0);
        self.file_viewer.filter_input.update(cx, |s, cx| {
            s.set_value("", window, cx);
            s.focus(window, cx);
        });
        cx.notify();
    }

    fn load_file_preview_entry(
        &mut self,
        raw_path: &str,
        line: Option<usize>,
        raw_mode: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let root = self
            .workspace
            .selected_chat
            .as_ref()
            .and_then(|id| self.workspace.chats.iter().find(|c| &c.id == id))
            .and_then(|c| c.folders.first())
            .map(PathBuf::from);
        let full_path = if Path::new(raw_path).is_absolute() {
            PathBuf::from(raw_path)
        } else if let Some(ref r) = root {
            r.join(raw_path)
        } else {
            PathBuf::from(raw_path)
        };
        let display = root
            .as_ref()
            .and_then(|r| full_path.strip_prefix(r).ok())
            .map(|rel| rel.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|| full_path.to_string_lossy().replace('\\', "/"));

        self.file_viewer.open = true;
        self.file_viewer.active_path = Some(full_path.to_string_lossy().into_owned());
        self.file_viewer.active_display = display;
        self.file_viewer.target_line = line;
        self.file_viewer.raw_mode = raw_mode;
        if let Some(ln) = line {
            self.file_viewer
                .body_scroll
                .scroll_to_item(ln.saturating_sub(6));
        } else {
            self.file_viewer.body_scroll.scroll_to_item(0);
        }
        if is_raster_image_path(&self.file_viewer.active_display) {
            if full_path.is_file() {
                self.file_viewer.content = None;
                self.file_viewer.truncated = false;
                self.file_viewer.error = None;
            } else {
                self.file_viewer.content = None;
                self.file_viewer.truncated = false;
                self.file_viewer.error = Some("Не удалось открыть изображение.".into());
            }
        } else {
            match read_file_preview(&full_path) {
                Ok((text, truncated)) => {
                    self.file_viewer.content = Some(text);
                    self.file_viewer.truncated = truncated;
                    self.file_viewer.error = None;
                }
                Err(err) => {
                    self.file_viewer.content = None;
                    self.file_viewer.truncated = false;
                    self.file_viewer.error = Some(err);
                }
            }
        }
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    pub(in crate::ui) fn open_file_preview(
        &mut self,
        raw_path: &str,
        line: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.file_viewer.history.clear();
        self.file_viewer.forward_history.clear();
        self.load_file_preview_entry(raw_path, line, false, window, cx);
    }

    pub(super) fn navigate_file_preview(
        &mut self,
        raw_path: &str,
        line: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(cur_path) = self.file_viewer.active_path.clone() {
            self.file_viewer.history.push(FileHistoryEntry {
                path: cur_path,
                line: self.file_viewer.target_line,
                raw_mode: self.file_viewer.raw_mode,
            });
            self.file_viewer.forward_history.clear();
        }
        self.load_file_preview_entry(raw_path, line, false, window, cx);
    }

    pub(super) fn file_viewer_go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(prev) = self.file_viewer.history.pop() else {
            return;
        };
        if let Some(cur_path) = self.file_viewer.active_path.clone() {
            self.file_viewer.forward_history.push(FileHistoryEntry {
                path: cur_path,
                line: self.file_viewer.target_line,
                raw_mode: self.file_viewer.raw_mode,
            });
        }
        self.load_file_preview_entry(&prev.path, prev.line, prev.raw_mode, window, cx);
    }

    pub(super) fn file_viewer_go_forward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(next) = self.file_viewer.forward_history.pop() else {
            return;
        };
        if let Some(cur_path) = self.file_viewer.active_path.clone() {
            self.file_viewer.history.push(FileHistoryEntry {
                path: cur_path,
                line: self.file_viewer.target_line,
                raw_mode: self.file_viewer.raw_mode,
            });
        }
        self.load_file_preview_entry(&next.path, next.line, next.raw_mode, window, cx);
    }

    pub(super) fn close_file_viewer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.file_viewer.open = false;
        if self.composer_popup_open {
            self.composer
                .update(cx, |state, cx| state.focus(window, cx));
        } else {
            self.focus_handle.focus(window, cx);
        }
        cx.notify();
    }

    pub(super) fn file_viewer_candidates(&self, query: &str) -> Vec<String> {
        let Some(chat) = self
            .workspace
            .selected_chat
            .as_ref()
            .and_then(|id| self.workspace.chats.iter().find(|c| &c.id == id))
        else {
            return Vec::new();
        };
        let key = Self::file_index_cache_key(chat.ssh_host.as_deref(), &chat.folders);
        let q = query.trim().to_lowercase();
        let Some(files) = self.file_index_cache.get(&key) else {
            return Vec::new();
        };
        let mut matches: Vec<String> = files
            .iter()
            .filter(|f| q.is_empty() || f.to_lowercase().contains(&q))
            .cloned()
            .collect();
        matches.sort_by_key(|f| {
            let name = Path::new(f)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_lowercase();
            let exact_prefix = !q.is_empty() && !name.starts_with(&q);
            (exact_prefix, f.len())
        });
        matches.truncate(40);
        matches
    }

    pub(super) fn handle_file_viewer_key(
        &mut self,
        key: &str,
        alt: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.file_viewer.open {
            return false;
        }
        if key == "escape" {
            self.close_file_viewer(window, cx);
            return true;
        }
        if self.file_viewer.active_path.is_some() {
            match key {
                "backspace" if !alt && !self.file_viewer.history.is_empty() => {
                    self.file_viewer_go_back(window, cx);
                    return true;
                }
                "left" if alt && !self.file_viewer.history.is_empty() => {
                    self.file_viewer_go_back(window, cx);
                    return true;
                }
                "right" if alt && !self.file_viewer.forward_history.is_empty() => {
                    self.file_viewer_go_forward(window, cx);
                    return true;
                }
                _ => return false,
            }
        }
        let query = self.file_viewer.filter_input.read(cx).value().to_string();
        let items = self.file_viewer_candidates(&query);
        match key {
            "down" => {
                if !items.is_empty() {
                    self.file_viewer.selected = (self.file_viewer.selected + 1) % items.len();
                    self.file_viewer
                        .list_scroll
                        .scroll_to_item(self.file_viewer.selected);
                    cx.notify();
                }
                true
            }
            "up" => {
                if !items.is_empty() {
                    self.file_viewer.selected = if self.file_viewer.selected == 0 {
                        items.len() - 1
                    } else {
                        self.file_viewer.selected - 1
                    };
                    self.file_viewer
                        .list_scroll
                        .scroll_to_item(self.file_viewer.selected);
                    cx.notify();
                }
                true
            }
            "enter" => {
                if let Some(rel) = items.get(self.file_viewer.selected).cloned() {
                    self.open_file_preview(&rel, None, window, cx);
                }
                true
            }
            _ => false,
        }
    }

    pub(super) fn render_file_viewer(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = palette(cx);
        let in_preview = self.file_viewer.active_path.is_some();

        let header = if in_preview {
            let full_path = self.file_viewer.active_path.clone().unwrap_or_default();
            let display = self.file_viewer.active_display.clone();
            let line = self.file_viewer.target_line;
            let file_name = Path::new(&display)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| display.clone());
            let title_text = match line {
                Some(ln) => format!("{file_name}:{ln}"),
                None => file_name,
            };
            let copy_path = full_path.clone();
            let ide_path = full_path.clone();
            let mention_rel = display.clone();
            let active_chat_git = self
                .workspace
                .selected_chat
                .as_ref()
                .and_then(|id| self.workspace.chats.iter().find(|c| &c.id == id))
                .and_then(|c| c.folders.first().map(|f| (f.clone(), c.ssh_host.clone())));
            let is_dirty_file = active_chat_git
                .as_ref()
                .and_then(|(f, h)| self.current_git_context(f, h.as_deref()))
                .is_some_and(|ctx| {
                    let norm = display.replace('\\', "/");
                    ctx.dirty_files.iter().any(|d| d.replace('\\', "/") == norm)
                });
            let diff_target = active_chat_git.map(|(f, h)| (f, h, display.replace('\\', "/")));
            let can_back = !self.file_viewer.history.is_empty();
            let can_forward = !self.file_viewer.forward_history.is_empty();
            let header_menu_owner = cx.entity().downgrade();
            let header_menu_path = full_path.clone();
            div()
                .h(px(48.))
                .flex_shrink_0()
                .px_4()
                .bg(rgb(colors.panel))
                .border_b_1()
                .border_color(rgb(colors.border_subtle))
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .child(
                            Button::new("fv-back-list")
                                .label("Файлы")
                                .ghost()
                                .small()
                                .tooltip("К списку файлов проекта (Ctrl+O)")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_file_picker(window, cx);
                                })),
                        )
                        .when(can_back || can_forward, |row| {
                            row.child(
                                Button::new("fv-nav-back")
                                    .label("←")
                                    .ghost()
                                    .small()
                                    .disabled(!can_back)
                                    .tooltip("Назад (Alt+← / Backspace)")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.file_viewer_go_back(window, cx);
                                    })),
                            )
                            .child(
                                Button::new("fv-nav-forward")
                                    .label("→")
                                    .ghost()
                                    .small()
                                    .disabled(!can_forward)
                                    .tooltip("Вперёд (Alt+→)")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.file_viewer_go_forward(window, cx);
                                    })),
                            )
                        })
                        .child(
                            div()
                                .id("fv-header-path")
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .tooltip({
                                    let tip = full_path.clone();
                                    move |window, cx| {
                                        gpui_kit::component::tooltip::Tooltip::new(tip.clone())
                                            .build(window, cx)
                                    }
                                })
                                .context_menu(move |menu, _, _| {
                                    build_file_context_menu(
                                        menu,
                                        header_menu_owner.clone(),
                                        header_menu_path.clone(),
                                        line,
                                        false,
                                    )
                                })
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(colors.text))
                                        .text_ellipsis()
                                        .child(title_text),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(colors.muted))
                                        .text_ellipsis()
                                        .child(display),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .when(
                            is_markdown_path(&self.file_viewer.active_display)
                                && self.file_viewer.target_line.is_none(),
                            |row| {
                                let raw = self.file_viewer.raw_mode;
                                row.child(
                                    Button::new("fv-toggle-raw")
                                        .label(if raw { "Markdown" } else { "Plain" })
                                        .ghost()
                                        .small()
                                        .tooltip(if raw {
                                            "Показать отформатированный Markdown"
                                        } else {
                                            "Показать исходный текст (Plain)"
                                        })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.file_viewer.raw_mode = !this.file_viewer.raw_mode;
                                            this.file_viewer.body_scroll.scroll_to_item(0);
                                            cx.notify();
                                        })),
                                )
                            },
                        )
                        .when(
                            is_svg_path(&self.file_viewer.active_display)
                                && self.file_viewer.target_line.is_none(),
                            |row| {
                                let raw = self.file_viewer.raw_mode;
                                row.child(
                                    Button::new("fv-toggle-svg-raw")
                                        .label(if raw { "Preview" } else { "Code" })
                                        .ghost()
                                        .small()
                                        .tooltip(if raw {
                                            "Показать отрендеренный SVG"
                                        } else {
                                            "Показать исходный код SVG (XML)"
                                        })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.file_viewer.raw_mode = !this.file_viewer.raw_mode;
                                            this.file_viewer.body_scroll.scroll_to_item(0);
                                            cx.notify();
                                        })),
                                )
                            },
                        )
                        .when(is_dirty_file, |row| {
                            let diff_target = diff_target.clone();
                            row.child(
                                Button::new("fv-open-diff")
                                    .label("Diff")
                                    .ghost()
                                    .small()
                                    .tooltip("Посмотреть изменения этого файла в Git Diff")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some((folder, host, rel)) = diff_target.clone() {
                                            this.file_viewer.open = false;
                                            this.open_git_diff(folder, host, cx);
                                            this.git_panel.selected_file = Some(rel);
                                            this.refresh_git_diff(cx);
                                        }
                                    })),
                            )
                        })
                        .child(
                            Button::new("fv-mention")
                                .label("@В Composer")
                                .ghost()
                                .small()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    let current = this.composer.read(cx).value().to_string();
                                    let next = if current.is_empty() {
                                        format!("@{mention_rel} ")
                                    } else if current.ends_with(char::is_whitespace) {
                                        format!("{current}@{mention_rel} ")
                                    } else {
                                        format!("{current} @{mention_rel} ")
                                    };
                                    this.file_viewer.open = false;
                                    this.open_composer_popup_with(&next, window, cx);
                                })),
                        )
                        .child(
                            Button::new("fv-copy-path")
                                .icon(IconName::Copy)
                                .ghost()
                                .small()
                                .tooltip("Скопировать полный путь")
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        copy_path.clone(),
                                    ));
                                    this.show_toast("Путь к файлу скопирован", false, window, cx);
                                })),
                        )
                        .child(
                            Button::new("fv-open-ide")
                                .label("В IDE")
                                .primary()
                                .small()
                                .on_click(cx.listener(move |this, _, _, _| {
                                    let folder = this
                                        .workspace
                                        .selected_chat
                                        .as_ref()
                                        .and_then(|id| {
                                            this.workspace.chats.iter().find(|c| &c.id == id)
                                        })
                                        .and_then(|c| c.folders.first())
                                        .map(String::as_str)
                                        .unwrap_or("");
                                    workspace_tools::open_file_at_line_in_editor(
                                        folder,
                                        &ide_path,
                                        line,
                                        &this.workspace.settings.editor_command,
                                    );
                                })),
                        )
                        .child(
                            Button::new("fv-close")
                                .label("Esc")
                                .ghost()
                                .small()
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.close_file_viewer(window, cx);
                                })),
                        ),
                )
        } else {
            div()
                .h(px(48.))
                .flex_shrink_0()
                .px_4()
                .bg(rgb(colors.panel))
                .border_b_1()
                .border_color(rgb(colors.border_subtle))
                .flex()
                .items_center()
                .gap_2p5()
                .child(
                    Icon::new(IconName::Search)
                        .size(px(15.))
                        .text_color(rgb(colors.brand)),
                )
                .child(
                    div()
                        .flex_1()
                        .child(Input::new(&self.file_viewer.filter_input)),
                )
                .child(
                    Button::new("fv-close-picker")
                        .label("Esc")
                        .ghost()
                        .small()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.close_file_viewer(window, cx);
                        })),
                )
        };

        let active_scroll = if in_preview {
            &self.file_viewer.body_scroll
        } else {
            &self.file_viewer.list_scroll
        };
        let scroll_max = active_scroll.max_offset();
        let scroll_view = active_scroll.bounds().size;
        let scroll_off = active_scroll.offset();
        let scrollbar = if scroll_max.y > px(1.0) && scroll_view.height > px(1.0) {
            let max_y = f32::from(scroll_max.y);
            let view_h = f32::from(scroll_view.height);
            let track_h = (view_h - 16.0).max(24.0);
            let thumb_h = ((view_h / (view_h + max_y)) * track_h).clamp(28.0, track_h);
            let progress = (-f32::from(scroll_off.y) / max_y).clamp(0.0, 1.0);
            let thumb_top = progress * (track_h - thumb_h);
            Some(
                div()
                    .absolute()
                    .top_2()
                    .bottom_2()
                    .right_1()
                    .w(px(5.))
                    .rounded_full()
                    .child(
                        div()
                            .mt(px(thumb_top))
                            .w(px(5.))
                            .h(px(thumb_h))
                            .rounded_full()
                            .bg(rgb(colors.border)),
                    ),
            )
        } else {
            None
        };

        let body: AnyElement = if in_preview {
            let active_full_path = self.file_viewer.active_path.clone().unwrap_or_default();
            let render_as_image = is_raster_image_path(&self.file_viewer.active_display)
                || (is_svg_path(&self.file_viewer.active_display)
                    && self.file_viewer.target_line.is_none()
                    && !self.file_viewer.raw_mode);
            if let Some(err) = &self.file_viewer.error {
                div()
                    .p_6()
                    .text_sm()
                    .text_color(rgb(colors.error_text))
                    .child(err.clone())
                    .into_any_element()
            } else if render_as_image {
                let is_svg = is_svg_path(&self.file_viewer.active_display);
                div()
                    .size_full()
                    .p_6()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .child(
                        div()
                            .size_full()
                            .rounded_xl()
                            .bg(rgb(colors.bg))
                            .border_1()
                            .border_color(rgb(colors.border_subtle))
                            .p_6()
                            .flex()
                            .items_center()
                            .justify_center()
                            .overflow_hidden()
                            .child(
                                img(PathBuf::from(active_full_path))
                                    .max_w_full()
                                    .max_h_full()
                                    .when(is_svg, |el| el.min_w(px(120.)).min_h(px(120.)))
                                    .object_fit(ObjectFit::Contain),
                            ),
                    )
                    .into_any_element()
            } else if let Some(text) = &self.file_viewer.content {
                let target_line = self.file_viewer.target_line;
                let is_md = is_markdown_path(&self.file_viewer.active_display);
                let render_as_md = is_md && target_line.is_none() && !self.file_viewer.raw_mode;
                let lang = lang_for_extension(&self.file_viewer.active_display);
                if !render_as_md {
                    let highlights = highlight_lines(text, lang, colors);
                    let mut rows = div()
                        .id("fv-body-scroll")
                        .size_full()
                        .overflow_y_scroll()
                        .track_scroll(&self.file_viewer.body_scroll)
                        .on_scroll(cx.listener(|_, _, _, cx| {
                            cx.notify();
                        }))
                        .flex()
                        .flex_col()
                        .py_2()
                        .pr_4();
                    let display_for_ref = self.file_viewer.active_display.clone();
                    for (idx, line_text) in text.lines().enumerate() {
                        let ln = idx + 1;
                        let is_target = target_line == Some(ln);
                        let line_ref = format!("{display_for_ref}:{ln}");
                        let line_ref_toast = line_ref.clone();
                        let line_hl = highlights.get(idx).cloned().unwrap_or_default();
                        let code_el = if line_hl.is_empty() {
                            line_text.to_owned().into_any_element()
                        } else {
                            StyledText::new(line_text.to_owned())
                                .with_highlights(line_hl)
                                .into_any_element()
                        };
                        rows = rows.child(
                            div()
                                .flex_shrink_0()
                                .px_4()
                                .py(px(1.))
                                .flex()
                                .gap_3()
                                .when(is_target, |r| {
                                    r.bg(rgb(colors.brand_soft))
                                        .border_l_2()
                                        .border_color(rgb(colors.brand))
                                })
                                .child(
                                    div()
                                        .id(SharedString::from(format!("fv-ln-{ln}")))
                                        .w(px(44.))
                                        .flex_shrink_0()
                                        .cursor_pointer()
                                        .text_xs()
                                        .text_color(rgb(if is_target {
                                            colors.brand
                                        } else {
                                            colors.muted
                                        }))
                                        .hover(|s| s.text_color(rgb(colors.brand)))
                                        .tooltip(|window, cx| {
                                            gpui_kit::component::tooltip::Tooltip::new(
                                                "Нажмите, чтобы скопировать путь:строка",
                                            )
                                            .build(window, cx)
                                        })
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                line_ref.clone(),
                                            ));
                                            this.show_toast(
                                                format!("Скопировано: {line_ref_toast}"),
                                                false,
                                                window,
                                                cx,
                                            );
                                        }))
                                        .child(ln.to_string()),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_xs()
                                        .text_color(rgb(colors.text))
                                        .child(code_el),
                                ),
                        );
                    }
                    rows.when(self.file_viewer.truncated, |d| {
                        d.child(
                            div()
                                .flex_shrink_0()
                                .px_4()
                                .py_2()
                                .text_xs()
                                .text_color(rgb(colors.muted))
                                .child("Показана первая часть файла. Нажмите «В IDE» для полного просмотра."),
                        )
                    })
                    .into_any_element()
                } else {
                    let md_text = text.clone();
                    let link_owner = cx.entity().downgrade();
                    let base_dir = self
                        .file_viewer
                        .active_path
                        .as_deref()
                        .and_then(|p| Path::new(p).parent())
                        .map(Path::to_path_buf);
                    div()
                        .id("fv-body-scroll")
                        .size_full()
                        .overflow_y_scroll()
                        .track_scroll(&self.file_viewer.body_scroll)
                        .on_scroll(cx.listener(|_, _, _, cx| {
                            cx.notify();
                        }))
                        .child(
                            div()
                                .p_5()
                                .pr_6()
                                .text_sm()
                                .line_height(relative(1.55))
                                .child(
                                    TextView::markdown("fv-markdown-rendered", md_text)
                                        .on_link_click(move |url, event, window, cx| {
                                            let target = workspace_tools::parse_local_file_link(
                                                url.as_str(),
                                            )
                                            .or_else(|| {
                                                base_dir.as_deref().and_then(|dir| {
                                                    workspace_tools::parse_relative_file_link(
                                                        url.as_str(),
                                                        dir,
                                                    )
                                                })
                                            });
                                            if let Some((path, line)) = target {
                                                let open_external = event.modifiers().control
                                                    || event.modifiers().platform;
                                                let _ = link_owner.update(cx, |this, cx| {
                                                    if open_external {
                                                        let folder = this
                                                            .workspace
                                                            .selected_chat
                                                            .as_ref()
                                                            .and_then(|id| {
                                                                this.workspace
                                                                    .chats
                                                                    .iter()
                                                                    .find(|c| &c.id == id)
                                                            })
                                                            .and_then(|c| c.folders.first())
                                                            .map(String::as_str)
                                                            .unwrap_or("");
                                                        workspace_tools::open_file_at_line_in_editor(
                                                            folder,
                                                            &path,
                                                            line,
                                                            &this.workspace.settings.editor_command,
                                                        );
                                                    } else {
                                                        this.navigate_file_preview(
                                                            &path, line, window, cx,
                                                        );
                                                    }
                                                });
                                            } else {
                                                cx.open_url(url.as_str());
                                            }
                                        }),
                                ),
                        )
                        .when(self.file_viewer.truncated, |d| {
                            d.child(
                                div()
                                    .flex_shrink_0()
                                    .px_4()
                                    .py_2()
                                    .text_xs()
                                    .text_color(rgb(colors.muted))
                                    .child("Показана первая часть файла. Нажмите «В IDE» для полного просмотра."),
                            )
                        })
                        .into_any_element()
                }
            } else {
                div().into_any_element()
            }
        } else {
            let query = self.file_viewer.filter_input.read(cx).value().to_string();
            let items = self.file_viewer_candidates(&query);
            let selected = if items.is_empty() {
                0
            } else {
                self.file_viewer.selected.min(items.len() - 1)
            };
            let mut list = div()
                .id("fv-picker-list")
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&self.file_viewer.list_scroll)
                .on_scroll(cx.listener(|_, _, _, cx| {
                    cx.notify();
                }))
                .p_2()
                .pr_4()
                .flex()
                .flex_col()
                .gap_0p5();
            if items.is_empty() {
                list = list.child(
                    div()
                        .p_4()
                        .text_sm()
                        .text_color(rgb(colors.muted))
                        .child("Файлы не найдены."),
                );
            } else {
                for (idx, rel) in items.into_iter().enumerate() {
                    let is_sel = idx == selected;
                    let open_rel = rel.clone();
                    let tip_rel = rel.replace('\\', "/");
                    let item_menu_owner = cx.entity().downgrade();
                    let item_menu_path = rel.clone();
                    let name = Path::new(&rel)
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| rel.clone());
                    let parent = Path::new(&rel)
                        .parent()
                        .map(|p| p.to_string_lossy().replace('\\', "/"))
                        .unwrap_or_default();
                    list = list.child(
                        div()
                            .id(SharedString::from(format!("fv-item-{idx}")))
                            .flex_shrink_0()
                            .px_3()
                            .py_1p5()
                            .rounded_lg()
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .when(is_sel, |s| {
                                s.bg(rgb(colors.selected))
                                    .border_1()
                                    .border_color(rgb(colors.brand))
                            })
                            .hover(|s| s.bg(rgb(colors.selected)))
                            .tooltip(move |window, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(tip_rel.clone())
                                    .build(window, cx)
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open_file_preview(&open_rel, None, window, cx);
                            }))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(colors.text))
                                    .child(name),
                            )
                            .when(!parent.is_empty(), |row| {
                                row.child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_xs()
                                        .text_color(rgb(colors.muted))
                                        .text_ellipsis()
                                        .child(parent),
                                )
                            })
                            .context_menu(move |menu, _, _| {
                                build_file_context_menu(
                                    menu,
                                    item_menu_owner.clone(),
                                    item_menu_path.clone(),
                                    None,
                                    true,
                                )
                            }),
                    );
                }
            }
            list.into_any_element()
        };

        div()
            .id("fv-backdrop")
            .occlude()
            .absolute()
            .inset_0()
            .bg(rgba(0x00000099))
            .flex()
            .justify_center()
            .items_start()
            .pt(px(56.))
            .px_6()
            .pb_6()
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, window, cx| {
                this.close_file_viewer(window, cx);
            }))
            .child(
                div()
                    .id("fv-dialog")
                    .occlude()
                    .w(px(900.))
                    .max_w_full()
                    .h(px(640.))
                    .max_h_full()
                    .rounded_2xl()
                    .overflow_hidden()
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(rgb(colors.elevated), 0.0),
                        linear_color_stop(rgb(colors.card), 1.0),
                    ))
                    .border_1()
                    .border_color(rgb(colors.border))
                    .shadow_2xl()
                    .flex()
                    .flex_col()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(header)
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .overflow_hidden()
                            .child(body)
                            .children(scrollbar),
                    )
                    .child(
                        div()
                            .px_4()
                            .py_2()
                            .bg(rgb(colors.panel))
                            .border_t_1()
                            .border_color(rgb(colors.border_subtle))
                            .text_xs()
                            .text_color(rgb(colors.muted))
                            .child(if in_preview {
                                "Esc — закрыть · @В Composer — упомянуть · В IDE — открыть во внешнем редакторе"
                            } else {
                                "↑↓ — выбор · Enter — предпросмотр · Esc — закрыть"
                            }),
                    )
                    .with_animation(
                        "fv-enter",
                        Animation::new(Duration::from_millis(160)).with_easing(ease_out_quint()),
                        |el, delta| el.opacity(0.35 + 0.65 * delta).mt(px((1.0 - delta) * 8.0)),
                    ),
            )
            .into_any_element()
    }
}
