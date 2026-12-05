use quasar::acp::{AgentEvent, Update};
use quasar::cli::{AgentHandle, LaunchConfig};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
fn start(folder: &std::path::Path, session: Option<&str>) -> AgentHandle {
    launch(folder, session, None)
}
fn launch(folder: &std::path::Path, session: Option<&str>, model: Option<&str>) -> AgentHandle {
    AgentHandle::spawn(LaunchConfig {
        executable: PathBuf::from(std::env::var("QUASAR_TEST_PYTHON").unwrap_or("python".into())),
        arguments: vec![format!("{}/tests/fake_cli.py", env!("CARGO_MANIFEST_DIR"))],
        cwd: folder.into(),
        folders: vec![folder.into()],
        session_id: session.map(str::to_owned),
        ssh_host: None,
        model: model.map(str::to_owned),
        mode: "review".into(),
        hook_executable: PathBuf::from(env!("CARGO_BIN_EXE_quasar-hook")),
    })
}
fn next(handle: &AgentHandle) -> AgentEvent {
    handle
        .events
        .recv_timeout(Duration::from_secs(8))
        .expect("agent event")
}
fn catalog(handle: &AgentHandle) {
    loop {
        if matches!(next(handle), AgentEvent::Config(_)) {
            break;
        }
    }
}
#[test]
fn first_turn_waits_for_durable_id_and_applies_model_before_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let mut handle = start(dir.path(), None);
    catalog(&handle);
    handle.configure("model".into(), "claude-test".into());
    assert!(matches!(next(&handle), AgentEvent::Config(_)));
    handle.prompt("hello".into()).unwrap();
    loop {
        if let AgentEvent::Ready { session_id, .. } = next(&handle) {
            assert_eq!(session_id, "cli-session");
            break;
        }
    }
    assert!(
        handle
            .events
            .recv_timeout(Duration::from_millis(150))
            .is_err()
    );
    handle.session_persisted("cli-session".into());
    let mut text = String::new();
    loop {
        match next(&handle) {
            AgentEvent::Update(Update::Text(t)) => text.push_str(&t),
            AgentEvent::Completed(_) => break,
            AgentEvent::Error(e) => panic!("{e}"),
            _ => {}
        }
    }
    assert_eq!(text, "Привет claude-test-high cli-session");
    handle.shutdown();
}
#[test]
fn cli_permission_uses_ui_decision_and_rejects_stale_answers() {
    let dir = tempfile::tempdir().unwrap();
    let mut handle = start(dir.path(), Some("resume"));
    catalog(&handle);
    handle.prompt("permission".into()).unwrap();
    let mut text = String::new();
    loop {
        match next(&handle) {
            AgentEvent::Ready { session_id, .. } => handle.session_persisted(session_id),
            AgentEvent::Permission(p) => {
                handle.answer_permission(serde_json::json!("stale"), Some("allow_once".into()));
                handle.answer_permission(p.id, Some("reject_once".into()));
            }
            AgentEvent::Update(Update::Text(t)) => text.push_str(&t),
            AgentEvent::Completed(_) => break,
            AgentEvent::Error(e) => panic!("{e}"),
            _ => {}
        }
    }
    assert_eq!(text, "deny");
    handle.shutdown();
}
#[test]
fn cancellation_retains_partial_text_and_same_session_can_resume() {
    let dir = tempfile::tempdir().unwrap();
    let mut handle = start(dir.path(), Some("resume"));
    catalog(&handle);
    handle.prompt("cancel".into()).unwrap();
    loop {
        match next(&handle) {
            AgentEvent::Ready { session_id, .. } => handle.session_persisted(session_id),
            AgentEvent::Update(Update::Text(t)) => {
                assert_eq!(t, "partial");
                break;
            }
            _ => {}
        }
    }
    let at = Instant::now();
    handle.cancel();
    loop {
        if let AgentEvent::Completed(reason) = next(&handle) {
            assert_eq!(reason, "cancelled");
            break;
        }
    }
    assert!(at.elapsed() < Duration::from_secs(5));
    handle.prompt("again".into()).unwrap();
    let mut text = String::new();
    loop {
        match next(&handle) {
            AgentEvent::Ready { session_id, .. } => handle.session_persisted(session_id),
            AgentEvent::Update(Update::Text(t)) => text.push_str(&t),
            AgentEvent::Completed(_) => break,
            AgentEvent::Error(e) => panic!("{e}"),
            _ => {}
        }
    }
    assert_eq!(text, "Привет default resume");
    handle.shutdown();
}
#[test]
fn mismatched_resume_is_an_error_not_a_new_chat() {
    let dir = tempfile::tempdir().unwrap();
    let mut handle = start(dir.path(), Some("resume"));
    catalog(&handle);
    handle.prompt("mismatch".into()).unwrap();
    loop {
        match next(&handle) {
            AgentEvent::Error(e) => {
                assert!(e.contains("другой чат"));
                break;
            }
            AgentEvent::Ready { .. } | AgentEvent::Update(Update::Text(_)) => {
                panic!("wrong chat accepted")
            }
            _ => {}
        }
    }
    handle.shutdown();
}

