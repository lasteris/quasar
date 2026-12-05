use crate::model::Message;
use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
pub enum ChatDisplayItem {
    Message(Message),
    ToolGroup { id: String, tools: Vec<Message> },
}

pub fn group_chat_messages(messages: &[Message]) -> Vec<ChatDisplayItem> {
    let mut items = Vec::new();
    let mut current_tools: Vec<Message> = Vec::new();
    for message in messages {
        if message.role == "tool" {
            current_tools.push(message.clone());
        } else {
            if !current_tools.is_empty() {
                let id = current_tools[0].id.clone();
                items.push(ChatDisplayItem::ToolGroup {
                    id,
                    tools: std::mem::take(&mut current_tools),
                });
            }
            items.push(ChatDisplayItem::Message(message.clone()));
        }
    }
    if !current_tools.is_empty() {
        let id = current_tools[0].id.clone();
        items.push(ChatDisplayItem::ToolGroup {
            id,
            tools: current_tools,
        });
    }
    items
}

pub fn split_tool_message(text: &str) -> (String, Option<String>) {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return ("Действие агента".into(), None);
    }
    if let Some((head, rest)) = trimmed.split_once("\n\n") {
        let detail = rest.trim();
        let detail = if detail.is_empty() {
            None
        } else {
            Some(detail.to_owned())
        };
        (head.trim().to_owned(), detail)
    } else if let Some((head, rest)) = trimmed.split_once('\n') {
        let detail = rest.trim();
        let detail = if detail.is_empty() {
            None
        } else {
            Some(detail.to_owned())
        };
        (head.trim().to_owned(), detail)
    } else {
        (trimmed.to_owned(), None)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PermissionKind {
    Command,
    FileEdit,
    Generic,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionPreview {
    pub kind: PermissionKind,
    pub headline: Option<String>,
    pub subtitle: Option<String>,
    pub details: Vec<(String, String)>,
}

pub fn format_permission_input(title: &str, raw: &Value) -> PermissionPreview {
    let Some(map) = raw.as_object() else {
        let headline = match raw {
            Value::Null => None,
            Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_owned()),
            other => Some(other.to_string()),
        };
        return PermissionPreview {
            kind: PermissionKind::Generic,
            headline,
            subtitle: None,
            details: Vec::new(),
        };
    };

    // Shell / command execution
    for key in ["command", "CommandLine", "cmd", "script"] {
        if let Some(cmd) = map.get(key).and_then(Value::as_str) {
            let subtitle = map
                .get("cwd")
                .or_else(|| map.get("Cwd"))
                .or_else(|| map.get("toolSummary"))
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let mut details = Vec::new();
            for (k, v) in map {
                if k == key || k == "cwd" || k == "Cwd" || k == "toolSummary" {
                    continue;
                }
                if let Some(rendered) = compact_json_value(v) {
                    details.push((k.clone(), rendered));
                }
            }
            return PermissionPreview {
                kind: PermissionKind::Command,
                headline: Some(cmd.to_owned()),
                subtitle,
                details,
            };
        }
    }

    // File read / write / edit
    for key in ["path", "Path", "file_path", "TargetFile", "AbsolutePath"] {
        if let Some(path) = map.get(key).and_then(Value::as_str) {
            let mut details = Vec::new();
            if let Some(target) = map.get("Target").and_then(Value::as_str) {
                details.push(("Удалить / заменить".into(), clip_text(target, 220)));
            }
            if let Some(replacement) = map.get("Replacement").and_then(Value::as_str) {
                details.push(("Новое содержимое".into(), clip_text(replacement, 220)));
            }
            if let Some(content) = map
                .get("Content")
                .or_else(|| map.get("content"))
                .and_then(Value::as_str)
            {
                details.push(("Содержимое".into(), clip_text(content, 240)));
            }
            if details.is_empty() {
                for (k, v) in map {
                    if k == key {
                        continue;
                    }
                    if let Some(rendered) = compact_json_value(v) {
                        details.push((k.clone(), rendered));
                    }
                }
            }
            return PermissionPreview {
                kind: PermissionKind::FileEdit,
                headline: Some(path.to_owned()),
                subtitle: Some(title.to_owned()),
                details,
            };
        }
    }

    let mut details = Vec::new();
    for (k, v) in map {
        if let Some(rendered) = compact_json_value(v) {
            details.push((k.clone(), rendered));
        }
    }
    PermissionPreview {
        kind: PermissionKind::Generic,
        headline: None,
        subtitle: None,
        details,
    }
}

fn compact_json_value(v: &Value) -> Option<String> {
    match v {
        Value::Null => None,
        Value::Bool(b) => Some(if *b { "да".into() } else { "нет".into() }),
        Value::Number(n) => Some(n.to_string()),
        Value::String(s) if s.trim().is_empty() => None,
        Value::String(s) => Some(clip_text(s.trim(), 180)),
        Value::Array(items) if items.is_empty() => None,
        Value::Array(items) => Some(format!("[{} элем.]", items.len())),
        Value::Object(obj) if obj.is_empty() => None,
        Value::Object(obj) => Some(format!("{{{} полей}}", obj.len())),
    }
}

fn clip_text(s: &str, max_chars: usize) -> String {
    let mut out: String = s.chars().take(max_chars).collect();
    if s.chars().count() > max_chars {
        out.push('…');
    }
    out
}

pub fn format_timestamp(ms: i64) -> String {
    if ms <= 0 {
        return String::new();
    }
    let secs = ms / 1000;
    let days = secs.div_euclid(86_400);
    let secs_of_day = secs.rem_euclid(86_400);
    let hour = secs_of_day / 3600;
    let minute = (secs_of_day % 3600) / 60;
    let now_days = (crate::model::now() / 1000).div_euclid(86_400);
    if days == now_days {
        format!("{hour:02}:{minute:02}")
    } else {
        let (_, month, day) = civil_from_days(days);
        format!("{day:02}.{month:02} {hour:02}:{minute:02}")
    }
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = y + if m <= 2 { 1 } else { 0 };
    (y, m as u32, d as u32)
}

pub fn extract_at_mention(text: &str) -> Option<(usize, String)> {
    let at_pos = text.rfind('@')?;
    if at_pos > 0 {
        let prev = text[..at_pos].chars().next_back()?;
        if !prev.is_whitespace() && prev != '(' && prev != '[' && prev != '"' {
            return None;
        }
    }
    let query = &text[at_pos + 1..];
    if query.chars().any(char::is_whitespace) {
        return None;
    }
    Some((at_pos, query.to_owned()))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitStatus {
    pub branch: String,
    pub dirty_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitChangedFile {
    pub status: String,
    pub path: String,
}

pub fn parse_git_changed_files(output: &str) -> Vec<GitChangedFile> {
    let mut files = Vec::new();
    for line in output.lines() {
        if line.starts_with("## ") || line.len() < 4 {
            continue;
        }
        let status = line[..2].trim().to_owned();
        let path = line[3..].trim().to_owned();
        if !path.is_empty() {
            files.push(GitChangedFile { status, path });
        }
    }
    files
}

pub fn extract_slash_command(text: &str) -> Option<String> {
    let trimmed = text.trim_start();
    let rest = trimmed.strip_prefix('/')?;
    if rest.chars().any(char::is_whitespace) {
        return None;
    }
    Some(rest.to_lowercase())
}

pub fn parse_git_status_output(output: &str) -> Option<GitStatus> {
    let mut lines = output.lines();
    let header = lines.next()?.trim();
    let rest = header.strip_prefix("## ")?;
    let branch = if let Some(b) = rest.strip_prefix("No commits yet on ") {
        b.to_owned()
    } else if let Some(b) = rest.strip_prefix("Initial commit on ") {
        b.to_owned()
    } else {
        rest.split("...")
            .next()
            .unwrap_or(rest)
            .split_whitespace()
            .next()
            .unwrap_or(rest)
            .to_owned()
    };
    if branch.is_empty() {
        return None;
    }
    let dirty_count = lines.filter(|line| !line.trim().is_empty()).count();
    Some(GitStatus {
        branch,
        dirty_count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(id: &str, role: &str, text: &str) -> Message {
        Message {
            id: id.into(),
            chat_id: "c1".into(),
            role: role.into(),
            text: text.into(),
            status: "complete".into(),
            created_at: 1_700_000_000_000,
        }
    }

    #[test]
    fn groups_consecutive_tool_messages() {
        let list = vec![
            msg("1", "user", "hi"),
            msg("2", "tool", "read file"),
            msg("3", "tool", "run test"),
            msg("4", "assistant", "done"),
        ];
        let grouped = group_chat_messages(&list);
        assert_eq!(grouped.len(), 3);
        assert!(matches!(grouped[0], ChatDisplayItem::Message(_)));
        match &grouped[1] {
            ChatDisplayItem::ToolGroup { id, tools } => {
                assert_eq!(id, "2");
                assert_eq!(tools.len(), 2);
            }
            _ => panic!("expected tool group"),
        }
        assert!(matches!(grouped[2], ChatDisplayItem::Message(_)));
    }

    #[test]
    fn formats_command_and_file_permissions() {
        let cmd = format_permission_input(
            "Run shell",
            &serde_json::json!({"CommandLine": "cargo test", "cwd": "/repo"}),
        );
        assert_eq!(cmd.kind, PermissionKind::Command);
        assert_eq!(cmd.headline.as_deref(), Some("cargo test"));
        assert_eq!(cmd.subtitle.as_deref(), Some("/repo"));

        let edit = format_permission_input(
            "Edit file",
            &serde_json::json!({"Path": "src/main.rs", "Replacement": "fn main() {}"}),
        );
        assert_eq!(edit.kind, PermissionKind::FileEdit);
        assert_eq!(edit.headline.as_deref(), Some("src/main.rs"));
        assert_eq!(edit.details.len(), 1);
    }

    #[test]
    fn extracts_at_mentions() {
        assert_eq!(
            extract_at_mention("check @src/ui"),
            Some((6, "src/ui".into()))
        );
        assert_eq!(extract_at_mention("@Cargo"), Some((0, "Cargo".into())));
        assert_eq!(extract_at_mention("email@example.com"), None);
        assert_eq!(extract_at_mention("check @src/ui done"), None);
    }

    #[test]
    fn parses_git_status_branch_and_dirty_count() {
        let parsed = parse_git_status_output("## main...origin/main\n M src/main.rs\n?? new.rs\n")
            .expect("parsed");
        assert_eq!(parsed.branch, "main");
        assert_eq!(parsed.dirty_count, 2);
        let files = parse_git_changed_files("## main...origin/main\n M src/main.rs\n?? new.rs\n");
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].status, "M");
        assert_eq!(files[0].path, "src/main.rs");
        assert_eq!(extract_slash_command("/rev"), Some("rev".into()));
        assert_eq!(extract_slash_command("/review now"), None);
    }
}
