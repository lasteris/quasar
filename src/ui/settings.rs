use super::*;
use gpui_kit::assets::IconName;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SettingsTab {
    General,
    Providers,
    Templates,
    Data,
}

pub(super) struct SettingsPanel {
    pub open: bool,
    pub tab: SettingsTab,
    pub editor_cmd: Entity<InputState>,
    pub terminal_cmd: Entity<InputState>,
    pub openai_key: Entity<InputState>,
    pub openai_url: Entity<InputState>,
    pub deepseek_key: Entity<InputState>,
    pub deepseek_url: Entity<InputState>,
    pub kimi_key: Entity<InputState>,
    pub kimi_url: Entity<InputState>,
    pub glm_key: Entity<InputState>,
    pub glm_url: Entity<InputState>,
    pub tpl_slash: Entity<InputState>,
    pub tpl_title: Entity<InputState>,
    pub tpl_body: Entity<InputState>,
    pub error: Option<String>,
    pub notice: Option<String>,
    pub scroll_handle: ScrollHandle,
    pub backup_rx: Option<mpsc::Receiver<std::result::Result<String, String>>>,
}

fn read_trimmed_url(field: &Entity<InputState>, default_url: &str, cx: &App) -> String {
    let url = field
        .read(cx)
        .value()
        .trim()
        .trim_end_matches('/')
        .to_owned();
    if url.is_empty() {
        default_url.into()
    } else {
        url
    }
}

impl Shell {
    pub(super) fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let s = &self.workspace.settings;
        let editor_val = s.editor_command.clone();
        let term_val = s.terminal_command.clone();
        let openai_key = s.openai_api_key.clone();
        let openai_url = s.openai_base_url.clone();
        let ds_key = s.deepseek_api_key.clone();
        let ds_url = s.deepseek_base_url.clone();
        let kimi_key = s.kimi_api_key.clone();
        let kimi_url = s.kimi_base_url.clone();
        let glm_key = s.glm_api_key.clone();
        let glm_url = s.glm_base_url.clone();

        for (field, value) in [
            (&self.settings_panel.editor_cmd, editor_val),
            (&self.settings_panel.terminal_cmd, term_val),
            (&self.settings_panel.openai_key, openai_key),
            (&self.settings_panel.openai_url, openai_url),
            (&self.settings_panel.deepseek_key, ds_key),
            (&self.settings_panel.deepseek_url, ds_url),
            (&self.settings_panel.kimi_key, kimi_key),
            (&self.settings_panel.kimi_url, kimi_url),
            (&self.settings_panel.glm_key, glm_key),
            (&self.settings_panel.glm_url, glm_url),
        ] {
            field.update(cx, |input, cx| input.set_value(value, window, cx));
        }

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

        let prev_providers = (
            self.workspace.settings.openai_api_key.clone(),
            self.workspace.settings.openai_base_url.clone(),
            self.workspace.settings.deepseek_api_key.clone(),
            self.workspace.settings.deepseek_base_url.clone(),
            self.workspace.settings.kimi_api_key.clone(),
            self.workspace.settings.kimi_base_url.clone(),
            self.workspace.settings.glm_api_key.clone(),
            self.workspace.settings.glm_base_url.clone(),
        );

        self.workspace.settings.openai_api_key = self
            .settings_panel
            .openai_key
            .read(cx)
            .value()
            .trim()
            .to_owned();
        self.workspace.settings.openai_base_url = read_trimmed_url(
            &self.settings_panel.openai_url,
            "https://api.openai.com/v1",
            cx,
        );
        self.workspace.settings.deepseek_api_key = self
            .settings_panel
            .deepseek_key
            .read(cx)
            .value()
            .trim()
            .to_owned();
        self.workspace.settings.deepseek_base_url = read_trimmed_url(
            &self.settings_panel.deepseek_url,
            "https://api.deepseek.com",
            cx,
        );
        self.workspace.settings.kimi_api_key = self
            .settings_panel
            .kimi_key
            .read(cx)
            .value()
            .trim()
            .to_owned();
        self.workspace.settings.kimi_base_url = read_trimmed_url(
            &self.settings_panel.kimi_url,
            "https://api.moonshot.ai/v1",
            cx,
        );
        self.workspace.settings.glm_api_key = self
            .settings_panel
            .glm_key
            .read(cx)
            .value()
            .trim()
            .to_owned();
        self.workspace.settings.glm_base_url = read_trimmed_url(
            &self.settings_panel.glm_url,
            "https://api.z.ai/api/paas/v4",
            cx,
        );

