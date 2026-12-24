mod composer;
mod launcher;
mod messages;
mod permissions;
mod split_pane;

pub(in crate::ui) use composer::config_label;

use super::*;
use gpui_kit::assets::IconName;
use quasar::format::{ToolCategory, format_duration_short};

pub(super) const SPINNER_FRAMES: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

pub(super) struct ChatHeaderMeta {
    pub project_name: String,
    pub first_folder: String,
    pub is_local: bool,
    pub git_status: Option<GitStatus>,
}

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

        let show_agy_pill = chat.as_ref().is_some_and(|c| c.ssh_host.is_some());
        let (agy_label, agy_tooltip, copy_path) = if let Some(chat) = &chat {
            let known_path = self
                .agents
                .get(&chat.id)
                .and_then(|a| a.executable_path.clone());
            if let Some(host) = &chat.ssh_host {
                let path_str = known_path.as_deref().unwrap_or("определяем путь agy…");
                (
                    "SSH".to_owned(),
                    format!("SSH · {host}\nagy: {path_str} (нажмите, чтобы скопировать)"),
                    known_path,
                )
            } else {
                let path = known_path.unwrap_or_else(|| self.local_agy.to_string_lossy().into());
                (
                    "agy".to_owned(),
                    format!("{path}\nНажмите, чтобы скопировать путь"),
                    Some(path),
                )
            }
        } else {
            let path = self.local_agy.to_string_lossy().to_string();
            (
                "agy".to_owned(),
                format!("{path}\nНажмите, чтобы скопировать путь"),
                Some(path),
            )
        };

        let spinner = SPINNER_FRAMES[self.live_tick_frame % SPINNER_FRAMES.len()];

        let display_items = if chat.is_some() {
            Some(self.selected_display_items())
        } else {
            None
        };
        let has_messages = display_items
            .as_ref()
            .is_some_and(|items| !items.is_empty());

        let (header_left, chat_meta): (AnyElement, Option<ChatHeaderMeta>) =
            if let Some(chat_ref) = &chat {
                let id = chat_ref.id.clone();
                let project_name = self
                    .workspace
                    .projects
                    .iter()
                    .find(|p| p.id == chat_ref.project_id)
                    .map(|p| p.name.clone())
                    .unwrap_or_default();
                let environment = chat_ref
                    .ssh_host
                    .as_ref()
                    .map(|h| format!("SSH · {h}"))
                    .unwrap_or_else(|| "Этот компьютер".into());
                let busy = self.agents.get(&id).is_some_and(|a| a.busy);
                let waiting_perm = self
                    .agents
                    .get(&id)
                    .is_some_and(|a| !a.permissions.is_empty());
                let first_folder = chat_ref.folders.first().cloned().unwrap_or_default();
                let is_local = chat_ref.ssh_host.is_none() && !first_folder.is_empty();
                let git_status = if !first_folder.is_empty() {
                    self.current_git_status(&first_folder, chat_ref.ssh_host.as_deref())
                        .cloned()
                } else {
                    None
                };
                let all_folders_tooltip = if chat_ref.folders.is_empty() {
                    format!("{project_name} · {environment}")
                } else {
                    format!(
                        "{project_name} · {environment}\n{}",
                        chat_ref.folders.join("\n")
                    )
                };
                let diff_folder = first_folder.clone();
                let diff_host = chat_ref.ssh_host.clone();

                let left = div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_2()
                    .when(busy || waiting_perm, |row| {
                        row.child(
                            div()
                                .flex_shrink_0()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(if waiting_perm {
                                    colors.warning
                                } else {
                                    colors.brand
                                }))
                                .child(if waiting_perm { "⚠" } else { spinner }),
                        )
                    })
                    .child({
                        let rename_id = id.clone();
                        div()
                            .id("header-chat-title")
                            .min_w_0()
                            .px_1p5()
                            .py_0p5()
                            .rounded_md()
                            .cursor_pointer()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(colors.text))
                            .text_ellipsis()
                            .hover(|s| s.bg(rgb(colors.card)))
                            .tooltip(|window, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(
                                    "Нажмите, чтобы переименовать чат",
                                )
                                .build(window, cx)
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.edit(EditKind::Chat(rename_id.clone()), window, cx);
                            }))
                            .child(chat_ref.title.clone())
                    })
                    .when(!project_name.is_empty(), |row| {
                        let tip = format!("{all_folders_tooltip}\nНажмите, чтобы открыть проекты");
                        row.child(
                            div()
                                .id("header-project-pill")
                                .flex_shrink_0()
                                .px_2()
                                .py(px(2.))
                                .rounded_md()
                                .bg(rgb(colors.card))
                                .border_1()
                                .border_color(rgb(colors.border_subtle))
                                .cursor_pointer()
                                .text_xs()
                                .text_color(rgb(colors.muted))
                                .hover(|s| {
                                    s.border_color(rgb(colors.brand))
                                        .text_color(rgb(colors.text))
                                })
                                .tooltip(move |window, cx| {
                                    gpui_kit::component::tooltip::Tooltip::new(tip.clone())
                                        .build(window, cx)
                                })
                                .on_click(cx.listener(|this, _, window, cx| {
                                    if this.loaded {
                                        this.open_projects_popup(window, cx);
                                    }
                                }))
                                .child(project_name.clone()),
                        )
                    })
                    .when_some(git_status.clone(), |row, git| {
                        let dirty = git.dirty_count > 0;
                        let label = if dirty {
                            format!("⎇ {} • {}", git.branch, git.dirty_count)
                        } else {
                            format!("⎇ {}", git.branch)
                        };
                        let git_tip = format!(
                            "Ветка: {} · изменений: {} · ↑{} ↓{}\nНажмите, чтобы открыть Git Diff",
                            git.branch, git.dirty_count, git.ahead, git.behind
                        );
                        let f = diff_folder.clone();
                        let h = diff_host.clone();
                        row.child(
                            div()
                                .id("open-git-diff")
                                .flex_shrink_0()
                                .px_2()
                                .py(px(2.))
                                .rounded_full()
                                .bg(rgb(if dirty { colors.amber_bg } else { colors.card }))
                                .border_1()
                                .border_color(rgb(if dirty {
                                    colors.warning
                                } else {
                                    colors.border_subtle
                                }))
                                .cursor_pointer()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(if dirty { colors.warning } else { colors.muted }))
                                .hover(|s| s.border_color(rgb(colors.brand)))
                                .tooltip(move |window, cx| {
                                    gpui_kit::component::tooltip::Tooltip::new(git_tip.clone())
                                        .build(window, cx)
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.open_git_diff(f.clone(), h.clone(), cx);
                                }))
                                .child(label),
                        )
                    })
                    .into_any_element();

                (
                    left,
                    Some(ChatHeaderMeta {
                        project_name,
                        first_folder,
                        is_local,
                        git_status,
                    }),
                )
            } else {
                let left = div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(colors.text))
                            .child("Обзор пространства"),
                    )
                    .into_any_element();
                (left, None)
            };

        let ctx_chat = chat.clone();
        let ctx_owner = cx.entity().downgrade();
        let ctx_term_cmd = self.workspace.settings.terminal_command.clone();
        let ctx_editor_cmd = self.workspace.settings.editor_command.clone();
        let wrap_pane = move |pane: Stateful<Div>| -> AnyElement {
            let Some(ctx_chat) = ctx_chat else {
                return pane.into_any_element();
            };
            pane.context_menu(move |mut menu, _, _| {
                let folder = ctx_chat.folders.first().cloned().unwrap_or_default();
                let is_local = ctx_chat.ssh_host.is_none() && !folder.is_empty();
                let has_folder = !folder.is_empty();
                if is_local {
                    let f1 = folder.clone();
                    let f2 = folder.clone();
                    let f3 = folder.clone();
                    let tc = ctx_term_cmd.clone();
                    let ec = ctx_editor_cmd.clone();
                    let o_fv = ctx_owner.clone();
                    menu = menu
                        .item(
                            PopupMenuItem::new("Открыть файл… (Ctrl+O)")
                                .icon(IconName::Search)
                                .on_click(move |_, window, cx| {
                                    let _ = o_fv.update(cx, |this, cx| {
                                        this.open_file_picker(window, cx);
                                    });
                                }),
                        )
                        .item(
                            PopupMenuItem::new("Открыть папку проекта в Проводнике")
                                .icon(IconName::FolderOpen)
                                .on_click(move |_, _, _| {
                                    workspace_tools::open_in_explorer(&f1);
                                }),
                        )
                        .item(
                            PopupMenuItem::new("Открыть терминал в проекте")
                                .icon(IconName::Server)
                                .on_click(move |_, _, _| {
                                    workspace_tools::open_in_terminal(&f2, &tc);
                                }),
                        )
                        .item(
                            PopupMenuItem::new("Открыть проект в редакторе (IDE)")
                                .icon(IconName::Monitor)
                                .on_click(move |_, _, _| {
                                    workspace_tools::open_in_editor(&f3, &ec);
                                }),
                        );
                }
                if has_folder {
                    if is_local {
                        menu = menu.separator();
                    }
                    let o = ctx_owner.clone();
                    let f = folder;
                    let h = ctx_chat.ssh_host.clone();
                    menu = menu.item(
                        PopupMenuItem::new("Открыть Git Diff")
                            .icon(IconName::Layers)
                            .on_click(move |_, _, cx| {
                                let _ = o.update(cx, |this, cx| {
                                    this.open_git_diff(f.clone(), h.clone(), cx);
                                });
                            }),
                    );
                }
                if has_messages {
                    if is_local || has_folder {
                        menu = menu.separator();
                    }
                    let o_find = ctx_owner.clone();
                    let o_exp = ctx_owner.clone();
                    let o_col = ctx_owner.clone();
                    let o_exp_all = ctx_owner.clone();
                    let exp_id = ctx_chat.id.clone();
                    let col_id = ctx_chat.id.clone();
                    let exp_all_id = ctx_chat.id.clone();
                    menu = menu
                        .item(
                            PopupMenuItem::new("Найти в чате (Ctrl+F)")
                                .icon(IconName::Search)
                                .on_click(move |_, window, cx| {
                                    let _ = o_find.update(cx, |this, cx| {
                                        if this.find_open {
                                            this.close_find(window, cx);
                                        } else {
                                            this.open_find(window, cx);
                                        }
                                    });
                                }),
                        )
                        .item(PopupMenuItem::new("Свернуть старые ответы").on_click(
                            move |_, _, cx| {
                                let _ = o_col.update(cx, |this, cx| {
                                    this.collapse_old_turns(&col_id, cx);
                                });
                            },
                        ))
                        .item(PopupMenuItem::new("Развернуть все ответы").on_click(
                            move |_, _, cx| {
                                let _ = o_exp_all.update(cx, |this, cx| {
                                    this.expand_all_turns(&exp_all_id, cx);
                                });
                            },
                        ))
                        .item(
                            PopupMenuItem::new("Экспорт в Markdown…")
                                .icon(IconName::Copy)
                                .on_click(move |_, _, cx| {
                                    let _ = o_exp.update(cx, |this, cx| {
                                        this.export_chat(&exp_id, cx);
                                    });
                                }),
                        );
                }
                menu
            })
            .into_any_element()
        };

        let zen = self.zen_mode;
        let mut pane = div()
            .id("chat-pane")
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .when(zen, |pane| {
                pane.child(
                    div()
                        .id("exit-zen-pill")
                        .absolute()
                        .top(px(14.))
                        .right(px(18.))
                        .px_2p5()
                        .py_1()
                        .rounded_full()
                        .bg(rgb(colors.card))
                        .border_1()
                        .border_color(rgb(colors.border_subtle))
                        .opacity(0.65)
                        .cursor_pointer()
                        .text_xs()
                        .text_color(rgb(colors.muted))
                        .hover(|s| {
                            s.opacity(1.0)
                                .border_color(rgb(colors.brand))
                                .text_color(rgb(colors.text))
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.zen_mode = false;
                            cx.notify();
                        }))
                        .child("Zen · F11"),
                )
            })
            .when(!zen, |pane| {
                pane.child(
                    div()
                        .h(px(50.))
                        .flex_shrink_0()
                        .px_4()
                        .bg(rgb(colors.panel))
                        .border_b_1()
                        .border_color(rgb(colors.border_subtle))
                        .flex()
                        .items_center()
                        .gap_2p5()
                        .child(
                            div()
                                .id("open-projects-popup")
                                .h(px(28.))
                                .px_2()
                                .flex_shrink_0()
                                .rounded_lg()
                                .bg(rgb(if self.projects_popup_open {
                                    colors.brand_soft
                                } else {
                                    colors.card
                                }))
                                .border_1()
                                .border_color(rgb(if self.projects_popup_open {
                                    colors.brand
                                } else {
                                    colors.border_subtle
                                }))
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .gap_2()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(colors.text))
                                .hover(|s| {
                                    s.border_color(rgb(colors.brand)).bg(rgb(colors.brand_soft))
                                })
                                .tooltip(|window, cx| {
                                    gpui_kit::component::tooltip::Tooltip::new(
                                        "Открыть проекты и чаты (Ctrl+P / Ctrl+B)",
                                    )
                                    .build(window, cx)
                                })
                                .on_click(cx.listener(|this, _, window, cx| {
                                    if this.loaded {
                                        this.open_projects_popup(window, cx);
                                    }
                                }))
                                .child(img("quasar.png").size(px(18.)))
                                .child("Проекты")
                                .child(
                                    div()
                                        .px_1p5()
                                        .py(px(1.))
                                        .rounded_sm()
                                        .bg(rgb(colors.panel))
                                        .border_1()
                                        .border_color(rgb(colors.border_subtle))
                                        .text_xs()
                                        .font_weight(FontWeight::NORMAL)
                                        .text_color(rgb(colors.muted))
                                        .child("Ctrl+P"),
                                ),
                        )
                        .child(
                            div()
                                .w(px(1.))
                                .h(px(16.))
                                .flex_shrink_0()
                                .bg(rgb(colors.border)),
                        )
                        .child(header_left)
                        .child(
                            div()
                                .id("open-command-palette")
                                .h(px(26.))
                                .px_2()
                                .flex_shrink_0()
                                .rounded_md()
                                .bg(rgb(colors.card))
                                .border_1()
                                .border_color(rgb(colors.border_subtle))
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(colors.muted))
                                .hover(|s| {
                                    s.border_color(rgb(colors.brand))
                                        .text_color(rgb(colors.text))
                                })
                                .tooltip(|window, cx| {
                                    gpui_kit::component::tooltip::Tooltip::new(
                                        "Палитра команд (Ctrl+K)",
                                    )
                                    .build(window, cx)
                                })
                                .on_click(cx.listener(|this, _, window, cx| {
                                    if this.loaded {
                                        this.open_palette(window, cx);
                                    }
                                }))
                                .child("Ctrl+K"),
                        )
                        .child(
                            div()
                                .w(px(1.))
                                .h(px(16.))
                                .flex_shrink_0()
                                .bg(rgb(colors.border)),
                        )
                        .when(show_agy_pill, |row| {
                            row.child(
                                div()
                                    .id("copy-agy-path")
                                    .h(px(26.))
                                    .px_2()
                                    .flex_shrink_0()
                                    .rounded_full()
                                    .bg(rgb(colors.card))
                                    .border_1()
                                    .border_color(rgb(colors.border_subtle))
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .gap_1p5()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(colors.muted))
                                    .hover(|s| {
                                        s.border_color(rgb(colors.brand))
                                            .text_color(rgb(colors.text))
                                    })
                                    .tooltip(move |window, cx| {
                                        gpui_kit::component::tooltip::Tooltip::new(
                                            agy_tooltip.clone(),
                                        )
                                        .build(window, cx)
                                    })
                                    .on_click(move |_, _, cx| {
                                        if let Some(path) = &copy_path {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                path.clone(),
                                            ));
                                        }
                                    })
                                    .child(div().size(px(5.)).rounded_full().bg(rgb(colors.brand)))
                                    .child(agy_label),
                            )
                        })
                        .child(self.quota_indicator(chat.as_ref(), colors, cx))
                        .child(
                            Button::new("open-context-metrics")
                                .icon(IconName::Layers)
                                .ghost()
                                .small()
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
                                .small()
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
                                .small()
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
                )
            });

        let (Some(chat), Some(display_items), Some(meta)) = (chat, display_items, chat_meta) else {
            return pane
                .child(self.render_workspace_overview(colors, cx))
                .into_any_element();
        };

        // Empty chat: clean context canvas + subtle bottom config/trigger bar.
        // The Composer itself floats as a true modal popup overlay (like Ctrl+K) and closes completely on submit.
        if display_items.is_empty() {
            return wrap_pane(
                pane.child(self.render_start_canvas(&chat, &meta, colors, cx))
                    .when(!zen, |p| {
                        p.child(self.render_chat_bottom_bar(&chat, false, colors, cx))
                    }),
            );
        }

        let first_folder = meta.first_folder;
        let is_local = meta.is_local;

        let id = chat.id.clone();
        let busy = self.agents.get(&id).is_some_and(|a| a.busy);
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
        let find_overlay: Option<AnyElement> = if self.find_open {
            let match_count = find_matches.len();
            let status_label = if find_query.is_empty() {
                "Поиск…".to_owned()
            } else if match_count == 0 {
                "0".to_owned()
            } else {
                format!("{} / {match_count}", (self.find_cursor % match_count) + 1)
            };
            Some(
                div()
                    .id("floating-find-bar")
                    .occlude()
                    .absolute()
                    .top(px(12.))
                    .right(px(28.))
                    .w(px(360.))
                    .max_w_full()
                    .px_3()
                    .py_1p5()
                    .rounded_xl()
                    .bg(rgb(colors.elevated))
                    .border_1()
                    .border_color(rgb(colors.border))
                    .shadow_xl()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Icon::new(IconName::Search)
                            .size(px(13.))
                            .text_color(rgb(colors.brand)),
                    )
                    .child(div().flex_1().min_w_0().child(Input::new(&self.find_input)))
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(rgb(if !find_query.is_empty() && match_count == 0 {
                                colors.error_text
                            } else {
                                colors.muted
                            }))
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
                    )
                    .with_animation(
                        "find-enter",
                        Animation::new(Duration::from_millis(120)).with_easing(ease_out_quint()),
                        |el, delta| el.opacity(0.4 + 0.6 * delta),
                    )
                    .into_any_element(),
            )
        } else {
            None
        };

        let permission_cards = self.render_permissions(&id, colors, cx);
        let has_permissions = !permission_cards.is_empty();
        let busy_pill: Option<AnyElement> = if !zen && busy && !has_permissions {
            let live_ref = self.agents.get(&id);
            let live_strip_phase = live_ref
                .map(|a| a.phase.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("Работает…")
                .to_owned();
            let live_strip_elapsed = live_ref
                .and_then(|a| a.turn_started_at)
                .map(|t| format_duration_short(t.elapsed()))
                .unwrap_or_default();
            let live_strip_steps = live_ref.map(|a| a.tools.len()).unwrap_or(0);
            let live_strip_model = live_ref
                .and_then(|a| {
                    a.config.iter().find(|c| c.id == "model").and_then(|c| {
                        c.options
                            .iter()
                            .find(|o| o.value == c.current_value)
                            .map(|o| config_label("model", o))
                    })
                })
                .unwrap_or_default();
            let strip_thinking = live_ref.is_some_and(|a| a.thinking_active);
            let strip_color = if strip_thinking {
                colors.purple
            } else {
                colors.brand
            };
            let mut telemetry = Vec::new();
            if !live_strip_elapsed.is_empty() {
                telemetry.push(live_strip_elapsed);
            }
            if live_strip_steps > 0 {
                telemetry.push(format!("{live_strip_steps} ш."));
            }
            if !live_strip_model.is_empty() {
                telemetry.push(live_strip_model);
            }
            let telemetry_text = telemetry.join(" · ");
            let pill_stop_id = id.clone();
            Some(
                div()
                    .absolute()
                    .bottom(px(14.))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .px_6()
                    .child(
                        div()
                            .id("floating-busy-pill")
                            .occlude()
                            .max_w(px(620.))
                            .px_3p5()
                            .py_1p5()
                            .rounded_full()
                            .bg(rgb(colors.elevated))
                            .border_1()
                            .border_color(rgb(strip_color))
                            .shadow_xl()
                            .flex()
                            .items_center()
                            .gap_2p5()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(strip_color))
                                    .child(spinner),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(colors.text))
                                    .text_ellipsis()
                                    .child(live_strip_phase),
                            )
                            .when(!telemetry_text.is_empty(), |row| {
                                row.child(
                                    div()
                                        .flex_shrink_0()
                                        .text_xs()
                                        .text_color(rgb(strip_color))
                                        .child(telemetry_text),
                                )
                            })
                            .child(
                                div()
                                    .id("busy-pill-stop")
                                    .flex_shrink_0()
                                    .px_1p5()
                                    .py(px(1.))
                                    .rounded_full()
                                    .bg(rgb(colors.card))
                                    .border_1()
                                    .border_color(rgb(colors.border_subtle))
                                    .cursor_pointer()
                                    .text_xs()
                                    .text_color(rgb(colors.muted))
                                    .hover(|s| {
                                        s.border_color(rgb(colors.error_text))
                                            .text_color(rgb(colors.error_text))
                                    })
                                    .tooltip(|window, cx| {
                                        gpui_kit::component::tooltip::Tooltip::new(
                                            "Остановить агента (Esc)",
                                        )
                                        .build(window, cx)
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.stop(&pill_stop_id, cx);
                                    }))
                                    .child("■"),
                            ),
                    )
                    .into_any_element(),
            )
        } else {
            None
        };

        let user_anchors: Vec<(usize, String)> = display_items
            .iter()
            .enumerate()
            .filter_map(|(idx, item)| match item {
                ChatDisplayItem::Message(m) if m.role == "user" => {
                    let preview: String = m
                        .text
                        .lines()
                        .next()
                        .unwrap_or("")
                        .trim()
                        .chars()
                        .take(64)
                        .collect();
                    Some((idx, preview))
                }
                _ => None,
            })
            .collect();

        let messages_el = self.render_messages(
            &id,
            display_items,
            &first_folder,
            is_local,
            &find_query,
            active_find_index,
            spinner,
            colors,
            cx,
        );

        let current_top_item = self.scroller.read(cx).logical_scroll_top().item_ix;
        let active_anchor_idx = user_anchors
            .iter()
            .enumerate()
            .rfind(|(_, (item_idx, _))| *item_idx <= current_top_item)
            .map(|(idx, _)| idx)
            .unwrap_or(0);
        let outline_rail: Option<AnyElement> = if user_anchors.len() >= 2 {
            let mut rail = div()
                .absolute()
                .top(px(24.))
                .bottom(px(24.))
                .right(px(12.))
                .flex()
                .flex_col()
                .items_end()
                .justify_center()
                .gap_1p5();
            for (anchor_idx, (item_idx, preview)) in user_anchors.into_iter().enumerate() {
                let is_active = anchor_idx == active_anchor_idx;
                let tip = if preview.is_empty() {
                    format!("Сообщение #{}", anchor_idx + 1)
                } else {
                    preview
                };
                rail = rail.child(
                    div()
                        .id(SharedString::from(format!("outline-dot-{anchor_idx}")))
                        .w(px(if is_active { 22. } else { 14. }))
                        .h(px(if is_active { 5. } else { 4. }))
                        .rounded_full()
                        .bg(rgb(if is_active {
                            colors.brand
                        } else {
                            colors.border
                        }))
                        .cursor_pointer()
                        .hover(|s| s.w(px(22.)).bg(rgb(colors.brand)))
                        .tooltip(move |window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(tip.clone())
                                .build(window, cx)
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.scroller.update(cx, |s, cx| {
                                s.scroll_to_item(item_idx, cx);
                            });
                            cx.notify();
                        })),
                );
            }
            Some(rail.into_any_element())
        } else {
            None
        };

        let messages_area = div()
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(messages_el)
            .children(outline_rail)
            .children(find_overlay)
            .children(busy_pill)
            .into_any_element();

        pane = pane.child(messages_area);

        if has_permissions {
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

        wrap_pane(pane.when(!zen, |p| {
            p.child(self.render_chat_bottom_bar(&chat, true, colors, cx))
        }))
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
