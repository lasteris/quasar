mod agents;
mod chat;
mod chat_actions;
mod editor;
mod git_panel;
mod palette;
mod quota;
mod settings;
mod sidebar;
mod workspace_tools;

use agents::{AgentManager, PendingTurn};
use git_panel::GitDiffPanel;
use gpui_kit::component::{
    Disableable, Icon, Selectable, Sizable,
    button::{Button, ButtonVariants},
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    menu::{ContextMenuExt, DropdownMenu, PopupMenu, PopupMenuItem},
    message_scroller::{MessageScroller, MessageScrollerState},
};
use gpui_kit::{prelude::*, *};
use quasar::{
    cli::{self, AgentEvent, AgentHandle, LaunchConfig, Update, Wakeup},
    format::{ChatDisplayItem, GitStatus, group_chat_messages},
    model::{Submission, Workspace, valid_name},
    store::{StoreEvent, StoreHandle},
};
use quota::QuotaState;
use settings::SettingsPanel;
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{Arc, mpsc},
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
    default_model: Entity<InputState>,
    default_mode: Option<String>,
    starter_prompt: Entity<InputState>,
    local_folders: Vec<String>,
    remote_folders: Vec<String>,
    new_group: bool,
    remote: bool,
    group: Option<String>,
    error: Option<String>,
}
pub struct Shell {
    workspace: Workspace,
    store: StoreHandle,
    wakeup: Wakeup,
    save_timer_armed: bool,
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
    agents: AgentManager,
    scroller: Entity<MessageScrollerState>,
    composer_needs_sync: bool,
    composer_needs_clear: bool,
    folder_rx: Option<(EntityId, mpsc::Receiver<Option<Vec<PathBuf>>>)>,
    send_requested: Option<Submission>,
    local_agy: PathBuf,
    quota: QuotaState,
    expanded_tool_groups: HashSet<String>,
    expanded_tool_items: HashSet<String>,
    expanded_permissions: HashSet<String>,
    copied_message: Option<(String, Instant)>,
    resizing_sidebar: bool,
    find_open: bool,
    find_input: Entity<InputState>,
    find_cursor: usize,
    palette_open: bool,
    palette_input: Entity<InputState>,
    palette_selected: usize,
    attach_rx: Option<(String, mpsc::Receiver<Option<Vec<PathBuf>>>)>,
    export_rx: Option<mpsc::Receiver<std::result::Result<String, String>>>,
    file_index_cache: HashMap<String, Vec<String>>,
    file_index_rx: Option<(String, mpsc::Receiver<Vec<String>>)>,
    git_status_cache: HashMap<String, (Instant, Option<GitStatus>)>,
    git_status_rx: Option<(String, mpsc::Receiver<Option<GitStatus>>)>,
    window_active: bool,
    git_panel: GitDiffPanel,
    settings_panel: SettingsPanel,
    recent_chats: Vec<String>,
    mention_selected: usize,
}

