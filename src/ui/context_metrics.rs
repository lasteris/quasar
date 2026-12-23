use crate::ui::*;
use gpui_kit::assets::IconName;
use quasar::model::{Chat, Message, Project};
use std::collections::HashMap;

#[derive(Default, Clone)]
struct ChatMemoryStats {
    messages: usize,
    user_messages: usize,
    assistant_messages: usize,
    tool_calls: usize,
    thinking_blocks: usize,
    chars: usize,
}

impl ChatMemoryStats {
    fn est_tokens(&self) -> usize {
        self.chars.div_ceil(4)
    }

    fn merge(&mut self, other: &Self) {
        self.messages += other.messages;
        self.user_messages += other.user_messages;
        self.assistant_messages += other.assistant_messages;
        self.tool_calls += other.tool_calls;
        self.thinking_blocks += other.thinking_blocks;
        self.chars += other.chars;
    }
}

fn collect_chat_stats(messages: &[Message]) -> HashMap<String, ChatMemoryStats> {
    let mut by_chat: HashMap<String, ChatMemoryStats> = HashMap::new();
    for msg in messages {
        let entry = by_chat.entry(msg.chat_id.clone()).or_default();
        entry.messages += 1;
        entry.chars += msg.text.len();
        match msg.role.as_str() {
            "user" => entry.user_messages += 1,
            "assistant" => entry.assistant_messages += 1,
            "tool" => entry.tool_calls += 1,
            "thinking" => entry.thinking_blocks += 1,
            _ => {}
        }
    }
    by_chat
}

fn format_compact_count(n: usize) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}k", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

fn short_session_id(session_id: &str) -> String {
    let trimmed = session_id.trim();
    if trimmed.chars().count() <= 10 {
        trimmed.to_owned()
    } else {
        let prefix: String = trimmed.chars().take(8).collect();
        format!("{prefix}…")
    }
}

