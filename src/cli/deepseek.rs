use super::{
    AgentCommand, AgentEvent, EventSender, LaunchConfig, PermissionOption, PermissionRequest,
    Update, read_only_tool,
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc::Receiver,
    time::Duration,
};

#[derive(Default)]
struct ToolCallAcc {
    id: String,
    name: String,
    arguments: String,
}

pub(super) fn turn(
    config: &LaunchConfig,
    history: &mut Vec<(String, String)>,
    session_allowed_tools: &mut HashSet<String>,
    prompt: String,
    rx: &Receiver<AgentCommand>,
    tx: &EventSender,
) -> Result<bool> {
    turn_openai_compat(
        "DeepSeek",
        &config.deepseek_api_key,
        &config.deepseek_base_url,
        "https://api.deepseek.com",
        "deepseek-v4-pro",
        config,
        history,
        session_allowed_tools,
        prompt,
        rx,
        tx,
    )
}

pub(super) fn turn_kimi(
    config: &LaunchConfig,
    history: &mut Vec<(String, String)>,
    session_allowed_tools: &mut HashSet<String>,
    prompt: String,
    rx: &Receiver<AgentCommand>,
    tx: &EventSender,
) -> Result<bool> {
    turn_openai_compat(
        "Kimi",
        &config.kimi_api_key,
        &config.kimi_base_url,
        "https://api.moonshot.ai/v1",
        "kimi-k3.1-pro",
        config,
        history,
        session_allowed_tools,
        prompt,
        rx,
        tx,
    )
}

pub(super) fn turn_glm(
    config: &LaunchConfig,
    history: &mut Vec<(String, String)>,
    session_allowed_tools: &mut HashSet<String>,
    prompt: String,
    rx: &Receiver<AgentCommand>,
    tx: &EventSender,
) -> Result<bool> {
    turn_openai_compat(
        "GLM",
        &config.glm_api_key,
        &config.glm_base_url,
        "https://api.z.ai/api/paas/v4",
        "glm-5.4",
        config,
        history,
        session_allowed_tools,
        prompt,
        rx,
        tx,
    )
}

pub(super) fn turn_openai(
    config: &LaunchConfig,
    history: &mut Vec<(String, String)>,
    session_allowed_tools: &mut HashSet<String>,
    prompt: String,
    rx: &Receiver<AgentCommand>,
    tx: &EventSender,
) -> Result<bool> {
    turn_openai_compat(
        "OpenAI",
        &config.openai_api_key,
        &config.openai_base_url,
        "https://api.openai.com/v1",
        "gpt-6-sol",
        config,
        history,
        session_allowed_tools,
        prompt,
        rx,
        tx,
    )
}

