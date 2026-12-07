use crate::cli::types::{AgentEvent, ConfigControl, ConfigOption, Update};
use anyhow::{Result, bail, ensure};
use serde_json::Value;

#[derive(Debug, Clone)]
pub struct Model {
    pub slug: String,
    pub family: String,
    pub label: String,
    pub effort: String,
}
#[derive(Debug, Clone)]
pub struct Catalog(pub Vec<Model>);

pub fn is_deepseek_model(slug: &str) -> bool {
    slug.starts_with("deepseek-")
}

pub fn is_kimi_model(slug: &str) -> bool {
    slug.starts_with("kimi-") || slug.starts_with("moonshot-")
}

pub fn is_glm_model(slug: &str) -> bool {
    slug.starts_with("glm-")
}

pub fn is_openai_model(slug: &str) -> bool {
    slug.starts_with("gpt-6")
        || slug.starts_with("gpt-5")
        || slug.starts_with("gpt-4")
        || slug.starts_with("o3")
        || slug.starts_with("o4-")
}

impl Catalog {
    pub fn deepseek_models() -> Vec<Model> {
        vec![
            Model {
                slug: "deepseek-chat".into(),
                family: "deepseek-chat".into(),
                label: "DeepSeek V3 (Chat)".into(),
                effort: "default".into(),
            },
            Model {
                slug: "deepseek-reasoner".into(),
                family: "deepseek-reasoner".into(),
                label: "DeepSeek R1 (Reasoner)".into(),
                effort: "default".into(),
            },
        ]
    }

    pub fn kimi_models() -> Vec<Model> {
        vec![
            Model {
                slug: "kimi-k3.1-pro".into(),
                family: "kimi-k3.1-pro".into(),
                label: "Kimi K3.1 Pro".into(),
                effort: "default".into(),
            },
            Model {
                slug: "kimi-k3.1-pro-highspeed".into(),
                family: "kimi-k3.1-pro-highspeed".into(),
                label: "Kimi K3.1 Pro Highspeed".into(),
                effort: "default".into(),
            },
            Model {
                slug: "kimi-k3".into(),
                family: "kimi-k3".into(),
                label: "Kimi K3".into(),
                effort: "default".into(),
            },
        ]
    }

    pub fn glm_models() -> Vec<Model> {
        vec![
            Model {
                slug: "glm-5.4".into(),
                family: "glm-5.4".into(),
                label: "GLM-5.4".into(),
                effort: "default".into(),
            },
            Model {
                slug: "glm-5.3-flash".into(),
                family: "glm-5.3-flash".into(),
                label: "GLM-5.3 Flash".into(),
                effort: "default".into(),
            },
            Model {
                slug: "glm-5.2".into(),
                family: "glm-5.2".into(),
                label: "GLM-5.2".into(),
                effort: "default".into(),
            },
            Model {
                slug: "glm-5".into(),
                family: "glm-5".into(),
                label: "GLM-5".into(),
                effort: "default".into(),
            },
        ]
    }

    pub fn openai_models() -> Vec<Model> {
        vec![
            Model {
                slug: "gpt-6-astra".into(),
                family: "gpt-6-astra".into(),
                label: "GPT-6 Astra".into(),
                effort: "default".into(),
            },
            Model {
                slug: "gpt-6-sol".into(),
                family: "gpt-6-sol".into(),
                label: "GPT-6 Sol".into(),
                effort: "default".into(),
            },
            Model {
                slug: "gpt-6-luna".into(),
                family: "gpt-6-luna".into(),
                label: "GPT-6 Luna".into(),
                effort: "default".into(),
            },
            Model {
                slug: "gpt-5.4".into(),
                family: "gpt-5.4".into(),
                label: "GPT-5.4".into(),
                effort: "default".into(),
            },
            Model {
                slug: "gpt-5.4-mini".into(),
                family: "gpt-5.4-mini".into(),
                label: "GPT-5.4 Mini".into(),
                effort: "default".into(),
            },
        ]
    }

    fn append_models(&mut self, models: Vec<Model>) {
        for model in models {
            if !self.0.iter().any(|m| m.slug == model.slug) {
                self.0.push(model);
            }
        }
    }

    pub fn append_deepseek(&mut self) {
        self.append_models(Self::deepseek_models());
    }

    pub fn append_kimi(&mut self) {
        self.append_models(Self::kimi_models());
    }

    pub fn append_glm(&mut self) {
        self.append_models(Self::glm_models());
    }

