use crate::{
    cli::Wakeup,
    model::{AppSettings, Chat, Group, Message, Project, PromptTemplate, Workspace},
};
use anyhow::{Context, Result, ensure};
use redb::{Database, ReadableTable, TableDefinition};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender},
    thread::{self, JoinHandle},
    time::Duration,
};

const META_TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("q_meta");
const GROUP_TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("q_group");
const PROJECT_TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("q_project");
const CHAT_TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("q_chat");
const MESSAGE_TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("q_message");

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Metadata {
    version: i64,
    selected_chat: Option<String>,
    sidebar_hidden: Option<bool>,
    light_theme: Option<bool>,
    #[serde(default)]
    sidebar_width: Option<f32>,
    #[serde(default)]
    show_archived: Option<bool>,
    #[serde(default)]
    root_group_collapsed: Option<bool>,
    #[serde(default)]
    split_chat: Option<String>,
    #[serde(default)]
    split_width: Option<f32>,
    #[serde(default)]
    templates: Vec<PromptTemplate>,
    #[serde(default)]
    settings: AppSettings,
    groups: Vec<String>,
    projects: Vec<String>,
    chats: Vec<String>,
    messages: Vec<String>,
}

pub struct Store {
    db: Database,
    last: Workspace,
    saves_since_compact: usize,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        std::fs::create_dir_all(path).context("Не удалось создать каталог базы")?;
        let file = path.join("quasar.redb");
        let db = Database::create(&file)
            .context("Не удалось открыть redb. Возможно, уже запущен другой экземпляр Quasar")?;
        let tx = db.begin_write()?;
        {
            let _ = tx.open_table(META_TABLE)?;
            let _ = tx.open_table(GROUP_TABLE)?;
            let _ = tx.open_table(PROJECT_TABLE)?;
            let _ = tx.open_table(CHAT_TABLE)?;
            let _ = tx.open_table(MESSAGE_TABLE)?;
        }
        tx.commit()?;
        let mut store = Self {
            db,
            last: Workspace::default(),
            saves_since_compact: 0,
        };
        store.last = store.load()?;
        Ok(store)
    }

    pub fn load(&self) -> Result<Workspace> {
        let tx = self.db.begin_read()?;
        let meta = {
            let table = tx.open_table(META_TABLE)?;
            match table.get("workspace")? {
                Some(bytes) => Some(serde_json::from_slice::<Metadata>(bytes.value())?),
                None => None,
            }
        };
        let mut ws = Workspace {
            groups: read_table::<Group>(&tx, GROUP_TABLE)?,
            projects: read_table::<Project>(&tx, PROJECT_TABLE)?,
            chats: read_table::<Chat>(&tx, CHAT_TABLE)?,
            messages: read_table::<Message>(&tx, MESSAGE_TABLE)?,
            selected_chat: None,
            sidebar_hidden: false,
            light_theme: false,
            sidebar_width: None,
            show_archived: false,
            root_group_collapsed: false,
            split_chat: None,
            split_width: None,
            templates: Vec::new(),
            settings: AppSettings::default(),
        };
        if let Some(meta) = meta {
            ensure!(
                meta.version == 1,
                "Неизвестная версия базы: {}",
                meta.version
            );
            restore_order_lenient(&mut ws.groups, &meta.groups, |v| &v.id, "groups");
            restore_order_lenient(&mut ws.projects, &meta.projects, |v| &v.id, "projects");
            restore_order_lenient(&mut ws.chats, &meta.chats, |v| &v.id, "chats");
            restore_order_lenient(&mut ws.messages, &meta.messages, |v| &v.id, "messages");
            ws.selected_chat = meta
                .selected_chat
                .filter(|sid| ws.chats.iter().any(|c| &c.id == sid));
            ws.sidebar_hidden = meta.sidebar_hidden.unwrap_or(false);
            ws.light_theme = meta.light_theme.unwrap_or(false);
            ws.sidebar_width = meta.sidebar_width;
            ws.show_archived = meta.show_archived.unwrap_or(false);
            ws.root_group_collapsed = meta.root_group_collapsed.unwrap_or(false);
            ws.split_chat = meta
                .split_chat
                .filter(|sid| ws.chats.iter().any(|c| &c.id == sid));
            ws.split_width = meta.split_width;
            ws.templates = meta.templates;
            ws.settings = meta.settings;
        } else {
            ensure!(
                ws == Workspace::default(),
                "Метаданные базы отсутствуют; восстановите резервную копию"
            );
        }
        sanitize_loaded_workspace(&mut ws);
        if ws.settings.open_overview_on_start {
            ws.selected_chat = None;
        }
        ws.validate()?;
        Ok(ws)
    }

    pub fn save(&mut self, ws: &Workspace) -> Result<()> {
        ws.validate()?;
        let (groups, removed_groups) = changes(&self.last.groups, &ws.groups, |v| &v.id);
        let (projects, removed_projects) = changes(&self.last.projects, &ws.projects, |v| &v.id);
        let (chats, removed_chats) = changes(&self.last.chats, &ws.chats, |v| &v.id);
        let (messages, removed_messages) = changes(&self.last.messages, &ws.messages, |v| &v.id);
        let meta = Metadata {
            version: 1,
            selected_chat: ws.selected_chat.clone(),
            sidebar_hidden: Some(ws.sidebar_hidden),
            light_theme: Some(ws.light_theme),
            sidebar_width: ws.sidebar_width,
            show_archived: Some(ws.show_archived),
            root_group_collapsed: Some(ws.root_group_collapsed),
            split_chat: ws.split_chat.clone(),
            split_width: ws.split_width,
            templates: ws.templates.clone(),
            settings: ws.settings.clone(),
            groups: ws.groups.iter().map(|v| v.id.clone()).collect(),
            projects: ws.projects.iter().map(|v| v.id.clone()).collect(),
            chats: ws.chats.iter().map(|v| v.id.clone()).collect(),
            messages: ws.messages.iter().map(|v| v.id.clone()).collect(),
        };
        let meta_bytes = serde_json::to_vec(&meta)?;

        let tx = self.db.begin_write()?;
        apply_changes(&tx, GROUP_TABLE, &groups, &removed_groups, |v| &v.id)?;
        apply_changes(&tx, PROJECT_TABLE, &projects, &removed_projects, |v| &v.id)?;
        apply_changes(&tx, CHAT_TABLE, &chats, &removed_chats, |v| &v.id)?;
        apply_changes(&tx, MESSAGE_TABLE, &messages, &removed_messages, |v| &v.id)?;
        {
            let mut table = tx.open_table(META_TABLE)?;
            table.insert("workspace", meta_bytes.as_slice())?;
        }
        tx.commit()?;
        self.last = ws.clone();
        self.saves_since_compact += 1;
        if self.saves_since_compact >= 50 {
            self.saves_since_compact = 0;
            let _ = self.db.compact();
        }
        Ok(())
    }
}

