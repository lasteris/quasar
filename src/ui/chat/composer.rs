use crate::ui::*;
use gpui_kit::assets::IconName;
use quasar::{cli::ConfigOption, model::Chat};

pub(super) fn render_keycap(key: &'static str, label: &'static str, colors: Palette) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap_1()
        .child(
            div()
                .px_1p5()
                .py(px(1.))
                .rounded_sm()
                .bg(rgb(colors.bg))
                .border_1()
                .border_color(rgb(colors.border))
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(colors.text))
                .child(key),
        )
        .child(div().text_xs().text_color(rgb(colors.muted)).child(label))
        .into_any_element()
}

struct ComposerParts {
    queue_box: Option<AnyElement>,
    slash_popup: Option<AnyElement>,
    mention_popup: Option<AnyElement>,
    input_card: AnyElement,
}

impl Shell {
    pub(in crate::ui) fn open_composer_popup(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.workspace.selected_chat.is_none() {
            return;
        }
        self.composer_popup_open = true;
        self.composer
            .update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    pub(in crate::ui) fn open_composer_popup_with(
        &mut self,
        prefill: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(chat_id) = self.workspace.selected_chat.clone() else {
            return;
        };
        self.composer_popup_open = true;
        self.composer.update(cx, |state, cx| {
            state.set_value(prefill.to_owned(), window, cx);
            state.focus(window, cx);
        });
        if let Some(chat) = self.workspace.chats.iter_mut().find(|c| c.id == chat_id) {
            chat.draft = prefill.to_owned();
        }
        self.dirty = true;
        cx.notify();
    }

    pub(in crate::ui) fn close_composer_popup(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.composer_popup_open = false;
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    pub(super) fn render_chat_config_bar(
        &self,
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

        let mut mode_controls = div().flex().items_center().gap_1();
        let mut model_controls = div().flex().flex_wrap().items_center().gap_1();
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
                    .text_xs()
                    .text_color(rgb(colors.muted))
                    .child("Загружаем модели…"),
            );
        } else if config_pending {
            model_controls = model_controls.child(
                div()
                    .text_xs()
                    .text_color(rgb(colors.brand))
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
                    .text_xs()
                    .text_color(rgb(colors.muted))
                    .child("Модель задаёт agy"),
            );
        }

        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1()
            .px_1p5()
            .py_0p5()
            .rounded_full()
            .bg(rgb(colors.card))
            .border_1()
            .border_color(rgb(colors.border_subtle))
            .child(mode_controls)
            .child(div().w(px(1.)).h(px(14.)).bg(rgb(colors.border_subtle)))
            .child(model_controls)
            .into_any_element()
    }

