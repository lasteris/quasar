use quasar::acp::{Update, decode_update, permission_response};
use serde_json::json;

#[test]
fn streams_unicode_text_only_to_its_own_chat() {
    let update = json!({"method":"session/update","params":{"sessionId":"chat-a","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Привет 🪐"}}}});
    assert_eq!(
        decode_update(&update, "chat-a"),
        Some(Update::Text("Привет 🪐".into()))
    );
    assert_eq!(decode_update(&update, "chat-b"), None);
}

#[test]
fn preserves_partial_tool_updates_without_inventing_a_new_title() {
    let update = json!({"method":"session/update","params":{"sessionId":"a","update":{"sessionUpdate":"tool_call_update","toolCallId":"tool-1","status":"completed","content":[{"type":"content","content":{"type":"text","text":"done"}}]}}});
    assert_eq!(
        decode_update(&update, "a"),
        Some(Update::Tool {
            id: "tool-1".into(),
            title: None,
            status: Some("completed".into()),
            content: Some(json!([{"type":"content","content":{"type":"text","text":"done"}}])),
        })
    );
}

#[test]
fn does_not_treat_thoughts_user_replay_or_unknown_updates_as_answers() {
    for kind in [
        "agent_thought_chunk",
        "user_message_chunk",
        "future_extension",
    ] {
        let update = json!({"method":"session/update","params":{"sessionId":"a","update":{"sessionUpdate":kind,"content":{"type":"text","text":"not an assistant answer"}}}});
        assert_eq!(decode_update(&update, "a"), None);
    }
}

#[test]
fn permission_decisions_preserve_string_request_ids() {
    assert_eq!(
        permission_response(json!("server-7"), Some("allow-once")),
        json!({
            "jsonrpc":"2.0", "id":"server-7", "result":{"outcome":{"outcome":"selected","optionId":"allow-once"}}
        })
    );
}

#[test]
fn cancelling_a_permission_never_means_allowing_it() {
    assert_eq!(
        permission_response(json!(22), None),
        json!({
            "jsonrpc":"2.0", "id":22, "result":{"outcome":{"outcome":"cancelled"}}
        })
    );
}

#[test]
fn ssh_transport_quotes_remote_paths_and_rejects_option_injection() {
    use quasar::acp::ssh_arguments;
    assert!(ssh_arguments("-oProxyCommand=bad", "/srv/repo", &[]).is_err());
    assert!(ssh_arguments("user@host;bad", "/srv/repo", &[]).is_err());
    let args = ssh_arguments(
        "devbox",
        "/srv/O'Reilly",
        &["/srv/O'Reilly".into(), "/srv/extra folder".into()],
    )
    .unwrap();
    assert!(args.contains(&"StrictHostKeyChecking=yes".to_string()));
    assert!(args.contains(&"BatchMode=yes".to_string()));
    let command = args.last().unwrap();
    assert!(command.contains("command -v agy"));
    assert!(command.contains("QUASAR_AGY_EXECUTABLE="));
    assert!(command.contains("exec \"$quasar_agy\" acp"));
    assert!(!command.contains("cd /srv/O'Reilly"));
    assert!(command.contains("--add-dir"));
}
