use crate::ui::*;
use gpui_kit::assets::IconName;
use gpui_kit::base::TextView;
use quasar::format::{
    DiffLineKind, PermissionKind, extract_diff_lines_from_value, format_permission_input,
};

impl Shell {
    pub(super) fn render_permissions(
        &mut self,
        id: &str,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let permissions = self
            .agents
            .get(id)
            .map(|a| a.permissions.clone())
            .unwrap_or_default();
        let mut cards = Vec::with_capacity(permissions.len());
        for permission in permissions {
            let mut buttons = div().flex().flex_wrap().gap_2();
            for option in &permission.options {
                let option_id = option.id.clone();
                let label = option.name.clone();
                let request = permission.id.clone();
                let chat_id = id.to_owned();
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
            let chat_id = id.to_owned();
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
                .flex_shrink_0()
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
                                .flex_1()
                                .min_w_0()
                                .child(
                                    Icon::new(IconName::ShieldCheck)
                                        .size(px(16.))
                                        .text_color(rgb(colors.warning)),
                                )
                                .child(
                                    div()
                                        .font_weight(FontWeight::MEDIUM)
                                        .min_w_0()
                                        .child(format!(
                                            "Агент запрашивает разрешение: {}",
                                            permission.title
                                        )),
                                ),
                        )
                        .child(
                            div().flex_shrink_0().child(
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
                                            this.expanded_permissions
                                                .insert(raw_toggle_id.clone());
                                        }
                                        cx.notify();
                                    },
                                )),
                            ),
                        ),
                );
            if show_raw {
                card = card.child(
                    div()
                        .id(SharedString::from(format!(
                            "permission-detail-{}",
                            permission.id
                        )))
                        .max_h(px(240.))
                        .overflow_y_scroll()
                        .child(TextView::markdown(
                            SharedString::from(format!("permission-text-{}", permission.id)),
                            format!(
                                "```json\n{}\n```",
                                serde_json::to_string_pretty(&detail_json).unwrap_or_default()
                            ),
                        )),
                );
            } else {
                let mut body = div()
                    .id(SharedString::from(format!(
                        "permission-body-{}",
                        permission.id
                    )))
                    .max_h(px(240.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_2();
                let mut has_body = false;
                if let Some(headline) = &preview.headline {
                    let headline_box = match preview.kind {
                        PermissionKind::Command => div()
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .bg(rgb(colors.card))
                            .border_1()
                            .border_color(rgb(colors.purple))
                            .flex()
                            .items_start()
                            .gap_2()
                            .text_sm()
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(colors.purple))
                                    .flex_shrink_0()
                                    .child("$"),
                            )
                            .child(div().flex_1().min_w_0().child(headline.clone())),
                        PermissionKind::FileEdit => div()
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .bg(rgb(colors.card))
                            .border_1()
                            .border_color(rgb(colors.cyan))
                            .flex()
                            .items_start()
                            .gap_2()
                            .text_sm()
                            .child(
                                div()
                                    .px_1()
                                    .rounded_sm()
                                    .bg(rgb(colors.cyan_bg))
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(colors.cyan))
                                    .flex_shrink_0()
                                    .child("FILE"),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_color(rgb(colors.cyan))
                                    .child(headline.clone()),
                            ),
                        PermissionKind::Generic => div()
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .bg(rgb(colors.card))
                            .border_1()
                            .border_color(rgb(colors.border))
                            .text_sm()
                            .child(headline.clone()),
                    };
                    body = body.child(headline_box);
                    has_body = true;
                }
                if let Some(subtitle) = &preview.subtitle
                    && !subtitle.is_empty()
                    && subtitle != &permission.title
                {
                    body = body.child(
                        div()
                            .text_xs()
                            .text_color(rgb(colors.muted))
                            .child(subtitle.clone()),
                    );
                    has_body = true;
                }
                let perm_diff = extract_diff_lines_from_value(&permission.raw_input);
                if !perm_diff.is_empty() {
                    let mut diff_box = div()
                        .px_2()
                        .py_1p5()
                        .rounded_md()
                        .bg(rgb(colors.card))
                        .border_1()
                        .border_color(rgb(colors.border))
                        .flex()
                        .flex_col()
                        .gap_0p5();
                    for dline in perm_diff.iter().take(8) {
                        let (fg, bg) = match dline.kind {
                            DiffLineKind::Added => (colors.green, Some(colors.green_bg)),
                            DiffLineKind::Removed => (colors.error_text, Some(colors.error_bg)),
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
                    body = body.child(diff_box);
                    has_body = true;
                } else if !preview.details.is_empty() {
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
                                        .flex_shrink_0()
                                        .child(format!("{k}:")),
                                )
                                .child(div().flex_1().min_w_0().child(v.clone())),
                        );
                    }
                    body = body.child(rows);
                    has_body = true;
                }
                if has_body {
                    card = card.child(body);
                }
            }
            let shortcut_hint = div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_2()
                .child(buttons)
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(colors.muted))
                        .child("Alt+Y разрешить · Alt+N отклонить"),
                );
            cards.push(card.child(shortcut_hint).into_any_element());
        }
        cards
    }
}
