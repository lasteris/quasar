use crate::model::{
    Chat, Group, Message, Project, Workspace, build_context_handoff, now, truncate_auto_title,
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CodexThreadEntry {
    pub id: String,
    pub title: String,
    pub cwd: String,
    pub archived: bool,
    pub pinned: bool,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    pub rollout_path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodexParsedMessage {
    pub role: String,
    pub text: String,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone)]
pub struct CodexImportPayload {
    pub entry: CodexThreadEntry,
    pub messages: Vec<CodexParsedMessage>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodexImportTarget {
    MatchOrCreateProjects,
    ExistingProject(String),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CodexImportReport {
    pub imported: usize,
    pub skipped_existing: usize,
    pub skipped_empty: usize,
    pub created_projects: usize,
    pub first_imported_chat_id: Option<String>,
}

pub fn codex_chat_id(thread_id: &str) -> String {
    format!("codex-{thread_id}")
}

pub fn default_codex_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("CODEX_HOME")
        && !dir.is_empty()
    {
        return Some(PathBuf::from(dir));
    }
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(|home| PathBuf::from(home).join(".codex"))
}

pub fn normalize_codex_cwd(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let stripped = if let Some(unc) = trimmed.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else if let Some(rest) = trimmed.strip_prefix(r"\\?\") {
        rest.to_owned()
    } else {
        trimmed.to_owned()
    };
    if stripped.len() > 3 {
        stripped.trim_end_matches(['\\', '/']).to_owned()
    } else {
        stripped
    }
}

pub fn normalize_path_key(raw: &str) -> String {
    let norm = normalize_codex_cwd(raw);
    if cfg!(windows) {
        norm.replace('/', "\\").to_lowercase()
    } else {
        norm
    }
}

pub fn clean_codex_title(raw: &str) -> String {
    let first_non_empty = raw
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("");
    let collapsed = first_non_empty
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    truncate_auto_title(&collapsed, 140)
}

pub fn folder_display_name(cwd: &str) -> String {
    let norm = normalize_codex_cwd(cwd);
    let candidate = Path::new(&norm)
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(norm.as_str());
    let cleaned = clean_codex_title(candidate);
    if cleaned == "Чат" || cleaned.is_empty() {
        "Codex".into()
    } else {
        cleaned
    }
}

pub fn discover_codex_threads(codex_dir: &Path) -> Result<Vec<CodexThreadEntry>> {
    ensure!(
        codex_dir.is_dir(),
        "Папка Codex не найдена: {}",
        codex_dir.display()
    );
    let index_names = load_session_index_names(&codex_dir.join("session_index.jsonl"));

    let sqlite_path = codex_dir.join("state_5.sqlite");
    if sqlite_path.is_file()
        && let Ok(entries) = discover_via_sqlite(&sqlite_path, &index_names)
        && !entries.is_empty()
    {
        return Ok(entries);
    }

    discover_via_jsonl_scan(codex_dir, &index_names)
}

fn load_session_index_names(path: &Path) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let Ok(text) = fs::read_to_string(path) else {
        return map;
    };
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        let Some(id) = val.get("id").and_then(Value::as_str) else {
            continue;
        };
        let Some(name) = val.get("thread_name").and_then(Value::as_str) else {
            continue;
        };
        let name = name.trim();
        if !name.is_empty() {
            map.insert(id.to_owned(), name.to_owned());
        }
    }
    map
}

#[derive(Deserialize)]
struct SqliteThreadRow {
    id: String,
    name: Option<String>,
    title: Option<String>,
    cwd: Option<String>,
    archived: i64,
    is_pinned: i64,
    rollout_path: Option<String>,
    created_at_ms: i64,
    updated_at_ms: i64,
}

