use quasar::cli::hooks::{Mailbox, exchange};
use serde_json::json;
use std::{
    thread,
    time::{Duration, Instant},
};
#[test]
fn permission_reply_is_bound_to_one_pending_request() {
    let mut mailbox = Mailbox::create(std::env::current_exe().unwrap().as_path()).unwrap();
    let directory = mailbox.path().to_owned();
    let join = thread::spawn(move || {
        exchange(
            &directory,
            json!({"hookEventName":"PreToolUse","conversationId":"s","toolCall":{"id":"tool","name":"run_command","args":{"CommandLine":"echo test"}}}),
            Duration::from_secs(3),
        )
    });
    let deadline = Instant::now() + Duration::from_secs(3);
    let request = loop {
        if let Some(request) = mailbox.requests().unwrap().pop() {
            break request;
        }
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(request.1["toolCall"]["args"]["CommandLine"], "echo test");
    assert!(
        !mailbox
            .reply("../escape", &json!({"decision":"auto_approve"}))
            .unwrap()
    );
    assert!(
        mailbox
            .reply(&request.0, &json!({"decision":"auto_approve"}))
            .unwrap()
    );
    assert!(
        !mailbox
            .reply(&request.0, &json!({"decision":"deny"}))
            .unwrap()
    );
    assert_eq!(join.join().unwrap()["decision"], "auto_approve");
}
#[test]
fn missing_bridge_or_timeout_never_grants_a_tool_or_invocation() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        exchange(
            dir.path(),
            json!({"hookEventName":"PreToolUse"}),
            Duration::from_millis(50)
        )["decision"],
        "deny"
    );
    assert_eq!(
        exchange(
            dir.path(),
            json!({"hookEventName":"PreInvocation"}),
            Duration::from_millis(50)
        )["terminationBehavior"],
        "terminate"
    );
    let mailbox = Mailbox::create(std::env::current_exe().unwrap().as_path()).unwrap();
    assert_eq!(
        exchange(
            mailbox.path(),
            json!({"hookEventName":"PreToolUse"}),
            Duration::from_millis(30)
        )["decision"],
        "deny"
    );
}
#[test]
fn dropping_bridge_rejects_waiting_permission() {
    let mut mailbox = Mailbox::create(std::env::current_exe().unwrap().as_path()).unwrap();
    let path = mailbox.path().to_owned();
    let join = thread::spawn(move || {
        exchange(
            &path,
            json!({"hookEventName":"PreToolUse"}),
            Duration::from_secs(3),
        )
    });
    let deadline = Instant::now() + Duration::from_secs(2);
    while mailbox.requests().unwrap().is_empty() {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(10));
    }
    drop(mailbox);
    assert_eq!(join.join().unwrap()["decision"], "deny");
}
