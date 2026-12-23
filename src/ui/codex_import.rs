use super::*;
use gpui_kit::assets::IconName;
use quasar::codex_import::{
    CodexImportPayload, CodexImportTarget, CodexThreadEntry, codex_chat_id, default_codex_dir,
    discover_codex_threads, load_codex_payloads, normalize_path_key,
};

pub(super) struct CodexImportPanel {
    pub open: bool,
    pub loading: bool,
    pub importing: bool,
    pub codex_dir: Option<PathBuf>,
    pub entries: Vec<CodexThreadEntry>,
    pub selected: HashSet<String>,
    pub show_archived: bool,
    pub only_new: bool,
    pub target_project_id: Option<String>,
    pub filter_input: Entity<InputState>,
    pub scroll_handle: ScrollHandle,
    pub scan_rx: Option<mpsc::Receiver<std::result::Result<Vec<CodexThreadEntry>, String>>>,
    pub import_rx: Option<mpsc::Receiver<std::result::Result<Vec<CodexImportPayload>, String>>>,
    pub error: Option<String>,
    pub notice: Option<String>,
}

impl CodexImportPanel {
    pub fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        Self {
            open: false,
            loading: false,
            importing: false,
            codex_dir: default_codex_dir(),
            entries: Vec::new(),
            selected: HashSet::new(),
            show_archived: false,
            only_new: true,
            target_project_id: None,
            filter_input: cx
                .new(|cx| InputState::new(window, cx).placeholder("Фильтр по названию или папке…")),
            scroll_handle: ScrollHandle::new(),
            scan_rx: None,
            import_rx: None,
            error: None,
            notice: None,
        }
    }
}