impl Shell {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let composer = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(2, 7)
                .submit_on_enter(true)
                .placeholder("Напишите задачу…")
        });
        let search = cx
            .new(|cx| InputState::new(window, cx).placeholder("Поиск проектов, чатов и сообщений"));
        let find_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Найти в текущем чате…"));
        let palette_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Перейти к чату или команде…"));
        let settings_panel = SettingsPanel {
            open: false,
            editor_cmd: cx.new(|cx| InputState::new(window, cx).placeholder("code / cursor / zed")),
            terminal_cmd: cx.new(|cx| {
                InputState::new(window, cx).placeholder("Оставьте пустым для Windows Terminal")
            }),
            tpl_slash: cx.new(|cx| InputState::new(window, cx).placeholder("команда (напр. pr)")),
            tpl_title: cx.new(|cx| InputState::new(window, cx).placeholder("Название шаблона")),
            tpl_body: cx.new(|cx| InputState::new(window, cx).placeholder("Текст промпта…")),
            error: None,
            notice: None,
            backup_rx: None,
        };
        let scroller = cx.new(|cx| MessageScrollerState::new(0, cx));
        cx.observe(&scroller, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&find_input, |this, _, _: &InputEvent, cx| {
            this.find_cursor = 0;
            cx.notify();
        })
        .detach();
        cx.subscribe(&palette_input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.palette_selected = 0;
            }
            cx.notify();
        })
        .detach();
        cx.subscribe(&composer, |this, input, event, cx| {
            match event {
                InputEvent::PressEnter { shift: false, .. } => {
                    let text = input.read(cx).value().to_string();
                    if let Some(id) = this.workspace.selected_chat.clone() {
                        let busy = this.agents.get(&id).is_some_and(|a| a.busy);
                        let config_pending = this.agents.get(&id).is_some_and(|a| a.config_pending);
                        if busy && !config_pending && !text.trim().is_empty() {
                            this.queue_prompt(&id, text.trim().to_owned(), cx);
                        } else if !busy && !config_pending && this.send_requested.is_none() {
                            this.send_requested = Submission::capture(&this.workspace, &text);
                            (this.wakeup)();
                        }
                    }
                }
                InputEvent::Change => {
                    this.mention_selected = 0;
                    if let Some(id) = &this.workspace.selected_chat
                        && let Some(chat) = this.workspace.chats.iter_mut().find(|c| &c.id == id)
                    {
                        chat.draft = input.read(cx).value().to_string();
                        this.dirty = true;
                        (this.wakeup)();
                    }
                }
                _ => {}
            }
            cx.notify();
        })
        .detach();
        cx.subscribe(&search, |_, _, _: &InputEvent, cx| cx.notify())
            .detach();
        let (wake_tx, wake_rx) = async_channel::bounded::<()>(1);
        let wakeup: Wakeup = Arc::new(move || {
            let _ = wake_tx.try_send(());
        });
        cx.spawn_in(window, async move |this, cx| {
            while wake_rx.recv().await.is_ok() {
                while wake_rx.try_recv().is_ok() {}
                if this
                    .update_in(cx, |this, window, cx| this.process_events(window, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        let mut shell = Self {
            workspace: Workspace::default(),
            store: StoreHandle::spawn_with_wakeup(data_directory(), Some(wakeup.clone())),
            wakeup,
            save_timer_armed: false,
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
            agents: AgentManager::default(),
            scroller,
            composer_needs_sync: false,
            composer_needs_clear: false,
            folder_rx: None,
            send_requested: None,
            local_agy: cli::find_agy(),
            quota: QuotaState::default(),
            expanded_tool_groups: HashSet::new(),
            expanded_tool_items: HashSet::new(),
            expanded_permissions: HashSet::new(),
            copied_message: None,
            resizing_sidebar: false,
            find_open: false,
            find_input,
            find_cursor: 0,
            palette_open: false,
            palette_input,
            palette_selected: 0,
            attach_rx: None,
            export_rx: None,
            file_index_cache: HashMap::new(),
            file_index_rx: None,
            git_status_cache: HashMap::new(),
            git_status_rx: None,
            window_active: true,
            git_panel: GitDiffPanel::default(),
            settings_panel,
            recent_chats: Vec::new(),
            mention_selected: 0,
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

    fn selected_display_items(&self) -> Vec<ChatDisplayItem> {
        let Some(id) = self.workspace.selected_chat.as_deref() else {
            return Vec::new();
        };
        let messages: Vec<_> = self
            .workspace
            .messages
            .iter()
            .filter(|m| m.chat_id == id)
            .cloned()
            .collect();
        group_chat_messages(&messages)
    }

    fn sync_scroller(&mut self, reset: bool, scroll_to_end: bool, cx: &mut Context<Self>) {
        let count = self.selected_display_items().len();
        self.scroller.update(cx, |state, cx| {
            let old = state.item_count();
            if reset || count < old {
                state.reset(count, cx);
            } else if count > old {
                state.append(count - old, cx);
            }
            state.remeasure(cx);
            if scroll_to_end {
                state.scroll_to_end(cx);
            }
        });
    }

    fn select_chat(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.workspace.selected_chat = Some(id.into());
        if self.workspace.split_chat.as_deref() == Some(id) {
            self.workspace.split_chat = None;
        }
        self.recent_chats.retain(|c| c != id);
        self.recent_chats.insert(0, id.into());
        self.recent_chats.truncate(12);
        if let Some(live) = self.agents.get_mut(id) {
            live.unread = false;
        }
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
        self.sync_scroller(true, false, cx);
        self.dirty = true;
        (self.wakeup)();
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

    fn queue_prompt(&mut self, chat_id: &str, text: String, cx: &mut Context<Self>) {
        if text.trim().is_empty() {
            return;
        }
        self.agents
            .entry(chat_id.into())
            .queued_prompts
            .push_back(text);
        if let Some(chat) = self.workspace.chats.iter_mut().find(|c| c.id == chat_id) {
            chat.draft.clear();
        }
        self.composer_needs_clear = true;
        self.dirty = true;
        (self.wakeup)();
        cx.notify();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raw = self.composer.read(cx).value().to_string();
        if let Some(id) = self.workspace.selected_chat.clone()
            && self
                .agents
                .get(&id)
                .is_some_and(|a| a.busy && !a.config_pending)
            && !raw.trim().is_empty()
        {
            self.agents
                .entry(id.clone())
                .queued_prompts
                .push_back(raw.trim().to_owned());
            if let Some(chat) = self.workspace.chats.iter_mut().find(|c| c.id == id) {
                chat.draft.clear();
            }
            self.composer
                .update(cx, |state, cx| state.set_value("", window, cx));
            self.dirty = true;
            cx.notify();
            return;
        }
        if let Some(request) = Submission::capture(&self.workspace, &raw) {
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
                let live = self.agents.entry(id.clone());
                live.busy = true;
                live.answer_id = Some(answer_id);
                live.permissions.clear();
                live.tools.clear();
                let revision = self.save();
                self.agents.pending.push(PendingTurn {
                    revision,
                    chat: id,
                    prompt: request.text,
                });
                if selected {
                    self.sync_scroller(false, true, cx);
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
        let live = self.agents.entry(id.into());
        live.connecting = true;
        live.config_pending = false;
        live.config.clear();
        live.executable_path = if chat.ssh_host.is_none() {
            Some(self.local_agy.to_string_lossy().into())
        } else {
            None
        };
        live.handle = Some(AgentHandle::spawn_with_wakeup(
            LaunchConfig {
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
            },
            Some(self.wakeup.clone()),
        ));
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
        let is_selected = self.workspace.selected_chat.as_deref() == Some(id);
        let live = self.agents.entry(id.into());
        live.busy = false;
        live.permissions.clear();
        if !is_selected && status != "interrupted" {
            live.unread = true;
        }
        let next_queued = if status == "complete" {
            live.queued_prompts.pop_front()
        } else {
            None
        };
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
        if !self.window_active && matches!(status, "complete" | "error") {
            let title = self
                .workspace
                .chats
                .iter()
                .find(|c| c.id == id)
                .map(|c| c.title.clone())
                .unwrap_or_else(|| "Quasar".into());
            let body = if status == "error" {
                format!("Ошибка в чате «{title}»")
            } else {
                format!("Готов ответ в чате «{title}»")
            };
            workspace_tools::notify_windows(
                self.workspace.settings.notifications_enabled,
                "Quasar",
                &body,
            );
        }
        self.save();
        if let Some(text) = next_queued {
            self.send_requested = Some(Submission {
                chat_id: id.into(),
                text,
            });
            (self.wakeup)();
        }
    }

    fn stop(&mut self, id: &str, cx: &mut Context<Self>) {
        let waiting_for_save = self.agents.pending.iter().any(|p| p.chat == id);
        self.agents.pending.retain(|p| p.chat != id);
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
            AgentEvent::Executable(path) => self.agents.entry(id).executable_path = Some(path),
            AgentEvent::Ready { session_id, config } => {
                if let Some(chat) = self.workspace.chats.iter_mut().find(|c| c.id == id) {
                    chat.session_id = Some(session_id.clone());
                }
                let revision = self.save();
                let live = self.agents.entry(id);
                live.config = config;
                live.connecting = false;
                live.pending_session_save = Some((revision, session_id));
            }
            AgentEvent::Config(config) => {
                if let Some(chat) = self.workspace.chats.iter_mut().find(|c| c.id == id) {
                    chat.cli_model = config
                        .iter()
                        .find(|c| c.id == "model")
                        .and_then(|c| c.selected_slug.clone());
                    chat.cli_mode = config
                        .iter()
                        .find(|c| c.id == "mode")
                        .map(|c| c.current_value.clone());
                }
                let live = self.agents.entry(id);
                live.config = config;
                live.config_pending = false;
                live.connecting = false;
                self.save();
            }
            AgentEvent::ConfigError(error) => {
                self.agents.entry(id).config_pending = false;
                self.error = Some(format!("Настройка agy не изменена: {error}"))
            }
            AgentEvent::Permission(permission) => {
                if !self.window_active {
                    let chat_title = self
                        .workspace
                        .chats
                        .iter()
                        .find(|c| c.id == id)
                        .map(|c| c.title.clone())
                        .unwrap_or_else(|| "Quasar".into());
                    workspace_tools::notify_windows(
                        self.workspace.settings.notifications_enabled,
                        "Quasar · Требуется подтверждение",
                        &format!("«{chat_title}»: {}", permission.title),
                    );
                }
                self.agents.entry(id).permissions.push(permission);
            }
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

    fn process_events(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
                    self.agents.release_persisted_sessions(revision);
                    for turn in self.agents.take_ready_turns(revision) {
                        self.dispatch(turn);
                    }
                }
                StoreEvent::Error(error) => {
                    self.error = Some(format!("Хранилище: {error}"));
                    self.storage_failed = true;
                    self.dirty = true;
                    self.last_save = Instant::now();
                    for id in self.agents.unsaved_busy_chats() {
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
                    for pending in std::mem::take(&mut self.agents.pending) {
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
        for (id, event) in self.agents.drain_events() {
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
        if self.quota.poll() {
            changed = true;
        }
        if self.git_panel.poll() {
            changed = true;
        }
        if let Some(rx) = &self.settings_panel.backup_rx
            && let Ok(result) = rx.try_recv()
        {
            match result {
                Ok(msg) if !msg.is_empty() => {
                    self.settings_panel.notice = Some(msg);
                    self.settings_panel.error = None;
                }
                Ok(_) => {}
                Err(err) => self.settings_panel.error = Some(err),
            }
            self.settings_panel.backup_rx = None;
            changed = true;
        }
        if let Some((chat_id, rx)) = &self.attach_rx
            && let Ok(paths) = rx.try_recv()
        {
            if let Some(paths) = paths
                && self.workspace.selected_chat.as_deref() == Some(chat_id.as_str())
            {
                let root = self
                    .workspace
                    .chats
                    .iter()
                    .find(|c| &c.id == chat_id)
                    .and_then(|c| c.folders.first())
                    .map(PathBuf::from);
                let mut current = self.composer.read(cx).value().to_string();
                for path in paths {
                    let display = root
                        .as_ref()
                        .and_then(|r| path.strip_prefix(r).ok())
                        .map(|rel| format!("@{}", rel.to_string_lossy().replace('\\', "/")))
                        .unwrap_or_else(|| path.to_string_lossy().into_owned());
                    if !current.is_empty() && !current.ends_with(char::is_whitespace) {
                        current.push(' ');
                    }
                    current.push_str(&display);
                }
                self.composer.update(cx, |state, cx| {
                    state.set_value(current.clone(), window, cx);
                    state.focus(window, cx);
                });
                if let Some(chat) = self.workspace.chats.iter_mut().find(|c| &c.id == chat_id) {
                    chat.draft = current;
                }
                self.dirty = true;
            }
            self.attach_rx = None;
            changed = true;
        }
        if let Some(rx) = &self.export_rx
            && let Ok(result) = rx.try_recv()
        {
            if let Err(err) = result {
                self.error = Some(err);
            }
            self.export_rx = None;
            changed = true;
        }
        if let Some((key, rx)) = &self.file_index_rx
            && let Ok(files) = rx.try_recv()
        {
            let key = key.clone();
            self.file_index_cache.insert(key, files);
            self.file_index_rx = None;
            changed = true;
        }
        if let Some((folder, rx)) = &self.git_status_rx
            && let Ok(status) = rx.try_recv()
        {
            let folder = folder.clone();
            self.git_status_cache
                .insert(folder, (Instant::now(), status));
            self.git_status_rx = None;
            changed = true;
        }
        if self.composer_needs_clear {
            self.composer_needs_clear = false;
            self.composer
                .update(cx, |state, cx| state.set_value("", window, cx));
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
        if self.loaded && self.dirty {
            let interval = Duration::from_millis(if self.storage_failed { 5000 } else { 700 });
            let elapsed = self.last_save.elapsed();
            if elapsed >= interval {
                self.save();
            } else if !self.save_timer_armed {
                self.save_timer_armed = true;
                let remaining = interval - elapsed;
                let executor = cx.background_executor().clone();
                let wakeup = self.wakeup.clone();
                cx.spawn_in(window, async move |this, cx| {
                    executor.timer(remaining).await;
                    let _ = this.update(cx, |this, _| {
                        this.save_timer_armed = false;
                    });
                    wakeup();
                })
                .detach();
            }
        }
        if changed {
            self.sync_scroller(false, false, cx);
            cx.notify();
        }
    }
}

impl Drop for Shell {
    fn drop(&mut self) {
        let final_events = self.agents.shutdown_all();
        for (id, event) in final_events {
            self.apply_agent_event(id, event);
        }
        self.workspace.recover_interrupted();
        if self.loaded {
            self.store.save(self.revision + 1, self.workspace.clone());
        }
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.window_active = window.is_window_active();
        if let Some(chat) = self
            .workspace
            .selected_chat
            .as_ref()
            .and_then(|id| self.workspace.chats.iter().find(|c| &c.id == id))
            .cloned()
        {
            if let Some(folder) = chat.folders.first() {
                self.ensure_git_status(folder, chat.ssh_host.as_deref());
            }
            let cache_key = format!(
                "{}|{}",
                chat.ssh_host.as_deref().unwrap_or("local"),
                chat.folders.join("|")
            );
            self.ensure_file_index(&cache_key, &chat.folders, chat.ssh_host.as_deref());
        }
        let colors = palette(cx);
        let scale = self.workspace.settings.clamped_font_scale();
        div()
            .relative()
            .size_full()
            .flex()
            .bg(rgb(colors.bg))
            .text_color(rgb(colors.text))
            .font_family(component::Theme::global(cx).font_family.clone())
            .text_size(px(14. * scale))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.handle_global_key(event, window, cx);
            }))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                if this.resizing_sidebar {
                    let width = f32::from(event.position.x).clamp(220.0, 520.0);
                    this.workspace.sidebar_width = Some(width);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.resizing_sidebar {
                        this.resizing_sidebar = false;
                        this.save();
                        cx.notify();
                    }
                }),
            )
            .when(!self.workspace.sidebar_hidden, |view| {
                view.child(self.render_sidebar(window, cx))
            })
            .child(self.render_chat(window, cx))
            .when(self.workspace.split_chat.is_some(), |view| {
                view.child(self.render_split_pane(window, cx))
            })
            .when(self.editor.is_some(), |view| {
                view.child(self.render_editor(window, cx))
            })
            .when(self.quota.open, |view| {
                view.child(self.render_quota_panel(window, cx))
            })
            .when(self.git_panel.open, |view| {
                view.child(self.render_git_panel(window, cx))
            })
            .when(self.settings_panel.open, |view| {
                view.child(self.render_settings(window, cx))
            })
            .when(self.palette_open, |view| {
                view.child(self.render_palette(window, cx))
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
