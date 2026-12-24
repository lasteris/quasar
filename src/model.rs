use anyhow::{Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub collapsed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub group_id: Option<String>,
    pub folders: Vec<String>,
    pub collapsed: bool,
    pub ssh_host: Option<String>,
    #[serde(default)]
    pub default_model: Option<String>,
    #[serde(default)]
    pub default_mode: Option<String>,
    #[serde(default)]
    pub starter_prompt: String,
    #[serde(default)]
    pub pinned: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PromptTemplate {
    pub id: String,
    pub slash: String,
    pub title: String,
    pub body: String,
}

fn default_font_scale() -> f32 {
    1.0
}
fn default_editor_cmd() -> String {
    "code".into()
}
fn default_true() -> bool {
    true
}
fn default_deepseek_base_url() -> String {
    "https://api.deepseek.com".into()
}
fn default_kimi_base_url() -> String {
    "https://api.moonshot.ai/v1".into()
}
fn default_glm_base_url() -> String {
    "https://api.z.ai/api/paas/v4".into()
}
fn default_openai_base_url() -> String {
    "https://api.openai.com/v1".into()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AppSettings {
    #[serde(default = "default_font_scale")]
    pub font_scale: f32,
    #[serde(default = "default_editor_cmd")]
    pub editor_command: String,
    #[serde(default)]
    pub terminal_command: String,
    #[serde(default = "default_true")]
    pub notifications_enabled: bool,
    #[serde(default)]
    pub deepseek_api_key: String,
    #[serde(default = "default_deepseek_base_url")]
    pub deepseek_base_url: String,
    #[serde(default)]
    pub kimi_api_key: String,
    #[serde(default = "default_kimi_base_url")]
    pub kimi_base_url: String,
    #[serde(default)]
    pub glm_api_key: String,
    #[serde(default = "default_glm_base_url")]
    pub glm_base_url: String,
    #[serde(default)]
    pub openai_api_key: String,
    #[serde(default = "default_openai_base_url")]
    pub openai_base_url: String,
    #[serde(default)]
    pub open_overview_on_start: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            font_scale: 1.0,
            editor_command: "code".into(),
            terminal_command: String::new(),
            notifications_enabled: true,
            deepseek_api_key: String::new(),
            deepseek_base_url: default_deepseek_base_url(),
            kimi_api_key: String::new(),
            kimi_base_url: default_kimi_base_url(),
            glm_api_key: String::new(),
            glm_base_url: default_glm_base_url(),
            openai_api_key: String::new(),
            openai_base_url: default_openai_base_url(),
            open_overview_on_start: false,
        }
    }
}

impl AppSettings {
    pub fn clamped_font_scale(&self) -> f32 {
        self.font_scale.clamp(0.85, 1.35)
    }
}

