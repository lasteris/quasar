use anyhow::{Context, Result, ensure};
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
    directory: TempDir,
    seen: HashSet<String>,
    pending: HashSet<String>,
}
impl Mailbox {
    pub fn create(hook_executable: &Path) -> Result<Self> {
        let directory = tempfile::Builder::new().prefix("quasar-cli-").tempdir()?;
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
            quote(directory.path())?
        );
        fs::create_dir(directory.path().join(".agents"))?;
        fs::write(
            directory.path().join(".agents/hooks.json"),
            serde_json::to_vec(&json!({"quasar-interface":{
                "PreInvocation":[{"type":"command","command":command,"timeout":300}],
                "PreToolUse":[{"matcher":"*","hooks":[{"type":"command","command":command,"timeout":300}]}]
            }}))?,
        )?;
        fs::write(directory.path().join("alive"), b"alive")?;
        Ok(Self {
            directory,
            seen: HashSet::new(),
            pending: HashSet::new(),
        })
    }
    pub fn path(&self) -> &Path {
        self.directory.path()
    }
    pub fn heartbeat(&self) -> Result<()> {
        fs::OpenOptions::new()
            .write(true)
            .open(self.path().join("alive"))?
            .set_modified(SystemTime::now())?;
        Ok(())
    }
    pub fn requests(&mut self) -> Result<Vec<(String, Value)>> {
        let mut requests = Vec::new();
        for entry in fs::read_dir(self.path())? {
            let path: PathBuf = entry?.path();
            if path.extension().and_then(|s| s.to_str()) != Some("request") {
                continue;
            }
            let id = path
                .file_stem()
                .and_then(|s| s.to_str())
                .context("Некорректный запрос hook")?
                .to_owned();
            ensure!(Uuid::parse_str(&id).is_ok(), "Некорректный ID hook");
            if self.seen.contains(&id) {
                continue;
            }
            let payload = serde_json::from_slice(&fs::read(path)?)?;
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
