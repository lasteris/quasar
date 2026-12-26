use super::tool_badge_colors;
use crate::ui::syntax::highlight_text;
use crate::ui::*;
use gpui_kit::assets::IconName;
use gpui_kit::base::{SelectableText, TextView};
use quasar::format::{
    ChatDisplayItem, DiffLineKind, MarkdownSegment, ToolCategory, format_duration_short,
    format_timestamp, parse_tool_message, split_markdown_code_blocks,
};

impl Shell {
    pub(in crate::ui) fn collapse_old_turns(&mut self, chat_id: &str, cx: &mut Context<Self>) {
        let mut assistant_ids: Vec<String> = self
            .workspace
            .messages
            .iter()
            .filter(|m| {
                m.chat_id == chat_id
                    && m.role != "user"
                    && m.role != "tool"
                    && !matches!(m.status.as_str(), "pending" | "streaming")
            })
            .map(|m| m.id.clone())
            .collect();
        if assistant_ids.len() <= 2 {
            return;
        }
        assistant_ids.truncate(assistant_ids.len() - 2);
        for id in assistant_ids {
            self.collapsed_turns.insert(id);
        }
        self.scroller.update(cx, |s, cx| s.remeasure(cx));
        cx.notify();
    }

    pub(in crate::ui) fn expand_all_turns(&mut self, chat_id: &str, cx: &mut Context<Self>) {
        let ids: std::collections::HashSet<String> = self
            .workspace
            .messages
            .iter()
            .filter(|m| m.chat_id == chat_id)
            .map(|m| m.id.clone())
            .collect();
        self.collapsed_turns.retain(|id| !ids.contains(id));
        self.scroller.update(cx, |s, cx| s.remeasure(cx));
        cx.notify();
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_messages(
        &mut self,
        id: &str,
        display_items: std::sync::Arc<Vec<ChatDisplayItem>>,
        first_folder: &str,
        is_local: bool,
        find_query: &str,
        active_find_index: Option<usize>,
        spinner: &'static str,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if display_items.is_empty() {
            return div()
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
                )
                .into_any_element();
        }

