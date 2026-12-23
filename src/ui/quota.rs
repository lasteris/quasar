use super::*;
use gpui_kit::assets::IconName;
use quasar::cli::{
    Wakeup,
    usage::{QuotaSnapshot, UsageTarget},
};
use quasar::model::Chat;

pub(super) struct QuotaState {
    pub snapshot: Option<QuotaSnapshot>,
    pub error: Option<String>,
    pub updated_at: Option<Instant>,
    pub rx: Option<mpsc::Receiver<std::result::Result<QuotaSnapshot, String>>>,
    pub open: bool,
    pub target_label: String,
}

impl Default for QuotaState {
    fn default() -> Self {
        Self {
            snapshot: None,
            error: None,
            updated_at: None,
            rx: None,
            open: false,
            target_label: "Этот компьютер".into(),
        }
    }
}

impl QuotaState {
    pub fn poll(&mut self) -> bool {
        if let Some(rx) = &self.rx
            && let Ok(result) = rx.try_recv()
        {
            match result {
                Ok(snapshot) => {
                    self.snapshot = Some(snapshot);
                    self.error = None;
                    self.updated_at = Some(Instant::now());
                }
                Err(error) => {
                    self.error = Some(error);
                }
            }
            self.rx = None;
            return true;
        }
        false
    }

    pub fn spawn_fetch(&mut self, target: UsageTarget, wakeup: Wakeup) {
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        std::thread::spawn(move || {
            let result = cli::usage::fetch(target).map_err(|e| format!("{e:#}"));
            let _ = tx.send(result);
            wakeup();
        });
    }
}

impl Shell {
    pub(super) fn start_initial_quota_fetch(&mut self) {
        if self.quota.rx.is_some() {
            return;
        }
        let target = UsageTarget {
            executable: self.local_agy.clone(),
            arguments: Vec::new(),
            cwd: None,
            ssh_host: None,
        };
        self.quota.target_label = "Этот компьютер".into();
        self.quota.spawn_fetch(target, self.wakeup.clone());
    }

    pub(super) fn refresh_quota(&mut self, cx: &mut Context<Self>) {
        if self.quota.rx.is_some() {
            return;
        }
        let selected = self
            .workspace
            .selected_chat
            .as_ref()
            .and_then(|id| self.workspace.chats.iter().find(|c| &c.id == id));
        let (target, label) = if let Some(chat) = selected
            && let Some(host) = &chat.ssh_host
        {
            (
                UsageTarget {
                    executable: self.local_agy.clone(),
                    arguments: Vec::new(),
                    cwd: chat.folders.first().map(PathBuf::from),
                    ssh_host: Some(host.clone()),
                },
                format!("SSH · {host}"),
            )
        } else {
            (
                UsageTarget {
                    executable: self.local_agy.clone(),
                    arguments: Vec::new(),
                    cwd: selected.and_then(|c| c.folders.first()).map(PathBuf::from),
                    ssh_host: None,
                },
                "Этот компьютер".into(),
            )
        };
        self.quota.target_label = label;
        self.quota.error = None;
        self.quota.spawn_fetch(target, self.wakeup.clone());
        cx.notify();
    }

