use anyhow::{Context as _, Result, bail};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};

#[derive(Debug, PartialEq)]
pub enum Update {
    Text(String),
    Title(String),
    Tool {
        id: String,
        title: Option<String>,
        status: Option<String>,
        content: Option<Value>,
    },
}

pub fn decode_update(message: &Value, session: &str) -> Option<Update> {
    if message["method"] != "session/update" || message["params"]["sessionId"] != session {
        return None;
    }
    let update = &message["params"]["update"];
    match update["sessionUpdate"].as_str()? {
        "agent_message_chunk" if update["content"]["type"] == "text" => {
            Some(Update::Text(update["content"]["text"].as_str()?.to_owned()))
        }
        "session_info_update" => Some(Update::Title(update["title"].as_str()?.to_owned())),
        "tool_call" | "tool_call_update" => Some(Update::Tool {
            id: update["toolCallId"].as_str()?.to_owned(),
            title: update["title"].as_str().map(str::to_owned),
            status: update["status"].as_str().map(str::to_owned),
            content: update.get("content").cloned(),
        }),
        _ => None,
    }
}

pub fn permission_response(id: Value, option: Option<&str>) -> Value {
    let outcome = match option {
        Some(option) => json!({"outcome":"selected", "optionId":option}),
        None => json!({"outcome":"cancelled"}),
    };
    json!({"jsonrpc":"2.0", "id":id, "result":{"outcome":outcome}})
}

#[derive(Debug, Clone)]
pub struct PermissionRequest {
    pub id: Value,
    pub tool: Value,
    pub options: Vec<Value>,
}

#[derive(Debug)]
pub enum AgentEvent {
    Executable(String),
    Ready {
        session_id: String,
        config: Vec<Value>,
    },
    Update(Update),
    Permission(PermissionRequest),
    Config(Vec<Value>),
    ConfigError(String),
    Completed(String),
    Error(String),
    Closed,
}

pub struct LaunchConfig {
    pub executable: PathBuf,
    pub arguments: Vec<String>,
    pub cwd: PathBuf,
    pub folders: Vec<PathBuf>,
    pub session_id: Option<String>,
    pub ssh_host: Option<String>,
}

