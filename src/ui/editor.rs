use super::*;
use gpui_kit::assets::IconName;

impl Editor {
    fn folders(&self) -> &[String] {
        if self.remote {
            &self.remote_folders
        } else {
            &self.local_folders
        }
    }
    fn folders_mut(&mut self) -> &mut Vec<String> {
        if self.remote {
            &mut self.remote_folders
        } else {
            &mut self.local_folders
        }
    }
}

impl Shell {
    pub(super) fn edit(&mut self, kind: EditKind, window: &mut Window, cx: &mut Context<Self>) {
        let (
            mut name,
            mut host,
            mut folders,
            mut group,
            mut default_model,
            mut default_mode,
            mut starter_prompt,
        ) = (
            String::new(),
            String::new(),
            Vec::new(),
            None,
            String::new(),
            None,
            String::new(),
        );
        match &kind {
            EditKind::Group(Some(id)) => {
                if let Some(g) = self.workspace.groups.iter().find(|g| &g.id == id) {
                    name = g.name.clone();
                }
            }
            EditKind::Project(Some(id)) => {
                if let Some(p) = self.workspace.projects.iter().find(|p| &p.id == id) {
                    name = p.name.clone();
                    host = p.ssh_host.clone().unwrap_or_default();
                    folders = p.folders.clone();
                    group = p.group_id.clone();
                    default_model = p.default_model.clone().unwrap_or_default();
                    default_mode = p.default_mode.clone();
                    starter_prompt = p.starter_prompt.clone();
                }
            }
            EditKind::Chat(id) => {
                if let Some(c) = self.workspace.chats.iter().find(|c| &c.id == id) {
                    name = c.title.clone();
                }
            }
            _ => {}
        }
        let remote = !host.is_empty();
        let name = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Например, Рабочий сайт")
                .default_value(name)
        });
        let host = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("SSH alias или user@host")
                .default_value(host)
        });
        let remote_path = cx.new(|cx| InputState::new(window, cx).placeholder("/srv/my-project"));
        let group_name =
            cx.new(|cx| InputState::new(window, cx).placeholder("Название новой группы"));
        let default_model = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Например, gemini-3-pro-high (необязательно)")
                .default_value(default_model)
        });
        let starter_prompt = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Стартовая инструкция / черновик для новых чатов")
                .default_value(starter_prompt)
        });
        cx.subscribe_in(&name, window, |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { shift: false, .. }) {
                this.save_editor(window, cx);
            }
        })
        .detach();
        name.update(cx, |state, cx| state.focus(window, cx));
        self.editor = Some(Editor {
            kind,
            name,
            host,
            remote_path,
            group_name,
            default_model,
            default_mode,
            starter_prompt,
            local_folders: if remote { vec![] } else { folders.clone() },
            remote_folders: if remote { folders } else { vec![] },
            remote,
            group,
            new_group: false,
            error: None,
        });
        cx.notify();
    }

    fn choose_editor_folders(&mut self, cx: &mut Context<Self>) {
        if self.folder_rx.is_some() {
            return;
        }
        let Some(editor) = &self.editor else {
            return;
        };
        let (tx, rx) = mpsc::channel();
        self.folder_rx = Some((editor.name.entity_id(), rx));
        let wakeup = self.wakeup.clone();
        std::thread::spawn(move || {
            let _ = tx.send(
                rfd::FileDialog::new()
                    .set_title("Добавить папки в Quasar")
                    .pick_folders(),
            );
            wakeup();
        });
        cx.notify();
    }

    pub(super) fn add_editor_folders(
        &mut self,
        folders: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = &mut self.editor else {
            return;
        };
        let mut added = Vec::new();
        for path in folders {
            if !editor.remote && !std::path::Path::new(&path).is_dir() {
                editor.error = Some(format!("Это не папка: {path}"));
                continue;
            }
            if editor.remote && !path.starts_with('/') {
                editor.error = Some("Путь на сервере должен начинаться с /".into());
                continue;
            }
            if !editor.folders().iter().any(|f| {
                if editor.remote {
                    f == &path
                } else {
                    f.eq_ignore_ascii_case(&path)
                }
            }) {
                added.push(path);
            }
        }
        if editor.name.read(cx).value().trim().is_empty()
            && let Some(path) = added.first()
        {
            let name = folder_label(path);
            editor
                .name
                .update(cx, |state, cx| state.set_value(name, window, cx));
        }
        editor.folders_mut().extend(added);
        cx.notify();
    }

    fn add_remote_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &self.editor else {
            return;
        };
        let path = editor.remote_path.read(cx).value().trim().to_owned();
        if path.is_empty() {
            return;
        }
        self.add_editor_folders(vec![path], window, cx);
        if let Some(editor) = &self.editor {
            editor
                .remote_path
                .update(cx, |state, cx| state.set_value("", window, cx));
        }
    }

    fn create_editor_group(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = &self.editor else {
            return;
        };
        let name = editor.group_name.read(cx).value().to_string();
        match self.workspace.add_group(&name) {
            Ok(id) => {
                if let Some(editor) = &mut self.editor {
                    editor.group = Some(id);
                    editor.new_group = false;
                    editor.error = None;
                }
                self.save();
            }
            Err(error) => {
                if let Some(editor) = &mut self.editor {
                    editor.error = Some(error.to_string());
                }
            }
        }
        cx.notify();
    }

    fn save_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &self.editor else {
            return;
        };
        let name = editor.name.read(cx).value().to_string();
        let folders = editor.folders().to_vec();
        let host = editor.host.read(cx).value().trim().to_owned();
        let group = editor.group.clone();
        let default_model = {
            let v = editor.default_model.read(cx).value().trim().to_owned();
            if v.is_empty() { None } else { Some(v) }
        };
        let default_mode = editor.default_mode.clone();
        let starter_prompt = editor.starter_prompt.read(cx).value().trim().to_owned();
        let remote = editor.remote;
        let kind = editor.kind.clone();
        let mut next = self.workspace.clone();
        let result: anyhow::Result<()> = (|| {
            match kind {
                EditKind::Group(Some(id)) => {
                    let name = valid_name(&name)?;
                    next.groups
                        .iter_mut()
                        .find(|g| g.id == id)
                        .ok_or_else(|| anyhow::anyhow!("Группа не найдена"))?
                        .name = name;
                }
                EditKind::Group(None) => {
                    next.add_group(&name)?;
                }
                EditKind::Chat(id) => {
                    next.rename_chat(&id, &name)?;
                }
                EditKind::Project(existing) => {
                    let added = if remote {
                        next.add_remote_project(&name, folders, group, &host)?
                    } else {
                        next.add_project(&name, folders, group)?
                    };
                    if let Some(id) = existing {
                        let new = next
                            .projects
                            .pop()
                            .ok_or_else(|| anyhow::anyhow!("Проект не создан"))?;
                        let old = next
                            .projects
                            .iter_mut()
                            .find(|p| p.id == id)
                            .ok_or_else(|| anyhow::anyhow!("Проект не найден"))?;
                        old.name = new.name;
                        old.group_id = new.group_id;
                        old.folders = new.folders;
                        old.ssh_host = new.ssh_host;
                        old.default_model = default_model;
                        old.default_mode = default_mode;
                        old.starter_prompt = starter_prompt;
                    } else {
                        if let Some(p) = next.projects.iter_mut().find(|p| p.id == added) {
                            p.default_model = default_model;
                            p.default_mode = default_mode;
                            p.starter_prompt = starter_prompt;
                        }
                        next.add_chat(&added)?;
                    }
                }
            }
            next.validate()?;
            Ok(())
        })();
        match result {
            Ok(()) => {
                self.workspace = next;
                self.editor = None;
                self.save();
                if let Some(id) = self.workspace.selected_chat.clone() {
                    self.select_chat(&id, window, cx);
                }
            }
            Err(error) => {
                if let Some(editor) = &mut self.editor {
                    editor.error = Some(error.to_string());
                }
            }
        }
        cx.notify();
    }

    pub(super) fn render_editor(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = palette(cx);
        let Some(editor) = &self.editor else {
            return div().into_any_element();
        };
        let is_project = matches!(editor.kind, EditKind::Project(_));
        let is_new = matches!(editor.kind, EditKind::Project(None));
        let title = match editor.kind {
            EditKind::Project(None) => "Создать проект",
            EditKind::Project(Some(_)) => "Настройки проекта",
            EditKind::Group(None) => "Новая группа",
            EditKind::Group(Some(_)) => "Название группы",
            EditKind::Chat(_) => "Название чата",
        };
        let remote = editor.remote;
        let mut body = div()
            .flex()
            .flex_col()
            .gap_5()
            .p_6()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .size(px(42.))
                            .rounded_xl()
                            .bg(rgb(colors.selected))
                            .text_color(rgb(colors.accent))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                Icon::new(if is_project {
                                    IconName::Folder
                                } else {
                                    IconName::Layers
                                })
                                .size(px(22.)),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_size(px(20.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(title),
                            )
                            .when(is_project, |s| {
                                s.child(
                                    div()
                                        .text_sm()
                                        .text_color(rgb(colors.muted))
                                        .child("Папки и чаты в одном месте"),
                                )
                            }),
                    )
                    .child(
                        Button::new("close-editor")
                            .icon(IconName::X)
                            .ghost()
                            .small()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.editor = None;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(field_label("Название", colors))
                    .child(Input::new(&editor.name)),
            );
        if is_project {
            let mut segment = div().p_1().rounded_lg().bg(rgb(colors.bg)).flex().gap_1();
            for (id, label, is_remote, icon) in [
                ("local", "Компьютер", false, IconName::Monitor),
                ("remote", "SSH сервер", true, IconName::Server),
            ] {
                segment = segment.child(
                    Button::new(id)
                        .label(label)
                        .icon(icon)
                        .ghost()
                        .selected(remote == is_remote)
                        .flex_1()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(e) = &mut this.editor {
                                e.remote = is_remote;
                                e.error = None;
                            }
                            cx.notify();
                        })),
                );
            }
            body = body.child(segment);
            if remote {
                body = body.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(field_label("Подключение", colors))
                        .child(Input::new(&editor.host))
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(colors.muted))
                                .child("Ключи и настройки из вашего SSH config"),
                        ),
                );
            }
            let count = editor.folders().len();
            let mut folder_section = div().flex().flex_col().gap_2().child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(field_label(&format!("Папки · {count}"), colors))
                    .when(!remote && count > 0, |s| {
                        s.child(
                            Button::new("add-folder-top")
                                .icon(IconName::Plus)
                                .label("Добавить")
                                .ghost()
                                .small()
                                .disabled(self.folder_rx.is_some())
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.choose_editor_folders(cx)),
                                ),
                        )
                    }),
            );
            let mut folder_rows = div().flex().flex_col().gap_2();
            for (index, path) in editor.folders().iter().enumerate() {
                let label = folder_label(path);
                folder_rows = folder_rows.child(
                    div()
                        .id(("folder-card", index))
                        .p_3()
                        .rounded_lg()
                        .bg(rgb(colors.bg))
                        .border_1()
                        .border_color(rgb(colors.border))
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(
                            Icon::new(IconName::Folder)
                                .size(px(19.))
                                .text_color(rgb(colors.accent)),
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
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_ellipsis()
                                        .child(label),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(colors.muted))
                                        .text_ellipsis()
                                        .child(path.clone()),
                                ),
                        )
                        .child(
                            Button::new(("working-folder", index))
                                .label(if index == 0 {
                                    "Рабочая"
                                } else {
                                    "Сделать рабочей"
                                })
                                .ghost()
                                .small()
                                .disabled(index == 0)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(e) = &mut this.editor {
                                        let folders = e.folders_mut();
                                        if index < folders.len() {
                                            let path = folders.remove(index);
                                            folders.insert(0, path);
                                        }
                                    }
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new(("remove-folder", index))
                                .icon(IconName::X)
                                .ghost()
                                .small()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(e) = &mut this.editor
                                        && index < e.folders().len()
                                    {
                                        e.folders_mut().remove(index);
                                    }
                                    cx.notify();
                                })),
                        ),
                );
            }
            if count > 0 {
                folder_section = folder_section.child(
                    div()
                        .id("folder-cards")
                        .max_h(px(210.))
                        .overflow_y_scroll()
                        .child(folder_rows),
                );
            }
            if remote {
                folder_section = folder_section.child(
                    div()
                        .flex()
                        .gap_2()
                        .child(div().flex_1().child(Input::new(&editor.remote_path)))
                        .child(
                            Button::new("add-remote-folder")
                                .icon(IconName::Plus)
                                .label("Добавить")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.add_remote_folder(window, cx)
                                })),
                        ),
                );
            } else {
                folder_section = folder_section.child(
                    div()
                        .id("folder-drop-area")
                        .rounded_lg()
                        .border_1()
                        .border_color(rgb(colors.border))
                        .bg(rgb(colors.bg))
                        .py(if count == 0 { px(25.) } else { px(12.) })
                        .px_4()
                        .cursor_pointer()
                        .hover(|s| s.border_color(rgb(colors.accent)).bg(rgb(colors.selected)))
                        .drag_over::<ExternalPaths>(move |s, _, _, _| {
                            s.bg(rgb(colors.selected)).border_color(rgb(colors.accent))
                        })
                        .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                            this.add_editor_folders(
                                paths
                                    .0
                                    .iter()
                                    .map(|p| p.to_string_lossy().to_string())
                                    .collect(),
                                window,
                                cx,
                            )
                        }))
                        .on_click(cx.listener(|this, _, _, cx| this.choose_editor_folders(cx)))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap_2()
                                .when(count == 0, |s| {
                                    s.child(
                                        Icon::new(IconName::FolderPlus)
                                            .size(px(27.))
                                            .text_color(rgb(colors.accent)),
                                    )
                                })
                                .child(div().text_sm().child(if self.folder_rx.is_some() {
                                    "Выберите папки в открывшемся окне…"
                                } else {
                                    "Перетащите папки или выберите на компьютере"
                                })),
                        ),
                );
            }
            body = body.child(folder_section);
            let selected = editor.group.clone();
            let label = selected
                .as_ref()
                .and_then(|id| self.workspace.groups.iter().find(|g| &g.id == id))
                .map(|g| g.name.clone())
                .unwrap_or("Без группы".into());
            let groups = self.workspace.groups.clone();
            let owner = cx.entity().downgrade();
            let group_selector = Button::new("group-selector")
                .label(label)
                .icon(IconName::Layers)
                .dropdown_menu(move |mut menu, _, _| {
                    for (id, label) in std::iter::once((None, "Без группы".to_owned()))
                        .chain(groups.iter().map(|g| (Some(g.id.clone()), g.name.clone())))
                    {
                        let owner = owner.clone();
                        let checked = selected == id;
                        menu = menu.item(PopupMenuItem::new(label).checked(checked).on_click(
                            move |_, _, cx| {
                                let _ = owner.update(cx, |this, cx| {
                                    if let Some(e) = &mut this.editor {
                                        e.group = id.clone();
                                    }
                                    cx.notify();
                                });
                            },
                        ));
                    }
                    let owner = owner.clone();
                    menu.separator().item(
                        PopupMenuItem::new("Создать группу…")
                            .icon(IconName::Plus)
                            .on_click(move |_, window, cx| {
                                let _ = owner.update(cx, |this, cx| {
                                    if let Some(e) = &mut this.editor {
                                        e.new_group = true;
                                        e.group_name
                                            .update(cx, |input, cx| input.focus(window, cx));
                                    }
                                    cx.notify();
                                });
                            }),
                    )
                });
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(field_label("Группа", colors))
                    .child(group_selector),
            );
            if editor.new_group {
                body = body.child(
                    div()
                        .flex()
                        .gap_2()
                        .child(div().flex_1().child(Input::new(&editor.group_name)))
                        .child(
                            Button::new("inline-create-group")
                                .label("Создать")
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.create_editor_group(cx)),
                                ),
                        ),
                );
            }
            let current_mode = editor.default_mode.clone();
            body = body
                .child(field_label(
                    "Настройки по умолчанию для новых чатов",
                    colors,
                ))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_1()
                        .child(
                            Button::new("proj-mode-auto")
                                .label("Режим: по умолчанию")
                                .ghost()
                                .small()
                                .selected(current_mode.is_none())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(e) = &mut this.editor {
                                        e.default_mode = None;
                                    }
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("proj-mode-review")
                                .label("Подтверждать действия")
                                .ghost()
                                .small()
                                .selected(current_mode.as_deref() == Some("review"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(e) = &mut this.editor {
                                        e.default_mode = Some("review".into());
                                    }
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("proj-mode-policy")
                                .label("По правилам agy")
                                .ghost()
                                .small()
                                .selected(current_mode.as_deref() == Some("policy"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(e) = &mut this.editor {
                                        e.default_mode = Some("policy".into());
                                    }
                                    cx.notify();
                                })),
                        ),
                )
                .child(Input::new(&editor.default_model))
                .child(Input::new(&editor.starter_prompt));
        }
        if let Some(error) = &editor.error {
            body = body.child(
                div()
                    .p_3()
                    .rounded_lg()
                    .bg(rgb(colors.error_bg))
                    .text_color(rgb(colors.error_text))
                    .text_sm()
                    .child(error.clone()),
            );
        }
        let disabled = editor.name.read(cx).value().trim().is_empty()
            || (is_project
                && (editor.folders().is_empty()
                    || (remote && editor.host.read(cx).value().trim().is_empty())));
        let footer = div()
            .px_6()
            .py_4()
            .border_t_1()
            .border_color(rgb(colors.border))
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(colors.muted))
                    .child(if is_project {
                        "Папки остаются на своих местах"
                    } else {
                        ""
                    }),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new("cancel-editor")
                            .label("Отмена")
                            .ghost()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.editor = None;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("save-editor")
                            .label(if is_new {
                                "Создать проект"
                            } else {
                                "Готово"
                            })
                            .primary()
                            .disabled(disabled)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.save_editor(window, cx)),
                            ),
                    ),
            );
        div()
            .id("editor-backdrop")
            .occlude()
            .absolute()
            .inset_0()
            .bg(rgba(0x000000a0))
            .flex()
            .items_center()
            .justify_center()
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .id("editor-dialog")
                    .occlude()
                    .w(px(580.))
                    .max_h(relative(0.94))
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
                    .child(
                        div()
                            .id("editor-scroll")
                            .min_h_0()
                            .overflow_y_scroll()
                            .child(body),
                    )
                    .child(footer),
            )
            .into_any_element()
    }
}
fn field_label(text: &str, colors: Palette) -> AnyElement {
    div()
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(colors.muted))
        .child(text.to_owned())
        .into_any_element()
}
fn folder_label(path: &str) -> String {
    path.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(path)
        .to_owned()
}