    pub(super) fn render_chat_bottom_bar(
        &self,
        chat: &Chat,
        has_messages: bool,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = chat.id.clone();
        let busy = self.agents.get(&id).is_some_and(|a| a.busy);
        let has_draft = !chat.draft.trim().is_empty()
            || self
                .pending_attachments
                .get(&id)
                .is_some_and(|list| !list.is_empty());
        let trigger_label = if busy {
            "В очередь"
        } else if has_draft {
            "Продолжить черновик"
        } else if has_messages {
            "Ответить"
        } else {
            "Написать"
        };
        let queued_count = self
            .agents
            .get(&id)
            .map(|a| a.queued_prompts.len())
            .unwrap_or(0);

        let save_badge = if self.storage_failed {
            Some((colors.error_text, "Ошибка сохранения"))
        } else if !self.loaded {
            Some((colors.warning, "Загрузка…"))
        } else if self.dirty || self.revision > self.saved_revision {
            Some((colors.warning, "Сохраняем…"))
        } else {
            None
        };
        div()
            .px_5()
            .py_2p5()
            .flex_shrink_0()
            .bg(rgb(colors.bg))
            .border_t_1()
            .border_color(rgb(colors.border_subtle))
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(self.render_chat_config_bar(chat, colors, cx))
                    .when(queued_count > 0, |row| {
                        row.child(
                            div()
                                .id("bottom-bar-queue-chip")
                                .px_2()
                                .py_0p5()
                                .rounded_full()
                                .bg(rgb(colors.brand_soft))
                                .border_1()
                                .border_color(rgb(colors.brand_soft))
                                .cursor_pointer()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(colors.brand))
                                .hover(|s| s.border_color(rgb(colors.brand)))
                                .tooltip(|window, cx| {
                                    gpui_kit::component::tooltip::Tooltip::new(
                                        "Открыть очередь сообщений (Ctrl+L)",
                                    )
                                    .build(window, cx)
                                })
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_composer_popup(window, cx);
                                }))
                                .child(format!("В очереди: {queued_count}")),
                        )
                    })
                    .when_some(save_badge, |row, (save_dot, save_label)| {
                        row.child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .text_xs()
                                .text_color(rgb(colors.muted))
                                .child(div().size(px(6.)).rounded_full().bg(rgb(save_dot)))
                                .child(save_label),
                        )
                    }),
            )
            .child(
                div().flex().items_center().gap_2().child(
                    div()
                        .id("open-composer-popup")
                        .h(px(30.))
                        .px_3()
                        .rounded_full()
                        .bg(rgb(if has_draft || !has_messages {
                            colors.brand_soft
                        } else {
                            colors.card
                        }))
                        .border_1()
                        .border_color(rgb(if has_draft {
                            colors.brand
                        } else {
                            colors.border
                        }))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap_2()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(colors.text))
                        .hover(|s| s.border_color(rgb(colors.brand)).bg(rgb(colors.brand_soft)))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_composer_popup(window, cx);
                        }))
                        .when(has_draft, |btn| {
                            btn.child(div().size(px(6.)).rounded_full().bg(rgb(colors.brand)))
                        })
                        .child(
                            Icon::new(IconName::SquarePen)
                                .size(px(13.))
                                .text_color(rgb(colors.brand)),
                        )
                        .child(trigger_label)
                        .child(
                            div()
                                .px_1p5()
                                .py(px(1.))
                                .rounded_sm()
                                .bg(rgb(colors.panel))
                                .border_1()
                                .border_color(rgb(colors.border))
                                .text_xs()
                                .text_color(rgb(colors.muted))
                                .child("Ctrl+L"),
                        ),
                ),
            )
            .into_any_element()
    }

    fn build_composer_parts(
        &mut self,
        chat: &Chat,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> ComposerParts {
        let id = chat.id.clone();
        let busy = self.agents.get(&id).is_some_and(|a| a.busy);
        let config_pending = self.agents.get(&id).is_some_and(|a| a.config_pending);
        let scale = self.workspace.settings.clamped_font_scale();

        let stop_id = id.clone();
        let attach_id = id.clone();
        let drop_chat_id = id.clone();
        let paste_chat_id = id.clone();
        let paste_owner = cx.entity().downgrade();
        let attachments = self
            .pending_attachments
            .get(&id)
            .cloned()
            .unwrap_or_default();
        let has_attachments = !attachments.is_empty();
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

        let queue_box = if !queued_prompts.is_empty() {
            let mut queue_items = div()
                .id("composer-queue-list")
                .max_h(px(140.))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap_1();
            for (idx, item) in queued_prompts.iter().enumerate() {
                let q_chat = id.clone();
                let (preview, extra_lines) = queued_prompt_preview(item, 140);
                queue_items = queue_items.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .min_w_0()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_xs()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .child(preview),
                                )
                                .when_some(extra_lines, |row, line_count| {
                                    row.child(
                                        div()
                                            .flex_shrink_0()
                                            .text_xs()
                                            .text_color(rgb(colors.muted))
                                            .child(format_line_count(line_count)),
                                    )
                                }),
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
            Some(
                div()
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
                    )
                    .child(queue_items)
                    .into_any_element(),
            )
        } else {
            None
        };

        let slash_popup = if !slash_candidates.is_empty() {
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
            Some(popup.into_any_element())
        } else {
            None
        };

        let mention_popup = if !mention_candidates.is_empty() {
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
            Some(popup.into_any_element())
        } else {
            None
        };

        let has_composer_text = !composer_text.trim().is_empty() || has_attachments;
        let ghost = self.ghost_completion(&id, &composer_text, busy);
        let key_chat_id = id.clone();
        let placeholder = "Опишите задачу, вставьте лог или введите / для шаблона…";
        let input_card = div()
            .px_4()
            .pt_3()
            .pb_3()
            .flex()
            .flex_col()
            .gap_2p5()
            .capture_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                if this.palette_open
                    || this.projects_popup_open
                    || this.switcher_open
                    || this.file_viewer.open
                    || this.shortcuts_open
                    || this.settings_panel.open
                    || this.git_panel.open
                    || this.context_metrics_open
                    || this.editor.is_some()
                {
                    return;
                }
                let key = event.keystroke.key.as_str();
                let mods = &event.keystroke.modifiers;
                if key == "tab" && !mods.control && !mods.platform && !mods.alt && !mods.shift {
                    if this.try_composer_popup_key("tab", window, cx)
                        || this.try_accept_composer_ghost(&key_chat_id, window, cx)
                    {
                        cx.stop_propagation();
                    }
                } else if key == "escape" {
                    this.close_composer_popup(window, cx);
                    cx.stop_propagation();
                }
            }))
            .drag_over::<ExternalPaths>(move |s, _, _, _| s.border_color(rgb(colors.brand)))
            .on_drop(cx.listener(move |this, paths: &ExternalPaths, window, cx| {
                this.attach_dropped_paths(&drop_chat_id, paths.paths(), window, cx);
            }))
            .when(!attachments.is_empty(), |card| {
                let mut strip = div().flex().flex_wrap().items_center().gap_2();
                for (idx, att) in attachments.iter().enumerate() {
                    let remove_chat_id = id.clone();
                    let att_path = att.path.clone();
                    let att_name = att.name.clone();
                    strip = strip.child(
                        div()
                            .id(SharedString::from(format!("att-{id}-{idx}")))
                            .relative()
                            .w(px(72.))
                            .h(px(72.))
                            .rounded_lg()
                            .overflow_hidden()
                            .bg(rgb(colors.bg))
                            .border_1()
                            .border_color(rgb(colors.border))
                            .tooltip(move |window, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(att_name.clone())
                                    .build(window, cx)
                            })
                            .child(img(att_path).size_full().object_fit(ObjectFit::Cover))
                            .child(
                                div()
                                    .id(SharedString::from(format!("att-rm-{id}-{idx}")))
                                    .absolute()
                                    .top(px(3.))
                                    .right(px(3.))
                                    .w(px(18.))
                                    .h(px(18.))
                                    .rounded_full()
                                    .bg(rgb(colors.card))
                                    .border_1()
                                    .border_color(rgb(colors.border))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_xs()
                                    .text_color(rgb(colors.text))
                                    .cursor_pointer()
                                    .child("×")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(list) =
                                            this.pending_attachments.get_mut(&remove_chat_id)
                                            && idx < list.len()
                                        {
                                            list.remove(idx);
                                            if list.is_empty() {
                                                this.pending_attachments.remove(&remove_chat_id);
                                            }
                                            cx.notify();
                                        }
                                    })),
                            ),
                    );
                }
                card.child(strip)
            })
            .child(
                div()
                    .relative()
                    .min_h(px(110.))
                    .when(composer_text.is_empty(), |wrap| {
                        let (label, has_ghost) = match &ghost {
                            Some((text, _)) => (text.clone(), true),
                            None => (placeholder.to_owned(), false),
                        };
                        wrap.child(
                            div()
                                .absolute()
                                .inset_0()
                                .px(px(12.))
                                .py(px(8.))
                                .flex()
                                .items_start()
                                .justify_between()
                                .gap_2()
                                .text_size(px(16. * scale))
                                .text_color(rgb(colors.muted))
                                .opacity(if has_ghost { 0.72 } else { 0.58 })
                                .child(div().flex_1().min_w_0().truncate().child(label))
                                .when(has_ghost, |row| {
                                    row.child(
                                        div()
                                            .flex_shrink_0()
                                            .px_1p5()
                                            .py_0p5()
                                            .rounded_sm()
                                            .bg(rgb(colors.bg))
                                            .border_1()
                                            .border_color(rgb(colors.border))
                                            .text_xs()
                                            .text_color(rgb(colors.muted))
                                            .child("Tab"),
                                    )
                                }),
                        )
                    })
                    .child(
                        Textarea::new(&self.composer)
                            .appearance(false)
                            .text_size(px(16. * scale))
                            .disabled(!self.loaded)
                            .on_paste(move |item, window, cx| {
                                paste_owner
                                    .update(cx, |this, cx| {
                                        this.handle_composer_paste(&paste_chat_id, item, window, cx)
                                    })
                                    .unwrap_or(false)
                            }),
                    ),
            )
            .when(!composer_text.is_empty(), |card| {
                card.when_some(ghost.clone(), |card, (suffix, _)| {
                    let accept_chat_id = id.clone();
                    card.child(
                        div()
                            .id(SharedString::from(format!("ghost-bar-{id}")))
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .bg(rgb(colors.bg))
                            .border_1()
                            .border_color(rgb(colors.border))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.try_accept_composer_ghost(&accept_chat_id, window, cx);
                            }))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_sm()
                                    .text_color(rgb(colors.muted))
                                    .child(format!("…{suffix}")),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_xs()
                                    .text_color(rgb(colors.muted))
                                    .child("Tab — принять"),
                            ),
                    )
                })
            })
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
                                .child(
                                    Button::new("open-skills-panel")
                                        .icon(IconName::Layers)
                                        .label("Скиллы")
                                        .ghost()
                                        .small()
                                        .tooltip("Открыть панель глобальных и проектных скиллов")
                                        .disabled(!self.loaded)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.open_skills_panel(window, cx);
                                        })),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .when(busy, |row| {
                                row.child(
                                    Button::new("queue-send")
                                        .label("В очередь ↑")
                                        .primary()
                                        .disabled(config_pending || !has_composer_text)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.submit(window, cx)
                                        })),
                                )
                                .child(
                                    Button::new("stop")
                                        .label("Остановить")
                                        .ghost()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.stop(&stop_id, cx)
                                        })),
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
            )
            .into_any_element();

        ComposerParts {
            queue_box,
            slash_popup,
            mention_popup,
            input_card,
        }
    }

    pub(in crate::ui) fn render_composer_popup(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = palette(cx);
        let Some(chat) = self
            .workspace
            .selected_chat
            .as_ref()
            .and_then(|id| self.workspace.chats.iter().find(|c| &c.id == id))
            .cloned()
        else {
            return div().into_any_element();
        };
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
            .unwrap_or_else(|| "Этот компьютер".into());
        let diff_folder = chat.folders.first().cloned().unwrap_or_default();
        let diff_host = chat.ssh_host.clone();
        let git_status = if !diff_folder.is_empty() {
            self.current_git_status(&diff_folder, chat.ssh_host.as_deref())
                .cloned()
        } else {
            None
        };
        let busy = self.agents.get(&chat.id).is_some_and(|a| a.busy);
        let connecting = self.agents.get(&chat.id).is_some_and(|a| a.connecting);
        let parts = self.build_composer_parts(&chat, colors, cx);

        let chrome_header = div()
            .h(px(44.))
            .px_4()
            .border_b_1()
            .border_color(rgb(colors.border_subtle))
            .bg(rgb(colors.panel))
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .min_w_0()
                    .child(img("quasar.png").size(px(18.)))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(colors.text))
                            .text_ellipsis()
                            .child(if project_name.is_empty() {
                                chat.title.clone()
                            } else {
                                project_name
                            }),
                    )
                    .when_some(git_status, |row, git| {
                        let dirty = git.dirty_count > 0;
                        let label = if dirty {
                            format!("⎇ {} • {}", git.branch, git.dirty_count)
                        } else {
                            format!("⎇ {}", git.branch)
                        };
                        let f = diff_folder.clone();
                        let h = diff_host.clone();
                        row.child(
                            div()
                                .id("popup-composer-git-pill")
                                .px_2()
                                .py(px(2.))
                                .rounded_full()
                                .bg(rgb(if dirty { colors.amber_bg } else { colors.card }))
                                .border_1()
                                .border_color(rgb(if dirty {
                                    colors.warning
                                } else {
                                    colors.border
                                }))
                                .cursor_pointer()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(if dirty { colors.warning } else { colors.muted }))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.close_composer_popup(window, cx);
                                    this.open_git_diff(f.clone(), h.clone(), cx);
                                }))
                                .child(label),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_shrink_0()
                    .child(
                        div()
                            .size(px(6.))
                            .rounded_full()
                            .bg(rgb(if busy || connecting {
                                colors.warning
                            } else {
                                colors.green
                            })),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(colors.muted))
                            .child(environment),
                    )
                    .child(
                        Button::new("close-composer-popup")
                            .label("Esc")
                            .ghost()
                            .small()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.close_composer_popup(window, cx);
                            })),
                    ),
            );

        let chrome_footer = div()
            .px_4()
            .py_2()
            .border_t_1()
            .border_color(rgb(colors.border_subtle))
            .bg(rgb(colors.panel))
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_3()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_3()
                    .child(render_keycap(
                        "Enter",
                        if busy {
                            "в очередь"
                        } else {
                            "отправить"
                        },
                        colors,
                    ))
                    .child(render_keycap("/", "шаблон", colors))
                    .child(render_keycap("@", "файл", colors))
                    .child(render_keycap("Tab", "дополнить", colors)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(render_keycap("Ctrl+L", "скрыть", colors))
                    .child(render_keycap("Esc", "закрыть", colors)),
            );

        let has_popups = parts.slash_popup.is_some()
            || parts.mention_popup.is_some()
            || parts.queue_box.is_some();

        div()
            .id("composer-popup-backdrop")
            .occlude()
            .absolute()
            .inset_0()
            .bg(rgba(0x00000099))
            .flex()
            .justify_center()
            .items_start()
            .pt(px(96.))
            .px_6()
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, window, cx| {
                this.close_composer_popup(window, cx);
            }))
            .child(
                div()
                    .id("composer-popup-dialog")
                    .occlude()
                    .w(px(680.))
                    .max_w_full()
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
                    .child(chrome_header)
                    .child(parts.input_card)
                    .when(has_popups, |col| {
                        col.child(
                            div()
                                .px_4()
                                .pb_3()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .children(parts.queue_box)
                                .children(parts.slash_popup)
                                .children(parts.mention_popup),
                        )
                    })
                    .child(chrome_footer)
                    .with_animation(
                        "composer-popup-enter",
                        Animation::new(Duration::from_millis(160)).with_easing(ease_out_quint()),
                        |el, delta| el.opacity(0.35 + 0.65 * delta).mt(px((1.0 - delta) * 10.0)),
                    ),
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
        let chat_folders: Vec<String> = self
            .workspace
            .chats
            .iter()
            .find(|c| c.id == chat_id)
            .map(|c| c.folders.clone())
            .unwrap_or_default();
        let root = chat_folders.first().map(PathBuf::from);
        let mut current = self.composer.read(cx).value().to_string();
        let mut text_changed = false;
        for raw_path in paths {
            let path = stage_external_attachment(chat_id, raw_path, &chat_folders);
            if is_image_path(&path) {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.to_string_lossy().into_owned());
                let list = self
                    .pending_attachments
                    .entry(chat_id.to_owned())
                    .or_default();
                if !list.iter().any(|a| a.path == path) {
                    list.push(PendingAttachment { path, name });
                }
                continue;
            }
            let display = root
                .as_ref()
                .and_then(|r| path.strip_prefix(r).ok())
                .map(|rel| format!("@{}", rel.to_string_lossy().replace('\\', "/")))
                .unwrap_or_else(|| path.to_string_lossy().into_owned());
            if !current.is_empty() && !current.ends_with(char::is_whitespace) {
                current.push(' ');
            }
            current.push_str(&display);
            text_changed = true;
        }
        if text_changed {
            self.composer.update(cx, |state, cx| {
                state.set_value(current.clone(), window, cx);
                state.focus(window, cx);
            });
            if let Some(chat) = self.workspace.chats.iter_mut().find(|c| c.id == chat_id) {
                chat.draft = current;
            }
            self.dirty = true;
        } else {
            self.composer.update(cx, |state, cx| {
                state.focus(window, cx);
            });
        }
        cx.notify();
    }

    pub(in crate::ui) fn handle_composer_paste(
        &mut self,
        chat_id: &str,
        item: &ClipboardItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut paths = Vec::new();
        let mut pasted_images = Vec::new();
        for entry in &item.entries {
            match entry {
                ClipboardEntry::ExternalPaths(ext) => {
                    paths.extend(ext.paths().iter().cloned());
                }
                ClipboardEntry::Image(img_data) => {
                    if let Some(path) = save_pasted_image(chat_id, img_data) {
                        pasted_images.push(path);
                    }
                }
                ClipboardEntry::String(s) => {
                    if let Some(path) = parse_pasted_image_path(&s.text) {
                        paths.push(path);
                    }
                }
            }
        }
        paths.extend(pasted_images);
        if paths.is_empty() {
            return false;
        }
        self.attach_dropped_paths(chat_id, &paths, window, cx);
        true
    }

    pub(in crate::ui) fn ghost_completion(
        &self,
        chat_id: &str,
        composer_text: &str,
        busy: bool,
    ) -> Option<(String, String)> {
        let suggestion = self.composer_suggestions.get(chat_id);
        if composer_text.is_empty() {
            if busy {
                return None;
            }
            return suggestion.map(|s| (s.clone(), s.clone()));
        }
        if composer_text.contains('\n') || self.has_composer_popup_candidates(composer_text) {
            return None;
        }
        if let Some(s) = suggestion
            && let Some(suffix) = prefix_completion_suffix(composer_text, s)
        {
            return Some((suffix, s.clone()));
        }
        if composer_text.chars().count() < 3 {
            return None;
        }
        for tpl in self.workspace.all_templates() {
            if !tpl.body.contains('\n')
                && let Some(suffix) = prefix_completion_suffix(composer_text, &tpl.body)
            {
                return Some((suffix, tpl.body));
            }
        }
        for msg in self.workspace.messages.iter().rev() {
            if msg.chat_id == chat_id
                && msg.role == "user"
                && !msg.text.contains('\n')
                && msg.text.len() <= 120
                && let Some(suffix) = prefix_completion_suffix(composer_text, &msg.text)
            {
                return Some((suffix, msg.text.clone()));
            }
        }
        None
    }

    pub(in crate::ui) fn try_accept_composer_ghost(
        &mut self,
        chat_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let busy = self.agents.get(chat_id).is_some_and(|a| a.busy);
        let current = self.composer.read(cx).value().to_string();
        let Some((_, full)) = self.ghost_completion(chat_id, &current, busy) else {
            return false;
        };
        self.composer.update(cx, |state, cx| {
            state.set_value(full.clone(), window, cx);
            state.focus(window, cx);
        });
        if let Some(chat) = self.workspace.chats.iter_mut().find(|c| c.id == chat_id) {
            chat.draft = full;
        }
        self.composer_suggestions.remove(chat_id);
        self.dirty = true;
        cx.notify();
        true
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

pub(in crate::ui) fn config_label(category: &str, choice: &ConfigOption) -> String {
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

fn prefix_completion_suffix(typed: &str, candidate: &str) -> Option<String> {
    let typed_chars: Vec<char> = typed.chars().collect();
    let cand_chars: Vec<char> = candidate.chars().collect();
    if cand_chars.len() <= typed_chars.len() {
        return None;
    }
    for (a, b) in typed_chars.iter().zip(cand_chars.iter()) {
        if a.to_lowercase().ne(b.to_lowercase()) {
            return None;
        }
    }
    Some(cand_chars[typed_chars.len()..].iter().collect())
}

pub(in crate::ui) fn is_image_path(path: &std::path::Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "tif" | "tiff" | "avif" | "svg"
    )
}

fn parse_pasted_image_path(text: &str) -> Option<PathBuf> {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.contains('\n') {
        return None;
    }
    let unquoted = trimmed
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .or_else(|| {
            trimmed
                .strip_prefix('\'')
                .and_then(|s| s.strip_suffix('\''))
        })
        .unwrap_or(trimmed)
        .trim();
    let path = PathBuf::from(unquoted);
    if is_image_path(&path) && path.is_file() {
        Some(path)
    } else {
        None
    }
}

fn stage_external_attachment(chat_id: &str, path: &std::path::Path, folders: &[String]) -> PathBuf {
    if !path.is_file() {
        return path.to_path_buf();
    }
    let hook_dir = hook_directory(chat_id);
    let canon_path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let inside_workspace = folders.iter().any(|f| {
        let base = std::fs::canonicalize(f).unwrap_or_else(|_| PathBuf::from(f));
        canon_path.starts_with(&base)
    }) || std::fs::canonicalize(&hook_dir)
        .map(|h| canon_path.starts_with(&h))
        .unwrap_or_else(|_| path.starts_with(&hook_dir));
    if inside_workspace {
        return path.to_path_buf();
    }
    let dir = hook_dir.join("attachments");
    if std::fs::create_dir_all(&dir).is_err() {
        return path.to_path_buf();
    }
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "attachment".into());
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let dest = dir.join(format!("{stamp}-{file_name}"));
    if std::fs::copy(path, &dest).is_ok() {
        dest
    } else {
        path.to_path_buf()
    }
}

