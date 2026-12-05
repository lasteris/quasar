pub mod hooks;
mod process;
pub mod protocol;

pub use crate::acp::{AgentEvent, PermissionRequest, Update, find_agy};
use anyhow::{Context, Result, bail, ensure};
use hooks::Mailbox;
use process::{Line, Process};
use protocol::{Catalog, Decoder};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::PathBuf,
    process::Command,
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};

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
}
enum AgentCommand {
    Prompt(String),
    SessionPersisted(String),
    Cancel,
    Permission(Value, Option<String>),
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
        let (commands, rx) = mpsc::channel();
        let (tx, events) = mpsc::channel();
        let worker = thread::spawn(move || {
            if let Err(error) = run(config, &rx, &tx) {
                let _ = tx.send(AgentEvent::Error(format!("{error:#}")));
            }
            let _ = tx.send(AgentEvent::Closed);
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
    pub fn answer_permission(&self, id: Value, option: Option<String>) {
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

fn config_values(catalog: &Catalog, model: Option<&str>, mode: &str) -> Vec<Value> {
    let mut values = catalog.config(model, mode);
    values[0]["selectedSlug"] = json!(model);
    values
}
fn local_command(config: &LaunchConfig) -> Command {
    let mut command = Command::new(&config.executable);
    command.args(&config.arguments).current_dir(&config.cwd);
    command
}
pub fn ssh_arguments(host: &str, cwd: &str) -> Result<Vec<String>> {
    // Reuse the validated host/path boundary, but execute the ordinary CLI relay.
    crate::acp::ssh_arguments(host, cwd, &[])?;
    let quote = |s: &str| format!("'{}'", s.replace('\'', "'\"'\"'"));
    let script = format!(
        "cd {} && exec python3 -u -c {}",
        quote(cwd),
        quote(include_str!("remote.py"))
    );
    Ok(vec![
        "-T".into(),
        "-o".into(),
        "BatchMode=yes".into(),
        "-o".into(),
        "ConnectTimeout=15".into(),
        "-o".into(),
        "ServerAliveInterval=5".into(),
        "-o".into(),
        "ServerAliveCountMax=2".into(),
        "-o".into(),
        "StrictHostKeyChecking=yes".into(),
        host.into(),
        format!("sh -lc {}", quote(&script)),
    ])
}
fn remote_process(
    config: &LaunchConfig,
    action: &str,
    model: Option<&str>,
    session: Option<&str>,
    prompt: Option<&str>,
) -> Result<Process> {
    let mut command = Command::new("ssh");
    command.args(ssh_arguments(
        config.ssh_host.as_deref().unwrap(),
        &config.cwd.to_string_lossy(),
    )?);
    let mut process = Process::spawn(command)?;
    process.write(&json!({"action":action,"cwd":config.cwd,"folders":config.folders,"model":model,"session":session,"prompt":prompt,"mode":config.mode}))?;
    Ok(process)
}
fn run(
    mut config: LaunchConfig,
    rx: &Receiver<AgentCommand>,
    tx: &Sender<AgentEvent>,
) -> Result<()> {
    let remote = config.ssh_host.is_some();
    if !remote {
        ensure!(config.cwd.is_dir(), "Рабочая папка недоступна");
        let _ = tx.send(AgentEvent::Executable(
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
    let mut text = String::new();
    let mut errors = String::new();
    let deadline = Instant::now() + Duration::from_secs(90);
    let mut deferred = Vec::new();
    loop {
        while let Ok(command) = rx.try_recv() {
            match command {
                AgentCommand::Shutdown => return Ok(()),
                AgentCommand::Cancel => {
                    deferred.retain(|c| !matches!(c, AgentCommand::Prompt(_)));
                    let _ = tx.send(AgentEvent::Completed("cancelled".into()));
                }
                command => deferred.push(command),
            }
        }
        while let Ok(line) = process.lines.try_recv() {
            match line {
                Line::Out(line) => {
                    if let Some(path) = line.strip_prefix("QUASAR_AGY_EXECUTABLE=") {
                        let _ = tx.send(AgentEvent::Executable(path.into()));
                    } else {
                        text.push_str(&line);
                        text.push('\n');
                    }
                }
                Line::Err(line) => {
                    errors.push_str(&line);
                    errors.push('\n');
                }
                Line::End => process.end(),
            }
        }
        if process.drained() {
            ensure!(
                process.child.wait()?.success(),
                "Не удалось загрузить модели agy: {errors}"
            );
            break;
        }
        ensure!(
            Instant::now() < deadline,
            "Истекло время загрузки моделей agy"
        );
        thread::sleep(Duration::from_millis(25));
    }
    let catalog = Catalog::parse(&text).with_context(|| errors.clone())?;
    if let Some(model) = &config.model {
        ensure!(
            catalog.0.iter().any(|m| &m.slug == model),
            "Сохранённая модель больше недоступна: {model}"
        );
    }
    if !["review", "policy"].contains(&config.mode.as_str()) {
        config.mode = "review".into();
    }
    let _ = tx.send(AgentEvent::Config(config_values(
        &catalog,
        config.model.as_deref(),
        &config.mode,
    )));
    let mut deferred = deferred.into_iter();
    loop {
        let command = match deferred.next() {
            Some(command) => command,
            None => match rx.recv() {
                Ok(command) => command,
                Err(_) => break,
            },
        };
        match command {
            AgentCommand::Shutdown => break,
            AgentCommand::Configure(id, value) => {
                let result = if id == "mode" {
                    if ["review", "policy"].contains(&value.as_str()) {
                        config.mode = value;
                        Ok(())
                    } else {
                        bail!("Неизвестный режим подтверждений")
                    }
                } else {
                    catalog.configure(&mut config.model, &id, &value)
                };
                match result {
                    Ok(()) => {
                        let _ = tx.send(AgentEvent::Config(config_values(
                            &catalog,
                            config.model.as_deref(),
                            &config.mode,
                        )));
                    }
                    Err(error) => {
                        let _ = tx.send(AgentEvent::ConfigError(error.to_string()));
                    }
                }
            }
            AgentCommand::Prompt(prompt) => match turn(&mut config, &catalog, prompt, rx, tx) {
                Ok(true) => break,
                Ok(false) => {}
                Err(error) => {
                    let _ = tx.send(AgentEvent::Error(format!("{error:#}")));
                }
            },
            AgentCommand::Cancel => {
                let _ = tx.send(AgentEvent::Completed("cancelled".into()));
            }
            _ => {}
        }
    }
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
fn turn(
    config: &mut LaunchConfig,
    catalog: &Catalog,
    prompt: String,
    rx: &Receiver<AgentCommand>,
    tx: &Sender<AgentEvent>,
) -> Result<bool> {
    let remote = config.ssh_host.is_some();
    let mut mailbox = if remote {
        None
    } else {
        Some(Mailbox::create(&config.hook_executable)?)
    };
    let mut process = if remote {
        remote_process(
            config,
            "turn",
            config.model.as_deref(),
            config.session_id.as_deref(),
            Some(&prompt),
        )?
    } else {
        let mut command = local_command(config);
        command.args([
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
        ]);
        command
            .arg("--add-dir")
            .arg(mailbox.as_ref().unwrap().path());
        for folder in config.folders.iter().filter(|f| **f != config.cwd) {
            command.arg("--add-dir").arg(folder);
        }
        if let Some(session) = &config.session_id {
            command.arg("--conversation").arg(session);
        }
        if let Some(model) = &config.model {
            command.arg("--model").arg(model);
        }
        if config.mode == "review" {
            command
                .arg("--settings")
                .arg(r#"{"agentMode":"accept-edits","toolPermission":"request-review"}"#);
        }
        let mut process = Process::spawn(command)?;
        process.write(&json!({"event":"user","message":{"content":prompt}}))?;
        process.input.take();
        process
    };
    let mut decoder = Decoder::new(config.session_id.clone());
    let mut ready = false;
    let mut durable = false;
    let mut pending: HashMap<String, Value> = HashMap::new();
    let mut errors = String::new();
    let started = Instant::now();
    let mut invocation_seen = false;
    loop {
        let mut hooks = Vec::new();
        while let Ok(line) = process.lines.try_recv() {
            match line {
                Line::Out(line) => {
                    if let Some(path) = line.strip_prefix("QUASAR_AGY_EXECUTABLE=") {
                        let _ = tx.send(AgentEvent::Executable(path.into()));
                        continue;
                    }
                    let value: Value =
                        serde_json::from_str(&line).context("Некорректный JSON от agy")?;
                    if let Some(hook) = value.get("quasar_hook") {
                        hooks.push((
                            hook["id"].as_str().context("Нет ID hook")?.to_owned(),
                            hook["payload"].clone(),
                        ));
                        continue;
                    }
                    for event in decoder.decode(&value)? {
                        let _ = tx.send(event);
                    }
                    if !ready && let Some(session) = &decoder.session {
                        config.session_id = Some(session.clone());
                        ready = true;
                        let _ = tx.send(AgentEvent::Ready {
                            session_id: session.clone(),
                            config: config_values(catalog, config.model.as_deref(), &config.mode),
                        });
                    }
                }
                Line::Err(line) => {
                    errors.push_str(&line);
                    errors.push('\n');
                    if errors.len() > 16_384 {
                        errors = errors
                            .chars()
                            .rev()
                            .take(8192)
                            .collect::<String>()
                            .chars()
                            .rev()
                            .collect();
                    }
                }
                Line::End => process.end(),
            }
        }
        if let Some(mailbox) = &mut mailbox {
            mailbox.heartbeat()?;
            hooks.extend(mailbox.requests()?);
        }
        for (id, payload) in hooks {
            if payload["hookEventName"] == "PreInvocation" {
                // Only the root ID changes the Quasar chat; subagents inherit the saved root gate.
                let session = payload["conversationId"]
                    .as_str()
                    .context("Нет ID сессии hook")?;
                if decoder.session.is_none() {
                    decoder.accept_session(session)?;
                }
                if !ready {
                    config.session_id = decoder.session.clone();
                    ready = true;
                    let _ = tx.send(AgentEvent::Ready {
                        session_id: decoder.session.clone().unwrap(),
                        config: config_values(catalog, config.model.as_deref(), &config.mode),
                    });
                }
                invocation_seen = true;
                if durable {
                    reply(&mut process, &mut mailbox, &id, &json!({}))?;
                } else {
                    pending.insert(id, payload);
                }
            } else if payload["hookEventName"] == "PreToolUse" {
                if !durable {
                    reply(&mut process, &mut mailbox, &id, &hooks::fallback(&payload))?;
                    continue;
                }
                let tool = &payload["toolCall"];
                let name = tool["name"].as_str().unwrap_or("Действие агента");
                if config.mode == "policy"
                    || [
                        "read_file",
                        "view_file",
                        "list_dir",
                        "find_by_name",
                        "grep_search",
                    ]
                    .contains(&name)
                {
                    reply(
                        &mut process,
                        &mut mailbox,
                        &id,
                        &json!({"decision":"allow"}),
                    )?;
                } else {
                    let _=tx.send(AgentEvent::Permission(PermissionRequest{id:json!(id),tool:json!({"title":name,"rawInput":tool["args"],"content":[{"type":"content","content":{"type":"text","text":serde_json::to_string_pretty(&tool["args"])?}}]}),options:vec![json!({"optionId":"allow_once","name":"Разрешить один раз","kind":"allow_once"}),json!({"optionId":"reject_once","name":"Отклонить","kind":"reject_once"})]}));
                    pending.insert(id, payload);
                }
            } else {
                reply(&mut process, &mut mailbox, &id, &hooks::fallback(&payload))?;
            }
        }
        while let Ok(command) = rx.try_recv() {
            match command {
                AgentCommand::SessionPersisted(session)
                    if decoder.session.as_deref() == Some(&session) =>
                {
                    durable = true;
                    let ids: Vec<_> = pending
                        .iter()
                        .filter(|(_, p)| p["hookEventName"] == "PreInvocation")
                        .map(|(id, _)| id.clone())
                        .collect();
                    for id in ids {
                        pending.remove(&id);
                        reply(&mut process, &mut mailbox, &id, &json!({}))?;
                    }
                }
                AgentCommand::Permission(id, option) => {
                    if let Some(id) = id.as_str()
                        && pending
                            .get(id)
                            .is_some_and(|p| p["hookEventName"] == "PreToolUse")
                    {
                        pending.remove(id);
                        let decision = if option.as_deref() == Some("allow_once") {
                            "auto_approve"
                        } else {
                            "deny"
                        };
                        reply(
                            &mut process,
                            &mut mailbox,
                            id,
                            &json!({"decision":decision,"reason":"Решение пользователя Quasar"}),
                        )?;
                    }
                }
                AgentCommand::Cancel | AgentCommand::Shutdown => {
                    for (id, payload) in pending.drain() {
                        let _ = reply(&mut process, &mut mailbox, &id, &hooks::fallback(&payload));
                    }
                    if remote {
                        let _ = process.write(&json!({"event":"cancel"}));
                        process.input.take();
                        let end = Instant::now() + Duration::from_secs(3);
                        while Instant::now() < end && process.child.try_wait()?.is_none() {
                            thread::sleep(Duration::from_millis(20));
                        }
                    }
                    process.stop();
                    let _ = tx.send(AgentEvent::Completed("cancelled".into()));
                    return Ok(matches!(command, AgentCommand::Shutdown));
                }
                AgentCommand::Configure(..) => {
                    let _ = tx.send(AgentEvent::ConfigError(
                        "Дождитесь завершения текущего ответа".into(),
                    ));
                }
                AgentCommand::Prompt(_) => {
                    let _ = tx.send(AgentEvent::ConfigError(
                        "В чате уже выполняется запрос".into(),
                    ));
                }
                _ => {}
            }
        }
        if process.drained() {
            let status = process.child.wait()?;
            ensure!(
                decoder.finished,
                "agy завершился без результата ({}): {}",
                status,
                errors.trim()
            );
            break;
        }
        ensure!(
            invocation_seen || decoder.finished || started.elapsed() < Duration::from_secs(90),
            "agy не подключил hook Quasar за 90 секунд: {errors}"
        );
        thread::sleep(Duration::from_millis(25));
    }
    Ok(false)
}
