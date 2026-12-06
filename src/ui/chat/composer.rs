use super::version_badge;
use crate::ui::*;
use gpui_kit::assets::IconName;
use quasar::{cli::ConfigOption, model::Chat};

impl Shell {
    pub(super) fn render_composer(
        &mut self,
        chat: &Chat,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = chat.id.clone();
        let busy = self.agents.get(&id).is_some_and(|a| a.busy);
        let connecting = self.agents.get(&id).is_some_and(|a| a.connecting);
        let config_pending = self.agents.get(&id).is_some_and(|a| a.config_pending);
        let connected = self.agents.get(&id).is_some_and(|a| a.handle.is_some());
        let config = self
            .agents
            .get(&id)
            .map(|a| a.config.clone())
            .unwrap_or_default();
        let scale = self.workspace.settings.clamped_font_scale();

        let mut footer = div()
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
        let attach_id = id.clone();
        let drop_chat_id = id.clone();
        let queued_prompts: Vec<String> = self
            .agents
            .get(&id)
            .map(|a| a.queued_prompts.iter().cloned().collect())
            .unwrap_or_default();
        let composer_text = self.composer.read(cx).value().to_string();
        let slash_candidates: Vec<quasar::model::PromptTemplate> =
            if let Some(q) = quasar::format::extract_slash_command(&composer_text) {
                self.workspace
                    .all_templates()
                    .into_iter()
                    .filter(|t| {
                        q.is_empty() || t.slash.contains(&q) || t.title.to_lowercase().contains(&q)
                    })
                    .take(6)
                    .collect()
            } else {
                Vec::new()
            };
        let mention_candidates: Vec<(usize, usize, String)> = if slash_candidates.is_empty()
            && let Some((at_pos, query)) = quasar::format::extract_at_mention(&composer_text)
        {
            let token_end = (at_pos + 1 + query.len()).min(composer_text.len());
            let cache_key = Self::file_index_cache_key(chat.ssh_host.as_deref(), &chat.folders);
            let q_lower = query.to_lowercase();
            self.file_index_cache
                .get(&cache_key)
                .map(|files| {
                    files
                        .iter()
                        .filter(|f| q_lower.is_empty() || f.to_lowercase().contains(&q_lower))
                        .take(6)
                        .map(|f| (at_pos, token_end, f.clone()))
                        .collect()
                })
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        if !queued_prompts.is_empty() {
            let mut queue_box = div()
                .p_2()
                .rounded_lg()
                .bg(rgb(colors.panel))
                .border_1()
                .border_color(rgb(colors.border))
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(colors.muted))
                        .child(format!("В очереди ({}):", queued_prompts.len())),
                );
            for (idx, item) in queued_prompts.iter().enumerate() {
                let q_chat = id.clone();
                queue_box = queue_box.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_xs()
                                .text_ellipsis()
                                .child(item.clone()),
                        )
                        .child(
                            Button::new(SharedString::from(format!("remove-queue-{idx}")))
                                .label("×")
                                .ghost()
                                .small()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(live) = this.agents.get_mut(&q_chat) {
                                        live.queued_prompts.remove(idx);
                                    }
                                    cx.notify();
                                })),
                        ),
                );
            }
            footer = footer.child(queue_box);
        }

        if !slash_candidates.is_empty() {
            let sel = self.mention_selected % slash_candidates.len();
            let mut popup = div()
                .p_2()
                .rounded_lg()
                .bg(rgb(colors.panel))
                .border_1()
                .border_color(rgb(colors.border))
                .flex()
                .flex_col()
                .gap_1();
            for (idx, tpl) in slash_candidates.into_iter().enumerate() {
                let target_chat = id.clone();
                let body = tpl.body.clone();
                popup = popup.child(
                    div()
                        .id(SharedString::from(format!("slash-tpl-{idx}")))
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .when(idx == sel, |s| s.bg(rgb(colors.selected)))
                        .hover(|s| s.bg(rgb(colors.selected)))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.composer.update(cx, |state, cx| {
                                state.set_value(body.clone(), window, cx);
                                state.focus(window, cx);
                            });
                            if let Some(c) = this
                                .workspace
                                .chats
                                .iter_mut()
                                .find(|c| c.id == target_chat)
                            {
                                c.draft = body.clone();
                            }
                            this.dirty = true;
                            cx.notify();
                        }))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .child(format!("/{} · {}", tpl.slash, tpl.title)),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(colors.muted))
                                .child("Tab / Enter"),
                        ),
                );
            }
            footer = footer.child(popup);
        }

        if !mention_candidates.is_empty() {
            let sel = self.mention_selected % mention_candidates.len();
            let mut popup = div()
                .p_2()
                .rounded_lg()
                .bg(rgb(colors.panel))
                .border_1()
                .border_color(rgb(colors.border))
                .flex()
                .flex_wrap()
                .gap_1();
            for (idx, (at_pos, token_end, file)) in mention_candidates.into_iter().enumerate() {
                let text_before = composer_text[..at_pos].to_owned();
                let text_after = composer_text[token_end..].to_owned();
                let insert_file = file.clone();
                let target_chat = id.clone();
                popup = popup.child(
                    Button::new(SharedString::from(format!("mention-{idx}")))
                        .label(format!("@{file}"))
                        .ghost()
                        .small()
                        .selected(idx == sel)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            let sep = if text_after.starts_with(char::is_whitespace) {
                                ""
                            } else {
                                " "
                            };
                            let updated = format!("{text_before}@{insert_file}{sep}{text_after}");
                            this.composer.update(cx, |state, cx| {
                                state.set_value(updated.clone(), window, cx);
                                state.focus(window, cx);
                            });
                            if let Some(c) = this
                                .workspace
                                .chats
                                .iter_mut()
                                .find(|c| c.id == target_chat)
                            {
                                c.draft = updated;
                            }
                            this.dirty = true;
                            cx.notify();
                        })),
                );
            }
            footer = footer.child(popup);
        }

        let has_composer_text = !composer_text.trim().is_empty();
        footer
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
                    .drag_over::<ExternalPaths>(move |s, _, _, _| {
                        s.border_color(rgb(colors.accent))
                    })
                    .on_drop(cx.listener(move |this, paths: &ExternalPaths, window, cx| {
                        this.attach_dropped_paths(&drop_chat_id, paths.paths(), window, cx);
                    }))
                    .child(
                        Textarea::new(&self.composer)
                            .appearance(false)
                            .text_size(px(16. * scale))
                            .disabled(!self.loaded),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(mode_controls)
                                    .when(chat.ssh_host.is_none(), |row| {
                                        row.child(
                                            Button::new("attach-files")
                                                .icon(IconName::Plus)
                                                .label("Файл")
                                                .ghost()
                                                .small()
                                                .tooltip(
                                                    "Прикрепить файл из проекта (или перетащите сюда / введите @файл)",
                                                )
                                                .disabled(!self.loaded)
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.pick_attachments(&attach_id, cx);
                                                })),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .items_center()
                                    .justify_end()
                                    .gap_2()
                                    .child(model_controls)
                                    .when(busy, |row| {
                                        row.child(
                                            Button::new("queue-send")
                                                .label("В очередь ↑")
                                                .ghost()
                                                .small()
                                                .disabled(config_pending || !has_composer_text)
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.submit(window, cx)
                                                })),
                                        )
                                        .child(
                                            Button::new("stop").label("Остановить").on_click(
                                                cx.listener(move |this, _, _, cx| {
                                                    this.stop(&stop_id, cx)
                                                }),
                                            ),
                                        )
                                    })
                                    .when(!busy, |row| {
                                        row.child(
                                            Button::new("send")
                                                .label("Отправить ↑")
                                                .primary()
                                                .disabled(config_pending || !has_composer_text)
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.submit(window, cx)
                                                })),
                                        )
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
                    .child("Enter — отправить · /шаблон · @файл · Ctrl+K — команды · Ctrl+Tab — недавний · Alt+A — внимание")
                    .when(self.workspace.sidebar_hidden, |row| {
                        row.child(version_badge("chat-version-badge", colors))
                    }),
            )
            .into_any_element()
    }

    pub(in crate::ui) fn attach_dropped_paths(
        &mut self,
        chat_id: &str,
        paths: &[PathBuf],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if paths.is_empty() {
            return;
        }
        let root = self
            .workspace
            .chats
            .iter()
            .find(|c| c.id == chat_id)
            .and_then(|c| c.folders.first())
            .map(PathBuf::from);
        let mut current = self.composer.read(cx).value().to_string();
        for path in paths {
            let display = root
                .as_ref()
                .and_then(|r| path.strip_prefix(r).ok())
                .map(|rel| format!("@{}", rel.to_string_lossy().replace('\\', "/")))
                .unwrap_or_else(|| path.to_string_lossy().into_owned());
            if !current.is_empty() && !current.ends_with(char::is_whitespace) {
                current.push(' ');
            }
            current.push_str(&display);
        }
        self.composer.update(cx, |state, cx| {
            state.set_value(current.clone(), window, cx);
            state.focus(window, cx);
        });
        if let Some(chat) = self.workspace.chats.iter_mut().find(|c| c.id == chat_id) {
            chat.draft = current;
        }
        self.dirty = true;
        cx.notify();
    }

    pub(in crate::ui) fn has_composer_popup_candidates(&self, composer_text: &str) -> bool {
        let Some(chat) = self
            .workspace
            .selected_chat
            .as_ref()
            .and_then(|id| self.workspace.chats.iter().find(|c| &c.id == id))
        else {
            return false;
        };
        if let Some(q) = quasar::format::extract_slash_command(composer_text) {
            return self.workspace.all_templates().into_iter().any(|t| {
                q.is_empty() || t.slash.contains(&q) || t.title.to_lowercase().contains(&q)
            });
        }
        if let Some((_, query)) = quasar::format::extract_at_mention(composer_text) {
            let cache_key = Self::file_index_cache_key(chat.ssh_host.as_deref(), &chat.folders);
            let q_lower = query.to_lowercase();
            return self.file_index_cache.get(&cache_key).is_some_and(|files| {
                files
                    .iter()
                    .any(|f| q_lower.is_empty() || f.to_lowercase().contains(&q_lower))
            });
        }
        false
    }

    pub(in crate::ui) fn try_composer_popup_key(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(chat) = self
            .workspace
            .selected_chat
            .as_ref()
            .and_then(|id| self.workspace.chats.iter().find(|c| &c.id == id))
            .cloned()
        else {
            return false;
        };
        let composer_text = self.composer.read(cx).value().to_string();
        if let Some(q) = quasar::format::extract_slash_command(&composer_text) {
            let matches: Vec<_> = self
                .workspace
                .all_templates()
                .into_iter()
                .filter(|t| {
                    q.is_empty() || t.slash.contains(&q) || t.title.to_lowercase().contains(&q)
                })
                .take(6)
                .collect();
            if matches.is_empty() {
                return false;
            }
            match key {
                "down" => {
                    self.mention_selected = (self.mention_selected + 1) % matches.len();
                    cx.notify();
                    return true;
                }
                "up" => {
                    self.mention_selected =
                        (self.mention_selected + matches.len() - 1) % matches.len();
                    cx.notify();
                    return true;
                }
                "tab" | "enter" => {
                    let body = matches[self.mention_selected % matches.len()].body.clone();
                    self.composer.update(cx, |s, cx| {
                        s.set_value(body.clone(), window, cx);
                        s.focus(window, cx);
                    });
                    if let Some(c) = self.workspace.chats.iter_mut().find(|c| c.id == chat.id) {
                        c.draft = body;
                    }
                    self.mention_selected = 0;
                    self.dirty = true;
                    cx.notify();
                    return true;
                }
                _ => return false,
            }
        }
        if let Some((at_pos, query)) = quasar::format::extract_at_mention(&composer_text) {
            let token_end = (at_pos + 1 + query.len()).min(composer_text.len());
            let cache_key = Self::file_index_cache_key(chat.ssh_host.as_deref(), &chat.folders);
            let q_lower = query.to_lowercase();
            let matches: Vec<String> = self
                .file_index_cache
                .get(&cache_key)
                .map(|files| {
                    files
                        .iter()
                        .filter(|f| q_lower.is_empty() || f.to_lowercase().contains(&q_lower))
                        .take(6)
                        .cloned()
                        .collect()
                })
                .unwrap_or_default();
            if matches.is_empty() {
                return false;
            }
            match key {
                "down" => {
                    self.mention_selected = (self.mention_selected + 1) % matches.len();
                    cx.notify();
                    return true;
                }
                "up" => {
                    self.mention_selected =
                        (self.mention_selected + matches.len() - 1) % matches.len();
                    cx.notify();
                    return true;
                }
                "tab" | "enter" => {
                    let file = &matches[self.mention_selected % matches.len()];
                    let tail = &composer_text[token_end..];
                    let sep = if tail.starts_with(char::is_whitespace) {
                        ""
                    } else {
                        " "
                    };
                    let updated = format!("{}@{file}{sep}{tail}", &composer_text[..at_pos]);
                    self.composer.update(cx, |s, cx| {
                        s.set_value(updated.clone(), window, cx);
                        s.focus(window, cx);
                    });
                    if let Some(c) = self.workspace.chats.iter_mut().find(|c| c.id == chat.id) {
                        c.draft = updated;
                    }
                    self.mention_selected = 0;
                    self.dirty = true;
                    cx.notify();
                    return true;
                }
                _ => return false,
            }
        }
        false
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
