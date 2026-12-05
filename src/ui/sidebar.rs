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
    menu
}
fn chat_menu(menu: PopupMenu, owner: WeakEntity<Shell>, id: String) -> PopupMenu {
    let rename_owner = owner.clone();
    let rename_id = id.clone();
    menu.item(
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
                            .id(SharedString::from(format!("group-toggle-{}", label)))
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
                        s.child(
                            Button::new(SharedString::from(format!(
                                "rename-group-{}",
                                rename.as_deref().unwrap_or_default()
                            )))
                            .icon(IconName::Ellipsis)
                            .ghost()
                            .small()
                            .on_click(cx.listener(
                                move |this, _, window, cx| {
                                    this.edit(EditKind::Group(rename.clone()), window, cx)
                                },
                            )),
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
                let chats: Vec<_> = self
                    .workspace
                    .chats
                    .iter()
                    .filter(|c| c.project_id == project.id)
                    .cloned()
                    .collect();
                let project_match = project.name.to_lowercase().contains(&query);
                if !query.is_empty()
                    && !project_match
                    && !chats
                        .iter()
                        .any(|c| c.title.to_lowercase().contains(&query))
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
                    for chat in chats.iter().rev().filter(|c| {
                        query.is_empty() || project_match || c.title.to_lowercase().contains(&query)
                    }) {
                        let id = chat.id.clone();
                        let menu_id = id.clone();
                        let context_id = id.clone();
                        let owner = cx.entity().downgrade();
                        let context_owner = owner.clone();
                        let selected = self.workspace.selected_chat.as_ref() == Some(&id);
                        let busy = self.agents.get(&id).is_some_and(|a| a.busy);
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
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_size(px(13.))
                                        .text_ellipsis()
                                        .child(chat.title.clone()),
                                )
                                .when(busy, |s| {
                                    s.child(
                                        div().size(px(6.)).rounded_full().bg(rgb(colors.accent)),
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
                                            chat_menu(menu, owner.clone(), menu_id.clone())
                                        },
                                    ),
                                )
                                .context_menu(move |menu, _, _| {
                                    chat_menu(menu, context_owner.clone(), context_id.clone())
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
        div()
            .w(px(294.))
            .h_full()
            .flex_shrink_0()
            .bg(rgb(colors.panel))
            .border_r_1()
            .border_color(rgb(colors.border))
            .flex()
            .flex_col()
            .child(
                div()
                    .px_5()
                    .pt_5()
                    .pb_4()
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
                div().px_4().pb_3().child(
                    Button::new("new-chat-global")
                        .icon(IconName::SquarePen)
                        .label("Новый чат")
                        .ghost()
                        .w_full()
                        .disabled(!self.loaded)
                        .on_click(cx.listener(|this, _, window, cx| {
                            let project = this
                                .workspace
                                .selected_chat
                                .as_ref()
                                .and_then(|id| this.workspace.chats.iter().find(|c| &c.id == id))
                                .map(|c| c.project_id.clone())
                                .or_else(|| this.workspace.projects.first().map(|p| p.id.clone()));
                            if let Some(id) = project {
                                this.new_chat(&id, window, cx);
                            } else {
                                this.edit(EditKind::Project(None), window, cx);
                            }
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
                    .gap_2()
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
                    ),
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
            )
            .into_any_element()
    }
}