    pub fn append_openai(&mut self) {
        self.append_models(Self::openai_models());
    }
    pub fn parse(text: &str) -> Result<Self> {
        let mut models = Vec::new();
        for line in text.lines() {
            let Some((slug, label)) = line.trim().split_once('\t') else {
                continue;
            };
            if slug.is_empty()
                || !slug
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"-_.:".contains(&c))
            {
                continue;
            }
            let (family, effort) = slug
                .rsplit_once('-')
                .filter(|(_, suffix)| ["low", "medium", "high", "xhigh", "max"].contains(suffix))
                .unwrap_or((slug, "default"));
            let label = if effort == "default" {
                label
            } else {
                label
                    .rsplit_once(" (")
                    .map(|(name, _)| name)
                    .unwrap_or(label)
            };
            if !models.iter().any(|m: &Model| m.slug == slug) {
                models.push(Model {
                    slug: slug.into(),
                    family: family.into(),
                    label: label.trim().into(),
                    effort: effort.into(),
                });
            }
        }
        ensure!(!models.is_empty(), "agy не вернул список моделей");
        Ok(Self(models))
    }
    pub fn configure(&self, selected: &mut Option<String>, id: &str, value: &str) -> Result<()> {
        if id == "model" && value == "default" {
            *selected = None;
            return Ok(());
        }
        let current = selected
            .as_deref()
            .and_then(|s| self.0.iter().find(|m| m.slug == s));
        let found = match id {
            "model" => self
                .0
                .iter()
                .find(|m| m.family == value && current.is_some_and(|c| c.effort == m.effort))
                .or_else(|| self.0.iter().find(|m| m.family == value)),
            "thought_level" => self
                .0
                .iter()
                .find(|m| current.is_some_and(|c| c.family == m.family) && m.effort == value),
            _ => None,
        };
        let found =
            found.ok_or_else(|| anyhow::anyhow!("Модель или уровень недоступны: {value}"))?;
        *selected = Some(found.slug.clone());
        Ok(())
    }
    pub fn config(&self, selected: Option<&str>, mode: &str) -> Vec<ConfigControl> {
        let current = selected.and_then(|s| self.0.iter().find(|m| m.slug == s));
        let mut families = vec![ConfigOption {
            value: "default".into(),
            name: "Auto".into(),
        }];
        for model in &self.0 {
            if !families.iter().any(|v| v.value == model.family) {
                families.push(ConfigOption {
                    value: model.family.clone(),
                    name: model.label.clone(),
                });
            }
        }
        if current.is_none()
            && let Some(saved) = selected
        {
            families.push(ConfigOption {
                value: saved.into(),
                name: format!("Недоступна: {saved}"),
            });
        }
        let mut config = vec![ConfigControl {
            id: "model".into(),
            name: "Модель".into(),
            category: "model".into(),
            current_value: current
                .map(|m| m.family.as_str())
                .or(selected)
                .unwrap_or("default")
                .into(),
            selected_slug: selected.map(str::to_owned),
            options: families,
        }];
        if let Some(current) = current {
            let options: Vec<_> = self
                .0
                .iter()
                .filter(|m| m.family == current.family)
                .map(|m| ConfigOption {
                    value: m.effort.clone(),
                    name: m.effort.clone(),
                })
                .collect();
            if options.len() > 1 {
                config.push(ConfigControl {
                    id: "thought_level".into(),
                    name: "Глубина".into(),
                    category: "thought_level".into(),
                    current_value: current.effort.clone(),
                    selected_slug: None,
                    options,
                });
            }
        }
        config.push(ConfigControl {
            id: "mode".into(),
            name: "Подтверждения".into(),
            category: "mode".into(),
            current_value: mode.into(),
            selected_slug: None,
            options: vec![
                ConfigOption {
                    value: "review".into(),
                    name: "Подтверждать действия".into(),
                },
                ConfigOption {
                    value: "policy".into(),
                    name: "По правилам agy".into(),
                },
            ],
        });
        config
    }
}