impl Shell {
    pub(super) fn render_context_metrics_dialog(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = palette(cx);
        let stats_by_chat = collect_chat_stats(&self.workspace.messages);

        let total_groups = self.workspace.groups.len();
        let total_projects = self.workspace.projects.len();
        let total_chats = self.workspace.chats.len();
        let archived_chats = self.workspace.chats.iter().filter(|c| c.archived).count();

        let mut live_processes = 0usize;
        let mut busy_chats = 0usize;
        let mut bound_sessions = 0usize;
        let mut handoff_chats = 0usize;
        let mut total_stats = ChatMemoryStats::default();

        for chat in &self.workspace.chats {
            if let Some(live) = self.agents.get(&chat.id) {
                if live.handle.is_some() {
                    live_processes += 1;
                }
                if live.busy {
                    busy_chats += 1;
                }
            }
            if chat.session_id.is_some() {
                bound_sessions += 1;
            }
            if chat
                .context_handoff
                .as_deref()
                .is_some_and(|h| !h.trim().is_empty())
            {
                handoff_chats += 1;
            }
            if let Some(st) = stats_by_chat.get(&chat.id) {
                total_stats.merge(st);
            }
        }

        let header = div()
            .flex()
            .items_center()
            .gap_3()
            .child(
                div()
                    .size(px(40.))
                    .rounded_xl()
                    .bg(rgb(colors.selected))
                    .text_color(rgb(colors.accent))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(Icon::new(IconName::Layers).size(px(20.))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_size(px(19.))
                            .font_weight(FontWeight::MEDIUM)
                            .child("Контекст и память"),
                    )
                    .child(div().text_xs().text_color(rgb(colors.muted)).child(
                        "Локальная БД Quasar (redb) + привязанные сессии agy (--conversation)",
                    )),
            )
            .child(
                Button::new("compact-all-convs")
                    .label(if self.conv_action_rx.is_some() {
                        "Выполняем…"
                    } else {
                        "Сжать все"
                    })
                    .ghost()
                    .small()
                    .tooltip("agy conversations compact --yes (сжать неактивные сессии, сохранив резервные копии)")
                    .disabled(self.conv_action_rx.is_some())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.run_conversation_action(
                            vec![
                                "conversations".into(),
                                "compact".into(),
                                "--yes".into(),
                            ],
                            "Сжатие неактивных сессий",
                            cx,
                        );
                    })),
            )
            .child(
                Button::new("clean-old-convs")
                    .label("Очистить >30д")
                    .ghost()
                    .small()
                    .tooltip("agy conversations clean --older-than 30d --keep-recent 10 --yes")
                    .disabled(self.conv_action_rx.is_some())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.run_conversation_action(
                            vec![
                                "conversations".into(),
                                "clean".into(),
                                "--older-than".into(),
                                "30d".into(),
                                "--keep-recent".into(),
                                "10".into(),
                                "--yes".into(),
                            ],
                            "Очистка старых сессий (>30д)",
                            cx,
                        );
                    })),
            )
            .child(
                Button::new("close-context-metrics-top")
                    .icon(IconName::X)
                    .ghost()
                    .small()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.context_metrics_open = false;
                        cx.notify();
                    })),
            );

        let kpis = div()
            .grid()
            .grid_cols(2)
            .gap_2()
            .child(metric_tile(
                "Структура",
                format!("{total_groups} гр. · {total_projects} пр. · {total_chats} чат."),
                if archived_chats > 0 {
                    format!("в архиве: {archived_chats}")
                } else {
                    "все чаты активны".into()
                },
                colors,
            ))
            .child(metric_tile(
                "Процессы agy",
                format!("{live_processes} активн. · {busy_chats} в работе"),
                "постоянные stream-json процессы".into(),
                colors,
            ))
            .child(metric_tile(
                "Память сессий agy",
                format!("{bound_sessions} с session_id"),
                format!("handoff готов: {handoff_chats}"),
                colors,
            ))
            .child(metric_tile(
                "История в БД",
                format!(
                    "{} сообщ. · ~{} tok",
                    format_compact_count(total_stats.messages),
                    format_compact_count(total_stats.est_tokens())
                ),
                format!(
                    "{} инстр. · {} think",
                    total_stats.tool_calls, total_stats.thinking_blocks
                ),
                colors,
            ));

        let mut sections = div().flex().flex_col().gap_3();
        for group in &self.workspace.groups {
            let group_projects: Vec<&Project> = self
                .workspace
                .projects
                .iter()
                .filter(|p| p.group_id.as_deref() == Some(group.id.as_str()))
                .collect();
            sections = sections.child(self.render_group_metrics_card(
                &group.name,
                &group_projects,
                &stats_by_chat,
                colors,
                cx,
            ));
        }
        let ungrouped: Vec<&Project> = self
            .workspace
            .projects
            .iter()
            .filter(|p| {
                p.group_id
                    .as_deref()
                    .is_none_or(|gid| !self.workspace.groups.iter().any(|g| g.id == gid))
            })
            .collect();
        if !ungrouped.is_empty() {
            sections = sections.child(self.render_group_metrics_card(
                "Без группы",
                &ungrouped,
                &stats_by_chat,
                colors,
                cx,
            ));
        }

        let body = div()
            .flex()
            .flex_col()
            .gap_4()
            .p_6()
            .child(header)
            .when(self.conv_action_rx.is_some(), |b| {
                b.child(
                    div()
                        .p_2p5()
                        .rounded_lg()
                        .bg(rgb(colors.card))
                        .border_1()
                        .border_color(rgb(colors.border))
                        .text_xs()
                        .text_color(rgb(colors.muted))
                        .child("Выполняем команду agy conversations…"),
                )
            })
            .when_some(self.conv_action_status.clone(), |b, (is_err, msg)| {
                b.child(
                    div()
                        .p_2p5()
                        .rounded_lg()
                        .bg(rgb(if is_err { colors.error_bg } else { colors.card }))
                        .border_1()
                        .border_color(rgb(colors.border))
                        .text_xs()
                        .text_color(rgb(if is_err {
                            colors.error_text
                        } else {
                            colors.green
                        }))
                        .child(msg),
                )
            })
            .child(kpis)
            .child(sections);

        let footer = div()
            .px_6()
            .py_4()
            .border_t_1()
            .border_color(rgb(colors.border))
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(colors.muted))
                    .child("Оценка ~tok считается как chars / 4 по сохранённым сообщениям."),
            )
            .child(
                Button::new("close-context-metrics-footer")
                    .label("Закрыть")
                    .primary()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.context_metrics_open = false;
                        cx.notify();
                    })),
            );

        div()
            .id("context-metrics-backdrop")
            .occlude()
            .absolute()
            .inset_0()
            .bg(rgba(0x00000099))
            .flex()
            .items_center()
            .justify_center()
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, _, cx| {
                this.context_metrics_open = false;
                cx.notify();
            }))
            .child(
                div()
                    .id("context-metrics-dialog")
                    .occlude()
                    .w(px(740.))
                    .max_w(relative(0.92))
                    .max_h(relative(0.9))
                    .overflow_hidden()
                    .rounded_2xl()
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
                    .child(
                        div()
                            .id("context-metrics-scroll")
                            .min_h_0()
                            .overflow_y_scroll()
                            .child(body),
                    )
                    .child(footer)
                    .with_animation(
                        "context-metrics-enter",
                        Animation::new(Duration::from_millis(160)).with_easing(ease_out_quint()),
                        |el, delta| el.opacity(0.35 + 0.65 * delta),
                    ),
            )
            .into_any_element()
    }

    fn render_group_metrics_card(
        &self,
        group_name: &str,
        projects: &[&Project],
        stats_by_chat: &HashMap<String, ChatMemoryStats>,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut group_stats = ChatMemoryStats::default();
        let mut group_chats = 0usize;
        let mut group_sessions = 0usize;
        for project in projects {
            for chat in self
                .workspace
                .chats
                .iter()
                .filter(|c| c.project_id == project.id)
            {
                group_chats += 1;
                if chat.session_id.is_some() {
                    group_sessions += 1;
                }
                if let Some(st) = stats_by_chat.get(&chat.id) {
                    group_stats.merge(st);
                }
            }
        }

        let mut card = div()
            .p_3()
            .rounded_lg()
            .bg(rgb(colors.card))
            .border_1()
            .border_color(rgb(colors.border))
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(group_name.to_owned()),
                    )
                    .child(div().text_xs().text_color(rgb(colors.muted)).child(format!(
                        "{} пр. · {} чат. · {} сесс. · ~{} tok",
                        projects.len(),
                        group_chats,
                        group_sessions,
                        format_compact_count(group_stats.est_tokens())
                    ))),
            );

        if projects.is_empty() {
            card = card.child(
                div()
                    .text_xs()
                    .text_color(rgb(colors.muted))
                    .child("В группе пока нет проектов."),
            );
            return card.into_any_element();
        }

        for project in projects {
            let chats: Vec<&Chat> = self
                .workspace
                .chats
                .iter()
                .filter(|c| c.project_id == project.id)
                .collect();
            let mut proj_stats = ChatMemoryStats::default();
            for c in &chats {
                if let Some(st) = stats_by_chat.get(&c.id) {
                    proj_stats.merge(st);
                }
            }
            let env_label = match &project.ssh_host {
                Some(host) if !host.trim().is_empty() => format!("SSH: {host}"),
                _ => "Local".into(),
            };

            let mut proj_box = div()
                .p_2p5()
                .rounded_md()
                .bg(rgb(colors.bg))
                .border_1()
                .border_color(rgb(colors.border))
                .flex()
                .flex_col()
                .gap_1p5()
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
                                .child(
                                    Icon::new(if project.ssh_host.is_some() {
                                        IconName::Server
                                    } else {
                                        IconName::Folder
                                    })
                                    .size(px(13.))
                                    .text_color(rgb(colors.accent)),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .child(project.name.clone()),
                                )
                                .child(
                                    div()
                                        .px_1()
                                        .rounded_sm()
                                        .bg(rgb(colors.panel))
                                        .text_xs()
                                        .text_color(rgb(colors.muted))
                                        .child(env_label),
                                ),
                        )
                        .child(div().text_xs().text_color(rgb(colors.muted)).child(format!(
                            "{} пап. · {} чат. · ~{} tok",
                            project.folders.len(),
                            chats.len(),
                            format_compact_count(proj_stats.est_tokens())
                        ))),
                );

            for chat in chats {
                let st = stats_by_chat.get(&chat.id).cloned().unwrap_or_default();
                let live = self.agents.get(&chat.id);
                let is_live = live.is_some_and(|a| a.handle.is_some());
                let is_busy = live.is_some_and(|a| a.busy);
                let is_connecting = live.is_some_and(|a| a.connecting);
                let has_handoff = chat
                    .context_handoff
                    .as_deref()
                    .is_some_and(|h| !h.trim().is_empty());
                let selected = self.workspace.selected_chat.as_deref() == Some(chat.id.as_str());

                let (runtime_label, runtime_color) = if is_busy {
                    ("в работе", colors.warning)
                } else if is_connecting {
                    ("подкл.", colors.accent)
                } else if is_live {
                    ("живой", colors.green)
                } else {
                    ("не запущен", colors.muted)
                };

                let session_badge = if let Some(sid) = &chat.session_id {
                    format!("agy: {}", short_session_id(sid))
                } else if has_handoff {
                    "handoff".into()
                } else {
                    "новая".into()
                };

                let chat_id = chat.id.clone();
                let chat_sid = chat.session_id.clone();
                let action_busy = self.conv_action_rx.is_some();
                proj_box = proj_box.child(
                    div()
                        .id(SharedString::from(format!("ctx-chat-{}", chat.id)))
                        .px_2()
                        .py_1()
                        .rounded_sm()
                        .when(selected, |row| row.bg(rgb(colors.selected)))
                        .hover(|row| row.bg(rgb(colors.selected)))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.context_metrics_open = false;
                            this.select_chat(&chat_id, window, cx);
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(div().text_xs().truncate().child(chat.title.clone()))
                                .when(chat.archived, |row| {
                                    row.child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(colors.muted))
                                            .child("(архив)"),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .gap_2()
                                .text_xs()
                                .child(div().text_color(rgb(runtime_color)).child(runtime_label))
                                .child(
                                    div()
                                        .px_1()
                                        .rounded_sm()
                                        .bg(rgb(colors.panel))
                                        .text_color(rgb(colors.muted))
                                        .child(session_badge),
                                )
                                .child(div().text_color(rgb(colors.muted)).child(format!(
                                    "{} сообщ. · {} инстр. · ~{} tok",
                                    st.messages,
                                    st.tool_calls,
                                    format_compact_count(st.est_tokens())
                                )))
                                .when_some(chat_sid, |row, sid| {
                                    let compact_chat_id = chat.id.clone();
                                    let compact_sid = sid.clone();
                                    let clean_chat_id = chat.id.clone();
                                    let clean_sid = sid;
                                    row.child(
                                        Button::new(SharedString::from(format!(
                                            "compact-chat-{}",
                                            chat.id
                                        )))
                                        .label("Сжать")
                                        .ghost()
                                        .xsmall()
                                        .tooltip("Сжать сессию agy (compact)")
                                        .disabled(is_busy || action_busy)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.stop_idle_handle(&compact_chat_id);
                                            this.run_conversation_action(
                                                vec![
                                                    "conversations".into(),
                                                    "compact".into(),
                                                    "--yes".into(),
                                                    compact_sid.clone(),
                                                ],
                                                "Сжатие сессии",
                                                cx,
                                            );
                                        })),
                                    )
                                    .child(
                                        Button::new(SharedString::from(format!(
                                            "clean-chat-{}",
                                            chat.id
                                        )))
                                        .label("Очистить")
                                        .ghost()
                                        .xsmall()
                                        .tooltip("Удалить сохранённую сессию agy (clean) и сбросить session_id")
                                        .disabled(is_busy || action_busy)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.stop_idle_handle(&clean_chat_id);
                                            if let Some(c) = this
                                                .workspace
                                                .chats
                                                .iter_mut()
                                                .find(|c| c.id == clean_chat_id)
                                            {
                                                c.session_id = None;
                                                this.save();
                                            }
                                            this.run_conversation_action(
                                                vec![
                                                    "conversations".into(),
                                                    "clean".into(),
                                                    "--yes".into(),
                                                    clean_sid.clone(),
                                                ],
                                                "Удаление сессии",
                                                cx,
                                            );
                                        })),
                                    )
                                }),
                        ),
                );
            }

            card = card.child(proj_box);
        }

        card.into_any_element()
    }

    fn stop_idle_handle(&mut self, chat_id: &str) {
        if let Some(live) = self.agents.get_mut(chat_id)
            && !live.busy
            && let Some(handle) = live.handle.take()
        {
            std::thread::spawn(move || drop(handle));
        }
    }

    fn run_conversation_action(
        &mut self,
        args: Vec<String>,
        label: &'static str,
        cx: &mut Context<Self>,
    ) {
        if self.conv_action_rx.is_some() {
            return;
        }
        let agy = self.local_agy.clone();
        let (tx, rx) = mpsc::channel();
        self.conv_action_rx = Some(rx);
        self.conv_action_status = None;
        let wakeup = self.wakeup.clone();
        std::thread::spawn(move || {
            let mut cmd = std::process::Command::new(&agy);
            cmd.args(&args)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped());
            #[cfg(target_os = "windows")]
            {
                use std::os::windows::process::CommandExt as _;
                cmd.creation_flags(0x0800_0000);
            }
            let outcome = match cmd.output() {
                Ok(out) => {
                    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_owned();
                    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
                    if out.status.success() {
                        let summary = if !stdout.is_empty() {
                            stdout
                                .lines()
                                .rev()
                                .find(|l| !l.trim().is_empty())
                                .unwrap_or("Готово")
                                .to_owned()
                        } else {
                            "Готово".to_owned()
                        };
                        Ok(format!("{label}: {summary}"))
                    } else {
                        let detail = if !stderr.is_empty() { stderr } else { stdout };
                        Err(format!(
                            "{label}: {}",
                            if detail.is_empty() {
                                "ошибка команды".into()
                            } else {
                                detail
                            }
                        ))
                    }
                }
                Err(err) => Err(format!("{label}: не удалось запустить agy: {err}")),
            };
            let _ = tx.send(outcome);
            wakeup();
        });
        cx.notify();
    }
}

fn metric_tile(title: &str, value: String, subtitle: String, colors: Palette) -> AnyElement {
    div()
        .p_3()
        .rounded_lg()
        .bg(rgb(colors.card))
        .border_1()
        .border_color(rgb(colors.border))
        .flex()
        .flex_col()
        .gap_0p5()
        .child(
            div()
                .text_xs()
                .text_color(rgb(colors.muted))
                .child(title.to_owned()),
        )
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .child(value),
        )
        .child(
            div()
                .text_xs()
                .text_color(rgb(colors.muted))
                .child(subtitle),
        )
        .into_any_element()
}
