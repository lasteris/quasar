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
        self.pending.retain(|turn| turn.chat != id);
        if self
            .send_requested
            .as_ref()
            .is_some_and(|request| request.chat_id == id)
        {
            self.send_requested = None;
        }
        if let Some(live) = self.agents.remove(id)
            && let Some(handle) = live.handle
        {
            handle.request_shutdown();
            self.retiring_agents.push(handle);
        }
        if was_selected {
            if let Some(next) = self.workspace.selected_chat.clone() {
                self.select_chat(&next, window, cx);
            } else {
                self.composer
                    .update(cx, |input, cx| input.set_value("", window, cx));
                self.scroller.update(cx, |state, cx| state.reset(0, cx));
            }
        }
        self.save();
        cx.notify();
        true
    }
}
