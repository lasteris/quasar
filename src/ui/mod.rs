mod chat;
mod editor;
mod sidebar;

use gpui_kit::component::{
    Disableable, Icon, Selectable, Sizable,
    button::{Button, ButtonVariants},
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    menu::{ContextMenuExt, DropdownMenu, PopupMenu, PopupMenuItem},
    message_scroller::{MessageScroller, MessageScrollerState},
};
use gpui_kit::{prelude::*, *};
use quasar::{
    acp::{self, AgentEvent, AgentHandle, LaunchConfig, PermissionRequest, Update},
    model::{Workspace, valid_name},
    store::{StoreEvent, StoreHandle},
};
use serde_json::Value;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};

const BG: u32 = 0x19191c;
const PANEL: u32 = 0x202023;
const CARD: u32 = 0x2a2a30;
const BORDER: u32 = 0x35353d;
const TEXT: u32 = 0xe9e9ee;
const MUTED: u32 = 0x9999a7;
const ACCENT: u32 = 0xb9a4ff;

#[derive(Clone)]
enum EditKind {
    Group(Option<String>),
    Project(Option<String>),
    Chat(String),
}
struct Editor {
    kind: EditKind,
    name: Entity<InputState>,
    host: Entity<InputState>,
    remote_path: Entity<InputState>,
    group_name: Entity<InputState>,
    local_folders: Vec<String>,
    remote_folders: Vec<String>,
    new_group: bool,
    remote: bool,
    group: Option<String>,
    error: Option<String>,
}
#[derive(Default)]
struct LiveChat {
    handle: Option<AgentHandle>,
    busy: bool,
    answer_id: Option<String>,
    permissions: Vec<PermissionRequest>,
    config: Vec<Value>,
    tools: HashMap<String, String>,
}
struct PendingTurn {
    revision: u64,
    chat: String,
    prompt: String,
}

pub struct Shell {
    workspace: Workspace,
    store: StoreHandle,
    loaded: bool,
    revision: u64,
    saved_revision: u64,
    dirty: bool,
    last_save: Instant,
    error: Option<String>,
    storage_failed: bool,
    composer: Entity<TextareaState>,
    search: Entity<InputState>,
    editor: Option<Editor>,
    agents: HashMap<String, LiveChat>,
    pending: Vec<PendingTurn>,
    scroller: Entity<MessageScrollerState>,
    composer_needs_sync: bool,
    config_menu: Option<String>,
    folder_rx: Option<(EntityId, mpsc::Receiver<Option<Vec<PathBuf>>>)>,
    send_requested: bool,
}