pub struct Decoder {
    pub session: Option<String>,
    text: String,
    pub finished: bool,
}
impl Decoder {
    pub fn new(session: Option<String>) -> Self {
        Self {
            session,
            text: String::new(),
            finished: false,
        }
    }
    pub fn accept_session(&mut self, session: &str) -> Result<()> {
        ensure!(!session.is_empty(), "agy вернул пустой идентификатор чата");
        if let Some(expected) = &self.session {
            ensure!(
                expected == session,
                "agy открыл другой чат: ожидался {expected}, получен {session}"
            )
        } else {
            self.session = Some(session.into())
        }
        Ok(())
    }
    pub fn decode(&mut self, value: &Value) -> Result<Vec<AgentEvent>> {
        let mut events = Vec::new();
        match value["event"].as_str().unwrap_or("") {
            "init" => {
                self.accept_session(value["conversation_id"].as_str().unwrap_or(""))?;
            }
            "step_update" => {
                let step = &value["step_update"];
                if step["conversation_id"].as_str() != self.session.as_deref() {
                    return Ok(events);
                }
                match step["step_type"].as_str().unwrap_or("") {
                    "agent_response" => {
                        if let Some(thinking) = step["thinking_delta"]
                            .as_str()
                            .or_else(|| step["thought_delta"].as_str())
                            .filter(|s| !s.is_empty())
                        {
                            events.push(AgentEvent::Update(Update::Thinking(thinking.into())));
                        }
                        if let Some(text) = step["text_delta"].as_str() {
                            self.text.push_str(text);
                            events.push(AgentEvent::Update(Update::Text(text.into())));
                        }
                    }
                    "thinking" | "thought" | "reasoning" | "planner_thought" => {
                        if let Some(thinking) = step["text_delta"]
                            .as_str()
                            .or_else(|| step["thinking_delta"].as_str())
                            .or_else(|| step["thought_delta"].as_str())
                            .or_else(|| step["text"].as_str())
                            .or_else(|| step["thought"].as_str())
                            .filter(|s| !s.is_empty())
                        {
                            events.push(AgentEvent::Update(Update::Thinking(thinking.into())));
                        }
                    }
                    "tool" => events.push(AgentEvent::Update(Update::Tool {
                        id: format!("step-{}", step["step_index"]),
                        title: Some(
                            step["tool_name"]
                                .as_str()
                                .unwrap_or("Действие агента")
                                .into(),
                        ),
                        status: Some(
                            if !step["tool_info"]["error"].is_null() {
                                "failed"
                            } else if step["state"] == "DONE" {
                                "complete"
                            } else {
                                "in_progress"
                            }
                            .into(),
                        ),
                        content: step
                            .get("tool_info")
                            .or_else(|| step.get("subagent_info"))
                            .cloned(),
                    })),
                    "subagent" => {
                        let sub = step.get("subagent_info").or_else(|| step.get("tool_info"));
                        let role = sub
                            .and_then(|v| {
                                v.get("role")
                                    .or_else(|| v.get("name"))
                                    .or_else(|| v.get("type_name"))
                            })
                            .and_then(Value::as_str)
                            .or_else(|| step["tool_name"].as_str())
                            .unwrap_or("Subagent");
                        events.push(AgentEvent::Update(Update::Tool {
                            id: format!("subagent-{}", step["step_index"]),
                            title: Some(format!("subagent: {role}")),
                            status: Some(
                                if sub.is_some_and(|v| !v["error"].is_null()) {
                                    "failed"
                                } else if step["state"] == "DONE" {
                                    "complete"
                                } else {
                                    "in_progress"
                                }
                                .into(),
                            ),
                            content: sub.cloned(),
                        }));
                    }
                    "prompt_suggestion" | "suggestion" => {
                        if let Some(suggestion) = step["suggestion"]
                            .as_str()
                            .or_else(|| step["text"].as_str())
                            .or_else(|| step["prompt"].as_str())
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                        {
                            events.push(AgentEvent::Suggestion(suggestion.into()));
                        }
                    }
                    _ => {}
                }
            }
            "result" => {
                let result = &value["result"];
                if let Some(id) = result["conversation_id"].as_str().filter(|s| !s.is_empty()) {
                    self.accept_session(id)?;
                }
                if self.finished {
                    bail!("agy прислал повторное завершение хода")
                }
                self.finished = true;
                let response = result["response"].as_str().unwrap_or("");
                if let Some(tail) = response.strip_prefix(&self.text).filter(|s| !s.is_empty()) {
                    events.push(AgentEvent::Update(Update::Text(tail.into())));
                }
                if let Some(suggestion) = result["prompt_suggestion"]
                    .as_str()
                    .or_else(|| result["suggestion"].as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    events.push(AgentEvent::Suggestion(suggestion.into()));
                }
                match result["status"].as_str().unwrap_or("") {
                    "SUCCESS" if result["finished_reason"].is_null() => {
                        events.push(AgentEvent::Completed("end_turn".into()))
                    }
                    "CANCELED" | "INTERRUPTED" => {
                        events.push(AgentEvent::Completed("cancelled".into()))
                    }
                    _ => events.push(AgentEvent::Error(
                        result["error"]
                            .as_str()
                            .filter(|s| !s.is_empty())
                            .unwrap_or("agy не завершил ход успешно")
                            .into(),
                    )),
                }
            }
            "prompt_suggestion" | "suggestion" => {
                if let Some(suggestion) = value["suggestion"]
                    .as_str()
                    .or_else(|| value["text"].as_str())
                    .or_else(|| value["prompt"].as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    events.push(AgentEvent::Suggestion(suggestion.into()));
                }
            }
            _ => {}
        }
        Ok(events)
    }
}