pub fn builtin_templates() -> Vec<PromptTemplate> {
    vec![
        PromptTemplate {
            id: "builtin-review".into(),
            slash: "review".into(),
            title: "Код-ревью изменений".into(),
            body: "Проверь текущие изменения (git diff) на баги, регрессии, крайние случаи и качество кода.".into(),
        },
        PromptTemplate {
            id: "builtin-tests".into(),
            slash: "tests".into(),
            title: "Написать и прогнать тесты".into(),
            body: "Напиши unit/integration тесты для последних изменений и прогони тестовый набор.".into(),
        },
        PromptTemplate {
            id: "builtin-fix".into(),
            slash: "fix".into(),
            title: "Найти и исправить ошибку".into(),
            body: "Найди первопричину ошибки, исправь её минимальным чистым патчем и проверь сборку.".into(),
        },
        PromptTemplate {
            id: "builtin-explain".into(),
            slash: "explain".into(),
            title: "Объяснить архитектуру".into(),
            body: "Кратко и по делу объясни, как устроен этот модуль и ключевые потоки данных.".into(),
        },
        PromptTemplate {
            id: "builtin-commit".into(),
            slash: "commit".into(),
            title: "Подготовить commit message".into(),
            body: "Посмотри git diff и предложи лаконичное, понятное сообщение коммита.".into(),
        },
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Chat {
    pub id: String,
    pub project_id: String,
    pub title: String,
    #[serde(default)]
    pub title_is_custom: Option<bool>,
    pub session_id: Option<String>,
    #[serde(default)]
    pub cli_model: Option<String>,
    #[serde(default)]
    pub cli_mode: Option<String>,
    pub draft: String,
    pub created_at: i64,
    #[serde(default)]
    pub last_activity_at: i64,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub archived: bool,
    pub folders: Vec<String>,
    pub ssh_host: Option<String>,
    #[serde(default)]
    pub context_handoff: Option<String>,
}

impl Chat {
    pub fn activity_at(&self) -> i64 {
        if self.last_activity_at > 0 {
            self.last_activity_at
        } else {
            self.created_at
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MessageTurnSummary {
    pub duration_ms: u64,
    pub tool_count: usize,
    #[serde(default)]
    pub model_label: Option<String>,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Message {
    pub id: String,
    pub chat_id: String,
    pub role: String,
    pub text: String,
    pub status: String,
    pub created_at: i64,
    #[serde(default)]
    pub thinking: Option<String>,
    #[serde(default)]
    pub tool_duration_ms: Option<u64>,
    #[serde(default)]
    pub turn_summary: Option<MessageTurnSummary>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Workspace {
    pub groups: Vec<Group>,
    pub projects: Vec<Project>,
    pub chats: Vec<Chat>,
    pub messages: Vec<Message>,
    pub selected_chat: Option<String>,
    #[serde(default)]
    pub sidebar_hidden: bool,
    #[serde(default)]
    pub light_theme: bool,
    #[serde(default)]
    pub sidebar_width: Option<f32>,
    #[serde(default)]
    pub show_archived: bool,
    #[serde(default)]
    pub root_group_collapsed: bool,
    #[serde(default)]
    pub split_chat: Option<String>,
    #[serde(default)]
    pub split_width: Option<f32>,
    #[serde(default)]
    pub templates: Vec<PromptTemplate>,
    #[serde(default)]
    pub settings: AppSettings,
}

#[derive(Debug, Clone)]
pub struct Submission {
    pub chat_id: String,
    pub text: String,
}
impl Submission {
    pub fn capture(workspace: &Workspace, text: &str) -> Option<Self> {
        let chat_id = workspace.selected_chat.as_ref()?;
        if text.trim().is_empty() || !workspace.chats.iter().any(|c| &c.id == chat_id) {
            return None;
        }
        Some(Self {
            chat_id: chat_id.clone(),
            text: text.trim().into(),
        })
    }
}

impl Workspace {
    pub fn remove_chat(&mut self, id: &str) -> Result<()> {
        let project_id = self
            .chats
            .iter()
            .find(|chat| chat.id == id)
            .ok_or_else(|| anyhow::anyhow!("Чат не найден"))?
            .project_id
            .clone();
        self.chats.retain(|chat| chat.id != id);
        self.messages.retain(|message| message.chat_id != id);
        if self.split_chat.as_deref() == Some(id) {
            self.split_chat = None;
        }
        if self.selected_chat.as_deref() == Some(id) {
            self.selected_chat = self
                .chats
                .iter()
                .rev()
                .find(|chat| chat.project_id == project_id)
                .or_else(|| self.chats.last())
                .map(|chat| chat.id.clone());
        }
        Ok(())
    }

    pub fn begin_submission(&mut self, submission: &Submission) -> Result<String> {
        ensure!(!submission.text.trim().is_empty(), "Введите сообщение");
        let chat = self
            .chats
            .iter_mut()
            .find(|c| c.id == submission.chat_id)
            .ok_or_else(|| anyhow::anyhow!("Чат не найден"))?;
        if chat.title == "Новый чат" && chat.title_is_custom != Some(true) {
            let first_line = submission.text.lines().next().unwrap_or("Чат").trim();
            chat.title = truncate_auto_title(first_line, 160);
        }
        if chat.draft.trim() == submission.text {
            chat.draft.clear();
        }
        self.append_message(&submission.chat_id, "user", &submission.text, "complete")?;
        self.append_message(&submission.chat_id, "assistant", "", "pending")
    }
    pub fn rename_chat(&mut self, id: &str, title: &str) -> Result<()> {
        let title = valid_name(title)?;
        let chat = self
            .chats
            .iter_mut()
            .find(|c| c.id == id)
            .ok_or_else(|| anyhow::anyhow!("Чат не найден"))?;
        chat.title = title;
        chat.title_is_custom = Some(true);
        Ok(())
    }
    pub fn update_chat_title(&mut self, id: &str, title: &str) {
        if let Ok(title) = valid_name(title)
            && let Some(chat) = self.chats.iter_mut().find(|c| c.id == id)
            && chat.title_is_custom != Some(true)
        {
            chat.title = title;
        }
    }
    pub fn add_group(&mut self, name: &str) -> Result<String> {
        let name = valid_name(name)?;
        let id = Uuid::new_v4().to_string();
        self.groups.push(Group {
            id: id.clone(),
            name,
            collapsed: false,
        });
        Ok(id)
    }
    pub fn add_project(
        &mut self,
        name: &str,
        folders: Vec<String>,
        group_id: Option<String>,
    ) -> Result<String> {
        let name = valid_name(name)?;
        self.check_group(group_id.as_deref())?;
        ensure!(!folders.is_empty(), "Выберите хотя бы одну папку проекта");
        let mut unique = Vec::new();
        for folder in folders {
            let path = Path::new(&folder);
            ensure!(
                path.is_absolute() && path.is_dir(),
                "Папка недоступна: {folder}"
            );
            if !unique
                .iter()
                .any(|existing: &String| existing.eq_ignore_ascii_case(&folder))
            {
                unique.push(folder);
            }
        }
        let id = Uuid::new_v4().to_string();
        self.projects.push(Project {
            id: id.clone(),
            name,
            group_id,
            folders: unique,
            collapsed: false,
            ssh_host: None,
            default_model: None,
            default_mode: None,
            starter_prompt: String::new(),
            pinned: false,
        });
        Ok(id)
    }
    pub fn add_remote_project(
        &mut self,
        name: &str,
        folders: Vec<String>,
        group_id: Option<String>,
        host: &str,
    ) -> Result<String> {
        let name = valid_name(name)?;
        self.check_group(group_id.as_deref())?;
        let first = folders
            .first()
            .ok_or_else(|| anyhow::anyhow!("Укажите хотя бы одну папку на сервере"))?;
        crate::cli::env::validate_ssh_target(host, first, &folders)?;
        let mut unique = Vec::new();
        for folder in folders {
            if !unique.contains(&folder) {
                unique.push(folder);
            }
        }
        let id = Uuid::new_v4().to_string();
        self.projects.push(Project {
            id: id.clone(),
            name,
            group_id,
            folders: unique,
            collapsed: false,
            ssh_host: Some(host.into()),
            default_model: None,
            default_mode: None,
            starter_prompt: String::new(),
            pinned: false,
        });
        Ok(id)
    }
    pub fn add_chat(&mut self, project_id: &str) -> Result<String> {
        let project = self
            .projects
            .iter()
            .find(|p| p.id == project_id)
            .ok_or_else(|| anyhow::anyhow!("Проект не найден"))?;
        let id = Uuid::new_v4().to_string();
        let ts = now();
        self.chats.push(Chat {
            id: id.clone(),
            project_id: project_id.into(),
            title: "Новый чат".into(),
            title_is_custom: None,
            session_id: None,
            cli_model: project.default_model.clone(),
            cli_mode: project.default_mode.clone(),
            draft: project.starter_prompt.clone(),
            created_at: ts,
            last_activity_at: ts,
            pinned: false,
            archived: false,
            folders: project.folders.clone(),
            ssh_host: project.ssh_host.clone(),
            context_handoff: None,
        });
        self.selected_chat = Some(id.clone());
        Ok(id)
    }
    pub fn move_project(&mut self, project_id: &str, group_id: Option<String>) -> Result<()> {
        self.check_group(group_id.as_deref())?;
        let project = self
            .projects
            .iter_mut()
            .find(|p| p.id == project_id)
            .ok_or_else(|| anyhow::anyhow!("Проект не найден"))?;
        project.group_id = group_id;
        Ok(())
    }
    pub fn append_message(
        &mut self,
        chat_id: &str,
        role: &str,
        text: &str,
        status: &str,
    ) -> Result<String> {
        ensure!(self.chats.iter().any(|c| c.id == chat_id), "Чат не найден");
        ensure!(
            ["user", "assistant", "tool", "system"].contains(&role),
            "Неизвестный тип сообщения"
        );
        ensure!(
            [
                "pending",
                "streaming",
                "in_progress",
                "complete",
                "interrupted",
                "error",
                "failed"
            ]
            .contains(&status),
            "Неизвестный статус сообщения"
        );
        let id = Uuid::new_v4().to_string();
        let ts = now();
        self.messages.push(Message {
            id: id.clone(),
            chat_id: chat_id.into(),
            role: role.into(),
            text: text.into(),
            status: status.into(),
            created_at: ts,
            thinking: None,
            tool_duration_ms: None,
            turn_summary: None,
        });
        if let Some(chat) = self.chats.iter_mut().find(|c| c.id == chat_id) {
            chat.last_activity_at = ts;
        }
        Ok(id)
    }

    pub fn clamped_sidebar_width(&self) -> f32 {
        self.sidebar_width.unwrap_or(294.0).clamp(220.0, 520.0)
    }

    pub fn clamped_split_width(&self) -> f32 {
        self.split_width.unwrap_or(460.0).clamp(300.0, 760.0)
    }

    pub fn toggle_pin_chat(&mut self, id: &str) -> Result<bool> {
        let chat = self
            .chats
            .iter_mut()
            .find(|c| c.id == id)
            .ok_or_else(|| anyhow::anyhow!("Чат не найден"))?;
        chat.pinned = !chat.pinned;
        Ok(chat.pinned)
    }

    pub fn toggle_pin_project(&mut self, id: &str) -> Result<bool> {
        let project = self
            .projects
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or_else(|| anyhow::anyhow!("Проект не найден"))?;
        project.pinned = !project.pinned;
        Ok(project.pinned)
    }

    pub fn toggle_archive_chat(&mut self, id: &str) -> Result<bool> {
        let chat = self
            .chats
            .iter_mut()
            .find(|c| c.id == id)
            .ok_or_else(|| anyhow::anyhow!("Чат не найден"))?;
        chat.archived = !chat.archived;
        if chat.archived {
            chat.pinned = false;
        }
        Ok(chat.archived)
    }

    pub fn chat_matches_query(&self, chat: &Chat, query_lower: &str) -> bool {
        if query_lower.is_empty() {
            return true;
        }
        if chat.title.to_lowercase().contains(query_lower) {
            return true;
        }
        self.messages
            .iter()
            .any(|m| m.chat_id == chat.id && m.text.to_lowercase().contains(query_lower))
    }

    pub fn chat_match_snippet(&self, chat_id: &str, query_lower: &str) -> Option<String> {
        if query_lower.is_empty() {
            return None;
        }
        let msg = self
            .messages
            .iter()
            .rev()
            .find(|m| m.chat_id == chat_id && m.text.to_lowercase().contains(query_lower))?;
        let line = msg
            .text
            .lines()
            .find(|l| l.to_lowercase().contains(query_lower))
            .unwrap_or(&msg.text)
            .trim();
        let clipped: String = line.chars().take(68).collect();
        if line.chars().count() > 68 {
            Some(format!("{clipped}…"))
        } else {
            Some(clipped)
        }
    }

    pub fn export_chat_markdown(&self, id: &str) -> Result<String> {
        let chat = self
            .chats
            .iter()
            .find(|c| c.id == id)
            .ok_or_else(|| anyhow::anyhow!("Чат не найден"))?;
        let project = self
            .projects
            .iter()
            .find(|p| p.id == chat.project_id)
            .map(|p| p.name.as_str())
            .unwrap_or("Проект");
        let env = chat
            .ssh_host
            .as_ref()
            .map(|h| format!("SSH ({h})"))
            .unwrap_or_else(|| "Локально".into());
        let mut out = String::new();
        out.push_str(&format!("# {}\n\n", chat.title));
        out.push_str(&format!("- **Проект:** {project}\n"));
        out.push_str(&format!("- **Окружение:** {env}\n"));
        if !chat.folders.is_empty() {
            out.push_str(&format!("- **Папки:** {}\n", chat.folders.join(", ")));
        }
        out.push_str("\n---\n\n");
        for message in self.messages.iter().filter(|m| m.chat_id == id) {
            let role = match message.role.as_str() {
                "user" => "Вы",
                "tool" => "Действие агента",
                "system" => "Система",
                _ => "Antigravity",
            };
            let ts = crate::format::format_timestamp(message.created_at);
            out.push_str(&format!("## {role} ({ts})\n\n{}\n\n", message.text.trim()));
        }
        Ok(out)
    }

    pub fn truncate_from_message(&mut self, chat_id: &str, message_id: &str) -> Result<usize> {
        let Some(pos) = self
            .messages
            .iter()
            .position(|m| m.chat_id == chat_id && m.id == message_id)
        else {
            bail!("Сообщение не найдено");
        };
        let mut removed = 0usize;
        let mut idx = 0usize;
        self.messages.retain(|m| {
            let keep = if idx >= pos && m.chat_id == chat_id {
                removed += 1;
                false
            } else {
                true
            };
            idx += 1;
            keep
        });
        let remaining: Vec<Message> = self
            .messages
            .iter()
            .filter(|m| m.chat_id == chat_id)
            .cloned()
            .collect();
        let handoff = build_context_handoff(&remaining);
        if let Some(chat) = self.chats.iter_mut().find(|c| c.id == chat_id) {
            chat.session_id = None;
            chat.context_handoff = handoff;
        }
        Ok(removed)
    }

    pub fn preceding_user_prompt(
        &self,
        chat_id: &str,
        message_id: &str,
    ) -> Option<(String, String)> {
        let chat_msgs: Vec<&Message> = self
            .messages
            .iter()
            .filter(|m| m.chat_id == chat_id)
            .collect();
        let pos = chat_msgs.iter().position(|m| m.id == message_id)?;
        for msg in chat_msgs[..=pos].iter().rev() {
            if msg.role == "user" {
                return Some((msg.id.clone(), msg.text.clone()));
            }
        }
        None
    }

    pub fn fork_chat_from_message(&mut self, chat_id: &str, message_id: &str) -> Result<String> {
        let source = self
            .chats
            .iter()
            .find(|c| c.id == chat_id)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("Чат не найден"))?;
        let source_msgs: Vec<Message> = self
            .messages
            .iter()
            .filter(|m| m.chat_id == chat_id)
            .cloned()
            .collect();
        let Some(pos) = source_msgs.iter().position(|m| m.id == message_id) else {
            bail!("Сообщение не найдено");
        };
        let new_id = Uuid::new_v4().to_string();
        let ts = now();
        let base_title: String = source.title.chars().take(145).collect();
        let copied = &source_msgs[..=pos];
        let handoff = build_context_handoff(copied);
        self.chats.push(Chat {
            id: new_id.clone(),
            project_id: source.project_id,
            title: format!("{base_title} (ветка)"),
            title_is_custom: Some(true),
            session_id: None,
            cli_model: source.cli_model,
            cli_mode: source.cli_mode,
            draft: String::new(),
            created_at: ts,
            last_activity_at: ts,
            pinned: false,
            archived: false,
            folders: source.folders,
            ssh_host: source.ssh_host,
            context_handoff: handoff,
        });
        for msg in copied {
            self.messages.push(Message {
                id: Uuid::new_v4().to_string(),
                chat_id: new_id.clone(),
                role: msg.role.clone(),
                text: msg.text.clone(),
                status: msg.status.clone(),
                created_at: msg.created_at,
                thinking: msg.thinking.clone(),
                tool_duration_ms: msg.tool_duration_ms,
                turn_summary: msg.turn_summary.clone(),
            });
        }
        self.selected_chat = Some(new_id.clone());
        Ok(new_id)
    }

    pub fn take_prompt_with_handoff(&mut self, chat_id: &str, prompt: &str) -> String {
        let handoff = self
            .chats
            .iter_mut()
            .find(|c| c.id == chat_id)
            .and_then(|c| c.context_handoff.take());
        match handoff {
            Some(ctx) if !ctx.is_empty() => format!("{ctx}\n\n{prompt}"),
            _ => prompt.to_owned(),
        }
    }

    pub fn remove_project(&mut self, id: &str) -> Result<Vec<String>> {
        ensure!(self.projects.iter().any(|p| p.id == id), "Проект не найден");
        let removed_chats: Vec<String> = self
            .chats
            .iter()
            .filter(|c| c.project_id == id)
            .map(|c| c.id.clone())
            .collect();
        self.projects.retain(|p| p.id != id);
        self.chats.retain(|c| c.project_id != id);
        self.messages
            .retain(|m| !removed_chats.iter().any(|cid| cid == &m.chat_id));
        if self
            .split_chat
            .as_ref()
            .is_some_and(|sid| removed_chats.iter().any(|cid| cid == sid))
        {
            self.split_chat = None;
        }
        if self
            .selected_chat
            .as_ref()
            .is_some_and(|sid| removed_chats.iter().any(|cid| cid == sid))
        {
            self.selected_chat = self.chats.last().map(|c| c.id.clone());
        }
        Ok(removed_chats)
    }

    pub fn remove_group(&mut self, id: &str) -> Result<()> {
        ensure!(self.groups.iter().any(|g| g.id == id), "Группа не найдена");
        self.groups.retain(|g| g.id != id);
        for project in &mut self.projects {
            if project.group_id.as_deref() == Some(id) {
                project.group_id = None;
            }
        }
        Ok(())
    }

    pub fn add_template(&mut self, slash: &str, title: &str, body: &str) -> Result<String> {
        let slash = slash.trim().trim_start_matches('/').to_lowercase();
        ensure!(
            !slash.is_empty()
                && slash
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
            "Команда должна содержать латиницу, цифры, - или _"
        );
        let title = valid_name(title)?;
        let body = body.trim();
        ensure!(!body.is_empty(), "Введите текст шаблона");
        let id = Uuid::new_v4().to_string();
        self.templates.push(PromptTemplate {
            id: id.clone(),
            slash,
            title,
            body: body.into(),
        });
        Ok(id)
    }

    pub fn remove_template(&mut self, id: &str) {
        self.templates.retain(|t| t.id != id);
    }

    pub fn all_templates(&self) -> Vec<PromptTemplate> {
        let mut list = self.templates.clone();
        for builtin in builtin_templates() {
            if !list.iter().any(|t| t.slash == builtin.slash) {
                list.push(builtin);
            }
        }
        list
    }
    pub fn recover_interrupted(&mut self) {
        for message in &mut self.messages {
            if matches!(
                message.status.as_str(),
                "streaming" | "pending" | "in_progress"
            ) {
                message.status = "interrupted".into();
            }
        }
    }
    fn check_group(&self, group_id: Option<&str>) -> Result<()> {
        if let Some(id) = group_id {
            ensure!(self.groups.iter().any(|g| g.id == id), "Группа не найдена");
        }
        Ok(())
    }
    pub fn validate(&self) -> Result<()> {
        let mut ids = HashSet::with_capacity(
            self.groups.len() + self.projects.len() + self.chats.len() + self.messages.len(),
        );
        let mut group_ids = HashSet::with_capacity(self.groups.len());
        for group in &self.groups {
            valid_name(&group.name)?;
            ensure!(
                !group.id.is_empty() && ids.insert(&group.id),
                "Повторяющийся идентификатор группы"
            );
            group_ids.insert(group.id.as_str());
        }
        let mut project_ids = HashSet::with_capacity(self.projects.len());
        for project in &self.projects {
            valid_name(&project.name)?;
            if let Some(gid) = project.group_id.as_deref() {
                ensure!(group_ids.contains(gid), "Группа не найдена");
            }
            ensure!(
                !project.id.is_empty() && ids.insert(&project.id),
                "Повторяющийся идентификатор проекта"
            );
            if let Some(host) = &project.ssh_host {
                ensure!(!project.folders.is_empty(), "Проект без папок");
                crate::cli::env::validate_ssh_target(host, &project.folders[0], &project.folders)?;
            }
            project_ids.insert(project.id.as_str());
        }
        let mut chat_ids = HashSet::with_capacity(self.chats.len());
        for chat in &self.chats {
            valid_name(&chat.title)?;
            ensure!(
                !chat.id.is_empty() && ids.insert(&chat.id),
                "Повторяющийся идентификатор чата"
            );
            ensure!(
                project_ids.contains(chat.project_id.as_str()),
                "Чат ссылается на отсутствующий проект"
            );
            if let Some(host) = &chat.ssh_host {
                ensure!(!chat.folders.is_empty(), "Чат без рабочего окружения");
                crate::cli::env::validate_ssh_target(host, &chat.folders[0], &chat.folders)?;
            }
            chat_ids.insert(chat.id.as_str());
        }
        for message in &self.messages {
            ensure!(
                !message.id.is_empty() && ids.insert(&message.id),
                "Повторяющийся идентификатор сообщения"
            );
            ensure!(
                chat_ids.contains(message.chat_id.as_str()),
                "Сообщение ссылается на отсутствующий чат"
            );
        }
        if let Some(selected) = &self.selected_chat {
            ensure!(
                chat_ids.contains(selected.as_str()),
                "Выбранный чат отсутствует"
            );
        }
        if let Some(split) = &self.split_chat {
            ensure!(
                chat_ids.contains(split.as_str()),
                "Дополнительный чат отсутствует"
            );
        }
        Ok(())
    }
}

pub(crate) fn build_context_handoff(messages: &[Message]) -> Option<String> {
    let relevant: Vec<&Message> = messages
        .iter()
        .filter(|m| matches!(m.role.as_str(), "user" | "assistant") && !m.text.trim().is_empty())
        .collect();
    if relevant.is_empty() {
        return None;
    }
    let start = relevant.len().saturating_sub(12);
    let mut out =
        String::from("[Контекст предыдущего диалога из Quasar — продолжите с этого места]:\n");
    const MAX_CHARS: usize = 6000;
    for msg in &relevant[start..] {
        let role = if msg.role == "user" {
            "Пользователь"
        } else {
            "Ассистент"
        };
        let body: String = msg.text.trim().chars().take(1200).collect();
        let entry = format!("\n{role}: {body}");
        if out.chars().count() + entry.chars().count() > MAX_CHARS {
            break;
        }
        out.push_str(&entry);
    }
    out.push_str("\n\n[Новое сообщение пользователя]:");
    Some(out)
}

pub fn valid_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        bail!("Введите название");
    }
    ensure!(
        name.chars().count() <= 160,
        "Название должно содержать не больше 160 символов"
    );
    Ok(name.into())
}

pub fn truncate_auto_title(text: &str, max_chars: usize) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return "Чат".to_owned();
    }
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_owned();
    }
    let limit = max_chars.saturating_sub(1);
    let prefix: String = trimmed.chars().take(limit).collect();
    let cut = prefix
        .rfind(char::is_whitespace)
        .map(|idx| prefix[..idx].trim_end())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| prefix.trim_end());
    format!("{cut}…")
}

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

#[cfg(test)]
mod title_tests {
    use super::*;

    #[test]
    fn auto_title_keeps_long_sentences_up_to_160_chars() {
        let prompt = "Когда форма внутри чата слишком длинная, не работает кнопка скрыть JSON и прокрутки вниз тоже нет";
        assert_eq!(truncate_auto_title(prompt, 160), prompt);
    }

    #[test]
    fn auto_title_truncates_on_word_boundary_with_ellipsis() {
        let prompt = "один два три четыре пять шесть семь восемь девять десять";
        let result = truncate_auto_title(prompt, 25);
        assert!(result.chars().count() <= 25);
        assert!(result.ends_with('…'));
        assert_eq!(result, "один два три четыре…");
    }
}
