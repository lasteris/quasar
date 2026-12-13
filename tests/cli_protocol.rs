use quasar::cli::{
    AgentEvent, Update,
    protocol::{Catalog, Decoder},
    ssh_arguments,
};
use serde_json::json;

#[test]
fn catalog_groups_real_cli_model_levels_without_losing_slugs() {
    let catalog = Catalog::parse("Fetching available models...\ngemini-4-neon-high\tGemini 4 Neon (High)\ngemini-4-neon-low\tGemini 4 Neon (Low)\nclaude-opus-5-5-high\tClaude Opus 5.5 (High)\n").unwrap();
    let mut selected = None;
    catalog
        .configure(&mut selected, "model", "claude-opus-5-5")
        .unwrap();
    assert_eq!(selected.as_deref(), Some("claude-opus-5-5-high"));
    assert!(
        catalog
            .configure(&mut selected, "thought_level", "max")
            .is_err()
    );
    assert_eq!(selected.as_deref(), Some("claude-opus-5-5-high"));
    catalog
        .configure(&mut selected, "model", "gemini-4-neon")
        .unwrap();
    catalog
        .configure(&mut selected, "thought_level", "low")
        .unwrap();
    assert_eq!(selected.as_deref(), Some("gemini-4-neon-low"));
    let cfg = catalog.config(selected.as_deref(), "review");
    assert_eq!(cfg[0].current_value, "gemini-4-neon");
    assert_eq!(cfg[1].current_value, "low");
}

#[test]
fn ssh_arguments_quotes_remote_paths_and_rejects_option_injection() {
    assert!(ssh_arguments("-oProxyCommand=evil", "/srv/app").is_err());
    assert!(ssh_arguments("host with spaces", "/srv/app").is_err());
    assert!(ssh_arguments("devbox", "relative/path").is_err());
    let args = ssh_arguments("devbox", "/srv/my 'app'").unwrap();
    assert!(args.iter().any(|a| a == "BatchMode=yes"));
    assert!(args.iter().any(|a| a == "StrictHostKeyChecking=yes"));
    assert!(args.iter().any(|a| a == "devbox"));
}
#[test]
fn stream_keeps_unicode_and_does_not_duplicate_final_response() {
    let mut decoder = Decoder::new(Some("session-a".into()));
    assert!(
        decoder
            .decode(&json!({"event":"init","conversation_id":"session-a"}))
            .unwrap()
            .is_empty()
    );
    let events=decoder.decode(&json!({"event":"step_update","step_update":{"conversation_id":"session-a","step_type":"agent_response","text_delta":"Привет 🌟"}})).unwrap();
    assert!(matches!(&events[..], [AgentEvent::Update(Update::Text(t))] if t=="Привет 🌟"));
    let events=decoder.decode(&json!({"event":"result","result":{"conversation_id":"session-a","status":"SUCCESS","response":"Привет 🌟"}})).unwrap();
    assert!(matches!(&events[..], [AgentEvent::Completed(_)]));
}
#[test]
fn foreign_session_and_failed_result_cannot_look_successful() {
    let mut decoder = Decoder::new(Some("expected".into()));
    assert!(
        decoder
            .decode(&json!({"event":"init","conversation_id":"different"}))
            .is_err()
    );
    let mut decoder = Decoder::new(None);
    let events=decoder.decode(&json!({"event":"result","result":{"conversation_id":"new","status":"ERROR","response":"partial","error":"provider unavailable"}})).unwrap();
    assert!(
        events
            .iter()
            .any(|e| matches!(e,AgentEvent::Error(s) if s.contains("provider unavailable")))
    );
    assert!(!events.iter().any(|e| matches!(e, AgentEvent::Completed(_))));
}
#[test]
fn tools_and_subagents_do_not_leak_into_assistant_text() {
    let mut decoder = Decoder::new(Some("root".into()));
    let events=decoder.decode(&json!({"event":"step_update","step_update":{"conversation_id":"root","step_index":4,"state":"DONE","step_type":"tool","tool_name":"run_command","tool_info":{"name":"run_command","parameters":{"CommandLine":"echo test"},"output":"test"}}})).unwrap();
    assert!(
        matches!(&events[..], [AgentEvent::Update(Update::Tool{status:Some(status),..})] if status=="complete")
    );
    assert!(decoder.decode(&json!({"event":"step_update","step_update":{"conversation_id":"child","step_type":"agent_response","text_delta":"child secret"}})).unwrap().is_empty());
}

