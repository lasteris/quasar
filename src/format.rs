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
    let offset = local_utc_offset_seconds();
    let secs = ms / 1000 + offset;
    let days = secs.div_euclid(86_400);
    let secs_of_day = secs.rem_euclid(86_400);
    let hour = secs_of_day / 3600;
    let minute = (secs_of_day % 3600) / 60;
    let now_days = (crate::model::now() / 1000 + offset).div_euclid(86_400);
    if days == now_days {
        format!("{hour:02}:{minute:02}")
    } else {
        let (_, month, day) = civil_from_days(days);
        format!("{day:02}.{month:02} {hour:02}:{minute:02}")
    }
}

pub fn format_timestamp_full(ms: i64) -> String {
    if ms <= 0 {
        return "0000-00-00 00:00:00".into();
    }
    let secs = ms / 1000 + local_utc_offset_seconds();
    let days = secs.div_euclid(86_400);
    let secs_of_day = secs.rem_euclid(86_400);
    let hour = secs_of_day / 3600;
    let minute = (secs_of_day % 3600) / 60;
    let second = secs_of_day % 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
}

#[cfg(windows)]
fn local_utc_offset_seconds() -> i64 {
    static OFFSET: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    *OFFSET.get_or_init(|| {
        #[repr(C)]
        struct SystemTimeWin {
            year: u16,
            month: u16,
            day_of_week: u16,
            day: u16,
            hour: u16,
            minute: u16,
            second: u16,
            milliseconds: u16,
        }
        #[repr(C)]
        struct TimeZoneInformation {
            bias: i32,
            standard_name: [u16; 32],
            standard_date: SystemTimeWin,
            standard_bias: i32,
            daylight_name: [u16; 32],
            daylight_date: SystemTimeWin,
            daylight_bias: i32,
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetTimeZoneInformation(lp_time_zone_information: *mut TimeZoneInformation) -> u32;
        }
        let mut tzi = std::mem::MaybeUninit::<TimeZoneInformation>::zeroed();
        // SAFETY: GetTimeZoneInformation writes into the provided valid pointer.
        let mode = unsafe { GetTimeZoneInformation(tzi.as_mut_ptr()) };
        if mode == u32::MAX {
            return 0;
        }
        // SAFETY: GetTimeZoneInformation succeeded and initialized `tzi`.
        let tzi = unsafe { tzi.assume_init() };
        // TIME_ZONE_ID_DAYLIGHT == 2, TIME_ZONE_ID_STANDARD == 1
        let extra = match mode {
            2 => tzi.daylight_bias,
            1 => tzi.standard_bias,
            _ => 0,
        };
        // Windows Bias is UTC = local + bias (in minutes), so local = UTC - bias.
        -(i64::from(tzi.bias) + i64::from(extra)) * 60
    })
}

#[cfg(not(windows))]
fn local_utc_offset_seconds() -> i64 {
    0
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
        if !line.is_char_boundary(2) || !line.is_char_boundary(3) {
            continue;
        }
        let status = line[..2].trim().to_owned();
        let raw_path = line[3..].trim();
        // Handle renames/copies: `R  old -> new` or `C  old -> new`
        let effective = if status.starts_with('R') || status.starts_with('C') {
            raw_path
                .rsplit_once(" -> ")
                .map(|(_, dest)| dest)
                .unwrap_or(raw_path)
        } else {
            raw_path
        };
        let path = unquote_git_path(effective);
        if !path.is_empty() {
            files.push(GitChangedFile { status, path });
        }
    }
    files
}

