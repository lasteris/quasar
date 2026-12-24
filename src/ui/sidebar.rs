use super::chat::SPINNER_FRAMES;
use super::*;
use gpui_kit::assets::IconName;
use quasar::format::format_duration_short;
use quasar::model::{Group, Project};

#[derive(Clone)]
struct DraggedProject {
    id: String,
    name: String,
}
impl Render for DraggedProject {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = palette(cx);
        div()
            .px_4()
            .py_3()
            .rounded_lg()
            .bg(rgb(colors.card))
            .border_1()
            .border_color(rgb(colors.accent))
            .shadow_lg()
            .flex()
            .gap_2()
            .items_center()
            .child(
                Icon::new(IconName::Folder)
                    .size(px(17.))
                    .text_color(rgb(colors.accent)),
            )
            .child(self.name.clone())
    }
}
fn project_menu(
    mut menu: PopupMenu,
    owner: WeakEntity<Shell>,
    project: Project,
    groups: Vec<Group>,
) -> PopupMenu {
    let target = owner.clone();
    let id = project.id.clone();
    menu = menu.item(
        PopupMenuItem::new("Новый чат")
            .icon(IconName::Plus)
            .on_click(move |_, window, cx| {
                let _ = target.update(cx, |this, cx| this.new_chat(&id, window, cx));
            }),
    );
    let target = owner.clone();
    let id = project.id.clone();
    let pinned = project.pinned;
    menu = menu.item(
        PopupMenuItem::new(if pinned {
            "Открепить проект"
        } else {
            "Закрепить проект наверху"
        })
        .on_click(move |_, _, cx| {
            let _ = target.update(cx, |this, cx| this.toggle_pin_project(&id, cx));
        }),
    );
    let target = owner.clone();
    let id = project.id.clone();
    menu = menu.item(
        PopupMenuItem::new("Настройки проекта…")
            .icon(IconName::Settings)
            .on_click(move |_, window, cx| {
                let _ = target.update(cx, |this, cx| {
                    this.edit(EditKind::Project(Some(id.clone())), window, cx)
                });
            }),
    );
    menu = menu
        .separator()
        .item(PopupMenuItem::label("Переместить в группу"));
    for (group, label) in std::iter::once((None, "Без группы".to_owned()))
        .chain(groups.into_iter().map(|g| (Some(g.id), g.name)))
    {
        let target = owner.clone();
        let id = project.id.clone();
        let checked = project.group_id == group;
        menu = menu.item(
            PopupMenuItem::new(label)
                .checked(checked)
                .on_click(move |_, _, cx| {
                    let _ = target.update(cx, |this, cx| {
                        this.move_to_group(&id, group.clone(), cx);
                    });
                }),
        );
    }
    let del_owner = owner.clone();
    let del_id = project.id.clone();
    menu.separator().item(
        PopupMenuItem::new("Удалить проект…")
            .icon(IconName::Trash)
            .on_click(move |_, window, cx| {
                let _ = del_owner.update(cx, |this, cx| {
                    this.confirm_delete_project(&del_id, window, cx)
                });
            }),
    )
}
fn chat_menu(
    menu: PopupMenu,
    owner: WeakEntity<Shell>,
    id: String,
    pinned: bool,
    archived: bool,
) -> PopupMenu {
    let split_owner = owner.clone();
    let split_id = id.clone();
    let pin_owner = owner.clone();
    let pin_id = id.clone();
    let archive_owner = owner.clone();
    let archive_id = id.clone();
    let export_owner = owner.clone();
    let export_id = id.clone();
    let rename_owner = owner.clone();
    let rename_id = id.clone();
    menu.item(
        PopupMenuItem::new("Открыть справа (Split View)")
            .icon(IconName::PanelLeft)
            .on_click(move |_, _, cx| {
                let _ = split_owner.update(cx, |this, cx| {
                    this.set_split_chat(Some(split_id.clone()), cx)
                });
            }),
    )
    .item(
        PopupMenuItem::new(if pinned {
            "Открепить чат"
        } else {
            "Закрепить чат"
        })
        .on_click(move |_, _, cx| {
            let _ = pin_owner.update(cx, |this, cx| this.toggle_pin_chat(&pin_id, cx));
        }),
    )
    .item(
        PopupMenuItem::new(if archived {
            "Восстановить из архива"
        } else {
            "Архивировать чат"
        })
        .on_click(move |_, _, cx| {
            let _ = archive_owner.update(cx, |this, cx| this.toggle_archive_chat(&archive_id, cx));
        }),
    )
    .item(
        PopupMenuItem::new("Экспорт в Markdown…")
            .icon(IconName::Copy)
            .on_click(move |_, _, cx| {
                let _ = export_owner.update(cx, |this, cx| this.export_chat(&export_id, cx));
            }),
    )
    .separator()
    .item(
        PopupMenuItem::new("Переименовать…")
            .icon(IconName::Pencil)
            .on_click(move |_, window, cx| {
                let _ = rename_owner.update(cx, |this, cx| {
                    this.edit(EditKind::Chat(rename_id.clone()), window, cx)
                });
            }),
    )
    .separator()
    .item(
        PopupMenuItem::new("Удалить чат…")
            .icon(IconName::Trash)
            .on_click(move |_, window, cx| {
                let _ = owner.update(cx, |this, cx| this.confirm_delete_chat(&id, window, cx));
            }),
    )
}