fn discover_via_sqlite(
    sqlite_path: &Path,
    index_names: &HashMap<String, String>,
) -> Result<Vec<CodexThreadEntry>> {
    const SCRIPT: &str = r#"
import json, sqlite3, sys
db_path = sys.argv[1]
con = sqlite3.connect(f"file:{db_path}?mode=ro", uri=True)
cur = con.cursor()
cols = {r[1] for r in cur.execute("PRAGMA table_info(threads)").fetchall()}
name_expr = "name" if "name" in cols else "NULL"
pinned_expr = "COALESCE(is_pinned, 0)" if "is_pinned" in cols else "0"
created_expr = "COALESCE(created_at_ms, created_at * 1000, 0)" if "created_at_ms" in cols else "COALESCE(created_at * 1000, 0)"
updated_expr = "COALESCE(updated_at_ms, updated_at * 1000, 0)" if "updated_at_ms" in cols else "COALESCE(updated_at * 1000, 0)"
rows = cur.execute(f"""
  SELECT id, {name_expr}, title, cwd, COALESCE(archived, 0), {pinned_expr}, rollout_path, {created_expr}, {updated_expr}
  FROM threads
  WHERE COALESCE(title, '') != 'Guardian review'
    AND (source IS NULL OR source NOT LIKE '%subagent%')
  ORDER BY {updated_expr} DESC
""").fetchall()
con.close()
out = [
  {
    "id": r[0],
    "name": r[1],
    "title": r[2],
    "cwd": r[3],
    "archived": int(r[4] or 0),
    "is_pinned": int(r[5] or 0),
    "rollout_path": r[6],
    "created_at_ms": int(r[7] or 0),
    "updated_at_ms": int(r[8] or 0),
  }
  for r in rows
]
sys.stdout.write(json.dumps(out, ensure_ascii=False))
"#;

    let stdout = run_python(SCRIPT, &[sqlite_path.to_string_lossy().as_ref()])?;
    let rows: Vec<SqliteThreadRow> =
        serde_json::from_str(&stdout).context("Не удалось разобрать индекс state_5.sqlite")?;
    let mut entries = Vec::with_capacity(rows.len());
    let mut seen = HashSet::new();
    for row in rows {
        if row.id.is_empty() || !seen.insert(row.id.clone()) {
            continue;
        }
        let Some(raw_path) = row.rollout_path.as_deref() else {
            continue;
        };
        let Some(path) = resolve_rollout_path(raw_path) else {
            continue;
        };
        let raw_title = row
            .name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| index_names.get(&row.id).map(String::as_str))
            .or_else(|| {
                row.title
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or("Чат из Codex");
        if raw_title == "Guardian review" {
            continue;
        }
        entries.push(CodexThreadEntry {
            id: row.id,
            title: clean_codex_title(raw_title),
            cwd: normalize_codex_cwd(row.cwd.as_deref().unwrap_or("")),
            archived: row.archived != 0,
            pinned: row.is_pinned != 0,
            created_at_ms: row.created_at_ms,
            updated_at_ms: row.updated_at_ms.max(row.created_at_ms),
            rollout_path: path,
        });
    }
    entries.sort_by_key(|a| std::cmp::Reverse(a.updated_at_ms));
    Ok(entries)
}

fn discover_via_jsonl_scan(
    codex_dir: &Path,
    index_names: &HashMap<String, String>,
) -> Result<Vec<CodexThreadEntry>> {
    let mut files = Vec::new();
    collect_rollout_files(&codex_dir.join("sessions"), false, &mut files);
    collect_rollout_files(&codex_dir.join("archived_sessions"), true, &mut files);

    let mut entries = Vec::new();
    let mut seen = HashSet::new();
    for (path, archived) in files {
        if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
            continue;
        }
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        let Some(meta) = extract_rollout_meta(&content) else {
            continue;
        };
        if meta.is_subagent || meta.id.is_empty() || !seen.insert(meta.id.clone()) {
            continue;
        }
        let index_title = index_names.get(&meta.id).map(String::as_str);
        if index_title == Some("Guardian review") {
            continue;
        }
        let fallback_ts = file_mtime_ms(&path).unwrap_or_else(now);
        let parsed = parse_rollout_jsonl(&content, meta.created_at_ms.unwrap_or(fallback_ts));
        if parsed.is_empty() {
            continue;
        }
        let raw_title = index_title
            .or_else(|| {
                parsed
                    .iter()
                    .find(|m| m.role == "user")
                    .map(|m| m.text.as_str())
            })
            .unwrap_or("Чат из Codex");
        let created = meta
            .created_at_ms
            .or_else(|| parsed.first().map(|m| m.created_at_ms))
            .unwrap_or(fallback_ts);
        let updated = parsed
            .last()
            .map(|m| m.created_at_ms)
            .unwrap_or(created)
            .max(fallback_ts);
        entries.push(CodexThreadEntry {
            id: meta.id,
            title: clean_codex_title(raw_title),
            cwd: normalize_codex_cwd(&meta.cwd),
            archived,
            pinned: false,
            created_at_ms: created,
            updated_at_ms: updated,
            rollout_path: path,
        });
    }
    entries.sort_by_key(|a| std::cmp::Reverse(a.updated_at_ms));
    Ok(entries)
}