#[test]
fn completion_means_the_next_saved_prompt_is_accepted() {
    let dir = tempfile::tempdir().unwrap();
    let mut handle = start(dir.path(), Some("resume"));
    catalog(&handle);
    for prompt in ["slow-exit", "next"] {
        handle.prompt(prompt.into()).unwrap();
        let mut text = String::new();
        loop {
            match next(&handle) {
                AgentEvent::Ready { session_id, .. } => handle.session_persisted(session_id),
                AgentEvent::Update(Update::Text(t)) => text.push_str(&t),
                AgentEvent::Completed(_) => break,
                AgentEvent::Error(e) | AgentEvent::ConfigError(e) => panic!("{e}"),
                _ => {}
            }
        }
        assert_eq!(text, "Привет default resume");
    }
    handle.shutdown();
}
#[test]
fn retired_model_can_be_replaced_without_losing_the_chat() {
    let dir = tempfile::tempdir().unwrap();
    let mut handle = launch(dir.path(), Some("resume"), Some("retired-model"));
    loop {
        match next(&handle) {
            AgentEvent::Config(cfg) => {
                assert_eq!(cfg[0]["currentValue"], "retired-model");
                break;
            }
            AgentEvent::Error(e) => panic!("{e}"),
            _ => {}
        }
    }
    handle.configure("model".into(), "claude-test".into());
    assert!(matches!(next(&handle), AgentEvent::Config(_)));
    handle.prompt("next".into()).unwrap();
    let mut text = String::new();
    loop {
        match next(&handle) {
            AgentEvent::Ready { session_id, .. } => handle.session_persisted(session_id),
            AgentEvent::Update(Update::Text(t)) => text.push_str(&t),
            AgentEvent::Completed(_) => break,
            AgentEvent::Error(e) => panic!("{e}"),
            _ => {}
        }
    }
    assert_eq!(text, "Привет claude-test-high resume");
    handle.shutdown();
}
#[test]
fn missing_or_unmediated_hooks_are_not_reported_as_success() {
    for prompt in ["missing-hook", "unmediated-tool"] {
        let dir = tempfile::tempdir().unwrap();
        let mut handle = start(dir.path(), None);
        catalog(&handle);
        handle.prompt(prompt.into()).unwrap();
        loop {
            match next(&handle) {
                AgentEvent::Ready { session_id, .. } => handle.session_persisted(session_id),
                AgentEvent::Error(e) => {
                    assert!(e.contains("hook"), "{e}");
                    break;
                }
                AgentEvent::Completed(_) => panic!("unmediated turn reported as success"),
                _ => {}
            }
        }
        handle.shutdown();
    }
}
#[test]
fn early_hook_cannot_establish_root_identity_before_init() {
    let dir = tempfile::tempdir().unwrap();
    let mut handle = start(dir.path(), None);
    catalog(&handle);
    handle.prompt("hook-first".into()).unwrap();
    loop {
        match next(&handle) {
            AgentEvent::Ready { session_id, .. } => {
                assert!(dir.path().join("init-emitted").exists());
                assert_eq!(session_id, "cli-session");
                handle.session_persisted(session_id);
            }
            AgentEvent::Completed(_) => break,
            AgentEvent::Error(e) => panic!("{e}"),
            _ => {}
        }
    }
    handle.shutdown();
}
#[test]
fn mismatched_root_hook_is_rejected_even_when_init_is_correct() {
    let dir = tempfile::tempdir().unwrap();
    let mut handle = start(dir.path(), Some("resume"));
    catalog(&handle);
    handle.prompt("wrong-hook".into()).unwrap();
    loop {
        match next(&handle) {
            AgentEvent::Ready { session_id, .. } => handle.session_persisted(session_id),
            AgentEvent::Error(e) => {
                assert!(e.contains("hook"), "{e}");
                break;
            }
            AgentEvent::Completed(_) => panic!("wrong root hook accepted"),
            _ => {}
        }
    }
    handle.shutdown();
}
