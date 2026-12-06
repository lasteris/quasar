use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
pub enum Update {
    Text(String),
    Thinking(String),
    Title(String),
    Tool {
        id: String,
        title: Option<String>,
        status: Option<String>,
        content: Option<Value>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigOption {
    pub value: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigControl {
    pub id: String,
    pub name: String,
    pub category: String,
    pub current_value: String,
    pub selected_slug: Option<String>,
    pub options: Vec<ConfigOption>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionOption {
    pub id: String,
    pub name: String,
    pub is_primary: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PermissionRequest {
    pub id: String,
    pub title: String,
    pub raw_input: Value,
    pub options: Vec<PermissionOption>,
}

#[derive(Debug)]
pub enum AgentEvent {
    Executable(String),
    Ready {
        session_id: String,
        config: Vec<ConfigControl>,
    },
    Update(Update),
    Permission(PermissionRequest),
    Config(Vec<ConfigControl>),
    ConfigError(String),
    Suggestion(String),
    Completed(String),
    Error(String),
    Closed,
}
