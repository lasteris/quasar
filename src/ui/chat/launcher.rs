use super::ChatHeaderMeta;
use crate::ui::*;
use quasar::format::{format_duration_short, format_timestamp};
use quasar::model::Chat;

fn prompt_chip_palette(accent: bool, colors: Palette) -> (u32, u32, u32) {
    if accent {
        (colors.amber_bg, colors.warning, colors.warning)
    } else {
        (colors.card, colors.border, colors.text)
    }
}

impl Shell {
    fn ambient_glow(&self, colors: Palette) -> AnyElement {
        let dark = colors.bg < 0x808080;
        let glow_top = if dark {
            Hsla {
                a: 0.14,
                ..rgb(colors.brand).into()
            }
        } else {
            Hsla {
                a: 0.08,
                ..rgb(colors.brand).into()
            }
        };
        let glow_end = Hsla {
            a: 0.0,
            ..rgb(colors.bg).into()
        };
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(280.))
            .bg(linear_gradient(
                180.,
                linear_color_stop(glow_top, 0.0),
                linear_color_stop(glow_end, 1.0),
            ))
            .into_any_element()
    }

    fn fill_composer_prompt(
        &mut self,
        chat_id: &str,
        prompt: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.composer_popup_open = true;
        self.composer.update(cx, |state, cx| {
            state.set_value(prompt.clone(), window, cx);
            state.focus(window, cx);
        });
        if let Some(chat) = self.workspace.chats.iter_mut().find(|c| c.id == chat_id) {
            chat.draft = prompt;
        }
        self.dirty = true;
        cx.notify();
    }

    pub(super) fn render_start_canvas(
        &mut self,
        chat: &Chat,
        meta: &ChatHeaderMeta,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let project_name = meta.project_name.as_str();
        let first_folder = meta.first_folder.as_str();
        let is_local = meta.is_local;
        let git_status = meta.git_status.clone();
        let chat_id = chat.id.clone();
        let diff_folder = first_folder.to_owned();
        let diff_host = chat.ssh_host.clone();
        let terminal_folder = first_folder.to_owned();
        let editor_folder = first_folder.to_owned();
        let terminal_cmd = self.workspace.settings.terminal_command.clone();
        let editor_cmd = self.workspace.settings.editor_command.clone();

        // Build real git-driven contextual quick prompt chips (max 4, high signal)
        let mut chips: Vec<(String, String, bool)> = Vec::new();
        let git_ctx = if !first_folder.is_empty() {
            self.current_git_context(first_folder, chat.ssh_host.as_deref())
        } else {
            None
        };
        if let Some(git) = &git_status
            && git.dirty_count > 0
        {
            chips.push((
                format!("Разобрать git-изменения ({})", git.dirty_count),
                "Посмотри текущие незакоммиченные изменения (git status и git diff), кратко объясни суть и предложи улучшения или риски.".to_owned(),
                true,
            ));
        }
        if let Some(ctx) = git_ctx {
            for dirty in ctx.dirty_files.iter().take(2) {
                if chips.len() >= 4 {
                    break;
                }
                let file_name = std::path::Path::new(dirty)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| dirty.clone());
                chips.push((
                    format!("Правки: {file_name}"),
                    format!(
                        "Разбери изменения в @{dirty} — что поменялось и нет ли рисков или багов."
                    ),
                    false,
                ));
            }
            if chips.len() < 4
                && let Some(commit) = &ctx.last_commit
            {
                let short: String = commit.chars().take(34).collect();
                let ellipsis = if commit.chars().count() > 34 {
                    "…"
                } else {
                    ""
                };
                chips.push((
                    format!("Коммит: {short}{ellipsis}"),
                    format!("Посмотри последний коммит («{commit}») и кратко оцени качество изменений, потенциальные проблемы и тесты."),
                    false,
                ));
            }
        }
        for tpl in self.workspace.all_templates().into_iter().take(2) {
            if chips.len() >= 4 {
                break;
            }
            chips.push((format!("/{} · {}", tpl.slash, tpl.title), tpl.body, false));
        }
        let defaults = [
            (
                "Объясни структуру",
                "Изучи структуру проекта и кратко объясни основные модули, точки входа и как всё связано.".to_owned(),
            ),
            (
                "Проверь на баги",
                "Проведи беглый аудит ключевых файлов проекта и укажи потенциальные баги, утечки или хрупкие места.".to_owned(),
            ),
            (
                "Составь план",
                "Помоги составить пошаговый план доработки. Сначала задай уточняющие вопросы, если нужно.".to_owned(),
            ),
        ];
        for (label, prompt) in defaults {
            if chips.len() >= 4 {
                break;
            }
            chips.push((label.to_owned(), prompt, false));
        }

        let mut chips_row = div()
            .w_full()
            .max_w(px(700.))
            .flex()
            .flex_wrap()
            .items_center()
            .justify_center()
            .gap_2();
        for (idx, (label, prompt, is_accent)) in chips.into_iter().enumerate() {
            let (bg, border, fg) = prompt_chip_palette(is_accent, colors);
            let target_id = chat_id.clone();
            chips_row = chips_row.child(
                div()
                    .id(SharedString::from(format!("launcher-chip-{idx}")))
                    .px_3()
                    .py_1p5()
                    .rounded_full()
                    .bg(rgb(bg))
                    .border_1()
                    .border_color(rgb(border))
                    .cursor_pointer()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(fg))
                    .hover(|s| s.border_color(rgb(colors.brand)).bg(rgb(colors.brand_soft)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.fill_composer_prompt(&target_id, prompt.clone(), window, cx);
                    }))
                    .child(label),
            );
        }

        // Recent chats in the same project (excluding current empty chat)
        let mut recent_in_project: Vec<Chat> = self
            .workspace
            .chats
            .iter()
            .filter(|c| c.project_id == chat.project_id && c.id != chat.id && !c.archived)
            .cloned()
            .collect();
        recent_in_project.sort_by_key(|c| std::cmp::Reverse(c.activity_at()));
        recent_in_project.truncate(3);

        // Other chats across workspace that need attention or are live
        let mut live_others: Vec<(Chat, bool, bool, bool)> = Vec::new();
        for other in &self.workspace.chats {
            if other.id == chat.id {
                continue;
            }
            if let Some(a) = self.agents.get(&other.id) {
                let perm = !a.permissions.is_empty();
                if perm || a.busy || a.unread {
                    live_others.push((other.clone(), perm, a.busy, a.unread));
                }
            }
        }
        live_others.sort_by_key(|(_, perm, busy, unread)| (!*perm, !*busy, !*unread));
        live_others.truncate(3);

        let has_git_card = git_status.is_some();
        let has_recent_card = !recent_in_project.is_empty();

        let mut context_grid = div().w_full().max_w(px(700.)).flex().flex_wrap().gap_3();

        if let Some(git) = git_status {
            let sync_text = match (git.ahead, git.behind) {
                (0, 0) => "синхронизировано".to_owned(),
                (a, 0) => format!("↑{a} впереди"),
                (0, b) => format!("↓{b} позади"),
                (a, b) => format!("↑{a} ↓{b}"),
            };
            let state_text = if git.dirty_count > 0 {
                format!("{} незакоммич.", git.dirty_count)
            } else {
                "чистое дерево".to_owned()
            };
            let git_card = div()
                .flex_1()
                .min_w(px(280.))
                .p_3p5()
                .rounded_xl()
                .bg(rgb(colors.card))
                .border_1()
                .border_color(rgb(colors.border_subtle))
                .flex()
                .flex_col()
                .gap_2p5()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(colors.muted))
                                .child("РЕПОЗИТОРИЙ"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(if git.dirty_count > 0 {
                                    colors.warning
                                } else {
                                    colors.green
                                }))
                                .child(state_text),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(colors.text))
                                .text_ellipsis()
                                .child(format!("⎇ {}", git.branch)),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(colors.muted))
                                .child(sync_text),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .child(
                            Button::new("ctx-open-diff")
                                .label("Открыть Diff")
                                .ghost()
                                .small()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.open_git_diff(diff_folder.clone(), diff_host.clone(), cx);
                                })),
                        )
                        .when(is_local, |row| {
                            row.child(
                                Button::new("ctx-open-term")
                                    .label(">_")
                                    .ghost()
                                    .small()
                                    .tooltip("Открыть терминал в проекте")
                                    .on_click(move |_, _, _| {
                                        workspace_tools::open_in_terminal(
                                            &terminal_folder,
                                            &terminal_cmd,
                                        );
                                    }),
                            )
                            .child(
                                Button::new("ctx-open-ide")
                                    .label("IDE")
                                    .ghost()
                                    .small()
                                    .tooltip("Открыть в редакторе")
                                    .on_click(move |_, _, _| {
                                        workspace_tools::open_in_editor(
                                            &editor_folder,
                                            &editor_cmd,
                                        );
                                    }),
                            )
                        }),
                );
            context_grid = context_grid.child(git_card);
        }

        if has_recent_card {
            let mut items = div().flex().flex_col().gap_1();
            for recent in recent_in_project {
                let target_id = recent.id.clone();
                let ts = recent.activity_at();
                let when = if ts > 0 {
                    format_timestamp(ts)
                } else {
                    String::new()
                };
                items = items.child(
                    div()
                        .id(SharedString::from(format!("launcher-recent-{}", recent.id)))
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .hover(|s| s.bg(rgb(colors.selected)))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.select_chat(&target_id, window, cx);
                        }))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(colors.text))
                                .text_ellipsis()
                                .child(recent.title),
                        )
                        .when(!when.is_empty(), |row| {
                            row.child(
                                div()
                                    .flex_shrink_0()
                                    .text_xs()
                                    .text_color(rgb(colors.muted))
                                    .child(when),
                            )
                        }),
                );
            }
            let recent_card = div()
                .flex_1()
                .min_w(px(280.))
                .p_3p5()
                .rounded_xl()
                .bg(rgb(colors.card))
                .border_1()
                .border_color(rgb(colors.border_subtle))
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(colors.muted))
                        .child("ПРОДОЛЖИТЬ В ПРОЕКТЕ"),
                )
                .child(items);
            context_grid = context_grid.child(recent_card);
        }

        let live_strip = if !live_others.is_empty() {
            let mut row = div()
                .w_full()
                .max_w(px(700.))
                .flex()
                .flex_wrap()
                .items_center()
                .justify_center()
                .gap_2();
            for (other, perm, busy, _unread) in live_others {
                let target_id = other.id.clone();
                let dot = if perm {
                    colors.warning
                } else if busy {
                    colors.brand
                } else {
                    colors.green
                };
                let status = if perm {
                    "ждёт"
                } else if busy {
                    "в работе"
                } else {
                    "готов ответ"
                };
                row = row.child(
                    div()
                        .id(SharedString::from(format!("launcher-live-{}", other.id)))
                        .px_2p5()
                        .py_1()
                        .rounded_full()
                        .bg(rgb(colors.card))
                        .border_1()
                        .border_color(rgb(colors.border_subtle))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .hover(|s| s.border_color(rgb(dot)))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.select_chat(&target_id, window, cx);
                        }))
                        .child(div().size(px(6.)).rounded_full().bg(rgb(dot)))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(colors.text))
                                .max_w(px(180.))
                                .text_ellipsis()
                                .child(other.title),
                        )
                        .child(div().text_xs().text_color(rgb(colors.muted)).child(status)),
                );
            }
            Some(row)
        } else {
            None
        };

        let subtitle = if !project_name.is_empty() && !first_folder.is_empty() {
            format!("Проект «{project_name}» · нажмите Ctrl+L или выберите быстрый старт")
        } else if !project_name.is_empty() {
            format!("«{project_name}» · нажмите Ctrl+L, чтобы открыть окно ввода")
        } else {
            "Нажмите Ctrl+L, чтобы открыть окно ввода".to_owned()
        };

        div()
            .id("start-canvas")
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(self.ambient_glow(colors))
            .child(
                div()
                    .relative()
                    .w_full()
                    .min_h_full()
                    .px_6()
                    .py_10()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_5()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap_2()
                            .child(img("quasar.png").size(px(38.)))
                            .child(
                                div()
                                    .text_size(px(26.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(colors.text))
                                    .child("Новая сессия"),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(colors.muted))
                                    .child(subtitle),
                            ),
                    )
                    .child(
                        Button::new("canvas-open-composer")
                            .label("Написать задачу · Ctrl+L")
                            .primary()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_composer_popup(window, cx);
                            })),
                    )
                    .child(chips_row)
                    .when(has_git_card || has_recent_card, |col| {
                        col.child(context_grid)
                    })
                    .when_some(live_strip, |col, strip| col.child(strip)),
            )
            .into_any_element()
    }

    pub(super) fn render_workspace_overview(
        &mut self,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let project_count = self.workspace.projects.len();
        let active_count = self
            .workspace
            .chats
            .iter()
            .filter(|c| self.agents.get(&c.id).is_some_and(|a| a.busy))
            .count();
        let attention_count = self
            .workspace
            .chats
            .iter()
            .filter(|c| {
                self.agents
                    .get(&c.id)
                    .is_some_and(|a| !a.permissions.is_empty() || a.unread)
            })
            .count();
        let dirty_repos = self
            .git_status_cache
            .values()
            .filter_map(|(_, st)| st.as_ref())
            .filter(|st| st.dirty_count > 0)
            .count();

        let first_busy_chat = self
            .workspace
            .chats
            .iter()
            .find(|c| self.agents.get(&c.id).is_some_and(|a| a.busy))
            .map(|c| c.id.clone());
        let first_dirty_repo: Option<(String, Option<String>)> = self
            .git_status_cache
            .iter()
            .find(|(_, (_, st))| st.as_ref().is_some_and(|s| s.dirty_count > 0))
            .and_then(|(key, _)| {
                let (host_part, folder) = key.split_once('|')?;
                let ssh_host = (host_part != "local").then(|| host_part.to_owned());
                Some((folder.to_owned(), ssh_host))
            });
        let dirty_tooltip = match &first_dirty_repo {
            Some((folder, _)) => {
                let name = std::path::Path::new(folder)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| folder.clone());
                format!("Открыть Git Diff: {name}")
            }
            None => "Нет репозиториев с изменениями".to_owned(),
        };

        let make_metric_card = |id: &'static str,
                                label: &'static str,
                                value: usize,
                                color: u32,
                                clickable: bool,
                                tooltip_text: String| {
            div()
                .id(id)
                .flex_1()
                .min_w(px(130.))
                .p_3p5()
                .rounded_xl()
                .bg(rgb(colors.card))
                .border_1()
                .border_color(rgb(colors.border_subtle))
                .when(clickable, |s| {
                    s.cursor_pointer()
                        .hover(|h| h.border_color(rgb(colors.brand)).bg(rgb(colors.elevated)))
                })
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(tooltip_text.clone())
                        .build(window, cx)
                })
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_size(px(22.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(color))
                        .child(value.to_string()),
                )
                .child(div().text_xs().text_color(rgb(colors.muted)).child(label))
        };

        let mut recent: Vec<Chat> = self
            .workspace
            .chats
            .iter()
            .filter(|c| !c.archived)
            .cloned()
            .collect();
        recent.sort_by(|a, b| {
            let a_live = self
                .agents
                .get(&a.id)
                .is_some_and(|s| !s.permissions.is_empty() || s.busy || s.unread);
            let b_live = self
                .agents
                .get(&b.id)
                .is_some_and(|s| !s.permissions.is_empty() || s.busy || s.unread);
            b_live
                .cmp(&a_live)
                .then_with(|| b.pinned.cmp(&a.pinned))
                .then_with(|| b.activity_at().cmp(&a.activity_at()))
        });
        recent.truncate(6);

        let mut cards = div().w_full().max_w(px(760.)).flex().flex_wrap().gap_3();
        for chat in recent {
            let target_id = chat.id.clone();
            let proj = self
                .workspace
                .projects
                .iter()
                .find(|p| p.id == chat.project_id)
                .map(|p| p.name.clone())
                .unwrap_or_default();
            let live = self.agents.get(&chat.id);
            let perm = live.is_some_and(|a| !a.permissions.is_empty());
            let busy = live.is_some_and(|a| a.busy);
            let unread = live.is_some_and(|a| a.unread);
            let dot_color = if perm {
                colors.warning
            } else if busy {
                colors.brand
            } else if unread {
                colors.green
            } else {
                colors.border
            };
            let ts = chat.activity_at();
            let when = if ts > 0 {
                format_timestamp(ts)
            } else {
                String::new()
            };
            cards = cards.child(
                div()
                    .id(SharedString::from(format!("overview-chat-{}", chat.id)))
                    .w(px(244.))
                    .flex_grow(1.0)
                    .p_3p5()
                    .rounded_xl()
                    .bg(rgb(colors.card))
                    .border_1()
                    .border_color(rgb(if perm || busy {
                        dot_color
                    } else {
                        colors.border_subtle
                    }))
                    .cursor_pointer()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .hover(|s| s.border_color(rgb(colors.brand)).bg(rgb(colors.elevated)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.select_chat(&target_id, window, cx);
                    }))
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
                                    .gap_1p5()
                                    .min_w_0()
                                    .child(div().size(px(6.)).rounded_full().bg(rgb(dot_color)))
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(colors.muted))
                                            .text_ellipsis()
                                            .child(proj),
                                    ),
                            )
                            .when(!when.is_empty(), |row| {
                                row.child(
                                    div()
                                        .flex_shrink_0()
                                        .text_xs()
                                        .text_color(rgb(colors.muted))
                                        .child(when),
                                )
                            }),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(colors.text))
                            .text_ellipsis()
                            .child(chat.title),
                    ),
            );
        }

        let pending_perms: Vec<(String, String, String, String)> = self
            .workspace
            .chats
            .iter()
            .filter_map(|c| {
                let perm = self.agents.get(&c.id)?.permissions.first()?;
                let proj = self
                    .workspace
                    .projects
                    .iter()
                    .find(|p| p.id == c.project_id)
                    .map(|p| p.name.clone())
                    .unwrap_or_default();
                Some((c.id.clone(), c.title.clone(), proj, perm.title.clone()))
            })
            .collect();

        let has_projects = project_count > 0;
        div()
            .id("workspace-overview")
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(self.ambient_glow(colors))
            .child(
                div()
                    .relative()
                    .w_full()
                    .min_h_full()
                    .px_6()
                    .py_10()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_6()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap_2()
                            .child(img("quasar.png").size(px(42.)))
                            .child(
                                div()
                                    .text_size(px(26.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(colors.text))
                                    .child(if has_projects {
                                        "Командный центр Quasar"
                                    } else {
                                        "Добро пожаловать в Quasar"
                                    }),
                            )
                            .child(div().text_sm().text_color(rgb(colors.muted)).child(
                                "Проекты, ветки и живые сессии агентов в одном пространстве.",
                            )),
                    )
                    .when(!pending_perms.is_empty(), |col| {
                        let mut perm_box = div()
                            .w_full()
                            .max_w(px(760.))
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(colors.warning))
                                    .child("ТРЕБУЮТ ПОДТВЕРЖДЕНИЯ"),
                            );
                        for (idx, (chat_id, chat_title, proj, perm_title)) in
                            pending_perms.into_iter().enumerate()
                        {
                            let open_id = chat_id.clone();
                            let allow_id = chat_id.clone();
                            let deny_id = chat_id.clone();
                            perm_box = perm_box.child(
                                div()
                                    .p_3()
                                    .rounded_xl()
                                    .bg(rgb(colors.amber_bg))
                                    .border_1()
                                    .border_color(rgb(colors.warning))
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .justify_between()
                                    .gap_3()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w(px(220.))
                                            .flex()
                                            .flex_col()
                                            .gap_0p5()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(rgb(colors.text))
                                                    .text_ellipsis()
                                                    .child(perm_title),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(colors.muted))
                                                    .text_ellipsis()
                                                    .child(if proj.is_empty() {
                                                        chat_title
                                                    } else {
                                                        format!("{proj} · {chat_title}")
                                                    }),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_1p5()
                                            .child(
                                                Button::new(SharedString::from(format!(
                                                    "ov-perm-open-{idx}"
                                                )))
                                                .label("Открыть")
                                                .ghost()
                                                .small()
                                                .on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        this.select_chat(&open_id, window, cx);
                                                    },
                                                )),
                                            )
                                            .child(
                                                Button::new(SharedString::from(format!(
                                                    "ov-perm-deny-{idx}"
                                                )))
                                                .label("Отклонить")
                                                .ghost()
                                                .small()
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.answer_chat_permission(
                                                        &deny_id, false, cx,
                                                    );
                                                })),
                                            )
                                            .child(
                                                Button::new(SharedString::from(format!(
                                                    "ov-perm-allow-{idx}"
                                                )))
                                                .label("Разрешить")
                                                .primary()
                                                .small()
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.answer_chat_permission(
                                                        &allow_id, true, cx,
                                                    );
                                                })),
                                            ),
                                    ),
                            );
                        }
                        col.child(perm_box)
                    })
                    .child(
                        div()
                            .w_full()
                            .max_w(px(760.))
                            .flex()
                            .flex_wrap()
                            .gap_3()
                            .child(
                                make_metric_card(
                                    "overview-metric-projects",
                                    "Проекты",
                                    project_count,
                                    colors.text,
                                    self.loaded,
                                    "Открыть проекты и чаты (Ctrl+P)".into(),
                                )
                                .on_click(cx.listener(
                                    |this, _, window, cx| {
                                        if this.loaded {
                                            this.open_projects_popup(window, cx);
                                        }
                                    },
                                )),
                            )
                            .child({
                                let busy_target = first_busy_chat.clone();
                                let tip = if busy_target.is_some() {
                                    "Перейти к работающему агенту".into()
                                } else {
                                    "Сейчас нет активных агентов".into()
                                };
                                make_metric_card(
                                    "overview-metric-busy",
                                    "Агенты в работе",
                                    active_count,
                                    if active_count > 0 {
                                        colors.brand
                                    } else {
                                        colors.muted
                                    },
                                    busy_target.is_some(),
                                    tip,
                                )
                                .on_click(cx.listener(
                                    move |this, _, window, cx| {
                                        if let Some(target) = busy_target.as_deref() {
                                            this.select_chat(target, window, cx);
                                        }
                                    },
                                ))
                            })
                            .child({
                                let has_att = attention_count > 0;
                                let tip = if has_att {
                                    "Перейти к чату, требующему внимания (Alt+A)".into()
                                } else {
                                    "Нет чатов, ожидающих внимания".into()
                                };
                                make_metric_card(
                                    "overview-metric-attention",
                                    "Ждут внимания",
                                    attention_count,
                                    if has_att {
                                        colors.warning
                                    } else {
                                        colors.muted
                                    },
                                    has_att,
                                    tip,
                                )
                                .on_click(cx.listener(
                                    move |this, _, window, cx| {
                                        if has_att {
                                            this.jump_to_attention_chat(window, cx);
                                        }
                                    },
                                ))
                            })
                            .child({
                                let dirty_target = first_dirty_repo.clone();
                                make_metric_card(
                                    "overview-metric-dirty",
                                    "Грязных веток",
                                    dirty_repos,
                                    if dirty_repos > 0 {
                                        colors.warning
                                    } else {
                                        colors.green
                                    },
                                    dirty_target.is_some(),
                                    dirty_tooltip.clone(),
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        if let Some((folder, host)) = dirty_target.clone() {
                                            this.open_git_diff(folder, host, cx);
                                        }
                                    },
                                ))
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Button::new("overview-new-chat")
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
                            )
                            .child(
                                Button::new("overview-open-palette")
                                    .label("Палитра команд · Ctrl+K")
                                    .ghost()
                                    .disabled(!self.loaded)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_palette(window, cx);
                                    })),
                            ),
                    )
                    .when(!self.workspace.chats.is_empty(), |col| {
                        col.child(
                            div()
                                .w_full()
                                .max_w(px(760.))
                                .flex()
                                .flex_col()
                                .gap_2p5()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(colors.muted))
                                        .child("НЕДАВНИЕ СЕССИИ"),
                                )
                                .child(cards),
                        )
                    }),
            )
            .into_any_element()
    }

    pub(in crate::ui) fn render_live_dock(
        &self,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        struct DockItem {
            chat_id: String,
            project: String,
            title: String,
            phase: String,
            elapsed: String,
            steps: usize,
            queued: usize,
            waiting_perm: bool,
            busy: bool,
            thinking: bool,
        }

        let selected = self.workspace.selected_chat.as_deref();
        let mut items: Vec<DockItem> = self
            .workspace
            .chats
            .iter()
            .filter_map(|chat| {
                if Some(chat.id.as_str()) == selected {
                    return None;
                }
                let live = self.agents.get(&chat.id)?;
                let waiting_perm = !live.permissions.is_empty();
                let busy = live.busy;
                let unread = live.unread;
                if !waiting_perm && !busy && !unread {
                    return None;
                }
                let project = self
                    .workspace
                    .projects
                    .iter()
                    .find(|p| p.id == chat.project_id)
                    .map(|p| p.name.clone())
                    .unwrap_or_default();
                let phase = if let Some(perm) = live.permissions.first() {
                    perm.title.clone()
                } else if busy {
                    if !live.phase.is_empty() {
                        live.phase.clone()
                    } else if live.thinking_active {
                        "Размышляет…".into()
                    } else {
                        "Выполняется…".into()
                    }
                } else {
                    "Ответ готов — нажмите, чтобы открыть".into()
                };
                let elapsed = if busy {
                    live.turn_started_at
                        .map(|t| format_duration_short(t.elapsed()))
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                Some(DockItem {
                    chat_id: chat.id.clone(),
                    project,
                    title: chat.title.clone(),
                    phase,
                    elapsed,
                    steps: live.tools.len(),
                    queued: live.queued_prompts.len(),
                    waiting_perm,
                    busy,
                    thinking: live.thinking_active,
                })
            })
            .collect();

        if items.is_empty() {
            return None;
        }
        items.sort_by_key(|it| (!it.waiting_perm, !it.busy));
        let overflow = items.len().saturating_sub(4);
        items.truncate(4);
        let spinner = super::SPINNER_FRAMES[self.live_tick_frame % super::SPINNER_FRAMES.len()];

        let mut stack = div()
            .id("floating-live-dock")
            .occlude()
            .absolute()
            .bottom(px(62.))
            .right(px(20.))
            .w(px(344.))
            .max_w(px(360.))
            .flex()
            .flex_col()
            .gap_2()
            .on_scroll(|_, _, cx| cx.stop_propagation());

        if overflow > 0 {
            stack = stack.child(
                div().flex().justify_end().child(
                    div()
                        .id("live-dock-overflow")
                        .px_2p5()
                        .py_1()
                        .rounded_full()
                        .bg(rgb(colors.elevated))
                        .border_1()
                        .border_color(rgb(colors.border))
                        .shadow_lg()
                        .cursor_pointer()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(colors.muted))
                        .hover(|s| {
                            s.border_color(rgb(colors.brand))
                                .text_color(rgb(colors.text))
                        })
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_projects_popup(window, cx);
                        }))
                        .child(format!("+{overflow} ещё · Ctrl+P")),
                ),
            );
        }

        for (idx, item) in items.into_iter().enumerate() {
            let accent = if item.waiting_perm {
                colors.warning
            } else if item.busy && item.thinking {
                colors.purple
            } else if item.busy {
                colors.brand
            } else {
                colors.green
            };
            let bg_top = if item.waiting_perm {
                colors.amber_bg
            } else {
                colors.elevated
            };
            let open_id = item.chat_id.clone();
            let allow_id = item.chat_id.clone();
            let deny_id = item.chat_id.clone();
            let stop_id = item.chat_id.clone();
            let dismiss_id = item.chat_id.clone();

            let mut meta_parts = Vec::new();
            if !item.elapsed.is_empty() {
                meta_parts.push(item.elapsed);
            }
            if item.steps > 0 && item.busy {
                meta_parts.push(format!("{} ш.", item.steps));
            }
            if item.queued > 0 {
                meta_parts.push(format!("+{}", item.queued));
            }
            let meta_label = meta_parts.join(" · ");

            stack = stack.child(
                div()
                    .id(SharedString::from(format!("live-dock-card-{idx}")))
                    .occlude()
                    .px_3()
                    .py_2p5()
                    .rounded_xl()
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(rgb(bg_top), 0.0),
                        linear_color_stop(rgb(colors.card), 1.0),
                    ))
                    .border_1()
                    .border_color(rgb(if item.waiting_perm {
                        colors.warning
                    } else {
                        colors.border
                    }))
                    .shadow_lg()
                    .cursor_pointer()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .hover(|s| s.border_color(rgb(accent)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.select_chat(&open_id, window, cx);
                    }))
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
                                    .flex()
                                    .items_center()
                                    .gap_1p5()
                                    .child(if item.waiting_perm {
                                        div()
                                            .flex_shrink_0()
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(rgb(colors.warning))
                                            .child("⚠")
                                    } else if item.busy {
                                        div()
                                            .flex_shrink_0()
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(rgb(accent))
                                            .child(spinner)
                                    } else {
                                        div()
                                            .flex_shrink_0()
                                            .size(px(7.))
                                            .rounded_full()
                                            .bg(rgb(accent))
                                    })
                                    .when(!item.project.is_empty(), |row| {
                                        row.child(
                                            div()
                                                .flex_shrink_0()
                                                .text_xs()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(rgb(colors.muted))
                                                .child(item.project),
                                        )
                                        .child(
                                            div()
                                                .flex_shrink_0()
                                                .text_xs()
                                                .text_color(rgb(colors.muted))
                                                .child("·"),
                                        )
                                    })
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(rgb(colors.text))
                                            .text_ellipsis()
                                            .child(item.title),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .when(!meta_label.is_empty(), |row| {
                                        row.child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(rgb(accent))
                                                .child(meta_label),
                                        )
                                    })
                                    .when(item.waiting_perm, |row| {
                                        row.child(
                                            div()
                                                .id(SharedString::from(format!("dock-allow-{idx}")))
                                                .w(px(22.))
                                                .h(px(22.))
                                                .rounded_md()
                                                .bg(rgb(colors.green_bg))
                                                .border_1()
                                                .border_color(rgb(colors.green))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(rgb(colors.green))
                                                .cursor_pointer()
                                                .tooltip(|window, cx| {
                                                    gpui_kit::component::tooltip::Tooltip::new(
                                                        "Разрешить",
                                                    )
                                                    .build(window, cx)
                                                })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    this.answer_chat_permission(
                                                        &allow_id, true, cx,
                                                    );
                                                }))
                                                .child("✓"),
                                        )
                                        .child(
                                            div()
                                                .id(SharedString::from(format!("dock-deny-{idx}")))
                                                .w(px(22.))
                                                .h(px(22.))
                                                .rounded_md()
                                                .bg(rgb(colors.error_bg))
                                                .border_1()
                                                .border_color(rgb(colors.error_text))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(rgb(colors.error_text))
                                                .cursor_pointer()
                                                .tooltip(|window, cx| {
                                                    gpui_kit::component::tooltip::Tooltip::new(
                                                        "Отклонить",
                                                    )
                                                    .build(window, cx)
                                                })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    this.answer_chat_permission(
                                                        &deny_id, false, cx,
                                                    );
                                                }))
                                                .child("×"),
                                        )
                                    })
                                    .when(!item.waiting_perm && item.busy, |row| {
                                        row.child(
                                            div()
                                                .id(SharedString::from(format!("dock-stop-{idx}")))
                                                .w(px(20.))
                                                .h(px(20.))
                                                .rounded_md()
                                                .bg(rgb(colors.panel))
                                                .border_1()
                                                .border_color(rgb(colors.border))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_xs()
                                                .text_color(rgb(colors.muted))
                                                .hover(|s| {
                                                    s.border_color(rgb(colors.error_text))
                                                        .text_color(rgb(colors.error_text))
                                                })
                                                .cursor_pointer()
                                                .tooltip(|window, cx| {
                                                    gpui_kit::component::tooltip::Tooltip::new(
                                                        "Остановить агента",
                                                    )
                                                    .build(window, cx)
                                                })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    this.stop(&stop_id, cx);
                                                }))
                                                .child("■"),
                                        )
                                    })
                                    .when(!item.waiting_perm && !item.busy, |row| {
                                        row.child(
                                            div()
                                                .id(SharedString::from(format!(
                                                    "dock-dismiss-{idx}"
                                                )))
                                                .w(px(20.))
                                                .h(px(20.))
                                                .rounded_md()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_xs()
                                                .text_color(rgb(colors.muted))
                                                .hover(|s| {
                                                    s.bg(rgb(colors.selected))
                                                        .text_color(rgb(colors.text))
                                                })
                                                .cursor_pointer()
                                                .tooltip(|window, cx| {
                                                    gpui_kit::component::tooltip::Tooltip::new(
                                                        "Скрыть уведомление",
                                                    )
                                                    .build(window, cx)
                                                })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    if let Some(live) =
                                                        this.agents.get_mut(&dismiss_id)
                                                    {
                                                        live.unread = false;
                                                    }
                                                    cx.notify();
                                                }))
                                                .child("×"),
                                        )
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(if item.waiting_perm {
                                colors.text
                            } else {
                                colors.muted
                            }))
                            .text_ellipsis()
                            .child(item.phase),
                    ),
            );
        }

        Some(stack.into_any_element())
    }
}
