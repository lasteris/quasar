use quasar::acp::{AgentEvent, AgentHandle, LaunchConfig, Update};
use std::{path::PathBuf, time::Duration};

fn agent(folder: &std::path::Path, resume: bool) -> AgentHandle {
    agent_with_session(folder, resume.then_some("fixture-session"))
}
fn agent_with_session(folder: &std::path::Path, session: Option<&str>) -> AgentHandle {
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
        session_id: session.map(str::to_owned),
    })
}
fn event(agent: &AgentHandle) -> AgentEvent {
    loop {
        let event = agent
            .events
            .recv_timeout(Duration::from_secs(15))
            .expect("ACP event timeout");
        if !matches!(event, AgentEvent::Executable(_)) {
            return event;
        }
    }
}
fn ready(agent: &AgentHandle) {
    match event(agent) {
        AgentEvent::Ready { session_id, .. } => {
            assert_eq!(session_id, "fixture-session");
            agent.session_persisted(session_id);
        }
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

#[test]
fn first_prompt_waits_until_session_identity_is_durable() {
    let folder = tempfile::tempdir().unwrap();
    let handle = agent(folder.path(), false);
    handle.prompt("hello".into()).unwrap();
    let AgentEvent::Ready { session_id, .. } = event(&handle) else {
        panic!("expected Ready")
    };
    assert!(
        handle
            .events
            .recv_timeout(Duration::from_millis(250))
            .is_err(),
        "agent executed a prompt before its session ID was saved"
    );
    handle.session_persisted("wrong-session".into());
    assert!(
        handle
            .events
            .recv_timeout(Duration::from_millis(100))
            .is_err()
    );
    handle.session_persisted(session_id);
    assert_eq!(answer(&handle).0, "Привет 🪐");
}

#[test]
fn failed_turn_replies_cancelled_to_outstanding_permission() {
    let folder = tempfile::tempdir().unwrap();
    let handle = agent(folder.path(), false);
    ready(&handle);
    handle.prompt("permission-error".into()).unwrap();
    assert!(matches!(event(&handle), AgentEvent::Permission(_)));
    assert!(matches!(event(&handle), AgentEvent::Error(_)));
    handle.prompt("check-permission-error".into()).unwrap();
    assert_eq!(answer(&handle).0, "cancelled");
}

#[test]
fn resuming_rejects_a_different_session_identity() {
    let folder = tempfile::tempdir().unwrap();
    let handle = agent_with_session(folder.path(), Some("different-load-fixture"));
    assert!(
        matches!(event(&handle), AgentEvent::Error(_)),
        "session/load must not switch identities"
    );
}

#[test]
fn shutdown_retains_the_final_text_and_completion_for_draining() {
    let folder = tempfile::tempdir().unwrap();
    let mut handle = agent(folder.path(), false);
    ready(&handle);
    handle.prompt("wait-close".into()).unwrap();
    assert!(matches!(
        event(&handle),
        AgentEvent::Update(Update::Text(_))
    ));
    handle.shutdown();
    assert_eq!(answer(&handle), (" final tail".into(), "cancelled".into()));
    assert!(matches!(event(&handle), AgentEvent::Closed));
}

#[test]
fn model_can_be_selected_before_the_first_prompt() {
    let folder = tempfile::tempdir().unwrap();
    let handle = agent(folder.path(), false);
    let AgentEvent::Ready { session_id, config } = event(&handle) else {
        panic!("expected model options on connect")
    };
    assert!(
        config.iter().any(|o| o["id"] == "model"),
        "models must be available before prompting"
    );
    handle.session_persisted(session_id);
    handle.configure("model".into(), "model-b".into());
    let AgentEvent::Config(config) = event(&handle) else {
        panic!("expected selected model confirmation")
    };
    assert_eq!(
        config.iter().find(|o| o["id"] == "model").unwrap()["currentValue"],
        "model-b"
    );
    handle.prompt("show-config".into()).unwrap();
    assert_eq!(answer(&handle).0, "model-b");
}

#[test]
fn reports_the_executable_used_for_the_local_process() {
    let folder = tempfile::tempdir().unwrap();
    let handle = agent(folder.path(), false);
    let AgentEvent::Executable(path) = handle.events.recv_timeout(Duration::from_secs(15)).unwrap()
    else {
        panic!("expected executable path")
    };
    assert!(std::path::Path::new(&path).is_absolute());
    assert!(std::path::Path::new(&path).is_file());
    ready(&handle);
}