impl Shell {
    pub(super) fn open_codex_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_panel.open = false;
        self.palette_open = false;
        self.codex_import_panel.open = true;
        self.codex_import_panel.error = None;
        self.codex_import_panel.notice = None;
        self.codex_import_panel
            .filter_input
            .update(cx, |state, cx| {
                state.set_value("", window, cx);
                state.focus(window, cx);
            });
        if let Some(pid) = &self.codex_import_panel.target_project_id
            && !self.workspace.projects.iter().any(|p| &p.id == pid)
        {
            self.codex_import_panel.target_project_id = None;
        }
        self.refresh_codex_import_list(cx);
        cx.notify();
    }

    pub(super) fn close_codex_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.codex_import_panel.open = false;
        self.composer
            .update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    pub(super) fn refresh_codex_import_list(&mut self, cx: &mut Context<Self>) {
        if self.codex_import_panel.loading || self.codex_import_panel.importing {
            return;
        }
        let Some(dir) = default_codex_dir() else {
            self.codex_import_panel.error =
                Some("Не удалось определить домашнюю папку пользователя для .codex".into());
            cx.notify();
            return;
        };
        self.codex_import_panel.codex_dir = Some(dir.clone());
        self.codex_import_panel.loading = true;
        self.codex_import_panel.error = None;
        let (tx, rx) = mpsc::channel();
        self.codex_import_panel.scan_rx = Some(rx);
        let wakeup = self.wakeup.clone();
        std::thread::spawn(move || {
            let res = discover_codex_threads(&dir).map_err(|e| format!("{e:#}"));
            let _ = tx.send(res);
            wakeup();
        });
        cx.notify();
    }

    pub(super) fn start_codex_import(&mut self, cx: &mut Context<Self>) {
        if self.codex_import_panel.loading || self.codex_import_panel.importing {
            return;
        }
        let chosen: Vec<CodexThreadEntry> = self
            .codex_import_panel
            .entries
            .iter()
            .filter(|e| self.codex_import_panel.selected.contains(&e.id))
            .cloned()
            .collect();
        if chosen.is_empty() {
            self.codex_import_panel.error = Some("Выберите хотя бы один чат для импорта".into());
            cx.notify();
            return;
        }
        self.codex_import_panel.importing = true;
        self.codex_import_panel.error = None;
        self.codex_import_panel.notice = None;
        let (tx, rx) = mpsc::channel();
        self.codex_import_panel.import_rx = Some(rx);
        let wakeup = self.wakeup.clone();
        std::thread::spawn(move || {
            let res = load_codex_payloads(&chosen).map_err(|e| format!("{e:#}"));
            let _ = tx.send(res);
            wakeup();
        });
        cx.notify();
    }

    pub(super) fn poll_codex_import(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut changed = false;

        if let Some(rx) = &self.codex_import_panel.scan_rx
            && let Ok(result) = rx.try_recv()
        {
            self.codex_import_panel.scan_rx = None;
            self.codex_import_panel.loading = false;
            match result {
                Ok(entries) => {
                    let valid_ids: HashSet<&str> = entries.iter().map(|e| e.id.as_str()).collect();
                    self.codex_import_panel
                        .selected
                        .retain(|id| valid_ids.contains(id.as_str()));
                    self.codex_import_panel.entries = entries;
                    self.codex_import_panel.error = None;
                }
                Err(err) => {
                    self.codex_import_panel.entries.clear();
                    self.codex_import_panel.error = Some(err);
                }
            }
            changed = true;
        }

        if let Some(rx) = &self.codex_import_panel.import_rx
            && let Ok(result) = rx.try_recv()
        {
            self.codex_import_panel.import_rx = None;
            self.codex_import_panel.importing = false;
            match result {
                Ok(payloads) => {
                    let target = match &self.codex_import_panel.target_project_id {
                        Some(pid) => CodexImportTarget::ExistingProject(pid.clone()),
                        None => CodexImportTarget::MatchOrCreateProjects,
                    };
                    match self.workspace.import_codex_chats(payloads, target) {
                        Ok(report) => {
                            let existing: HashSet<String> =
                                self.workspace.chats.iter().map(|c| c.id.clone()).collect();
                            self.codex_import_panel
                                .selected
                                .retain(|id| !existing.contains(&codex_chat_id(id)));
                            if report.imported > 0 {
                                self.invalidate_display_cache();
                                self.save();
                                if let Some(first_id) = report.first_imported_chat_id {
                                    let is_archived = self
                                        .workspace
                                        .chats
                                        .iter()
                                        .find(|c| c.id == first_id)
                                        .is_some_and(|c| c.archived);
                                    if !is_archived {
                                        self.select_chat(&first_id, window, cx);
                                    }
                                }
                            }
                            let mut parts = vec![format!("Импортировано: {}", report.imported)];
                            if report.created_projects > 0 {
                                parts
                                    .push(format!("создано проектов: {}", report.created_projects));
                            }
                            if report.skipped_existing > 0 {
                                parts.push(format!("уже были: {}", report.skipped_existing));
                            }
                            if report.skipped_empty > 0 {
                                parts.push(format!("пустых: {}", report.skipped_empty));
                            }
                            self.codex_import_panel.notice = Some(parts.join(" · "));
                            self.codex_import_panel.error = None;
                        }
                        Err(err) => {
                            self.codex_import_panel.error = Some(format!("{err:#}"));
                        }
                    }
                }
                Err(err) => {
                    self.codex_import_panel.error = Some(err);
                }
            }
            changed = true;
        }

        changed
    }

    fn visible_codex_entries(&self, query: &str) -> Vec<&CodexThreadEntry> {
        let q = query.trim().to_lowercase();
        let existing: HashSet<&str> = self.workspace.chats.iter().map(|c| c.id.as_str()).collect();
        self.codex_import_panel
            .entries
            .iter()
            .filter(|e| self.codex_import_panel.show_archived || !e.archived)
            .filter(|e| {
                !self.codex_import_panel.only_new
                    || !existing.contains(codex_chat_id(&e.id).as_str())
            })
            .filter(|e| {
                q.is_empty()
                    || e.title.to_lowercase().contains(&q)
                    || e.cwd.to_lowercase().contains(&q)
            })
            .collect()
    }

    pub(super) fn render_codex_import_dialog(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = palette(cx);
        let query = self
            .codex_import_panel
            .filter_input
            .read(cx)
            .value()
            .to_string();
        let existing_chat_ids: HashSet<String> =
            self.workspace.chats.iter().map(|c| c.id.clone()).collect();
        let archived_total = self
            .codex_import_panel
            .entries
            .iter()
            .filter(|e| e.archived)
            .count();

        let visible: Vec<CodexThreadEntry> = self
            .visible_codex_entries(&query)
            .into_iter()
            .cloned()
            .collect();
        let visible_selectable_ids: Vec<String> = visible
            .iter()
            .filter(|e| !existing_chat_ids.contains(&codex_chat_id(&e.id)))
            .map(|e| e.id.clone())
            .collect();
        let selected_count = self.codex_import_panel.selected.len();
        let busy = self.codex_import_panel.loading || self.codex_import_panel.importing;

        let target_label = match &self.codex_import_panel.target_project_id {
            Some(pid) => self
                .workspace
                .projects
                .iter()
                .find(|p| &p.id == pid)
                .map(|p| format!("Проект: {}", p.name))
                .unwrap_or_else(|| "Авто по папке".into()),
            None => "Авто по папке (создать проект)".into(),
        };

        let project_choices: Vec<(Option<String>, String)> =
            std::iter::once((None, "Авто по папке (создать проект)".to_owned()))
                .chain(
                    self.workspace
                        .projects
                        .iter()
                        .map(|p| (Some(p.id.clone()), p.name.clone())),
                )
                .collect();
        let current_target = self.codex_import_panel.target_project_id.clone();
        let owner = cx.entity().downgrade();

        let target_dropdown = Button::new("codex-target-project")
            .icon(IconName::ChevronDown)
            .label(target_label)
            .ghost()
            .small()
            .disabled(busy)
            .dropdown_menu(move |mut menu, _, _| {
                for (pid, label) in &project_choices {
                    let pid = pid.clone();
                    let owner = owner.clone();
                    let checked = current_target == pid;
                    menu = menu.item(PopupMenuItem::new(label.clone()).checked(checked).on_click(
                        move |_, _, cx| {
                            let _ = owner.update(cx, |this, cx| {
                                this.codex_import_panel.target_project_id = pid.clone();
                                cx.notify();
                            });
                        },
                    ));
                }
                menu
            });

        // Precompute existing project folder map for "matches project" badge.
        let project_folder_map: HashMap<String, String> = self
            .workspace
            .projects
            .iter()
            .filter(|p| p.ssh_host.is_none())
            .flat_map(|p| {
                p.folders
                    .iter()
                    .map(|f| (normalize_path_key(f), p.name.clone()))
            })
            .collect();

        let mut list = div().flex().flex_col().gap_1p5();
        if self.codex_import_panel.loading {
            list = list.child(
                div()
                    .py_10()
                    .flex()
                    .justify_center()
                    .text_sm()
                    .text_color(rgb(colors.muted))
                    .child("Сканируем чаты Codex…"),
            );
        } else if visible.is_empty() {
            let empty_msg = if self.codex_import_panel.entries.is_empty() {
                "Пользовательских чатов Codex не найдено"
            } else {
                "Нет чатов, подходящих под выбранные фильтры"
            };
            list = list.child(
                div()
                    .py_10()
                    .flex()
                    .justify_center()
                    .text_sm()
                    .text_color(rgb(colors.muted))
                    .child(empty_msg),
            );
        } else {
            for (idx, entry) in visible.iter().enumerate() {
                let already_imported = existing_chat_ids.contains(&codex_chat_id(&entry.id));
                let is_selected = self.codex_import_panel.selected.contains(&entry.id);
                let matched_project = if entry.cwd.is_empty() {
                    None
                } else {
                    project_folder_map
                        .get(&normalize_path_key(&entry.cwd))
                        .cloned()
                };
                let date_label = format_unix_date(entry.updated_at_ms);
                let toggle_id = entry.id.clone();

                let mut row = div()
                    .id(SharedString::from(format!("codex-row-{idx}")))
                    .px_3()
                    .py_2()
                    .rounded_lg()
                    .border_1()
                    .border_color(rgb(if is_selected {
                        colors.accent
                    } else {
                        colors.border
                    }))
                    .bg(rgb(if is_selected {
                        colors.selected
                    } else {
                        colors.card
                    }))
                    .flex()
                    .items_center()
                    .gap_3()
                    .when(!already_imported && !busy, |d| {
                        d.cursor_pointer()
                            .hover(|s| s.bg(rgb(colors.selected)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if !this.codex_import_panel.selected.remove(&toggle_id) {
                                    this.codex_import_panel.selected.insert(toggle_id.clone());
                                }
                                cx.notify();
                            }))
                    })
                    .when(already_imported, |d| d.opacity(0.55));

                let checkbox = div()
                    .w(px(18.))
                    .h(px(18.))
                    .flex_shrink_0()
                    .rounded_sm()
                    .border_1()
                    .border_color(rgb(if is_selected || already_imported {
                        colors.accent
                    } else {
                        colors.muted
                    }))
                    .bg(rgb(if is_selected {
                        colors.accent
                    } else {
                        colors.panel
                    }))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(is_selected, |box_div| {
                        box_div.child(
                            Icon::new(IconName::Check)
                                .size(px(12.))
                                .text_color(rgb(colors.on_accent)),
                        )
                    });

                let mut meta_row = div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .min_w_0()
                    .text_xs()
                    .text_color(rgb(colors.muted));

                if !date_label.is_empty() {
                    meta_row = meta_row.child(div().flex_shrink_0().child(date_label));
                }
                if !entry.cwd.is_empty() {
                    meta_row = meta_row.child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(entry.cwd.clone()),
                    );
                } else {
                    meta_row = meta_row.child(div().child("Без папки"));
                }

                let mut badges = div().flex().items_center().gap_1p5().flex_shrink_0();
                if let Some(pname) = matched_project {
                    badges = badges.child(
                        div()
                            .px_1p5()
                            .py(px(1.))
                            .rounded_sm()
                            .bg(rgb(colors.cyan_bg))
                            .text_color(rgb(colors.cyan))
                            .text_xs()
                            .child(format!("→ {pname}")),
                    );
                }
                if entry.archived {
                    badges = badges.child(
                        div()
                            .px_1p5()
                            .py(px(1.))
                            .rounded_sm()
                            .bg(rgb(colors.amber_bg))
                            .text_color(rgb(colors.warning))
                            .text_xs()
                            .child("Архив"),
                    );
                }
                if already_imported {
                    badges = badges.child(
                        div()
                            .px_1p5()
                            .py(px(1.))
                            .rounded_sm()
                            .bg(rgb(colors.green_bg))
                            .text_color(rgb(colors.green))
                            .text_xs()
                            .child("Уже в Quasar"),
                    );
                }

                row = row
                    .child(checkbox)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .child(entry.title.clone()),
                            )
                            .child(meta_row),
                    )
                    .child(badges);

                list = list.child(row);
            }
        }

        let scroll_max = self.codex_import_panel.scroll_handle.max_offset();
        let scroll_view = self.codex_import_panel.scroll_handle.bounds().size;
        let scroll_off = self.codex_import_panel.scroll_handle.offset();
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
                    .top(px(8.0 + thumb_top))
                    .right(px(4.0))
                    .w(px(5.0))
                    .h(px(thumb_h))
                    .rounded_full()
                    .bg(rgb(colors.muted))
                    .opacity(0.45),
            )
        } else {
            None
        };

        let dir_subtitle = self
            .codex_import_panel
            .codex_dir
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| "~/.codex".into());

        let status_banner = if let Some(err) = self.codex_import_panel.error.clone() {
            Some(
                div()
                    .text_xs()
                    .text_color(rgb(colors.error_text))
                    .child(err)
                    .into_any_element(),
            )
        } else {
            self.codex_import_panel.notice.clone().map(|note| {
                div()
                    .text_xs()
                    .text_color(rgb(colors.green))
                    .child(note)
                    .into_any_element()
            })
        };

        let select_all_ids = visible_selectable_ids.clone();

        div()
            .id("codex-import-backdrop")
            .occlude()
            .absolute()
            .inset_0()
            .bg(rgba(0x00000088))
            .flex()
            .items_center()
            .justify_center()
            .p_6()
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, window, cx| {
                if !this.codex_import_panel.importing {
                    this.close_codex_import(window, cx);
                }
            }))
            .child(
                div()
                    .id("codex-import-dialog")
                    .occlude()
                    .w(px(840.))
                    .h(px(660.))
                    .max_h(relative(0.9))
                    .overflow_hidden()
                    .rounded_2xl()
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
                    .child(
                        div()
                            .px_5()
                            .py_3p5()
                            .bg(rgb(colors.panel))
                            .border_b_1()
                            .border_color(rgb(colors.border_subtle))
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
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child("Импорт чатов из Codex"),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(colors.muted))
                                            .child(format!(
                                                "{dir_subtitle} · найдено чатов: {}",
                                                self.codex_import_panel.entries.len()
                                            )),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        Button::new("refresh-codex-import")
                                            .icon(IconName::RefreshCw)
                                            .ghost()
                                            .small()
                                            .tooltip("Обновить список чатов Codex")
                                            .disabled(busy)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.refresh_codex_import_list(cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("close-codex-import")
                                            .label("×")
                                            .ghost()
                                            .small()
                                            .disabled(self.codex_import_panel.importing)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.close_codex_import(window, cx);
                                            })),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .px_5()
                            .py_3()
                            .border_b_1()
                            .border_color(rgb(colors.border))
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .child(Input::new(&self.codex_import_panel.filter_input)),
                                    )
                                    .child(target_dropdown),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_1p5()
                                            .child(
                                                Button::new("codex-toggle-only-new")
                                                    .label(if self.codex_import_panel.only_new {
                                                        "Только новые ✓"
                                                    } else {
                                                        "Показывать все"
                                                    })
                                                    .ghost()
                                                    .small()
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.codex_import_panel.only_new =
                                                            !this.codex_import_panel.only_new;
                                                        cx.notify();
                                                    })),
                                            )
                                            .when(archived_total > 0, |row| {
                                                row.child(
                                                    Button::new("codex-toggle-archived")
                                                        .label(
                                                            if self.codex_import_panel.show_archived
                                                            {
                                                                format!(
                                                                    "С архивными ({archived_total}) ✓"
                                                                )
                                                            } else {
                                                                format!(
                                                                    "Показать архивные ({archived_total})"
                                                                )
                                                            },
                                                        )
                                                        .ghost()
                                                        .small()
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.codex_import_panel.show_archived =
                                                                !this.codex_import_panel.show_archived;
                                                            cx.notify();
                                                        })),
                                                )
                                            }),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_1()
                                            .child(
                                                Button::new("codex-select-visible")
                                                    .label(format!(
                                                        "Выбрать видимые ({})",
                                                        select_all_ids.len()
                                                    ))
                                                    .ghost()
                                                    .small()
                                                    .disabled(select_all_ids.is_empty() || busy)
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        for id in &select_all_ids {
                                                            this.codex_import_panel
                                                                .selected
                                                                .insert(id.clone());
                                                        }
                                                        cx.notify();
                                                    })),
                                            )
                                            .child(
                                                Button::new("codex-clear-selection")
                                                    .label("Снять выбор")
                                                    .ghost()
                                                    .small()
                                                    .disabled(selected_count == 0 || busy)
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.codex_import_panel.selected.clear();
                                                        cx.notify();
                                                    })),
                                            ),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .min_w_0()
                            .child(
                                div()
                                    .id("codex-import-scroll")
                                    .size_full()
                                    .overflow_y_scroll()
                                    .track_scroll(&self.codex_import_panel.scroll_handle)
                                    .px_5()
                                    .py_3()
                                    .child(list),
                            )
                            .when_some(scrollbar, |d, bar| d.child(bar)),
                    )
                    .child(
                        div()
                            .px_5()
                            .py_3()
                            .border_t_1()
                            .border_color(rgb(colors.border))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.))
                                    .when_some(status_banner, |d, banner| d.child(banner))
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(colors.muted))
                                            .child(format!(
                                                "Показано: {} · Выбрано: {}",
                                                visible.len(),
                                                selected_count
                                            )),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        Button::new("cancel-codex-import")
                                            .label("Закрыть")
                                            .ghost()
                                            .small()
                                            .disabled(self.codex_import_panel.importing)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.close_codex_import(window, cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("confirm-codex-import")
                                            .label(if self.codex_import_panel.importing {
                                                "Импортируем…".into()
                                            } else if selected_count > 0 {
                                                format!("Импортировать ({selected_count})")
                                            } else {
                                                "Импортировать".into()
                                            })
                                            .primary()
                                            .small()
                                            .disabled(selected_count == 0 || busy)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.start_codex_import(cx);
                                            })),
                                    ),
                            ),
                    ),
            )
            .into_any_element()
    }
}

fn format_unix_date(ts_ms: i64) -> String {
    if ts_ms <= 0 {
        return String::new();
    }
    let days = ts_ms.div_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (year, m as u32, d as u32)
}