#[allow(clippy::too_many_arguments)]
fn turn_openai_compat(
    provider_name: &str,
    raw_api_key: &str,
    raw_base_url: &str,
    default_base_url: &str,
    default_model: &str,
    config: &LaunchConfig,
    history: &mut Vec<(String, String)>,
    session_allowed_tools: &mut HashSet<String>,
    prompt: String,
    rx: &Receiver<AgentCommand>,
    tx: &EventSender,
) -> Result<bool> {
    let api_key = raw_api_key.trim();
    ensure!(
        !api_key.is_empty(),
        "Укажите {provider_name} API Key в Настройках Quasar"
    );
    let model = config.model.as_deref().unwrap_or(default_model);
    let base_url = if raw_base_url.trim().is_empty() {
        default_base_url
    } else {
        raw_base_url.trim().trim_end_matches('/')
    };
    let endpoint = format!("{base_url}/chat/completions");

    let folders_text: Vec<String> = config
        .folders
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    let system_prompt = format!(
        "You are a helpful AI coding assistant running inside Quasar.\nWorkspace folders:\n{}",
        if folders_text.is_empty() {
            config.cwd.to_string_lossy().into_owned()
        } else {
            folders_text.join("\n")
        }
    );

    let mut messages = vec![json!({"role": "system", "content": system_prompt})];
    for (role, text) in history.iter() {
        if (role == "user" || role == "assistant") && !text.trim().is_empty() {
            messages.push(json!({"role": role, "content": text}));
        }
    }
    messages.push(json!({"role": "user", "content": prompt}));

    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(300))
        .build()
        .with_context(|| format!("Не удалось инициализировать HTTP-клиент {provider_name}"))?;

    let tools = tool_definitions();
    let mut final_assistant_text = String::new();

    for round in 0..12 {
        let mut body = json!({
            "model": model,
            "messages": messages,
            "stream": true,
            "tools": tools,
        });
        if model == "deepseek-reasoner" {
            // deepseek-reasoner does not take temperature/top_p
            if let Some(obj) = body.as_object_mut() {
                obj.remove("temperature");
            }
        }

        let response = client
            .post(&endpoint)
            .bearer_auth(api_key)
            .header("Content-Type", "application/json")
            .body(body.to_string())
            .send()
            .with_context(|| format!("Ошибка запроса к {provider_name} API"))?;

        let status = response.status();
        if !status.is_success() {
            let err_body = response.text().unwrap_or_default();
            bail!("{provider_name} API вернул {status}: {err_body}");
        }

        let mut reader = BufReader::new(response);
        let mut line = String::new();
        let mut assistant_text = String::new();
        let mut reasoning_text = String::new();
        let mut tool_calls: HashMap<usize, ToolCallAcc> = HashMap::new();
        let mut finish_reason = String::new();

        loop {
            while let Ok(cmd) = rx.try_recv() {
                match cmd {
                    AgentCommand::Cancel => {
                        tx.send(AgentEvent::Completed("cancelled".into()));
                        return Ok(false);
                    }
                    AgentCommand::Shutdown => {
                        tx.send(AgentEvent::Completed("cancelled".into()));
                        return Ok(true);
                    }
                    _ => {}
                }
            }

            line.clear();
            let n = reader
                .read_line(&mut line)
                .with_context(|| format!("Ошибка чтения потока {provider_name}"))?;
            if n == 0 {
                break;
            }
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with(':') {
                continue;
            }
            let Some(data) = trimmed.strip_prefix("data:") else {
                continue;
            };
            let data = data.trim();
            if data == "[DONE]" {
                break;
            }
            let Ok(val) = serde_json::from_str::<Value>(data) else {
                continue;
            };
            if let Some(err) = val.get("error") {
                bail!("{provider_name} API error: {err}");
            }
            let Some(choice) = val.get("choices").and_then(|c| c.get(0)) else {
                continue;
            };
            if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str) {
                finish_reason = reason.to_owned();
            }
            let delta = &choice["delta"];
            if let Some(thinking) = delta.get("reasoning_content").and_then(Value::as_str)
                && !thinking.is_empty()
            {
                reasoning_text.push_str(thinking);
                tx.send(AgentEvent::Update(Update::Thinking(thinking.into())));
            }
            if let Some(content) = delta.get("content").and_then(Value::as_str)
                && !content.is_empty()
            {
                assistant_text.push_str(content);
                tx.send(AgentEvent::Update(Update::Text(content.into())));
            }
            if let Some(tcs) = delta.get("tool_calls").and_then(Value::as_array) {
                for tc in tcs {
                    let idx = tc.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                    let acc = tool_calls.entry(idx).or_default();
                    if let Some(id) = tc.get("id").and_then(Value::as_str) {
                        acc.id.push_str(id);
                    }
                    if let Some(name) = tc["function"].get("name").and_then(Value::as_str) {
                        acc.name.push_str(name);
                    }
                    if let Some(args) = tc["function"].get("arguments").and_then(Value::as_str) {
                        acc.arguments.push_str(args);
                    }
                }
            }
        }

        final_assistant_text.push_str(&assistant_text);

        if tool_calls.is_empty() || finish_reason != "tool_calls" {
            break;
        }

        let mut sorted: Vec<(usize, ToolCallAcc)> = tool_calls.into_iter().collect();
        sorted.sort_by_key(|(idx, _)| *idx);

        let tc_json: Vec<Value> = sorted
            .iter()
            .map(|(_, tc)| {
                json!({
                    "id": tc.id,
                    "type": "function",
                    "function": {
                        "name": tc.name,
                        "arguments": tc.arguments,
                    }
                })
            })
            .collect();

        let mut assistant_msg = json!({
            "role": "assistant",
            "content": if assistant_text.is_empty() { Value::Null } else { json!(assistant_text) },
            "tool_calls": tc_json,
        });
        if !reasoning_text.is_empty() {
            assistant_msg["reasoning_content"] = json!(reasoning_text);
        }
        messages.push(assistant_msg);

        for (idx, tc) in sorted {
            let tool_ui_id = format!("ds-{round}-{idx}");
            let args: Value = serde_json::from_str(&tc.arguments).unwrap_or_else(|_| json!({}));
            tx.send(AgentEvent::Update(Update::Tool {
                id: tool_ui_id.clone(),
                title: Some(tc.name.clone()),
                status: Some("in_progress".into()),
                content: Some(json!({"parameters": args})),
            }));

            let needs_approval =
                config.mode == "review" && !is_safe_read_tool(&tc.name, &args, config);
            let allowed = if needs_approval && !session_allowed_tools.contains(&tc.name) {
                match request_permission(&tool_ui_id, &tc.name, &args, rx, tx)? {
                    Approval::AllowOnce => true,
                    Approval::AllowSession => {
                        session_allowed_tools.insert(tc.name.clone());
                        true
                    }
                    Approval::Deny => false,
                    Approval::Cancel => {
                        tx.send(AgentEvent::Completed("cancelled".into()));
                        return Ok(false);
                    }
                    Approval::Shutdown => {
                        tx.send(AgentEvent::Completed("cancelled".into()));
                        return Ok(true);
                    }
                }
            } else {
                true
            };

            let (ok, output_text) = if !allowed {
                (
                    false,
                    "Пользователь отклонил выполнение инструмента.".into(),
                )
            } else {
                match execute_tool(&tc.name, &args, &config.cwd) {
                    Ok(out) => (true, out),
                    Err(err) => (false, format!("Ошибка: {err:#}")),
                }
            };

            let mut content = json!({"parameters": args});
            if ok {
                content["output"] = json!(output_text);
            } else {
                content["error"] = json!(output_text);
            }
            tx.send(AgentEvent::Update(Update::Tool {
                id: tool_ui_id,
                title: Some(tc.name.clone()),
                status: Some(if ok { "complete" } else { "failed" }.into()),
                content: Some(content),
            }));

            messages.push(json!({
                "role": "tool",
                "tool_call_id": tc.id,
                "content": output_text,
            }));
        }
    }

    history.push(("user".into(), prompt));
    if !final_assistant_text.trim().is_empty() {
        history.push(("assistant".into(), final_assistant_text));
    }
    tx.send(AgentEvent::Completed("end_turn".into()));
    Ok(false)
}