fn collect_rollout_files(dir: &Path, archived: bool, out: &mut Vec<(PathBuf, bool)>) {
    let Ok(read_dir) = fs::read_dir(dir) else {
        return;
    };
    for entry in read_dir.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rollout_files(&path, archived, out);
        } else if path.is_file() {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default();
            if name.ends_with(".jsonl") || name.ends_with(".jsonl.zst") {
                out.push((path, archived));
            }
        }
    }
}

struct RolloutMeta {
    id: String,
    cwd: String,
    is_subagent: bool,
    created_at_ms: Option<i64>,
}

fn extract_rollout_meta(content: &str) -> Option<RolloutMeta> {
    for line in content.lines().take(20) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        if val.get("type").and_then(Value::as_str) != Some("session_meta") {
            continue;
        }
        let payload = val.get("payload")?;
        let id = payload
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let cwd = payload
            .get("cwd")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let is_subagent = match payload.get("source") {
            Some(Value::Object(map)) => map.contains_key("subagent"),
            Some(Value::String(s)) => s.contains("subagent"),
            _ => false,
        };
        let created_at_ms = payload
            .get("timestamp")
            .and_then(Value::as_str)
            .or_else(|| val.get("timestamp").and_then(Value::as_str))
            .and_then(parse_iso_timestamp_ms);
        return Some(RolloutMeta {
            id,
            cwd,
            is_subagent,
            created_at_ms,
        });
    }
    None
}

pub fn load_codex_payloads(entries: &[CodexThreadEntry]) -> Result<Vec<CodexImportPayload>> {
    let mut zst_paths: Vec<&Path> = Vec::new();
    for entry in entries {
        if is_zst_path(&entry.rollout_path) {
            zst_paths.push(&entry.rollout_path);
        }
    }
    let decompressed = if zst_paths.is_empty() {
        HashMap::new()
    } else {
        decompress_zst_batch(&zst_paths)?
    };

    let mut payloads = Vec::with_capacity(entries.len());
    for entry in entries {
        let content = if is_zst_path(&entry.rollout_path) {
            decompressed
                .get(&entry.rollout_path)
                .cloned()
                .with_context(|| {
                    format!(
                        "Не удалось распаковать архив Codex: {}",
                        entry.rollout_path.display()
                    )
                })?
        } else {
            fs::read_to_string(&entry.rollout_path).with_context(|| {
                format!(
                    "Не удалось прочитать файл Codex: {}",
                    entry.rollout_path.display()
                )
            })?
        };
        let fallback_ts = if entry.created_at_ms > 0 {
            entry.created_at_ms
        } else {
            now()
        };
        let messages = parse_rollout_jsonl(&content, fallback_ts);
        payloads.push(CodexImportPayload {
            entry: entry.clone(),
            messages,
        });
    }
    Ok(payloads)
}

fn resolve_rollout_path(raw_path: &str) -> Option<PathBuf> {
    let norm = normalize_codex_cwd(raw_path);
    if norm.is_empty() {
        return None;
    }
    let direct = PathBuf::from(&norm);
    if direct.is_file() {
        return Some(direct);
    }
    if !is_zst_path(&direct) {
        let compressed = PathBuf::from(format!("{norm}.zst"));
        if compressed.is_file() {
            return Some(compressed);
        }
    }
    None
}

fn is_zst_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("zst"))
}