impl Shell {
    pub(super) fn open_projects_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.projects_popup_open = true;
        self.projects_selected = 0;
        self.projects_scroll.scroll_to_item(0);
        self.search.update(cx, |state, cx| {
            state.set_value("", window, cx);
            state.focus(window, cx);
        });
        cx.notify();
    }

    pub(super) fn visible_project_chats(&self, query: &str) -> Vec<String> {
        let q = query.trim().to_lowercase();
        let mut out = Vec::new();
        let collect_project = |project: &Project, out: &mut Vec<String>| {
            let mut chats: Vec<_> = self
                .workspace
                .chats
                .iter()
                .filter(|c| {
                    c.project_id == project.id
                        && (self.workspace.show_archived
                            || !q.is_empty()
                            || !c.archived
                            || self.workspace.selected_chat.as_deref() == Some(c.id.as_str()))
                })
                .collect();
            chats.sort_by(|a, b| {
                b.pinned
                    .cmp(&a.pinned)
                    .then_with(|| a.archived.cmp(&b.archived))
                    .then_with(|| b.activity_at().cmp(&a.activity_at()))
            });
            let project_match = project.name.to_lowercase().contains(&q);
            if !q.is_empty()
                && !project_match
                && !chats
                    .iter()
                    .any(|c| self.workspace.chat_matches_query(c, &q))
            {
                return;
            }
            if !project.collapsed || !q.is_empty() {
                for chat in chats {
                    if q.is_empty() || project_match || self.workspace.chat_matches_query(chat, &q)
                    {
                        out.push(chat.id.clone());
                    }
                }
            }
        };
        for project in self.workspace.projects.iter().filter(|p| p.pinned) {
            collect_project(project, &mut out);
        }
        for group in std::iter::once(None).chain(self.workspace.groups.iter().map(Some)) {
            let group_id = group.map(|g| g.id.clone());
            let collapsed = group
                .map(|g| g.collapsed)
                .unwrap_or(self.workspace.root_group_collapsed);
            if collapsed && q.is_empty() {
                continue;
            }
            for project in self
                .workspace
                .projects
                .iter()
                .filter(|p| !p.pinned && p.group_id == group_id)
            {
                collect_project(project, &mut out);
            }
        }
        out
    }

    pub(super) fn close_projects_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.projects_popup_open = false;
        if self.composer_popup_open {
            self.composer
                .update(cx, |state, cx| state.focus(window, cx));
        } else {
            self.focus_handle.focus(window, cx);
        }
        cx.notify();
    }

    fn move_to_group(&mut self, id: &str, group: Option<String>, cx: &mut Context<Self>) {
        match self.workspace.move_project(id, group.clone()) {
            Ok(()) => {
                if let Some(group_id) = &group {
                    if let Some(g) = self.workspace.groups.iter_mut().find(|g| &g.id == group_id) {
                        g.collapsed = false;
                    }
                } else {
                    self.workspace.root_group_collapsed = false;
                }
                self.save();
            }
            Err(error) => self.error = Some(error.to_string()),
        }
        cx.notify();
    }
    fn render_sidebar_project(
        &self,
        project: Project,
        query: &str,
        key_selected_id: Option<&str>,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut chats: Vec<_> = self
            .workspace
            .chats
            .iter()
            .filter(|c| {
                c.project_id == project.id
                    && (self.workspace.show_archived
                        || !query.is_empty()
                        || !c.archived
                        || self.workspace.selected_chat.as_deref() == Some(c.id.as_str()))
            })
            .cloned()
            .collect();
        chats.sort_by(|a, b| {
            b.pinned
                .cmp(&a.pinned)
                .then_with(|| a.archived.cmp(&b.archived))
                .then_with(|| b.activity_at().cmp(&a.activity_at()))
        });
        let project_match = project.name.to_lowercase().contains(query);
        if !query.is_empty()
            && !project_match
            && !chats
                .iter()
                .any(|c| self.workspace.chat_matches_query(c, query))
        {
            return Vec::new();
        }
        let toggle = project.id.clone();
        let create = project.id.clone();
        let owner = cx.entity().downgrade();
        let menu_owner = owner.clone();
        let menu_project = project.clone();
        let context_project = project.clone();
        let menu_groups = self.workspace.groups.clone();
        let context_groups = menu_groups.clone();
        let active = chats
            .iter()
            .any(|c| Some(&c.id) == self.workspace.selected_chat.as_ref());
        let project_label = if project.pinned {
            format!("★ {}", project.name)
        } else {
            project.name.clone()
        };
        let project_group = SharedString::from(format!("sidebar-proj-{}", project.id));
        let mut out = Vec::new();
        out.push(
            div()
                .id(SharedString::from(format!("project-row-{}", project.id)))
                .group(project_group.clone())
                .flex()
                .items_center()
                .gap_1()
                .pr_1()
                .rounded_lg()
                .hover(|s| s.bg(rgb(colors.card)))
                .on_drag(
                    DraggedProject {
                        id: project.id.clone(),
                        name: project.name.clone(),
                    },
                    |drag, _, _, cx| cx.new(|_| drag.clone()),
                )
                .context_menu(move |menu, _, _| {
                    project_menu(
                        menu,
                        owner.clone(),
                        context_project.clone(),
                        context_groups.clone(),
                    )
                })
                .child(
                    div()
                        .id(SharedString::from(format!("project-toggle-{}", project.id)))
                        .flex_1()
                        .min_w_0()
                        .px_2()
                        .py_1p5()
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            Icon::new(if project.collapsed {
                                IconName::Folder
                            } else {
                                IconName::FolderOpen
                            })
                            .size(px(15.))
                            .text_color(rgb(if active {
                                colors.brand
                            } else {
                                colors.muted
                            })),
                        )
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(if active {
                                    FontWeight::MEDIUM
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(rgb(if active { colors.text } else { colors.muted }))
                                .text_ellipsis()
                                .child(project_label),
                        )
                        .when(project.ssh_host.is_some(), |s| {
                            s.child(
                                Icon::new(IconName::Server)
                                    .size(px(12.))
                                    .text_color(rgb(colors.muted)),
                            )
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(p) =
                                this.workspace.projects.iter_mut().find(|p| p.id == toggle)
                            {
                                p.collapsed = !p.collapsed;
                            }
                            this.dirty = true;
                            cx.notify();
                        })),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .opacity(0.0)
                        .group_hover(project_group, |s| s.opacity(1.0))
                        .child(
                            Button::new(SharedString::from(format!("project-menu-{}", project.id)))
                                .icon(IconName::Ellipsis)
                                .ghost()
                                .small()
                                .dropdown_menu(move |menu, _, _| {
                                    project_menu(
                                        menu,
                                        menu_owner.clone(),
                                        menu_project.clone(),
                                        menu_groups.clone(),
                                    )
                                }),
                        )
                        .child(
                            Button::new(SharedString::from(format!("project-new-{}", project.id)))
                                .icon(IconName::Plus)
                                .ghost()
                                .small()
                                .tooltip("Новый чат в проекте")
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.new_chat(&create, window, cx)
                                })),
                        ),
                )
                .into_any_element(),
        );
        if !project.collapsed || !query.is_empty() {
            for chat in chats.iter().filter(|c| {
                query.is_empty() || project_match || self.workspace.chat_matches_query(c, query)
            }) {
                let id = chat.id.clone();
                let menu_id = id.clone();
                let context_id = id.clone();
                let owner = cx.entity().downgrade();
                let context_owner = owner.clone();
                let selected = self.workspace.selected_chat.as_ref() == Some(&id);
                let key_selected = key_selected_id == Some(id.as_str());
                let live = self.agents.get(&id);
                let busy = live.is_some_and(|a| a.busy);
                let waiting_permission = live.is_some_and(|a| !a.permissions.is_empty());
                let unread = live.is_some_and(|a| a.unread);
                let queued = live.map(|a| a.queued_prompts.len()).unwrap_or(0);
                let pinned = chat.pinned;
                let archived = chat.archived;
                let snippet = if !query.is_empty() && !chat.title.to_lowercase().contains(query) {
                    self.workspace.chat_match_snippet(&id, query)
                } else {
                    None
                };
                let title_prefix = if pinned { "★ " } else { "" };
                let mut title_col = div().flex_1().min_w_0().flex().flex_col().child(
                    div()
                        .text_size(px(13.))
                        .text_ellipsis()
                        .child(format!("{title_prefix}{}", chat.title)),
                );
                if let Some(snippet) = snippet {
                    title_col = title_col.child(
                        div()
                            .text_xs()
                            .text_color(rgb(colors.muted))
                            .text_ellipsis()
                            .child(snippet),
                    );
                } else if archived {
                    title_col = title_col
                        .child(div().text_xs().text_color(rgb(colors.muted)).child("архив"));
                }
                let chat_group = SharedString::from(format!("sidebar-chat-{id}"));
                out.push(
                    div()
                        .id(SharedString::from(format!("chat-{}", id)))
                        .group(chat_group.clone())
                        .relative()
                        .ml_4()
                        .rounded_lg()
                        .pl_2p5()
                        .pr_1()
                        .py_1p5()
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .when(selected, |s| {
                            s.bg(rgb(colors.elevated)).text_color(rgb(colors.text))
                        })
                        .when(!selected && key_selected, |s| {
                            s.bg(rgb(colors.selected)).text_color(rgb(colors.text))
                        })
                        .when(key_selected, |s| {
                            s.border_1().border_color(rgb(colors.brand))
                        })
                        .when(!selected && !key_selected, |s| {
                            s.text_color(rgb(colors.muted))
                        })
                        .hover(|s| s.bg(rgb(colors.card)).text_color(rgb(colors.text)))
                        .when(selected, |s| {
                            s.child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .top(px(6.))
                                    .bottom(px(6.))
                                    .w(px(2.5))
                                    .rounded_full()
                                    .bg(rgb(colors.brand)),
                            )
                        })
                        .child(title_col)
                        .when(queued > 0, |s| {
                            s.child(
                                div()
                                    .px_1()
                                    .rounded_sm()
                                    .bg(rgb(colors.selected))
                                    .text_xs()
                                    .text_color(rgb(colors.muted))
                                    .child(format!("+{queued}")),
                            )
                        })
                        .when(waiting_permission, |s| {
                            s.child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(colors.warning))
                                    .child("⚠"),
                            )
                        })
                        .when(!waiting_permission && busy, |s| {
                            s.child(
                                gpui_kit::component::spinner::Spinner::new()
                                    .xsmall()
                                    .color(rgb(colors.brand).into()),
                            )
                        })
                        .when(!waiting_permission && !busy && unread, |s| {
                            s.child(div().size(px(7.)).rounded_full().bg(rgb(colors.brand)))
                        })
                        .on_click(
                            cx.listener(move |this, _, window, cx| {
                                this.select_chat(&id, window, cx)
                            }),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .opacity(0.0)
                                .group_hover(chat_group, |s| s.opacity(1.0))
                                .child(
                                    Button::new(SharedString::from(format!(
                                        "chat-menu-{}",
                                        menu_id
                                    )))
                                    .icon(IconName::Ellipsis)
                                    .ghost()
                                    .small()
                                    .tooltip("Действия с чатом")
                                    .dropdown_menu(
                                        move |menu, _, _| {
                                            chat_menu(
                                                menu,
                                                owner.clone(),
                                                menu_id.clone(),
                                                pinned,
                                                archived,
                                            )
                                        },
                                    ),
                                ),
                        )
                        .context_menu(move |menu, _, _| {
                            chat_menu(
                                menu,
                                context_owner.clone(),
                                context_id.clone(),
                                pinned,
                                archived,
                            )
                        })
                        .into_any_element(),
                );
            }
        }
        out
    }

    pub(super) fn render_projects_popup(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = palette(cx);
        let query = self.search.read(cx).value().to_lowercase();
        let visible_chats = self.visible_project_chats(&query);
        let key_selected_id = if !visible_chats.is_empty() {
            Some(visible_chats[self.projects_selected % visible_chats.len()].clone())
        } else {
            None
        };
        let scroll_max = self.projects_scroll.max_offset();
        let scroll_view = self.projects_scroll.bounds().size;
        let scroll_off = self.projects_scroll.offset();
        let scrollbar = if scroll_max.y > px(1.0) && scroll_view.height > px(1.0) {
            let max_y = f32::from(scroll_max.y);
            let view_h = f32::from(scroll_view.height);
            let track_h = (view_h - 16.0).max(24.0);
            let thumb_h = ((view_h / (view_h + max_y)) * track_h).clamp(28.0, track_h);
            let progress = (-f32::from(scroll_off.y) / max_y).clamp(0.0, 1.0);
            let thumb_top = progress * (track_h - thumb_h);
            Some(
                div()
                    .absolute()
                    .top_2()
                    .bottom_2()
                    .right_1()
                    .w(px(5.))
                    .rounded_full()
                    .child(
                        div()
                            .mt(px(thumb_top))
                            .w(px(5.))
                            .h(px(thumb_h))
                            .rounded_full()
                            .bg(rgb(colors.border)),
                    ),
            )
        } else {
            None
        };
        let mut list = div()
            .id("project-tree")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.projects_scroll)
            .on_scroll(cx.listener(|_, _, _, cx| {
                cx.notify();
            }))
            .px_3()
            .pr_4()
            .pb_3()
            .flex()
            .flex_col()
            .gap_1();
        let current_chat_id = self.workspace.selected_chat.as_deref();
        let spinner = SPINNER_FRAMES[self.live_tick_frame % SPINNER_FRAMES.len()];
        let mut active_chats: Vec<(u8, String, String, String, String, Option<String>)> =
            Vec::new();
        let mut first_perm: Option<String> = None;
        let mut first_busy: Option<String> = None;
        let mut first_unread: Option<String> = None;
        let mut perm_count = 0usize;
        let mut busy_count = 0usize;
        let mut unread_count = 0usize;
        for chat in &self.workspace.chats {
            let Some(live) = self.agents.get(&chat.id) else {
                continue;
            };
            let is_perm = !live.permissions.is_empty();
            let is_busy = live.busy;
            let is_unread = live.unread;
            if !is_perm && !is_busy && !is_unread {
                continue;
            }
            let is_current = current_chat_id == Some(chat.id.as_str());
            if is_perm {
                perm_count += 1;
                if first_perm.is_none() || (!is_current && first_perm.as_deref() == current_chat_id)
                {
                    first_perm = Some(chat.id.clone());
                }
            }
            if is_busy {
                busy_count += 1;
                if first_busy.is_none() || (!is_current && first_busy.as_deref() == current_chat_id)
                {
                    first_busy = Some(chat.id.clone());
                }
            }
            if is_unread {
                unread_count += 1;
                if first_unread.is_none()
                    || (!is_current && first_unread.as_deref() == current_chat_id)
                {
                    first_unread = Some(chat.id.clone());
                }
            }
            let priority = if is_perm {
                0
            } else if is_busy {
                1
            } else {
                2
            };
            let project_name = self
                .workspace
                .projects
                .iter()
                .find(|p| p.id == chat.project_id)
                .map(|p| p.name.clone())
                .unwrap_or_default();
            let detail = if is_perm {
                live.permissions
                    .first()
                    .map(|p| p.title.clone())
                    .unwrap_or_else(|| "Ожидает подтверждения".into())
            } else if is_busy {
                let phase = if live.phase.trim().is_empty() {
                    "Работает…"
                } else {
                    live.phase.trim()
                };
                phase.to_owned()
            } else {
                "Есть новый ответ".into()
            };
            let elapsed = if is_busy || is_perm {
                live.turn_started_at
                    .map(|t| format_duration_short(t.elapsed()))
            } else {
                None
            };
            active_chats.push((
                priority,
                chat.id.clone(),
                chat.title.clone(),
                project_name,
                detail,
                elapsed,
            ));
        }
        active_chats.sort_by_key(|a| a.0);

        if !active_chats.is_empty() {
            let collapsed = self.projects_active_collapsed;
            let accent = if perm_count > 0 {
                colors.warning
            } else if busy_count > 0 {
                colors.brand
            } else {
                colors.green
            };
            let mut chips = div().flex().items_center().gap_1();
            if perm_count > 0
                && let Some(target_id) = first_perm
            {
                chips = chips.child(
                    div()
                        .id("active-chip-perm")
                        .px_2()
                        .py(px(1.))
                        .rounded_full()
                        .bg(rgb(colors.amber_bg))
                        .border_1()
                        .border_color(rgb(colors.warning))
                        .cursor_pointer()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(colors.warning))
                        .hover(|s| s.opacity(0.85))
                        .tooltip(|window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(
                                "Перейти к чату, ожидающему разрешения",
                            )
                            .build(window, cx)
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.select_chat(&target_id, window, cx);
                        }))
                        .child(format!("{perm_count} ждут")),
                );
            }
            if busy_count > 0
                && let Some(target_id) = first_busy
            {
                chips = chips.child(
                    div()
                        .id("active-chip-busy")
                        .px_2()
                        .py(px(1.))
                        .rounded_full()
                        .bg(rgb(colors.brand_soft))
                        .border_1()
                        .border_color(rgb(colors.brand))
                        .cursor_pointer()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(colors.brand))
                        .hover(|s| s.opacity(0.85))
                        .tooltip(|window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new("Перейти к работающему чату")
                                .build(window, cx)
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.select_chat(&target_id, window, cx);
                        }))
                        .child(format!("{busy_count} в работе")),
                );
            }
            if unread_count > 0
                && let Some(target_id) = first_unread
            {
                chips = chips.child(
                    div()
                        .id("active-chip-unread")
                        .px_2()
                        .py(px(1.))
                        .rounded_full()
                        .bg(rgb(colors.green_bg))
                        .border_1()
                        .border_color(rgb(colors.green))
                        .cursor_pointer()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(colors.green))
                        .hover(|s| s.opacity(0.85))
                        .tooltip(|window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(
                                "Перейти к чату с новым ответом",
                            )
                            .build(window, cx)
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.select_chat(&target_id, window, cx);
                        }))
                        .child(format!("{unread_count} новых")),
                );
            }

            let mut section = div()
                .mt_1()
                .mb_2()
                .rounded_xl()
                .overflow_hidden()
                .bg(rgb(colors.panel))
                .border_1()
                .border_color(rgb(colors.border_subtle))
                .flex()
                .flex_col()
                .child(
                    div()
                        .id("projects-active-header")
                        .px_2p5()
                        .py_1p5()
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .hover(|s| s.bg(rgb(colors.card)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.projects_active_collapsed = !this.projects_active_collapsed;
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .min_w_0()
                                .child(
                                    Icon::new(if collapsed {
                                        IconName::ChevronRight
                                    } else {
                                        IconName::ChevronDown
                                    })
                                    .size(px(13.))
                                    .text_color(rgb(colors.muted)),
                                )
                                .child(div().size(px(6.)).rounded_full().bg(rgb(accent)))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(colors.text))
                                        .child("Активные сейчас"),
                                ),
                        )
                        .child(chips),
                );

            if !collapsed {
                let overflow = active_chats.len().saturating_sub(6);
                let mut rows = div()
                    .px_1p5()
                    .pb_1p5()
                    .pt_1()
                    .border_t_1()
                    .border_color(rgb(colors.border_subtle))
                    .flex()
                    .flex_col()
                    .gap_1();
                for (priority, chat_id, title, project_name, detail, elapsed) in
                    active_chats.into_iter().take(6)
                {
                    let (glyph, glyph_color) = match priority {
                        0 => ("⚠", colors.warning),
                        1 => (spinner, colors.brand),
                        _ => ("●", colors.green),
                    };
                    let open_id = chat_id.clone();
                    let approve_id = chat_id.clone();
                    let deny_id = chat_id.clone();
                    let stop_id = chat_id.clone();
                    let is_current = current_chat_id == Some(chat_id.as_str());
                    let detail_text = match elapsed {
                        Some(el) => format!("{detail} · {el}"),
                        None => detail,
                    };
                    rows = rows.child(
                        div()
                            .id(SharedString::from(format!("active-chat-row-{chat_id}")))
                            .px_2()
                            .py_1p5()
                            .rounded_lg()
                            .cursor_pointer()
                            .when(is_current, |s| s.bg(rgb(colors.selected)))
                            .hover(|s| s.bg(rgb(colors.card)))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.select_chat(&open_id, window, cx);
                            }))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .items_start()
                                    .gap_2()
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .pt(px(1.))
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(rgb(glyph_color))
                                            .child(glyph),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .flex_col()
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap_1p5()
                                                    .min_w_0()
                                                    .child(
                                                        div()
                                                            .min_w_0()
                                                            .text_xs()
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .text_color(rgb(colors.text))
                                                            .text_ellipsis()
                                                            .child(title),
                                                    )
                                                    .when(!project_name.is_empty(), |r| {
                                                        r.child(
                                                            div()
                                                                .flex_shrink_0()
                                                                .px_1()
                                                                .rounded_sm()
                                                                .bg(rgb(colors.card))
                                                                .text_xs()
                                                                .text_color(rgb(colors.muted))
                                                                .child(project_name),
                                                        )
                                                    }),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(colors.muted))
                                                    .text_ellipsis()
                                                    .child(detail_text),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .when(priority == 0, |acts| {
                                        let aid = approve_id.clone();
                                        let did = deny_id.clone();
                                        acts.child(
                                            div()
                                                .id(SharedString::from(format!(
                                                    "active-perm-ok-{chat_id}"
                                                )))
                                                .px_1p5()
                                                .py(px(1.))
                                                .rounded_md()
                                                .bg(rgb(colors.green_bg))
                                                .border_1()
                                                .border_color(rgb(colors.green))
                                                .cursor_pointer()
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(rgb(colors.green))
                                                .hover(|s| s.opacity(0.85))
                                                .tooltip(|window, cx| {
                                                    gpui_kit::component::tooltip::Tooltip::new(
                                                        "Разрешить",
                                                    )
                                                    .build(window, cx)
                                                })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    this.answer_chat_permission(&aid, true, cx);
                                                }))
                                                .child("✓"),
                                        )
                                        .child(
                                            div()
                                                .id(SharedString::from(format!(
                                                    "active-perm-no-{chat_id}"
                                                )))
                                                .px_1p5()
                                                .py(px(1.))
                                                .rounded_md()
                                                .bg(rgb(colors.error_bg))
                                                .border_1()
                                                .border_color(rgb(colors.error_text))
                                                .cursor_pointer()
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(rgb(colors.error_text))
                                                .hover(|s| s.opacity(0.85))
                                                .tooltip(|window, cx| {
                                                    gpui_kit::component::tooltip::Tooltip::new(
                                                        "Отклонить",
                                                    )
                                                    .build(window, cx)
                                                })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    this.answer_chat_permission(&did, false, cx);
                                                }))
                                                .child("×"),
                                        )
                                    })
                                    .when(priority == 1, |acts| {
                                        acts.child(
                                            div()
                                                .id(SharedString::from(format!(
                                                    "active-stop-{chat_id}"
                                                )))
                                                .px_1p5()
                                                .py(px(1.))
                                                .rounded_md()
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
                                    }),
                            ),
                    );
                }
                if overflow > 0 {
                    rows = rows.child(
                        div()
                            .px_2()
                            .pt_0p5()
                            .text_xs()
                            .text_color(rgb(colors.muted))
                            .child(format!("Ещё {overflow} активных…")),
                    );
                }
                section = section.child(rows);
            }

            list = list.child(section);
        }
        let pinned_projects: Vec<Project> = self
            .workspace
            .projects
            .iter()
            .filter(|p| p.pinned)
            .cloned()
            .collect();
        if !pinned_projects.is_empty() {
            let mut pinned_rows = Vec::new();
            let mut visible_pinned_count = 0usize;
            for project in pinned_projects {
                let rows = self.render_sidebar_project(
                    project,
                    &query,
                    key_selected_id.as_deref(),
                    colors,
                    cx,
                );
                if !rows.is_empty() {
                    visible_pinned_count += 1;
                    pinned_rows.extend(rows);
                }
            }
            if !pinned_rows.is_empty() {
                list = list.child(
                    div()
                        .mt_2()
                        .mb_1()
                        .px_2()
                        .py_1()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .text_color(rgb(colors.muted))
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("ЗАКРЕПЛЁННЫЕ")
                        .child(
                            div()
                                .px_1p5()
                                .rounded_full()
                                .bg(rgb(colors.card))
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(colors.muted))
                                .child(visible_pinned_count.to_string()),
                        ),
                );
                for row in pinned_rows {
                    list = list.child(row);
                }
            }
        }
        let groups: Vec<_> = std::iter::once(None)
            .chain(self.workspace.groups.iter().cloned().map(Some))
            .collect();
        for group in groups {
            let group_id = group.as_ref().map(|g| g.id.clone());
            let destination = group_id.clone();
            let count = self
                .workspace
                .projects
                .iter()
                .filter(|p| !p.pinned && p.group_id == group_id)
                .count();
            let label = group
                .as_ref()
                .map(|g| g.name.to_uppercase())
                .unwrap_or_else(|| "ПРОЕКТЫ".into());
            let collapsed = group
                .as_ref()
                .map(|g| g.collapsed)
                .unwrap_or(self.workspace.root_group_collapsed);
            let toggle = group_id.clone();
            let rename = group_id.clone();
            let group_hover_id = SharedString::from(format!(
                "sidebar-grp-{}",
                group_id.as_deref().unwrap_or("root")
            ));
            let has_groups = !self.workspace.groups.is_empty();
            list = list.child(
                div()
                    .id(SharedString::from(format!(
                        "group-area-{}",
                        group_id.as_deref().unwrap_or("root")
                    )))
                    .group(group_hover_id.clone())
                    .mt_2p5()
                    .mb_0p5()
                    .rounded_lg()
                    .flex()
                    .items_center()
                    .gap_1()
                    .when(has_groups, |s| {
                        s.tooltip(|window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(
                                "Перетащите проект сюда, чтобы сменить группу",
                            )
                            .build(window, cx)
                        })
                    })
                    .drag_over::<DraggedProject>(move |s, _, _, _| {
                        s.bg(rgb(colors.brand_soft))
                            .border_1()
                            .border_color(rgb(colors.brand))
                    })
                    .on_drop(cx.listener(move |this, drag: &DraggedProject, _, cx| {
                        this.move_to_group(&drag.id, destination.clone(), cx)
                    }))
                    .child(
                        div()
                            .id(SharedString::from(format!(
                                "group-toggle-{}",
                                group_id.as_deref().unwrap_or("root")
                            )))
                            .flex_1()
                            .px_2()
                            .py_1p5()
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .text_color(rgb(colors.muted))
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(
                                Icon::new(if collapsed {
                                    IconName::ChevronRight
                                } else {
                                    IconName::ChevronDown
                                })
                                .size(px(12.)),
                            )
                            .child(label)
                            .child(
                                div()
                                    .px_1p5()
                                    .rounded_full()
                                    .bg(rgb(colors.card))
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(colors.muted))
                                    .child(count.to_string()),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(target_id) = toggle.as_ref() {
                                    if let Some(g) = this
                                        .workspace
                                        .groups
                                        .iter_mut()
                                        .find(|g| &g.id == target_id)
                                    {
                                        g.collapsed = !g.collapsed;
                                        this.dirty = true;
                                    }
                                } else {
                                    this.workspace.root_group_collapsed =
                                        !this.workspace.root_group_collapsed;
                                    this.dirty = true;
                                }
                                cx.notify();
                            })),
                    )
                    .when(rename.is_some(), |s| {
                        let gid = rename.clone().unwrap_or_default();
                        let rename_gid = gid.clone();
                        let delete_gid = gid.clone();
                        let g_owner = cx.entity().downgrade();
                        s.child(
                            div()
                                .flex_shrink_0()
                                .opacity(0.0)
                                .group_hover(group_hover_id, |el| el.opacity(1.0))
                                .child(
                                    Button::new(SharedString::from(format!("rename-group-{gid}")))
                                        .icon(IconName::Ellipsis)
                                        .ghost()
                                        .small()
                                        .dropdown_menu(move |menu, _, _| {
                                            let r_owner = g_owner.clone();
                                            let d_owner = g_owner.clone();
                                            let r_id = rename_gid.clone();
                                            let d_id = delete_gid.clone();
                                            menu.item(
                                                PopupMenuItem::new("Переименовать группу…")
                                                    .icon(IconName::Pencil)
                                                    .on_click(move |_, window, cx| {
                                                        let _ = r_owner.update(cx, |this, cx| {
                                                            this.edit(
                                                                EditKind::Group(Some(r_id.clone())),
                                                                window,
                                                                cx,
                                                            )
                                                        });
                                                    }),
                                            )
                                            .separator()
                                            .item(
                                                PopupMenuItem::new("Удалить группу…")
                                                    .icon(IconName::Trash)
                                                    .on_click(move |_, window, cx| {
                                                        let _ = d_owner.update(cx, |this, cx| {
                                                            this.confirm_delete_group(
                                                                &d_id, window, cx,
                                                            )
                                                        });
                                                    }),
                                            )
                                        }),
                                ),
                        )
                    }),
            );
            if collapsed && query.is_empty() {
                continue;
            }
            for project in self
                .workspace
                .projects
                .clone()
                .into_iter()
                .filter(|p| !p.pinned && p.group_id == group_id)
            {
                for row in self.render_sidebar_project(
                    project,
                    &query,
                    key_selected_id.as_deref(),
                    colors,
                    cx,
                ) {
                    list = list.child(row);
                }
            }
        }
        if self.workspace.projects.is_empty() {
            list = list.child(
                div()
                    .p_3()
                    .mt_4()
                    .text_color(rgb(colors.muted))
                    .text_sm()
                    .child("Добавьте первую папку — Quasar соберёт её в проект."),
            );
        }
        let archived_count = self.workspace.chats.iter().filter(|c| c.archived).count();
        let show_archived = self.workspace.show_archived;
        let menu_owner = cx.entity().downgrade();
        let project_count = self.workspace.projects.len();
        let (save_dot, save_label) = if self.storage_failed {
            (colors.error_text, "Ошибка хранилища")
        } else if !self.loaded {
            (colors.warning, "Открываем…")
        } else if self.dirty || self.revision > self.saved_revision {
            (colors.warning, "Сохраняем…")
        } else {
            (colors.green, "Сохранено")
        };
        div()
            .id("projects-popup-backdrop")
            .occlude()
            .absolute()
            .inset_0()
            .bg(rgba(0x00000099))
            .flex()
            .justify_center()
            .items_start()
            .pt(px(68.))
            .px_6()
            .pb_8()
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, window, cx| {
                this.close_projects_popup(window, cx);
            }))
            .child(
                div()
                    .id("projects-popup-dialog")
                    .occlude()
                    .w(px(560.))
                    .max_w_full()
                    .h(px(620.))
                    .max_h_full()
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
                    .child(
                        div()
                            .h(px(46.))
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
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(img("quasar.png").size(px(20.)))
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(colors.text))
                                            .child("Проекты и чаты"),
                                    )
                                    .child(
                                        div()
                                            .px_1p5()
                                            .rounded_full()
                                            .bg(rgb(colors.card))
                                            .border_1()
                                            .border_color(rgb(colors.border_subtle))
                                            .text_xs()
                                            .text_color(rgb(colors.muted))
                                            .child(project_count.to_string()),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        Button::new("open-overview-from-projects")
                                            .label("Обзор")
                                            .ghost()
                                            .small()
                                            .tooltip("Открыть главную страницу (Ctrl+Shift+H)")
                                            .disabled(!self.loaded)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.open_overview(window, cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("new-chat-global")
                                            .icon(IconName::SquarePen)
                                            .ghost()
                                            .small()
                                            .tooltip("Новый чат (Ctrl+N)")
                                            .disabled(!self.loaded)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.new_chat_in_active_project(window, cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("close-projects-popup")
                                            .label("Esc")
                                            .ghost()
                                            .small()
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.close_projects_popup(window, cx);
                                            })),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .px_3()
                            .pt_3()
                            .pb_2()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .child(div().flex_1().min_w_0().child(Input::new(&self.search)))
                            .child(
                                Button::new("sidebar-create-menu")
                                    .icon(IconName::Plus)
                                    .ghost()
                                    .small()
                                    .tooltip("Создать чат, проект, группу или импортировать")
                                    .disabled(!self.loaded)
                                    .dropdown_menu(move |mut menu, _, _| {
                                        let o1 = menu_owner.clone();
                                        let o2 = menu_owner.clone();
                                        let o3 = menu_owner.clone();
                                        let o4 = menu_owner.clone();
                                        let o5 = menu_owner.clone();
                                        let o6 = menu_owner.clone();
                                        menu = menu
                                            .item(
                                                PopupMenuItem::new("Новый чат")
                                                    .icon(IconName::SquarePen)
                                                    .on_click(move |_, window, cx| {
                                                        let _ = o1.update(cx, |this, cx| {
                                                            this.new_chat_in_active_project(
                                                                window, cx,
                                                            );
                                                        });
                                                    }),
                                            )
                                            .item(
                                                PopupMenuItem::new("Быстрый чат без проекта")
                                                    .icon(IconName::Plus)
                                                    .on_click(move |_, window, cx| {
                                                        let _ = o2.update(cx, |this, cx| {
                                                            this.new_quick_chat(window, cx);
                                                        });
                                                    }),
                                            )
                                            .separator()
                                            .item(
                                                PopupMenuItem::new("Новый проект…")
                                                    .icon(IconName::FolderPlus)
                                                    .on_click(move |_, window, cx| {
                                                        let _ = o3.update(cx, |this, cx| {
                                                            this.edit(
                                                                EditKind::Project(None),
                                                                window,
                                                                cx,
                                                            );
                                                        });
                                                    }),
                                            )
                                            .item(
                                                PopupMenuItem::new("Новая группа…")
                                                    .icon(IconName::Layers)
                                                    .on_click(move |_, window, cx| {
                                                        let _ = o4.update(cx, |this, cx| {
                                                            this.edit(
                                                                EditKind::Group(None),
                                                                window,
                                                                cx,
                                                            );
                                                        });
                                                    }),
                                            )
                                            .separator()
                                            .item(
                                                PopupMenuItem::new("Импорт чатов из Codex…")
                                                    .icon(IconName::FolderOpen)
                                                    .on_click(move |_, window, cx| {
                                                        let _ = o5.update(cx, |this, cx| {
                                                            this.open_codex_import(window, cx);
                                                        });
                                                    }),
                                            );
                                        if archived_count > 0 {
                                            menu = menu.separator().item(
                                                PopupMenuItem::new(if show_archived {
                                                    format!("Скрыть архивные ({archived_count})")
                                                } else {
                                                    format!("Показать архивные ({archived_count})")
                                                })
                                                .icon(IconName::Folder)
                                                .on_click(move |_, _, cx| {
                                                    let _ = o6.update(cx, |this, cx| {
                                                        this.workspace.show_archived =
                                                            !this.workspace.show_archived;
                                                        this.save();
                                                        cx.notify();
                                                    });
                                                }),
                                            );
                                        }
                                        menu
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .overflow_hidden()
                            .child(list)
                            .children(scrollbar),
                    )
                    .child(
                        div()
                            .px_4()
                            .py_2()
                            .bg(rgb(colors.panel))
                            .border_t_1()
                            .border_color(rgb(colors.border_subtle))
                            .text_xs()
                            .text_color(rgb(colors.muted))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(div().size(px(6.)).rounded_full().bg(rgb(save_dot)))
                                    .child(save_label),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_3()
                                    .child("↑↓ — выбор · Enter — открыть · Esc — закрыть")
                                    .child(
                                        div()
                                            .id("projects-open-shortcuts")
                                            .cursor_pointer()
                                            .hover(|s| s.text_color(rgb(colors.text)))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.projects_popup_open = false;
                                                this.shortcuts_open = true;
                                                cx.notify();
                                            }))
                                            .child("? — хоткеи"),
                                    )
                                    .child(chat::version_badge("sidebar-version-badge", colors)),
                            ),
                    )
                    .with_animation(
                        "projects-popup-enter",
                        Animation::new(Duration::from_millis(160)).with_easing(ease_out_quint()),
                        |el, delta| el.opacity(0.35 + 0.65 * delta).mt(px((1.0 - delta) * 10.0)),
                    ),
            )
            .into_any_element()
    }
}
