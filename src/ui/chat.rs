use super::*;
use gpui_kit::assets::IconName;
use gpui_kit::base::TextView;
use quasar::cli::ConfigOption;

impl Shell {
    pub(super) fn render_chat(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = palette(cx);
        let chat = self
            .workspace
            .selected_chat
            .as_ref()
            .and_then(|id| self.workspace.chats.iter().find(|c| &c.id == id))
            .cloned();
        let (agent_location, copy_path) = if let Some(chat) = &chat {
            let known_path = self
                .agents
                .get(&chat.id)
                .and_then(|a| a.executable_path.clone());
            if let Some(host) = &chat.ssh_host {
                let label = known_path.as_deref().unwrap_or("определяем путь agy…");
                (format!("SSH · {host} · {label}"), known_path)
            } else {
                let path = known_path.unwrap_or_else(|| self.local_agy.to_string_lossy().into());
                (path.clone(), Some(path))
            }
        } else {
            let path = self.local_agy.to_string_lossy().to_string();
            (path.clone(), Some(path))
        };
        let tooltip = if let Some(path) = &copy_path {
            format!("Скопировать путь: {path}")
        } else {
            agent_location.clone()
        };
        let mut pane = div().flex_1().min_w_0().h_full().flex().flex_col().child(
            div()
                .h(px(48.))
                .flex_shrink_0()
                .px_4()
                .flex()
                .items_center()
                .gap_3()
                .border_b_1()
                .border_color(rgb(colors.border))
                .child(
                    Button::new("toggle-sidebar")
                        .icon(IconName::PanelLeft)
                        .ghost()
                        .tooltip(if self.workspace.sidebar_hidden {
                            "Показать боковую панель"
                        } else {
                            "Скрыть боковую панель"
                        })
                        .disabled(!self.loaded)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.workspace.sidebar_hidden = !this.workspace.sidebar_hidden;
                            this.save();
                            cx.notify();
                        })),
                )
                .child(div().text_xs().text_color(rgb(colors.muted)).child("agy"))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_sm()
                        .text_color(rgb(colors.muted))
                        .text_ellipsis()
                        .child(agent_location),
                )
                .child(
                    Button::new("copy-agy-path")
                        .icon(IconName::Copy)
                        .ghost()
                        .small()
                        .tooltip(tooltip)
                        .disabled(copy_path.is_none())
                        .on_click(move |_, _, cx| {
                            if let Some(path) = &copy_path {
                                cx.write_to_clipboard(ClipboardItem::new_string(path.clone()));
                            }
                        }),
                )
                .child(self.quota_indicator(chat.as_ref(), colors, cx))
                .child(
                    Button::new("toggle-theme")
                        .icon(if self.workspace.light_theme {
                            IconName::Moon
                        } else {
                            IconName::Sun
                        })
                        .ghost()
                        .tooltip(if self.workspace.light_theme {
                            "Тёмная тема · Graphite"
                        } else {
                            "Светлая тема · Бумага"
                        })
                        .disabled(!self.loaded)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.workspace.light_theme = !this.workspace.light_theme;
                            appearance::apply(this.workspace.light_theme, cx);
                            this.save();
                            cx.notify();
                        })),
                ),
        );
        if let Some(error) = &self.error {
            pane =
                pane.child(
                    div()
                        .px_5()
                        .py_3()
                        .bg(rgb(colors.error_bg))
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(div().flex_1().child(error.clone()))
                        .child(Button::new("dismiss-error").label("×").ghost().on_click(
                            cx.listener(|this, _, _, cx| {
                                this.error = None;
                                cx.notify();
                            }),
                        )),
                );
        }
        let Some(chat) = chat else {
            let has_projects = !self.workspace.projects.is_empty();
            return pane.child(div().flex_1().flex().flex_col().items_center().justify_center().gap_4()
                .child(div().text_size(px(40.)).text_color(rgb(colors.accent)).child("✦"))
                .child(div().text_size(px(28.)).font_weight(FontWeight::MEDIUM).child(if has_projects { "Откройте или создайте чат" } else { "Место для ваших проектов" }))
                .child(div().max_w(px(460.)).text_center().text_color(rgb(colors.muted)).child("Папки, задачи и разговоры с агентом — в одном рабочем пространстве."))
                .child(Button::new("first-project").label(if has_projects { "Новый чат" } else { "Создать проект" }).primary().disabled(!self.loaded).on_click(cx.listener(|this,_,window,cx| {
                    if let Some(project) = this.workspace.projects.first().map(|p| p.id.clone()) { this.new_chat(&project, window, cx); }
                    else { this.edit(EditKind::Project(None),window,cx); }
                }))))
                .into_any_element();
        };
        let id = chat.id.clone();
        let project_name = self
            .workspace
            .projects
            .iter()
            .find(|p| p.id == chat.project_id)
            .map(|p| p.name.clone())
            .unwrap_or_default();
        let environment = chat
            .ssh_host
            .as_ref()
            .map(|h| format!("SSH · {h}"))
            .unwrap_or("Этот компьютер".into());
        let busy = self.agents.get(&id).is_some_and(|a| a.busy);
        let connecting = self.agents.get(&id).is_some_and(|a| a.connecting);
        let config_pending = self.agents.get(&id).is_some_and(|a| a.config_pending);
        let connected = self.agents.get(&id).is_some_and(|a| a.handle.is_some());
        let permissions = self
            .agents
            .get(&id)
            .map(|a| a.permissions.clone())
            .unwrap_or_default();
        let config = self
            .agents
            .get(&id)
            .map(|a| a.config.clone())
            .unwrap_or_default();
        let new_project = chat.project_id.clone();
        pane = pane.child(
            div()
                .h(px(83.))
                .flex_shrink_0()
                .border_b_1()
                .border_color(rgb(colors.border))
                .px_6()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .min_w_0()
                        .child(
                            div()
                                .font_weight(FontWeight::MEDIUM)
                                .text_size(px(17.))
                                .text_ellipsis()
                                .child(chat.title),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(colors.muted))
                                .text_ellipsis()
                                .child(format!(
                                    "{project_name}  /  {environment}  /  {}",
                                    chat.folders.first().cloned().unwrap_or_default()
                                )),
                        ),
                )
                .child(
                    Button::new("header-new-chat")
                        .label("+ Новый чат")
                        .ghost()
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.new_chat(&new_project, window, cx)
                        })),
                ),
        );
        let messages: Vec<_> = self
            .workspace
            .messages
            .iter()
            .filter(|m| m.chat_id == id)
            .cloned()
            .collect();
        if messages.is_empty() {
            pane = pane.child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .child(div().text_size(px(30.)).child("С чего начнём?"))
                    .child(
                        div()
                            .text_color(rgb(colors.muted))
                            .child("Агент работает с папками этого чата."),
                    ),
            );
        } else {
            pane = pane.child(
                MessageScroller::new(
                    "messages",
                    self.scroller.clone(),
                    move |index, _window, _cx| {
                        let Some(message) = messages.get(index) else {
                            return div().into_any_element();
                        };
                        let user = message.role == "user";
                        let tool = message.role == "tool";
                        let title = if user {
                            "Вы"
                        } else if tool {
                            "Действие агента"
                        } else {
                            "Antigravity"
                        };
                        let status = match message.status.as_str() {
                            "pending" => " · ожидание",
                            "streaming" => " · отвечает",
                            "error" | "failed" => " · ошибка",
                            "interrupted" => " · остановлено",
                            _ => "",
                        };
                        let text = if message.text.is_empty() {
                            "Подключаемся к агенту…".to_owned()
                        } else {
                            message.text.clone()
                        };
                        let copy = message.text.clone();
                        div()
                            .w_full()
                            .px_6()
                            .py_3()
                            .flex()
                            .justify_center()
                            .child(
                                div()
                                    .w_full()
                                    .max_w(px(900.))
                                    .p_4()
                                    .rounded_xl()
                                    .when(user, |s| s.bg(rgb(colors.card)))
                                    .when(tool, |s| s.border_1().border_color(rgb(colors.border)))
                                    .child(
                                        div()
                                            .flex()
                                            .justify_between()
                                            .items_center()
                                            .mb_2()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(rgb(if message.status == "error" {
                                                        colors.error_text
                                                    } else if user {
                                                        colors.muted
                                                    } else {
                                                        colors.accent
                                                    }))
                                                    .child(format!("{title}{status}")),
                                            )
                                            .child(
                                                Button::new(SharedString::from(format!(
                                                    "copy-{}",
                                                    message.id
                                                )))
                                                .label("Копировать")
                                                .ghost()
                                                .small()
                                                .on_click(move |_, _, cx| {
                                                    cx.write_to_clipboard(
                                                        ClipboardItem::new_string(copy.clone()),
                                                    )
                                                }),
                                            ),
                                    )
                                    .child(
                                        div().text_size(px(16.)).line_height(relative(1.55)).child(
                                            TextView::markdown(
                                                SharedString::from(format!("body-{}", message.id)),
                                                text,
                                            ),
                                        ),
                                    ),
                            )
                            .into_any_element()
                    },
                )
                .flex_1()
                .min_h_0()
                .with_jump_button_label("К последнему сообщению"),
            );
        }
        for permission in permissions {
            let mut buttons = div().flex().flex_wrap().gap_2();
            for option in &permission.options {
                let option_id = option.id.clone();
                let label = option.name.clone();
                let request = permission.id.clone();
                let chat_id = id.clone();
                let mut button = Button::new(SharedString::from(format!(
                    "permission-{}-{option_id}",
                    request
                )))
                .label(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(live) = this.agents.get_mut(&chat_id) {
                        if let Some(handle) = &live.handle {
                            handle.answer_permission(request.clone(), Some(option_id.clone()));
                        }
                        live.permissions.retain(|p| p.id != request);
                    }
                    cx.notify();
                }));
                if option.is_primary {
                    button = button.primary();
                }
                buttons = buttons.child(button);
            }
            let request = permission.id.clone();
            let chat_id = id.clone();
            buttons = buttons.child(
                Button::new(SharedString::from(format!("reject-{request}")))
                    .label("Отменить запрос")
                    .ghost()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(live) = this.agents.get_mut(&chat_id) {
                            if let Some(handle) = &live.handle {
                                handle.answer_permission(request.clone(), None);
                            }
                            live.permissions.retain(|p| p.id != request);
                        }
                        cx.notify();
                    })),
            );
            let detail_json = serde_json::json!({
                "title": permission.title,
                "rawInput": permission.raw_input,
            });
            pane = pane.child(
                div()
                    .mx_6()
                    .my_2()
                    .p_4()
                    .rounded_lg()
                    .border_1()
                    .border_color(rgb(colors.accent))
                    .bg(rgb(colors.panel))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(div().font_weight(FontWeight::MEDIUM).child(format!(
                        "Агент запрашивает разрешение: {}",
                        permission.title
                    )))
                    .child(
                        div()
                            .id(SharedString::from(format!(
                                "permission-detail-{}",
                                permission.id
                            )))
                            .max_h(px(180.))
                            .overflow_y_scroll()
                            .child(TextView::markdown(
                                SharedString::from(format!("permission-text-{}", permission.id)),
                                format!(
                                    "```json\n{}\n```",
                                    serde_json::to_string_pretty(&detail_json).unwrap_or_default()
                                ),
                            )),
                    )
                    .child(buttons),
            );
        }
        let footer = div()
            .px_6()
            .pt_2()
            .pb_5()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap_2();
        let mut mode_controls = div().flex().items_center().gap_1();
        let mut model_controls = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_end()
            .gap_1();
        for control in config {
            if control.options.is_empty() {
                continue;
            }
            let config_id = control.id;
            let category = control.category;
            let current_value = control.current_value;
            let choices = control.options;
            let current = choices
                .iter()
                .find(|o| o.value == current_value)
                .map(|choice| config_label(&category, choice))
                .unwrap_or_else(|| current_value.clone());
            let chat_id = id.clone();
            let owner = cx.entity().downgrade();
            let menu_category = category.clone();
            let selector = Button::new(SharedString::from(format!("config-{config_id}")))
                .label(current)
                .icon(if category == "mode" {
                    permission_icon(&current_value)
                } else {
                    IconName::ChevronDown
                })
                .ghost()
                .small()
                .when(category == "mode", |button| {
                    button.tooltip(permission_description(&current_value))
                })
                .disabled(busy || connecting || config_pending)
                .dropdown_menu(move |mut menu, _, _| {
                    if menu_category == "mode" {
                        menu = menu.check_side(component::Side::Right);
                    }
                    for choice in &choices {
                        let value = choice.value.clone();
                        let owner = owner.clone();
                        let chat_id = chat_id.clone();
                        let config_id = config_id.clone();
                        let label = config_label(&menu_category, choice);
                        let item = if menu_category == "mode" {
                            permission_menu_item(&value, label)
                        } else {
                            PopupMenuItem::new(label)
                        };
                        menu = menu.item(item.checked(value == current_value).on_click(
                            move |_, _, cx| {
                                let _ = owner.update(cx, |this, cx| {
                                    this.change_config(
                                        &chat_id,
                                        config_id.clone(),
                                        value.clone(),
                                        cx,
                                    )
                                });
                            },
                        ));
                    }
                    menu
                });
            if category == "mode" {
                mode_controls = mode_controls.child(selector);
            } else {
                model_controls = model_controls.child(selector);
            }
        }
        if connecting {
            model_controls = model_controls.child(
                div()
                    .text_sm()
                    .text_color(rgb(colors.muted))
                    .child("Загружаем модели…"),
            );
        } else if config_pending {
            model_controls = model_controls.child(
                div()
                    .text_sm()
                    .text_color(rgb(colors.accent))
                    .child("Применяем…"),
            );
        } else if !connected {
            let retry_id = id.clone();
            model_controls = model_controls.child(
                Button::new("load-models")
                    .label("Загрузить модели")
                    .icon(IconName::RefreshCw)
                    .ghost()
                    .small()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.connect_chat(&retry_id);
                        cx.notify();
                    })),
            );
        } else if self.agents.get(&id).is_some_and(|a| a.config.is_empty()) {
            model_controls = model_controls.child(
                div()
                    .text_sm()
                    .text_color(rgb(colors.muted))
                    .child("Модель задаёт agy"),
            );
        }
        let stop_id = id.clone();
        let footer = footer
            .child(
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
                        Textarea::new(&self.composer)
                            .appearance(false)
                            .text_size(px(16.))
                            .disabled(!self.loaded),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .flex_wrap()
                            .gap_2()
                            .child(mode_controls)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .items_center()
                                    .justify_end()
                                    .gap_2()
                                    .child(model_controls)
                                    .child(if busy {
                                        Button::new("stop").label("Остановить").on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                this.stop(&stop_id, cx)
                                            }),
                                        )
                                    } else {
                                        Button::new("send")
                                            .label("Отправить ↑")
                                            .primary()
                                            .disabled(
                                                config_pending
                                                    || self
                                                        .composer
                                                        .read(cx)
                                                        .value()
                                                        .trim()
                                                        .is_empty(),
                                            )
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.submit(window, cx)
                                            }))
                                    }),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .text_xs()
                    .text_color(rgb(colors.muted))
                    .child("Enter — отправить · Shift+Enter — новая строка")
                    .when(self.workspace.sidebar_hidden, |row| {
                        row.child(version_badge("chat-version-badge", colors))
                    }),
            );
        pane.child(footer).into_any_element()
    }
}

