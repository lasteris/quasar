use crate::cli::{
    process::{Line, Process},
    ssh_arguments,
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    process::Command,
    thread,
    time::{Duration, Instant},
};

#[derive(Debug, Clone, PartialEq)]
pub struct QuotaBucket {
    pub id: String,
    pub name: String,
    pub description: String,
    pub window: String,
    pub remaining_fraction: f64,
    pub reset_time: String,
}

impl QuotaBucket {
    pub fn percent(&self) -> u8 {
        (self.remaining_fraction.clamp(0.0, 1.0) * 100.0).round() as u8
    }

    pub fn short_window(&self) -> &str {
        match self.window.as_str() {
            "5h" => "5ч",
            "weekly" => "Нед",
            _ => self.name.as_str(),
        }
    }

    pub fn window_label(&self) -> &str {
        match self.window.as_str() {
            "5h" => "Лимит за 5 часов",
            "weekly" => "Недельный лимит",
            _ => self.name.as_str(),
        }
    }

    pub fn formatted_reset_time(&self) -> String {
        format_iso_utc(&self.reset_time)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct QuotaGroup {
    pub name: String,
    pub description: String,
    pub buckets: Vec<QuotaBucket>,
}

impl QuotaGroup {
    pub fn bucket(&self, window: &str) -> Option<&QuotaBucket> {
        self.buckets.iter().find(|b| b.window == window)
    }

    pub fn lowest_fraction(&self) -> f64 {
        self.buckets
            .iter()
            .map(|b| b.remaining_fraction.clamp(0.0, 1.0))
            .fold(1.0_f64, f64::min)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct QuotaSnapshot {
    pub description: String,
    pub groups: Vec<QuotaGroup>,
}

impl QuotaSnapshot {
    pub fn parse(text: &str) -> Result<Self> {
        let value = extract_json(text).context("agy usage не вернул корректный JSON")?;
        let status = value["status"].as_str().unwrap_or("");
        if status != "SUCCESS" {
            let err = value["error"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or("agy usage завершился с ошибкой");
            bail!("{err}");
        }
        let data = &value["command"]["data"];
        ensure!(data.is_object(), "В ответе agy usage нет данных о лимитах");
        let description = data["description"].as_str().unwrap_or("").to_owned();
        let raw_groups = data["groups"]
            .as_array()
            .context("В ответе agy usage нет списка групп лимитов")?;
        let mut groups = Vec::with_capacity(raw_groups.len());
        for group in raw_groups {
            let name = group["name"].as_str().unwrap_or("").trim().to_owned();
            if name.is_empty() {
                continue;
            }
            let group_desc = group["description"].as_str().unwrap_or("").to_owned();
            let raw_buckets = group["buckets"].as_array().cloned().unwrap_or_default();
            let mut buckets = Vec::with_capacity(raw_buckets.len());
            for bucket in raw_buckets {
                let Some(remaining_fraction) = bucket["remaining_fraction"].as_f64() else {
                    continue;
                };
                buckets.push(QuotaBucket {
                    id: bucket["id"].as_str().unwrap_or("").to_owned(),
                    name: bucket["name"].as_str().unwrap_or("").to_owned(),
                    description: bucket["description"].as_str().unwrap_or("").to_owned(),
                    window: bucket["window"].as_str().unwrap_or("").to_owned(),
                    remaining_fraction: remaining_fraction.clamp(0.0, 1.0),
                    reset_time: bucket["reset_time"].as_str().unwrap_or("").to_owned(),
                });
            }
            if !buckets.is_empty() {
                groups.push(QuotaGroup {
                    name,
                    description: group_desc,
                    buckets,
                });
            }
        }
        ensure!(!groups.is_empty(), "agy usage вернул пустой список лимитов");
        Ok(Self {
            description,
            groups,
        })
    }

    pub fn lowest_fraction(&self) -> f64 {
        self.groups
            .iter()
            .map(QuotaGroup::lowest_fraction)
            .fold(1.0_f64, f64::min)
    }

    pub fn group_for_model(&self, model_slug: Option<&str>) -> Option<&QuotaGroup> {
        if let Some(slug) = model_slug {
            let lower = slug.to_ascii_lowercase();
            let wants_3p = lower.contains("claude") || lower.contains("gpt");
            let wants_gemini = lower.contains("gemini") || lower.contains("orchestrator");
            if wants_3p
                && let Some(group) = self.groups.iter().find(|g| {
                    let n = g.name.to_ascii_lowercase();
                    n.contains("claude") || n.contains("gpt")
                })
            {
                return Some(group);
            }
            if wants_gemini
                && let Some(group) = self
                    .groups
                    .iter()
                    .find(|g| g.name.to_ascii_lowercase().contains("gemini"))
            {
                return Some(group);
            }
        }
        self.groups.iter().min_by(|a, b| {
            a.lowest_fraction()
                .partial_cmp(&b.lowest_fraction())
                .unwrap_or(std::cmp::Ordering::Equal)
        })
    }

    pub fn compact_summary(&self, model_slug: Option<&str>) -> String {
        let Some(group) = self.group_for_model(model_slug) else {
            return "Лимиты".into();
        };
        let mut parts = Vec::new();
        if let Some(five_h) = group.bucket("5h") {
            parts.push(format!("5ч {}%", five_h.percent()));
        }
        if let Some(weekly) = group.bucket("weekly") {
            parts.push(format!("Нед {}%", weekly.percent()));
        }
        if parts.is_empty() {
            for bucket in group.buckets.iter().take(2) {
                parts.push(format!("{} {}%", bucket.short_window(), bucket.percent()));
            }
        }
        if parts.is_empty() {
            "Лимиты".into()
        } else {
            parts.join(" · ")
        }
    }
}

pub struct UsageTarget {
    pub executable: PathBuf,
    pub arguments: Vec<String>,
    pub cwd: Option<PathBuf>,
    pub ssh_host: Option<String>,
}

pub fn fetch(target: UsageTarget) -> Result<QuotaSnapshot> {
    let remote = target.ssh_host.is_some();
    let mut process = if let Some(host) = &target.ssh_host {
        let cwd = target
            .cwd
            .as_ref()
            .context("Для SSH-проекта не указана рабочая папка")?;
        let mut command = Command::new("ssh");
        command.args(ssh_arguments(host, &cwd.to_string_lossy())?);
        let mut process = Process::spawn(command)?;
        process.write(&json!({
            "action": "usage",
            "cwd": cwd,
            "folders": [],
            "model": Value::Null,
            "session": Value::Null,
            "prompt": Value::Null,
            "mode": "policy"
        }))?;
        process
    } else {
        let fallback_cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let cwd = target.cwd.as_deref().unwrap_or(&fallback_cwd);
        let executable = crate::cli::env::local_executable(&target.executable, cwd);
        let mut command = Command::new(&executable);
        command.args(&target.arguments).args(["usage", "--json"]);
        if cwd.is_dir() {
            command.current_dir(cwd);
        }
        let mut process = Process::spawn(command)?;
        process.input.take();
        process
    };

    let mut text = String::new();
    let mut errors = String::new();
    let deadline = Instant::now() + Duration::from_secs(90);
    let mut heartbeat = Instant::now();
    loop {
        while let Ok(line) = process.lines.try_recv() {
            match line {
                Line::Out(line) => {
                    if !line.starts_with("QUASAR_AGY_EXECUTABLE=") {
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
            let status = process.child.wait()?;
            if !status.success() {
                if let Ok(parsed) = QuotaSnapshot::parse(&text) {
                    return Ok(parsed);
                }
                let detail = errors.trim();
                if detail.is_empty() {
                    bail!("Не удалось загрузить лимиты agy ({status})");
                }
                bail!("Не удалось загрузить лимиты agy: {detail}");
            }
            break;
        }
        if remote && heartbeat.elapsed() >= Duration::from_secs(1) {
            let _ = process.write(&json!({"event": "heartbeat"}));
            heartbeat = Instant::now();
        }
        ensure!(
            Instant::now() < deadline,
            "Истекло время загрузки лимитов agy"
        );
        thread::sleep(Duration::from_millis(25));
    }

    QuotaSnapshot::parse(&text).with_context(|| errors.trim().to_owned())
}

fn extract_json(text: &str) -> Result<Value> {
    let trimmed = text.trim();
    if let Ok(value) = serde_json::from_str::<Value>(trimmed) {
        return Ok(value);
    }
    for line in trimmed.lines().rev() {
        let line = line.trim();
        if line.starts_with('{')
            && let Ok(value) = serde_json::from_str::<Value>(line)
        {
            return Ok(value);
        }
    }
    bail!("Ответ не содержит JSON")
}

/// Formats an ISO-8601 UTC timestamp like `2026-12-05T19:09:50Z` as `05.12 19:09 UTC`.
pub fn format_iso_utc(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "—".into();
    }
    let Some((date, time)) = trimmed.split_once('T') else {
        return trimmed.to_owned();
    };
    let mut date_parts = date.split('-');
    let (_year, Some(month), Some(day)) = (date_parts.next(), date_parts.next(), date_parts.next())
    else {
        return trimmed.to_owned();
    };
    let time_clean = time.trim_end_matches('Z');
    let mut time_parts = time_clean.split(':');
    let (Some(hour), Some(minute)) = (time_parts.next(), time_parts.next()) else {
        return trimmed.to_owned();
    };
    let suffix = if time.ends_with('Z') { " UTC" } else { "" };
    format!("{day}.{month} {hour}:{minute}{suffix}")
}
