use crate::ui::syntax::{highlight_lines, lang_for_extension};
use crate::ui::*;
use gpui_kit::assets::IconName;
use gpui_kit::base::{SelectableText, TextSelection, TextView};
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
    pub expanded: bool,
    pub filter_input: Entity<InputState>,
    pub find_open: bool,
    pub find_input: Entity<InputState>,
    pub find_cursor: usize,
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
    pub selection_generation: u64,
    pub history: Vec<FileHistoryEntry>,
    pub forward_history: Vec<FileHistoryEntry>,
}

impl FileViewerState {
    pub fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        let filter_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Найти файл в проекте…"));
        let find_input = cx.new(|cx| InputState::new(window, cx).placeholder("Поиск в файле…"));
        Self {
            open: false,
            expanded: false,
            filter_input,
            find_open: false,
            find_input,
            find_cursor: 0,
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
            selection_generation: 0,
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

fn build_file_body_context_menu(
    mut menu: PopupMenu,
    owner: WeakEntity<Shell>,
    selected_text: String,
    full_content: String,
    path: String,
    line: Option<usize>,
) -> PopupMenu {
    if !selected_text.is_empty() {
        let o_sel = owner.clone();
        menu = menu.item(
            PopupMenuItem::new("Копировать")
                .icon(IconName::Copy)
                .on_click(move |_, window, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(selected_text.clone()));
                    let _ = o_sel.update(cx, |this, cx| {
                        this.show_toast("Текст скопирован", false, window, cx);
                    });
                }),
        );
    }
    let o_all = owner.clone();
    menu = menu
        .item(
            PopupMenuItem::new("Копировать всё содержимое")
                .icon(IconName::Copy)
                .on_click(move |_, window, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(full_content.clone()));
                    let _ = o_all.update(cx, |this, cx| {
                        this.show_toast("Содержимое файла скопировано", false, window, cx);
                    });
                }),
        )
        .separator();
    build_file_context_menu(menu, owner, path, line, false)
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
        TextSelection::clear(window, cx);
        self.file_viewer.selection_generation =
            self.file_viewer.selection_generation.wrapping_add(1);
        self.file_viewer.open = true;
        self.file_viewer.active_path = None;
        self.file_viewer.active_display.clear();
        self.file_viewer.target_line = None;
        self.file_viewer.content = None;
        self.file_viewer.raw_mode = false;
        self.file_viewer.find_open = false;
        self.file_viewer.find_cursor = 0;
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

        TextSelection::clear(window, cx);
        self.file_viewer.selection_generation =
            self.file_viewer.selection_generation.wrapping_add(1);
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
        TextSelection::clear(window, cx);
        self.file_viewer.selection_generation =
            self.file_viewer.selection_generation.wrapping_add(1);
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

    pub(super) fn open_file_viewer_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.file_viewer.open || self.file_viewer.active_path.is_none() {
            return;
        }
        self.file_viewer.find_open = true;
        self.file_viewer.find_cursor = 0;
        self.file_viewer
            .find_input
            .update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    pub(super) fn close_file_viewer_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.file_viewer.find_open = false;
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    fn file_viewer_find_matches(&self, query: &str) -> Vec<usize> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return Vec::new();
        }
        let Some(text) = &self.file_viewer.content else {
            return Vec::new();
        };
        text.lines()
            .enumerate()
            .filter_map(|(idx, line)| line.to_lowercase().contains(&q).then_some(idx))
            .collect()
    }

    pub(super) fn file_viewer_scroll_to_match(&mut self, cx: &App) {
        let query = self.file_viewer.find_input.read(cx).value().to_string();
        let matches = self.file_viewer_find_matches(&query);
        if let Some(&line_idx) = matches.get(self.file_viewer.find_cursor % matches.len().max(1)) {
            self.file_viewer
                .body_scroll
                .scroll_to_item(line_idx.saturating_sub(4));
        }
    }

    pub(super) fn step_file_viewer_find(&mut self, forward: bool, cx: &mut Context<Self>) {
        let query = self.file_viewer.find_input.read(cx).value().to_string();
        let matches = self.file_viewer_find_matches(&query);
        if matches.is_empty() {
            return;
        }
        let len = matches.len();
        self.file_viewer.find_cursor = if forward {
            (self.file_viewer.find_cursor + 1) % len
        } else {
            (self.file_viewer.find_cursor + len - 1) % len
        };
        let target = matches[self.file_viewer.find_cursor % len];
        self.file_viewer
            .body_scroll
            .scroll_to_item(target.saturating_sub(4));
        cx.notify();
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
            if self.file_viewer.find_open {
                self.close_file_viewer_find(window, cx);
            } else {
                self.close_file_viewer(window, cx);
            }
            return true;
        }
        if self.file_viewer.active_path.is_some() {
            if self.file_viewer.find_open && key == "enter" {
                self.step_file_viewer_find(true, cx);
                return true;
            }
            match key {
                "backspace"
                    if !alt
                        && !self.file_viewer.find_open
                        && !self.file_viewer.history.is_empty() =>
                {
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
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            TextSelection::clear(window, cx);
                                            this.file_viewer.selection_generation =
                                                this.file_viewer.selection_generation.wrapping_add(1);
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
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            TextSelection::clear(window, cx);
                                            this.file_viewer.selection_generation =
                                                this.file_viewer.selection_generation.wrapping_add(1);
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
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        if let Some((folder, host, rel)) = diff_target.clone() {
                                            TextSelection::clear(window, cx);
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
                                    TextSelection::clear(window, cx);
                                    this.file_viewer.open = false;
                                    this.open_composer_popup_with(&next, window, cx);
                                })),
                        )
                        .when(self.file_viewer.content.is_some(), |row| {
                            row.child(
                                Button::new("fv-copy-content")
                                    .icon(IconName::Copy)
                                    .label("Копировать")
                                    .ghost()
                                    .small()
                                    .tooltip("Скопировать содержимое файла")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        if let Some(content) = this.file_viewer.content.clone() {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                content,
                                            ));
                                            this.show_toast(
                                                "Содержимое файла скопировано",
                                                false,
                                                window,
                                                cx,
                                            );
                                        }
                                    })),
                            )
                        })
                        .child(
                            Button::new("fv-copy-path")
                                .label("Путь")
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
                            Button::new("fv-toggle-expand")
                                .label(if self.file_viewer.expanded {
                                    "⤡"
                                } else {
                                    "⤢"
                                })
                                .ghost()
                                .small()
                                .tooltip(if self.file_viewer.expanded {
                                    "Обычный размер окна"
                                } else {
                                    "Развернуть окно шире"
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.file_viewer.expanded = !this.file_viewer.expanded;
                                    cx.notify();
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
        let scrollbar = render_vertical_scrollbar(active_scroll, colors);
        let find_query = if in_preview && self.file_viewer.find_open {
            self.file_viewer
                .find_input
                .read(cx)
                .value()
                .trim()
                .to_lowercase()
        } else {
            String::new()
        };
        let find_matches = if in_preview && self.file_viewer.find_open {
            self.file_viewer_find_matches(&find_query)
        } else {
            Vec::new()
        };
        let active_find_line = if find_matches.is_empty() {
            None
        } else {
            Some(find_matches[self.file_viewer.find_cursor % find_matches.len()])
        };
        let fv_find_overlay: Option<AnyElement> = if in_preview && self.file_viewer.find_open {
            let match_count = find_matches.len();
            let status_label = if find_query.is_empty() {
                "Поиск…".to_owned()
            } else if match_count == 0 {
                "0".to_owned()
            } else {
                format!(
                    "{} / {match_count}",
                    (self.file_viewer.find_cursor % match_count) + 1
                )
            };
            Some(
                div()
                    .id("fv-floating-find")
                    .occlude()
                    .absolute()
                    .top(px(10.))
                    .right(px(18.))
                    .w(px(300.))
                    .px_2p5()
                    .py_1()
                    .rounded_xl()
                    .bg(rgb(colors.elevated))
                    .border_1()
                    .border_color(rgb(colors.border))
                    .shadow_xl()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&self.file_viewer.find_input)),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(rgb(if !find_query.is_empty() && match_count == 0 {
                                colors.error_text
                            } else {
                                colors.muted
                            }))
                            .child(status_label),
                    )
                    .child(
                        Button::new("fv-find-prev")
                            .label("↑")
                            .ghost()
                            .xsmall()
                            .disabled(match_count == 0)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.step_file_viewer_find(false, cx);
                            })),
                    )
                    .child(
                        Button::new("fv-find-next")
                            .label("↓")
                            .ghost()
                            .xsmall()
                            .disabled(match_count == 0)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.step_file_viewer_find(true, cx);
                            })),
                    )
                    .child(
                        Button::new("fv-find-close")
                            .label("×")
                            .ghost()
                            .xsmall()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.close_file_viewer_find(window, cx);
                            })),
                    )
                    .into_any_element(),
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
                let sel_gen = self.file_viewer.selection_generation;
                let is_md = is_markdown_path(&self.file_viewer.active_display);
                let render_as_md = is_md && target_line.is_none() && !self.file_viewer.raw_mode;
                let lang = lang_for_extension(&self.file_viewer.active_display);
                let body_menu_owner = cx.entity().downgrade();
                let body_menu_content = text.clone();
                let body_menu_path = active_full_path.clone();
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
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, window, cx| {
                                this.focus_handle.focus(window, cx);
                            }),
                        )
                        .context_menu(move |menu, window, cx| {
                            let selected = TextSelection::selected_text(window, cx)
                                .trim()
                                .to_string();
                            build_file_body_context_menu(
                                menu,
                                body_menu_owner.clone(),
                                selected,
                                body_menu_content.clone(),
                                body_menu_path.clone(),
                                target_line,
                            )
                        })
                        .flex()
                        .flex_col()
                        .py_2()
                        .pr_4();
                    let display_for_ref = self.file_viewer.active_display.clone();
                    for (idx, line_text) in text.lines().enumerate() {
                        let ln = idx + 1;
                        let is_target = target_line == Some(ln);
                        let is_find_match = !find_query.is_empty()
                            && line_text.to_lowercase().contains(&find_query);
                        let is_active_find = active_find_line == Some(idx);
                        let line_ref = format!("{display_for_ref}:{ln}");
                        let line_ref_toast = line_ref.clone();
                        let line_hl = highlights.get(idx).cloned().unwrap_or_default();
                        let sel_id = SharedString::from(format!("fv-line-{sel_gen}-{idx}"));
                        let mut code_sel = SelectableText::new(sel_id, line_text.to_owned())
                            .document_order(1_000_000 + idx as u64);
                        if !line_hl.is_empty() {
                            code_sel = code_sel.highlights(line_hl);
                        }
                        rows = rows.child(
                            div()
                                .flex_shrink_0()
                                .px_4()
                                .py(px(1.))
                                .flex()
                                .gap_3()
                                .when(is_active_find, |r| {
                                    r.bg(rgb(colors.amber_bg))
                                        .border_l_2()
                                        .border_color(rgb(colors.warning))
                                })
                                .when(!is_active_find && is_find_match, |r| {
                                    r.bg(rgb(colors.brand_soft))
                                })
                                .when(!is_active_find && !is_find_match && is_target, |r| {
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
                                        .cursor_text()
                                        .text_xs()
                                        .text_color(rgb(colors.text))
                                        .child(code_sel),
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
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, window, cx| {
                                this.focus_handle.focus(window, cx);
                            }),
                        )
                        .context_menu(move |menu, window, cx| {
                            let selected = TextSelection::selected_text(window, cx)
                                .trim()
                                .to_string();
                            build_file_body_context_menu(
                                menu,
                                body_menu_owner.clone(),
                                selected,
                                body_menu_content.clone(),
                                body_menu_path.clone(),
                                target_line,
                            )
                        })
                        .child(
                            div()
                                .p_5()
                                .pr_6()
                                .text_sm()
                                .line_height(relative(1.55))
                                .child(
                                    TextView::markdown(
                                        SharedString::from(format!("fv-markdown-rendered-{sel_gen}")),
                                        md_text,
                                    )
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
            .pt(px(if self.file_viewer.expanded { 24. } else { 56. }))
            .px_6()
            .pb(px(24.))
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, window, cx| {
                this.close_file_viewer(window, cx);
            }))
            .child(
                div()
                    .id("fv-dialog")
                    .occlude()
                    .when(self.file_viewer.expanded, |d| d.size_full())
                    .when(!self.file_viewer.expanded, |d| {
                        d.w(px(900.)).max_w_full().h(px(640.)).max_h_full()
                    })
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
                    .child(header)
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .overflow_hidden()
                            .child(body)
                            .children(scrollbar)
                            .children(fv_find_overlay),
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
                                "Выделение мышью + Ctrl+C · ПКМ — копировать · Ctrl+F — поиск · Esc — закрыть"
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