fn save_pasted_image(chat_id: &str, image: &gpui_kit::Image) -> Option<PathBuf> {
    let ext = match image.format {
        gpui_kit::ImageFormat::Png => "png",
        gpui_kit::ImageFormat::Jpeg => "jpg",
        gpui_kit::ImageFormat::Webp => "webp",
        gpui_kit::ImageFormat::Gif => "gif",
        gpui_kit::ImageFormat::Svg => "svg",
        gpui_kit::ImageFormat::Bmp => "bmp",
        gpui_kit::ImageFormat::Tiff => "tiff",
        gpui_kit::ImageFormat::Ico => "ico",
        gpui_kit::ImageFormat::Pnm => "pnm",
    };
    let dir = hook_directory(chat_id).join("attachments");
    std::fs::create_dir_all(&dir).ok()?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let path = dir.join(format!("pasted-{stamp}-{}.{ext}", image.id));
    std::fs::write(&path, &image.bytes).ok()?;
    Some(path)
}

fn queued_prompt_preview(text: &str, max_chars: usize) -> (String, Option<usize>) {
    let line_count = text.lines().count();
    let mut compact = String::new();
    let mut prev_ws = false;
    let mut chars_written = 0usize;
    let mut truncated = false;
    for ch in text.trim().chars() {
        if ch.is_whitespace() {
            if !prev_ws && !compact.is_empty() {
                if chars_written >= max_chars {
                    truncated = true;
                    break;
                }
                compact.push(' ');
                chars_written += 1;
                prev_ws = true;
            }
        } else {
            if chars_written >= max_chars {
                truncated = true;
                break;
            }
            compact.push(ch);
            chars_written += 1;
            prev_ws = false;
        }
    }
    let compact = compact.trim_end().to_owned();
    let preview = if truncated {
        format!("{compact}…")
    } else {
        compact
    };
    let multi_line = (line_count > 1).then_some(line_count);
    (preview, multi_line)
}