fn decompress_zst_batch(paths: &[&Path]) -> Result<HashMap<PathBuf, String>> {
    const SCRIPT: &str = r#"
import json, sys
try:
    from compression import zstd
    def read_zst(p):
        with zstd.open(p, "rb") as f:
            return f.read().decode("utf-8", errors="replace")
except ImportError:
    import zstandard
    dctx = zstandard.ZstdDecompressor()
    def read_zst(p):
        with open(p, "rb") as f:
            with dctx.stream_reader(f) as r:
                return r.read().decode("utf-8", errors="replace")

paths = json.loads(sys.stdin.read())
out = {}
for p in paths:
    try:
        out[p] = read_zst(p)
    except Exception:
        out[p] = ""
sys.stdout.write(json.dumps(out, ensure_ascii=False))
"#;

    let path_strings: Vec<String> = paths
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    let input_json = serde_json::to_string(&path_strings)?;
    if let Ok(stdout) = run_python_with_stdin(SCRIPT, &[], &input_json)
        && let Ok(map) = serde_json::from_str::<HashMap<String, String>>(&stdout)
    {
        return Ok(map
            .into_iter()
            .map(|(k, v)| (PathBuf::from(k), v))
            .collect());
    }

    // Fallback: zstd CLI if installed
    let mut map = HashMap::new();
    for path in paths {
        let mut cmd = Command::new("zstd");
        cmd.args(["-dc", "--"])
            .arg(path)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        hide_window(&mut cmd);
        let output = cmd.output().with_context(
            || "Для чтения сжатых .jsonl.zst чатов Codex требуется Python 3.14+ или утилита zstd",
        )?;
        ensure!(
            output.status.success(),
            "zstd не смог распаковать {}",
            path.display()
        );
        map.insert(
            (*path).to_path_buf(),
            String::from_utf8_lossy(&output.stdout).into_owned(),
        );
    }
    Ok(map)
}

pub fn parse_rollout_jsonl(content: &str, fallback_ts_ms: i64) -> Vec<CodexParsedMessage> {
    let mut out: Vec<CodexParsedMessage> = Vec::new();
    let mut last_ts = fallback_ts_ms;
    let mut pending_commentary: Vec<(i64, String)> = Vec::new();
    let mut has_final_in_turn = false;

    let flush_commentary =
        |out: &mut Vec<CodexParsedMessage>, pending: &mut Vec<(i64, String)>, has_final: bool| {
            if !has_final && !pending.is_empty() {
                let ts = pending.last().map(|(t, _)| *t).unwrap_or(fallback_ts_ms);
                let merged = pending
                    .iter()
                    .map(|(_, s)| s.as_str())
                    .collect::<Vec<_>>()
                    .join("\n\n");
                if !merged.trim().is_empty() {
                    out.push(CodexParsedMessage {
                        role: "assistant".into(),
                        text: merged,
                        created_at_ms: ts,
                    });
                }
            }
            pending.clear();
        };

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        if let Some(ts) = val
            .get("timestamp")
            .and_then(Value::as_str)
            .and_then(parse_iso_timestamp_ms)
        {
            last_ts = ts;
        }

        if val.get("type").and_then(Value::as_str) != Some("response_item") {
            continue;
        }
        let Some(payload) = val.get("payload") else {
            continue;
        };
        if payload.get("type").and_then(Value::as_str) != Some("message") {
            continue;
        }
        let Some(role) = payload.get("role").and_then(Value::as_str) else {
            continue;
        };

        match role {
            "user" => {
                let text = extract_message_text(payload, "input_text");
                if text.is_empty() || is_synthetic_codex_user_text(&text) {
                    continue;
                }
                flush_commentary(&mut out, &mut pending_commentary, has_final_in_turn);
                has_final_in_turn = false;
                out.push(CodexParsedMessage {
                    role: "user".into(),
                    text,
                    created_at_ms: last_ts,
                });
            }
            "assistant" => {
                let text = extract_message_text(payload, "output_text");
                if text.is_empty() {
                    continue;
                }
                let phase = payload.get("phase").and_then(Value::as_str);
                if phase == Some("commentary") {
                    pending_commentary.push((last_ts, text));
                } else {
                    pending_commentary.clear();
                    has_final_in_turn = true;
                    out.push(CodexParsedMessage {
                        role: "assistant".into(),
                        text,
                        created_at_ms: last_ts,
                    });
                }
            }
            _ => {}
        }
    }

    flush_commentary(&mut out, &mut pending_commentary, has_final_in_turn);
    out
}

fn extract_message_text(payload: &Value, expected_part_type: &str) -> String {
    let Some(items) = payload.get("content").and_then(Value::as_array) else {
        return String::new();
    };
    let mut parts = Vec::new();
    for item in items {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let part_type = obj.get("type").and_then(Value::as_str).unwrap_or("");
        if part_type != expected_part_type && part_type != "text" {
            continue;
        }
        if let Some(text) = obj.get("text").and_then(Value::as_str) {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                parts.push(trimmed);
            }
        }
    }
    parts.join("\n\n")
}

