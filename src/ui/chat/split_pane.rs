use crate::ui::*;
use quasar::format::{
    ChatDisplayItem, format_permission_input, group_chat_messages, split_tool_message,
};

const SPLIT_MAX_VISIBLE_ITEMS: usize = 60;

impl Shell {
    pub(in crate::ui) fn render_split_pane(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = palette(cx);
        let Some(split_id) = self.workspace.split_chat.clone() else {
            return div().into_any_element();
        };
        let Some(chat) = self
            .workspace
            .chats
            .iter()
            .find(|c| c.id == split_id)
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
        let live = self.agents.get(&split_id);
        let busy = live.is_some_and(|a| a.busy);
        let permissions = live.map(|a| a.permissions.clone()).unwrap_or_default();
        let waiting_perm = !permissions.is_empty();
        let messages: Vec<_> = self
            .workspace
            .messages
            .iter()
            .filter(|m| m.chat_id == split_id)
            .cloned()
            .collect();
        let display_items = group_chat_messages(&messages);
        let total_items = display_items.len();
        let skipped = total_items.saturating_sub(SPLIT_MAX_VISIBLE_ITEMS);
        let scale = self.workspace.settings.clamped_font_scale();
        let split_width = self.workspace.clamped_split_width();
        let focus_id = split_id.clone();
        let copied_id = self
            .copied_message
            .as_ref()
            .filter(|(_, at)| at.elapsed() < Duration::from_secs(2))
            .map(|(id, _)| id.clone());
        let expanded_groups = self.expanded_tool_groups.clone();
        let owner = cx.entity().downgrade();

        let mut list = div()
            .id("split-messages")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_4()
            .flex()
            .flex_col()
            .gap_3();
        if skipped > 0 {
            list = list.child(
                div()
                    .px_3()
                    .py_1p5()
                    .rounded_md()
                    .bg(rgb(colors.panel))
                    .text_xs()
                    .text_color(rgb(colors.muted))
                    .child(format!(
                        "Показаны последние {SPLIT_MAX_VISIBLE_ITEMS} из {total_items} блоков. Нажмите «В основной» для полной истории."
                    )),
            );
        }
        if display_items.is_empty() {
            list = list.child(
                div()
                    .text_sm()
                    .text_color(rgb(colors.muted))
                    .child("В этом чате пока нет сообщений."),
            );
        } else {
            for item in display_items.into_iter().skip(skipped) {
                match item {
                    ChatDisplayItem::ToolGroup {
                        id: group_id,
                        tools,
                    } => {
                        let expanded = expanded_groups.contains(&group_id);
                        let toggle_id = group_id.clone();
                        let toggle_owner = owner.clone();
                        let last = tools
                            .last()
                            .map(|t| split_tool_message(&t.text).0)
                            .unwrap_or_else(|| "Действие агента".into());
                        let mut group_card = div()
                            .rounded_lg()
                            .border_1()
                            .border_color(rgb(colors.border_subtle))
                            .when(expanded, |s| s.bg(rgb(colors.panel)))
                            .child(
                                div()
                                    .id(SharedString::from(format!("split-tool-{group_id}")))
                                    .px_3()
                                    .py_1p5()
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .text_xs()
                                    .text_color(rgb(colors.muted))
                                    .hover(|s| s.text_color(rgb(colors.text)))
                                    .on_click(move |_, _, cx| {
                                        let _ = toggle_owner.update(cx, |this, cx| {
                                            if !this.expanded_tool_groups.remove(&toggle_id) {
                                                this.expanded_tool_groups.insert(toggle_id.clone());
                                            }
                                            cx.notify();
                                        });
                                    })
                                    .child(if expanded { "▾" } else { "▸" })
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_ellipsis()
                                            .child(format!("⚙ {} действий · {last}", tools.len())),
                                    ),
                            );
                        if expanded {
                            let mut body = div()
                                .px_3()
                                .pb_2()
                                .pt_1()
                                .border_t_1()
                                .border_color(rgb(colors.border_subtle))
                                .flex()
                                .flex_col()
                                .gap_1();
                            for tool in tools {
                                let (title, _) = split_tool_message(&tool.text);
                                body = body.child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(colors.muted))
                                        .text_ellipsis()
                                        .child(format!("· {title}")),
                                );
                            }
                            group_card = group_card.child(body);
                        }
                        list = list.child(group_card);
                    }
                    ChatDisplayItem::Message(msg) => {
                        let user = msg.role == "user";
                        let is_copied = copied_id.as_deref() == Some(msg.id.as_str());
                        let copy_text = msg.text.clone();
                        let copy_msg_id = msg.id.clone();
                        let copy_owner = owner.clone();
                        let msg_group = SharedString::from(format!("split-msg-{}", msg.id));
                        list = list.child(
                            div()
                                .group(msg_group.clone())
                                .p_3()
                                .rounded_xl()
                                .when(user, |s| s.bg(rgb(colors.card)))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap_2()
                                        .mb_1()
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(rgb(if user {
                                                    colors.muted
                                                } else {
                                                    colors.accent
                                                }))
                                                .child(if user { "Вы" } else { "Antigravity" }),
                                        )
                                        .child(
                                            div()
                                                .when(!is_copied, |el| {
                                                    el.opacity(0.0)
                                                        .group_hover(msg_group, |s| s.opacity(1.0))
                                                })
                                                .child(
                                                    Button::new(SharedString::from(format!(
                                                        "split-copy-{}",
                                                        msg.id
                                                    )))
                                                    .label(if is_copied {
                                                        "✓"
                                                    } else {
                                                        "Копия"
                                                    })
                                                    .ghost()
                                                    .small()
                                                    .on_click(move |_, _, cx| {
                                                        cx.write_to_clipboard(
                                                            ClipboardItem::new_string(
                                                                copy_text.clone(),
                                                            ),
                                                        );
                                                        let _ =
                                                            copy_owner.update(cx, |this, cx| {
                                                                this.copied_message = Some((
                                                                    copy_msg_id.clone(),
                                                                    Instant::now(),
                                                                ));
                                                                cx.notify();
                                                            });
                                                    }),
                                                ),
                                        ),
                                )
                                .child(super::messages::render_markdown_with_code_copy(
                                    &format!("split-body-{}", msg.id),
                                    &msg.text,
                                    colors,
                                    copied_id.as_deref(),
                                    owner.clone(),
                                    px(14. * scale),
                                    1.5,
                                )),
                        );
                    }
                }
            }
        }

        let mut perm_strip = div().flex().flex_col().gap_2();
        for perm in permissions {
            let preview = format_permission_input(&perm.title, &perm.raw_input);
            let mut btns = div().flex().flex_wrap().gap_1();
            for option in &perm.options {
                let option_id = option.id.clone();
                let req_id = perm.id.clone();
                let target_chat = split_id.clone();
                let mut b = Button::new(SharedString::from(format!(
                    "split-perm-{req_id}-{option_id}"
                )))
                .label(option.name.clone())
                .small()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.answer_chat_permission_option(
                        &target_chat,
                        req_id.clone(),
                        option_id.clone(),
                        cx,
                    );
                }));
                if option.is_primary {
                    b = b.primary();
                } else {
                    b = b.ghost();
                }
                btns = btns.child(b);
            }
            perm_strip = perm_strip.child(
                div()
                    .mx_3()
                    .mb_2()
                    .p_3()
                    .rounded_lg()
                    .bg(rgb(colors.panel))
                    .border_1()
                    .border_color(rgb(colors.warning))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(colors.warning))
                            .child(format!("⚠ Разрешение: {}", perm.title)),
                    )
                    .when_some(preview.headline, |card, headline| {
                        card.child(
                            div()
                                .text_xs()
                                .text_color(rgb(colors.text))
                                .text_ellipsis()
                                .child(headline),
                        )
                    })
                    .child(btns),
            );
        }

        div()
            .h_full()
            .flex_shrink_0()
            .flex()
            .child(
                div()
                    .id("split-resize-handle")
                    .w(px(3.))
                    .h_full()
                    .cursor_col_resize()
                    .border_l_1()
                    .border_color(rgb(colors.border_subtle))
                    .hover(|s| s.border_color(rgb(colors.brand)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.resizing_split = true;
                            cx.notify();
                        }),
                    ),
            )
            .child(
                div()
                    .w(px(split_width))
                    .h_full()
                    .bg(rgb(colors.bg))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .h(px(50.))
                            .flex_shrink_0()
                            .px_4()
                            .bg(rgb(colors.panel))
                            .border_b_1()
                            .border_color(rgb(colors.border_subtle))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .when(waiting_perm, |s| {
                                        s.child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(colors.warning))
                                                .child("⚠"),
                                        )
                                    })
                                    .when(!waiting_perm && busy, |s| {
                                        s.child(
                                            div()
                                                .size(px(7.))
                                                .rounded_full()
                                                .bg(rgb(colors.accent)),
                                        )
                                    })
                                    .child({
                                        let split_owner = cx.entity().downgrade();
                                        let current_main = self.workspace.selected_chat.clone();
                                        let current_split = split_id.clone();
                                        let candidates: Vec<(String, String, String)> = self
                                            .workspace
                                            .chats
                                            .iter()
                                            .filter(|c| {
                                                !c.archived
                                                    && current_main.as_deref() != Some(c.id.as_str())
                                            })
                                            .map(|c| {
                                                let proj = self
                                                    .workspace
                                                    .projects
                                                    .iter()
                                                    .find(|p| p.id == c.project_id)
                                                    .map(|p| p.name.clone())
                                                    .unwrap_or_default();
                                                (c.id.clone(), c.title.clone(), proj)
                                            })
                                            .collect();
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .flex_col()
                                            .child(
                                                Button::new("split-switch-chat")
                                                    .label(chat.title)
                                                    .icon(gpui_kit::assets::IconName::ChevronDown)
                                                    .ghost()
                                                    .small()
                                                    .dropdown_menu(move |mut menu, _, _| {
                                                        for (cid, ctitle, cproj) in &candidates {
                                                            let o = split_owner.clone();
                                                            let target = cid.clone();
                                                            let label = if cproj.is_empty() {
                                                                ctitle.clone()
                                                            } else {
                                                                format!("{cproj} · {ctitle}")
                                                            };
                                                            menu = menu.item(
                                                                PopupMenuItem::new(label)
                                                                    .checked(cid == &current_split)
                                                                    .on_click(move |_, _, cx| {
                                                                        let _ = o.update(
                                                                            cx,
                                                                            |this, cx| {
                                                                                this.set_split_chat(
                                                                                    Some(
                                                                                        target
                                                                                            .clone(),
                                                                                    ),
                                                                                    cx,
                                                                                );
                                                                            },
                                                                        );
                                                                    }),
                                                            );
                                                        }
                                                        menu
                                                    }),
                                            )
                                            .child(
                                                div()
                                                    .px_2()
                                                    .text_xs()
                                                    .text_color(rgb(colors.muted))
                                                    .text_ellipsis()
                                                    .child(project_name),
                                            )
                                    }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        Button::new("split-focus")
                                            .label("В основной")
                                            .ghost()
                                            .small()
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                let prev = this.workspace.selected_chat.clone();
                                                this.select_chat(&focus_id, window, cx);
                                                if prev.as_deref() != Some(focus_id.as_str()) {
                                                    this.workspace.split_chat = prev;
                                                    this.save();
                                                    cx.notify();
                                                }
                                            })),
                                    )
                                    .child(
                                        Button::new("split-close")
                                            .label("×")
                                            .ghost()
                                            .small()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.set_split_chat(None, cx);
                                            })),
                                    ),
                            ),
                    )
                    .child(list)
                    .when(waiting_perm, |col| col.child(perm_strip)),
            )
            .into_any_element()
    }
}