        let providers_changed = prev_providers
            != (
                self.workspace.settings.openai_api_key.clone(),
                self.workspace.settings.openai_base_url.clone(),
                self.workspace.settings.deepseek_api_key.clone(),
                self.workspace.settings.deepseek_base_url.clone(),
                self.workspace.settings.kimi_api_key.clone(),
                self.workspace.settings.kimi_base_url.clone(),
                self.workspace.settings.glm_api_key.clone(),
                self.workspace.settings.glm_base_url.clone(),
            );

        self.save();
        if providers_changed {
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
        self.settings_panel.error = None;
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

    fn render_provider_card(
        colors: Palette,
        name: &str,
        models_hint: &str,
        connected: bool,
        key_input: &Entity<InputState>,
        url_input: &Entity<InputState>,
    ) -> Div {
        let (badge_label, badge_bg, badge_fg) = if connected {
            ("Подключён", colors.selected, colors.accent)
        } else {
            ("Ключ не задан", colors.panel, colors.muted)
        };
        div()
            .p_3()
            .rounded_xl()
            .bg(rgb(colors.card))
            .border_1()
            .border_color(rgb(colors.border))
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_0p5()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(name.to_owned()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(colors.muted))
                                    .child(models_hint.to_owned()),
                            ),
                    )
                    .child(
                        div()
                            .px_2()
                            .py_0p5()
                            .rounded_full()
                            .bg(rgb(badge_bg))
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(badge_fg))
                            .child(badge_label),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(colors.muted))
                                    .child("API Key"),
                            )
                            .child(Input::new(key_input)),
                    )
                    .child(
                        div()
                            .w(px(210.))
                            .flex_shrink_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(colors.muted))
                                    .child("Base URL"),
                            )
                            .child(Input::new(url_input)),
                    ),
            )
    }

    pub(super) fn render_settings(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = palette(cx);
        let scale_pct = (self.workspace.settings.clamped_font_scale() * 100.0).round() as i32;
        let notif_enabled = self.workspace.settings.notifications_enabled;
        let active_tab = self.settings_panel.tab;

        let nav_items = [
            (SettingsTab::General, "settings-tab-general", "Основные"),
            (
                SettingsTab::Providers,
                "settings-tab-providers",
                "Провайдеры API",
            ),
            (SettingsTab::Templates, "settings-tab-templates", "Шаблоны"),
            (SettingsTab::Data, "settings-tab-data", "Данные и логи"),
        ];

        let mut sidebar_nav = div()
            .w(px(192.))
            .flex_shrink_0()
            .border_r_1()
            .border_color(rgb(colors.border))
            .p_3()
            .flex()
            .flex_col()
            .gap_1();

        for (tab, id, label) in nav_items {
            let selected = active_tab == tab;
            sidebar_nav = sidebar_nav.child(
                div()
                    .id(id)
                    .px_3()
                    .py_2()
                    .rounded_lg()
                    .cursor_pointer()
                    .text_sm()
                    .when(selected, |s| {
                        s.bg(rgb(colors.selected))
                            .text_color(rgb(colors.text))
                            .font_weight(FontWeight::MEDIUM)
                    })
                    .when(!selected, |s| {
                        s.text_color(rgb(colors.muted))
                            .hover(|h| h.bg(rgb(colors.card)).text_color(rgb(colors.text)))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings_panel.tab = tab;
                        this.settings_panel
                            .scroll_handle
                            .set_offset(point(px(0.), px(0.)));
                        cx.notify();
                    }))
                    .child(label),
            );
        }

        let content = match active_tab {
            SettingsTab::General => div()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .p_4()
                        .rounded_xl()
                        .bg(rgb(colors.card))
                        .border_1()
                        .border_color(rgb(colors.border))
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("Интерфейс и уведомления"),
                        )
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
                                        .child(div().text_sm().child("Масштаб шрифта"))
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(colors.muted))
                                                .child("Горячие клавиши: Ctrl+ и Ctrl-"),
                                        ),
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
                                        .child(
                                            div()
                                                .w(px(46.))
                                                .text_center()
                                                .text_sm()
                                                .font_weight(FontWeight::MEDIUM)
                                                .child(format!("{scale_pct}%")),
                                        )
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
                                .pt_3()
                                .border_t_1()
                                .border_color(rgb(colors.border))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_3()
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .child(div().text_sm().child("Уведомления о готовности"))
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(colors.muted))
                                                .child("Когда агент завершил ход или ждёт подтверждения в фоне"),
                                        ),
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
                                .pt_2()
                                .border_t_1()
                                .border_color(rgb(colors.border_subtle))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_3()
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .child(div().text_sm().child("Открывать при запуске"))
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(colors.muted))
                                                .child("Главная страница «Обзор пространства» или последний открытый чат"),
                                        ),
                                )
                                .child({
                                    let overview_start =
                                        self.workspace.settings.open_overview_on_start;
                                    Button::new("toggle-overview-on-start")
                                        .label(if overview_start {
                                            "Главная"
                                        } else {
                                            "Последний чат"
                                        })
                                        .ghost()
                                        .small()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.workspace.settings.open_overview_on_start =
                                                !this.workspace.settings.open_overview_on_start;
                                            this.save();
                                            cx.notify();
                                        }))
                                }),
                        ),
                )
                .child(
                    div()
                        .p_4()
                        .rounded_xl()
                        .bg(rgb(colors.card))
                        .border_1()
                        .border_color(rgb(colors.border))
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("Внешние инструменты"),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(colors.muted))
                                        .child("Команда IDE (кнопка IDE в шапке чата)"),
                                )
                                .child(Input::new(&self.settings_panel.editor_cmd)),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(colors.muted))
                                        .child("Команда терминала (пусто = системный терминал)"),
                                )
                                .child(Input::new(&self.settings_panel.terminal_cmd)),
                        ),
                ),
            SettingsTab::Providers => {
                let openai_connected = !self.workspace.settings.openai_api_key.trim().is_empty();
                let ds_connected = !self.workspace.settings.deepseek_api_key.trim().is_empty();
                let kimi_connected = !self.workspace.settings.kimi_api_key.trim().is_empty();
                let glm_connected = !self.workspace.settings.glm_api_key.trim().is_empty();

                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(colors.muted))
                            .child("Модели провайдера появляются в селекторе чата автоматически после сохранения API-ключа."),
                    )
                    .child(Self::render_provider_card(
                        colors,
                        "OpenAI (ChatGPT)",
                        "gpt-6-astra, gpt-6-sol, gpt-6-luna, gpt-5.4, gpt-5.4-mini",
                        openai_connected,
                        &self.settings_panel.openai_key,
                        &self.settings_panel.openai_url,
                    ))
                    .child(Self::render_provider_card(
                        colors,
                        "DeepSeek",
                        "deepseek-v4-pro, deepseek-flash",
                        ds_connected,
                        &self.settings_panel.deepseek_key,
                        &self.settings_panel.deepseek_url,
                    ))
                    .child(Self::render_provider_card(
                        colors,
                        "Kimi (Moonshot AI)",
                        "kimi-k3.1-pro, kimi-k3.1-pro-highspeed, kimi-k3",
                        kimi_connected,
                        &self.settings_panel.kimi_key,
                        &self.settings_panel.kimi_url,
                    ))
                    .child(Self::render_provider_card(
                        colors,
                        "GLM (Z.ai / Zhipu AI)",
                        "glm-5.4, glm-5.3-flash, glm-5.2, glm-5",
                        glm_connected,
                        &self.settings_panel.glm_key,
                        &self.settings_panel.glm_url,
                    ))
            }
            SettingsTab::Templates => {
                let templates = self.workspace.templates.clone();
                let mut tpl_list = div().flex().flex_col().gap_1p5();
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
                                .bg(rgb(colors.panel))
                                .border_1()
                                .border_color(rgb(colors.border))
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
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .p_4()
                            .rounded_xl()
                            .bg(rgb(colors.card))
                            .border_1()
                            .border_color(rgb(colors.border))
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Пользовательские шаблоны (/команда)"),
                            )
                            .child(tpl_list),
                    )
                    .child(
                        div()
                            .p_4()
                            .rounded_xl()
                            .bg(rgb(colors.card))
                            .border_1()
                            .border_color(rgb(colors.border))
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Новый шаблон"),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .child(div().w(px(140.)).child(Input::new(&self.settings_panel.tpl_slash)))
                                    .child(div().flex_1().child(Input::new(&self.settings_panel.tpl_title))),
                            )
                            .child(Input::new(&self.settings_panel.tpl_body))
                            .child(
                                div().flex().justify_end().child(
                                    Button::new("add-tpl-btn")
                                        .icon(IconName::Plus)
                                        .label("Добавить шаблон")
                                        .ghost()
                                        .small()
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.add_custom_template(window, cx);
                                        })),
                                ),
                            ),
                    )
            }
            SettingsTab::Data => div()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .p_4()
                        .rounded_xl()
                        .bg(rgb(colors.card))
                        .border_1()
                        .border_color(rgb(colors.border))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child("Импорт чатов из Codex"),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(colors.muted))
                                        .child("Выбрать и перенести историю диалогов из ~/.codex в Quasar"),
                                ),
                        )
                        .child(
                            Button::new("import-codex-settings-btn")
                                .icon(IconName::FolderOpen)
                                .label("Выбрать чаты…")
                                .ghost()
                                .small()
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_codex_import(window, cx);
                                })),
                        ),
                )
                .child(
                    div()
                        .p_4()
                        .rounded_xl()
                        .bg(rgb(colors.card))
                        .border_1()
                        .border_color(rgb(colors.border))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("Резервная копия базы данных"))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(colors.muted))
                                        .child("Сохранить снимок проектов, чатов и настроек в файл .redb"),
                                ),
                        )
                        .child(
                            Button::new("backup-db-btn")
                                .label("Создать копию…")
                                .ghost()
                                .small()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.backup_database(cx);
                                })),
                        ),
                )
                .child(
                    div()
                        .p_4()
                        .rounded_xl()
                        .bg(rgb(colors.card))
                        .border_1()
                        .border_color(rgb(colors.border))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("Диагностические логи"))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(colors.muted))
                                        .child("Открыть папку с логами Quasar в проводнике"),
                                ),
                        )
                        .child(
                            Button::new("open-logs-btn")
                                .icon(IconName::FolderOpen)
                                .label("Открыть папку")
                                .ghost()
                                .small()
                                .on_click(|_, _, _| {
                                    workspace_tools::open_logs_folder();
                                }),
                        ),
                ),
        };

        let status_banner = if let Some(err) = self.settings_panel.error.clone() {
            Some(
                div()
                    .text_xs()
                    .text_color(rgb(colors.error_text))
                    .child(err)
                    .into_any_element(),
            )
        } else {
            self.settings_panel.notice.clone().map(|note| {
                div()
                    .text_xs()
                    .text_color(rgb(colors.accent))
                    .child(note)
                    .into_any_element()
            })
        };

        div()
            .id("settings-backdrop")
            .occlude()
            .absolute()
            .inset_0()
            .bg(rgba(0x00000088))
            .flex()
            .items_center()
            .justify_center()
            .p_6()
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, _, cx| {
                this.settings_panel.open = false;
                cx.notify();
            }))
            .child(
                div()
                    .id("settings-dialog")
                    .occlude()
                    .w(px(760.))
                    .h(px(640.))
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
                            .child(
                                div()
                                    .text_size(px(16.))
                                    .font_weight(FontWeight::SEMIBOLD)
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
                            .flex_1()
                            .min_h_0()
                            .overflow_hidden()
                            .flex()
                            .flex_row()
                            .child(sidebar_nav)
                            .child({
                                let scroll_max = self.settings_panel.scroll_handle.max_offset();
                                let scroll_view = self.settings_panel.scroll_handle.bounds().size;
                                let scroll_off = self.settings_panel.scroll_handle.offset();
                                let scrollbar =
                                    if scroll_max.y > px(1.0) && scroll_view.height > px(1.0) {
                                        let max_y = f32::from(scroll_max.y);
                                        let view_h = f32::from(scroll_view.height);
                                        let track_h = (view_h - 16.0).max(24.0);
                                        let thumb_h = ((view_h / (view_h + max_y)) * track_h)
                                            .clamp(28.0, track_h);
                                        let progress =
                                            (-f32::from(scroll_off.y) / max_y).clamp(0.0, 1.0);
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

                                div()
                                    .relative()
                                    .flex_1()
                                    .h_full()
                                    .max_h_full()
                                    .min_w_0()
                                    .min_h_0()
                                    .child(
                                        div()
                                            .id("settings-scroll")
                                            .size_full()
                                            .overflow_y_scroll()
                                            .track_scroll(&self.settings_panel.scroll_handle)
                                            .on_scroll(cx.listener(|_, _, _, cx| {
                                                cx.notify();
                                            }))
                                            .child(div().p_5().pr_6().child(content)),
                                    )
                                    .children(scrollbar)
                            }),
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
                            .child(div().flex_1().min_w_0().children(status_banner))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        Button::new("cancel-settings-btn")
                                            .label("Закрыть")
                                            .ghost()
                                            .small()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.settings_panel.open = false;
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("save-settings-btn")
                                            .label("Сохранить настройки")
                                            .primary()
                                            .small()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.save_settings(cx);
                                            })),
                                    ),
                            ),
                    ),
            )
            .into_any_element()
    }
}
