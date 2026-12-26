mod agents;
mod chat;
mod chat_actions;
mod codex_import;
mod context_metrics;
mod editor;
mod file_viewer;
mod git_panel;
mod palette;
mod quota;
mod settings;
mod sidebar;
mod skills_panel;
mod syntax;
mod workspace_tools;

use agents::{AgentManager, PendingTurn, TurnSummary};
use codex_import::CodexImportPanel;
use file_viewer::FileViewerState;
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
use skills_panel::SkillsPanel;
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

use crate::appearance::{self, Palette, palette};

#[derive(Clone)]
pub(in crate::ui) struct PendingAttachment {
    pub path: PathBuf,
    pub name: String,
}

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
    toast: Option<(String, bool, Instant)>,
    storage_failed: bool,
    composer: Entity<TextareaState>,
    search: Entity<InputState>,
    editor: Option<Editor>,
    agents: AgentManager,
    scroller: Entity<MessageScrollerState>,
    scroller_chat: Option<String>,
    chat_scroll_positions: HashMap<String, ListOffset>,
    composer_needs_sync: bool,
    composer_needs_clear: bool,
    folder_rx: Option<(EntityId, mpsc::Receiver<Option<Vec<PathBuf>>>)>,
    send_requested: Option<Submission>,
    local_agy: PathBuf,
    quota: QuotaState,
    expanded_tool_groups: HashSet<String>,
    collapsed_tool_groups: HashSet<String>,
    expanded_tool_items: HashSet<String>,
    expanded_permissions: HashSet<String>,
    expanded_thinking: HashSet<String>,
    collapsed_turns: HashSet<String>,
    live_tick_armed: bool,
    live_tick_frame: usize,
    copied_message: Option<(String, Instant)>,
    resizing_split: bool,
    find_open: bool,
    find_input: Entity<InputState>,
    find_cursor: usize,
    palette_open: bool,
    projects_popup_open: bool,
    projects_active_collapsed: bool,
    projects_selected: usize,
    projects_scroll: ScrollHandle,
    switcher_open: bool,
    switcher_selected: usize,
    shortcuts_open: bool,
    zen_mode: bool,
    composer_popup_open: bool,
    file_viewer: FileViewerState,
    focus_handle: FocusHandle,
    palette_input: Entity<InputState>,
    palette_selected: usize,
    palette_scroll: ScrollHandle,
    attach_rx: Option<(String, mpsc::Receiver<Option<Vec<PathBuf>>>)>,
    export_rx: Option<mpsc::Receiver<std::result::Result<String, String>>>,
    file_index_cache: HashMap<String, Vec<String>>,
    file_index_rx: Option<(String, mpsc::Receiver<Vec<String>>)>,
    git_status_cache: HashMap<String, (Instant, Option<GitStatus>)>,
    git_status_rx: Option<(String, mpsc::Receiver<Option<GitStatus>>)>,
    git_context_cache: HashMap<String, (Instant, workspace_tools::GitRepoContext)>,
    git_context_rx: Option<(String, mpsc::Receiver<workspace_tools::GitRepoContext>)>,
    window_active: bool,
    git_panel: GitDiffPanel,
    skills_panel: SkillsPanel,
    settings_panel: SettingsPanel,
    codex_import_panel: CodexImportPanel,
    recent_chats: Vec<String>,
    mru_cycle_index: usize,
    mention_selected: usize,
    display_version: u64,
    cached_display: Option<(String, u64, std::sync::Arc<Vec<ChatDisplayItem>>)>,
    composer_popup_accept_requested: bool,
    pending_attachments: HashMap<String, Vec<PendingAttachment>>,
    composer_suggestions: HashMap<String, String>,
    context_metrics_open: bool,
    conv_action_rx: Option<mpsc::Receiver<std::result::Result<String, String>>>,
    conv_action_status: Option<(bool, String)>,
}

