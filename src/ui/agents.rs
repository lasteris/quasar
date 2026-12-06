use quasar::cli::{AgentEvent, AgentHandle, ConfigControl, PermissionRequest};
use std::{
    collections::{HashMap, VecDeque},
    sync::mpsc,
    time::{Duration, Instant},
};

#[derive(Clone)]
pub(super) struct TurnSummary {
    pub duration: Duration,
    pub tool_count: usize,
    pub model_label: Option<String>,
    pub status: String,
}

#[derive(Default)]
pub(super) struct LiveChat {
    pub handle: Option<AgentHandle>,
    pub busy: bool,
    pub answer_id: Option<String>,
    pub permissions: Vec<PermissionRequest>,
    pub config: Vec<ConfigControl>,
    pub connecting: bool,
    pub config_pending: bool,
    pub executable_path: Option<String>,
    pub tools: HashMap<String, String>,
    pub pending_session_save: Option<(u64, String)>,
    pub unread: bool,
    pub queued_prompts: VecDeque<String>,
    pub turn_started_at: Option<Instant>,
    pub phase: String,
    pub thinking_text: String,
    pub thinking_active: bool,
    pub thinking_by_answer: HashMap<String, String>,
    pub tool_started_at: HashMap<String, Instant>,
    pub tool_durations: HashMap<String, Duration>,
    pub turn_summaries: HashMap<String, TurnSummary>,
}

pub(super) struct PendingTurn {
    pub revision: u64,
    pub chat: String,
    pub prompt: String,
}

#[derive(Default)]
pub(super) struct AgentManager {
    pub live: HashMap<String, LiveChat>,
    retiring: Vec<AgentHandle>,
    pub pending: Vec<PendingTurn>,
}

impl AgentManager {
    pub fn get(&self, id: &str) -> Option<&LiveChat> {
        self.live.get(id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut LiveChat> {
        self.live.get_mut(id)
    }

    pub fn entry(&mut self, id: String) -> &mut LiveChat {
        self.live.entry(id).or_default()
    }

    pub fn retire(&mut self, id: &str) {
        self.pending.retain(|turn| turn.chat != id);
        if let Some(live) = self.live.remove(id)
            && let Some(handle) = live.handle
        {
            handle.request_shutdown();
            self.retiring.push(handle);
        }
    }

    pub fn drain_events(&mut self) -> Vec<(String, AgentEvent)> {
        self.retiring.retain(|handle| {
            loop {
                match handle.events.try_recv() {
                    Ok(AgentEvent::Closed) | Err(mpsc::TryRecvError::Disconnected) => return false,
                    Err(mpsc::TryRecvError::Empty) => return true,
                    Ok(_) => {}
                }
            }
        });
        let mut events = Vec::new();
        for (id, live) in &self.live {
            if let Some(handle) = &live.handle {
                while let Ok(event) = handle.events.try_recv() {
                    events.push((id.clone(), event));
                }
            }
        }
        events
    }

    pub fn release_persisted_sessions(&mut self, revision: u64) {
        for live in self.live.values_mut() {
            if let Some((required, sid)) = &live.pending_session_save
                && *required <= revision
            {
                if let Some(handle) = &live.handle {
                    handle.session_persisted(sid.clone());
                }
                live.pending_session_save = None;
            }
        }
    }

    pub fn take_ready_turns(&mut self, revision: u64) -> Vec<PendingTurn> {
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
        ready
    }

    pub fn unsaved_busy_chats(&self) -> Vec<String> {
        self.live
            .iter()
            .filter(|(_, live)| live.busy && live.pending_session_save.is_some())
            .map(|(id, _)| id.clone())
            .collect()
    }

    pub fn shutdown_all(&mut self) -> Vec<(String, AgentEvent)> {
        for handle in &self.retiring {
            handle.request_shutdown();
        }
        for live in self.live.values() {
            if let Some(handle) = &live.handle {
                handle.request_shutdown();
            }
        }
        let mut final_events = Vec::new();
        for (id, live) in &mut self.live {
            if let Some(handle) = &mut live.handle {
                handle.shutdown();
                final_events.extend(handle.events.try_iter().map(|event| (id.clone(), event)));
            }
        }
        self.live.clear();
        self.retiring.clear();
        final_events
    }
}
