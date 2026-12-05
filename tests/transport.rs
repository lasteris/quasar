use quasar::acp::{AgentEvent, AgentHandle, LaunchConfig, Update};
use std::{path::PathBuf, time::Duration};

fn agent(folder: &std::path::Path, resume: bool) -> AgentHandle {
    AgentHandle::spawn(LaunchConfig {
        executable: std::env::var_os("QUASAR_TEST_PYTHON")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("python")),
        arguments: vec![
            "-u".into(),
            format!("{}/tests/fake_agent.py", env!("CARGO_MANIFEST_DIR")),
        ],
        cwd: folder.into(),
        folders: vec![folder.into()],
        ssh_host: None,
        session_id: resume.then(|| "fixture-session".into()),
    })
}
fn event(agent: &AgentHandle) -> AgentEvent {
    agent
        .events
        .recv_timeout(Duration::from_secs(15))
        .expect("ACP event timeout")
}
fn ready(agent: &AgentHandle) {
    match event(agent) {
        AgentEvent::Ready { session_id, .. } => assert_eq!(session_id, "fixture-session"),
        other => panic!("Expected ready, got {other:?}"),
    }
}
fn answer(agent: &AgentHandle) -> (String, String) {
    let mut text = String::new();
    loop {
        match event(agent) {
            AgentEvent::Update(Update::Text(delta)) => text.push_str(&delta),
            AgentEvent::Completed(reason) => return (text, reason),
            other => panic!("Unexpected event {other:?}"),
        }
    }
}
#[test]
fn process_streams_resumes_without_replay_and_reports_disconnect() {
    let folder = tempfile::tempdir().unwrap();
    let first = agent(folder.path(), false);
    ready(&first);
    first.prompt("hello".into()).unwrap();
    assert_eq!(answer(&first), ("Привет 🪐".into(), "end_turn".into()));
    drop(first);
    let resumed = agent(folder.path(), true);
    ready(&resumed);
    resumed.prompt("again".into()).unwrap();
    assert_eq!(answer(&resumed), ("Привет 🪐".into(), "end_turn".into()));
    resumed.prompt("disconnect".into()).unwrap();
    assert!(matches!(event(&resumed), AgentEvent::Error(_)));
    assert!(matches!(event(&resumed), AgentEvent::Closed));
}
#[test]
fn process_waits_for_permission_and_cancels_active_turn() {
    let folder = tempfile::tempdir().unwrap();
    let handle = agent(folder.path(), false);
    ready(&handle);
    handle.prompt("permission".into()).unwrap();
    let AgentEvent::Permission(request) = event(&handle) else {
        panic!("Expected permission")
    };
    assert!(
        handle
            .events
            .recv_timeout(Duration::from_millis(100))
            .is_err()
    );
    handle.answer_permission(request.id, Some("once".into()));
    assert_eq!(answer(&handle), ("allowed".into(), "end_turn".into()));
    handle.prompt("wait".into()).unwrap();
    assert!(matches!(event(&handle),AgentEvent::Update(Update::Text(text)) if text == "partial"));
    handle.cancel();
    assert!(matches!(event(&handle),AgentEvent::Completed(reason) if reason == "cancelled"));
}

#[test]
fn rejected_configuration_does_not_discard_queued_prompt() {
    let folder = tempfile::tempdir().unwrap();
    let handle = agent(folder.path(), false);
    ready(&handle);
    handle.configure("model".into(), "invalid".into());
    handle.prompt("hello".into()).unwrap();
    assert!(matches!(event(&handle), AgentEvent::ConfigError(_)));
    assert_eq!(answer(&handle), ("Привет 🪐".into(), "end_turn".into()));
}