fn is_synthetic_codex_user_text(text: &str) -> bool {
    let trimmed = text.trim_start();
    const PREFIXES: &[&str] = &[
        "<environment_context>",
        "<INSTRUCTIONS>",
        "<permissions instructions>",
        "<collaboration_mode>",
        "<user_instructions>",
        "<turn_aborted>",
        "<recommended_plugins>",
        "<external_codex_apps_open_page>",
        "<subagent_notification>",
        "# AGENTS.md instructions",
        "<AGENTS.md",
    ];
    PREFIXES.iter().any(|prefix| trimmed.starts_with(prefix))
}

impl Workspace {
    pub fn import_codex_chats(
        &mut self,
        payloads: Vec<CodexImportPayload>,
        target: CodexImportTarget,
    ) -> Result<CodexImportReport> {
        let mut candidate = self.clone();
        let report = candidate.import_codex_chats_inner(payloads, target)?;
        candidate.validate()?;
        *self = candidate;
        Ok(report)
    }

    fn import_codex_chats_inner(
        &mut self,
        payloads: Vec<CodexImportPayload>,
        target: CodexImportTarget,
    ) -> Result<CodexImportReport> {
        let mut report = CodexImportReport::default();
        if let CodexImportTarget::ExistingProject(ref pid) = target {
            ensure!(
                self.projects.iter().any(|p| &p.id == pid),
                "Выбранный проект Quasar не найден"
            );
        }

        let mut existing_chat_ids: HashSet<String> =
            self.chats.iter().map(|c| c.id.clone()).collect();
        let mut import_group_id: Option<String> = self
            .groups
            .iter()
            .find(|g| g.name == "Импорт из Codex")
            .map(|g| g.id.clone());

        for payload in payloads {
            let cid = codex_chat_id(&payload.entry.id);
            if existing_chat_ids.contains(&cid) {
                report.skipped_existing += 1;
                continue;
            }
            if payload.messages.is_empty() {
                report.skipped_empty += 1;
                continue;
            }

            let (project_id, folders, ssh_host) = match &target {
                CodexImportTarget::ExistingProject(pid) => {
                    let project = self
                        .projects
                        .iter()
                        .find(|p| &p.id == pid)
                        .context("Выбранный проект Quasar не найден")?;
                    let folders = if !project.folders.is_empty() {
                        project.folders.clone()
                    } else if !payload.entry.cwd.is_empty() {
                        vec![payload.entry.cwd.clone()]
                    } else {
                        Vec::new()
                    };
                    (project.id.clone(), folders, project.ssh_host.clone())
                }
                CodexImportTarget::MatchOrCreateProjects => {
                    let cwd_key = normalize_path_key(&payload.entry.cwd);
                    if !cwd_key.is_empty() {
                        if let Some(matched) = self.projects.iter().find(|p| {
                            p.ssh_host.is_none()
                                && p.folders.iter().any(|f| normalize_path_key(f) == cwd_key)
                        }) {
                            (matched.id.clone(), matched.folders.clone(), None)
                        } else {
                            let gid = match &import_group_id {
                                Some(id) => id.clone(),
                                None => {
                                    let id = Uuid::new_v4().to_string();
                                    self.groups.push(Group {
                                        id: id.clone(),
                                        name: "Импорт из Codex".into(),
                                        collapsed: false,
                                    });
                                    import_group_id = Some(id.clone());
                                    id
                                }
                            };
                            let pid = Uuid::new_v4().to_string();
                            let folders = vec![payload.entry.cwd.clone()];
                            self.projects.push(Project {
                                id: pid.clone(),
                                name: folder_display_name(&payload.entry.cwd),
                                group_id: Some(gid),
                                folders: folders.clone(),
                                collapsed: false,
                                ssh_host: None,
                                default_model: None,
                                default_mode: None,
                                starter_prompt: String::new(),
                                pinned: false,
                            });
                            report.created_projects += 1;
                            (pid, folders, None)
                        }
                    } else if let Some(quick) = self.projects.iter().find(|p| {
                        p.name == "Без проекта" && p.folders.is_empty() && p.ssh_host.is_none()
                    }) {
                        (quick.id.clone(), Vec::new(), None)
                    } else {
                        let pid = Uuid::new_v4().to_string();
                        self.projects.push(Project {
                            id: pid.clone(),
                            name: "Без проекта".into(),
                            group_id: None,
                            folders: Vec::new(),
                            collapsed: false,
                            ssh_host: None,
                            default_model: None,
                            default_mode: None,
                            starter_prompt: String::new(),
                            pinned: false,
                        });
                        report.created_projects += 1;
                        (pid, Vec::new(), None)
                    }
                }
            };

            let mut chat_messages = Vec::with_capacity(payload.messages.len());
            for (idx, msg) in payload.messages.into_iter().enumerate() {
                chat_messages.push(Message {
                    id: format!("{cid}-m-{idx}"),
                    chat_id: cid.clone(),
                    role: msg.role,
                    text: msg.text,
                    status: "complete".into(),
                    created_at: msg.created_at_ms,
                    thinking: None,
                    tool_duration_ms: None,
                    turn_summary: None,
                });
            }
            let handoff = build_context_handoff(&chat_messages);
            let created_at = if payload.entry.created_at_ms > 0 {
                payload.entry.created_at_ms
            } else {
                chat_messages
                    .first()
                    .map(|m| m.created_at)
                    .unwrap_or_else(now)
            };
            let last_activity_at = if payload.entry.updated_at_ms > 0 {
                payload.entry.updated_at_ms
            } else {
                chat_messages
                    .last()
                    .map(|m| m.created_at)
                    .unwrap_or(created_at)
            };
            let title = clean_codex_title(&payload.entry.title);

            self.chats.push(Chat {
                id: cid.clone(),
                project_id,
                title,
                title_is_custom: Some(true),
                session_id: None,
                cli_model: None,
                cli_mode: None,
                draft: String::new(),
                created_at,
                last_activity_at,
                pinned: payload.entry.pinned,
                archived: payload.entry.archived,
                folders,
                ssh_host,
                context_handoff: handoff,
            });
            self.messages.extend(chat_messages);
            existing_chat_ids.insert(cid.clone());
            if report.first_imported_chat_id.is_none() {
                report.first_imported_chat_id = Some(cid);
            }
            report.imported += 1;
        }

        Ok(report)
    }
}