        let busy = self.agents.get(id).is_some_and(|a| a.busy);
        let expanded_groups = self.expanded_tool_groups.clone();
        let collapsed_groups = self.collapsed_tool_groups.clone();
        let expanded_items = self.expanded_tool_items.clone();
        let expanded_thinking = self.expanded_thinking.clone();
        let collapsed_turns = self.collapsed_turns.clone();
        let display_items_for_chips = std::sync::Arc::clone(&display_items);
        let live_state = self.agents.get(id);
        let active_answer_id = live_state.and_then(|a| a.answer_id.clone());
        let live_phase = live_state
            .map(|a| a.phase.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Подключаемся к агенту…".into());
        let live_elapsed = live_state
            .and_then(|a| a.turn_started_at)
            .map(|t| format_duration_short(t.elapsed()));
        let thinking_active = live_state.is_some_and(|a| a.thinking_active);
        let thinking_by_answer = live_state
            .map(|a| a.thinking_by_answer.clone())
            .unwrap_or_default();
        let tool_started_at = live_state
            .map(|a| a.tool_started_at.clone())
            .unwrap_or_default();
        let tool_durations = live_state
            .map(|a| a.tool_durations.clone())
            .unwrap_or_default();
        let turn_summaries = live_state
            .map(|a| a.turn_summaries.clone())
            .unwrap_or_default();
        let project_folder_for_tools = first_folder.to_owned();
        let editor_cmd_for_tools = self.workspace.settings.editor_command.clone();
        let is_local_for_tools = is_local;
        let copied_id = self
            .copied_message
            .as_ref()
            .filter(|(_, at)| at.elapsed() < Duration::from_secs(2))
            .map(|(id, _)| id.clone());
        let find_query = find_query.to_owned();
        let scale = self.workspace.settings.clamped_font_scale();
        let owner = cx.entity().downgrade();
        let chat_id_for_msgs = id.to_owned();
        let chat_root = (!first_folder.is_empty()).then(|| PathBuf::from(first_folder));

        MessageScroller::new(
            "messages",
            self.scroller.clone(),
            move |index, _window, _cx| {
                let Some(item) = display_items.get(index) else {
                    return div().into_any_element();
                };
                match item {
                    ChatDisplayItem::ToolGroup {
                        id: group_id,
                        tools,
                    } => {
                        let active = tools.iter().any(|t| {
                            matches!(t.status.as_str(), "pending" | "in_progress" | "streaming")
                        });
                        let expanded = if active {
                            !collapsed_groups.contains(group_id)
                        } else {
                            expanded_groups.contains(group_id)
                        };
                        let failed = tools
                            .iter()
                            .any(|t| matches!(t.status.as_str(), "error" | "failed"));
                        let last_parsed = tools.last().map(|t| parse_tool_message(&t.text));
                        let last_badge = last_parsed
                            .as_ref()
                            .map(|p| (p.category, p.badge))
                            .unwrap_or((ToolCategory::Other, "TOOL"));
                        let last_summary = last_parsed
                            .as_ref()
                            .map(|p| {
                                if let Some(cmd) = &p.command {
                                    format!("$ {cmd}")
                                } else if let Some(path) = &p.file_path {
                                    path.clone()
                                } else {
                                    p.summary.clone()
                                }
                            })
                            .unwrap_or_else(|| "Действие агента".into());
                        let header_label = if tools.len() == 1 {
                            last_summary
                        } else {
                            format!("{} шагов · {}", tools.len(), last_summary)
                        };
                        let status_label = if active {
                            "выполняется…".to_owned()
                        } else if failed {
                            "с ошибкой".to_owned()
                        } else {
                            "готово".to_owned()
                        };
                        let (badge_fg, badge_bg) = tool_badge_colors(last_badge.0, colors);
                        let accent_border = if failed {
                            colors.error_text
                        } else if active {
                            colors.warning
                        } else {
                            colors.green
                        };
                        let is_find_match = !find_query.is_empty()
                            && tools
                                .iter()
                                .any(|t| t.text.to_lowercase().contains(&find_query));
                        let is_active_find = active_find_index == Some(index);
                        let toggle_id = group_id.clone();
                        let toggle_owner = owner.clone();
                        let calm_done =
                            !active && !failed && !expanded && !is_find_match && !is_active_find;
                        let mut card = div()
                            .w_full()
                            .max_w(px(940.))
                            .rounded_xl()
                            .border_1()
                            .border_color(rgb(if is_active_find {
                                colors.accent
                            } else if is_find_match || active {
                                colors.warning
                            } else if failed {
                                colors.error_text
                            } else if calm_done {
                                colors.border_subtle
                            } else {
                                colors.border
                            }))
                            .when(!calm_done, |s| s.bg(rgb(colors.panel)))
                            .when(calm_done, |s| s.hover(|h| h.bg(rgb(colors.card))))
                            .child(
                                div()
                                    .id(SharedString::from(format!("tool-group-{group_id}")))
                                    .px_4()
                                    .py_2()
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .on_click(move |_, _, cx| {
                                        let _ = toggle_owner.update(cx, |this, cx| {
                                            if active {
                                                if !this.collapsed_tool_groups.remove(&toggle_id) {
                                                    this.collapsed_tool_groups
                                                        .insert(toggle_id.clone());
                                                }
                                            } else if !this.expanded_tool_groups.remove(&toggle_id)
                                            {
                                                this.expanded_tool_groups.insert(toggle_id.clone());
                                            }
                                            this.scroller.update(cx, |s, cx| s.remeasure(cx));
                                            cx.notify();
                                        });
                                    })
                                    .child(
                                        Icon::new(if expanded {
                                            IconName::ChevronDown
                                        } else {
                                            IconName::ChevronRight
                                        })
                                        .size(px(14.))
                                        .text_color(rgb(colors.muted)),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(rgb(accent_border))
                                            .child(if active {
                                                spinner
                                            } else if failed {
                                                "✗"
                                            } else {
                                                "✓"
                                            }),
                                    )
                                    .child(
                                        div()
                                            .px_1()
                                            .rounded_sm()
                                            .bg(rgb(badge_bg))
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(badge_fg))
                                            .child(last_badge.1),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_sm()
                                            .text_color(rgb(colors.text))
                                            .text_ellipsis()
                                            .child(header_label),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(rgb(accent_border))
                                            .child(status_label),
                                    ),
                            );
                        if expanded {
                            let mut body = div()
                                .px_4()
                                .pb_3()
                                .pt_2()
                                .border_t_1()
                                .border_color(rgb(colors.border))
                                .flex()
                                .flex_col()
                                .gap_2();
                            for tool in tools {
                                let parsed = parse_tool_message(&tool.text);
                                let (t_fg, t_bg) = tool_badge_colors(parsed.category, colors);
                                let tool_expanded = expanded_items.contains(&tool.id);
                                let tool_id = tool.id.clone();
                                let item_owner = owner.clone();
                                let ts = format_timestamp(tool.created_at);
                                let is_running = matches!(
                                    tool.status.as_str(),
                                    "pending" | "in_progress" | "streaming"
                                );
                                let is_err = matches!(tool.status.as_str(), "error" | "failed");
                                let step_glyph = if is_running {
                                    spinner
                                } else if is_err {
                                    "✗"
                                } else if tool.status == "interrupted" {
                                    "■"
                                } else {
                                    "✓"
                                };
                                let step_color = if is_running {
                                    colors.warning
                                } else if is_err {
                                    colors.error_text
                                } else if tool.status == "interrupted" {
                                    colors.muted
                                } else {
                                    colors.green
                                };
                                let duration_str = tool_durations
                                    .get(&tool.id)
                                    .copied()
                                    .or_else(|| tool.tool_duration_ms.map(Duration::from_millis))
                                    .or_else(|| {
                                        if is_running {
                                            tool_started_at.get(&tool.id).map(|t| t.elapsed())
                                        } else {
                                            None
                                        }
                                    })
                                    .map(format_duration_short);
                                let status_meta = match duration_str {
                                    Some(dur) if !ts.is_empty() => format!("{dur} · {ts}"),
                                    Some(dur) => dur,
                                    None => ts,
                                };
                                let mut headline = div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(rgb(step_color))
                                            .child(step_glyph),
                                    )
                                    .child(
                                        div()
                                            .px_1()
                                            .rounded_sm()
                                            .bg(rgb(t_bg))
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(t_fg))
                                            .child(parsed.badge),
                                    );
                                if let Some(cmd) = &parsed.command {
                                    headline = headline
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .flex()
                                                .items_center()
                                                .gap_1()
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(rgb(colors.purple))
                                                        .child("$"),
                                                )
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .text_xs()
                                                        .text_color(rgb(colors.text))
                                                        .text_ellipsis()
                                                        .child(cmd.clone()),
                                                ),
                                        )
                                        .when_some(parsed.exit_code, |row, code| {
                                            let (fg, bg) = if code == 0 {
                                                (colors.green, colors.green_bg)
                                            } else {
                                                (colors.error_text, colors.error_bg)
                                            };
                                            row.child(
                                                div()
                                                    .px_1()
                                                    .rounded_sm()
                                                    .bg(rgb(bg))
                                                    .text_xs()
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(rgb(fg))
                                                    .child(format!("exit {code}")),
                                            )
                                        });
                                } else if let Some(path) = &parsed.file_path {
                                    if is_local_for_tools {
                                        let open_folder = project_folder_for_tools.clone();
                                        let open_path = path.clone();
                                        let tip_path = path.clone();
                                        let menu_path = path.clone();
                                        let menu_owner = owner.clone();
                                        let open_editor = editor_cmd_for_tools.clone();
                                        let tool_file_owner = owner.clone();
                                        let file_label = std::path::Path::new(&open_path)
                                            .file_name()
                                            .map(|n| n.to_string_lossy().into_owned())
                                            .unwrap_or_else(|| open_path.clone());
                                        headline = headline.child(
                                            div()
                                                .id(SharedString::from(format!(
                                                    "tool-file-{}",
                                                    tool.id
                                                )))
                                                .flex_1()
                                                .min_w_0()
                                                .cursor_pointer()
                                                .text_xs()
                                                .text_color(rgb(colors.cyan))
                                                .hover(|s| s.underline())
                                                .text_ellipsis()
                                                .tooltip(move |window, cx| {
                                                    gpui_kit::component::tooltip::Tooltip::new(
                                                        format!(
                                                            "{tip_path}\nКлик — предпросмотр · Ctrl+клик — в IDE"
                                                        ),
                                                    )
                                                    .build(window, cx)
                                                })
                                                .on_click(move |event, window, cx| {
                                                    let open_external = event.modifiers().control
                                                        || event.modifiers().platform;
                                                    let _ = tool_file_owner.update(cx, |this, cx| {
                                                        if open_external {
                                                            workspace_tools::open_file_in_editor(
                                                                &open_folder,
                                                                &open_path,
                                                                &open_editor,
                                                            );
                                                            this.show_toast(
                                                                format!(
                                                                    "Открыт в IDE: {file_label}"
                                                                ),
                                                                false,
                                                                window,
                                                                cx,
                                                            );
                                                        } else {
                                                            this.open_file_preview(
                                                                &open_path, None, window, cx,
                                                            );
                                                        }
                                                    });
                                                })
                                                .child(path.clone())
                                                .context_menu(move |menu, _, _| {
                                                    crate::ui::file_viewer::build_file_context_menu(
                                                        menu,
                                                        menu_owner.clone(),
                                                        menu_path.clone(),
                                                        None,
                                                        true,
                                                    )
                                                }),
                                        );
                                    } else {
                                        headline = headline.child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_xs()
                                                .text_color(rgb(colors.cyan))
                                                .text_ellipsis()
                                                .child(path.clone()),
                                        );
                                    }
                                } else {
                                    headline = headline.child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_sm()
                                            .text_ellipsis()
                                            .child(parsed.summary.clone()),
                                    );
                                }
                                let mut row = div()
                                    .pl_3()
                                    .pr_2()
                                    .py_2()
                                    .rounded_lg()
                                    .bg(rgb(colors.card))
                                    .border_l_2()
                                    .border_color(rgb(step_color))
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap_2()
                                            .child(headline)
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap_2()
                                                    .flex_shrink_0()
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(rgb(if is_running {
                                                                colors.warning
                                                            } else {
                                                                colors.muted
                                                            }))
                                                            .child(status_meta),
                                                    )
                                                    .when(parsed.raw_detail.is_some(), |s| {
                                                        s.child(
                                                            Button::new(SharedString::from(
                                                                format!("tool-detail-{}", tool.id),
                                                            ))
                                                            .label(if tool_expanded {
                                                                "Скрыть"
                                                            } else {
                                                                "JSON"
                                                            })
                                                            .ghost()
                                                            .small()
                                                            .on_click(move |_, _, cx| {
                                                                let _ = item_owner.update(
                                                                    cx,
                                                                    |this, cx| {
                                                                        if !this
                                                                            .expanded_tool_items
                                                                            .remove(&tool_id)
                                                                        {
                                                                            this.expanded_tool_items
                                                                                .insert(
                                                                                    tool_id.clone(),
                                                                                );
                                                                        }
                                                                        this.scroller
                                                                            .update(cx, |s, cx| {
                                                                                s.remeasure(cx)
                                                                            });
                                                                        cx.notify();
                                                                    },
                                                                );
                                                            }),
                                                        )
                                                    }),
                                            ),
                                    );
                                if !parsed.diff_lines.is_empty() && !tool_expanded {
                                    let mut diff_box = div()
                                        .mt_1()
                                        .px_2()
                                        .py_1()
                                        .rounded_md()
                                        .bg(rgb(colors.panel))
                                        .flex()
                                        .flex_col()
                                        .gap_0p5();
                                    for dline in parsed.diff_lines.iter().take(6) {
                                        let (fg, bg) = match dline.kind {
                                            DiffLineKind::Added => {
                                                (colors.green, Some(colors.green_bg))
                                            }
                                            DiffLineKind::Removed => {
                                                (colors.error_text, Some(colors.error_bg))
                                            }
                                            DiffLineKind::Context => (colors.muted, None),
                                        };
                                        diff_box = diff_box.child(
                                            div()
                                                .px_1()
                                                .rounded_sm()
                                                .when_some(bg, |el, b| el.bg(rgb(b)))
                                                .text_xs()
                                                .text_color(rgb(fg))
                                                .text_ellipsis()
                                                .child(dline.text.clone()),
                                        );
                                    }
                                    row = row.child(diff_box);
                                }
                                if !parsed.output_peek.is_empty() && !tool_expanded {
                                    let mut out_box = div()
                                        .mt_1()
                                        .px_2()
                                        .py_1()
                                        .rounded_md()
                                        .bg(rgb(colors.panel))
                                        .border_l_2()
                                        .border_color(rgb(colors.border))
                                        .flex()
                                        .flex_col();
                                    for line in &parsed.output_peek {
                                        out_box = out_box.child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(colors.muted))
                                                .text_ellipsis()
                                                .child(line.clone()),
                                        );
                                    }
                                    row = row.child(out_box);
                                }
                                if let Some(err) = &parsed.error
                                    && !tool_expanded
                                {
                                    row = row.child(
                                        div()
                                            .mt_1()
                                            .px_2()
                                            .py_1()
                                            .rounded_md()
                                            .bg(rgb(colors.error_bg))
                                            .text_xs()
                                            .text_color(rgb(colors.error_text))
                                            .child(err.clone()),
                                    );
                                }
                                if tool_expanded && let Some(detail) = parsed.raw_detail {
                                    row = row.child(div().pt_1().text_xs().child(
                                        TextView::markdown(
                                            SharedString::from(format!("tool-body-{}", tool.id)),
                                            detail,
                                        ),
                                    ));
                                }
                                body = body.child(row);
                            }
                            card = card.child(body);
                        }
                        div()
                            .w_full()
                            .px_6()
                            .py_1()
                            .flex()
                            .justify_center()
                            .child(card)
                            .into_any_element()
                    }
                    ChatDisplayItem::Message(message) => {
                        let user = message.role == "user";
                        let title = if user { "Вы" } else { "✦ Antigravity" };
                        let is_live_answer = !user
                            && busy
                            && active_answer_id.as_deref() == Some(message.id.as_str());
                        let can_collapse_turn = !user
                            && !is_live_answer
                            && !matches!(message.status.as_str(), "pending" | "streaming");
                        let is_turn_collapsed =
                            can_collapse_turn && collapsed_turns.contains(&message.id);
                        let status = match message.status.as_str() {
                            "pending" => " · ожидание",
                            "streaming" => " · отвечает",
                            "error" | "failed" => " · ошибка",
                            "interrupted" => " · остановлено",
                            _ => "",
                        };
                        let ts = format_timestamp(message.created_at);
                        let thinking_for_msg = thinking_by_answer
                            .get(&message.id)
                            .cloned()
                            .or_else(|| message.thinking.clone());
                        let thinking_is_live = is_live_answer && thinking_active;
                        let thinking_open =
                            thinking_is_live || expanded_thinking.contains(&message.id);
                        let turn_summary = turn_summaries.get(&message.id).cloned().or_else(|| {
                            message.turn_summary.as_ref().map(|s| TurnSummary {
                                duration: Duration::from_millis(s.duration_ms),
                                tool_count: s.tool_count,
                                model_label: s.model_label.clone(),
                                status: s.status.clone(),
                            })
                        });
                        let role_accent = if message.status == "error" || message.status == "failed"
                        {
                            colors.error_text
                        } else if is_live_answer {
                            if thinking_is_live {
                                colors.purple
                            } else {
                                colors.warning
                            }
                        } else if user {
                            colors.cyan
                        } else {
                            colors.emerald
                        };
                        let is_find_match = !find_query.is_empty()
                            && message.text.to_lowercase().contains(&find_query);
                        let is_active_find = active_find_index == Some(index);
                        let is_copied = copied_id.as_deref() == Some(message.id.as_str());
                        let copy = message.text.clone();
                        let copy_msg_id = message.id.clone();
                        let copy_owner = owner.clone();
                        let action_msg_id = message.id.clone();
                        let action_chat_id = chat_id_for_msgs.clone();
                        let action_owner = owner.clone();
                        let mut actions = div().flex().items_center().gap_1();
                        if can_collapse_turn {
                            let col_id = message.id.clone();
                            let col_owner = owner.clone();
                            actions = actions.child(
                                Button::new(SharedString::from(format!(
                                    "collapse-turn-{}",
                                    message.id
                                )))
                                .label(if is_turn_collapsed {
                                    "Развернуть"
                                } else {
                                    "Свернуть"
                                })
                                .ghost()
                                .small()
                                .on_click(move |_, _, cx| {
                                    let _ = col_owner.update(cx, |this, cx| {
                                        if !this.collapsed_turns.remove(&col_id) {
                                            this.collapsed_turns.insert(col_id.clone());
                                        }
                                        this.scroller.update(cx, |s, cx| s.remeasure(cx));
                                        cx.notify();
                                    });
                                }),
                            );
                        }
                        if !busy {
                            let fork_owner = action_owner.clone();
                            let fork_chat = action_chat_id.clone();
                            let fork_id = action_msg_id.clone();
                            actions = actions.child(
                                Button::new(SharedString::from(format!("fork-{}", message.id)))
                                    .label("Ветка")
                                    .ghost()
                                    .small()
                                    .tooltip("Создать ветку чата с этого сообщения")
                                    .on_click(move |_, window, cx| {
                                        let _ = fork_owner.update(cx, |this, cx| {
                                            this.fork_from_message(
                                                &fork_chat, &fork_id, window, cx,
                                            );
                                        });
                                    }),
                            );
                        }
                        if !busy && user {
                            let edit_text = message.text.clone();
                            let edit_owner = action_owner.clone();
                            let edit_chat = action_chat_id.clone();
                            let edit_id = action_msg_id.clone();
                            actions = actions.child(
                                Button::new(SharedString::from(format!("edit-{}", message.id)))
                                    .label("Изменить")
                                    .ghost()
                                    .small()
                                    .on_click(move |_, window, cx| {
                                        let _ = edit_owner.update(cx, |this, cx| {
                                            this.edit_and_resend(
                                                &edit_chat, &edit_id, &edit_text, window, cx,
                                            );
                                        });
                                    }),
                            );
                        } else if !busy && !user {
                            let retry_owner = action_owner.clone();
                            let retry_chat = action_chat_id.clone();
                            let retry_id = action_msg_id.clone();
                            actions = actions.child(
                                Button::new(SharedString::from(format!("retry-{}", message.id)))
                                    .label("Повторить")
                                    .ghost()
                                    .small()
                                    .on_click(move |_, window, cx| {
                                        let _ = retry_owner.update(cx, |this, cx| {
                                            this.retry_from_message(
                                                &retry_chat,
                                                &retry_id,
                                                window,
                                                cx,
                                            );
                                        });
                                    }),
                            );
                        }
                        actions = actions.child(
                            Button::new(SharedString::from(format!("copy-{}", message.id)))
                                .label(if is_copied {
                                    "Скопировано ✓"
                                } else {
                                    "Копировать"
                                })
                                .ghost()
                                .small()
                                .on_click(move |_, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                                    let _ = copy_owner.update(cx, |this, cx| {
                                        this.copied_message =
                                            Some((copy_msg_id.clone(), Instant::now()));
                                        cx.notify();
                                    });
                                }),
                        );
                        let msg_group = SharedString::from(format!("msg-group-{}", message.id));
                        let keep_actions_visible = is_copied || is_turn_collapsed;
                        let mut msg_card = div()
                            .group(msg_group.clone())
                            .w_full()
                            .max_w(px(860.))
                            .p_4()
                            .rounded_xl()
                            .border_l_2()
                            .border_color(rgb(role_accent))
                            .when(user, |s| s.bg(rgb(colors.card)))
                            .when(is_find_match, |s| {
                                s.border_1().border_color(rgb(if is_active_find {
                                    colors.accent
                                } else {
                                    colors.warning
                                }))
                            })
                            .child(
                                div()
                                    .flex()
                                    .justify_between()
                                    .items_center()
                                    .mb_2()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(rgb(role_accent))
                                                    .child(if is_live_answer {
                                                        title.to_owned()
                                                    } else {
                                                        format!("{title}{status}")
                                                    }),
                                            )
                                            .when(is_live_answer, |row| {
                                                let elapsed = live_elapsed
                                                    .as_deref()
                                                    .map(|e| format!(" · {e}"))
                                                    .unwrap_or_default();
                                                let (fg, bg) = if thinking_is_live {
                                                    (colors.purple, colors.purple_bg)
                                                } else {
                                                    (colors.warning, colors.amber_bg)
                                                };
                                                row.child(
                                                    div()
                                                        .px_2()
                                                        .py_0p5()
                                                        .rounded_md()
                                                        .bg(rgb(bg))
                                                        .text_xs()
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .text_color(rgb(fg))
                                                        .child(format!(
                                                            "{spinner} {live_phase}{elapsed}"
                                                        )),
                                                )
                                            })
                                            .when(!ts.is_empty(), |s| {
                                                s.child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(rgb(colors.muted))
                                                        .child(ts),
                                                )
                                            }),
                                    )
                                    .child(actions.when(!keep_actions_visible, |el| {
                                        el.opacity(0.0).group_hover(msg_group, |s| s.opacity(1.0))
                                    })),
                            );
                        if is_turn_collapsed {
                            let preview_line = message
                                .text
                                .lines()
                                .map(str::trim)
                                .find(|l| !l.is_empty())
                                .unwrap_or("Ответ свёрнут")
                                .to_owned();
                            let mut compact_bits = Vec::new();
                            if let Some(summary) = &turn_summary {
                                compact_bits.push(format_duration_short(summary.duration));
                                if summary.tool_count > 0 {
                                    compact_bits.push(format!("{} ш.", summary.tool_count));
                                }
                            }
                            let expand_id = message.id.clone();
                            let expand_owner = owner.clone();
                            msg_card = msg_card.child(
                                div()
                                    .id(SharedString::from(format!("collapsed-row-{}", message.id)))
                                    .px_2p5()
                                    .py_1p5()
                                    .rounded_lg()
                                    .bg(rgb(colors.panel))
                                    .border_1()
                                    .border_color(rgb(colors.border_subtle))
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .hover(|s| s.border_color(rgb(colors.brand)))
                                    .on_click(move |_, _, cx| {
                                        let _ = expand_owner.update(cx, |this, cx| {
                                            this.collapsed_turns.remove(&expand_id);
                                            this.scroller.update(cx, |s, cx| s.remeasure(cx));
                                            cx.notify();
                                        });
                                    })
                                    .when(!compact_bits.is_empty(), |row| {
                                        row.child(
                                            div()
                                                .flex_shrink_0()
                                                .text_xs()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(rgb(colors.green))
                                                .child(compact_bits.join(" · ")),
                                        )
                                    })
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_xs()
                                            .text_color(rgb(colors.muted))
                                            .text_ellipsis()
                                            .child(preview_line),
                                    ),
                            );
                            return div()
                                .w_full()
                                .px_6()
                                .py_1()
                                .flex()
                                .justify_center()
                                .child(msg_card)
                                .into_any_element();
                        }
                        if let Some(thought) = thinking_for_msg
                            && !thought.trim().is_empty()
                        {
                            let think_id = message.id.clone();
                            let think_owner = owner.clone();
                            let mut think_box = div()
                                .mb_3()
                                .rounded_lg()
                                .border_1()
                                .border_color(rgb(if thinking_is_live {
                                    colors.purple
                                } else {
                                    colors.border
                                }))
                                .bg(rgb(colors.panel))
                                .child(
                                    div()
                                        .id(SharedString::from(format!(
                                            "think-toggle-{}",
                                            message.id
                                        )))
                                        .px_3()
                                        .py_1p5()
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .on_click(move |_, _, cx| {
                                            let _ = think_owner.update(cx, |this, cx| {
                                                if !this.expanded_thinking.remove(&think_id) {
                                                    this.expanded_thinking.insert(think_id.clone());
                                                }
                                                this.scroller.update(cx, |s, cx| s.remeasure(cx));
                                                cx.notify();
                                            });
                                        })
                                        .child(
                                            Icon::new(if thinking_open {
                                                IconName::ChevronDown
                                            } else {
                                                IconName::ChevronRight
                                            })
                                            .size(px(13.))
                                            .text_color(rgb(colors.purple)),
                                        )
                                        .child(
                                            div()
                                                .px_1()
                                                .rounded_sm()
                                                .bg(rgb(colors.purple_bg))
                                                .text_xs()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(rgb(colors.purple))
                                                .child("THINK"),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(if thinking_is_live {
                                                    colors.purple
                                                } else {
                                                    colors.muted
                                                }))
                                                .child(if thinking_is_live {
                                                    format!("{spinner} Размышляет…")
                                                } else {
                                                    "Размышление агента".into()
                                                }),
                                        ),
                                );
                            if thinking_open {
                                think_box = think_box.child(
                                    div()
                                        .px_3()
                                        .pb_2()
                                        .pt_1()
                                        .border_t_1()
                                        .border_color(rgb(colors.border))
                                        .text_xs()
                                        .text_color(rgb(colors.muted))
                                        .child(TextView::markdown(
                                            SharedString::from(format!(
                                                "think-body-{}",
                                                message.id
                                            )),
                                            thought,
                                        )),
                                );
                            }
                            msg_card = msg_card.child(think_box);
                        }
                        if message.text.is_empty() && is_live_answer {
                            let elapsed = live_elapsed
                                .as_deref()
                                .map(|e| format!(" ({e})"))
                                .unwrap_or_default();
                            msg_card = msg_card.child(
                                div()
                                    .py_2()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .text_sm()
                                    .text_color(rgb(colors.muted))
                                    .child(
                                        div()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(rgb(colors.warning))
                                            .child(spinner),
                                    )
                                    .child(format!("{live_phase}{elapsed}")),
                            );
                        } else {
                            let (image_paths, text) = if user {
                                extract_user_message_images(&message.text, chat_root.as_deref())
                            } else {
                                (Vec::new(), message.text.clone())
                            };
                            if !image_paths.is_empty() {
                                let mut gallery = div().flex().flex_wrap().gap_2().mb_2();
                                for img_path in &image_paths {
                                    gallery = gallery.child(
                                        div()
                                            .w(px(104.))
                                            .h(px(104.))
                                            .rounded_lg()
                                            .overflow_hidden()
                                            .bg(rgb(colors.bg))
                                            .border_1()
                                            .border_color(rgb(colors.border))
                                            .child(
                                                img(img_path.clone())
                                                    .size_full()
                                                    .object_fit(ObjectFit::Cover),
                                            ),
                                    );
                                }
                                msg_card = msg_card.child(gallery);
                            }
                            if !text.is_empty() || image_paths.is_empty() {
                                let display_text = if text.is_empty() {
                                    "Подключаемся к агенту…".to_owned()
                                } else {
                                    text
                                };
                                msg_card = msg_card.child(render_markdown_with_code_copy(
                                    &format!("body-{}", message.id),
                                    &display_text,
                                    colors,
                                    copied_id.as_deref(),
                                    owner.clone(),
                                    px(16. * scale),
                                    1.55,
                                ));
                            }
                        }
                        if let Some(summary) = turn_summary {
                            let (glyph, color) = match summary.status.as_str() {
                                "complete" => ("✓", colors.green),
                                "interrupted" => ("■", colors.warning),
                                _ => ("✗", colors.error_text),
                            };
                            let mut parts = vec![format_duration_short(summary.duration)];
                            if summary.tool_count > 0 {
                                let word = if summary.tool_count == 1 {
                                    "инструмент"
                                } else {
                                    "инструментов"
                                };
                                parts.push(format!("{} {word}", summary.tool_count));
                            }
                            if let Some(model) = summary.model_label {
                                parts.push(model);
                            }
                            let mut touched_files: Vec<String> = Vec::new();
                            if is_local_for_tools && summary.tool_count > 0 {
                                let mut back = index;
                                while back > 0 {
                                    back -= 1;
                                    match display_items_for_chips.get(back) {
                                        Some(ChatDisplayItem::ToolGroup { tools, .. }) => {
                                            for tool in tools {
                                                if let Some(path) =
                                                    parse_tool_message(&tool.text).file_path
                                                    && !touched_files.contains(&path)
                                                {
                                                    touched_files.push(path);
                                                }
                                            }
                                        }
                                        _ => break,
                                    }
                                }
                            }
                            let overflow_files = touched_files.len().saturating_sub(3);
                            let shown_files: Vec<String> =
                                touched_files.into_iter().take(3).collect();
                            let show_diff_btn =
                                summary.tool_count > 0 && !project_folder_for_tools.is_empty();
                            let diff_folder = project_folder_for_tools.clone();
                            let diff_chat_id = chat_id_for_msgs.clone();
                            let diff_owner = owner.clone();
                            let mut file_chips = div().flex().flex_wrap().items_center().gap_1();
                            for (fi, fpath) in shown_files.into_iter().enumerate() {
                                let short_name = std::path::Path::new(&fpath)
                                    .file_name()
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| fpath.clone());
                                let chip_owner = owner.clone();
                                let open_path = fpath.clone();
                                let chip_tip = fpath.clone();
                                let chip_menu_owner = owner.clone();
                                let chip_menu_path = fpath.clone();
                                file_chips = file_chips.child(
                                    div()
                                        .id(SharedString::from(format!(
                                            "turn-file-{}-{fi}",
                                            message.id
                                        )))
                                        .px_2()
                                        .py(px(1.))
                                        .rounded_full()
                                        .bg(rgb(colors.card))
                                        .border_1()
                                        .border_color(rgb(colors.border_subtle))
                                        .cursor_pointer()
                                        .text_xs()
                                        .text_color(rgb(colors.cyan))
                                        .hover(|s| s.border_color(rgb(colors.brand)))
                                        .tooltip(move |window, cx| {
                                            gpui_kit::component::tooltip::Tooltip::new(
                                                chip_tip.clone(),
                                            )
                                            .build(window, cx)
                                        })
                                        .on_click(move |_, window, cx| {
                                            let _ = chip_owner.update(cx, |this, cx| {
                                                this.open_file_preview(
                                                    &open_path, None, window, cx,
                                                );
                                            });
                                        })
                                        .child(short_name)
                                        .context_menu(move |menu, _, _| {
                                            crate::ui::file_viewer::build_file_context_menu(
                                                menu,
                                                chip_menu_owner.clone(),
                                                chip_menu_path.clone(),
                                                None,
                                                true,
                                            )
                                        }),
                                );
                            }
                            if overflow_files > 0 {
                                file_chips = file_chips.child(
                                    div()
                                        .px_1p5()
                                        .py(px(1.))
                                        .rounded_full()
                                        .bg(rgb(colors.card))
                                        .text_xs()
                                        .text_color(rgb(colors.muted))
                                        .child(format!("+{overflow_files}")),
                                );
                            }
                            msg_card = msg_card.child(
                                div()
                                    .mt_3()
                                    .pt_2()
                                    .border_t_1()
                                    .border_color(rgb(colors.border_subtle))
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .text_xs()
                                    .child(
                                        div()
                                            .flex()
                                            .flex_wrap()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(rgb(color))
                                                    .child(glyph),
                                            )
                                            .child(
                                                div()
                                                    .text_color(rgb(colors.muted))
                                                    .child(parts.join(" · ")),
                                            )
                                            .child(file_chips),
                                    )
                                    .when(show_diff_btn, |row| {
                                        row.child(
                                            div()
                                                .id(SharedString::from(format!(
                                                    "turn-diff-{}",
                                                    message.id
                                                )))
                                                .px_2()
                                                .py(px(1.))
                                                .rounded_full()
                                                .bg(rgb(colors.card))
                                                .border_1()
                                                .border_color(rgb(colors.border_subtle))
                                                .cursor_pointer()
                                                .text_xs()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(rgb(colors.muted))
                                                .hover(|s| {
                                                    s.border_color(rgb(colors.brand))
                                                        .text_color(rgb(colors.text))
                                                })
                                                .on_click(move |_, _, cx| {
                                                    let _ = diff_owner.update(cx, |this, cx| {
                                                        let host = this
                                                            .workspace
                                                            .chats
                                                            .iter()
                                                            .find(|c| c.id == diff_chat_id)
                                                            .and_then(|c| c.ssh_host.clone());
                                                        this.open_git_diff(
                                                            diff_folder.clone(),
                                                            host,
                                                            cx,
                                                        );
                                                    });
                                                })
                                                .child("Diff →"),
                                        )
                                    }),
                            );
                        }
                        div()
                            .w_full()
                            .px_6()
                            .py_3()
                            .flex()
                            .justify_center()
                            .child(msg_card)
                            .into_any_element()
                    }
                }
            },
        )
        .flex_1()
        .min_h_0()
        .with_jump_button_label("К последнему сообщению")
        .into_any_element()
    }
}