enum Approval {
    AllowOnce,
    AllowSession,
    Deny,
    Cancel,
    Shutdown,
}

fn request_permission(
    id: &str,
    tool_name: &str,
    args: &Value,
    rx: &Receiver<AgentCommand>,
    tx: &EventSender,
) -> Result<Approval> {
    tx.send(AgentEvent::Permission(PermissionRequest {
        id: id.to_owned(),
        title: tool_name.to_owned(),
        raw_input: args.clone(),
        options: vec![
            PermissionOption {
                id: "allow_once".into(),
                name: "Разрешить".into(),
                is_primary: true,
            },
            PermissionOption {
                id: "allow_session".into(),
                name: "Разрешить для сессии".into(),
                is_primary: false,
            },
            PermissionOption {
                id: "deny".into(),
                name: "Отклонить".into(),
                is_primary: false,
            },
        ],
    }));

    loop {
        match rx.recv() {
            Ok(AgentCommand::Permission(reply_id, opt)) if reply_id == id => {
                return Ok(match opt.as_deref() {
                    Some("allow_once") => Approval::AllowOnce,
                    Some("allow_session") => Approval::AllowSession,
                    _ => Approval::Deny,
                });
            }
            Ok(AgentCommand::Cancel) => return Ok(Approval::Cancel),
            Ok(AgentCommand::Shutdown) | Err(_) => return Ok(Approval::Shutdown),
            Ok(_) => {}
        }
    }
}

fn is_safe_read_tool(name: &str, args: &Value, config: &LaunchConfig) -> bool {
    if !read_only_tool(name) {
        return false;
    }
    !super::targets_outside_workspace(config, args)
}

fn resolve_path(cwd: &Path, raw: &str) -> PathBuf {
    let p = Path::new(raw);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        cwd.join(p)
    }
}