fn file_mtime_ms(path: &Path) -> Option<i64> {
    let meta = fs::metadata(path).ok()?;
    let modified = meta.modified().ok()?;
    let dur = modified.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(dur.as_millis() as i64)
}

/// Parses RFC 3339 UTC timestamp like `2026-11-17T11:52:14.351Z` into Unix milliseconds.
pub fn parse_iso_timestamp_ms(s: &str) -> Option<i64> {
    let s = s.trim();
    if s.len() < 19 {
        return None;
    }
    let bytes = s.as_bytes();
    if bytes[4] != b'-' || bytes[7] != b'-' || (bytes[10] != b'T' && bytes[10] != b' ') {
        return None;
    }
    if bytes[13] != b':' || bytes[16] != b':' {
        return None;
    }
    let year: i64 = s[0..4].parse().ok()?;
    let month: i64 = s[5..7].parse().ok()?;
    let day: i64 = s[8..10].parse().ok()?;
    let hour: i64 = s[11..13].parse().ok()?;
    let minute: i64 = s[14..16].parse().ok()?;
    let second: i64 = s[17..19].parse().ok()?;
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || !(0..=23).contains(&hour)
        || !(0..=59).contains(&minute)
        || !(0..=60).contains(&second)
    {
        return None;
    }
    let days = days_from_civil(year, month, day);
    let secs = days * 86_400 + hour * 3600 + minute * 60 + second;

    let mut ms = 0i64;
    if bytes.get(19) == Some(&b'.') {
        let frac: String = s[20..]
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .take(3)
            .collect();
        if !frac.is_empty() {
            let mut val: i64 = frac.parse().ok()?;
            for _ in frac.len()..3 {
                val *= 10;
            }
            ms = val;
        }
    }
    Some(secs * 1000 + ms)
}

// Howard Hinnant's civil-from-days inverse (days since 1970-01-01).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * m + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn hide_window(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

fn run_python(script: &str, args: &[&str]) -> Result<String> {
    run_python_with_stdin(script, args, "")
}