fn make_link_handler(
    owner: WeakEntity<Shell>,
) -> impl Fn(&SharedString, &ClickEvent, &mut Window, &mut App) + Send + Sync + 'static {
    move |url: &SharedString, event: &ClickEvent, window: &mut Window, cx: &mut App| {
        let open_external = event.modifiers().control || event.modifiers().platform;
        let _ = owner.update(cx, |this, cx| {
            let folder = this
                .workspace
                .selected_chat
                .as_ref()
                .and_then(|id| this.workspace.chats.iter().find(|c| &c.id == id))
                .and_then(|c| c.folders.first())
                .map(String::as_str)
                .unwrap_or("");
            let target = workspace_tools::parse_local_file_link(url.as_str()).or_else(|| {
                if folder.is_empty() {
                    None
                } else {
                    workspace_tools::parse_relative_file_link(
                        url.as_str(),
                        std::path::Path::new(folder),
                    )
                }
            });
            if let Some((path, line)) = target {
                let file_label = std::path::Path::new(&path)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.clone());
                if open_external {
                    workspace_tools::open_file_at_line_in_editor(
                        folder,
                        &path,
                        line,
                        &this.workspace.settings.editor_command,
                    );
                    let msg = match line {
                        Some(ln) => format!("Открыт в IDE: {file_label}:{ln}"),
                        None => format!("Открыт в IDE: {file_label}"),
                    };
                    this.show_toast(msg, false, window, cx);
                } else {
                    this.open_file_preview(&path, line, window, cx);
                }
            } else {
                cx.open_url(url.as_str());
            }
        });
    }
}