impl Shell {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let composer = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(2, 7)
                .submit_on_enter(true)
                .placeholder("Напишите задачу…")
        });
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Поиск проектов и чатов"));
        let scroller = cx.new(|cx| MessageScrollerState::new(0, cx));
        cx.observe(&scroller, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&composer, |this, input, event, cx| {
            match event {
                InputEvent::PressEnter { shift: false, .. } => this.send_requested = true,
                InputEvent::Change => {
                    if let Some(id) = &this.workspace.selected_chat
                        && let Some(chat) = this.workspace.chats.iter_mut().find(|c| &c.id == id)
                    {
                        chat.draft = input.read(cx).value().to_string();
                        this.dirty = true;
                    }
                }
                _ => {}
            }
            cx.notify();
        })
        .detach();
        cx.subscribe(&search, |_, _, _: &InputEvent, cx| cx.notify())
            .detach();
        let executor = cx.background_executor().clone();
        cx.spawn_in(window, async move |this, cx| {
            loop {
                executor.timer(Duration::from_millis(40)).await;
                if this
                    .update_in(cx, |this, window, cx| this.poll(window, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        Self {
            workspace: Workspace::default(),
            store: StoreHandle::spawn(data_directory()),
            loaded: false,
            revision: 0,
            saved_revision: 0,
            dirty: false,
            last_save: Instant::now(),
            error: None,
            storage_failed: false,
            composer,
            search,
            editor: None,
            agents: HashMap::new(),
            pending: Vec::new(),
            scroller,
            composer_needs_sync: false,
            config_menu: None,
            folder_rx: None,
            send_requested: false,
        }
    }

    fn save(&mut self) -> u64 {
        self.revision += 1;
        self.store.save(self.revision, self.workspace.clone());
        self.dirty = false;
        self.last_save = Instant::now();
        self.revision
    }

    fn select_chat(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.workspace.selected_chat = Some(id.into());
        self.config_menu = None;
        let draft = self
            .workspace
            .chats
            .iter()
            .find(|c| c.id == id)
            .map(|c| c.draft.clone())
            .unwrap_or_default();
        self.composer.update(cx, |state, cx| {
            state.set_value(draft, window, cx);
            state.focus(window, cx);
        });
        let count = self
            .workspace
            .messages
            .iter()
            .filter(|m| m.chat_id == id)
            .count();
        self.scroller.update(cx, |state, cx| state.reset(count, cx));
        self.dirty = true;
        cx.notify();
    }

    fn new_chat(&mut self, project: &str, window: &mut Window, cx: &mut Context<Self>) {
        match self.workspace.add_chat(project) {
            Ok(id) => {
                if let Some(project) = self.workspace.projects.iter_mut().find(|p| p.id == project)
                {
                    project.collapsed = false;
                    if let Some(group) = self
                        .workspace
                        .groups
                        .iter_mut()
                        .find(|g| Some(&g.id) == project.group_id.as_ref())
                    {
                        group.collapsed = false;
                    }
                }
                self.select_chat(&id, window, cx);
                self.save();
            }
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.loaded {
            return;
        }
        let Some(id) = self.workspace.selected_chat.clone() else {
            return;
        };
        if self.agents.get(&id).is_some_and(|a| a.busy) {
            return;
        }
        let prompt = self.composer.read(cx).value().trim().to_owned();
        if prompt.is_empty() {
            return;
        }
        let user = self
            .workspace
            .append_message(&id, "user", &prompt, "complete");
        let answer = self
            .workspace
            .append_message(&id, "assistant", "", "pending");
        if let (Ok(_), Ok(answer_id)) = (user, answer) {
            if let Some(chat) = self.workspace.chats.iter_mut().find(|c| c.id == id) {
                if chat.title == "Новый чат" {
                    chat.title = prompt
                        .lines()
                        .next()
                        .unwrap_or("Чат")
                        .chars()
                        .take(70)
                        .collect();
                }
                chat.draft.clear();
            }
            self.composer
                .update(cx, |state, cx| state.set_value("", window, cx));
            let live = self.agents.entry(id.clone()).or_default();
            live.busy = true;
            live.answer_id = Some(answer_id);
            live.permissions.clear();
            live.tools.clear();
            let revision = self.save();
            self.pending.push(PendingTurn {
                revision,
                chat: id,
                prompt,
            });
            self.scroller.update(cx, |state, cx| {
                state.append(2, cx);
                state.scroll_to_end(cx);
            });
        }
        cx.notify();
    }

    fn dispatch(&mut self, turn: PendingTurn) {
        let Some(chat) = self
            .workspace
            .chats
            .iter()
            .find(|c| c.id == turn.chat)
            .cloned()
        else {
            return;
        };
        let live = self.agents.entry(turn.chat.clone()).or_default();
        if !live.busy {
            return;
        }
        if live.handle.is_none() {
            let Some(folder) = chat.folders.first() else {
                self.finish(
                    &turn.chat,
                    Some("В чате не задана рабочая папка".into()),
                    "error",
                );
                return;
            };
            live.handle = Some(AgentHandle::spawn(LaunchConfig {
                executable: acp::find_agy(),
                arguments: vec!["acp".into()],
                cwd: folder.into(),
                folders: chat.folders.iter().map(PathBuf::from).collect(),
                session_id: chat.session_id,
                ssh_host: chat.ssh_host,
            }));
        }
        if let Some(handle) = &live.handle
            && let Err(error) = handle.prompt(turn.prompt)
        {
            self.finish(&turn.chat, Some(error.to_string()), "error");
        }
    }

    fn finish(&mut self, id: &str, error: Option<String>, status: &str) {
        let live = self.agents.entry(id.into()).or_default();
        live.busy = false;
        live.permissions.clear();
        for message in &mut self.workspace.messages {
            if live.tools.values().any(|id| id == &message.id)
                && matches!(message.status.as_str(), "pending" | "in_progress")
            {
                message.status = "interrupted".into();
            }
        }
        if let Some(answer_id) = &live.answer_id
            && let Some(message) = self
                .workspace
                .messages
                .iter_mut()
                .find(|m| &m.id == answer_id)
        {
            message.status = status.into();
            if let Some(error) = error {
                if !message.text.is_empty() {
                    message.text.push_str("\n\n");
                }
                message.text.push_str(&error);
            }
            if message
                .text
                .trim_start()
                .starts_with("⚠ FAILED_PRECONDITION")
            {
                message.status = "error".into();
            }
            if message.text.is_empty() && status == "complete" {
                message.text = "Агент завершил ход без текстового ответа.".into();
            }
        }
        self.save();
    }

    fn stop(&mut self, id: &str, cx: &mut Context<Self>) {
        let waiting_for_save = self.pending.iter().any(|p| p.chat == id);
        self.pending.retain(|p| p.chat != id);
        if waiting_for_save {
            self.finish(id, None, "interrupted");
            cx.notify();
            return;
        }
        if let Some(live) = self.agents.get_mut(id) {
            live.permissions.clear();
            if let Some(handle) = &live.handle {
                handle.cancel();
            } else {
                self.finish(id, None, "interrupted");
            }
        }
        cx.notify();
    }

    fn poll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut changed = false;
        while let Ok(event) = self.store.events.try_recv() {
            changed = true;
            match event {
                StoreEvent::Loaded(mut workspace) => {
                    workspace.recover_interrupted();
                    self.workspace = workspace;
                    self.loaded = true;
                    self.composer_needs_sync = true;
                    self.dirty = true;
                }
                StoreEvent::Saved(revision) => {
                    self.saved_revision = revision;
                    self.storage_failed = false;
                    if self
                        .error
                        .as_ref()
                        .is_some_and(|e| e.starts_with("Хранилище:"))
                    {
                        self.error = None;
                    }
                    let mut ready = Vec::new();
                    self.pending.retain_mut(|turn| {
                        if turn.revision <= revision {
                            ready.push(PendingTurn {
                                revision: turn.revision,
                                chat: turn.chat.clone(),
                                prompt: std::mem::take(&mut turn.prompt),
                            });
                            false
                        } else {
                            true
                        }
                    });
                    for turn in ready {
                        self.dispatch(turn);
                    }
                }
                StoreEvent::Error(error) => {
                    self.error = Some(format!("Хранилище: {error}"));
                    self.storage_failed = true;
                    self.dirty = true;
                    self.last_save = Instant::now();
                    for pending in self.pending.drain(..) {
                        if let Some(live) = self.agents.get_mut(&pending.chat) {
                            live.busy = false;
                            if let Some(answer) = &live.answer_id
                                && let Some(message) =
                                    self.workspace.messages.iter_mut().find(|m| &m.id == answer)
                            {
                                message.status = "error".into();
                                message.text = "Запрос не отправлен: не удалось сохранить сообщение. После восстановления хранилища отправьте задачу снова.".into();
                            }
                        }
                    }
                }
            }
        }
        let mut events = Vec::new();
        for (id, live) in &self.agents {
            if let Some(handle) = &live.handle {
                while let Ok(event) = handle.events.try_recv() {
                    events.push((id.clone(), event));
                }
            }
        }
        for (id, event) in events {
            changed = true;
            match event {
                AgentEvent::Ready { session_id, config } => {
                    if let Some(chat) = self.workspace.chats.iter_mut().find(|c| c.id == id) {
                        chat.session_id = Some(session_id);
                    }
                    self.agents.entry(id).or_default().config = config;
                    self.save();
                }
                AgentEvent::Config(config) => self.agents.entry(id).or_default().config = config,
                AgentEvent::ConfigError(error) => {
                    self.error = Some(format!("Настройка agy не изменена: {error}"))
                }
                AgentEvent::Permission(permission) => self
                    .agents
                    .entry(id)
                    .or_default()
                    .permissions
                    .push(permission),
                AgentEvent::Update(update) => {
                    match update {
                        Update::Text(text) => {
                            if let Some(answer) =
                                self.agents.get(&id).and_then(|a| a.answer_id.as_ref())
                                && let Some(message) =
                                    self.workspace.messages.iter_mut().find(|m| &m.id == answer)
                            {
                                message.text.push_str(&text);
                                message.status = "streaming".into();
                            }
                        }
                        Update::Title(title) => {
                            if let Ok(title) = valid_name(&title)
                                && let Some(chat) =
                                    self.workspace.chats.iter_mut().find(|c| c.id == id)
                            {
                                chat.title = title;
                            }
                        }
                        Update::Tool {
                            id: tool_id,
                            title,
                            status,
                            content,
                        } => {
                            let existing = self
                                .agents
                                .get(&id)
                                .and_then(|a| a.tools.get(&tool_id))
                                .cloned();
                            let message_id = existing.or_else(|| {
                                self.workspace
                                    .append_message(
                                        &id,
                                        "tool",
                                        title.as_deref().unwrap_or("Действие агента"),
                                        "pending",
                                    )
                                    .ok()
                            });
                            if let Some(message_id) = message_id {
                                self.agents
                                    .entry(id.clone())
                                    .or_default()
                                    .tools
                                    .insert(tool_id, message_id.clone());
                                if let Some(message) = self
                                    .workspace
                                    .messages
                                    .iter_mut()
                                    .find(|m| m.id == message_id)
                                {
                                    if let Some(title) = title {
                                        message.text = title;
                                    }
                                    if let Some(status) = status {
                                        message.status = status;
                                    }
                                    if let Some(content) = content {
                                        message.text.push_str(&format!(
                                            "\n\n```json\n{}\n```",
                                            serde_json::to_string_pretty(&content)
                                                .unwrap_or_default()
                                        ));
                                    }
                                }
                            }
                        }
                    }
                    self.dirty = true;
                }
                AgentEvent::Completed(reason) => self.finish(
                    &id,
                    None,
                    if reason == "cancelled" {
                        "interrupted"
                    } else {
                        "complete"
                    },
                ),
                AgentEvent::Error(error) => {
                    if self.agents.get(&id).is_some_and(|a| a.busy) {
                        self.finish(&id, Some(error), "error");
                    } else {
                        self.error = Some(error);
                    }
                }
                AgentEvent::Closed => {
                    if self.agents.get(&id).is_some_and(|a| a.busy) {
                        self.finish(
                            &id,
                            Some("Соединение с агентом закрыто. Сообщения сохранены.".into()),
                            "interrupted",
                        );
                    }
                    if let Some(live) = self.agents.get_mut(&id) {
                        live.handle = None;
                        live.permissions.clear();
                    }
                }
            }
        }
        if let Some((editor_id, rx)) = &self.folder_rx
            && let Ok(paths) = rx.try_recv()
        {
            let same_editor = self
                .editor
                .as_ref()
                .is_some_and(|e| e.name.entity_id() == *editor_id);
            if same_editor && let Some(paths) = paths {
                self.add_editor_folders(
                    paths
                        .into_iter()
                        .map(|p| p.to_string_lossy().to_string())
                        .collect(),
                    window,
                    cx,
                );
            }
            self.folder_rx = None;
            changed = true;
        }
        if self.composer_needs_sync {
            self.composer_needs_sync = false;
            if let Some(id) = self.workspace.selected_chat.clone() {
                self.select_chat(&id, window, cx);
            }
        }
        if self.send_requested {
            self.send_requested = false;
            self.submit(window, cx);
        }
        if self.loaded
            && self.dirty
            && self.last_save.elapsed()
                > Duration::from_millis(if self.storage_failed { 5000 } else { 700 })
        {
            self.save();
        }
        if changed {
            let count = self
                .workspace
                .messages
                .iter()
                .filter(|m| Some(&m.chat_id) == self.workspace.selected_chat.as_ref())
                .count();
            self.scroller.update(cx, |state, cx| {
                let old = state.item_count();
                if count > old {
                    state.append(count - old, cx);
                } else if count < old {
                    state.reset(count, cx);
                }
                state.remeasure(cx);
            });
            cx.notify();
        }
    }
}

impl Drop for Shell {
    fn drop(&mut self) {
        self.agents.clear();
        self.workspace.recover_interrupted();
        if self.loaded {
            self.store.save(self.revision + 1, self.workspace.clone());
        }
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .relative()
            .size_full()
            .flex()
            .bg(rgb(BG))
            .text_color(rgb(TEXT))
            .font_family("Segoe UI")
            .text_size(px(14.))
            .child(self.render_sidebar(window, cx))
            .child(self.render_chat(window, cx))
            .when(self.editor.is_some(), |view| {
                view.child(self.render_editor(window, cx))
            })
    }
}

fn data_directory() -> PathBuf {
    if let Some(path) = std::env::var_os("QUASAR_DATA_DIR") {
        return path.into();
    }
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Quasar")
        .join("database")
}