fn unquote_git_path(raw: &str) -> String {
    let trimmed = raw.trim();
    let Some(inner) = trimmed.strip_prefix('"').and_then(|s| s.strip_suffix('"')) else {
        return trimmed.to_owned();
    };
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolCategory {
    Read,
    Search,
    Edit,
    Write,
    Run,
    Subagent,
    Other,
}

impl ToolCategory {
    pub fn badge(self) -> &'static str {
        match self {
            Self::Read => "READ",
            Self::Search => "SEARCH",
            Self::Edit => "EDIT",
            Self::Write => "WRITE",
            Self::Run => "RUN",
            Self::Subagent => "AGENT",
            Self::Other => "TOOL",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffLineKind {
    Added,
    Removed,
    Context,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: DiffLineKind,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolInfo {
    pub summary: String,
    pub category: ToolCategory,
    pub badge: &'static str,
    pub file_path: Option<String>,
    pub command: Option<String>,
    pub exit_code: Option<i64>,
    pub output_peek: Vec<String>,
    pub diff_lines: Vec<DiffLine>,
    pub error: Option<String>,
    pub raw_detail: Option<String>,
}

pub fn is_read_only_tool(name: &str) -> bool {
    matches!(
        name.trim().to_ascii_lowercase().as_str(),
        "read_file"
            | "view_file"
            | "view_file_outline"
            | "view_code_item"
            | "list_dir"
            | "find_by_name"
            | "grep_search"
            | "search_web"
            | "glob"
            | "read"
            | "find"
            | "ripgrep"
    )
}

pub fn classify_tool_name(name: &str) -> ToolCategory {
    let lower = name.trim().to_lowercase();
    if lower.starts_with("subagent")
        || lower.contains("subagent")
        || lower.contains("swarm")
        || lower.contains("workflow")
    {
        ToolCategory::Subagent
    } else if matches!(
        lower.as_str(),
        "run_command" | "command_status" | "send_command_input" | "bash" | "shell" | "exec"
    ) || lower.contains("command")
        || lower.contains("shell")
    {
        ToolCategory::Run
    } else if matches!(
        lower.as_str(),
        "edit_file" | "replace_file_content" | "multi_replace_file_content" | "patch"
    ) || lower.contains("edit")
        || lower.contains("replace")
    {
        ToolCategory::Edit
    } else if matches!(
        lower.as_str(),
        "write_file" | "write_to_file" | "create_file"
    ) || lower.contains("write")
    {
        ToolCategory::Write
    } else if matches!(
        lower.as_str(),
        "grep_search" | "find_by_name" | "search_web" | "ripgrep" | "glob" | "find"
    ) || lower.contains("search")
        || lower.contains("grep")
        || lower.contains("find")
    {
        ToolCategory::Search
    } else if matches!(
        lower.as_str(),
        "read_file" | "view_file" | "view_file_outline" | "list_dir" | "read"
    ) || lower.contains("read")
        || lower.contains("view")
        || lower.contains("list")
    {
        ToolCategory::Read
    } else {
        ToolCategory::Other
    }
}

pub fn format_duration_short(duration: std::time::Duration) -> String {
    let secs = duration.as_secs_f64();
    if secs < 60.0 {
        format!("{secs:.1}s")
    } else {
        let total = duration.as_secs();
        let mins = total / 60;
        let rem = total % 60;
        format!("{mins}m {rem:02}s")
    }
}

fn extract_json_block(detail: &str) -> Option<Value> {
    let trimmed = detail.trim();
    let body = trimmed
        .strip_prefix("```json")
        .and_then(|s| s.strip_suffix("```"))
        .map(str::trim)
        .unwrap_or(trimmed);
    serde_json::from_str(body).ok()
}

pub fn extract_diff_lines_from_value(value: &Value) -> Vec<DiffLine> {
    let mut lines = Vec::new();
    let Some(map) = value.as_object() else {
        return lines;
    };
    let params = map
        .get("parameters")
        .or_else(|| map.get("args"))
        .and_then(Value::as_object)
        .unwrap_or(map);

    if let Some(diff_str) = map
        .get("diff")
        .or_else(|| params.get("diff"))
        .and_then(Value::as_str)
    {
        for line in diff_str.lines().take(16) {
            if line.starts_with('+') && !line.starts_with("+++") {
                lines.push(DiffLine {
                    kind: DiffLineKind::Added,
                    text: clip_text(line, 140),
                });
            } else if line.starts_with('-') && !line.starts_with("---") {
                lines.push(DiffLine {
                    kind: DiffLineKind::Removed,
                    text: clip_text(line, 140),
                });
            } else if !line.is_empty() {
                lines.push(DiffLine {
                    kind: DiffLineKind::Context,
                    text: clip_text(line, 140),
                });
            }
        }
        return lines;
    }

    let push_pair = |target: Option<&str>, replacement: Option<&str>, out: &mut Vec<DiffLine>| {
        if let Some(t) = target {
            for line in t.lines().take(5) {
                out.push(DiffLine {
                    kind: DiffLineKind::Removed,
                    text: format!("- {}", clip_text(line, 130)),
                });
            }
        }
        if let Some(r) = replacement {
            for line in r.lines().take(5) {
                out.push(DiffLine {
                    kind: DiffLineKind::Added,
                    text: format!("+ {}", clip_text(line, 130)),
                });
            }
        }
    };

    if params.contains_key("Target") || params.contains_key("Replacement") {
        push_pair(
            params.get("Target").and_then(Value::as_str),
            params.get("Replacement").and_then(Value::as_str),
            &mut lines,
        );
    } else if let Some(edits) = params.get("Edits").and_then(Value::as_array) {
        for edit in edits.iter().take(2) {
            push_pair(
                edit.get("Target").and_then(Value::as_str),
                edit.get("Replacement").and_then(Value::as_str),
                &mut lines,
            );
        }
    } else if params.contains_key("old_string") || params.contains_key("new_string") {
        push_pair(
            params.get("old_string").and_then(Value::as_str),
            params.get("new_string").and_then(Value::as_str),
            &mut lines,
        );
    }
    lines
}

fn parse_exit_code(map: &serde_json::Map<String, Value>, output: Option<&str>) -> Option<i64> {
    if let Some(code) = map
        .get("exit_code")
        .or_else(|| map.get("exitCode"))
        .and_then(Value::as_i64)
    {
        return Some(code);
    }
    let text = output?;
    for line in text.lines().take(6) {
        if let Some(rest) = line.strip_prefix("Command exited with code ")
            && let Ok(code) = rest.trim().trim_end_matches('.').parse::<i64>()
        {
            return Some(code);
        }
    }
    None
}

pub fn parse_tool_message(text: &str) -> ToolInfo {
    let (summary, raw_detail) = split_tool_message(text);
    let category = classify_tool_name(&summary);
    let badge = category.badge();
    let mut info = ToolInfo {
        summary,
        category,
        badge,
        file_path: None,
        command: None,
        exit_code: None,
        output_peek: Vec::new(),
        diff_lines: Vec::new(),
        error: None,
        raw_detail: raw_detail.clone(),
    };
    let Some(detail) = raw_detail.as_deref() else {
        return info;
    };
    let Some(val) = extract_json_block(detail) else {
        return info;
    };
    let Some(map) = val.as_object() else {
        return info;
    };
    let params = map
        .get("parameters")
        .or_else(|| map.get("args"))
        .and_then(Value::as_object)
        .unwrap_or(map);

    for key in ["CommandLine", "command", "cmd", "script"] {
        if let Some(cmd) = params.get(key).and_then(Value::as_str)
            && !cmd.trim().is_empty()
        {
            info.command = Some(cmd.trim().to_owned());
            break;
        }
    }
    for key in [
        "Path",
        "path",
        "file_path",
        "TargetFile",
        "AbsolutePath",
        "DirectoryPath",
        "SearchPath",
    ] {
        if let Some(p) = params.get(key).and_then(Value::as_str)
            && !p.trim().is_empty()
        {
            info.file_path = Some(p.trim().to_owned());
            break;
        }
    }
    let output_str = map
        .get("output")
        .or_else(|| map.get("stdout"))
        .or_else(|| map.get("result"))
        .and_then(Value::as_str);
    info.exit_code = parse_exit_code(map, output_str);
    if let Some(err) = map.get("error").and_then(Value::as_str)
        && !err.trim().is_empty()
    {
        info.error = Some(clip_text(err.trim(), 220));
    }
    if let Some(out) = output_str {
        let non_empty: Vec<String> = out
            .lines()
            .map(str::trim_end)
            .filter(|l| !l.trim().is_empty() && !l.starts_with("Command exited with code "))
            .map(|l| clip_text(l, 140))
            .collect();
        let start = non_empty.len().saturating_sub(4);
        info.output_peek = non_empty[start..].to_vec();
    }
    info.diff_lines = extract_diff_lines_from_value(&val);
    info
}

pub fn extract_follow_up_suggestion(
    assistant_text: &str,
    had_error: bool,
    had_tool_edits: bool,
) -> Option<String> {
    let trimmed = assistant_text.trim();
    if trimmed.is_empty() && !had_error && !had_tool_edits {
        return None;
    }
    let is_ru = trimmed
        .chars()
        .any(|c| ('\u{0400}'..='\u{04FF}').contains(&c));

    // Check the last non-empty lines for an explicit offer or question from the agent.
    let tail_lines: Vec<&str> = trimmed
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("```"))
        .rev()
        .take(6)
        .collect();

    for line in &tail_lines {
        let clean = line
            .trim_start_matches(['-', '*', '•', '1', '2', '3', '.', ')', ' '])
            .trim();
        let lower = clean.to_lowercase();
        for prefix in [
            "would you like me to ",
            "do you want me to ",
            "want me to ",
            "should i ",
            "shall i ",
            "can i ",
            "хочешь, чтобы я ",
            "хотите, чтобы я ",
            "могу ",
            "нужно ли ",
            "стоит ли ",
        ] {
            if let Some(rest) = lower
                .strip_prefix(prefix)
                .and_then(|_| clean.get(prefix.len()..))
            {
                let candidate = rest.trim_end_matches(['?', '.', '!']).trim();
                if candidate.len() >= 4 {
                    let mut chars = candidate.chars();
                    if let Some(first) = chars.next() {
                        let capitalized = format!("{}{}", first.to_uppercase(), chars.as_str());
                        return Some(clip_text(&capitalized, 90));
                    }
                }
            }
        }
    }

    // Look for a backticked command in the last few lines (e.g. `cargo test`, `npm test`).
    for line in &tail_lines {
        if let Some(start) = line.find('`')
            && let Some(end) = line[start + 1..].find('`')
        {
            let cmd = line[start + 1..start + 1 + end].trim();
            if !cmd.is_empty()
                && !cmd.contains('\n')
                && cmd.len() <= 64
                && cmd.split_whitespace().count() >= 2
                && (cmd.starts_with("cargo ")
                    || cmd.starts_with("npm ")
                    || cmd.starts_with("pnpm ")
                    || cmd.starts_with("pytest")
                    || cmd.starts_with("git ")
                    || cmd.starts_with("python ")
                    || cmd.starts_with("uv "))
            {
                let prefix = if is_ru { "Запусти" } else { "Run" };
                return Some(clip_text(&format!("{prefix} {cmd}"), 90));
            }
        }
    }

    if had_error {
        return Some(
            if is_ru {
                "Исправь ошибку и повтори проверку"
            } else {
                "Fix the error and retry"
            }
            .into(),
        );
    }
    if had_tool_edits {
        return Some(
            if is_ru {
                "Проверь изменения и запусти тесты"
            } else {
                "Review the changes and run tests"
            }
            .into(),
        );
    }
    None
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
            thinking: None,
            tool_duration_ms: None,
            turn_summary: None,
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

    #[test]
    fn parses_tool_command_diff_and_duration() {
        let raw = "run_command\n\n```json\n{\"parameters\":{\"CommandLine\":\"cargo test\"},\"output\":\"Command exited with code 0.\\nrunning 3 tests\\nok\"}\n```";
        let info = parse_tool_message(raw);
        assert_eq!(info.category, ToolCategory::Run);
        assert_eq!(info.badge, "RUN");
        assert_eq!(info.command.as_deref(), Some("cargo test"));
        assert_eq!(info.exit_code, Some(0));
        assert_eq!(info.output_peek, vec!["running 3 tests", "ok"]);

        let edit_raw = "edit_file\n\n```json\n{\"parameters\":{\"Path\":\"src/main.rs\",\"Target\":\"old\",\"Replacement\":\"new\"}}\n```";
        let edit_info = parse_tool_message(edit_raw);
        assert_eq!(edit_info.category, ToolCategory::Edit);
        assert_eq!(edit_info.file_path.as_deref(), Some("src/main.rs"));
        assert_eq!(edit_info.diff_lines.len(), 2);
        assert_eq!(edit_info.diff_lines[0].kind, DiffLineKind::Removed);
        assert_eq!(edit_info.diff_lines[1].kind, DiffLineKind::Added);

        assert_eq!(
            format_duration_short(std::time::Duration::from_millis(420)),
            "0.4s"
        );
        assert_eq!(
            format_duration_short(std::time::Duration::from_secs(65)),
            "1m 05s"
        );
    }

    #[test]
    fn parses_git_renames_quoted_paths_and_read_only_tools() {
        let files = parse_git_changed_files(
            "## main\nR  src/old.rs -> src/new.rs\n M \"dir/my \\\"file\\\".rs\"\n?? untracked.txt\n",
        );
        assert_eq!(files.len(), 3);
        assert_eq!(files[0].status, "R");
        assert_eq!(files[0].path, "src/new.rs");
        assert_eq!(files[1].path, "dir/my \"file\".rs");
        assert_eq!(files[2].status, "??");
        assert_eq!(files[2].path, "untracked.txt");

        assert!(is_read_only_tool("read_file"));
        assert!(is_read_only_tool("view_file_outline"));
        assert!(is_read_only_tool("search_web"));
        assert!(is_read_only_tool("glob"));
        assert!(!is_read_only_tool("edit_file"));
        assert!(!is_read_only_tool("run_command"));
    }

    #[test]
    fn extracts_follow_up_suggestions() {
        assert_eq!(
            extract_follow_up_suggestion(
                "I updated the parser.\n\nWould you like me to run the test suite?",
                false,
                true
            )
            .as_deref(),
            Some("Run the test suite")
        );
        assert_eq!(
            extract_follow_up_suggestion(
                "Готово. Можешь проверить через `cargo test --locked`.",
                false,
                false
            )
            .as_deref(),
            Some("Запусти cargo test --locked")
        );
        assert_eq!(
            extract_follow_up_suggestion("Done.", false, true).as_deref(),
            Some("Review the changes and run tests")
        );
        assert_eq!(
            extract_follow_up_suggestion("Ошибка сборки.", true, false).as_deref(),
            Some("Исправь ошибку и повтори проверку")
        );
    }
}
