use super::*;
use gpui_kit::assets::IconName;
use gpui_kit::base::TextView;
use quasar::{
    cli::ConfigOption,
    format::{
        ChatDisplayItem, PermissionKind, format_permission_input, format_timestamp,
        group_chat_messages, split_tool_message,
    },
};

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
                    Button::new("open-settings")
                        .icon(IconName::Settings)
                        .ghost()
                        .tooltip("Настройки Quasar")
                        .disabled(!self.loaded)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_settings(window, cx);
                        })),
                )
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
        let first_folder = chat.folders.first().cloned().unwrap_or_default();
        let folders_label = if chat.folders.len() > 1 {
            format!("{first_folder} (+{})", chat.folders.len() - 1)
        } else {
            first_folder.clone()
        };
        let all_folders_tooltip = chat.folders.join("\n");
        let is_local = chat.ssh_host.is_none() && !first_folder.is_empty();
        let git_status = if !first_folder.is_empty() {
            self.current_git_status(&first_folder, chat.ssh_host.as_deref())
                .cloned()
        } else {
            None
        };
        let export_chat_id = id.clone();
        let explorer_folder = first_folder.clone();
        let terminal_folder = first_folder.clone();
        let editor_folder = first_folder.clone();
        let terminal_cmd = self.workspace.settings.terminal_command.clone();
        let editor_cmd = self.workspace.settings.editor_command.clone();
        let diff_folder = first_folder.clone();
        let diff_host = chat.ssh_host.clone();
        let mut header_actions = div().flex().items_center().gap_1().flex_shrink_0();
        if is_local {
            header_actions = header_actions
                .child(
                    Button::new("open-explorer")
                        .icon(IconName::FolderOpen)
                        .ghost()
                        .small()
                        .tooltip("Открыть папку в Проводнике")
                        .on_click(move |_, _, _| {
                            workspace_tools::open_in_explorer(&explorer_folder);
                        }),
                )
                .child(
                    Button::new("open-terminal")
                        .label(">_")
                        .ghost()
                        .small()
                        .tooltip("Открыть терминал в папке проекта")
                        .on_click(move |_, _, _| {
                            workspace_tools::open_in_terminal(&terminal_folder, &terminal_cmd);
                        }),
                )
                .child(
                    Button::new("open-code")
                        .label("IDE")
                        .ghost()
                        .small()
                        .tooltip("Открыть проект в редакторе")
                        .on_click(move |_, _, _| {
                            workspace_tools::open_in_editor(&editor_folder, &editor_cmd);
                        }),
                );
        }
        header_actions = header_actions
            .child(
                Button::new("find-in-chat")
                    .icon(IconName::Search)
                    .ghost()
                    .small()
                    .tooltip("Найти в чате (Ctrl+F)")
                    .on_click(cx.listener(|this, _, window, cx| {
                        if this.find_open {
                            this.close_find(window, cx);
                        } else {
                            this.open_find(window, cx);
                        }
                    })),
            )
            .child(
                Button::new("export-chat-md")
                    .label(".md")
                    .ghost()
                    .small()
                    .tooltip("Экспорт чата в Markdown")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.export_chat(&export_chat_id, cx);
                    })),
            )
            .child(
                Button::new("header-new-chat")
                    .label("+ Новый чат")
                    .ghost()
                    .small()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.new_chat(&new_project, window, cx)
                    })),
            );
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
                                .flex()
                                .items_center()
                                .gap_2()
                                .min_w_0()
                                .child(
                                    div()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_size(px(17.))
                                        .text_ellipsis()
                                        .child(chat.title.clone()),
                                )
                                .when_some(git_status, |row, git| {
                                    let label = if git.dirty_count > 0 {
                                        format!("⎇ {} • {}", git.branch, git.dirty_count)
                                    } else {
                                        format!("⎇ {}", git.branch)
                                    };
                                    let f = diff_folder.clone();
                                    let h = diff_host.clone();
                                    row.child(
                                        Button::new("open-git-diff")
                                            .label(label)
                                            .ghost()
                                            .small()
                                            .text_color(rgb(if git.dirty_count > 0 {
                                                colors.warning
                                            } else {
                                                colors.muted
                                            }))
                                            .tooltip("Открыть Git Diff")
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.open_git_diff(f.clone(), h.clone(), cx);
                                            })),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(colors.muted))
                                .text_ellipsis()
                                .child(format!(
                                    "{project_name}  /  {environment}  /  {folders_label}"
                                )),
                        )
                        .when(chat.folders.len() > 1, |col| {
                            col.child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(colors.muted))
                                    .text_ellipsis()
                                    .child(format!(
                                        "Папки: {}",
                                        all_folders_tooltip.replace('\n', ", ")
                                    )),
                            )
                        }),
                )
                .child(header_actions),
        );
        let messages: Vec<_> = self
            .workspace
            .messages
            .iter()
            .filter(|m| m.chat_id == id)
            .cloned()
            .collect();
        let display_items = group_chat_messages(&messages);
        let expanded_groups = self.expanded_tool_groups.clone();
        let expanded_items = self.expanded_tool_items.clone();
        let copied_id = self
            .copied_message
            .as_ref()
            .filter(|(_, at)| at.elapsed() < Duration::from_secs(2))
            .map(|(id, _)| id.clone());
        let find_query = if self.find_open {
            self.find_input.read(cx).value().trim().to_lowercase()
        } else {
            String::new()
        };
        let find_matches: Vec<usize> = if find_query.is_empty() {
            Vec::new()
        } else {
            display_items
                .iter()
                .enumerate()
                .filter_map(|(idx, item)| match item {
                    ChatDisplayItem::Message(m) if m.text.to_lowercase().contains(&find_query) => {
                        Some(idx)
                    }
                    ChatDisplayItem::ToolGroup { tools, .. }
                        if tools
                            .iter()
                            .any(|t| t.text.to_lowercase().contains(&find_query)) =>
                    {
                        Some(idx)
                    }
                    _ => None,
                })
                .collect()
        };
        let active_find_index = if find_matches.is_empty() {
            None
        } else {
            let pos = self.find_cursor % find_matches.len();
            Some(find_matches[pos])
        };
        if self.find_open {
            let match_count = find_matches.len();
            let status_label = if find_query.is_empty() {
                "Введите текст".to_owned()
            } else if match_count == 0 {
                "Нет совпадений".to_owned()
            } else {
                format!("{} / {match_count}", (self.find_cursor % match_count) + 1)
            };
            pane = pane.child(
                div()
                    .px_6()
                    .py_2()
                    .bg(rgb(colors.panel))
                    .border_b_1()
                    .border_color(rgb(colors.border))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Icon::new(IconName::Search)
                            .size(px(14.))
                            .text_color(rgb(colors.muted)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .max_w(px(420.))
                            .child(Input::new(&self.find_input)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(colors.muted))
                            .child(status_label),
                    )
                    .child(
                        Button::new("find-prev")
                            .label("↑")
                            .ghost()
                            .small()
                            .disabled(match_count == 0)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if match_count > 0 {
                                    this.find_cursor =
                                        (this.find_cursor + match_count - 1) % match_count;
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        Button::new("find-next")
                            .label("↓")
                            .ghost()
                            .small()
                            .disabled(match_count == 0)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if match_count > 0 {
                                    this.find_cursor = (this.find_cursor + 1) % match_count;
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        Button::new("close-find")
                            .label("×")
                            .ghost()
                            .small()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.close_find(window, cx);
                            })),
                    ),
            );
        }
        let scale = self.workspace.settings.clamped_font_scale();
        let owner = cx.entity().downgrade();
        let chat_id_for_msgs = id.clone();
        if display_items.is_empty() {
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
                        let Some(item) = display_items.get(index) else {
                            return div().into_any_element();
                        };
                        match item {
                            ChatDisplayItem::ToolGroup { id: group_id, tools } => {
                                let expanded = expanded_groups.contains(group_id);
                                let active = tools.iter().any(|t| {
                                    matches!(t.status.as_str(), "pending" | "in_progress" | "streaming")
                                });
                                let failed = tools.iter().any(|t| {
                                    matches!(t.status.as_str(), "error" | "failed")
                                });
                                let last_summary = tools
                                    .last()
                                    .map(|t| split_tool_message(&t.text).0)
                                    .unwrap_or_else(|| "Действие агента".into());
                                let header_label = if tools.len() == 1 {
                                    last_summary
                                } else {
                                    format!("{} действий агента · {}", tools.len(), last_summary)
                                };
                                let status_label = if active {
                                    "выполняется…"
                                } else if failed {
                                    "с ошибкой"
                                } else {
                                    "готово"
                                };
                                let toggle_id = group_id.clone();
                                let toggle_owner = owner.clone();
                                let mut card = div()
                                    .w_full()
                                    .max_w(px(900.))
                                    .rounded_xl()
                                    .border_1()
                                    .border_color(rgb(colors.border))
                                    .bg(rgb(colors.panel))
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
                                                    if !this.expanded_tool_groups.remove(&toggle_id) {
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
                                                    .size(px(7.))
                                                    .rounded_full()
                                                    .flex_shrink_0()
                                                    .bg(rgb(if failed {
                                                        colors.error_text
                                                    } else if active {
                                                        colors.warning
                                                    } else {
                                                        colors.muted
                                                    })),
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
                                                    .text_color(rgb(if failed {
                                                        colors.error_text
                                                    } else if active {
                                                        colors.warning
                                                    } else {
                                                        colors.muted
                                                    }))
                                                    .child(status_label),
                                            ),
                                    );
                                if expanded {
                                    let mut body = div()
                                        .px_4()
                                        .pb_3()
                                        .pt_1()
                                        .border_t_1()
                                        .border_color(rgb(colors.border))
                                        .flex()
                                        .flex_col()
                                        .gap_2();
                                    for tool in tools {
                                        let (summary, detail) = split_tool_message(&tool.text);
                                        let tool_expanded = expanded_items.contains(&tool.id);
                                        let tool_id = tool.id.clone();
                                        let item_owner = owner.clone();
                                        let ts = format_timestamp(tool.created_at);
                                        let status_text = match tool.status.as_str() {
                                            "pending" | "in_progress" => "выполняется",
                                            "error" | "failed" => "ошибка",
                                            "interrupted" => "остановлено",
                                            _ => "готово",
                                        };
                                        let mut row = div()
                                            .p_2()
                                            .rounded_lg()
                                            .bg(rgb(colors.card))
                                            .flex()
                                            .flex_col()
                                            .gap_1()
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .justify_between()
                                                    .gap_2()
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .min_w_0()
                                                            .text_sm()
                                                            .text_ellipsis()
                                                            .child(summary),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .gap_2()
                                                            .child(
                                                                div()
                                                                    .text_xs()
                                                                    .text_color(rgb(colors.muted))
                                                                    .child(format!("{status_text} · {ts}")),
                                                            )
                                                            .when(detail.is_some(), |s| {
                                                                s.child(
                                                                    Button::new(SharedString::from(
                                                                        format!("tool-detail-{}", tool.id),
                                                                    ))
                                                                    .label(if tool_expanded {
                                                                        "Скрыть"
                                                                    } else {
                                                                        "Детали"
                                                                    })
                                                                    .ghost()
                                                                    .small()
                                                                    .on_click(move |_, _, cx| {
                                                                        let _ = item_owner.update(cx, |this, cx| {
                                                                            if !this.expanded_tool_items.remove(&tool_id) {
                                                                                this.expanded_tool_items.insert(tool_id.clone());
                                                                            }
                                                                            this.scroller.update(cx, |s, cx| s.remeasure(cx));
                                                                            cx.notify();
                                                                        });
                                                                    }),
                                                                )
                                                            }),
                                                    ),
                                            );
                                        if tool_expanded && let Some(detail) = detail {
                                            row = row.child(
                                                div()
                                                    .pt_1()
                                                    .text_xs()
                                                    .child(TextView::markdown(
                                                        SharedString::from(format!("tool-body-{}", tool.id)),
                                                        detail,
                                                    )),
                                            );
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
                                let title = if user { "Вы" } else { "Antigravity" };
                                let status = match message.status.as_str() {
                                    "pending" => " · ожидание",
                                    "streaming" => " · отвечает",
                                    "error" | "failed" => " · ошибка",
                                    "interrupted" => " · остановлено",
                                    _ => "",
                                };
                                let ts = format_timestamp(message.created_at);
                                let text = if message.text.is_empty() {
                                    "Подключаемся к агенту…".to_owned()
                                } else {
                                    message.text.clone()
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
                                if !busy {
                                    let fork_owner = action_owner.clone();
                                    let fork_chat = action_chat_id.clone();
                                    let fork_id = action_msg_id.clone();
                                    actions = actions.child(
                                        Button::new(SharedString::from(format!(
                                            "fork-{}",
                                            message.id
                                        )))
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
                                                    this.edit_and_resend(&edit_chat, &edit_id, &edit_text, window, cx);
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
                                                    this.retry_from_message(&retry_chat, &retry_id, window, cx);
                                                });
                                            }),
                                    );
                                }
                                actions = actions.child(
                                    Button::new(SharedString::from(format!("copy-{}", message.id)))
                                        .label(if is_copied { "Скопировано ✓" } else { "Копировать" })
                                        .ghost()
                                        .small()
                                        .on_click(move |_, _, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                                            let _ = copy_owner.update(cx, |this, cx| {
                                                this.copied_message = Some((copy_msg_id.clone(), Instant::now()));
                                                cx.notify();
                                            });
                                        }),
                                );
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
                                                            .when(!ts.is_empty(), |s| {
                                                                s.child(
                                                                    div()
                                                                        .text_xs()
                                                                        .text_color(rgb(colors.muted))
                                                                        .child(ts),
                                                                )
                                                            }),
                                                    )
                                                    .child(actions),
                                            )
                                            .child(
                                                div().text_size(px(16. * scale)).line_height(relative(1.55)).child(
                                                    TextView::markdown(
                                                        SharedString::from(format!("body-{}", message.id)),
                                                        text,
                                                    ),
                                                ),
                                            ),
                                    )
                                    .into_any_element()
                            }
                        }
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
            let preview = format_permission_input(&permission.title, &permission.raw_input);
            let show_raw = self.expanded_permissions.contains(&permission.id);
            let raw_toggle_id = permission.id.clone();
            let detail_json = serde_json::json!({
                "title": permission.title,
                "rawInput": permission.raw_input,
            });
            let mut card = div()
                .mx_6()
                .my_2()
                .p_4()
                .rounded_lg()
                .border_1()
                .border_color(rgb(colors.warning))
                .bg(rgb(colors.panel))
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    Icon::new(IconName::ShieldCheck)
                                        .size(px(16.))
                                        .text_color(rgb(colors.warning)),
                                )
                                .child(div().font_weight(FontWeight::MEDIUM).child(format!(
                                    "Агент запрашивает разрешение: {}",
                                    permission.title
                                ))),
                        )
                        .child(
                            Button::new(SharedString::from(format!(
                                "permission-raw-{}",
                                permission.id
                            )))
                            .label(if show_raw {
                                "Скрыть JSON"
                            } else {
                                "JSON"
                            })
                            .ghost()
                            .small()
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    if !this.expanded_permissions.remove(&raw_toggle_id) {
                                        this.expanded_permissions.insert(raw_toggle_id.clone());
                                    }
                                    cx.notify();
                                },
                            )),
                        ),
                );
            if let Some(headline) = &preview.headline {
                let prefix = match preview.kind {
                    PermissionKind::Command => "$ ",
                    PermissionKind::FileEdit => "Файл: ",
                    PermissionKind::Generic => "",
                };
                card = card.child(
                    div()
                        .px_3()
                        .py_2()
                        .rounded_md()
                        .bg(rgb(colors.card))
                        .border_1()
                        .border_color(rgb(colors.border))
                        .text_sm()
                        .child(format!("{prefix}{headline}")),
                );
            }
            if let Some(subtitle) = &preview.subtitle
                && !subtitle.is_empty()
                && subtitle != &permission.title
            {
                card = card.child(
                    div()
                        .text_xs()
                        .text_color(rgb(colors.muted))
                        .child(subtitle.clone()),
                );
            }
            if !preview.details.is_empty() && !show_raw {
                let mut rows = div().flex().flex_col().gap_1();
                for (k, v) in preview.details.iter().take(4) {
                    rows = rows.child(
                        div()
                            .text_xs()
                            .flex()
                            .gap_2()
                            .child(
                                div()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(colors.muted))
                                    .child(format!("{k}:")),
                            )
                            .child(div().flex_1().min_w_0().child(v.clone())),
                    );
                }
                card = card.child(rows);
            }
            if show_raw {
                card = card.child(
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
                );
            }
            pane = pane.child(card.child(buttons));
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
        let attach_id = id.clone();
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
        let mention_candidates: Vec<(usize, String)> = if slash_candidates.is_empty()
            && let Some((at_pos, query)) = quasar::format::extract_at_mention(&composer_text)
        {
            let cache_key = format!(
                "{}|{}",
                chat.ssh_host.as_deref().unwrap_or("local"),
                chat.folders.join("|")
            );
            let q_lower = query.to_lowercase();
            self.file_index_cache
                .get(&cache_key)
                .map(|files| {
                    files
                        .iter()
                        .filter(|f| q_lower.is_empty() || f.to_lowercase().contains(&q_lower))
                        .take(6)
                        .map(|f| (at_pos, f.clone()))
                        .collect()
                })
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let mut footer = footer;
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
                        .child(div().text_xs().text_color(rgb(colors.muted)).child("Tab")),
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
            for (idx, (at_pos, file)) in mention_candidates.into_iter().enumerate() {
                let text_before = composer_text[..at_pos].to_owned();
                let insert_file = file.clone();
                let target_chat = id.clone();
                popup = popup.child(
                    Button::new(SharedString::from(format!("mention-{idx}")))
                        .label(format!("@{file}"))
                        .ghost()
                        .small()
                        .selected(idx == sel)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            let updated = format!("{text_before}@{insert_file} ");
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
                                                .tooltip("Прикрепить файл из проекта (или введите @файл)")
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
                    .child("Enter — отправить · /шаблон · @файл (Tab) · Ctrl+K — команды · Ctrl+Tab — недавний чат")
                    .when(self.workspace.sidebar_hidden, |row| {
                        row.child(version_badge("chat-version-badge", colors))
                    }),
            );
        pane.child(footer).into_any_element()
    }

    pub(super) fn try_composer_popup_key(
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
                "tab" => {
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
            let cache_key = format!(
                "{}|{}",
                chat.ssh_host.as_deref().unwrap_or("local"),
                chat.folders.join("|")
            );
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
                "tab" => {
                    let file = &matches[self.mention_selected % matches.len()];
                    let updated = format!("{}@{file} ", &composer_text[..at_pos]);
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

    pub(super) fn render_split_pane(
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
        let waiting_perm = live.is_some_and(|a| !a.permissions.is_empty());
        let messages: Vec<_> = self
            .workspace
            .messages
            .iter()
            .filter(|m| m.chat_id == split_id)
            .cloned()
            .collect();
        let display_items = group_chat_messages(&messages);
        let scale = self.workspace.settings.clamped_font_scale();
        let focus_id = split_id.clone();

        let mut list = div()
            .id("split-messages")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_4()
            .flex()
            .flex_col()
            .gap_3();
        if display_items.is_empty() {
            list = list.child(
                div()
                    .text_sm()
                    .text_color(rgb(colors.muted))
                    .child("В этом чате пока нет сообщений."),
            );
        } else {
            for item in display_items {
                match item {
                    ChatDisplayItem::ToolGroup { tools, .. } => {
                        let last = tools
                            .last()
                            .map(|t| split_tool_message(&t.text).0)
                            .unwrap_or_else(|| "Действие агента".into());
                        list = list.child(
                            div()
                                .px_3()
                                .py_2()
                                .rounded_lg()
                                .bg(rgb(colors.panel))
                                .border_1()
                                .border_color(rgb(colors.border))
                                .text_xs()
                                .text_color(rgb(colors.muted))
                                .child(format!("⚙ {} действий · {last}", tools.len())),
                        );
                    }
                    ChatDisplayItem::Message(msg) => {
                        let user = msg.role == "user";
                        list = list.child(
                            div()
                                .p_3()
                                .rounded_xl()
                                .when(user, |s| s.bg(rgb(colors.card)))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(rgb(if user {
                                            colors.muted
                                        } else {
                                            colors.accent
                                        }))
                                        .mb_1()
                                        .child(if user { "Вы" } else { "Antigravity" }),
                                )
                                .child(
                                    div()
                                        .text_size(px(14. * scale))
                                        .line_height(relative(1.5))
                                        .child(TextView::markdown(
                                            SharedString::from(format!("split-body-{}", msg.id)),
                                            msg.text,
                                        )),
                                ),
                        );
                    }
                }
            }
        }

        div()
            .w(px(460.))
            .h_full()
            .flex_shrink_0()
            .border_l_1()
            .border_color(rgb(colors.border))
            .bg(rgb(colors.bg))
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(48.))
                    .px_4()
                    .border_b_1()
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
                            .items_center()
                            .gap_2()
                            .when(waiting_perm, |s| {
                                s.child(div().text_xs().text_color(rgb(colors.warning)).child("⚠"))
                            })
                            .when(!waiting_perm && busy, |s| {
                                s.child(div().size(px(7.)).rounded_full().bg(rgb(colors.accent)))
                            })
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
                                            .text_ellipsis()
                                            .child(chat.title),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(colors.muted))
                                            .text_ellipsis()
                                            .child(project_name),
                                    ),
                            ),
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
            .into_any_element()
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