fn execute_tool(name: &str, args: &Value, cwd: &Path) -> Result<String> {
    match name {
        "read_file" => {
            let raw_path = args["path"].as_str().context("Нет параметра path")?;
            let path = resolve_path(cwd, raw_path);
            let text = std::fs::read_to_string(&path)
                .with_context(|| format!("Не удалось прочитать {}", path.display()))?;
            let start = args["start_line"].as_u64().unwrap_or(1).max(1) as usize;
            let end = args["end_line"].as_u64().unwrap_or(250) as usize;
            let lines: Vec<String> = text
                .lines()
                .enumerate()
                .filter_map(|(idx, l)| {
                    let ln = idx + 1;
                    (ln >= start && ln <= end).then(|| format!("{ln}: {l}"))
                })
                .collect();
            Ok(lines.join("\n"))
        }
        "list_dir" => {
            let raw_path = args["path"].as_str().unwrap_or(".");
            let path = resolve_path(cwd, raw_path);
            let mut entries = Vec::new();
            for entry in std::fs::read_dir(&path)
                .with_context(|| format!("Не удалось открыть папку {}", path.display()))?
                .take(200)
            {
                let entry = entry?;
                let kind = if entry.file_type()?.is_dir() {
                    "dir"
                } else {
                    "file"
                };
                entries.push(format!("[{kind}] {}", entry.file_name().to_string_lossy()));
            }
            entries.sort();
            Ok(entries.join("\n"))
        }
        "write_file" => {
            let raw_path = args["path"].as_str().context("Нет параметра path")?;
            let content = args["content"].as_str().context("Нет параметра content")?;
            let path = resolve_path(cwd, raw_path);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&path, content)?;
            Ok(format!("Файл записан: {}", path.display()))
        }
        "edit_file" => {
            let raw_path = args["path"].as_str().context("Нет параметра path")?;
            let target = args["target"].as_str().context("Нет параметра target")?;
            let replacement = args["replacement"]
                .as_str()
                .context("Нет параметра replacement")?;
            let path = resolve_path(cwd, raw_path);
            let text = std::fs::read_to_string(&path)?;
            ensure!(text.contains(target), "Фрагмент target не найден в файле");
            let updated = text.replacen(target, replacement, 1);
            std::fs::write(&path, updated)?;
            Ok(format!("Файл обновлён: {}", path.display()))
        }
        "run_command" => {
            let command = args["command"].as_str().context("Нет параметра command")?;
            let mut cmd = if cfg!(target_os = "windows") {
                let mut c = Command::new("powershell");
                c.args(["-NoProfile", "-Command", command]);
                c
            } else {
                let mut c = Command::new("sh");
                c.args(["-lc", command]);
                c
            };
            cmd.current_dir(cwd);
            #[cfg(target_os = "windows")]
            {
                use std::os::windows::process::CommandExt as _;
                cmd.creation_flags(0x0800_0000);
            }
            let out = cmd.output()?;
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            let code = out.status.code().unwrap_or(-1);
            let mut combined = format!("Exit code: {code}\n");
            if !stdout.trim().is_empty() {
                combined.push_str(&stdout);
            }
            if !stderr.trim().is_empty() {
                combined.push_str("\n[stderr]\n");
                combined.push_str(&stderr);
            }
            if combined.len() > 16_000 {
                combined.truncate(16_000);
                combined.push_str("\n…(truncated)");
            }
            Ok(combined)
        }
        other => bail!("Неизвестный инструмент: {other}"),
    }
}

fn tool_definitions() -> Value {
    json!([
        {
            "type": "function",
            "function": {
                "name": "read_file",
                "description": "Read a text file from the workspace with line numbers.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string"},
                        "start_line": {"type": "integer"},
                        "end_line": {"type": "integer"}
                    },
                    "required": ["path"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "list_dir",
                "description": "List files and subdirectories in a directory.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string"}
                    },
                    "required": ["path"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "write_file",
                "description": "Create or overwrite a file in the workspace.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string"},
                        "content": {"type": "string"}
                    },
                    "required": ["path", "content"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "edit_file",
                "description": "Replace the first occurrence of target text in a file.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string"},
                        "target": {"type": "string"},
                        "replacement": {"type": "string"}
                    },
                    "required": ["path", "target", "replacement"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "run_command",
                "description": "Run a shell command in the workspace root directory.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "command": {"type": "string"}
                    },
                    "required": ["command"]
                }
            }
        }
    ])
}
