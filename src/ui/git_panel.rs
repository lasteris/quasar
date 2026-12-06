use super::*;
use gpui_kit::assets::IconName;
use gpui_kit::base::TextView;
use quasar::format::GitChangedFile;
use workspace_tools::GitDiffSnapshot;

#[derive(Default)]
pub(super) struct GitDiffPanel {
    pub open: bool,
    pub loading: bool,
    pub folder: String,
    pub ssh_host: Option<String>,
    pub files: Vec<GitChangedFile>,
    pub selected_file: Option<String>,
    pub diff: String,
    pub rx: Option<mpsc::Receiver<GitDiffSnapshot>>,
}

impl GitDiffPanel {
    pub fn poll(&mut self) -> bool {
        if let Some(rx) = &self.rx
            && let Ok(snapshot) = rx.try_recv()
        {
            self.files = snapshot.files;
            self.diff = snapshot.diff;
            self.loading = false;
            self.rx = None;
            return true;
        }
        false
    }
}

impl Shell {
    pub(super) fn open_git_diff(
        &mut self,
        folder: String,
        ssh_host: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.git_panel.open = true;
        self.git_panel.folder = folder;
        self.git_panel.ssh_host = ssh_host;
        self.git_panel.selected_file = None;
        self.refresh_git_diff(cx);
    }

    pub(super) fn refresh_git_diff(&mut self, cx: &mut Context<Self>) {
        if self.git_panel.folder.is_empty() {
            return;
        }
        let folder = self.git_panel.folder.clone();
        let host = self.git_panel.ssh_host.clone();
        let filter = self.git_panel.selected_file.clone();
        let (tx, rx) = mpsc::channel();
        self.git_panel.rx = Some(rx);
        self.git_panel.loading = true;
        let wakeup = self.wakeup.clone();
        std::thread::spawn(move || {
            let snapshot = workspace_tools::fetch_git_diff_blocking(
                &folder,
                host.as_deref(),
                filter.as_deref(),
            );
            let _ = tx.send(snapshot);
            wakeup();
        });
        cx.notify();
    }

    pub(super) fn run_git_action(
        &mut self,
        action: &'static str,
        file_path: String,
        cx: &mut Context<Self>,
    ) {
        let folder = self.git_panel.folder.clone();
        let host = self.git_panel.ssh_host.clone();
        if folder.is_empty() {
            return;
        }
        let cache_key = workspace_tools::git_cache_key(host.as_deref(), &folder);
        self.git_status_cache.remove(&cache_key);
        self.git_panel.loading = true;
        let filter = self.git_panel.selected_file.clone();
        let (tx, rx) = mpsc::channel();
        self.git_panel.rx = Some(rx);
        let wakeup = self.wakeup.clone();
        std::thread::spawn(move || {
            let _ =
                workspace_tools::run_git_file_action(&folder, host.as_deref(), action, &file_path);
            let snapshot = workspace_tools::fetch_git_diff_blocking(
                &folder,
                host.as_deref(),
                filter.as_deref(),
            );
            let _ = tx.send(snapshot);
            wakeup();
        });
        cx.notify();
    }