#[test]
fn decodes_thinking_and_subagent_steps() {
    let mut decoder = Decoder::new(Some("root".into()));
    let events = decoder
        .decode(&json!({
            "event": "step_update",
            "step_update": {
                "conversation_id": "root",
                "step_type": "thinking",
                "text_delta": "Inspecting layout..."
            }
        }))
        .unwrap();
    assert!(matches!(
        &events[..],
        [AgentEvent::Update(Update::Thinking(t))] if t == "Inspecting layout..."
    ));

    let sub_events = decoder
        .decode(&json!({
            "event": "step_update",
            "step_update": {
                "conversation_id": "root",
                "step_index": 7,
                "state": "RUNNING",
                "step_type": "subagent",
                "subagent_info": {"role": "Codebase Researcher"}
            }
        }))
        .unwrap();
    assert!(matches!(
        &sub_events[..],
        [AgentEvent::Update(Update::Tool { title: Some(t), status: Some(s), .. })]
        if t == "subagent: Codebase Researcher" && s == "in_progress"
    ));
}

#[test]
fn catalog_appends_kimi_models_without_duplicates() {
    use quasar::cli::protocol::{Catalog, is_kimi_model};

    let mut catalog = Catalog::parse("gemini-3-flash\tGemini 3 Flash\n").unwrap();
    catalog.append_kimi();
    catalog.append_kimi();
    assert!(catalog.0.iter().any(|m| m.slug == "kimi-k3.1-pro"));
    assert!(
        catalog
            .0
            .iter()
            .any(|m| m.slug == "kimi-k3.1-pro-highspeed")
    );
    assert!(catalog.0.iter().any(|m| m.slug == "kimi-k3"));
    assert_eq!(
        catalog
            .0
            .iter()
            .filter(|m| m.slug == "kimi-k3.1-pro")
            .count(),
        1
    );
    assert!(is_kimi_model("kimi-k3.1-pro"));
    assert!(is_kimi_model("moonshot-v1-8k"));
    assert!(!is_kimi_model("deepseek-chat"));
}

#[test]
fn catalog_appends_glm_models_without_duplicates() {
    use quasar::cli::protocol::{Catalog, is_glm_model};

    let mut catalog = Catalog::parse("gemini-3-flash\tGemini 3 Flash\n").unwrap();
    catalog.append_glm();
    catalog.append_glm();
    assert!(catalog.0.iter().any(|m| m.slug == "glm-5.4"));
    assert!(catalog.0.iter().any(|m| m.slug == "glm-5.3-flash"));
    assert!(catalog.0.iter().any(|m| m.slug == "glm-5.2"));
    assert!(catalog.0.iter().any(|m| m.slug == "glm-5"));
    assert_eq!(catalog.0.iter().filter(|m| m.slug == "glm-5.4").count(), 1);
    assert!(is_glm_model("glm-5.4"));
    assert!(!is_glm_model("kimi-k3.1-pro"));
}

#[test]
fn catalog_appends_openai_models_without_duplicates() {
    use quasar::cli::protocol::{Catalog, is_openai_model};

    let mut catalog = Catalog::parse("gemini-3-flash\tGemini 3 Flash\n").unwrap();
    catalog.append_openai();
    catalog.append_openai();
    assert!(catalog.0.iter().any(|m| m.slug == "gpt-6-astra"));
    assert!(catalog.0.iter().any(|m| m.slug == "gpt-6-sol"));
    assert!(catalog.0.iter().any(|m| m.slug == "gpt-5.4"));
    assert_eq!(
        catalog.0.iter().filter(|m| m.slug == "gpt-6-astra").count(),
        1
    );
    assert!(is_openai_model("gpt-6-astra"));
    assert!(is_openai_model("gpt-5.4-mini"));
    assert!(!is_openai_model("glm-5.4"));
}

#[test]
fn catalog_appends_deepseek_models_without_duplicates() {
    use quasar::cli::protocol::{Catalog, is_deepseek_model};

    let mut catalog = Catalog::parse("gemini-3-flash\tGemini 3 Flash\n").unwrap();
    catalog.append_deepseek();
    catalog.append_deepseek();
    assert!(catalog.0.iter().any(|m| m.slug == "deepseek-v4-pro"));
    assert!(catalog.0.iter().any(|m| m.slug == "deepseek-flash"));
    assert_eq!(
        catalog
            .0
            .iter()
            .filter(|m| m.slug == "deepseek-v4-pro")
            .count(),
        1
    );
    assert!(is_deepseek_model("deepseek-v4-pro"));
    assert!(is_deepseek_model("deepseek-flash"));
    assert!(!is_deepseek_model("gpt-6-astra"));
}
