use quasar::acp::{AgentEvent, Update};
use quasar::cli::{AgentHandle, LaunchConfig};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
fn start(folder: &std::path::Path, session: Option<&str>) -> AgentHandle {
    AgentHandle::spawn(LaunchConfig {
        executable: PathBuf::from(std::env::var("QUASAR_TEST_PYTHON").unwrap_or("python".into())),
        arguments: vec![format!("{}/tests/fake_cli.py", env!("CARGO_MANIFEST_DIR"))],
        cwd: folder.into(),
        folders: vec![folder.into()],
        session_id: session.map(str::to_owned),
        ssh_host: None,
        model: None,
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