pub(super) fn render_markdown_with_code_copy(
    id_prefix: &str,
    text: &str,
    colors: Palette,
    copied_id: Option<&str>,
    owner: WeakEntity<Shell>,
    font_size: Pixels,
    line_height_rel: f32,
) -> AnyElement {
    let segments = split_markdown_code_blocks(text);
    if segments.len() <= 1 && matches!(segments.first(), None | Some(MarkdownSegment::Text(_))) {
        return div()
            .text_size(font_size)
            .line_height(relative(line_height_rel))
            .child(
                TextView::markdown(SharedString::from(id_prefix.to_owned()), text.to_owned())
                    .on_link_click(make_link_handler(owner)),
            )
            .into_any_element();
    }

    let mut col = div().flex().flex_col().gap_2();
    for (seg_idx, segment) in segments.into_iter().enumerate() {
        match segment {
            MarkdownSegment::Text(md) => {
                col = col.child(
                    div()
                        .text_size(font_size)
                        .line_height(relative(line_height_rel))
                        .child(
                            TextView::markdown(
                                SharedString::from(format!("{id_prefix}-txt-{seg_idx}")),
                                md,
                            )
                            .on_link_click(make_link_handler(owner.clone())),
                        ),
                );
            }
            MarkdownSegment::CodeBlock { language, code } => {
                let copy_key = format!("{id_prefix}-code-{seg_idx}");
                let is_copied = copied_id == Some(copy_key.as_str());
                let raw_lang = language
                    .as_deref()
                    .map(|l| l.trim().to_ascii_lowercase())
                    .unwrap_or_default();
                let lang_label = if raw_lang.is_empty() {
                    "код".to_owned()
                } else {
                    raw_lang.clone()
                };
                let norm_lang = match raw_lang.as_str() {
                    "rs" => "rust",
                    "js" | "mjs" | "cjs" => "javascript",
                    "ts" | "mts" | "cts" => "typescript",
                    "py" => "python",
                    "sh" | "shell" | "zsh" => "bash",
                    "ps" | "ps1" => "powershell",
                    "yml" => "yaml",
                    "kt" => "kotlin",
                    "c++" | "cc" => "cpp",
                    "cs" => "csharp",
                    "md" => "markdown",
                    other => other,
                };
                let (normalized_code, code_highlights) = highlight_text(&code, norm_lang, colors);
                let mut code_sel = SelectableText::new(
                    SharedString::from(format!("sel-{copy_key}")),
                    normalized_code,
                );
                if !code_highlights.is_empty() {
                    code_sel = code_sel.highlights(code_highlights);
                }
                let focus_owner = owner.clone();
                let code_col = div()
                    .px_3()
                    .py_2()
                    .cursor_text()
                    .text_size(font_size * 0.85)
                    .line_height(relative(1.45))
                    .text_color(rgb(colors.text))
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        let _ = focus_owner.update(cx, |this, cx| {
                            this.focus_handle.focus(window, cx);
                        });
                    })
                    .child(code_sel);
                let code_for_copy = code;
                let copy_key_for_click = copy_key.clone();
                let copy_owner = owner.clone();

                col = col.child(
                    div()
                        .rounded_lg()
                        .border_1()
                        .border_color(rgb(colors.border))
                        .bg(rgb(colors.card))
                        .overflow_hidden()
                        .child(
                            div()
                                .px_3()
                                .py_1()
                                .bg(rgb(colors.panel))
                                .border_b_1()
                                .border_color(rgb(colors.border))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(rgb(colors.muted))
                                        .child(lang_label),
                                )
                                .child(
                                    Button::new(SharedString::from(format!("copy-{copy_key}")))
                                        .icon(IconName::Copy)
                                        .label(if is_copied {
                                            "Скопировано ✓"
                                        } else {
                                            "Копировать"
                                        })
                                        .ghost()
                                        .small()
                                        .on_click(move |_, _, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                code_for_copy.clone(),
                                            ));
                                            let _ = copy_owner.update(cx, |this, cx| {
                                                this.copied_message = Some((
                                                    copy_key_for_click.clone(),
                                                    Instant::now(),
                                                ));
                                                cx.notify();
                                            });
                                        }),
                                ),
                        )
                        .child(code_col),
                );
            }
        }
    }
    col.into_any_element()
}

fn extract_user_message_images(
    text: &str,
    chat_root: Option<&std::path::Path>,
) -> (Vec<PathBuf>, String) {
    let mut images = Vec::new();
    let mut remaining = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        let candidate = if let Some(rel) = trimmed.strip_prefix('@') {
            chat_root.map(|r| r.join(rel))
        } else {
            let unquoted = trimmed
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .unwrap_or(trimmed);
            Some(PathBuf::from(unquoted))
        };
        if let Some(path) = candidate
            && super::composer::is_image_path(&path)
            && path.is_file()
        {
            images.push(path);
        } else {
            remaining.push(line);
        }
    }
    (images, remaining.join("\n").trim().to_owned())
}