fn read_table<T: DeserializeOwned>(
    tx: &redb::ReadTransaction,
    def: TableDefinition<&str, &[u8]>,
) -> Result<Vec<T>> {
    let table = tx.open_table(def)?;
    let mut rows = Vec::new();
    for entry in table.iter()? {
        let (_, value) = entry?;
        rows.push(serde_json::from_slice(value.value())?);
    }
    Ok(rows)
}

fn apply_changes<T: Serialize>(
    tx: &redb::WriteTransaction,
    def: TableDefinition<&str, &[u8]>,
    updated: &[T],
    removed: &[String],
    id: impl Fn(&T) -> &str,
) -> Result<()> {
    if updated.is_empty() && removed.is_empty() {
        return Ok(());
    }
    let mut table = tx.open_table(def)?;
    for row in updated {
        let bytes = serde_json::to_vec(row)?;
        table.insert(id(row), bytes.as_slice())?;
    }
    for key in removed {
        let _ = table.remove(key.as_str())?;
    }
    Ok(())
}

fn changes<T: Clone + PartialEq>(
    old: &[T],
    new: &[T],
    id: impl Fn(&T) -> &str,
) -> (Vec<T>, Vec<String>) {
    let old: HashMap<_, _> = old.iter().map(|v| (id(v), v)).collect();
    let new_ids: HashSet<_> = new.iter().map(&id).collect();
    (
        new.iter()
            .filter(|v| old.get(id(v)).is_none_or(|o| *o != *v))
            .cloned()
            .collect(),
        old.keys()
            .filter(|key| !new_ids.contains(**key))
            .map(|key| (*key).to_owned())
            .collect(),
    )
}

fn restore_order_lenient<T>(
    rows: &mut [T],
    order: &[String],
    id: impl Fn(&T) -> &str,
    table_name: &str,
) {
    let positions: HashMap<_, _> = order
        .iter()
        .enumerate()
        .map(|(i, id)| (id.as_str(), i))
        .collect();
    if rows.len() != order.len() || !rows.iter().all(|v| positions.contains_key(id(v))) {
        crate::diagnostics::log_warn(
            "store",
            &format!(
                "Восстанавливаем порядок таблицы {table_name} (записей: {}, в meta: {})",
                rows.len(),
                order.len()
            ),
        );
    }
    rows.sort_by_key(|v| positions.get(id(v)).copied().unwrap_or(usize::MAX));
}

