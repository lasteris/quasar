mod deepseek;
pub mod env;
pub mod hooks;
mod process;
pub mod protocol;
pub mod types;
pub mod usage;

use anyhow::{Context, Result, bail, ensure};
pub use env::{find_agy, ssh_arguments, validate_ssh_target};
use hooks::Mailbox;
use process::{Line, Process, collect_one_shot};
use protocol::{Catalog, Decoder};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    path::{Component, Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::{Duration, Instant},
};
pub use types::{
    AgentEvent, ConfigControl, ConfigOption, PermissionOption, PermissionRequest, Update,
};

pub type Wakeup = Arc<dyn Fn() + Send + Sync>;

pub struct LaunchConfig {
    pub executable: PathBuf,
    pub arguments: Vec<String>,
    pub cwd: PathBuf,
    pub folders: Vec<PathBuf>,
    pub session_id: Option<String>,
    pub ssh_host: Option<String>,
    pub model: Option<String>,
    pub mode: String,
    pub hook_executable: PathBuf,
    pub hook_dir: Option<PathBuf>,
    pub deepseek_api_key: String,
    pub deepseek_base_url: String,
    pub kimi_api_key: String,
    pub kimi_base_url: String,
    pub glm_api_key: String,
    pub glm_base_url: String,
    pub openai_api_key: String,
    pub openai_base_url: String,
    pub history: Vec<(String, String)>,
}
enum AgentCommand {
    Prompt(String),
    SessionPersisted(String),
    Cancel,
    Permission(String, Option<String>),
    Configure(String, String),
    Shutdown,
}
pub struct AgentHandle {
    commands: Sender<AgentCommand>,
    pub events: Receiver<AgentEvent>,
    worker: Option<thread::JoinHandle<()>>,
}
impl AgentHandle {
    pub fn spawn(config: LaunchConfig) -> Self {
        Self::spawn_with_wakeup(config, None)
    }
    pub fn spawn_with_wakeup(config: LaunchConfig, wakeup: Option<Wakeup>) -> Self {
        let (commands, rx) = mpsc::channel();
        let (tx, events) = mpsc::channel();
        let emitter = EventSender { tx, wakeup };
        let worker = thread::spawn(move || {
            if let Err(error) = run(config, &rx, &emitter) {
                emitter.send(AgentEvent::Error(format!("{error:#}")));
            }
            emitter.send(AgentEvent::Closed);
        });
        Self {
            commands,
            events,
            worker: Some(worker),
        }
    }
    pub fn request_shutdown(&self) {
        let _ = self.commands.send(AgentCommand::Shutdown);
    }
    pub fn shutdown(&mut self) {
        self.request_shutdown();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
    pub fn prompt(&self, text: String) -> Result<()> {
        self.commands
            .send(AgentCommand::Prompt(text))
            .context("Соединение с agy закрыто")
    }
    pub fn session_persisted(&self, id: String) {
        let _ = self.commands.send(AgentCommand::SessionPersisted(id));
    }
    pub fn cancel(&self) {
        let _ = self.commands.send(AgentCommand::Cancel);
    }
    pub fn answer_permission(&self, id: String, option: Option<String>) {
        let _ = self.commands.send(AgentCommand::Permission(id, option));
    }
    pub fn configure(&self, id: String, value: String) {
        let _ = self.commands.send(AgentCommand::Configure(id, value));
    }
}
impl Drop for AgentHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

struct EventSender {
    tx: Sender<AgentEvent>,
    wakeup: Option<Wakeup>,
}
impl EventSender {
    fn send(&self, event: AgentEvent) {
        let _ = self.tx.send(event);
        if let Some(wakeup) = &self.wakeup {
            wakeup();
        }
    }
}

struct Session {
    process: Process,
    ready: bool,
    durable: bool,
    root_granted: bool,
    errors: String,
    heartbeat: Instant,
}

fn remote_hook_id(config: &LaunchConfig) -> Option<String> {
    config
        .hook_dir
        .as_deref()
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .filter(|s| {
            !s.is_empty()
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        })
        .map(str::to_owned)
}

fn local_command(config: &LaunchConfig) -> Command {
    let mut command = Command::new(&config.executable);
    command.args(&config.arguments).current_dir(&config.cwd);
    command
}
fn remote_process(
    config: &LaunchConfig,
    action: &str,
    model: Option<&str>,
    session: Option<&str>,
    prompt: Option<&str>,
) -> Result<Process> {
    let host = config.ssh_host.as_deref().unwrap();
    let cwd = config.cwd.to_string_lossy();
    let folders: Vec<String> = config
        .folders
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    validate_ssh_target(host, &cwd, &folders)?;
    let mut command = Command::new("ssh");
    command.args(ssh_arguments(host, &cwd)?);
    let mut process = Process::spawn(command)?;
    process.write(&json!({
        "action": action,
        "cwd": config.cwd,
        "folders": config.folders,
        "model": model,
        "session": session,
        "prompt": prompt,
        "mode": config.mode,
        "hook_id": remote_hook_id(config),
    }))?;
    Ok(process)
}
fn spawn_session(config: &LaunchConfig, mailbox: &Option<Mailbox>) -> Result<Session> {
    let process = if config.ssh_host.is_some() {
        remote_process(
            config,
            "session",
            config.model.as_deref(),
            config.session_id.as_deref(),
            None,
        )?
    } else {
        let mut command = local_command(config);
        command.args([
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
        ]);
        command.arg("--add-dir").arg(&config.cwd);
        for folder in config.folders.iter().filter(|f| **f != config.cwd) {
            command.arg("--add-dir").arg(folder);
        }
        command
            .arg("--add-dir")
            .arg(mailbox.as_ref().unwrap().path());
        let skills_dir = user_skills_dir();
        if let Some(dir) = &skills_dir {
            command.arg("--add-dir").arg(dir);
        }
        if let Some(session) = &config.session_id {
            command.arg("--conversation").arg(session);
        }
        if let Some(model) = &config.model {
            command.arg("--model").arg(model);
        }
        if let Some(settings) = session_settings_json(&config.mode, skills_dir.as_deref()) {
            command.arg("--settings").arg(settings);
        }
        Process::spawn(command)?
    };
    Ok(Session {
        process,
        ready: false,
        durable: false,
        root_granted: false,
        errors: String::new(),
        heartbeat: Instant::now(),
    })
}
fn stop_session(session: &mut Option<Session>, remote: bool) {
    let Some(mut active) = session.take() else {
        return;
    };
    if remote {
        let wrote_cancel = active.process.write(&json!({"event": "cancel"})).is_ok();
        active.process.input.take();
        if wrote_cancel {
            let end = Instant::now() + Duration::from_millis(800);
            while Instant::now() < end && active.process.child.try_wait().ok().flatten().is_none() {
                thread::sleep(Duration::from_millis(20));
            }
        }
    }
    active.process.stop();
}
fn append_error(errors: &mut String, line: &str) {
    errors.push_str(line);
    errors.push('\n');
    if errors.len() > 16_384 {
        *errors = errors
            .chars()
            .rev()
            .take(8192)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
    }
}
fn run(mut config: LaunchConfig, rx: &Receiver<AgentCommand>, tx: &EventSender) -> Result<()> {
    let remote = config.ssh_host.is_some();
    if !remote {
        config.executable = env::local_executable(&config.executable, &config.cwd);
        ensure!(config.cwd.is_dir(), "Рабочая папка недоступна");
        tx.send(AgentEvent::Executable(
            config.executable.to_string_lossy().into(),
        ));
    }
    let mut process = if remote {
        remote_process(&config, "catalog", None, None, None)?
    } else {
        let mut command = local_command(&config);
        command.arg("models");
        Process::spawn(command)?
    };
    let mut deferred = Vec::new();
    let mut shutdown_requested = false;
    let output = collect_one_shot(
        &mut process,
        remote,
        Duration::from_secs(90),
        "Истекло время загрузки моделей agy",
        || {
            while let Ok(command) = rx.try_recv() {
                match command {
                    AgentCommand::Shutdown => {
                        shutdown_requested = true;
                        return true;
                    }
                    AgentCommand::Cancel => {
                        deferred.retain(|c| !matches!(c, AgentCommand::Prompt(_)));
                        tx.send(AgentEvent::Completed("cancelled".into()));
                    }
                    command => deferred.push(command),
                }
            }
            false
        },
    )?;
    if shutdown_requested {
        return Ok(());
    }
    let Some(output) = output else {
        return Ok(());
    };
    if let Some(path) = output.executable {
        tx.send(AgentEvent::Executable(path));
    }
    ensure!(
        output.status.success(),
        "Не удалось загрузить модели agy: {}",
        output.stderr
    );
    let mut catalog = Catalog::parse(&output.stdout).with_context(|| output.stderr.clone())?;
    if !config.deepseek_api_key.trim().is_empty() {
        catalog.append_deepseek();
    }
    if !config.kimi_api_key.trim().is_empty() {
        catalog.append_kimi();
    }
    if !config.glm_api_key.trim().is_empty() {
        catalog.append_glm();
    }
    if !config.openai_api_key.trim().is_empty() {
        catalog.append_openai();
    }
    if !["review", "policy"].contains(&config.mode.as_str()) {
        config.mode = "review".into();
    }
    tx.send(AgentEvent::Config(
        catalog.config(config.model.as_deref(), &config.mode),
    ));
    let mut deepseek_history = std::mem::take(&mut config.history);
    let mut mailbox = if remote {
        None
    } else if let Some(dir) = config.hook_dir.clone() {
        Some(Mailbox::open(dir, &config.hook_executable)?)
    } else {
        Some(Mailbox::create(&config.hook_executable)?)
    };
    let mut session: Option<Session> = None;
    let mut session_allowed_tools: HashSet<String> = HashSet::new();
    let mut deferred = deferred.into_iter();
    loop {
        if let Some(mailbox) = &mut mailbox {
            let _ = mailbox.heartbeat_if_due();
        }
        if let Some(active) = &mut session {
            let mut alive = true;
            while let Ok(line) = active.process.lines.try_recv() {
                match line {
                    Line::Out(line) => {
                        if let Some(path) = line.strip_prefix("QUASAR_AGY_EXECUTABLE=") {
                            tx.send(AgentEvent::Executable(path.into()));
                        }
                    }
                    Line::Err(line) => append_error(&mut active.errors, &line),
                    Line::End => active.process.end(),
                }
            }
            if active.process.drained() || active.process.child.try_wait().ok().flatten().is_some()
            {
                alive = false;
            } else if remote && active.heartbeat.elapsed() >= Duration::from_secs(1) {
                if active
                    .process
                    .write(&json!({"event": "heartbeat"}))
                    .is_err()
                {
                    alive = false;
                }
                active.heartbeat = Instant::now();
            }
            if !alive {
                session = None;
            }
        }
        let command = match deferred.next() {
            Some(command) => command,
            None => match rx.recv_timeout(Duration::from_millis(250)) {
                Ok(command) => command,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            },
        };
        match command {
            AgentCommand::Shutdown => {
                stop_session(&mut session, remote);
                break;
            }
            AgentCommand::Configure(id, value) => {
                let result = if id == "mode" {
                    if ["review", "policy"].contains(&value.as_str()) {
                        config.mode = value;
                        Ok(())
                    } else {
                        Err(anyhow::anyhow!("Неизвестный режим подтверждений"))
                    }
                } else {
                    catalog.configure(&mut config.model, &id, &value)
                };
                match result {
                    Ok(()) => {
                        stop_session(&mut session, remote);
                        tx.send(AgentEvent::Config(
                            catalog.config(config.model.as_deref(), &config.mode),
                        ));
                    }
                    Err(error) => {
                        tx.send(AgentEvent::ConfigError(error.to_string()));
                    }
                }
            }
            AgentCommand::Prompt(prompt) => {
                let res = if config
                    .model
                    .as_deref()
                    .is_some_and(protocol::is_deepseek_model)
                {
                    stop_session(&mut session, remote);
                    deepseek::turn(
                        &config,
                        &mut deepseek_history,
                        &mut session_allowed_tools,
                        prompt,
                        rx,
                        tx,
                    )
                } else if config.model.as_deref().is_some_and(protocol::is_kimi_model) {
                    stop_session(&mut session, remote);
                    deepseek::turn_kimi(
                        &config,
                        &mut deepseek_history,
                        &mut session_allowed_tools,
                        prompt,
                        rx,
                        tx,
                    )
                } else if config.model.as_deref().is_some_and(protocol::is_glm_model) {
                    stop_session(&mut session, remote);
                    deepseek::turn_glm(
                        &config,
                        &mut deepseek_history,
                        &mut session_allowed_tools,
                        prompt,
                        rx,
                        tx,
                    )
                } else if config
                    .model
                    .as_deref()
                    .is_some_and(protocol::is_openai_model)
                {
                    stop_session(&mut session, remote);
                    deepseek::turn_openai(
                        &config,
                        &mut deepseek_history,
                        &mut session_allowed_tools,
                        prompt,
                        rx,
                        tx,
                    )
                } else {
                    turn(
                        &mut config,
                        &catalog,
                        &mut session,
                        &mut mailbox,
                        &mut session_allowed_tools,
                        prompt,
                        rx,
                        tx,
                    )
                };
                match res {
                    Ok(true) => {
                        stop_session(&mut session, remote);
                        break;
                    }
                    Ok(false) => {}
                    Err(error) => {
                        crate::diagnostics::log_error("cli", &format!("{error:#}"));
                        stop_session(&mut session, remote);
                        tx.send(AgentEvent::Error(format!("{error:#}")));
                    }
                }
            }
            AgentCommand::Cancel => {
                stop_session(&mut session, remote);
                tx.send(AgentEvent::Completed("cancelled".into()));
            }
            _ => {}
        }
    }
    stop_session(&mut session, remote);
    Ok(())
}

fn reply(
    process: &mut Process,
    mailbox: &mut Option<Mailbox>,
    id: &str,
    value: &Value,
) -> Result<()> {
    if let Some(mailbox) = mailbox {
        mailbox.reply(id, value)?;
    } else {
        process.write(&json!({"event":"hook_reply","id":id,"response":value}))?;
    }
    Ok(())
}
#[allow(clippy::too_many_arguments)]
fn turn(
    config: &mut LaunchConfig,
    catalog: &Catalog,
    session: &mut Option<Session>,
    mailbox: &mut Option<Mailbox>,
    session_allowed_tools: &mut HashSet<String>,
    prompt: String,
    rx: &Receiver<AgentCommand>,
    tx: &EventSender,
) -> Result<bool> {
    let remote = config.ssh_host.is_some();
    if let Some(mailbox) = mailbox.as_mut() {
        mailbox.heartbeat()?;
    }
    let message = json!({"event": "user", "message": {"content": prompt}});
    if session.is_none() {
        *session = Some(spawn_session(config, mailbox)?);
    }
    if session.as_mut().unwrap().process.write(&message).is_err() {
        stop_session(session, remote);
        *session = Some(spawn_session(config, mailbox)?);
        session.as_mut().unwrap().process.write(&message)?;
    }
    let mut pending: HashMap<String, Value> = HashMap::new();
    let result = turn_loop(
        config,
        catalog,
        session,
        mailbox,
        session_allowed_tools,
        rx,
        tx,
        &mut pending,
    );
    if result.is_err() {
        if let Some(active) = session.as_mut() {
            for (id, payload) in pending.drain() {
                let _ = reply(
                    &mut active.process,
                    mailbox,
                    &id,
                    &hooks::fallback(&payload),
                );
            }
        }
        stop_session(session, remote);
    }
    result
}
#[allow(clippy::too_many_arguments)]
fn turn_loop(
    config: &mut LaunchConfig,
    catalog: &Catalog,
    session: &mut Option<Session>,
    mailbox: &mut Option<Mailbox>,
    session_allowed_tools: &mut HashSet<String>,
    rx: &Receiver<AgentCommand>,
    tx: &EventSender,
    pending: &mut HashMap<String, Value>,
) -> Result<bool> {
    let remote = config.ssh_host.is_some();
    let active = session.as_mut().unwrap();
    active.root_granted = false;
    active.errors.clear();
    let mut decoder = Decoder::new(config.session_id.clone());
    let mut mediated: HashSet<(String, u64)> = HashSet::new();
    let mut terminal = None;
    let started = Instant::now();
    loop {
        let mut incoming_hooks = Vec::new();
        while let Ok(line) = active.process.lines.try_recv() {
            match line {
                Line::Out(line) => {
                    if let Some(path) = line.strip_prefix("QUASAR_AGY_EXECUTABLE=") {
                        tx.send(AgentEvent::Executable(path.into()));
                        continue;
                    }
                    let value: Value = match serde_json::from_str(&line) {
                        Ok(value) => value,
                        Err(_) => {
                            let trimmed = line.trim();
                            if !trimmed.is_empty() {
                                crate::diagnostics::log_warn(
                                    "cli",
                                    &format!("Игнорируем не-JSON строку stdout: {trimmed}"),
                                );
                            }
                            continue;
                        }
                    };
                    if let Some(hook) = value.get("quasar_hook") {
                        incoming_hooks.push((
                            hook["id"].as_str().context("Нет ID hook")?.to_owned(),
                            hook["payload"].clone(),
                        ));
                        continue;
                    }
                    let step = &value["step_update"];
                    let step_failed_without_output = !step["tool_info"]["error"].is_null()
                        && step["tool_info"]["output"]
                            .as_str()
                            .is_none_or(str::is_empty);
                    if config.mode == "review"
                        && step["step_type"] == "tool"
                        && step["state"] == "DONE"
                        && !step_failed_without_output
                        && !read_only_tool(step["tool_name"].as_str().unwrap_or(""))
                    {
                        let key = (
                            step["conversation_id"].as_str().unwrap_or("").to_owned(),
                            step["step_index"].as_u64().unwrap_or(u64::MAX),
                        );
                        ensure!(
                            mediated.contains(&key),
                            "agy сообщил завершённое действие {} на шаге {} без подтверждённого hook Quasar; ход остановлен",
                            step["tool_name"],
                            step["step_index"]
                        );
                    }
                    for event in decoder.decode(&value)? {
                        match event {
                            AgentEvent::Completed(_) | AgentEvent::Error(_) => {
                                terminal = Some(event);
                            }
                            event => {
                                tx.send(event);
                            }
                        }
                    }
                    // Only the stream's authoritative init may establish the saved root identity.
                    if value["event"] == "init" && !active.ready {
                        let sid = decoder.session.clone().context("Нет ID init agy")?;
                        config.session_id = Some(sid.clone());
                        active.ready = true;
                        tx.send(AgentEvent::Ready {
                            session_id: sid,
                            config: catalog.config(config.model.as_deref(), &config.mode),
                        });
                    }
                }
                Line::Err(line) => append_error(&mut active.errors, &line),
                Line::End => active.process.end(),
            }
        }
        if let Some(mailbox) = mailbox.as_mut() {
            mailbox.heartbeat_if_due()?;
            incoming_hooks.extend(mailbox.requests()?);
        }
        for (id, payload) in incoming_hooks {
            match payload["hookEventName"].as_str() {
                Some("PreInvocation") => {
                    pending.insert(id, payload);
                }
                Some("PreToolUse") => {
                    if !active.root_granted || !active.durable {
                        reply(
                            &mut active.process,
                            mailbox,
                            &id,
                            &hooks::fallback(&payload),
                        )?;
                        bail!("hook действия получен до подтверждения корневой сессии");
                    }
                    let tool = &payload["toolCall"];
                    let name = tool["name"].as_str().unwrap_or("Действие агента");
                    if session_allowed_tools.contains(name) {
                        reply(
                            &mut active.process,
                            mailbox,
                            &id,
                            &json!({"decision":"auto_approve","reason":"Решение пользователя Quasar"}),
                        )?;
                        record_mediated(&mut mediated, &payload);
                    } else if config.mode == "policy"
                        || (read_only_tool(name)
                            && !targets_outside_workspace(config, &tool["args"]))
                    {
                        reply(
                            &mut active.process,
                            mailbox,
                            &id,
                            &json!({"decision":"allow"}),
                        )?;
                        record_mediated(&mut mediated, &payload);
                    } else {
                        tx.send(AgentEvent::Permission(PermissionRequest {
                            id: id.clone(),
                            title: name.to_owned(),
                            raw_input: tool["args"].clone(),
                            options: vec![
                                PermissionOption {
                                    id: "allow_once".into(),
                                    name: "Разрешить один раз".into(),
                                    is_primary: true,
                                },
                                PermissionOption {
                                    id: "allow_session".into(),
                                    name: "Разрешить в этом чате".into(),
                                    is_primary: false,
                                },
                                PermissionOption {
                                    id: "reject_once".into(),
                                    name: "Отклонить".into(),
                                    is_primary: false,
                                },
                            ],
                        }));
                        pending.insert(id, payload);
                    }
                }
                _ => {
                    reply(
                        &mut active.process,
                        mailbox,
                        &id,
                        &hooks::fallback(&payload),
                    )?;
                }
            }
        }
        while let Ok(command) = rx.try_recv() {
            match command {
                AgentCommand::SessionPersisted(sid)
                    if active.ready && decoder.session.as_deref() == Some(&sid) =>
                {
                    active.durable = true;
                }
                AgentCommand::Permission(id, option) => {
                    if pending
                        .get(&id)
                        .is_some_and(|p| p["hookEventName"] == "PreToolUse")
                    {
                        let payload = pending.remove(&id).unwrap();
                        let decision = match option.as_deref() {
                            Some("allow_once") => "auto_approve",
                            Some("allow_session") => {
                                if let Some(name) = payload["toolCall"]["name"].as_str() {
                                    session_allowed_tools.insert(name.to_owned());
                                }
                                "auto_approve"
                            }
                            _ => "deny",
                        };
                        reply(
                            &mut active.process,
                            mailbox,
                            &id,
                            &json!({"decision":decision,"reason":"Решение пользователя Quasar"}),
                        )?;
                        record_mediated(&mut mediated, &payload);
                    }
                }
                AgentCommand::Cancel | AgentCommand::Shutdown => {
                    for (id, payload) in pending.drain() {
                        let _ = reply(
                            &mut active.process,
                            mailbox,
                            &id,
                            &hooks::fallback(&payload),
                        );
                    }
                    stop_session(session, remote);
                    tx.send(AgentEvent::Completed("cancelled".into()));
                    return Ok(matches!(command, AgentCommand::Shutdown));
                }
                AgentCommand::Configure(..) => {
                    tx.send(AgentEvent::ConfigError(
                        "Дождитесь завершения текущего ответа".into(),
                    ));
                }
                AgentCommand::Prompt(_) => {
                    tx.send(AgentEvent::ConfigError(
                        "В чате уже выполняется запрос".into(),
                    ));
                }
                _ => {}
            }
        }
        if active.ready && active.durable {
            // Release the root first. Only afterwards may hooks from its child agents proceed.
            let root: Vec<_> = pending
                .iter()
                .filter(|(_, p)| {
                    p["hookEventName"] == "PreInvocation"
                        && p["conversationId"].as_str() == decoder.session.as_deref()
                })
                .map(|(id, _)| id.clone())
                .collect();
            for id in root {
                pending.remove(&id);
                reply(&mut active.process, mailbox, &id, &json!({}))?;
                active.root_granted = true;
            }
            let children: Vec<_> = pending
                .iter()
                .filter(|(_, p)| p["hookEventName"] == "PreInvocation")
                .map(|(id, _)| id.clone())
                .collect();
            for id in children {
                let payload = pending.remove(&id).unwrap();
                if !active.root_granted {
                    reply(
                        &mut active.process,
                        mailbox,
                        &id,
                        &hooks::fallback(&payload),
                    )?;
                    bail!("hook относится к другой корневой сессии agy");
                }
                reply(&mut active.process, mailbox, &id, &json!({}))?;
            }
        }
        if remote && active.heartbeat.elapsed() >= Duration::from_secs(1) {
            let _ = active.process.write(&json!({"event":"heartbeat"}));
            active.heartbeat = Instant::now();
        }
        if let Some(terminal) = terminal.take() {
            if matches!(&terminal, AgentEvent::Completed(reason) if reason != "cancelled") {
                ensure!(
                    active.root_granted && active.durable,
                    "agy завершил ход без подтверждённого корневого hook Quasar"
                );
            }
            if matches!(&terminal, AgentEvent::Error(_)) {
                stop_session(session, remote);
            }
            tx.send(terminal);
            break;
        }
        if active.process.drained() {
            let status = active.process.child.wait()?;
            let errors = active.errors.trim().to_owned();
            *session = None;
            bail!("agy завершился без результата ({status}): {errors}");
        }
        ensure!(
            active.root_granted || decoder.finished || started.elapsed() < Duration::from_secs(90),
            "agy не подключил hook Quasar за 90 секунд: {}",
            active.errors
        );
        thread::sleep(Duration::from_millis(25));
    }
    Ok(false)
}

fn read_only_tool(name: &str) -> bool {
    crate::format::is_read_only_tool(name)
}
fn normalize_path(path: &Path) -> PathBuf {
    if let Ok(canon) = std::fs::canonicalize(path) {
        return canon;
    }
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    normalized
}
fn path_within_root(candidate: &Path, root: &Path) -> bool {
    #[cfg(windows)]
    {
        let strip_prefix = |p: &Path| {
            let s = p.to_string_lossy().replace('/', "\\");
            s.strip_prefix(r"\\?\")
                .unwrap_or(&s)
                .trim_end_matches('\\')
                .to_ascii_lowercase()
        };
        let cand = strip_prefix(candidate);
        let root = strip_prefix(root);
        cand == root
            || cand
                .strip_prefix(&root)
                .is_some_and(|rest| rest.starts_with('\\'))
    }
    #[cfg(not(windows))]
    {
        candidate.starts_with(root)
    }
}
fn user_skills_dir() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    let config_dir = PathBuf::from(home).join(".gemini").join("config");
    if !config_dir.is_dir() {
        return None;
    }
    let skills_dir = config_dir.join("skills");
    if !skills_dir.exists() {
        let _ = std::fs::create_dir_all(&skills_dir);
    }
    skills_dir.is_dir().then_some(skills_dir)
}
fn agy_settings_path() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(
        PathBuf::from(home)
            .join(".gemini")
            .join("antigravity-cli")
            .join("settings.json"),
    )
}
fn skills_write_permission_rules(skills_dir: &Path) -> Vec<String> {
    let forward = skills_dir
        .to_string_lossy()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_owned();
    let mut rules = Vec::new();
    let bytes = forward.as_bytes();
    if bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'/' {
        rules.push(format!("write_file({})", &forward[2..]));
    }
    if !forward.is_empty() {
        let rule = format!("write_file({forward})");
        if !rules.contains(&rule) {
            rules.push(rule);
        }
    }
    rules
}
fn build_session_settings_json(
    mode: &str,
    skills_dir: Option<&Path>,
    existing_settings: Option<&Value>,
) -> Option<String> {
    let mut obj = serde_json::Map::new();
    if mode == "review" {
        obj.insert("agentMode".into(), json!("accept-edits"));
        obj.insert("toolPermission".into(), json!("request-review"));
    }
    if let Some(dir) = skills_dir {
        let rules = skills_write_permission_rules(dir);
        if !rules.is_empty() {
            let mut perms = existing_settings
                .and_then(|v| v.get("permissions"))
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            let mut allow: Vec<Value> = perms
                .get("allow")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            for rule in rules {
                if !allow.iter().any(|v| v.as_str() == Some(rule.as_str())) {
                    allow.push(Value::String(rule));
                }
            }
            perms.insert("allow".into(), Value::Array(allow));
            obj.insert("permissions".into(), Value::Object(perms));
        }
    }
    if obj.is_empty() {
        None
    } else {
        serde_json::to_string(&Value::Object(obj)).ok()
    }
}
fn session_settings_json(mode: &str, skills_dir: Option<&Path>) -> Option<String> {
    let existing = agy_settings_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|text| serde_json::from_str::<Value>(&text).ok());
    build_session_settings_json(mode, skills_dir, existing.as_ref())
}
fn targets_outside_workspace(config: &LaunchConfig, args: &Value) -> bool {
    if config.ssh_host.is_some() {
        return false;
    }
    let Some(map) = args.as_object() else {
        return false;
    };
    let path_str = [
        "Path",
        "path",
        "AbsolutePath",
        "DirectoryPath",
        "SearchPath",
        "SearchDirectory",
        "file_path",
    ]
    .iter()
    .find_map(|key| map.get(*key).and_then(Value::as_str))
    .map(str::trim)
    .filter(|s| !s.is_empty());
    let Some(path_str) = path_str else {
        return false;
    };
    let raw = PathBuf::from(path_str);
    let candidate = if raw.is_absolute() {
        normalize_path(&raw)
    } else {
        normalize_path(&config.cwd.join(raw))
    };
    let attachments_dir = config.hook_dir.as_ref().map(|h| h.join("attachments"));
    let skills_dir = user_skills_dir();
    let roots = std::iter::once(&config.cwd)
        .chain(config.folders.iter())
        .chain(attachments_dir.iter())
        .chain(skills_dir.iter());
    !roots
        .map(|r| normalize_path(r))
        .any(|root| path_within_root(&candidate, &root))
}
fn record_mediated(steps: &mut HashSet<(String, u64)>, payload: &Value) {
    if let (Some(session), Some(step)) = (
        payload["conversationId"].as_str(),
        payload["stepIdx"].as_u64(),
    ) {
        steps.insert((session.into(), step));
    }
}

#[cfg(test)]
mod settings_tests {
    use super::*;

    #[test]
    fn session_settings_merges_existing_permissions_and_adds_skills_write_rules() {
        let existing = json!({
            "permissions": {
                "allow": ["command(git)"],
                "deny": ["write_file(/Users/asus/.ssh)"]
            }
        });
        let raw = build_session_settings_json(
            "review",
            Some(Path::new(r"C:\Users\asus\.gemini\config\skills")),
            Some(&existing),
        )
        .unwrap();
        let parsed: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed["agentMode"], "accept-edits");
        assert_eq!(parsed["toolPermission"], "request-review");
        let allow: Vec<&str> = parsed["permissions"]["allow"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert!(allow.contains(&"command(git)"));
        assert!(allow.contains(&"write_file(/Users/asus/.gemini/config/skills)"));
        assert!(allow.contains(&"write_file(C:/Users/asus/.gemini/config/skills)"));
        assert_eq!(
            parsed["permissions"]["deny"][0],
            "write_file(/Users/asus/.ssh)"
        );
    }
}