fn format_line_count(count: usize) -> String {
    let mod100 = count % 100;
    let word = match count % 10 {
        1 if mod100 != 11 => "строка",
        2..=4 if !(12..=14).contains(&mod100) => "строки",
        _ => "строк",
    };
    format!("{count} {word}")
}

#[cfg(test)]
mod tests {
    use super::{format_line_count, queued_prompt_preview};

    #[test]
    fn queued_prompt_preview_collapses_multiline_json_and_truncates() {
        let input = "пример тела\n\n{\n  \"a\": 1,\n  \"b\": 2\n}";
        let (preview, lines) = queued_prompt_preview(input, 20);
        assert!(!preview.contains('\n'));
        assert!(preview.ends_with('…'));
        assert_eq!(lines, Some(6));
    }

    #[test]
    fn queued_prompt_preview_keeps_short_single_line() {
        let (preview, lines) = queued_prompt_preview("  короткий   запрос  ", 140);
        assert_eq!(preview, "короткий запрос");
        assert_eq!(lines, None);
    }

    #[test]
    fn format_line_count_uses_russian_plurals() {
        assert_eq!(format_line_count(2), "2 строки");
        assert_eq!(format_line_count(5), "5 строк");
        assert_eq!(format_line_count(11), "11 строк");
        assert_eq!(format_line_count(21), "21 строка");
        assert_eq!(format_line_count(42), "42 строки");
    }
}