impl Shell {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let composer = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(2, 7)
                .submit_on_enter(true)
        });
        let search = cx
            .new(|cx| InputState::new(window, cx).placeholder("Поиск проектов, чатов и сообщений"));
        let find_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Найти в текущем чате…"));
        let palette_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Перейти к чату или команде…"));
        let settings_panel = SettingsPanel {
            open: false,
            tab: settings::SettingsTab::General,
            editor_cmd: cx.new(|cx| InputState::new(window, cx).placeholder("code / cursor / zed")),
            terminal_cmd: cx.new(|cx| {
                InputState::new(window, cx).placeholder("Оставьте пустым для автовыбора")
            }),
            openai_key: cx.new(|cx| InputState::new(window, cx).placeholder("sk-...")),
            openai_url: cx
                .new(|cx| InputState::new(window, cx).placeholder("https://api.openai.com/v1")),
            deepseek_key: cx.new(|cx| InputState::new(window, cx).placeholder("sk-...")),
            deepseek_url: cx
                .new(|cx| InputState::new(window, cx).placeholder("https://api.deepseek.com")),
            kimi_key: cx.new(|cx| InputState::new(window, cx).placeholder("sk-...")),
            kimi_url: cx
                .new(|cx| InputState::new(window, cx).placeholder("https://api.moonshot.ai/v1")),
            glm_key: cx.new(|cx| InputState::new(window, cx).placeholder("api-key...")),
            glm_url: cx
                .new(|cx| InputState::new(window, cx).placeholder("https://api.z.ai/api/paas/v4")),
            tpl_slash: cx.new(|cx| InputState::new(window, cx).placeholder("команда (напр. pr)")),
            tpl_title: cx.new(|cx| InputState::new(window, cx).placeholder("Название шаблона")),
            tpl_body: cx.new(|cx| InputState::new(window, cx).placeholder("Текст промпта…")),
            error: None,
            notice: None,
            scroll_handle: ScrollHandle::new(),
            backup_rx: None,
        };
        let scroller = cx.new(|cx| MessageScrollerState::new(0, cx));
        cx.observe(&scroller, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&find_input, |this, _, _: &InputEvent, cx| {
            this.find_cursor = 0;
            this.scroll_to_find_match(cx);
            cx.notify();
        })
        .detach();
        let git_panel = GitDiffPanel::new(window, cx);
        cx.subscribe(&git_panel.filter_input, |_, _, _: &InputEvent, cx| {
            cx.notify();
        })
        .detach();
        let file_viewer = FileViewerState::new(window, cx);
        cx.subscribe(
            &file_viewer.filter_input,
            |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.file_viewer.selected = 0;
                }
                cx.notify();
            },
        )
        .detach();
        cx.subscribe(
            &file_viewer.find_input,
            |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.file_viewer.find_cursor = 0;
                    this.file_viewer_scroll_to_match(cx);
                }
                cx.notify();
            },
        )
        .detach();
        let codex_import_panel = CodexImportPanel::new(window, cx);
        cx.subscribe(
            &codex_import_panel.filter_input,
            |_, _, _: &InputEvent, cx| {
                cx.notify();
            },
        )
        .detach();
        cx.subscribe_in(
            &git_panel.commit_input,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { shift: false, .. } => {
                    this.commit_git_changes(window, cx);
                }
                _ => cx.notify(),
            },
        )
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
                    if this.has_composer_popup_candidates(&text) {
                        this.composer_popup_accept_requested = true;
                        (this.wakeup)();
                    } else if let Some(id) = this.workspace.selected_chat.clone() {
                        let busy = this.agents.get(&id).is_some_and(|a| a.busy);
                        let config_pending = this.agents.get(&id).is_some_and(|a| a.config_pending);
                        if busy && !config_pending {
                            let payload = this.take_composer_payload(&id, &text);
                            if !payload.trim().is_empty() {
                                this.queue_prompt(&id, payload, cx);
                                this.composer_popup_open = false;
                            }
                        } else if !busy && !config_pending && this.send_requested.is_none() {
                            let payload = this.take_composer_payload(&id, &text);
                            if let Some(captured) = Submission::capture(&this.workspace, &payload) {
                                this.send_requested = Some(captured);
                                this.composer_needs_clear = true;
                                this.composer_popup_open = false;
                                (this.wakeup)();
                            }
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
        cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.projects_selected = 0;
            }
            cx.notify();
        })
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
            toast: None,
            storage_failed: false,
            composer,
            search,
            editor: None,
            agents: AgentManager::default(),
            scroller,
            scroller_chat: None,
            chat_scroll_positions: HashMap::new(),
            composer_needs_sync: false,
            composer_needs_clear: false,
            folder_rx: None,
            send_requested: None,
            local_agy: cli::find_agy(),
            quota: QuotaState::default(),
            expanded_tool_groups: HashSet::new(),
            collapsed_tool_groups: HashSet::new(),
            expanded_tool_items: HashSet::new(),
            expanded_permissions: HashSet::new(),
            expanded_thinking: HashSet::new(),
            collapsed_turns: HashSet::new(),
            live_tick_armed: false,
            live_tick_frame: 0,
            copied_message: None,
            resizing_split: false,
            find_open: false,
            find_input,
            find_cursor: 0,
            palette_open: false,
            projects_popup_open: false,
            projects_active_collapsed: false,
            projects_selected: 0,
            projects_scroll: ScrollHandle::new(),
            switcher_open: false,
            switcher_selected: 0,
            shortcuts_open: false,
            zen_mode: false,
            composer_popup_open: false,
            file_viewer,
            focus_handle: cx.focus_handle(),
            palette_input,
            palette_selected: 0,
            palette_scroll: ScrollHandle::new(),
            attach_rx: None,
            export_rx: None,
            file_index_cache: HashMap::new(),
            file_index_rx: None,
            git_status_cache: HashMap::new(),
            git_status_rx: None,
            git_context_cache: HashMap::new(),
            git_context_rx: None,
            window_active: true,
            git_panel,
            skills_panel: SkillsPanel::new(window, cx),
            settings_panel,
            codex_import_panel,
            recent_chats: Vec::new(),
            mru_cycle_index: 0,
            mention_selected: 0,
            display_version: 0,
            cached_display: None,
            composer_popup_accept_requested: false,
            pending_attachments: HashMap::new(),
            composer_suggestions: HashMap::new(),
            context_metrics_open: false,
            conv_action_rx: None,
            conv_action_status: None,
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

    pub(super) fn invalidate_display_cache(&mut self) {
        self.display_version = self.display_version.wrapping_add(1);
    }

    pub(super) fn file_index_cache_key(ssh_host: Option<&str>, folders: &[String]) -> String {
        format!("{}|{}", ssh_host.unwrap_or("local"), folders.join("|"))
    }

    pub(super) fn selected_display_items(&mut self) -> std::sync::Arc<Vec<ChatDisplayItem>> {
        let Some(id) = self.workspace.selected_chat.as_deref() else {
            return std::sync::Arc::new(Vec::new());
        };
        if let Some((cached_id, cached_ver, items)) = &self.cached_display
            && cached_id == id
            && *cached_ver == self.display_version
        {
            return std::sync::Arc::clone(items);
        }
        let messages: Vec<_> = self
            .workspace
            .messages
            .iter()
            .filter(|m| m.chat_id == id)
            .cloned()
            .collect();
        let items = std::sync::Arc::new(group_chat_messages(&messages));
        self.cached_display = Some((
            id.to_owned(),
            self.display_version,
            std::sync::Arc::clone(&items),
        ));
        items
    }

    pub(super) fn find_match_indices_in(items: &[ChatDisplayItem], query: &str) -> Vec<usize> {
        if query.is_empty() {
            return Vec::new();
        }
        items
            .iter()
            .enumerate()
            .filter_map(|(idx, item)| match item {
                ChatDisplayItem::Message(m) if m.text.to_lowercase().contains(query) => Some(idx),
                ChatDisplayItem::ToolGroup { tools, .. }
                    if tools.iter().any(|t| t.text.to_lowercase().contains(query)) =>
                {
                    Some(idx)
                }
                _ => None,
            })
            .collect()
    }

    pub(super) fn find_match_indices(&mut self, query: &str) -> Vec<usize> {
        if query.is_empty() {
            return Vec::new();
        }
        let items = self.selected_display_items();
        Self::find_match_indices_in(&items, query)
    }

    pub(super) fn scroll_to_find_match(&mut self, cx: &mut Context<Self>) {
        if !self.find_open {
            return;
        }
        let query = self.find_input.read(cx).value().trim().to_lowercase();
        let matches = self.find_match_indices(&query);
        if let Some(&target_idx) = matches.get(self.find_cursor % matches.len().max(1)) {
            self.scroller.update(cx, |state, cx| {
                state.scroll_to_item(target_idx, cx);
            });
        }
    }

    pub(super) fn step_find_match(&mut self, forward: bool, cx: &mut Context<Self>) {
        let query = self.find_input.read(cx).value().trim().to_lowercase();
        let matches = self.find_match_indices(&query);
        if matches.is_empty() {
            return;
        }
        let len = matches.len();
        self.find_cursor = if forward {
            (self.find_cursor + 1) % len
        } else {
            (self.find_cursor + len - 1) % len
        };
        let target_idx = matches[self.find_cursor % len];
        self.scroller.update(cx, |state, cx| {
            state.scroll_to_item(target_idx, cx);
        });
        cx.notify();
    }

    fn sync_scroller(&mut self, reset: bool, scroll_to_end: bool, cx: &mut Context<Self>) {
        if scroll_to_end && let Some(id) = self.workspace.selected_chat.as_deref() {
            self.chat_scroll_positions.remove(id);
        }
        let count = self.selected_display_items().len();
        self.scroller.update(cx, |state, cx| {
            let old = state.item_count();
            if reset || count < old {
                state.reset(count, cx);
                state.remeasure(cx);
            } else if count > old {
                state.append(count - old, cx);
            } else if count > 0 {
                // Only remeasure the last row when streaming updates its height.
                let last = count - 1;
                state.remeasure_items(last..last + 1, cx);
            }
            if scroll_to_end {
                state.scroll_to_end(cx);
            }
        });
    }

    fn save_current_scroll_position(&mut self, cx: &App) {
        let Some(prev_id) = self.scroller_chat.as_deref() else {
            return;
        };
        let scroller = self.scroller.read(cx);
        if scroller.is_scrolled_up() {
            self.chat_scroll_positions
                .insert(prev_id.to_owned(), scroller.logical_scroll_top());
        } else {
            self.chat_scroll_positions.remove(prev_id);
        }
    }

    pub(super) fn open_overview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_current_scroll_position(cx);
        self.workspace.selected_chat = None;
        self.scroller_chat = None;
        self.projects_popup_open = false;
        self.palette_open = false;
        self.switcher_open = false;
        self.composer_popup_open = false;
        self.find_open = false;
        self.file_viewer.open = false;
        self.focus_handle.focus(window, cx);
        self.save();
        cx.notify();
    }

    fn select_chat(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.mru_cycle_index = 0;
        self.select_chat_inner(id, true, window, cx);
    }

    pub(super) fn select_chat_inner(
        &mut self,
        id: &str,
        update_mru: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let same_chat = self.scroller_chat.as_deref() == Some(id);
        if !same_chat {
            self.save_current_scroll_position(cx);
        }
        self.workspace.selected_chat = Some(id.into());
        self.projects_popup_open = false;
        if self.workspace.split_chat.as_deref() == Some(id) {
            self.workspace.split_chat = None;
        }
        if update_mru {
            self.recent_chats.retain(|c| c != id);
            self.recent_chats.insert(0, id.into());
            self.recent_chats.truncate(12);
        }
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
        let has_messages = self.workspace.messages.iter().any(|m| m.chat_id == id);
        self.composer_popup_open = !has_messages;
        self.composer.update(cx, |state, cx| {
            state.set_value(draft, window, cx);
            if !has_messages {
                state.focus(window, cx);
            }
        });
        if has_messages {
            self.focus_handle.focus(window, cx);
        }
        if !same_chat {
            self.scroller_chat = Some(id.into());
            self.sync_scroller(true, false, cx);
            if let Some(saved) = self.chat_scroll_positions.get(id).copied() {
                let restored = self
                    .scroller
                    .update(cx, |state, cx| state.scroll_to_offset(saved, cx));
                if !restored {
                    self.chat_scroll_positions.remove(id);
                }
            }
        }
        self.ensure_live_tick(window, cx);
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
                    if let Some(group_id) = &project.group_id {
                        if let Some(group) =
                            self.workspace.groups.iter_mut().find(|g| &g.id == group_id)
                        {
                            group.collapsed = false;
                        }
                    } else {
                        self.workspace.root_group_collapsed = false;
                    }
                }
                self.select_chat(&id, window, cx);
                self.save();
            }
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    fn take_composer_payload(&mut self, chat_id: &str, raw: &str) -> String {
        let mut parts = Vec::new();
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            parts.push(trimmed.to_owned());
        }
        if let Some(attachments) = self.pending_attachments.remove(chat_id) {
            let root = self
                .workspace
                .chats
                .iter()
                .find(|c| c.id == chat_id)
                .and_then(|c| c.folders.first())
                .map(PathBuf::from);
            for att in attachments {
                let display = root
                    .as_ref()
                    .and_then(|r| att.path.strip_prefix(r).ok())
                    .map(|rel| format!("@{}", rel.to_string_lossy().replace('\\', "/")))
                    .unwrap_or_else(|| att.path.to_string_lossy().into_owned());
                parts.push(display);
            }
        }
        parts.join("\n")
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
        {
            let payload = self.take_composer_payload(&id, &raw);
            if !payload.trim().is_empty() {
                self.queue_prompt(&id, payload, cx);
                self.composer_popup_open = false;
                self.focus_handle.focus(window, cx);
                self.composer
                    .update(cx, |state, cx| state.set_value("", window, cx));
            }
            return;
        }
        if let Some(id) = self.workspace.selected_chat.clone() {
            let payload = self.take_composer_payload(&id, &raw);
            if let Some(request) = Submission::capture(&self.workspace, &payload) {
                self.composer_popup_open = false;
                self.focus_handle.focus(window, cx);
                self.composer
                    .update(cx, |state, cx| state.set_value("", window, cx));
                self.submit_captured(request, window, cx);
            }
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
                live.turn_started_at = Some(Instant::now());
                live.phase = "Подключаемся к агенту…".into();
                live.thinking_text.clear();
                live.thinking_active = false;
                self.composer_suggestions.remove(&id);
                let revision = self.save();
                self.invalidate_display_cache();
                self.agents.pending.push(PendingTurn {
                    revision,
                    chat: id,
                    prompt: request.text,
                });
                self.ensure_live_tick(window, cx);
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
        let hook_dir = hook_directory(id);
        let cwd: PathBuf = if let Some(folder) = chat.folders.first() {
            folder.into()
        } else {
            let scratch = hook_dir.join("scratch");
            let _ = std::fs::create_dir_all(&scratch);
            scratch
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
        let history: Vec<(String, String)> = self
            .workspace
            .messages
            .iter()
            .filter(|m| m.chat_id == id && matches!(m.role.as_str(), "user" | "assistant"))
            .map(|m| (m.role.clone(), m.text.clone()))
            .collect();
        live.handle = Some(AgentHandle::spawn_with_wakeup(
            LaunchConfig {
                executable: self.local_agy.clone(),
                arguments: vec![],
                cwd,
                folders: chat.folders.iter().map(PathBuf::from).collect(),
                session_id: chat.session_id,
                ssh_host: chat.ssh_host,
                model: chat.cli_model,
                mode: chat.cli_mode.unwrap_or_else(|| "review".into()),
                hook_executable: std::env::current_exe()
                    .unwrap_or_else(|_| PathBuf::from("Quasar.exe")),
                hook_dir: Some(hook_dir),
                deepseek_api_key: self.workspace.settings.deepseek_api_key.clone(),
                deepseek_base_url: self.workspace.settings.deepseek_base_url.clone(),
                kimi_api_key: self.workspace.settings.kimi_api_key.clone(),
                kimi_base_url: self.workspace.settings.kimi_base_url.clone(),
                glm_api_key: self.workspace.settings.glm_api_key.clone(),
                glm_base_url: self.workspace.settings.glm_base_url.clone(),
                openai_api_key: self.workspace.settings.openai_api_key.clone(),
                openai_base_url: self.workspace.settings.openai_base_url.clone(),
                history,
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
        let Some(handle) = self.agents.get(&turn.chat).and_then(|a| a.handle.as_ref()) else {
            let reason = self
                .error
                .clone()
                .unwrap_or_else(|| "Не удалось подключиться к агенту".into());
            self.finish(&turn.chat, Some(reason), "error");
            return;
        };
        let prompt = self
            .workspace
            .take_prompt_with_handoff(&turn.chat, &turn.prompt);
        if let Err(error) = handle.prompt(prompt) {
            self.finish(&turn.chat, Some(error.to_string()), "error");
        }
    }

    fn finish(&mut self, id: &str, error: Option<String>, status: &str) {
        let is_selected = self.workspace.selected_chat.as_deref() == Some(id);
        let model_label = self
            .agents
            .get(id)
            .and_then(|live| {
                live.config.iter().find(|c| c.id == "model").and_then(|c| {
                    c.options
                        .iter()
                        .find(|o| o.value == c.current_value)
                        .map(|o| o.name.clone())
                        .or_else(|| c.selected_slug.clone())
                })
            })
            .or_else(|| {
                self.workspace
                    .chats
                    .iter()
                    .find(|c| c.id == id)
                    .and_then(|c| c.cli_model.clone())
            });
        let live = self.agents.entry(id.into());
        live.busy = false;
        live.permissions.clear();
        live.thinking_active = false;
        live.phase.clear();
        let persisted_summary = if let (Some(answer_id), Some(started)) =
            (live.answer_id.clone(), live.turn_started_at.take())
        {
            let duration = started.elapsed();
            let summary = TurnSummary {
                duration,
                tool_count: live.tools.len(),
                model_label: model_label.clone(),
                status: status.into(),
            };
            live.turn_summaries.insert(answer_id, summary);
            Some(quasar::model::MessageTurnSummary {
                duration_ms: duration.as_millis() as u64,
                tool_count: live.tools.len(),
                model_label,
                status: status.into(),
            })
        } else {
            None
        };
        if !is_selected && status != "interrupted" {
            live.unread = true;
        }
        let next_queued = if status == "complete" {
            live.queued_prompts.pop_front()
        } else {
            None
        };
        if !live.tools.is_empty() {
            for message in &mut self.workspace.messages {
                if message.chat_id == id
                    && matches!(message.status.as_str(), "pending" | "in_progress")
                    && live
                        .tools
                        .values()
                        .any(|tool_msg_id| tool_msg_id == &message.id)
                {
                    message.status = "interrupted".into();
                }
            }
        }
        let had_tools = !live.tools.is_empty();
        let mut answer_snapshot: Option<(String, bool)> = None;
        if let Some(answer_id) = &live.answer_id
            && let Some(message) = self
                .workspace
                .messages
                .iter_mut()
                .rev()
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
            if let Some(summary) = persisted_summary {
                message.turn_summary = Some(summary);
            }
            answer_snapshot = Some((message.text.clone(), message.status == "error"));
        }
        if !self.composer_suggestions.contains_key(id)
            && matches!(status, "complete" | "error")
            && let Some((answer_text, had_error)) = answer_snapshot
            && let Some(suggestion) =
                quasar::format::extract_follow_up_suggestion(&answer_text, had_error, had_tools)
        {
            self.composer_suggestions.insert(id.into(), suggestion);
        }
        if is_selected {
            self.invalidate_display_cache();
        }
        self.invalidate_chat_caches(id);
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

    fn apply_agent_event(&mut self, id: String, event: AgentEvent) -> (bool, bool) {
        if !self.workspace.chats.iter().any(|chat| chat.id == id) {
            return (false, false);
        }
        let is_selected = self.workspace.selected_chat.as_deref() == Some(id.as_str());
        let is_visible = is_selected || self.workspace.split_chat.as_deref() == Some(id.as_str());
        match event {
            AgentEvent::Executable(path) => {
                self.agents.entry(id).executable_path = Some(path);
                (is_visible, false)
            }
            AgentEvent::Ready { session_id, config } => {
                if let Some(chat) = self.workspace.chats.iter_mut().find(|c| c.id == id) {
                    chat.session_id = Some(session_id.clone());
                }
                let revision = self.save();
                let live = self.agents.entry(id);
                live.config = config;
                live.connecting = false;
                live.pending_session_save = Some((revision, session_id));
                (true, false)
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
                (is_visible, false)
            }
            AgentEvent::ConfigError(error) => {
                self.agents.entry(id).config_pending = false;
                self.error = Some(format!("Настройка agy не изменена: {error}"));
                (true, false)
            }
            AgentEvent::Permission(permission) => {
                workspace_tools::play_question_sound(self.workspace.settings.notifications_enabled);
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
                let live = self.agents.entry(id);
                live.phase = format!("Ожидает подтверждения: {}", permission.title);
                live.permissions.push(permission);
                (true, false)
            }
            AgentEvent::Update(update) => {
                let mut ui_dirty = is_visible;
                let mut scroller_dirty = false;
                match update {
                    Update::Thinking(chunk) => {
                        let live = self.agents.entry(id.clone());
                        live.thinking_text.push_str(&chunk);
                        live.thinking_active = true;
                        if live.phase != "Размышляет…" {
                            live.phase = "Размышляет…".into();
                            ui_dirty = true;
                        }
                        let answer = live.answer_id.clone();
                        if let Some(answer) = answer {
                            live.thinking_by_answer
                                .entry(answer.clone())
                                .or_default()
                                .push_str(&chunk);
                            if let Some(message) = self
                                .workspace
                                .messages
                                .iter_mut()
                                .rev()
                                .find(|m| m.id == answer)
                            {
                                message
                                    .thinking
                                    .get_or_insert_with(String::new)
                                    .push_str(&chunk);
                            }
                        }
                        if is_selected {
                            self.invalidate_display_cache();
                            scroller_dirty = true;
                        }
                    }
                    Update::Text(text) => {
                        let answer_id = self.agents.get(&id).and_then(|a| a.answer_id.clone());
                        if let Some(live) = self.agents.get_mut(&id) {
                            live.thinking_active = false;
                            if live.phase != "Пишет ответ…" {
                                live.phase = "Пишет ответ…".into();
                                ui_dirty = true;
                            }
                        }
                        if let Some(answer) = answer_id
                            && let Some(message) = self
                                .workspace
                                .messages
                                .iter_mut()
                                .rev()
                                .find(|m| m.id == answer)
                        {
                            message.text.push_str(&text);
                            message.status = "streaming".into();
                            if is_selected {
                                self.invalidate_display_cache();
                                scroller_dirty = true;
                            }
                        }
                    }
                    Update::Title(title) => {
                        self.workspace.update_chat_title(&id, &title);
                        ui_dirty = true;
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
                            let status_clone = status.clone();
                            let title_clone = title.clone();
                            let live = self.agents.entry(id.clone());
                            live.tools.insert(tool_id, message_id.clone());
                            let started = *live
                                .tool_started_at
                                .entry(message_id.clone())
                                .or_insert_with(Instant::now);
                            let completed_duration = if matches!(
                                status_clone.as_deref(),
                                Some("complete" | "failed" | "error")
                            ) {
                                let elapsed = *live
                                    .tool_durations
                                    .entry(message_id.clone())
                                    .or_insert_with(|| started.elapsed());
                                Some(elapsed.as_millis() as u64)
                            } else {
                                None
                            };
                            if let Some(message) = self
                                .workspace
                                .messages
                                .iter_mut()
                                .rev()
                                .find(|m| m.id == message_id)
                            {
                                if let Some(title) = title {
                                    message.text = title;
                                }
                                if let Some(status) = status {
                                    message.status = status;
                                }
                                if let Some(dur_ms) = completed_duration {
                                    message.tool_duration_ms = Some(dur_ms);
                                }
                                if let Some(content) = content {
                                    message.text.push_str(&format!(
                                        "\n\n```json\n{}\n```",
                                        serde_json::to_string_pretty(&content).unwrap_or_default()
                                    ));
                                }
                                let parsed = quasar::format::parse_tool_message(&message.text);
                                let phase = if let Some(cmd) = parsed.command {
                                    let short: String = cmd.chars().take(48).collect();
                                    format!("Выполняет: $ {short}")
                                } else if let Some(path) = parsed.file_path {
                                    let file = std::path::Path::new(&path)
                                        .file_name()
                                        .map(|n| n.to_string_lossy().into_owned())
                                        .unwrap_or(path);
                                    format!("{}: {file}", parsed.badge)
                                } else {
                                    format!(
                                        "Выполняет {}…",
                                        title_clone.as_deref().unwrap_or("действие")
                                    )
                                };
                                if let Some(live) = self.agents.get_mut(&id) {
                                    live.thinking_active = false;
                                    if live.phase != phase {
                                        live.phase = phase;
                                        ui_dirty = true;
                                    }
                                }
                            }
                            if is_selected {
                                self.invalidate_display_cache();
                                scroller_dirty = true;
                            }
                        }
                    }
                }
                self.dirty = true;
                (ui_dirty, scroller_dirty)
            }
            AgentEvent::Suggestion(suggestion) => {
                self.composer_suggestions.insert(id, suggestion);
                (is_selected, false)
            }
            AgentEvent::Completed(reason) => {
                self.finish(
                    &id,
                    None,
                    if reason == "cancelled" {
                        "interrupted"
                    } else {
                        "complete"
                    },
                );
                (true, is_selected)
            }
            AgentEvent::Error(error) => {
                if self.agents.get(&id).is_some_and(|a| a.busy) {
                    self.finish(&id, Some(error), "error");
                } else {
                    self.error = Some(error);
                }
                (true, is_selected)
            }
            AgentEvent::Closed => {
                let was_busy = self.agents.get(&id).is_some_and(|a| a.busy);
                if was_busy {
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
                (true, is_selected && was_busy)
            }
        }
    }

    fn process_events(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut ui_changed = false;
        let mut scroller_changed = false;
        while let Ok(event) = self.store.events.try_recv() {
            ui_changed = true;
            match event {
                StoreEvent::Loaded(mut workspace) => {
                    workspace.recover_interrupted();
                    appearance::apply(workspace.light_theme, cx);
                    self.workspace = workspace;
                    self.loaded = true;
                    self.storage_failed = false;
                    self.error = None;
                    self.invalidate_display_cache();
                    self.composer_needs_sync = true;
                    self.dirty = true;
                    scroller_changed = true;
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
                                && let Some(message) = self
                                    .workspace
                                    .messages
                                    .iter_mut()
                                    .rev()
                                    .find(|m| &m.id == answer)
                            {
                                message.status = "error".into();
                                message.text = "Запрос не отправлен: не удалось сохранить сообщение. После восстановления хранилища отправьте задачу снова.".into();
                            }
                        }
                    }
                    scroller_changed = true;
                }
            }
        }
        for (id, event) in self.agents.drain_events() {
            let (ev_ui, ev_scroll) = self.apply_agent_event(id, event);
            ui_changed |= ev_ui;
            scroller_changed |= ev_scroll;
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
            ui_changed = true;
        }
        if self.quota.poll() {
            ui_changed = true;
        }
        if self.git_panel.poll() {
            ui_changed = true;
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
            ui_changed = true;
        }
        if let Some((chat_id, rx)) = &self.attach_rx
            && let Ok(paths) = rx.try_recv()
        {
            let chat_id = chat_id.clone();
            if let Some(paths) = paths
                && self.workspace.selected_chat.as_deref() == Some(chat_id.as_str())
            {
                self.attach_dropped_paths(&chat_id, &paths, window, cx);
            }
            self.attach_rx = None;
            ui_changed = true;
        }
        if let Some(rx) = &self.conv_action_rx
            && let Ok(result) = rx.try_recv()
        {
            self.conv_action_status = Some(match result {
                Ok(msg) => (false, msg),
                Err(err) => (true, err),
            });
            self.conv_action_rx = None;
            ui_changed = true;
        }
        if let Some(rx) = &self.export_rx
            && let Ok(result) = rx.try_recv()
        {
            match result {
                Ok(msg) => {
                    let label = if msg.trim().is_empty() {
                        "Чат экспортирован в Markdown".into()
                    } else {
                        msg
                    };
                    self.show_toast(label, false, window, cx);
                }
                Err(err) => self.error = Some(err),
            }
            self.export_rx = None;
            ui_changed = true;
        }
        if self.poll_codex_import(window, cx) {
            ui_changed = true;
        }
        if let Some((key, rx)) = &self.file_index_rx
            && let Ok(files) = rx.try_recv()
        {
            let key = key.clone();
            if self.file_index_cache.len() >= 32
                && !self.file_index_cache.contains_key(&key)
                && let Some(evict) = self.file_index_cache.keys().next().cloned()
            {
                self.file_index_cache.remove(&evict);
            }
            self.file_index_cache.insert(key, files);
            self.file_index_rx = None;
            ui_changed = true;
        }
        if let Some((folder, rx)) = &self.git_status_rx
            && let Ok(status) = rx.try_recv()
        {
            let folder = folder.clone();
            if self.git_status_cache.len() >= 32
                && !self.git_status_cache.contains_key(&folder)
                && let Some(evict) = self
                    .git_status_cache
                    .iter()
                    .min_by_key(|(_, (at, _))| *at)
                    .map(|(k, _)| k.clone())
            {
                self.git_status_cache.remove(&evict);
            }
            self.git_status_cache
                .insert(folder, (Instant::now(), status));
            self.git_status_rx = None;
            ui_changed = true;
        }
        if let Some((key, rx)) = &self.git_context_rx
            && let Ok(ctx) = rx.try_recv()
        {
            let key = key.clone();
            self.git_context_cache.insert(key, (Instant::now(), ctx));
            self.git_context_rx = None;
            ui_changed = true;
        }
        if self.composer_needs_clear {
            self.composer_needs_clear = false;
            self.composer
                .update(cx, |state, cx| state.set_value("", window, cx));
            if !self.composer_popup_open {
                self.focus_handle.focus(window, cx);
            }
        }
        if self.composer_needs_sync {
            self.composer_needs_sync = false;
            if let Some(id) = self.workspace.selected_chat.clone() {
                self.select_chat(&id, window, cx);
            } else {
                self.focus_handle.focus(window, cx);
            }
        }
        if self.composer_popup_accept_requested {
            self.composer_popup_accept_requested = false;
            self.try_composer_popup_key("tab", window, cx);
        }
        if let Some(request) = self.send_requested.take() {
            self.submit_captured(request, window, cx);
        }
        if self.loaded && self.dirty {
            let any_busy = self.agents.live.values().any(|a| a.busy);
            let interval = Duration::from_millis(if self.storage_failed {
                5000
            } else if any_busy {
                4500
            } else {
                700
            });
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
        if scroller_changed {
            self.sync_scroller(false, false, cx);
        }
        if ui_changed {
            self.ensure_live_tick(window, cx);
            cx.notify();
        }
    }

    fn selected_chat_is_live(&self) -> bool {
        self.workspace
            .selected_chat
            .as_deref()
            .and_then(|id| self.agents.get(id))
            .is_some_and(|a| a.busy || a.connecting)
    }

    fn any_chat_is_live(&self) -> bool {
        self.agents.live.values().any(|a| a.busy || a.connecting)
    }

    pub(super) fn ensure_live_tick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected_live = self.selected_chat_is_live();
        if (!selected_live && !self.any_chat_is_live()) || self.live_tick_armed {
            return;
        }
        self.live_tick_armed = true;
        let interval = Duration::from_millis(if selected_live { 150 } else { 1000 });
        let executor = cx.background_executor().clone();
        cx.spawn_in(window, async move |this, cx| {
            executor.timer(interval).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.live_tick_armed = false;
                if this.any_chat_is_live() {
                    this.live_tick_frame = this.live_tick_frame.wrapping_add(1);
                    this.ensure_live_tick(window, cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(in crate::ui) fn show_toast(
        &mut self,
        message: impl Into<String>,
        is_error: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let created = Instant::now();
        self.toast = Some((message.into(), is_error, created));
        if !is_error {
            let executor = cx.background_executor().clone();
            cx.spawn_in(window, async move |this, cx| {
                executor.timer(Duration::from_millis(2800)).await;
                let _ = this.update(cx, |this, cx| {
                    if this.toast.as_ref().is_some_and(|(_, _, at)| *at == created) {
                        this.toast = None;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        cx.notify();
    }

    fn render_toast(&self, colors: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (msg, is_error) = if let Some(err) = &self.error {
            (err.clone(), true)
        } else if let Some((msg, is_err, _)) = &self.toast {
            (msg.clone(), *is_err)
        } else {
            return None;
        };
        let accent = if is_error {
            colors.error_text
        } else {
            colors.green
        };
        let bg = if is_error {
            colors.error_bg
        } else {
            colors.elevated
        };
        Some(
            div()
                .id("floating-toast")
                .occlude()
                .absolute()
                .top(px(62.))
                .right(px(20.))
                .max_w(px(420.))
                .px_3p5()
                .py_2()
                .rounded_xl()
                .bg(rgb(bg))
                .border_1()
                .border_color(rgb(if is_error {
                    colors.error_text
                } else {
                    colors.border
                }))
                .shadow_xl()
                .flex()
                .items_center()
                .gap_2p5()
                .child(
                    div()
                        .flex_shrink_0()
                        .size(px(7.))
                        .rounded_full()
                        .bg(rgb(accent)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(if is_error {
                            colors.error_text
                        } else {
                            colors.text
                        }))
                        .child(msg),
                )
                .child(
                    Button::new("dismiss-toast")
                        .label("×")
                        .ghost()
                        .small()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.error = None;
                            this.toast = None;
                            cx.notify();
                        })),
                )
                .with_animation(
                    "toast-enter",
                    Animation::new(Duration::from_millis(150)).with_easing(ease_out_quint()),
                    |el, delta| el.opacity(0.35 + 0.65 * delta).mt(px((1.0 - delta) * 6.0)),
                )
                .into_any_element(),
        )
    }

    pub(super) fn answer_pending_permission(
        &mut self,
        approve: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(chat_id) = self.workspace.selected_chat.clone() else {
            return false;
        };
        self.answer_chat_permission(&chat_id, approve, cx)
    }

    pub(super) fn answer_chat_permission_option(
        &mut self,
        chat_id: &str,
        req_id: String,
        option_id: String,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(live) = self.agents.get_mut(chat_id) else {
            return false;
        };
        let Some(perm) = live.permissions.iter().find(|p| p.id == req_id).cloned() else {
            return false;
        };
        let is_reject = option_id.contains("reject") || option_id.contains("deny");
        if let Some(handle) = &live.handle {
            handle.answer_permission(req_id.clone(), Some(option_id));
        }
        live.permissions.retain(|p| p.id != req_id);
        live.phase = if is_reject {
            format!("Отклонено: {}", perm.title)
        } else {
            format!("Разрешено: {}", perm.title)
        };
        cx.notify();
        true
    }

    pub(super) fn answer_chat_permission(
        &mut self,
        chat_id: &str,
        approve: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(live) = self.agents.get_mut(chat_id) else {
            return false;
        };
        let Some(perm) = live.permissions.first().cloned() else {
            return false;
        };
        let option_id = if approve {
            perm.options
                .iter()
                .find(|o| o.is_primary)
                .or_else(|| perm.options.first())
                .map(|o| o.id.clone())
        } else {
            perm.options
                .iter()
                .find(|o| o.id == "reject_once")
                .or_else(|| perm.options.last())
                .map(|o| o.id.clone())
        };
        if let Some(handle) = &live.handle {
            handle.answer_permission(perm.id.clone(), option_id);
        }
        live.permissions.retain(|p| p.id != perm.id);
        live.phase = if approve {
            format!("Разрешено: {}", perm.title)
        } else {
            format!("Отклонено: {}", perm.title)
        };
        cx.notify();
        true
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
                self.ensure_git_context(folder, chat.ssh_host.as_deref());
            }
            let cache_key = Self::file_index_cache_key(chat.ssh_host.as_deref(), &chat.folders);
            self.ensure_file_index(&cache_key, &chat.folders, chat.ssh_host.as_deref());
        }
        let colors = palette(cx);
        let scale = self.workspace.settings.clamped_font_scale();
        div()
            .relative()
            .size_full()
            .track_focus(&self.focus_handle)
            .flex()
            .bg(rgb(colors.bg))
            .text_color(rgb(colors.text))
            .font_family(component::Theme::global(cx).font_family.clone())
            .text_size(px(14. * scale))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.handle_global_key(event, window, cx);
            }))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                if this.resizing_split {
                    let total = f32::from(window.viewport_size().width);
                    let width = (total - f32::from(event.position.x)).clamp(300.0, 760.0);
                    this.workspace.split_width = Some(width);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.resizing_split {
                        this.resizing_split = false;
                        this.save();
                        cx.notify();
                    }
                }),
            )
            .child(self.render_chat(window, cx))
            .when(self.workspace.split_chat.is_some(), |view| {
                view.child(self.render_split_pane(window, cx))
            })
            .when(
                !self.palette_open
                    && !self.projects_popup_open
                    && !self.composer_popup_open
                    && !self.switcher_open
                    && !self.file_viewer.open
                    && !self.shortcuts_open
                    && !self.settings_panel.open
                    && !self.git_panel.open
                    && !self.skills_panel.open
                    && !self.codex_import_panel.open
                    && !self.context_metrics_open
                    && !self.quota.open
                    && self.editor.is_none(),
                |view| view.children(self.render_live_dock(colors, cx)),
            )
            .when(self.quota.open, |view| {
                view.child(self.render_quota_panel(window, cx))
            })
            .when(self.context_metrics_open, |view| {
                view.child(self.render_context_metrics_dialog(window, cx))
            })
            .when(self.git_panel.open, |view| {
                view.child(self.render_git_panel(window, cx))
            })
            .when(self.skills_panel.open, |view| {
                view.child(self.render_skills_panel(window, cx))
            })
            .when(self.settings_panel.open, |view| {
                view.child(self.render_settings(window, cx))
            })
            .when(self.projects_popup_open, |view| {
                view.child(self.render_projects_popup(window, cx))
            })
            .when(self.codex_import_panel.open, |view| {
                view.child(self.render_codex_import_dialog(window, cx))
            })
            .when(self.editor.is_some(), |view| {
                view.child(self.render_editor(window, cx))
            })
            .when(self.switcher_open, |view| {
                view.child(self.render_mru_switcher(window, cx))
            })
            .when(self.composer_popup_open, |view| {
                view.child(self.render_composer_popup(window, cx))
            })
            .when(self.file_viewer.open, |view| {
                view.child(self.render_file_viewer(window, cx))
            })
            .when(self.shortcuts_open, |view| {
                view.child(self.render_shortcuts_popup(window, cx))
            })
            .when(self.palette_open, |view| {
                view.child(self.render_palette(window, cx))
            })
            .children(self.render_toast(colors, cx))
    }
}

pub(super) fn render_vertical_scrollbar(handle: &ScrollHandle, colors: Palette) -> Option<Div> {
    let scroll_max = handle.max_offset();
    let scroll_view = handle.bounds().size;
    let scroll_off = handle.offset();
    if scroll_max.y > px(1.0) && scroll_view.height > px(1.0) {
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

pub(in crate::ui) fn hook_directory(chat_id: &str) -> PathBuf {
    data_directory().join("hooks").join(chat_id)
}
