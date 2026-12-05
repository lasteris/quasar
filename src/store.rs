use crate::model::{Chat, Group, Message, Project, Workspace};
use anyhow::{Context, Result, ensure};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender},
    thread::{self, JoinHandle},
    time::Duration,
};
use surrealdb::{
    Surreal,
    engine::local::{Db, SurrealKv},
    opt::SyncMode,
    types::SurrealValue,
};
use tokio::runtime::Runtime;

// SurrealDB recommends 10 MiB, doubled for debug. Match this on the owning
// thread as Runtime::block_on polls its root future on that caller.
const DATABASE_STACK: usize = 20 * 1024 * 1024;

#[derive(Debug, Clone, SurrealValue)]
struct Metadata {
    version: i64,
    selected_chat: Option<String>,
    sidebar_hidden: Option<bool>,
    light_theme: Option<bool>,
    groups: Vec<String>,
    projects: Vec<String>,
    chats: Vec<String>,
    messages: Vec<String>,
}

pub struct Store {
    db: Surreal<Db>,
    runtime: Runtime,
    last: Workspace,
}
impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        std::fs::create_dir_all(path).context("Не удалось создать каталог базы")?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_stack_size(DATABASE_STACK)
            .enable_all()
            .build()?;
        let db = runtime.block_on(async {
            let db = Surreal::new::<SurrealKv>(path.to_string_lossy().as_ref()).sync(SyncMode::Every).await?;
            db.use_ns("quasar").use_db("workspace").await?;
            db.query("DEFINE TABLE IF NOT EXISTS q_meta SCHEMALESS; DEFINE TABLE IF NOT EXISTS q_group SCHEMALESS; DEFINE TABLE IF NOT EXISTS q_project SCHEMALESS; DEFINE TABLE IF NOT EXISTS q_chat SCHEMALESS; DEFINE TABLE IF NOT EXISTS q_message SCHEMALESS;").await?.check()?;
            Ok::<_,anyhow::Error>(db)
        }).context("Не удалось открыть SurrealDB. Возможно, уже запущен другой экземпляр Quasar")?;
        let mut store = Self {
            db,
            runtime,
            last: Workspace::default(),
        };
        store.last = store.load()?;
        Ok(store)
    }
    pub fn load(&self) -> Result<Workspace> {
        self.runtime.block_on(async {
            let mut result = self.db.query("SELECT VALUE data FROM q_meta:workspace; SELECT VALUE data FROM q_group; SELECT VALUE data FROM q_project; SELECT VALUE data FROM q_chat; SELECT VALUE data FROM q_message;").await?.check()?;
            let mut meta:Vec<Metadata> = result.take(0)?;
            let mut ws = Workspace {groups:result.take::<Vec<Group>>(1)?,projects:result.take::<Vec<Project>>(2)?,
                chats:result.take::<Vec<Chat>>(3)?,messages:result.take::<Vec<Message>>(4)?,selected_chat:None,sidebar_hidden:false,light_theme:false};
            if let Some(meta) = meta.pop() {
                ensure!(meta.version == 1,"Неизвестная версия базы: {}",meta.version);
                restore_order(&mut ws.groups,&meta.groups,|v|&v.id)?;
                restore_order(&mut ws.projects,&meta.projects,|v|&v.id)?;
                restore_order(&mut ws.chats,&meta.chats,|v|&v.id)?;
                restore_order(&mut ws.messages,&meta.messages,|v|&v.id)?;
                ws.selected_chat = meta.selected_chat;
                ws.sidebar_hidden = meta.sidebar_hidden.unwrap_or(false);
                ws.light_theme = meta.light_theme.unwrap_or(false);
            } else {
                ensure!(ws == Workspace::default(),"Метаданные базы отсутствуют; восстановите резервную копию");
            }
            ws.validate()?;
            Ok(ws)
        })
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
            groups: ws.groups.iter().map(|v| v.id.clone()).collect(),
            projects: ws.projects.iter().map(|v| v.id.clone()).collect(),
            chats: ws.chats.iter().map(|v| v.id.clone()).collect(),
            messages: ws.messages.iter().map(|v| v.id.clone()).collect(),
        };
        self.runtime.block_on(async {
            self.db
                .query(
                    r#"
                BEGIN TRANSACTION;
                FOR $row IN $groups { UPSERT type::record('q_group',$row.id) SET data = $row; };
                FOR $row IN $projects { UPSERT type::record('q_project',$row.id) SET data = $row; };
                FOR $row IN $chats { UPSERT type::record('q_chat',$row.id) SET data = $row; };
                FOR $row IN $messages { UPSERT type::record('q_message',$row.id) SET data = $row; };
                DELETE q_group WHERE data.id IN $removed_groups;
                DELETE q_project WHERE data.id IN $removed_projects;
                DELETE q_chat WHERE data.id IN $removed_chats;
                DELETE q_message WHERE data.id IN $removed_messages;
                UPSERT q_meta:workspace SET data = $meta;
                COMMIT TRANSACTION;
            "#,
                )
                .bind(("groups", groups))
                .bind(("projects", projects))
                .bind(("chats", chats))
                .bind(("messages", messages))
                .bind(("removed_groups", removed_groups))
                .bind(("removed_projects", removed_projects))
                .bind(("removed_chats", removed_chats))
                .bind(("removed_messages", removed_messages))
                .bind(("meta", meta))
                .await?
                .check()?;
            Ok::<_, anyhow::Error>(())
        })?;
        self.last = ws.clone();
        Ok(())
    }
}
impl Drop for Store {
    fn drop(&mut self) {
        let _ = self.runtime.block_on(self.db.shutdown());
    }
}
fn changes<T: Clone + PartialEq>(
    old: &[T],
    new: &[T],
    id: impl Fn(&T) -> &str,
) -> (Vec<T>, Vec<String>) {
    let old: HashMap<_, _> = old.iter().map(|v| (id(v), v)).collect();
    let new_ids: std::collections::HashSet<_> = new.iter().map(&id).collect();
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
fn restore_order<T>(rows: &mut [T], order: &[String], id: impl Fn(&T) -> &str) -> Result<()> {
    let positions: HashMap<_, _> = order
        .iter()
        .enumerate()
        .map(|(i, id)| (id.as_str(), i))
        .collect();
    ensure!(
        rows.len() == order.len()
            && positions.len() == order.len()
            && rows.iter().all(|v| positions.contains_key(id(v))),
        "Нарушена целостность порядка записей"
    );
    rows.sort_by_key(|v| positions[id(v)]);
    Ok(())
}

pub enum StoreEvent {
    Loaded(Workspace),
    Saved(u64),
    Error(String),
}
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
        let (commands, rx) = mpsc::channel();
        let (tx, events) = mpsc::channel();
        let failure_tx = tx.clone();
        let worker = thread::Builder::new()
            .name("quasar-storage".into())
            .stack_size(DATABASE_STACK)
            .spawn(move || {
                let mut store = loop {
                    match Store::open(&path) {
                        Ok(store) => break store,
                        Err(error) => {
                            let _ = tx.send(StoreEvent::Error(format!(
                                "{error:#}. Повторное открытие через 5 секунд."
                            )));
                            match rx.recv_timeout(Duration::from_secs(5)) {
                                Ok(StoreCommand::Shutdown)
                                | Err(mpsc::RecvTimeoutError::Disconnected) => return,
                                _ => continue,
                            }
                        }
                    }
                };
                let _ = tx.send(StoreEvent::Loaded(store.last.clone()));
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
                    let _ = tx.send(event);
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
                    let _ = failure_tx.send(StoreEvent::Error(error.to_string()));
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
