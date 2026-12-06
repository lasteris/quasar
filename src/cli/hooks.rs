use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant, SystemTime},
};
use tempfile::TempDir;
use uuid::Uuid;

pub fn fallback(payload: &Value) -> Value {
    if payload["hookEventName"] == "PreInvocation" {
        json!({"terminationBehavior":"terminate","injectSteps":[{"errorMessage":{"userMessage":"Quasar: связь с интерфейсом потеряна или ожидание истекло"}}]})
    } else {
        json!({"decision":"deny","reason":"Quasar: подтверждение не получено"})
    }
}
fn atomic_json(path: &Path, value: &Value) -> Result<()> {
    let temp = path.with_extension(format!("tmp-{}", Uuid::new_v4()));
    fs::write(&temp, serde_json::to_vec(value)?)?;
    fs::rename(&temp, path)?;
    Ok(())
}
pub fn exchange(directory: &Path, payload: Value, timeout: Duration) -> Value {
    let denied = fallback(&payload);
    let id = Uuid::new_v4().to_string();
    let request = directory.join(format!("{id}.request"));
    let response = directory.join(format!("{id}.response"));
    let deadline = Instant::now() + timeout;
    if atomic_json(&request, &payload).is_err() {
        return denied;
    }
    loop {
        let alive = fs::metadata(directory.join("alive"))
            .and_then(|m| m.modified())
            .ok()
            .and_then(|modified| modified.elapsed().ok())
            .is_some_and(|age| age < Duration::from_secs(5));
        if !alive || Instant::now() >= deadline {
            break;
        }
        if let Ok(bytes) = fs::read(&response) {
            let _ = fs::remove_file(&request);
            let _ = fs::remove_file(&response);
            return serde_json::from_slice(&bytes).unwrap_or(denied);
        }
        thread::sleep(Duration::from_millis(40));
    }
    let _ = fs::remove_file(&request);
    denied
}
/// Always emit a valid rejecting response on errors; agy treats hook process errors as fail-open.
pub fn entry(directory: &Path) {
    let mut input = Vec::new();
    let response = match std::io::stdin()
        .take(2 * 1024 * 1024)
        .read_to_end(&mut input)
    {
        Ok(_) => match serde_json::from_slice::<Value>(&input) {
            Ok(payload) => exchange(directory, payload, Duration::from_secs(290)),
            Err(_) => json!({"decision":"deny","terminationBehavior":"terminate"}),
        },
        Err(_) => json!({"decision":"deny","terminationBehavior":"terminate"}),
    };
    let mut stdout = std::io::stdout().lock();
    let _ = serde_json::to_writer(&mut stdout, &response);
    let _ = stdout.write_all(b"\n");
    let _ = stdout.flush();
}

pub struct Mailbox {
    path: PathBuf,
    _temp: Option<TempDir>,
    seen: HashSet<String>,
    pending: HashSet<String>,
    last_heartbeat: Option<Instant>,
}
impl Mailbox {
    pub fn create(hook_executable: &Path) -> Result<Self> {
        let directory = tempfile::Builder::new().prefix("quasar-cli-").tempdir()?;
        let path = directory.path().to_path_buf();
        Self::initialize(&path, hook_executable)?;
        Ok(Self {
            path,
            _temp: Some(directory),
            seen: HashSet::new(),
            pending: HashSet::new(),
            last_heartbeat: Some(Instant::now()),
        })
    }
    pub fn open(directory: PathBuf, hook_executable: &Path) -> Result<Self> {
        fs::create_dir_all(&directory)?;
        if let Ok(entries) = fs::read_dir(&directory) {
            for entry in entries.flatten() {
                let path = entry.path();
                let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
                if matches!(ext, "request" | "response") || ext.starts_with("tmp-") {
                    let _ = fs::remove_file(path);
                }
            }
        }
        Self::initialize(&directory, hook_executable)?;
        Ok(Self {
            path: directory,
            _temp: None,
            seen: HashSet::new(),
            pending: HashSet::new(),
            last_heartbeat: Some(Instant::now()),
        })
    }
    fn initialize(directory: &Path, hook_executable: &Path) -> Result<()> {
        let quote = |path: &Path| -> Result<String> {
            let path = path.to_string_lossy();
            ensure!(
                !path.contains(['"', '\n', '\r', '%', '!']),
                "Путь hook содержит неподдерживаемые символы"
            );
            Ok(format!("\"{path}\""))
        };
        let command = format!(
            "{} --quasar-cli-hook {}",
            quote(hook_executable)?,
            quote(directory)?
        );
        fs::create_dir_all(directory.join(".agents"))?;
        fs::write(
            directory.join(".agents/hooks.json"),
            serde_json::to_vec(&json!({"quasar-interface":{
                "PreInvocation":[{"type":"command","command":command,"timeout":300}],
                "PreToolUse":[{"matcher":"*","hooks":[{"type":"command","command":command,"timeout":300}]}]
            }}))?,
        )?;
        fs::write(directory.join("alive"), b"alive")?;
        Ok(())
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn heartbeat(&mut self) -> Result<()> {
        fs::OpenOptions::new()
            .write(true)
            .open(self.path().join("alive"))?
            .set_modified(SystemTime::now())?;
        self.last_heartbeat = Some(Instant::now());
        Ok(())
    }
    pub fn heartbeat_if_due(&mut self) -> Result<()> {
        if self
            .last_heartbeat
            .is_some_and(|t| t.elapsed() < Duration::from_millis(800))
        {
            return Ok(());
        }
        self.heartbeat()
    }
    pub fn requests(&mut self) -> Result<Vec<(String, Value)>> {
        if self.seen.len() > 2048 {
            self.seen.retain(|id| self.pending.contains(id));
        }
        let mut requests = Vec::new();
        for entry in fs::read_dir(self.path())? {
            let path: PathBuf = entry?.path();
            if path.extension().and_then(|s| s.to_str()) != Some("request") {
                continue;
            }
            let Some(id) = path.file_stem().and_then(|s| s.to_str()).map(str::to_owned) else {
                continue;
            };
            if Uuid::parse_str(&id).is_err() {
                crate::diagnostics::log_warn(
                    "hooks",
                    &format!("Игнорируем некорректный файл запроса hook: {id}"),
                );
                continue;
            }
            if self.seen.contains(&id) {
                continue;
            }
            let Ok(bytes) = fs::read(&path) else {
                continue;
            };
            let Ok(payload) = serde_json::from_slice(&bytes) else {
                crate::diagnostics::log_warn(
                    "hooks",
                    &format!("Игнорируем повреждённый JSON в запросе hook: {id}"),
                );
                continue;
            };
            self.seen.insert(id.clone());
            self.pending.insert(id.clone());
            requests.push((id, payload));
        }
        Ok(requests)
    }
    pub fn reply(&mut self, id: &str, response: &Value) -> Result<bool> {
        if !self.pending.remove(id) {
            return Ok(false);
        }
        if !self.path().join(format!("{id}.request")).is_file() {
            return Ok(false);
        }
        atomic_json(&self.path().join(format!("{id}.response")), response)?;
        Ok(true)
    }
}
impl Drop for Mailbox {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.path().join("alive"));
    }
}

pub fn cleanup_hook_dir(directory: &Path) {
    if directory.is_dir() {
        let _ = fs::remove_dir_all(directory);
    }
}