    pub(super) fn quota_indicator(
        &self,
        chat: Option<&Chat>,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let loading = self.quota.rx.is_some();
        let model = chat.and_then(|c| c.cli_model.as_deref());
        let (bars, fallback_label, tooltip, warn) = if let Some(snapshot) = &self.quota.snapshot {
            let summary = snapshot.compact_summary(model);
            let warn = snapshot.lowest_fraction() < 0.15;
            let tip = if loading {
                format!("{summary} (обновляется…) — нажмите для подробностей")
            } else {
                format!("{summary} — нажмите для подробностей")
            };
            let mut bars: Vec<f64> = Vec::new();
            if let Some(group) = snapshot.group_for_model(model) {
                for win in ["5h", "weekly"] {
                    if let Some(b) = group.bucket(win) {
                        bars.push(b.remaining_fraction.clamp(0.0, 1.0));
                    }
                }
                if bars.is_empty() {
                    for b in group.buckets.iter().take(2) {
                        bars.push(b.remaining_fraction.clamp(0.0, 1.0));
                    }
                }
            }
            (bars, summary, tip, warn)
        } else if loading {
            (
                Vec::new(),
                "…".into(),
                "Загружаем лимиты аккаунта из agy usage…".into(),
                false,
            )
        } else if let Some(error) = &self.quota.error {
            (
                Vec::new(),
                "!".into(),
                format!("Не удалось загрузить лимиты: {error}"),
                true,
            )
        } else {
            (
                Vec::new(),
                "Лимиты".into(),
                "Показать лимиты аккаунта agy".into(),
                false,
            )
        };

        let fg = if warn {
            colors.error_text
        } else {
            colors.muted
        };
        let bg = if warn { colors.error_bg } else { colors.card };
        let border = if warn {
            colors.error_text
        } else {
            colors.border_subtle
        };
        let content: AnyElement = if !bars.is_empty() {
            let mut row = div().flex().items_center().gap_1p5();
            for frac in bars {
                let fill_color = if frac < 0.15 {
                    colors.error_text
                } else if frac < 0.40 {
                    colors.warning
                } else {
                    colors.green
                };
                let fill_w = (frac as f32 * 26.0).clamp(2.0, 26.0);
                row = row.child(
                    div()
                        .w(px(26.))
                        .h(px(4.))
                        .rounded_full()
                        .bg(rgb(colors.border))
                        .overflow_hidden()
                        .child(
                            div()
                                .h_full()
                                .w(px(fill_w))
                                .rounded_full()
                                .bg(rgb(fill_color)),
                        ),
                );
            }
            row.into_any_element()
        } else {
            div()
                .flex()
                .items_center()
                .gap_1p5()
                .child(div().size(px(6.)).rounded_full().bg(rgb(if warn {
                    colors.error_text
                } else if loading {
                    colors.warning
                } else {
                    colors.green
                })))
                .child(fallback_label)
                .into_any_element()
        };
        div()
            .id("quota-indicator")
            .h(px(26.))
            .px_2p5()
            .rounded_full()
            .bg(rgb(bg))
            .border_1()
            .border_color(rgb(border))
            .cursor_pointer()
            .flex()
            .items_center()
            .gap_1p5()
            .text_xs()
            .font_weight(FontWeight::MEDIUM)
            .text_color(rgb(fg))
            .hover(|s| {
                s.border_color(rgb(if warn {
                    colors.error_text
                } else {
                    colors.accent
                }))
                .text_color(rgb(if warn {
                    colors.error_text
                } else {
                    colors.text
                }))
            })
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(tooltip.clone()).build(window, cx)
            })
            .on_click(cx.listener(|this, _, _, cx| {
                this.quota.open = true;
                if this.quota.snapshot.is_none() && this.quota.rx.is_none() {
                    this.refresh_quota(cx);
                } else {
                    cx.notify();
                }
            }))
            .child(content)
            .into_any_element()
    }

    pub(super) fn render_quota_panel(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = palette(cx);
        let loading = self.quota.rx.is_some();
        let freshness = if loading {
            format!("{} · обновляем…", self.quota.target_label)
        } else if let Some(updated_at) = self.quota.updated_at {
            format!(
                "{} · {}",
                self.quota.target_label,
                format_age(updated_at.elapsed())
            )
        } else {
            self.quota.target_label.clone()
        };

        let mut body = div().flex().flex_col().gap_4().p_6().child(
            div()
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
                                .child("Лимиты аккаунта"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(colors.muted))
                                .text_ellipsis()
                                .child(freshness),
                        ),
                )
                .child(
                    Button::new("refresh-quota")
                        .icon(IconName::RefreshCw)
                        .label(if loading {
                            "Обновляем…"
                        } else {
                            "Обновить"
                        })
                        .ghost()
                        .small()
                        .disabled(loading)
                        .on_click(cx.listener(|this, _, _, cx| this.refresh_quota(cx))),
                )
                .child(
                    Button::new("close-quota-top")
                        .icon(IconName::X)
                        .ghost()
                        .small()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.quota.open = false;
                            cx.notify();
                        })),
                ),
        );

        if let Some(error) = &self.quota.error {
            body = body.child(
                div()
                    .p_3()
                    .rounded_lg()
                    .bg(rgb(colors.error_bg))
                    .text_sm()
                    .text_color(rgb(colors.error_text))
                    .child(error.clone()),
            );
        }

        if let Some(snapshot) = &self.quota.snapshot {
            for (g_idx, group) in snapshot.groups.iter().enumerate() {
                let mut card = div()
                    .id(("quota-group", g_idx))
                    .p_4()
                    .rounded_lg()
                    .bg(rgb(colors.bg))
                    .border_1()
                    .border_color(rgb(colors.border))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_size(px(15.))
                                    .child(group.name.clone()),
                            )
                            .when(!group.description.is_empty(), |el| {
                                el.child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(colors.muted))
                                        .child(group.description.clone()),
                                )
                            }),
                    );

                for bucket in &group.buckets {
                    let fraction = bucket.remaining_fraction.clamp(0.0, 1.0) as f32;
                    let pct = bucket.percent();
                    let low = bucket.remaining_fraction < 0.15;
                    let bar_color = if low {
                        colors.error_text
                    } else {
                        colors.accent
                    };
                    let reset = bucket.formatted_reset_time();
                    card = card.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(div().text_sm().child(bucket.window_label().to_owned()))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_3()
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(colors.muted))
                                                    .child(format!("Сброс: {reset}")),
                                            )
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(rgb(if low {
                                                        colors.error_text
                                                    } else {
                                                        colors.text
                                                    }))
                                                    .child(format!("{pct}%")),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .h(px(6.))
                                    .w_full()
                                    .rounded_full()
                                    .bg(rgb(colors.border))
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .h_full()
                                            .w(relative(fraction))
                                            .rounded_full()
                                            .bg(rgb(bar_color)),
                                    ),
                            ),
                    );
                }
                body = body.child(card);
            }
            if !snapshot.description.is_empty() {
                body = body.child(
                    div()
                        .text_xs()
                        .text_color(rgb(colors.muted))
                        .child(snapshot.description.clone()),
                );
            }
        } else if loading {
            body = body.child(
                div()
                    .p_5()
                    .rounded_lg()
                    .bg(rgb(colors.bg))
                    .border_1()
                    .border_color(rgb(colors.border))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(div().text_sm().child("Загружаем лимиты из agy usage…"))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(colors.muted))
                            .child("Обычно занимает около 15–20 секунд при запуске CLI."),
                    ),
            );
        } else {
            body = body.child(
                div()
                    .p_5()
                    .rounded_lg()
                    .bg(rgb(colors.bg))
                    .border_1()
                    .border_color(rgb(colors.border))
                    .text_sm()
                    .text_color(rgb(colors.muted))
                    .child("Нет данных о лимитах. Нажмите «Обновить»."),
            );
        }

        let footer = div()
            .px_6()
            .py_4()
            .border_t_1()
            .border_color(rgb(colors.border))
            .flex()
            .justify_end()
            .child(
                Button::new("close-quota-footer")
                    .label("Закрыть")
                    .primary()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.quota.open = false;
                        cx.notify();
                    })),
            );

        div()
            .id("quota-backdrop")
            .occlude()
            .absolute()
            .inset_0()
            .bg(rgba(0x00000099))
            .flex()
            .items_center()
            .justify_center()
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, _, cx| {
                this.quota.open = false;
                cx.notify();
            }))
            .child(
                div()
                    .id("quota-dialog")
                    .occlude()
                    .w(px(560.))
                    .max_h(relative(0.92))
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
                            .id("quota-scroll")
                            .min_h_0()
                            .overflow_y_scroll()
                            .child(body),
                    )
                    .child(footer)
                    .with_animation(
                        "quota-enter",
                        Animation::new(Duration::from_millis(160)).with_easing(ease_out_quint()),
                        |el, delta| el.opacity(0.35 + 0.65 * delta),
                    ),
            )
            .into_any_element()
    }
}

fn format_age(elapsed: Duration) -> String {
    let secs = elapsed.as_secs();
    if secs < 60 {
        "обновлено только что".into()
    } else if secs < 3600 {
        format!("обновлено {} мин назад", secs / 60)
    } else {
        format!("обновлено {} ч назад", secs / 3600)
    }
}
