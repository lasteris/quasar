use crate::ui::*;
use gpui_kit::assets::IconName;
use gpui_kit::base::TextView;
use std::path::Path;

const MAX_PREVIEW_BYTES: u64 = 256 * 1024;
const MAX_PREVIEW_LINES: usize = 600;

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
        }
    }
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
        self.file_viewer.selected = 0;
        self.file_viewer.list_scroll.scroll_to_item(0);
        self.file_viewer.filter_input.update(cx, |s, cx| {
            s.set_value("", window, cx);
            s.focus(window, cx);
        });
        cx.notify();
    }

    pub(in crate::ui) fn open_file_preview(
        &mut self,
        raw_path: &str,
        line: Option<usize>,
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
        self.file_viewer.raw_mode = false;
        if let Some(ln) = line {
            self.file_viewer
                .body_scroll
                .scroll_to_item(ln.saturating_sub(6));
        } else {
            self.file_viewer.body_scroll.scroll_to_item(0);
        }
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
        self.focus_handle.focus(window, cx);
        cx.notify();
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
            return false;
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
                        .gap_2()
                        .child(
                            Button::new("fv-back")
                                .label("← Файлы")
                                .ghost()
                                .small()
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_file_picker(window, cx);
                                })),
                        )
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

        let body: AnyElement = if in_preview {
            if let Some(err) = &self.file_viewer.error {
                div()
                    .p_6()
                    .text_sm()
                    .text_color(rgb(colors.error_text))
                    .child(err.clone())
                    .into_any_element()
            } else if let Some(text) = &self.file_viewer.content {
                let target_line = self.file_viewer.target_line;
                let is_md = is_markdown_path(&self.file_viewer.active_display);
                let show_plain_lines =
                    target_line.is_some() || (is_md && self.file_viewer.raw_mode);
                let lang = lang_for_extension(&self.file_viewer.active_display);
                if show_plain_lines {
                    let mut rows = div()
                        .id("fv-body-scroll")
                        .size_full()
                        .overflow_y_scroll()
                        .track_scroll(&self.file_viewer.body_scroll)
                        .flex()
                        .flex_col()
                        .py_2();
                    let display_for_ref = self.file_viewer.active_display.clone();
                    for (idx, line_text) in text.lines().enumerate() {
                        let ln = idx + 1;
                        let is_target = target_line == Some(ln);
                        let line_ref = format!("{display_for_ref}:{ln}");
                        let line_ref_toast = line_ref.clone();
                        rows = rows.child(
                            div()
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
                                        .child(line_text.to_owned()),
                                ),
                        );
                    }
                    rows.when(self.file_viewer.truncated, |d| {
                        d.child(
                            div()
                                .px_4()
                                .py_2()
                                .text_xs()
                                .text_color(rgb(colors.muted))
                                .child("Показана первая часть файла. Нажмите «В IDE» для полного просмотра."),
                        )
                    })
                    .into_any_element()
                } else if is_md {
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
                        .child(
                            div()
                                .p_5()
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
                                                        this.open_file_preview(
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
                                    .px_4()
                                    .py_2()
                                    .text_xs()
                                    .text_color(rgb(colors.muted))
                                    .child("Показана первая часть файла. Нажмите «В IDE» для полного просмотра."),
                            )
                        })
                        .into_any_element()
                } else {
                    let fenced = format!("```{lang}\n{text}\n```");
                    div()
                        .id("fv-body-scroll")
                        .size_full()
                        .overflow_y_scroll()
                        .track_scroll(&self.file_viewer.body_scroll)
                        .child(
                            div()
                                .p_4()
                                .text_xs()
                                .child(TextView::markdown("fv-markdown-preview", fenced)),
                        )
                        .when(self.file_viewer.truncated, |d| {
                            d.child(
                                div()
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
                .p_2()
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
                    .child(div().flex_1().min_h_0().overflow_hidden().child(body))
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
