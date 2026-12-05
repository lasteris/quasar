use super::*;
use gpui_kit::base::TextView;

impl Shell {
    pub(super) fn render_chat(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let chat = self
            .workspace
            .selected_chat
            .as_ref()
            .and_then(|id| self.workspace.chats.iter().find(|c| &c.id == id))
            .cloned();
        let mut pane = div().flex_1().min_w_0().h_full().flex().flex_col();
        if let Some(error) = &self.error {
            pane =
                pane.child(
                    div()
                        .px_5()
                        .py_3()
                        .bg(rgb(0x48292d))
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
            return pane.child(div().flex_1().flex().flex_col().items_center().justify_center().gap_4()
                .child(div().text_size(px(40.)).text_color(rgb(ACCENT)).child("✦"))
                .child(div().text_size(px(28.)).font_weight(FontWeight::SEMIBOLD).child("Место для ваших проектов"))
                .child(div().max_w(px(460.)).text_center().text_color(rgb(MUTED)).child("Папки, задачи и разговоры с агентом — в одном рабочем пространстве."))
                .child(Button::new("first-project").label("Создать проект").primary().disabled(!self.loaded).on_click(cx.listener(|this,_,window,cx|this.edit(EditKind::Project(None),window,cx)))))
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
                .border_color(rgb(BORDER))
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
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(17.))
                                .text_ellipsis()
                                .child(chat.title),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(MUTED))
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
                            .text_color(rgb(MUTED))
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
                                    .when(user, |s| s.bg(rgb(CARD)))
                                    .when(tool, |s| s.border_1().border_color(rgb(BORDER)))
                                    .child(
                                        div()
                                            .flex()
                                            .justify_between()
                                            .items_center()
                                            .mb_2()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(rgb(if message.status == "error" {
                                                        0xff9a9a
                                                    } else if user {
                                                        MUTED
                                                    } else {
                                                        ACCENT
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
                                    .child(TextView::markdown(
                                        SharedString::from(format!("body-{}", message.id)),
                                        text,
                                    )),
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
                let Some(option_id) = option["optionId"].as_str().map(str::to_owned) else {
                    continue;
                };
                let label = option["name"].as_str().unwrap_or(&option_id).to_owned();
                let request = permission.id.clone();
                let chat_id = id.clone();
                buttons = buttons.child(
                    Button::new(SharedString::from(format!(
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
                    })),
                );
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
            pane = pane.child(
                div()
                    .mx_6()
                    .my_2()
                    .p_4()
                    .rounded_lg()
                    .border_1()
                    .border_color(rgb(ACCENT))
                    .bg(rgb(PANEL))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Агент запрашивает разрешение"),
                    )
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
                                    serde_json::to_string_pretty(&permission.tool)
                                        .unwrap_or_default()
                                ),
                            )),
                    )
                    .child(buttons),
            );
        }
        let mut footer = div()
            .px_6()
            .pt_2()
            .pb_5()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap_2();
        if !config.is_empty() {
            let mut options = div().flex().flex_wrap().gap_2();
            for option in config {
                let Some(config_id) = option["id"].as_str().map(str::to_owned) else {
                    continue;
                };
                let value = option["currentValue"].as_str().unwrap_or_default();
                let choices: Vec<Value> = option["options"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .into_iter()
                    .flat_map(|o| o["options"].as_array().cloned().unwrap_or_else(|| vec![o]))
                    .collect();
                let current = choices
                    .iter()
                    .find(|o| o["value"] == value)
                    .and_then(|o| o["name"].as_str())
                    .unwrap_or(value);
                let menu_id = config_id.clone();
                options = options.child(
                    Button::new(SharedString::from(format!("config-{config_id}")))
                        .label(format!(
                            "{}: {} ▾",
                            option["name"].as_str().unwrap_or(&config_id),
                            current
                        ))
                        .ghost()
                        .small()
                        .disabled(busy)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.config_menu = if this.config_menu.as_ref() == Some(&menu_id) {
                                None
                            } else {
                                Some(menu_id.clone())
                            };
                            cx.notify();
                        })),
                );
                if self.config_menu.as_ref() == Some(&config_id) {
                    let mut menu = div()
                        .flex()
                        .flex_wrap()
                        .gap_1()
                        .p_2()
                        .rounded_lg()
                        .bg(rgb(PANEL));
                    for choice in choices {
                        let Some(value) = choice["value"].as_str().map(str::to_owned) else {
                            continue;
                        };
                        let label = choice["name"].as_str().unwrap_or(&value).to_owned();
                        let config_id = config_id.clone();
                        let chat_id = id.clone();
                        menu = menu.child(
                            Button::new(SharedString::from(format!("choice-{config_id}-{value}")))
                                .label(label)
                                .small()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(handle) =
                                        this.agents.get(&chat_id).and_then(|a| a.handle.as_ref())
                                    {
                                        handle.configure(config_id.clone(), value.clone());
                                    }
                                    this.config_menu = None;
                                    cx.notify();
                                })),
                        );
                    }
                    footer = footer.child(menu);
                }
            }
            footer = footer.child(options);
        }
        let stop_id = id.clone();
        footer = footer.child(
            div()
                .p_3()
                .rounded_xl()
                .bg(rgb(CARD))
                .border_1()
                .border_color(rgb(BORDER))
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    Textarea::new(&self.composer)
                        .appearance(false)
                        .disabled(!self.loaded),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(MUTED))
                                .child("Enter — отправить · Shift+Enter — новая строка"),
                        )
                        .child(if busy {
                            Button::new("stop").label("Остановить").on_click(
                                cx.listener(move |this, _, _, cx| this.stop(&stop_id, cx)),
                            )
                        } else {
                            Button::new("send")
                                .label("Отправить ↑")
                                .primary()
                                .disabled(self.composer.read(cx).value().trim().is_empty())
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.submit(window, cx)),
                                )
                        }),
                ),
        );
        pane.child(footer).into_any_element()
    }
}
