mod composer;
mod messages;
mod permissions;
mod split_pane;

use super::*;
use gpui_kit::assets::IconName;
use quasar::format::{ToolCategory, format_duration_short};

pub(super) const SPINNER_FRAMES: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

pub(super) fn tool_badge_colors(category: ToolCategory, colors: Palette) -> (u32, u32) {
    match category {
        ToolCategory::Read | ToolCategory::Search => (colors.cyan, colors.cyan_bg),
        ToolCategory::Edit | ToolCategory::Write => (colors.warning, colors.amber_bg),
        ToolCategory::Run => (colors.purple, colors.purple_bg),
        ToolCategory::Subagent => (colors.blue, colors.cyan_bg),
        ToolCategory::Other => (colors.muted, colors.card),
    }
}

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
                    Button::new("open-context-metrics")
                        .icon(IconName::Layers)
                        .ghost()
                        .tooltip("Состояние контекста и памяти (группы / проекты / чаты)")
                        .disabled(!self.loaded)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.context_metrics_open = true;
                            cx.notify();
                        })),
                )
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
            return pane
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap_4()
                        .child(div().text_size(px(40.)).text_color(rgb(colors.accent)).child("✦"))
                        .child(
                            div()
                                .text_size(px(28.))
                                .font_weight(FontWeight::MEDIUM)
                                .child(if has_projects {
                                    "Откройте или создайте чат"
                                } else {
                                    "Место для ваших проектов"
                                }),
                        )
                        .child(
                            div()
                                .max_w(px(460.))
                                .text_center()
                                .text_color(rgb(colors.muted))
                                .child("Папки, задачи и разговоры с агентом — в одном рабочем пространстве."),
                        )
                        .child(
                            Button::new("first-project")
                                .label(if has_projects {
                                    "Новый чат"
                                } else {
                                    "Создать проект"
                                })
                                .primary()
                                .disabled(!self.loaded)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    if let Some(project) =
                                        this.workspace.projects.first().map(|p| p.id.clone())
                                    {
                                        this.new_chat(&project, window, cx);
                                    } else {
                                        this.edit(EditKind::Project(None), window, cx);
                                    }
                                })),
                        ),
                )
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
        let new_project = chat.project_id.clone();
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
                .min_h(px(83.))
                .py_3()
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
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap_2()
                                .min_w_0()
                                .child(
                                    div()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_size(px(17.))
                                        .min_w_0()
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
                                .child(if folders_label.is_empty() {
                                    format!("{project_name}  /  {environment}  /  без папки")
                                } else {
                                    format!("{project_name}  /  {environment}  /  {folders_label}")
                                }),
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

        let display_items = self.selected_display_items();
        let find_query = if self.find_open {
            self.find_input.read(cx).value().trim().to_lowercase()
        } else {
            String::new()
        };
        let find_matches = Self::find_match_indices_in(&display_items, &find_query);
        let active_find_index = if find_matches.is_empty() {
            None
        } else {
            Some(find_matches[self.find_cursor % find_matches.len()])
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
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.step_find_match(false, cx);
                            })),
                    )
                    .child(
                        Button::new("find-next")
                            .label("↓")
                            .ghost()
                            .small()
                            .disabled(match_count == 0)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.step_find_match(true, cx);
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

        let spinner = SPINNER_FRAMES[self.live_tick_frame % SPINNER_FRAMES.len()];
        pane = pane.child(self.render_messages(
            &id,
            display_items,
            &first_folder,
            is_local,
            &find_query,
            active_find_index,
            spinner,
            colors,
            cx,
        ));

        let permission_cards = self.render_permissions(&id, colors, cx);
        if !permission_cards.is_empty() {
            let mut perms = div()
                .id("chat-permissions-scroll")
                .max_h(px(420.))
                .overflow_y_scroll()
                .flex_shrink_0()
                .flex()
                .flex_col();
            for card in permission_cards {
                perms = perms.child(card);
            }
            pane = pane.child(perms);
        }

        if busy {
            let live_strip_phase = self
                .agents
                .get(&id)
                .map(|a| a.phase.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("Работает…")
                .to_owned();
            let live_strip_elapsed = self
                .agents
                .get(&id)
                .and_then(|a| a.turn_started_at)
                .map(|t| format_duration_short(t.elapsed()))
                .unwrap_or_default();
            let strip_thinking = self.agents.get(&id).is_some_and(|a| a.thinking_active);
            let strip_color = if strip_thinking {
                colors.purple
            } else {
                colors.warning
            };
            pane = pane.child(
                div()
                    .mx_6()
                    .mt_1()
                    .px_3()
                    .py_1p5()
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
                            .flex()
                            .items_center()
                            .gap_2()
                            .min_w_0()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(strip_color))
                                    .child(spinner),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(colors.text))
                                    .text_ellipsis()
                                    .child(live_strip_phase),
                            )
                            .when(!live_strip_elapsed.is_empty(), |row| {
                                row.child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(strip_color))
                                        .child(live_strip_elapsed),
                                )
                            }),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(colors.muted))
                            .child("Esc — остановить"),
                    ),
            );
        }

        pane.child(self.render_composer(&chat, colors, cx))
            .into_any_element()
    }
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