fn permission_icon(value: &str) -> IconName {
    if value == "policy" {
        IconName::Settings
    } else {
        IconName::ShieldCheck
    }
}

fn permission_description(value: &str) -> &'static str {
    if value == "policy" {
        "Решения принимает agy по своим настройкам. Без запросов Quasar; действия, требующие подтверждения в CLI, могут быть отклонены."
    } else {
        "Команды и изменения требуют вашего подтверждения в Quasar. Чтение файлов выполняется по правилам agy."
    }
}

fn permission_menu_item(value: &str, label: String) -> PopupMenuItem {
    let description = permission_description(value);
    let accessible = format!("{label}. {description}");
    PopupMenuItem::element(move |_, cx| {
        let colors = palette(cx);
        div()
            .w(px(280.))
            .py_1()
            .flex()
            .flex_col()
            .gap_1()
            .child(div().font_weight(FontWeight::MEDIUM).child(label.clone()))
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(colors.muted))
                    .child(description),
            )
    })
    .accessibility_label(accessible)
    .icon(permission_icon(value))
}

fn config_label(category: &str, choice: &ConfigOption) -> String {
    let value = choice.value.as_str();
    let translated = match (category, value) {
        ("thought_level", "low") => Some("Низкое"),
        ("thought_level", "medium") => Some("Среднее"),
        ("thought_level", "high") => Some("Высокое"),
        ("thought_level", "xhigh") => Some("Очень высокое"),
        ("mode", "default") => Some("Спрашивать"),
        ("mode", "accept-edits") => Some("Разрешать правки"),
        ("mode", "auto") => Some("Авто"),
        ("mode", "plan") => Some("Планирование"),
        _ => None,
    };
    translated.unwrap_or(&choice.name).into()
}

pub(super) fn version_badge(id: &'static str, colors: Palette) -> AnyElement {
    let full = format!("v{} ({})", quasar::APP_VERSION, quasar::BUILD_VERSION);
    let tooltip = format!("Версия Quasar: {full} — нажмите, чтобы скопировать");
    Button::new(id)
        .label(quasar::BUILD_VERSION)
        .ghost()
        .small()
        .text_color(rgb(colors.muted))
        .tooltip(tooltip)
        .on_click(move |_, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(full.clone()));
        })
        .into_any_element()
}