pub fn ssh_arguments(host: &str, cwd: &str, folders: &[String]) -> Result<Vec<String>> {
    anyhow::ensure!(
        !host.is_empty()
            && !host.starts_with('-')
            && host
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-@".contains(&c)),
        "Укажите SSH alias или user@host без пробелов"
    );
    for path in std::iter::once(cwd).chain(folders.iter().map(String::as_str)) {
        anyhow::ensure!(
            path.starts_with('/')
                && !path.contains('\0')
                && !path.contains('\n')
                && !path.contains('\r'),
            "Нужен абсолютный путь на сервере: {path}"
        );
    }
    fn quote(value: &str) -> String {
        format!("'{}'", value.replace('\'', "'\"'\"'"))
    }
    let mut script = format!(
        "cd {} && quasar_agy=$(command -v agy) && printf 'QUASAR_AGY_EXECUTABLE=%s\\n' \"$quasar_agy\" >&2 && exec \"$quasar_agy\" acp",
        quote(cwd)
    );
    for folder in folders.iter().filter(|f| f.as_str() != cwd) {
        script.push_str(&format!(" --add-dir {}", quote(folder)));
    }
    Ok(vec![
        "-T".into(),
        "-o".into(),
        "BatchMode=yes".into(),
        "-o".into(),
        "ConnectTimeout=15".into(),
        "-o".into(),
        "StrictHostKeyChecking=yes".into(),
        host.into(),
        format!("sh -lc {}", quote(&script)),
    ])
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
        let (commands, commands_rx) = mpsc::channel();
        let (events_tx, events) = mpsc::channel();
        let worker = thread::spawn(move || {
            if let Err(error) = run(config, commands_rx, &events_tx) {
                let _ = events_tx.send(AgentEvent::Error(format!("{error:#}")));
            }
            let _ = events_tx.send(AgentEvent::Closed);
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
    /// Release queued prompts only after the caller has durably saved this identity.
    pub fn session_persisted(&self, session_id: String) {
        let _ = self
            .commands
            .send(AgentCommand::SessionPersisted(session_id));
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

pub fn find_agy() -> PathBuf {
    if let Some(path) = std::env::var_os("QUASAR_AGY") {
        return path.into();
    }
    if let Some(profile) = std::env::var_os("USERPROFILE") {
        let path = PathBuf::from(profile).join("AppData/Local/agy/bin/agy.exe");
        if path.is_file() {
            return path;
        }
    }
    PathBuf::from(if cfg!(windows) { "agy.exe" } else { "agy" })
}

pub(crate) fn local_executable(program: &Path, cwd: &Path) -> PathBuf {
    if program.is_absolute() {
        return program.into();
    }
    if program.components().count() > 1 {
        return cwd.join(program);
    }
    let mut names = vec![program.to_path_buf()];
    if cfg!(windows) && program.extension().is_none() {
        names.push(program.with_extension("exe"));
    }
    if let Some(paths) = std::env::var_os("PATH") {
        for directory in std::env::split_paths(&paths) {
            let directory = if directory.is_absolute() {
                directory
            } else {
                cwd.join(directory)
            };
            for name in &names {
                let candidate = directory.join(name);
                if candidate.is_file() {
                    return candidate;
                }
            }
        }
    }
    program.into()
}

struct ProcessGuard(Child);
impl Drop for ProcessGuard {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_some() {
            return;
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let _ = Command::new("taskkill.exe")
                .args(["/PID", &self.0.id().to_string(), "/T", "/F"])
                .creation_flags(0x08000000)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn send(stdin: &mut ChildStdin, value: &Value) -> Result<()> {
    serde_json::to_writer(&mut *stdin, value)?;
    stdin.write_all(b"\n")?;
    stdin.flush()?;
    Ok(())
}

fn request(stdin: &mut ChildStdin, id: u64, method: &str, params: Value) -> Result<()> {
    send(
        stdin,
        &json!({"jsonrpc":"2.0", "id":id, "method":method, "params":params}),
    )
}

fn valid_folders(cwd: &Path, folders: &[PathBuf]) -> Result<()> {
    for path in std::iter::once(cwd).chain(folders.iter().map(PathBuf::as_path)) {
        if !path.is_absolute() || !path.is_dir() {
            bail!("Папка недоступна: {}", path.display());
        }
    }
    Ok(())
}

fn run(
    config: LaunchConfig,
    commands: Receiver<AgentCommand>,
    events: &Sender<AgentEvent>,
) -> Result<()> {
    let executable = local_executable(&config.executable, &config.cwd);
    let mut command = if let Some(host) = &config.ssh_host {
        let folders: Vec<_> = config
            .folders
            .iter()
            .map(|p| p.to_string_lossy().to_string())
            .collect();
        let mut command = Command::new(if cfg!(windows) { "ssh.exe" } else { "ssh" });
        command.args(ssh_arguments(
            host,
            &config.cwd.to_string_lossy(),
            &folders,
        )?);
        command
    } else {
        valid_folders(&config.cwd, &config.folders)?;
        let mut command = Command::new(&executable);
        command.args(&config.arguments).current_dir(&config.cwd);
        for folder in &config.folders {
            if folder != &config.cwd {
                command.arg("--add-dir").arg(folder);
            }
        }
        command
    };
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let mut process = ProcessGuard(
        command
            .spawn()
            .context("Не удалось запустить agy. Проверьте установку или QUASAR_AGY")?,
    );
    if config.ssh_host.is_none() {
        let _ = events.send(AgentEvent::Executable(executable.to_string_lossy().into()));
    }
    let mut stdin = process.0.stdin.take().context("Нет stdin agy")?;
    let stdout = process.0.stdout.take().context("Нет stdout agy")?;
    let stderr = process.0.stderr.take().context("Нет stderr agy")?;
    let (wire_tx, wire) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let value = line
                .map_err(anyhow::Error::from)
                .and_then(|line| serde_json::from_str::<Value>(&line).map_err(Into::into));
            if wire_tx.send(value).is_err() {
                break;
            }
        }
    });
    // Drain stderr separately so a noisy child cannot deadlock its stdout.
    let (stderr_tx, stderr_rx) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            if stderr_tx.send(line).is_err() {
                break;
            }
        }
    });
    request(
        &mut stdin,
        1,
        "initialize",
        json!({"protocolVersion":1,"clientCapabilities":{},"clientInfo":{"name":"quasar","title":"Quasar","version":env!("CARGO_PKG_VERSION")}}),
    )?;
    let mut next_id = 3_u64;
    let mut session: Option<String> = None;
    let mut queued_prompt: Option<String> = None;
    let mut session_persisted = false;
    let mut shutting_down = false;
    let mut prompt_id: Option<u64> = None;
    let mut permission_ids: HashMap<String, PermissionRequest> = HashMap::new();
    let mut config_requests = HashMap::new();
    let started = Instant::now();
    let mut cancel_started: Option<Instant> = None;
    let mut last_stderr = String::new();
    loop {
        while let Ok(line) = stderr_rx.try_recv() {
            if config.ssh_host.is_some()
                && let Some(path) = line.strip_prefix("QUASAR_AGY_EXECUTABLE=")
            {
                let _ = events.send(AgentEvent::Executable(path.to_owned()));
            } else {
                last_stderr = line;
            }
        }
        while let Ok(action) = commands.try_recv() {
            match action {
                AgentCommand::Shutdown => {
                    if shutting_down {
                        continue;
                    }
                    shutting_down = true;
                    queued_prompt = None;
                    for (_, permission) in permission_ids.drain() {
                        let _ = send(&mut stdin, &permission_response(permission.id, None));
                    }
                    if prompt_id.is_some()
                        && let Some(sid) = &session
                    {
                        cancel_started = Some(Instant::now());
                        let _ = send(
                            &mut stdin,
                            &json!({"jsonrpc":"2.0","method":"session/cancel","params":{"sessionId":sid}}),
                        );
                    }
                }
                AgentCommand::SessionPersisted(id) => {
                    if session.as_deref() == Some(id.as_str()) {
                        session_persisted = true;
                    }
                }
                AgentCommand::Prompt(text) => {
                    if prompt_id.is_some() || queued_prompt.is_some() {
                        bail!("Предыдущий ответ ещё не завершён");
                    }
                    queued_prompt = Some(text);
                }
                AgentCommand::Cancel => {
                    for (_, permission) in permission_ids.drain() {
                        send(&mut stdin, &permission_response(permission.id, None))?;
                    }
                    if prompt_id.is_some() {
                        if let Some(sid) = &session {
                            send(
                                &mut stdin,
                                &json!({"jsonrpc":"2.0","method":"session/cancel","params":{"sessionId":sid}}),
                            )?;
                            cancel_started = Some(Instant::now());
                        }
                    } else if queued_prompt.take().is_some() {
                        let _ = events.send(AgentEvent::Completed("cancelled".into()));
                    }
                }
                AgentCommand::Permission(id, option) => {
                    if let Some(permission) = permission_ids.remove(&id.to_string()) {
                        let approved = option.as_deref().filter(|chosen| {
                            permission
                                .options
                                .iter()
                                .any(|o| o["optionId"].as_str() == Some(*chosen))
                        });
                        send(&mut stdin, &permission_response(id, approved))?;
                    }
                }
                AgentCommand::Configure(id, value) => {
                    if let Some(sid) = &session {
                        request(
                            &mut stdin,
                            next_id,
                            "session/set_config_option",
                            json!({"sessionId":sid,"configId":id,"value":value}),
                        )?;
                        config_requests.insert(next_id, (id, value));
                        next_id += 1;
                    }
                }
            }
        }
        if shutting_down && prompt_id.is_none() {
            return Ok(());
        }
        if session.is_none() && started.elapsed() > Duration::from_secs(90) {
            bail!("agy не завершил подключение за 90 секунд. {last_stderr}");
        }
        if cancel_started.is_some_and(|at| at.elapsed() > Duration::from_secs(8)) {
            let _ = events.send(AgentEvent::Completed("cancelled".into()));
            return Ok(());
        }
        if session_persisted
            && prompt_id.is_none()
            && config_requests.is_empty()
            && let (Some(sid), Some(text)) = (&session, queued_prompt.as_ref())
        {
            request(
                &mut stdin,
                next_id,
                "session/prompt",
                json!({"sessionId":sid,"prompt":[{"type":"text","text":text}]}),
            )?;
            prompt_id = Some(next_id);
            next_id += 1;
            queued_prompt = None;
        }
        let message = match wire.recv_timeout(Duration::from_millis(20)) {
            Ok(value) => value.context("Неверный JSON в ответе agy")?,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                bail!("Процесс agy завершил соединение. {last_stderr}")
            }
        };
        if let Some(method) = message["method"].as_str() {
            if method == "session/request_permission" {
                let matches_session = session
                    .as_deref()
                    .is_some_and(|sid| message["params"]["sessionId"] == sid);
                if matches_session && cancel_started.is_none() && prompt_id.is_some() {
                    let permission = PermissionRequest {
                        id: message["id"].clone(),
                        tool: message["params"]["toolCall"].clone(),
                        options: message["params"]["options"]
                            .as_array()
                            .cloned()
                            .unwrap_or_default(),
                    };
                    permission_ids.insert(permission.id.to_string(), permission.clone());
                    let _ = events.send(AgentEvent::Permission(permission));
                } else {
                    send(
                        &mut stdin,
                        &permission_response(message["id"].clone(), None),
                    )?;
                }
            } else if message.get("id").is_some() {
                send(
                    &mut stdin,
                    &json!({"jsonrpc":"2.0","id":message["id"],"error":{"code":-32601,"message":"Client method not supported"}}),
                )?;
            } else if let Some(sid) = &session {
                if let Some(update) = decode_update(&message, sid) {
                    let _ = events.send(AgentEvent::Update(update));
                }
                if message["params"]["sessionId"] == *sid
                    && message["params"]["update"]["sessionUpdate"] == "config_option_update"
                {
                    let config = message["params"]["update"]["configOptions"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default();
                    let _ = events.send(AgentEvent::Config(config));
                }
            }
            continue;
        }
        let id = message["id"].as_u64().unwrap_or(0);
        if let Some(error) = message.get("error") {
            if id == 1 || id == 2 {
                bail!(
                    "agy: {}",
                    error["message"].as_str().unwrap_or("ошибка подключения")
                );
            }
            let detail = error["message"].as_str().unwrap_or("Ошибка agy").to_owned();
            if prompt_id == Some(id) {
                let _ = events.send(AgentEvent::Error(detail));
                prompt_id = None;
                cancel_started = None;
                for (_, permission) in permission_ids.drain() {
                    send(&mut stdin, &permission_response(permission.id, None))?;
                }
            } else if config_requests.remove(&id).is_some() {
                let _ = events.send(AgentEvent::ConfigError(detail));
            }
            continue;
        }
        let result = &message["result"];
        if id == 1 {
            if result["protocolVersion"] != 1 {
                bail!("Версия ACP несовместима с Quasar");
            }
            let mut params = json!({"cwd":config.cwd,"mcpServers":[]});
            let method = if let Some(sid) = &config.session_id {
                if result["agentCapabilities"]["loadSession"] != true {
                    bail!("agy не поддерживает восстановление этого чата");
                }
                params["sessionId"] = json!(sid);
                "session/load"
            } else {
                "session/new"
            };
            request(&mut stdin, 2, method, params)?;
        } else if id == 2 {
            let sid = result["sessionId"]
                .as_str()
                .map(str::to_owned)
                .or_else(|| config.session_id.clone())
                .context("agy не вернул идентификатор чата")?;
            if let Some(expected) = &config.session_id
                && &sid != expected
            {
                bail!("agy вернул другую сессию при восстановлении чата");
            }
            if sid.is_empty() {
                bail!("agy вернул пустой идентификатор чата");
            }
            let _ = events.send(AgentEvent::Ready {
                session_id: sid.clone(),
                config: result["configOptions"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default(),
            });
            session = Some(sid);
        } else if prompt_id == Some(id) {
            prompt_id = None;
            cancel_started = None;
            for (_, permission) in permission_ids.drain() {
                send(&mut stdin, &permission_response(permission.id, None))?;
            }
            let _ = events.send(AgentEvent::Completed(
                result["stopReason"]
                    .as_str()
                    .unwrap_or("end_turn")
                    .to_owned(),
            ));
        } else if config_requests.remove(&id).is_some() {
            let _ = events.send(AgentEvent::Config(
                result["configOptions"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default(),
            ));
        }
    }
}
