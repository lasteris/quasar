mod chat;
mod chat_actions;
mod editor;
mod quota;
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
    cli::{self, AgentEvent, AgentHandle, LaunchConfig, PermissionRequest, Update},
    model::{Submission, Workspace, valid_name},
    store::{StoreEvent, StoreHandle},
};
use serde_json::Value;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};

use crate::appearance::{self, Palette, palette};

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
    connecting: bool,
    config_pending: bool,
    executable_path: Option<String>,
    tools: HashMap<String, String>,
    pending_session_save: Option<(u64, String)>,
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
    retiring_agents: Vec<AgentHandle>,
    pending: Vec<PendingTurn>,
    scroller: Entity<MessageScrollerState>,
    composer_needs_sync: bool,
    folder_rx: Option<(EntityId, mpsc::Receiver<Option<Vec<PathBuf>>>)>,
    send_requested: Option<Submission>,
    local_agy: PathBuf,
    quota: Option<cli::usage::QuotaSnapshot>,
    quota_error: Option<String>,
    quota_updated_at: Option<Instant>,
    quota_rx: Option<mpsc::Receiver<std::result::Result<cli::usage::QuotaSnapshot, String>>>,
    quota_open: bool,
    quota_target_label: String,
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
                InputEvent::PressEnter { shift: false, .. } => {
                    let available = this.workspace.selected_chat.as_ref().is_some_and(|id| {
                        this.agents
                            .get(id)
                            .is_none_or(|a| !a.busy && !a.config_pending)
                    });
                    if available && this.send_requested.is_none() {
                        this.send_requested =
                            Submission::capture(&this.workspace, &input.read(cx).value());
                    }
                }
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
        let mut shell = Self {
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
            retiring_agents: Vec::new(),
            pending: Vec::new(),
            scroller,
            composer_needs_sync: false,
            folder_rx: None,
            send_requested: None,
            local_agy: cli::find_agy(),
            quota: None,
            quota_error: None,
            quota_updated_at: None,
            quota_rx: None,
            quota_open: false,
            quota_target_label: "Этот компьютер".into(),
        };
        shell.start_initial_quota_fetch();
        shell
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
        self.connect_chat(id);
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
        if let Some(request) = Submission::capture(&self.workspace, &self.composer.read(cx).value())
        {
            self.submit_captured(request, window, cx);
        }
    }

    fn submit_captured(
        &mut self,
        request: Submission,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.loaded
            || self
                .agents
                .get(&request.chat_id)
                .is_some_and(|a| a.busy || a.config_pending)
        {
            return;
        }
        let id = request.chat_id.clone();
        match self.workspace.begin_submission(&request) {
            Ok(answer_id) => {
                let selected = self.workspace.selected_chat.as_ref() == Some(&id);
                if selected && self.composer.read(cx).value().trim() == request.text {
                    self.composer
                        .update(cx, |state, cx| state.set_value("", window, cx));
                }
                let live = self.agents.entry(id.clone()).or_default();
                live.busy = true;
                live.answer_id = Some(answer_id);
                live.permissions.clear();
                live.tools.clear();
                let revision = self.save();
                self.pending.push(PendingTurn {
                    revision,
                    chat: id,
                    prompt: request.text,
                });
                if selected {
                    self.scroller.update(cx, |state, cx| {
                        state.append(2, cx);
                        state.scroll_to_end(cx);
                    });
                }
            }
            Err(error) => self.error = Some(error.to_string()),
        }
        cx.notify();
    }

    fn connect_chat(&mut self, id: &str) {
        if self.agents.get(id).is_some_and(|a| a.handle.is_some()) {
            return;
        }
        let Some(chat) = self.workspace.chats.iter().find(|c| c.id == id).cloned() else {
            return;
        };
        let Some(folder) = chat.folders.first() else {
            self.error = Some("В чате не задана рабочая папка".into());
            return;
        };
        let live = self.agents.entry(id.into()).or_default();
        live.connecting = true;
        live.config_pending = false;
        live.config.clear();
        live.executable_path = if chat.ssh_host.is_none() {
            Some(self.local_agy.to_string_lossy().into())
        } else {
            None
        };
        live.handle = Some(AgentHandle::spawn(LaunchConfig {
            executable: self.local_agy.clone(),
            arguments: vec![],
            cwd: folder.into(),
            folders: chat.folders.iter().map(PathBuf::from).collect(),
            session_id: chat.session_id,
            ssh_host: chat.ssh_host,
            model: chat.cli_model,
            mode: chat.cli_mode.unwrap_or_else(|| "review".into()),
            hook_executable: std::env::current_exe()
                .unwrap_or_else(|_| PathBuf::from("Quasar.exe")),
        }));
    }

    fn change_config(&mut self, chat: &str, config: String, value: String, cx: &mut Context<Self>) {
        if let Some(live) = self.agents.get_mut(chat)
            && !live.busy
            && !live.connecting
            && !live.config_pending
            && let Some(handle) = &live.handle
        {
            live.config_pending = true;
            handle.configure(config, value);
        }
        cx.notify();
    }

    fn dispatch(&mut self, turn: PendingTurn) {
        if !self.agents.get(&turn.chat).is_some_and(|a| a.busy) {
            return;
        }
        self.connect_chat(&turn.chat);
        if let Some(handle) = self.agents.get(&turn.chat).and_then(|a| a.handle.as_ref())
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

    fn apply_agent_event(&mut self, id: String, event: AgentEvent) {
        if !self.workspace.chats.iter().any(|chat| chat.id == id) {
            return;
        }
        match event {
            AgentEvent::Executable(path) => {
                self.agents.entry(id).or_default().executable_path = Some(path)
            }
            AgentEvent::Ready { session_id, config } => {
                if let Some(chat) = self.workspace.chats.iter_mut().find(|c| c.id == id) {
                    chat.session_id = Some(session_id.clone());
                }
                let revision = self.save();
                let live = self.agents.entry(id).or_default();
                live.config = config;
                live.connecting = false;
                live.pending_session_save = Some((revision, session_id));
            }
            AgentEvent::Config(config) => {
                if let Some(chat) = self.workspace.chats.iter_mut().find(|c| c.id == id) {
                    chat.cli_model = config
                        .iter()
                        .find(|c| c["id"] == "model")
                        .and_then(|c| c["selectedSlug"].as_str())
                        .map(str::to_owned);
                    chat.cli_mode = config
                        .iter()
                        .find(|c| c["id"] == "mode")
                        .and_then(|c| c["currentValue"].as_str())
                        .map(str::to_owned);
                }
                let live = self.agents.entry(id).or_default();
                live.config = config;
                live.config_pending = false;
                live.connecting = false;
                self.save();
            }
            AgentEvent::ConfigError(error) => {
                self.agents.entry(id).or_default().config_pending = false;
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
                    Update::Title(title) => self.workspace.update_chat_title(&id, &title),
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
                                        serde_json::to_string_pretty(&content).unwrap_or_default()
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
                    live.connecting = false;
                    live.config_pending = false;
                    live.pending_session_save = None;
                    live.permissions.clear();
                }
            }
        }
    }

    fn poll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.retiring_agents.retain(|handle| {
            loop {
                match handle.events.try_recv() {
                    Ok(AgentEvent::Closed) | Err(mpsc::TryRecvError::Disconnected) => return false,
                    Err(mpsc::TryRecvError::Empty) => return true,
                    Ok(_) => {}
                }
            }
        });
        let mut changed = false;
        while let Ok(event) = self.store.events.try_recv() {
            changed = true;
            match event {
                StoreEvent::Loaded(mut workspace) => {
                    workspace.recover_interrupted();
                    appearance::apply(workspace.light_theme, cx);
                    self.workspace = workspace;
                    self.loaded = true;
                    self.storage_failed = false;
                    self.error = None;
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
                    for live in self.agents.values_mut() {
                        if let Some((required, sid)) = &live.pending_session_save
                            && *required <= revision
                        {
                            if let Some(handle) = &live.handle {
                                handle.session_persisted(sid.clone());
                            }
                            live.pending_session_save = None;
                        }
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
                    let unsaved_sessions: Vec<_> = self
                        .agents
                        .iter()
                        .filter(|(_, live)| live.busy && live.pending_session_save.is_some())
                        .map(|(id, _)| id.clone())
                        .collect();
                    for id in unsaved_sessions {
                        if let Some(live) = self.agents.get_mut(&id) {
                            live.handle = None;
                            live.pending_session_save = None;
                        }
                        self.finish(
                            &id,
                            Some("Запрос не отправлен: не удалось сохранить сессию agy.".into()),
                            "error",
                        );
                    }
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
            self.apply_agent_event(id, event);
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
        if let Some(rx) = &self.quota_rx
            && let Ok(result) = rx.try_recv()
        {
            match result {
                Ok(snapshot) => {
                    self.quota = Some(snapshot);
                    self.quota_error = None;
                    self.quota_updated_at = Some(Instant::now());
                }
                Err(error) => {
                    self.quota_error = Some(error);
                }
            }
            self.quota_rx = None;
            changed = true;
        }
        if self.composer_needs_sync {
            self.composer_needs_sync = false;
            if let Some(id) = self.workspace.selected_chat.clone() {
                self.select_chat(&id, window, cx);
            }
        }
        if let Some(request) = self.send_requested.take() {
            self.submit_captured(request, window, cx);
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
        for handle in &self.retiring_agents {
            handle.request_shutdown();
        }
        for live in self.agents.values() {
            if let Some(handle) = &live.handle {
                handle.request_shutdown();
            }
        }
        let mut final_events = Vec::new();
        for (id, live) in &mut self.agents {
            if let Some(handle) = &mut live.handle {
                handle.shutdown();
                final_events.extend(handle.events.try_iter().map(|event| (id.clone(), event)));
            }
        }
        for (id, event) in final_events {
            self.apply_agent_event(id, event);
        }
        self.agents.clear();
        self.retiring_agents.clear();
        self.workspace.recover_interrupted();
        if self.loaded {
            self.store.save(self.revision + 1, self.workspace.clone());
        }
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = palette(cx);
        div()
            .relative()
            .size_full()
            .flex()
            .bg(rgb(colors.bg))
            .text_color(rgb(colors.text))
            .font_family(component::Theme::global(cx).font_family.clone())
            .text_size(px(14.))
            .when(!self.workspace.sidebar_hidden, |view| {
                view.child(self.render_sidebar(window, cx))
            })
            .child(self.render_chat(window, cx))
            .when(self.editor.is_some(), |view| {
                view.child(self.render_editor(window, cx))
            })
            .when(self.quota_open, |view| {
                view.child(self.render_quota_panel(window, cx))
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
