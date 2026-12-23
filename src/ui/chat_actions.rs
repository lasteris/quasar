use super::*;
use gpui_kit::component::{WindowExt, button::ButtonVariant};

impl Shell {
    pub(super) fn confirm_delete_chat(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(chat) = self.workspace.chats.iter().find(|chat| chat.id == id) else {
            return;
        };
        let title = format!("Удалить чат «{}»?", chat.title);
        let busy = self.agents.get(id).is_some_and(|agent| agent.busy);
        let description = if busy {
            "Текущий ответ будет остановлен. История и черновик удалятся из Quasar. Файлы проекта останутся на месте."
        } else {
            "История и черновик удалятся из Quasar. Файлы проекта останутся на месте."
        };
        let id = id.to_owned();
        let owner = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let id = id.clone();
            let owner = owner.clone();
            alert
                .confirm()
                .centered()
                .width(px(460.))
                .title(title.clone())
                .description(description)
                .ok_text("Удалить")
                .ok_variant(ButtonVariant::Danger)
                .cancel_text("Отмена")
                .on_ok(move |_, window, cx| {
                    owner
                        .update(cx, |this, cx| this.delete_chat(&id, window, cx))
                        .unwrap_or(true)
                })
        });
    }

    fn delete_chat(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let was_selected = self.workspace.selected_chat.as_deref() == Some(id);
        if let Err(error) = self.workspace.remove_chat(id) {
            self.error = Some(error.to_string());
            cx.notify();
            return false;
        }
        self.agents.retire(id);
        self.chat_scroll_positions.remove(id);
        if self.scroller_chat.as_deref() == Some(id) {
            self.scroller_chat = None;
        }
        quasar::cli::hooks::cleanup_hook_dir(&hook_directory(id));
        self.invalidate_display_cache();
        if self
            .send_requested
            .as_ref()
            .is_some_and(|request| request.chat_id == id)
        {
            self.send_requested = None;
        }
        if was_selected {
            if let Some(next) = self.workspace.selected_chat.clone() {
                self.select_chat(&next, window, cx);
            } else {
                self.composer_popup_open = false;
                self.focus_handle.focus(window, cx);
                self.composer
                    .update(cx, |input, cx| input.set_value("", window, cx));
                self.scroller.update(cx, |state, cx| state.reset(0, cx));
            }
        }
        self.save();
        cx.notify();
        true
    }

    pub(super) fn toggle_pin_chat(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Err(error) = self.workspace.toggle_pin_chat(id) {
            self.error = Some(error.to_string());
        } else {
            self.save();
        }
        cx.notify();
    }

    pub(super) fn toggle_pin_project(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Err(error) = self.workspace.toggle_pin_project(id) {
            self.error = Some(error.to_string());
        } else {
            self.save();
        }
        cx.notify();
    }

    pub(super) fn toggle_archive_chat(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Err(error) = self.workspace.toggle_archive_chat(id) {
            self.error = Some(error.to_string());
        } else {
            self.save();
        }
        cx.notify();
    }

    pub(super) fn export_chat(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.export_rx.is_some() {
            return;
        }
        let markdown = match self.workspace.export_chat_markdown(id) {
            Ok(md) => md,
            Err(error) => {
                self.error = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        let suggested = self
            .workspace
            .chats
            .iter()
            .find(|c| c.id == id)
            .map(|c| sanitize_filename(&c.title))
            .unwrap_or_else(|| "chat".into());
        let (tx, rx) = mpsc::channel();
        self.export_rx = Some(rx);
        let wakeup = self.wakeup.clone();
        std::thread::spawn(move || {
            let result = if let Some(path) = rfd::FileDialog::new()
                .set_title("Экспорт чата в Markdown")
                .add_filter("Markdown", &["md"])
                .set_file_name(format!("{suggested}.md"))
                .save_file()
            {
                std::fs::write(&path, markdown)
                    .map(|()| path.to_string_lossy().into_owned())
                    .map_err(|e| format!("Не удалось сохранить файл: {e}"))
            } else {
                Ok(String::new())
            };
            let _ = tx.send(result);
            wakeup();
        });
        cx.notify();
    }

    pub(super) fn retry_from_message(
        &mut self,
        chat_id: &str,
        message_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .agents
            .get(chat_id)
            .is_some_and(|a| a.busy || a.config_pending)
        {
            return;
        }
        let Some((user_msg_id, prompt)) = self.workspace.preceding_user_prompt(chat_id, message_id)
        else {
            return;
        };
        if let Err(error) = self.workspace.truncate_from_message(chat_id, &user_msg_id) {
            self.error = Some(error.to_string());
            cx.notify();
            return;
        }
        self.agents.retire(chat_id);
        self.chat_scroll_positions.remove(chat_id);
        self.invalidate_display_cache();
        self.sync_scroller(true, true, cx);
        self.submit_captured(
            Submission {
                chat_id: chat_id.into(),
                text: prompt,
            },
            window,
            cx,
        );
    }

    pub(super) fn edit_and_resend(
        &mut self,
        chat_id: &str,
        message_id: &str,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .agents
            .get(chat_id)
            .is_some_and(|a| a.busy || a.config_pending)
        {
            return;
        }
        if let Err(error) = self.workspace.truncate_from_message(chat_id, message_id) {
            self.error = Some(error.to_string());
            cx.notify();
            return;
        }
        self.agents.retire(chat_id);
        self.chat_scroll_positions.remove(chat_id);
        self.invalidate_display_cache();
        if let Some(chat) = self.workspace.chats.iter_mut().find(|c| c.id == chat_id) {
            chat.draft = text.to_owned();
        }
        self.composer_popup_open = true;
        self.composer.update(cx, |state, cx| {
            state.set_value(text.to_owned(), window, cx);
            state.focus(window, cx);
        });
        self.sync_scroller(true, true, cx);
        self.save();
        cx.notify();
    }

    pub(super) fn new_quick_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let project_id = if let Some(existing) = self
            .workspace
            .projects
            .iter()
            .find(|p| p.name == "Без проекта" && p.folders.is_empty() && p.ssh_host.is_none())
        {
            existing.id.clone()
        } else {
            let id = uuid::Uuid::new_v4().to_string();
            self.workspace.projects.push(quasar::model::Project {
                id: id.clone(),
                name: "Без проекта".into(),
                group_id: None,
                folders: Vec::new(),
                collapsed: false,
                ssh_host: None,
                default_model: None,
                default_mode: None,
                starter_prompt: String::new(),
                pinned: false,
            });
            id
        };
        self.new_chat(&project_id, window, cx);
    }

    pub(super) fn new_chat_in_active_project(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let project = self
            .workspace
            .selected_chat
            .as_ref()
            .and_then(|id| self.workspace.chats.iter().find(|c| &c.id == id))
            .map(|c| c.project_id.clone())
            .or_else(|| self.workspace.projects.first().map(|p| p.id.clone()));
        if let Some(id) = project {
            self.new_chat(&id, window, cx);
        } else {
            self.edit(EditKind::Project(None), window, cx);
        }
    }

    pub(super) fn fork_from_message(
        &mut self,
        chat_id: &str,
        message_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.workspace.fork_chat_from_message(chat_id, message_id) {
            Ok(new_id) => {
                self.select_chat(&new_id, window, cx);
                self.save();
            }
            Err(error) => {
                self.error = Some(error.to_string());
                cx.notify();
            }
        }
    }

    pub(super) fn set_split_chat(&mut self, chat_id: Option<String>, cx: &mut Context<Self>) {
        if chat_id.as_deref() == self.workspace.selected_chat.as_deref() {
            self.workspace.split_chat = None;
        } else {
            if let Some(id) = &chat_id {
                self.connect_chat(id);
                if let Some(live) = self.agents.get_mut(id) {
                    live.unread = false;
                }
            }
            self.workspace.split_chat = chat_id;
        }
        self.save();
        cx.notify();
    }

    pub(super) fn confirm_delete_project(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(project) = self.workspace.projects.iter().find(|p| p.id == id) else {
            return;
        };
        let title = format!("Удалить проект «{}»?", project.name);
        let chat_count = self
            .workspace
            .chats
            .iter()
            .filter(|c| c.project_id == id)
            .count();
        let description = format!(
            "Проект и все его чаты ({chat_count}) будут удалены из Quasar. Файлы на диске останутся нетронутыми."
        );
        let id = id.to_owned();
        let owner = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let id = id.clone();
            let owner = owner.clone();
            alert
                .confirm()
                .centered()
                .width(px(460.))
                .title(title.clone())
                .description(description.clone())
                .ok_text("Удалить проект")
                .ok_variant(ButtonVariant::Danger)
                .cancel_text("Отмена")
                .on_ok(move |_, window, cx| {
                    owner
                        .update(cx, |this, cx| this.delete_project(&id, window, cx))
                        .unwrap_or(true)
                })
        });
    }

    fn delete_project(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let removed_chats = match self.workspace.remove_project(id) {
            Ok(ids) => ids,
            Err(error) => {
                self.error = Some(error.to_string());
                cx.notify();
                return false;
            }
        };
        for cid in &removed_chats {
            self.agents.retire(cid);
            self.chat_scroll_positions.remove(cid);
            if self.scroller_chat.as_deref() == Some(cid.as_str()) {
                self.scroller_chat = None;
            }
            quasar::cli::hooks::cleanup_hook_dir(&hook_directory(cid));
            self.recent_chats.retain(|r| r != cid);
        }
        self.invalidate_display_cache();
        if let Some(next) = self.workspace.selected_chat.clone() {
            self.select_chat(&next, window, cx);
        } else {
            self.composer
                .update(cx, |input, cx| input.set_value("", window, cx));
            self.scroller.update(cx, |state, cx| state.reset(0, cx));
        }
        self.save();
        cx.notify();
        true
    }

    pub(super) fn confirm_delete_group(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(group) = self.workspace.groups.iter().find(|g| g.id == id) else {
            return;
        };
        let title = format!("Удалить группу «{}»?", group.name);
        let description =
            "Группа будет удалена, а проекты из неё перейдут в общий список «Проекты».";
        let id = id.to_owned();
        let owner = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let id = id.clone();
            let owner = owner.clone();
            alert
                .confirm()
                .centered()
                .width(px(460.))
                .title(title.clone())
                .description(description)
                .ok_text("Удалить группу")
                .ok_variant(ButtonVariant::Danger)
                .cancel_text("Отмена")
                .on_ok(move |_, _, cx| {
                    owner
                        .update(cx, |this, cx| {
                            if let Err(err) = this.workspace.remove_group(&id) {
                                this.error = Some(err.to_string());
                            } else {
                                this.save();
                            }
                            cx.notify();
                            true
                        })
                        .unwrap_or(true)
                })
        });
    }
}

fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|ch| {
            if matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || ch.is_control()
            {
                '_'
            } else {
                ch
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        "chat".into()
    } else {
        trimmed.chars().take(60).collect()
    }
}