fn run_python_with_stdin(script: &str, args: &[&str], stdin_data: &str) -> Result<String> {
    use std::io::Write;
    let candidates: &[(&str, &[&str])] = if cfg!(windows) {
        &[("python", &[]), ("py", &["-3"]), ("python3", &[])]
    } else {
        &[("python3", &[]), ("python", &[])]
    };
    let mut last_err = String::new();
    for (bin, prefix) in candidates {
        let mut cmd = Command::new(bin);
        cmd.args(*prefix)
            .arg("-c")
            .arg(script)
            .args(args)
            .env("PYTHONIOENCODING", "utf-8")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        hide_window(&mut cmd);
        let Ok(mut child) = cmd.spawn() else {
            continue;
        };
        if !stdin_data.is_empty()
            && let Some(mut stdin) = child.stdin.take()
        {
            let _ = stdin.write_all(stdin_data.as_bytes());
        } else {
            drop(child.stdin.take());
        }
        let Ok(output) = child.wait_with_output() else {
            continue;
        };
        if output.status.success() {
            return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
        }
        last_err = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    }
    bail!(
        "Python недоступен или вернул ошибку{}",
        if last_err.is_empty() {
            String::new()
        } else {
            format!(": {last_err}")
        }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_windows_extended_cwd_and_titles() {
        assert_eq!(
            normalize_codex_cwd(r"\\?\C:\Users\asus\repo\quasar\"),
            r"C:\Users\asus\repo\quasar"
        );
        assert_eq!(
            normalize_codex_cwd(r"\\?\UNC\server\share\dir\"),
            r"\\server\share\dir"
        );
        assert_eq!(
            clean_codex_title("\n  Первая   строка\nВторая строка"),
            "Первая строка"
        );
        assert_eq!(
            folder_display_name(r"\\?\C:\Users\asus\repo\quasar"),
            "quasar"
        );
    }

    #[test]
    fn parses_rollout_jsonl_filtering_synthetic_context_and_commentary() {
        let sample = [
            r#"{"timestamp":"2026-12-01T10:00:00.000Z","type":"session_meta","payload":{"id":"t-1","cwd":"C:\\work\\app","source":"vscode"}}"#,
            r#"{"timestamp":"2026-12-01T10:00:01.000Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"<environment_context>\n<cwd>C:\\work\\app</cwd>\n</environment_context>"}]}}"#,
            r#"{"timestamp":"2026-12-01T10:00:02.000Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Как настроить DNS?"}]}}"#,
            r#"{"timestamp":"2026-12-01T10:00:03.000Z","type":"response_item","payload":{"type":"message","role":"assistant","phase":"commentary","content":[{"type":"output_text","text":"Проверю конфиг…"}]}}"#,
            r#"{"timestamp":"2026-12-01T10:00:05.500Z","type":"response_item","payload":{"type":"message","role":"assistant","phase":"final_answer","content":[{"type":"output_text","text":"Отредактируйте /etc/resolv.conf"}]}}"#,
            r#"{"timestamp":"2026-12-01T10:01:00.000Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"А через nmcli?"}]}}"#,
            r#"{"timestamp":"2026-12-01T10:01:02.000Z","type":"response_item","payload":{"type":"message","role":"assistant","phase":"commentary","content":[{"type":"output_text","text":"Черновой ответ без финала"}]}}"#,
        ]
        .join("\n");

        let msgs = parse_rollout_jsonl(&sample, 1000);
        assert_eq!(msgs.len(), 4);
        assert_eq!(msgs[0].role, "user");
        assert_eq!(msgs[0].text, "Как настроить DNS?");
        assert_eq!(msgs[1].role, "assistant");
        assert_eq!(msgs[1].text, "Отредактируйте /etc/resolv.conf");
        assert_eq!(msgs[2].role, "user");
        assert_eq!(msgs[2].text, "А через nmcli?");
        assert_eq!(msgs[3].role, "assistant");
        assert_eq!(msgs[3].text, "Черновой ответ без финала");
    }

    #[test]
    fn imports_codex_chats_matching_projects_and_deduplicating() {
        let dir = tempfile::tempdir().unwrap();
        let existing_dir = dir.path().join("quasar");
        let other_dir = dir.path().join("other-app");
        fs::create_dir_all(&existing_dir).unwrap();
        fs::create_dir_all(&other_dir).unwrap();
        let existing_path = existing_dir.to_string_lossy().into_owned();
        let other_path = other_dir.to_string_lossy().into_owned();

        let mut ws = Workspace::default();
        let existing_pid = ws
            .add_project("Quasar", vec![existing_path.clone()], None)
            .unwrap();

        let p1 = CodexImportPayload {
            entry: CodexThreadEntry {
                id: "thread-1".into(),
                title: "Чат в существующем проекте".into(),
                cwd: existing_path,
                archived: false,
                pinned: true,
                created_at_ms: 1_700_000_000_000,
                updated_at_ms: 1_700_000_050_000,
                rollout_path: PathBuf::from("dummy1.jsonl"),
            },
            messages: vec![
                CodexParsedMessage {
                    role: "user".into(),
                    text: "Привет".into(),
                    created_at_ms: 1_700_000_000_000,
                },
                CodexParsedMessage {
                    role: "assistant".into(),
                    text: "Привет! Чем помочь?".into(),
                    created_at_ms: 1_700_000_010_000,
                },
            ],
        };
        let p2 = CodexImportPayload {
            entry: CodexThreadEntry {
                id: "thread-2".into(),
                title: "Новый проект".into(),
                cwd: other_path,
                archived: true,
                pinned: false,
                created_at_ms: 1_700_000_100_000,
                updated_at_ms: 1_700_000_200_000,
                rollout_path: PathBuf::from("dummy2.jsonl"),
            },
            messages: vec![CodexParsedMessage {
                role: "user".into(),
                text: "Вопрос".into(),
                created_at_ms: 1_700_000_100_000,
            }],
        };

        let report = ws
            .import_codex_chats(
                vec![p1.clone(), p2.clone()],
                CodexImportTarget::MatchOrCreateProjects,
            )
            .unwrap();
        assert_eq!(report.imported, 2);
        assert_eq!(report.skipped_existing, 0);
        assert_eq!(report.created_projects, 1);
        assert_eq!(ws.chats.len(), 2);
        assert_eq!(ws.chats[0].project_id, existing_pid);
        assert!(ws.chats[0].context_handoff.is_some());
        assert!(ws.chats[0].pinned);
        assert!(ws.chats[1].archived);
        assert!(ws.groups.iter().any(|g| g.name == "Импорт из Codex"));

        // Re-importing the same threads skips them without error.
        let second = ws
            .import_codex_chats(vec![p1, p2], CodexImportTarget::MatchOrCreateProjects)
            .unwrap();
        assert_eq!(second.imported, 0);
        assert_eq!(second.skipped_existing, 2);
        assert_eq!(ws.chats.len(), 2);
    }

    #[test]
    fn discovers_jsonl_rollouts_without_sqlite_and_skips_subagents() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = dir.path().join("sessions").join("2026").join("12");
        fs::create_dir_all(&sessions).unwrap();

        fs::write(
            dir.path().join("session_index.jsonl"),
            "{\"id\":\"u-1\",\"thread_name\":\"Настройка БД\"}\n",
        )
        .unwrap();

        fs::write(
            sessions.join("rollout-user.jsonl"),
            [
                r#"{"timestamp":"2026-12-05T12:00:00Z","type":"session_meta","payload":{"id":"u-1","cwd":"C:\\db","source":"vscode"}}"#,
                r#"{"timestamp":"2026-12-05T12:00:01Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Привет"}]}}"#,
            ]
            .join("\n"),
        )
        .unwrap();

        fs::write(
            sessions.join("rollout-subagent.jsonl"),
            [
                r#"{"timestamp":"2026-12-05T12:00:00Z","type":"session_meta","payload":{"id":"s-1","cwd":"C:\\db","source":{"subagent":{"other":"guardian"}}}}"#,
                r#"{"timestamp":"2026-12-05T12:00:01Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Review"}]}}"#,
            ]
            .join("\n"),
        )
        .unwrap();

        let entries = discover_codex_threads(dir.path()).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, "u-1");
        assert_eq!(entries[0].title, "Настройка БД");
        assert_eq!(entries[0].cwd, r"C:\db");
    }

    #[test]
    fn resolves_compressed_zst_rollout_when_sqlite_points_to_jsonl() {
        let dir = tempfile::tempdir().unwrap();
        let plain = dir.path().join("rollout-test.jsonl");
        let compressed = dir.path().join("rollout-test.jsonl.zst");
        fs::write(&compressed, b"fake-zst").unwrap();

        let raw = format!(r"\\?\{}", plain.display());
        let resolved = resolve_rollout_path(&raw).unwrap();
        assert_eq!(resolved, compressed);
    }
}