fn sanitize_loaded_workspace(ws: &mut Workspace) {
    let group_ids: HashSet<String> = ws.groups.iter().map(|g| g.id.clone()).collect();
    for project in &mut ws.projects {
        if let Some(gid) = &project.group_id
            && !group_ids.contains(gid)
        {
            crate::diagnostics::log_warn(
                "store",
                &format!(
                    "Проект {} ссылался на отсутствующую группу {gid}",
                    project.id
                ),
            );
            project.group_id = None;
        }
    }
    let project_ids: HashSet<String> = ws.projects.iter().map(|p| p.id.clone()).collect();
    let before_chats = ws.chats.len();
    ws.chats.retain(|c| project_ids.contains(&c.project_id));
    if ws.chats.len() != before_chats {
        crate::diagnostics::log_warn(
            "store",
            &format!(
                "Пропущено {} осиротевших чатов при загрузке базы",
                before_chats - ws.chats.len()
            ),
        );
    }
    let chat_ids: HashSet<String> = ws.chats.iter().map(|c| c.id.clone()).collect();
    let before_msgs = ws.messages.len();
    ws.messages.retain(|m| chat_ids.contains(&m.chat_id));
    if ws.messages.len() != before_msgs {
        crate::diagnostics::log_warn(
            "store",
            &format!(
                "Пропущено {} осиротевших сообщений при загрузке базы",
                before_msgs - ws.messages.len()
            ),
        );
    }
    if ws
        .selected_chat
        .as_ref()
        .is_some_and(|sid| !chat_ids.contains(sid))
    {
        ws.selected_chat = ws.chats.last().map(|c| c.id.clone());
    }
    if ws
        .split_chat
        .as_ref()
        .is_some_and(|sid| !chat_ids.contains(sid))
    {
        ws.split_chat = None;
    }
}

#[allow(clippy::large_enum_variant)]
pub enum StoreEvent {
    Loaded(Workspace),
    Saved(u64),
    Error(String),
}

#[allow(clippy::large_enum_variant)]
enum StoreCommand {
    Save(u64, Workspace),
    Shutdown,
}

pub struct StoreHandle {
    commands: Sender<StoreCommand>,
    pub events: Receiver<StoreEvent>,
    worker: Option<JoinHandle<()>>,
}

impl StoreHandle {
    pub fn spawn(path: PathBuf) -> Self {
        Self::spawn_with_wakeup(path, None)
    }

    pub fn spawn_with_wakeup(path: PathBuf, wakeup: Option<Wakeup>) -> Self {
        let (commands, rx) = mpsc::channel();
        let (tx, events) = mpsc::channel();
        let notify = |tx: &Sender<StoreEvent>, wakeup: &Option<Wakeup>, event: StoreEvent| {
            let _ = tx.send(event);
            if let Some(wakeup) = wakeup {
                wakeup();
            }
        };
        let failure_tx = tx.clone();
        let failure_wakeup = wakeup.clone();
        let worker = thread::Builder::new()
            .name("quasar-storage".into())
            .spawn(move || {
                let mut pending_save: Option<(u64, Workspace)> = None;
                let mut store = loop {
                    match Store::open(&path) {
                        Ok(store) => break store,
                        Err(error) => {
                            crate::diagnostics::log_error(
                                "store",
                                &format!("Ошибка открытия базы: {error:#}"),
                            );
                            notify(
                                &tx,
                                &wakeup,
                                StoreEvent::Error(format!(
                                    "{error:#}. Повторное открытие через 5 секунд."
                                )),
                            );
                            let retry_at = std::time::Instant::now() + Duration::from_secs(5);
                            loop {
                                let remaining =
                                    retry_at.saturating_duration_since(std::time::Instant::now());
                                if remaining.is_zero() {
                                    break;
                                }
                                match rx.recv_timeout(remaining) {
                                    Ok(StoreCommand::Save(rev, ws)) => {
                                        pending_save = Some((rev, ws));
                                    }
                                    Ok(StoreCommand::Shutdown)
                                    | Err(mpsc::RecvTimeoutError::Disconnected) => return,
                                    Err(mpsc::RecvTimeoutError::Timeout) => break,
                                }
                            }
                        }
                    }
                };
                notify(&tx, &wakeup, StoreEvent::Loaded(store.last.clone()));
                if let Some((revision, snapshot)) = pending_save.take() {
                    let event = match store.save(&snapshot) {
                        Ok(()) => StoreEvent::Saved(revision),
                        Err(error) => {
                            crate::diagnostics::log_error("store", &format!("{error:#}"));
                            StoreEvent::Error(format!("{error:#}"))
                        }
                    };
                    notify(&tx, &wakeup, event);
                }
                while let Ok(command) = rx.recv() {
                    let StoreCommand::Save(mut revision, mut snapshot) = command else {
                        break;
                    };
                    let mut shutdown = false;
                    while let Ok(command) = rx.try_recv() {
                        match command {
                            StoreCommand::Save(next, data) => {
                                revision = next;
                                snapshot = data;
                            }
                            StoreCommand::Shutdown => {
                                shutdown = true;
                                break;
                            }
                        }
                    }
                    let event = match store.save(&snapshot) {
                        Ok(()) => StoreEvent::Saved(revision),
                        Err(error) => StoreEvent::Error(format!("{error:#}")),
                    };
                    notify(&tx, &wakeup, event);
                    if shutdown {
                        break;
                    }
                }
            });
        Self {
            commands,
            events,
            worker: match worker {
                Ok(worker) => Some(worker),
                Err(error) => {
                    notify(
                        &failure_tx,
                        &failure_wakeup,
                        StoreEvent::Error(error.to_string()),
                    );
                    None
                }
            },
        }
    }

    pub fn save(&self, revision: u64, workspace: Workspace) {
        let _ = self.commands.send(StoreCommand::Save(revision, workspace));
    }
}

impl Drop for StoreHandle {
    fn drop(&mut self) {
        let _ = self.commands.send(StoreCommand::Shutdown);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
