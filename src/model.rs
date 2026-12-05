use anyhow::{Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
#[cfg(feature = "storage")]
use surrealdb::types::SurrealValue;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "storage", derive(surrealdb::types::SurrealValue))]
pub struct Group {
    pub id: String,
    pub name: String,
    pub collapsed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "storage", derive(surrealdb::types::SurrealValue))]
pub struct Project {
    pub id: String,
    pub name: String,
    pub group_id: Option<String>,
    pub folders: Vec<String>,
    pub collapsed: bool,
    pub ssh_host: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "storage", derive(surrealdb::types::SurrealValue))]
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
    pub folders: Vec<String>,
    pub ssh_host: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "storage", derive(surrealdb::types::SurrealValue))]
pub struct Message {
    pub id: String,
    pub chat_id: String,
    pub role: String,
    pub text: String,
    pub status: String,
    pub created_at: i64,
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
            chat.title = submission
                .text
                .lines()
                .next()
                .unwrap_or("Чат")
                .chars()
                .take(70)
                .collect();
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
        crate::acp::ssh_arguments(host, first, &folders)?;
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
        self.chats.push(Chat {
            id: id.clone(),
            project_id: project_id.into(),
            title: "Новый чат".into(),
            title_is_custom: None,
            session_id: None,
            cli_model: None,
            cli_mode: None,
            draft: String::new(),
            created_at: now(),
            folders: project.folders.clone(),
            ssh_host: project.ssh_host.clone(),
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
        let id = Uuid::new_v4().to_string();
        self.messages.push(Message {
            id: id.clone(),
            chat_id: chat_id.into(),
            role: role.into(),
            text: text.into(),
            status: status.into(),
            created_at: now(),
        });
        Ok(id)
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
        let mut ids = HashSet::new();
        for group in &self.groups {
            valid_name(&group.name)?;
            ensure!(
                !group.id.is_empty() && ids.insert(&group.id),
                "Повторяющийся идентификатор группы"
            );
        }
        for project in &self.projects {
            valid_name(&project.name)?;
            self.check_group(project.group_id.as_deref())?;
            ensure!(
                !project.id.is_empty() && ids.insert(&project.id),
                "Повторяющийся идентификатор проекта"
            );
            ensure!(!project.folders.is_empty(), "Проект без папок");
            if let Some(host) = &project.ssh_host {
                crate::acp::ssh_arguments(host, &project.folders[0], &project.folders)?;
            }
        }
        for chat in &self.chats {
            valid_name(&chat.title)?;
            ensure!(
                !chat.id.is_empty() && ids.insert(&chat.id),
                "Повторяющийся идентификатор чата"
            );
            ensure!(
                self.projects.iter().any(|p| p.id == chat.project_id),
                "Чат ссылается на отсутствующий проект"
            );
            ensure!(!chat.folders.is_empty(), "Чат без рабочего окружения");
            if let Some(host) = &chat.ssh_host {
                crate::acp::ssh_arguments(host, &chat.folders[0], &chat.folders)?;
            }
        }
        for message in &self.messages {
            ensure!(
                !message.id.is_empty() && ids.insert(&message.id),
                "Повторяющийся идентификатор сообщения"
            );
            ensure!(
                self.chats.iter().any(|c| c.id == message.chat_id),
                "Сообщение ссылается на отсутствующий чат"
            );
        }
        if let Some(selected) = &self.selected_chat {
            ensure!(
                self.chats.iter().any(|c| &c.id == selected),
                "Выбранный чат отсутствует"
            );
        }
        Ok(())
    }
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

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}
