pub mod hooks;
mod process;
pub mod protocol;
pub mod usage;

pub use crate::acp::{AgentEvent, PermissionRequest, Update, find_agy};
use anyhow::{Context, Result, bail, ensure};
use hooks::Mailbox;
use process::{Line, Process};
use protocol::{Catalog, Decoder};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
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
        config.executable = crate::acp::local_executable(&config.executable, &config.cwd);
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
    let mut heartbeat = Instant::now();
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
        if remote && heartbeat.elapsed() >= Duration::from_secs(1) {
            let _ = process.write(&json!({"event":"heartbeat"}));
            heartbeat = Instant::now();
        }
        ensure!(
            Instant::now() < deadline,
            "Истекло время загрузки моделей agy"
        );
        thread::sleep(Duration::from_millis(25));
    }
    let catalog = Catalog::parse(&text).with_context(|| errors.clone())?;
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
                        Err(anyhow::anyhow!("Неизвестный режим подтверждений"))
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
    let mut root_granted = false;
    let mut pending: HashMap<String, Value> = HashMap::new();
    let mut mediated: HashSet<(String, u64)> = HashSet::new();
    let mut terminal = None;
    let mut terminal_at = None;
    let mut errors = String::new();
    let started = Instant::now();
    let mut heartbeat = Instant::now();
    loop {
        let mut incoming_hooks = Vec::new();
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
                        incoming_hooks.push((
                            hook["id"].as_str().context("Нет ID hook")?.to_owned(),
                            hook["payload"].clone(),
                        ));
                        continue;
                    }
                    let step = &value["step_update"];
                    if config.mode == "review"
                        && step["step_type"] == "tool"
                        && step["state"] == "DONE"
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
                                terminal_at = Some(Instant::now());
                            }
                            event => {
                                let _ = tx.send(event);
                            }
                        }
                    }
                    // Only the stream's authoritative init may establish the saved root identity.
                    if value["event"] == "init" && !ready {
                        let session = decoder.session.clone().context("Нет ID init agy")?;
                        config.session_id = Some(session.clone());
                        ready = true;
                        let _ = tx.send(AgentEvent::Ready {
                            session_id: session,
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
            incoming_hooks.extend(mailbox.requests()?);
        }
        for (id, payload) in incoming_hooks {
            match payload["hookEventName"].as_str() {
                Some("PreInvocation") => {
                    pending.insert(id, payload);
                }
                Some("PreToolUse") => {
                    if !root_granted || !durable {
                        reply(&mut process, &mut mailbox, &id, &hooks::fallback(&payload))?;
                        bail!("hook действия получен до подтверждения корневой сессии");
                    }
                    let tool = &payload["toolCall"];
                    let name = tool["name"].as_str().unwrap_or("Действие агента");
                    if config.mode == "policy" || read_only_tool(name) {
                        reply(
                            &mut process,
                            &mut mailbox,
                            &id,
                            &json!({"decision":"allow"}),
                        )?;
                        record_mediated(&mut mediated, &payload);
                    } else {
                        let _ = tx.send(AgentEvent::Permission(PermissionRequest {
                            id: json!(id), tool: json!({"title":name,"rawInput":tool["args"]}),
                            options: vec![json!({"optionId":"allow_once","name":"Разрешить один раз","kind":"allow_once"}),json!({"optionId":"reject_once","name":"Отклонить","kind":"reject_once"})],
                        }));
                        pending.insert(id, payload);
                    }
                }
                _ => {
                    reply(&mut process, &mut mailbox, &id, &hooks::fallback(&payload))?;
                }
            }
        }
        while let Ok(command) = rx.try_recv() {
            match command {
                AgentCommand::SessionPersisted(session)
                    if ready && decoder.session.as_deref() == Some(&session) =>
                {
                    durable = true;
                }
                AgentCommand::Permission(id, option) => {
                    if let Some(id) = id.as_str()
                        && pending
                            .get(id)
                            .is_some_and(|p| p["hookEventName"] == "PreToolUse")
                    {
                        let payload = pending.remove(id).unwrap();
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
                        record_mediated(&mut mediated, &payload);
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
        if ready && durable {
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
                reply(&mut process, &mut mailbox, &id, &json!({}))?;
                root_granted = true;
            }
            let children: Vec<_> = pending
                .iter()
                .filter(|(_, p)| p["hookEventName"] == "PreInvocation")
                .map(|(id, _)| id.clone())
                .collect();
            for id in children {
                let payload = pending.remove(&id).unwrap();
                if !root_granted {
                    reply(&mut process, &mut mailbox, &id, &hooks::fallback(&payload))?;
                    bail!("hook относится к другой корневой сессии agy");
                }
                reply(&mut process, &mut mailbox, &id, &json!({}))?;
            }
        }
        if remote && heartbeat.elapsed() >= Duration::from_secs(1) {
            let _ = process.write(&json!({"event":"heartbeat"}));
            heartbeat = Instant::now();
        }
        if process.drained() {
            let status = process.child.wait()?;
            let terminal = terminal.context(format!(
                "agy завершился без результата ({status}): {}",
                errors.trim()
            ))?;
            if matches!(&terminal, AgentEvent::Completed(reason) if reason != "cancelled") {
                ensure!(
                    status.success(),
                    "agy завершился с ошибкой после результата: {status}: {errors}"
                );
                ensure!(
                    root_granted && durable,
                    "agy завершил ход без подтверждённого корневого hook Quasar"
                );
            }
            // Publishing completion makes the UI writable, so do it only after transport teardown.
            let _ = tx.send(terminal);
            break;
        }
        ensure!(
            terminal_at.is_none_or(|at| at.elapsed() < Duration::from_secs(8)),
            "agy не завершил процесс после результата"
        );
        ensure!(
            root_granted || decoder.finished || started.elapsed() < Duration::from_secs(90),
            "agy не подключил hook Quasar за 90 секунд: {errors}"
        );
        thread::sleep(Duration::from_millis(25));
    }
    Ok(false)
}

fn read_only_tool(name: &str) -> bool {
    [
        "read_file",
        "view_file",
        "list_dir",
        "find_by_name",
        "grep_search",
    ]
    .contains(&name)
}
fn record_mediated(steps: &mut HashSet<(String, u64)>, payload: &Value) {
    if let (Some(session), Some(step)) = (
        payload["conversationId"].as_str(),
        payload["stepIdx"].as_u64(),
    ) {
        steps.insert((session.into(), step));
    }
}