    pub(super) fn render_git_panel(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = palette(cx);
        let env_label = self
            .git_panel
            .ssh_host
            .as_ref()
            .map(|h| format!("SSH · {h} · {}", self.git_panel.folder))
            .unwrap_or_else(|| self.git_panel.folder.clone());
        let diff_copy = self.git_panel.diff.clone();
        let selected_file = self.git_panel.selected_file.clone();
        let selected_entry = selected_file
            .as_deref()
            .and_then(|p| self.git_panel.files.iter().find(|f| f.path == p))
            .cloned();
        let is_local_git = self.git_panel.ssh_host.is_none();
        let git_folder_for_ide = self.git_panel.folder.clone();
        let editor_cmd_for_git = self.workspace.settings.editor_command.clone();
        let mut file_list = div()
            .id("git-files-list")
            .w(px(240.))
            .flex_shrink_0()
            .border_r_1()
            .border_color(rgb(colors.border))
            .pr_3()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .id("git-file-all")
                    .px_2()
                    .py_2()
                    .rounded_md()
                    .cursor_pointer()
                    .text_sm()
                    .when(selected_file.is_none(), |s| {
                        s.bg(rgb(colors.selected)).font_weight(FontWeight::MEDIUM)
                    })
                    .hover(|s| s.bg(rgb(colors.card)))
                    .child(format!("Все изменения ({})", self.git_panel.files.len()))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.git_panel.selected_file = None;
                        this.refresh_git_diff(cx);
                    })),
            );
        for (idx, file) in self.git_panel.files.clone().into_iter().enumerate() {
            let is_sel = selected_file.as_deref() == Some(file.path.as_str());
            let path = file.path.clone();
            file_list = file_list.child(
                div()
                    .id(SharedString::from(format!("git-file-{idx}")))
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap_2()
                    .when(is_sel, |s| s.bg(rgb(colors.selected)))
                    .hover(|s| s.bg(rgb(colors.card)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.git_panel.selected_file = Some(path.clone());
                        this.refresh_git_diff(cx);
                    }))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(colors.warning))
                            .child(file.status),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_ellipsis()
                            .child(file.path),
                    ),
            );
        }
        let diff_body = if self.git_panel.loading {
            div()
                .p_4()
                .text_sm()
                .text_color(rgb(colors.muted))
                .child("Загружаем git diff…")
                .into_any_element()
        } else if self.git_panel.diff.trim().is_empty() {
            div()
                .p_4()
                .text_sm()
                .text_color(rgb(colors.muted))
                .child(
                    "Нет незафиксированных текстовых изменений (или файлы новые/неотслеживаемые).",
                )
                .into_any_element()
        } else {
            TextView::markdown(
                "git-diff-markdown",
                format!("```diff\n{}\n```", self.git_panel.diff),
            )
            .into_any_element()
        };
        div()
            .id("git-panel-backdrop")
            .absolute()
            .inset_0()
            .bg(rgba(0x00000088))
            .flex()
            .items_center()
            .justify_center()
            .p_6()
            .on_click(cx.listener(|this, _, _, cx| {
                this.git_panel.open = false;
                cx.notify();
            }))
            .child(
                div()
                    .id("git-panel-dialog")
                    .w(px(960.))
                    .h(px(620.))
                    .max_w_full()
                    .max_h_full()
                    .p_5()
                    .rounded_xl()
                    .bg(rgb(colors.panel))
                    .border_1()
                    .border_color(rgb(colors.border))
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_size(px(16.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .child("Изменения Git"),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(colors.muted))
                                            .text_ellipsis()
                                            .child(env_label),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .when_some(selected_entry.clone(), |row, entry| {
                                        let open_path = entry.path.clone();
                                        let open_folder = git_folder_for_ide.clone();
                                        let open_editor = editor_cmd_for_git.clone();
                                        let stage_path = entry.path.clone();
                                        let unstage_path = entry.path.clone();
                                        let discard_path = entry.path.clone();
                                        let is_untracked = entry.status.contains('?');
                                        row.when(is_local_git, |r| {
                                            r.child(
                                                Button::new("git-open-file-ide")
                                                    .label("IDE")
                                                    .ghost()
                                                    .small()
                                                    .tooltip("Открыть файл в редакторе")
                                                    .on_click(move |_, _, _| {
                                                        workspace_tools::open_file_in_editor(
                                                            &open_folder,
                                                            &open_path,
                                                            &open_editor,
                                                        );
                                                    }),
                                            )
                                        })
                                        .child(
                                            Button::new("git-stage-file")
                                                .label("Stage")
                                                .ghost()
                                                .small()
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.run_git_action(
                                                        "stage",
                                                        stage_path.clone(),
                                                        cx,
                                                    );
                                                })),
                                        )
                                        .when(!is_untracked, |r| {
                                            r.child(
                                                Button::new("git-unstage-file")
                                                    .label("Unstage")
                                                    .ghost()
                                                    .small()
                                                    .on_click(cx.listener(
                                                        move |this, _, _, cx| {
                                                            this.run_git_action(
                                                                "unstage",
                                                                unstage_path.clone(),
                                                                cx,
                                                            );
                                                        },
                                                    )),
                                            )
                                            .child(
                                                Button::new("git-discard-file")
                                                    .label("Отменить")
                                                    .ghost()
                                                    .small()
                                                    .text_color(rgb(colors.error_text))
                                                    .tooltip("Отменить локальные правки файла (git checkout --)")
                                                    .on_click(cx.listener(
                                                        move |this, _, _, cx| {
                                                            this.run_git_action(
                                                                "discard",
                                                                discard_path.clone(),
                                                                cx,
                                                            );
                                                        },
                                                    )),
                                            )
                                        })
                                    })
                                    .child(
                                        Button::new("git-ask-review")
                                            .label("Проверить агентом")
                                            .primary()
                                            .small()
                                            .disabled(self.workspace.selected_chat.is_none())
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                let prompt = if let Some(file) =
                                                    &this.git_panel.selected_file
                                                {
                                                    format!("Проверь изменения в файле @{file} (git diff) на баги, крайние случаи и качество кода.")
                                                } else {
                                                    "Проверь текущие изменения (git diff) на баги, регрессии и качество кода.".into()
                                                };
                                                this.git_panel.open = false;
                                                this.composer.update(cx, |s, cx| {
                                                    s.set_value(prompt.clone(), window, cx);
                                                    s.focus(window, cx);
                                                });
                                                if let Some(cid) = this.workspace.selected_chat.clone()
                                                    && let Some(c) = this.workspace.chats.iter_mut().find(|c| c.id == cid)
                                                {
                                                    c.draft = prompt;
                                                }
                                                this.dirty = true;
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("git-copy-diff")
                                            .icon(IconName::Copy)
                                            .label("Копировать")
                                            .ghost()
                                            .small()
                                            .disabled(diff_copy.is_empty())
                                            .on_click(move |_, _, cx| {
                                                cx.write_to_clipboard(ClipboardItem::new_string(
                                                    diff_copy.clone(),
                                                ));
                                            }),
                                    )
                                    .child(
                                        Button::new("git-refresh")
                                            .icon(IconName::RefreshCw)
                                            .ghost()
                                            .small()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.refresh_git_diff(cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("git-close")
                                            .label("×")
                                            .ghost()
                                            .small()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.git_panel.open = false;
                                                cx.notify();
                                            })),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .gap_3()
                            .child(file_list)
                            .child(
                                div()
                                    .id("git-diff-scroll")
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_y_scroll()
                                    .p_3()
                                    .rounded_lg()
                                    .bg(rgb(colors.card))
                                    .child(diff_body),
                            ),
                    ),
            )
            .into_any_element()
    }
}
