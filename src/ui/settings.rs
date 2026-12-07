use super::*;
use gpui_kit::assets::IconName;

pub(super) struct SettingsPanel {
    pub open: bool,
    pub editor_cmd: Entity<InputState>,
    pub terminal_cmd: Entity<InputState>,
    pub deepseek_key: Entity<InputState>,
    pub deepseek_url: Entity<InputState>,
    pub tpl_slash: Entity<InputState>,
    pub tpl_title: Entity<InputState>,
    pub tpl_body: Entity<InputState>,
    pub error: Option<String>,
    pub notice: Option<String>,
    pub backup_rx: Option<mpsc::Receiver<std::result::Result<String, String>>>,
}

impl Shell {
    pub(super) fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let editor_val = self.workspace.settings.editor_command.clone();
        let term_val = self.workspace.settings.terminal_command.clone();
        let ds_key = self.workspace.settings.deepseek_api_key.clone();
        let ds_url = self.workspace.settings.deepseek_base_url.clone();
        self.settings_panel.editor_cmd.update(cx, |s, cx| {
            s.set_value(editor_val, window, cx);
        });
        self.settings_panel.terminal_cmd.update(cx, |s, cx| {
            s.set_value(term_val, window, cx);
        });
        self.settings_panel.deepseek_key.update(cx, |s, cx| {
            s.set_value(ds_key, window, cx);
        });
        self.settings_panel.deepseek_url.update(cx, |s, cx| {
            s.set_value(ds_url, window, cx);
        });
        self.settings_panel.error = None;
        self.settings_panel.notice = None;
        self.settings_panel.open = true;
        cx.notify();
    }

    pub(super) fn adjust_font_scale(&mut self, delta: f32, cx: &mut Context<Self>) {
        let next = (self.workspace.settings.clamped_font_scale() + delta).clamp(0.85, 1.35);
        self.workspace.settings.font_scale = (next * 100.0).round() / 100.0;
        self.save();
        cx.notify();
    }

    pub(super) fn save_settings(&mut self, cx: &mut Context<Self>) {
        self.workspace.settings.editor_command = self
            .settings_panel
            .editor_cmd
            .read(cx)
            .value()
            .trim()
            .to_owned();
        self.workspace.settings.terminal_command = self
            .settings_panel
            .terminal_cmd
            .read(cx)
            .value()
            .trim()
            .to_owned();
        let prev_ds_key = self.workspace.settings.deepseek_api_key.clone();
        let prev_ds_url = self.workspace.settings.deepseek_base_url.clone();
        self.workspace.settings.deepseek_api_key = self
            .settings_panel
            .deepseek_key
            .read(cx)
            .value()
            .trim()
            .to_owned();
        let url = self
            .settings_panel
            .deepseek_url
            .read(cx)
            .value()
            .trim()
            .trim_end_matches('/')
            .to_owned();
        self.workspace.settings.deepseek_base_url = if url.is_empty() {
            "https://api.deepseek.com".into()
        } else {
            url
        };
        let ds_changed = prev_ds_key != self.workspace.settings.deepseek_api_key
            || prev_ds_url != self.workspace.settings.deepseek_base_url;
        self.save();
        if ds_changed {
            let idle_ids: Vec<String> = self
                .workspace
                .chats
                .iter()
                .map(|c| c.id.clone())
                .filter(|id| {
                    self.agents
                        .get(id)
                        .is_some_and(|a| !a.busy && !a.connecting && a.handle.is_some())
                })
                .collect();
            for id in idle_ids {
                if let Some(live) = self.agents.get_mut(&id)
                    && let Some(handle) = live.handle.take()
                {
                    std::thread::spawn(move || drop(handle));
                }
            }
            if let Some(selected) = self.workspace.selected_chat.clone() {
                self.connect_chat(&selected);
            }
        }
        self.settings_panel.notice = Some("Настройки сохранены".into());
        cx.notify();
    }

    pub(super) fn backup_database(&mut self, cx: &mut Context<Self>) {
        if self.settings_panel.backup_rx.is_some() {
            return;
        }
        let db_path = data_directory().join("quasar.redb");
        let (tx, rx) = mpsc::channel();
        self.settings_panel.backup_rx = Some(rx);
        let wakeup = self.wakeup.clone();
        std::thread::spawn(move || {
            let result = if let Some(dest) = rfd::FileDialog::new()
                .set_title("Резервная копия базы Quasar")
                .add_filter("Quasar DB", &["redb"])
                .set_file_name("quasar-backup.redb")
                .save_file()
            {
                std::fs::copy(&db_path, &dest)
                    .map(|_| format!("Копия сохранена: {}", dest.to_string_lossy()))
                    .map_err(|e| format!("Не удалось скопировать базу: {e}"))
            } else {
                Ok(String::new())
            };
            let _ = tx.send(result);
            wakeup();
        });
        cx.notify();
    }

    pub(super) fn add_custom_template(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let slash = self.settings_panel.tpl_slash.read(cx).value().to_string();
        let title = self.settings_panel.tpl_title.read(cx).value().to_string();
        let body = self.settings_panel.tpl_body.read(cx).value().to_string();
        match self.workspace.add_template(&slash, &title, &body) {
            Ok(_) => {
                self.settings_panel.error = None;
                self.settings_panel.notice = Some("Шаблон добавлен".into());
                self.settings_panel
                    .tpl_slash
                    .update(cx, |s, cx| s.set_value("", window, cx));
                self.settings_panel
                    .tpl_title
                    .update(cx, |s, cx| s.set_value("", window, cx));
                self.settings_panel
                    .tpl_body
                    .update(cx, |s, cx| s.set_value("", window, cx));
                self.save();
            }
            Err(err) => {
                self.settings_panel.error = Some(err.to_string());
            }
        }
        cx.notify();
    }

    pub(super) fn render_settings(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = palette(cx);
        let scale_pct = (self.workspace.settings.clamped_font_scale() * 100.0).round() as i32;
        let notif_enabled = self.workspace.settings.notifications_enabled;
        let templates = self.workspace.templates.clone();

        let mut tpl_list = div().flex().flex_col().gap_1();
        if templates.is_empty() {
            tpl_list = tpl_list.child(
                div()
                    .text_xs()
                    .text_color(rgb(colors.muted))
                    .child("Пользовательских шаблонов пока нет (встроенные: /review, /tests, /fix, /explain, /commit)."),
            );
        } else {
            for tpl in templates {
                let remove_id = tpl.id.clone();
                tpl_list = tpl_list.child(
                    div()
                        .px_3()
                        .py_2()
                        .rounded_lg()
                        .bg(rgb(colors.card))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::MEDIUM)
                                        .child(format!("/{} · {}", tpl.slash, tpl.title)),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(colors.muted))
                                        .text_ellipsis()
                                        .child(tpl.body),
                                ),
                        )
                        .child(
                            Button::new(SharedString::from(format!("del-tpl-{}", tpl.id)))
                                .icon(IconName::Trash)
                                .ghost()
                                .small()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.workspace.remove_template(&remove_id);
                                    this.save();
                                    cx.notify();
                                })),
                        ),
                );
            }
        }

        div()
            .id("settings-backdrop")
            .absolute()
            .inset_0()
            .bg(rgba(0x00000088))
            .flex()
            .items_center()
            .justify_center()
            .p_6()
            .on_click(cx.listener(|this, _, _, cx| {
                this.settings_panel.open = false;
                cx.notify();
            }))
            .child(
                div()
                    .id("settings-dialog")
                    .w(px(620.))
                    .max_h(relative(0.9))
                    .p_5()
                    .rounded_xl()
                    .bg(rgb(colors.panel))
                    .border_1()
                    .border_color(rgb(colors.border))
                    .shadow_2xl()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(18.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child("Настройки Quasar"),
                            )
                            .child(
                                Button::new("close-settings")
                                    .label("×")
                                    .ghost()
                                    .small()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.settings_panel.open = false;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .id("settings-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .gap_4()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .child(div().text_sm().font_weight(FontWeight::MEDIUM).child("Масштаб шрифта"))
                                            .child(div().text_xs().text_color(rgb(colors.muted)).child("Также работают Ctrl+ и Ctrl-")),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                Button::new("font-dec")
                                                    .label("A-")
                                                    .ghost()
                                                    .small()
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.adjust_font_scale(-0.05, cx);
                                                    })),
                                            )
                                            .child(div().text_sm().child(format!("{scale_pct}%")))
                                            .child(
                                                Button::new("font-inc")
                                                    .label("A+")
                                                    .ghost()
                                                    .small()
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.adjust_font_scale(0.05, cx);
                                                    })),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .child(div().text_sm().font_weight(FontWeight::MEDIUM).child("Уведомления Windows"))
                                            .child(div().text_xs().text_color(rgb(colors.muted)).child("Когда агент завершил ход или ждёт подтверждения в фоне")),
                                    )
                                    .child(
                                        Button::new("toggle-notifs")
                                            .label(if notif_enabled { "Включены" } else { "Выключены" })
                                            .ghost()
                                            .small()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.workspace.settings.notifications_enabled =
                                                    !this.workspace.settings.notifications_enabled;
                                                this.save();
                                                cx.notify();
                                            })),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .child(div().text_sm().font_weight(FontWeight::MEDIUM).child("Команда IDE (кнопка IDE в шапке)"))
                                    .child(Input::new(&self.settings_panel.editor_cmd))
                                    .child(div().text_sm().font_weight(FontWeight::MEDIUM).child("Команда терминала (пусто = авто wt / powershell)"))
                                    .child(Input::new(&self.settings_panel.terminal_cmd))
                                    .child(div().text_sm().font_weight(FontWeight::MEDIUM).child("DeepSeek API Key (для deepseek-chat / deepseek-reasoner)"))
                                    .child(Input::new(&self.settings_panel.deepseek_key))
                                    .child(div().text_sm().font_weight(FontWeight::MEDIUM).child("DeepSeek Base URL"))
                                    .child(Input::new(&self.settings_panel.deepseek_url))
                                    .child(
                                        div().flex().gap_2().child(
                                            Button::new("save-settings-btn")
                                                .label("Сохранить настройки")
                                                .primary()
                                                .small()
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.save_settings(cx);
                                                })),
                                        )
                                        .child(
                                            Button::new("backup-db-btn")
                                                .label("Резервная копия БД (.redb)…")
                                                .ghost()
                                                .small()
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.backup_database(cx);
                                                })),
                                        )
                                        .child(
                                            Button::new("open-logs-btn")
                                                .icon(IconName::FolderOpen)
                                                .label("Логи")
                                                .ghost()
                                                .small()
                                                .tooltip("Открыть папку диагностических логов Quasar")
                                                .on_click(|_, _, _| {
                                                    workspace_tools::open_logs_folder();
                                                }),
                                        ),
                                    ),
                            )
                            .child(
                                div()
                                    .pt_3()
                                    .border_t_1()
                                    .border_color(rgb(colors.border))
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .child(div().text_sm().font_weight(FontWeight::MEDIUM).child("Шаблоны промптов (/команда)"))
                                    .child(tpl_list)
                                    .child(
                                        div()
                                            .flex()
                                            .gap_2()
                                            .child(div().w(px(140.)).child(Input::new(&self.settings_panel.tpl_slash)))
                                            .child(div().flex_1().child(Input::new(&self.settings_panel.tpl_title))),
                                    )
                                    .child(Input::new(&self.settings_panel.tpl_body))
                                    .child(
                                        Button::new("add-tpl-btn")
                                            .icon(IconName::Plus)
                                            .label("Добавить шаблон")
                                            .ghost()
                                            .small()
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.add_custom_template(window, cx);
                                            })),
                                    ),
                            )
                            .when_some(self.settings_panel.error.clone(), |col, err| {
                                col.child(
                                    div()
                                        .p_2()
                                        .rounded_lg()
                                        .bg(rgb(colors.error_bg))
                                        .text_color(rgb(colors.error_text))
                                        .text_xs()
                                        .child(err),
                                )
                            })
                            .when_some(self.settings_panel.notice.clone(), |col, note| {
                                col.child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(colors.accent))
                                        .child(note),
                                )
                            }),
                    ),
            )
            .into_any_element()
    }
}
