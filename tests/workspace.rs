use quasar::model::{Message, Workspace};

#[test]
fn moving_projects_preserves_folders_and_chat_identity() {
    let folder = tempfile::tempdir().unwrap();
    let mut ws = Workspace::default();
    let group = ws.add_group("Работа").unwrap();
    let project = ws
        .add_project("Проект", vec![folder.path().to_string_lossy().into()], None)
        .unwrap();
    let chat = ws.add_chat(&project).unwrap();
    ws.move_project(&project, Some(group.clone())).unwrap();
    assert_eq!(ws.projects.len(), 1);
    assert_eq!(ws.projects[0].group_id.as_deref(), Some(group.as_str()));
    assert_eq!(ws.projects[0].folders.len(), 1);
    assert_eq!(ws.chats[0].id, chat);
    assert_eq!(ws.chats[0].project_id, project);
}

#[test]
fn invalid_names_paths_and_parents_do_not_mutate_workspace() {
    let mut ws = Workspace::default();
    assert!(ws.add_group(" \n ").is_err());
    assert!(
        ws.add_project("Missing", vec!["not-an-absolute-path".into()], None)
            .is_err()
    );
    assert!(ws.add_chat("nonexistent").is_err());
    assert!(ws.move_project("nonexistent", None).is_err());
    assert_eq!(ws, Workspace::default());
}

#[test]
fn messages_stay_with_their_chat_when_selection_changes() {
    let folder = tempfile::tempdir().unwrap();
    let mut ws = Workspace::default();
    let project = ws
        .add_project("Work", vec![folder.path().to_string_lossy().into()], None)
        .unwrap();
    let a = ws.add_chat(&project).unwrap();
    let b = ws.add_chat(&project).unwrap();
    ws.selected_chat = Some(b.clone());
    ws.append_message(&a, "assistant", "Альфа 🪐", "complete")
        .unwrap();
    ws.append_message(&b, "assistant", "Бета", "complete")
        .unwrap();
    assert_eq!(ws.messages.len(), 2);
    assert_ne!(a, b);
    assert_eq!(ws.messages[0].chat_id, a);
    assert_eq!(ws.messages[1].chat_id, b);
}

#[test]
fn recovery_keeps_partial_text_and_marks_interrupted_messages() {
    let mut ws = Workspace::default();
    ws.messages.push(Message {
        id: "m".into(),
        chat_id: "c".into(),
        role: "assistant".into(),
        text: "Частичный ответ".into(),
        status: "streaming".into(),
        created_at: 1,
    });
    ws.messages.push(Message {
        id: "tool".into(),
        chat_id: "c".into(),
        role: "tool".into(),
        text: "Running command".into(),
        status: "in_progress".into(),
        created_at: 2,
    });
    ws.recover_interrupted();
    assert_eq!(ws.messages[0].text, "Частичный ответ");
    assert_eq!(ws.messages[0].status, "interrupted");
    assert_eq!(ws.messages[1].status, "interrupted");
}

#[test]
fn remote_projects_accept_server_paths_and_chats_keep_their_environment() {
    let mut ws = Workspace::default();
    let project = ws
        .add_remote_project("VPS", vec!["/srv/my project".into()], None, "devbox")
        .unwrap();
    let chat = ws.add_chat(&project).unwrap();
    assert_eq!(ws.projects.len(), 1);
    ws.projects[0].folders = vec!["/srv/changed".into()];
    ws.projects[0].ssh_host = Some("another-host".into());
    let saved = ws.chats.iter().find(|c| c.id == chat).unwrap();
    assert_eq!(saved.folders, vec!["/srv/my project"]);
    assert_eq!(saved.ssh_host.as_deref(), Some("devbox"));
}

#[cfg(feature = "storage")]
#[test]
fn persisted_workspace_reopens_with_unicode_and_session_ids() {
    use quasar::store::Store;
    let data = tempfile::tempdir().unwrap();
    let folder = tempfile::tempdir().unwrap();
    let mut ws = Workspace::default();
    let group = ws.add_group("Личные").unwrap();
    let project = ws
        .add_project(
            "Quasar",
            vec![folder.path().to_string_lossy().into()],
            Some(group),
        )
        .unwrap();
    let chat = ws.add_chat(&project).unwrap();
    ws.chats[0].session_id = Some("session-unchanged".into());
    ws.chats[0].draft = "Черновик 🪐".into();
    ws.append_message(&chat, "assistant", "Сохранённый ответ", "complete")
        .unwrap();
    {
        let mut store = Store::open(data.path()).unwrap();
        store.save(&ws).unwrap();
    }
    let store = Store::open(data.path()).unwrap();
    assert_eq!(store.load().unwrap(), ws);
}

#[cfg(feature = "storage")]
#[test]
fn database_updates_records_and_rejects_invalid_snapshot_atomically() {
    use quasar::store::Store;
    let data = tempfile::tempdir().unwrap();
    let mut store = Store::open(data.path()).unwrap();
    let mut ws = Workspace::default();
    let group = ws.add_group("Work").unwrap();
    let project = ws
        .add_remote_project("Server", vec!["/srv/code".into()], Some(group), "devbox")
        .unwrap();
    let chat = ws.add_chat(&project).unwrap();
    ws.append_message(&chat, "assistant", "partial", "streaming")
        .unwrap();
    store.save(&ws).unwrap();
    ws.move_project(&project, None).unwrap();
    ws.groups.clear();
    ws.messages[0].text = "full answer".into();
    ws.messages[0].status = "complete".into();
    ws.chats[0].draft = "next".into();
    store.save(&ws).unwrap();
    assert_eq!(store.load().unwrap(), ws);
    let mut invalid = ws.clone();
    invalid.chats[0].project_id = "missing".into();
    assert!(store.save(&invalid).is_err());
    assert_eq!(store.load().unwrap(), ws);
}

#[cfg(feature = "storage")]
#[test]
fn closing_storage_worker_flushes_the_latest_queued_snapshot() {
    use quasar::store::{Store, StoreEvent, StoreHandle};
    let data = tempfile::tempdir().unwrap();
    let handle = StoreHandle::spawn(data.path().into());
    assert!(matches!(
        handle
            .events
            .recv_timeout(std::time::Duration::from_secs(30))
            .unwrap(),
        StoreEvent::Loaded(_)
    ));
    let mut ws = Workspace::default();
    ws.add_group("first").unwrap();
    handle.save(1, ws.clone());
    ws.groups[0].name = "last snapshot 🪐".into();
    handle.save(2, ws.clone());
    drop(handle);
    assert_eq!(Store::open(data.path()).unwrap().load().unwrap(), ws);
}
