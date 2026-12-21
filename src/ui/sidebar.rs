use super::*;
use gpui_kit::assets::IconName;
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
    fn move_to_group(&mut self, id: &str, group: Option<String>, cx: &mut Context<Self>) {
        match self.workspace.move_project(id, group.clone()) {
            Ok(()) => {
                if let Some(g) = self
                    .workspace
                    .groups
                    .iter_mut()
                    .find(|g| Some(&g.id) == group.as_ref())
                {
                    g.collapsed = false;
                }
                self.save();
            }
            Err(error) => self.error = Some(error.to_string()),
        }
        cx.notify();
    }
    pub(super) fn render_sidebar(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = palette(cx);
        let query = self.search.read(cx).value().to_lowercase();
        let mut list = div()
            .id("project-tree")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_3()
            .pb_4()
            .flex()
            .flex_col()
            .gap_1();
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
                .filter(|p| p.group_id == group_id)
                .count();
            let label = group
                .as_ref()
                .map(|g| g.name.clone())
                .unwrap_or("Проекты".into());
            let collapsed = group.as_ref().is_some_and(|g| g.collapsed);
            let toggle = group_id.clone();
            let rename = group_id.clone();
            list = list.child(
                div()
                    .id(SharedString::from(format!(
                        "group-area-{}",
                        group_id.as_deref().unwrap_or("root")
                    )))
                    .mt_3()
                    .mb_1()
                    .rounded_lg()
                    .flex()
                    .items_center()
                    .gap_1()
                    .drag_over::<DraggedProject>(move |s, _, _, _| {
                        s.bg(rgb(colors.selected))
                            .border_1()
                            .border_color(rgb(colors.accent))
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
                            .py_2()
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .gap_2()
                            .text_color(rgb(colors.muted))
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .child(
                                Icon::new(if collapsed {
                                    IconName::ChevronRight
                                } else {
                                    IconName::ChevronDown
                                })
                                .size(px(13.)),
                            )
                            .child(label)
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(colors.muted))
                                    .child(count.to_string()),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(g) = this
                                    .workspace
                                    .groups
                                    .iter_mut()
                                    .find(|g| Some(&g.id) == toggle.as_ref())
                                {
                                    g.collapsed = !g.collapsed;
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
                                                    this.confirm_delete_group(&d_id, window, cx)
                                                });
                                            }),
                                    )
                                }),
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
                .filter(|p| p.group_id == group_id)
            {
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
                let project_match = project.name.to_lowercase().contains(&query);
                if !query.is_empty()
                    && !project_match
                    && !chats
                        .iter()
                        .any(|c| self.workspace.chat_matches_query(c, &query))
                {
                    continue;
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
                list = list.child(
                    div()
                        .id(SharedString::from(format!("project-row-{}", project.id)))
                        .flex()
                        .items_center()
                        .gap_1()
                        .rounded_lg()
                        .when(active, |s| s.bg(rgb(colors.selected)))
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
                                .py_2()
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
                                    .size(px(18.))
                                    .text_color(rgb(
                                        if active { colors.accent } else { colors.muted },
                                    )),
                                )
                                .child(div().text_ellipsis().child(project.name.clone()))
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
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.new_chat(&create, window, cx)
                                })),
                        ),
                );
                if !project.collapsed || !query.is_empty() {
                    for chat in chats.iter().filter(|c| {
                        query.is_empty()
                            || project_match
                            || self.workspace.chat_matches_query(c, &query)
                    }) {
                        let id = chat.id.clone();
                        let menu_id = id.clone();
                        let context_id = id.clone();
                        let owner = cx.entity().downgrade();
                        let context_owner = owner.clone();
                        let selected = self.workspace.selected_chat.as_ref() == Some(&id);
                        let live = self.agents.get(&id);
                        let busy = live.is_some_and(|a| a.busy);
                        let waiting_permission = live.is_some_and(|a| !a.permissions.is_empty());
                        let unread = live.is_some_and(|a| a.unread);
                        let queued = live.map(|a| a.queued_prompts.len()).unwrap_or(0);
                        let pinned = chat.pinned;
                        let archived = chat.archived;
                        let snippet =
                            if !query.is_empty() && !chat.title.to_lowercase().contains(&query) {
                                self.workspace.chat_match_snippet(&id, &query)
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
                            title_col = title_col.child(
                                div().text_xs().text_color(rgb(colors.muted)).child("архив"),
                            );
                        }
                        list = list.child(
                            div()
                                .id(SharedString::from(format!("chat-{}", id)))
                                .ml_5()
                                .rounded_lg()
                                .px_3()
                                .py_2()
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .gap_2()
                                .when(selected, |s| {
                                    s.bg(rgb(colors.card)).text_color(rgb(colors.text))
                                })
                                .when(!selected, |s| s.text_color(rgb(colors.muted)))
                                .hover(|s| s.bg(rgb(colors.card)))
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
                                            .color(rgb(colors.warning).into()),
                                    )
                                })
                                .when(!waiting_permission && !busy && unread, |s| {
                                    s.child(
                                        div()
                                            .size(px(7.))
                                            .rounded_full()
                                            .border_1()
                                            .border_color(rgb(colors.accent))
                                            .bg(rgb(colors.selected)),
                                    )
                                })
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.select_chat(&id, window, cx)
                                }))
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
                                )
                                .context_menu(move |menu, _, _| {
                                    chat_menu(
                                        menu,
                                        context_owner.clone(),
                                        context_id.clone(),
                                        pinned,
                                        archived,
                                    )
                                }),
                        );
                    }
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
        let sidebar_width = self.workspace.clamped_sidebar_width();
        div()
            .flex()
            .h_full()
            .flex_shrink_0()
            .child(
                div()
                    .w(px(sidebar_width))
                    .h_full()
                    .flex_shrink_0()
                    .bg(rgb(colors.panel))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .px_5()
                            .pt_5()
                            .pb_4()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_3()
                                    .child(img("quasar.png").size(px(34.)))
                                    .child(
                                        div()
                                            .text_size(px(23.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .child("Quasar"),
                                    ),
                            )
                            .child(
                                Button::new("open-command-palette")
                                    .label("Ctrl+K")
                                    .ghost()
                                    .small()
                                    .tooltip("Палитра команд (Ctrl+K)")
                                    .disabled(!self.loaded)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_palette(window, cx);
                                    })),
                            ),
                    )
                    .child(
                        div().px_4().pb_3().child(
                            Button::new("new-chat-global")
                                .icon(IconName::SquarePen)
                                .label("Новый чат")
                                .ghost()
                                .w_full()
                                .disabled(!self.loaded)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.new_chat_in_active_project(window, cx);
                                })),
                        ),
                    )
                    .child(div().px_4().pb_2().child(Input::new(&self.search)))
                    .child(
                        div()
                            .px_4()
                            .pt_2()
                            .pb_1()
                            .flex()
                            .flex_wrap()
                            .gap_1()
                            .child(
                                Button::new("create-quick-chat")
                                    .icon(IconName::Plus)
                                    .label("Чат")
                                    .ghost()
                                    .small()
                                    .tooltip("Создать быстрый чат без проекта")
                                    .disabled(!self.loaded)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.new_quick_chat(window, cx)
                                    })),
                            )
                            .child(
                                Button::new("create-project")
                                    .icon(IconName::FolderPlus)
                                    .label("Проект")
                                    .ghost()
                                    .small()
                                    .disabled(!self.loaded)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.edit(EditKind::Project(None), window, cx)
                                    })),
                            )
                            .child(
                                Button::new("create-group")
                                    .icon(IconName::Layers)
                                    .label("Группа")
                                    .ghost()
                                    .small()
                                    .disabled(!self.loaded)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.edit(EditKind::Group(None), window, cx)
                                    })),
                            )
                            .child(
                                Button::new("import-codex")
                                    .icon(IconName::FolderOpen)
                                    .label("Импорт")
                                    .ghost()
                                    .small()
                                    .tooltip("Импортировать чаты из Codex")
                                    .disabled(!self.loaded)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_codex_import(window, cx)
                                    })),
                            )
                            .when(archived_count > 0, |s| {
                                s.child(
                                    Button::new("toggle-archived")
                                        .label(if self.workspace.show_archived {
                                            format!("Скрыть архив ({archived_count})")
                                        } else {
                                            format!("Архив ({archived_count})")
                                        })
                                        .ghost()
                                        .small()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.workspace.show_archived =
                                                !this.workspace.show_archived;
                                            this.save();
                                            cx.notify();
                                        })),
                                )
                            }),
                    )
                    .child(list)
                    .child(
                        div()
                            .px_5()
                            .py_3()
                            .border_t_1()
                            .border_color(rgb(colors.border))
                            .text_xs()
                            .text_color(rgb(colors.muted))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(if self.storage_failed {
                                        "Ошибка хранилища"
                                    } else if !self.loaded {
                                        "Открываем данные…"
                                    } else if self.dirty || self.revision > self.saved_revision {
                                        "Сохраняем…"
                                    } else {
                                        "Всё сохранено"
                                    })
                                    .child(chat::version_badge("sidebar-version-badge", colors)),
                            )
                            .when(!self.workspace.groups.is_empty(), |s| {
                                s.child("Перетащите проект в нужную группу")
                            }),
                    ),
            )
            .child(
                div()
                    .id("sidebar-resize-handle")
                    .w(px(5.))
                    .h_full()
                    .flex_shrink_0()
                    .cursor_col_resize()
                    .border_r_1()
                    .border_color(rgb(if self.resizing_sidebar {
                        colors.accent
                    } else {
                        colors.border
                    }))
                    .hover(|s| s.border_color(rgb(colors.accent)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.resizing_sidebar = true;
                            cx.notify();
                        }),
                    ),
            )
            .into_any_element()
    }
}
