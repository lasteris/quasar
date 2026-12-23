use quasar::model::{Message, Workspace};

#[cfg(feature = "storage")]
#[test]
fn appearance_survives_reopen_without_changing_workspace_content() {
    let data = tempfile::tempdir().unwrap();
    let mut ws = Workspace::default();
    let project = ws
        .add_remote_project("Theme", vec!["/srv/theme".into()], None, "devbox")
        .unwrap();
    let chat = ws.add_chat(&project).unwrap();
    ws.append_message(&chat, "user", "Кириллица и сохранённая история", "complete")
        .unwrap();
    let mut legacy = serde_json::to_value(&ws).unwrap();
    legacy.as_object_mut().unwrap().remove("light_theme");
    assert!(
        !serde_json::from_value::<Workspace>(legacy)
            .unwrap()
            .light_theme
    );
    for light in [true, false] {
        ws.light_theme = light;
        {
            let mut store = quasar::store::Store::open(data.path()).unwrap();
            store.save(&ws).unwrap();
        }
        let restored = quasar::store::Store::open(data.path())
            .unwrap()
            .load()
            .unwrap();
        assert_eq!(restored, ws);
    }
}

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
        thinking: None,
        tool_duration_ms: None,
        turn_summary: None,
    });
    ws.messages.push(Message {
        id: "tool".into(),
        chat_id: "c".into(),
        role: "tool".into(),
        text: "Running command".into(),
        status: "in_progress".into(),
        created_at: 2,
        thinking: None,
        tool_duration_ms: None,
        turn_summary: None,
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
    ws.sidebar_hidden = true;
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

#[test]
fn submission_captures_origin_before_switching_to_another_host() {
    use quasar::model::Submission;
    let mut ws = Workspace::default();
    let pa = ws
        .add_remote_project("A", vec!["/srv/a".into()], None, "host-a")
        .unwrap();
    let pb = ws
        .add_remote_project("B", vec!["/srv/b".into()], None, "host-b")
        .unwrap();
    let a = ws.add_chat(&pa).unwrap();
    let b = ws.add_chat(&pb).unwrap();
    ws.chats[0].draft = "task A".into();
    ws.chats[1].draft = "unsent task B".into();
    ws.selected_chat = Some(a.clone());
    let request = Submission::capture(&ws, "task A").expect("Enter must capture a submission");
    ws.selected_chat = Some(b.clone());
    ws.begin_submission(&request).unwrap();
    assert_eq!(request.chat_id, a);
    assert_eq!(request.text, "task A");
    assert!(ws.messages.iter().all(|m| m.chat_id == a));
    assert_eq!(ws.messages[0].text, "task A");
    assert_eq!(ws.chats[1].draft, "unsent task B");
    assert!(ws.chats[0].draft.is_empty());
    assert_eq!(ws.selected_chat, Some(b));
}

#[cfg(feature = "storage")]
#[test]
fn explicit_chat_title_survives_agent_updates_after_reopening() {
    use quasar::store::Store;
    let data = tempfile::tempdir().unwrap();
    let mut ws = Workspace::default();
    let p = ws
        .add_remote_project("P", vec!["/srv/p".into()], None, "devbox")
        .unwrap();
    let id = ws.add_chat(&p).unwrap();
    ws.rename_chat(&id, "Моё название").unwrap();
    {
        let mut store = Store::open(data.path()).unwrap();
        store.save(&ws).unwrap();
    }
    let mut loaded = Store::open(data.path()).unwrap().load().unwrap();
    loaded.update_chat_title(&id, "Agent title");
    assert_eq!(loaded.chats[0].title, "Моё название");
}

#[cfg(feature = "storage")]
#[test]
fn storage_recovers_when_an_initial_path_error_is_resolved() {
    use quasar::store::{StoreEvent, StoreHandle};
    use std::time::Duration;
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("database");
    std::fs::write(&path, "blocking file").unwrap();
    let handle = StoreHandle::spawn(path.clone());
    assert!(matches!(
        handle.events.recv_timeout(Duration::from_secs(10)).unwrap(),
        StoreEvent::Error(_)
    ));
    std::fs::remove_file(&path).unwrap();
    assert!(matches!(
        handle
            .events
            .recv_timeout(Duration::from_secs(15))
            .expect("storage must retry opening"),
        StoreEvent::Loaded(_)
    ));
}

#[test]
fn old_chat_records_load_without_the_custom_title_flag() {
    use quasar::model::Chat;
    let mut ws = Workspace::default();
    let p = ws
        .add_remote_project("P", vec!["/srv/p".into()], None, "devbox")
        .unwrap();
    ws.add_chat(&p).unwrap();
    let original = ws.chats[0].clone();
    let mut old_record = serde_json::to_value(&original).unwrap();
    old_record
        .as_object_mut()
        .unwrap()
        .remove("title_is_custom");
    assert_eq!(
        serde_json::from_value::<Chat>(old_record).unwrap(),
        original
    );
}

#[test]
fn delayed_submission_keeps_text_typed_after_enter() {
    use quasar::model::Submission;
    let mut ws = Workspace::default();
    let p = ws
        .add_remote_project("P", vec!["/srv/p".into()], None, "devbox")
        .unwrap();
    ws.add_chat(&p).unwrap();
    ws.chats[0].draft = "first".into();
    let request = Submission::capture(&ws, "first").unwrap();
    ws.chats[0].draft = "next draft".into();
    ws.begin_submission(&request).unwrap();
    assert_eq!(ws.messages[0].text, "first");
    assert_eq!(ws.chats[0].draft, "next draft");
}

#[test]
fn deleting_chats_preserves_other_history_and_selects_a_valid_chat() {
    let mut ws = Workspace::default();
    let project = ws
        .add_remote_project("P", vec!["/srv/p".into()], None, "devbox")
        .unwrap();
    let a = ws.add_chat(&project).unwrap();
    let b = ws.add_chat(&project).unwrap();
    let c = ws.add_chat(&project).unwrap();
    ws.chats[1].draft = "keep draft".into();
    ws.append_message(&a, "assistant", "remove me", "streaming")
        .unwrap();
    ws.append_message(&b, "assistant", "keep me", "complete")
        .unwrap();
    ws.selected_chat = Some(b.clone());
    ws.remove_chat(&a).unwrap();
    assert!(!ws.chats.iter().any(|chat| chat.id == a));
    assert!(ws.messages.iter().all(|message| message.chat_id != a));
    assert_eq!(ws.selected_chat.as_ref(), Some(&b));
    assert_eq!(
        ws.chats.iter().find(|chat| chat.id == b).unwrap().draft,
        "keep draft"
    );
    assert_eq!(ws.messages[0].text, "keep me");
    let before = ws.clone();
    assert!(ws.remove_chat("missing").is_err());
    assert_eq!(ws, before);
    ws.remove_chat(&b).unwrap();
    assert_eq!(ws.selected_chat.as_ref(), Some(&c));
    ws.remove_chat(&c).unwrap();
    assert!(ws.selected_chat.is_none());
    assert!(ws.messages.is_empty());
    assert_eq!(ws.projects.len(), 1);
    ws.validate().unwrap();
}

#[cfg(feature = "storage")]
#[test]
fn deleted_chat_and_messages_do_not_return_after_database_reopen() {
    use quasar::store::Store;
    let data = tempfile::tempdir().unwrap();
    let mut ws = Workspace::default();
    let project = ws
        .add_remote_project("P", vec!["/srv/p".into()], None, "devbox")
        .unwrap();
    let id = ws.add_chat(&project).unwrap();
    ws.append_message(&id, "user", "task", "complete").unwrap();
    ws.append_message(&id, "assistant", "answer", "complete")
        .unwrap();
    {
        let mut store = Store::open(data.path()).unwrap();
        store.save(&ws).unwrap();
        ws.remove_chat(&id).unwrap();
        store.save(&ws).unwrap();
    }
    let loaded = Store::open(data.path()).unwrap().load().unwrap();
    assert!(loaded.chats.is_empty());
    assert!(loaded.messages.is_empty());
    assert!(loaded.selected_chat.is_none());
    assert_eq!(loaded.projects, ws.projects);
}

#[cfg(feature = "storage")]
#[test]
fn cli_choices_survive_database_reopen_and_legacy_chat_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let mut workspace = quasar::model::Workspace::default();
    let project = workspace
        .add_project("CLI", vec![dir.path().to_string_lossy().into()], None)
        .unwrap();
    let chat = workspace.add_chat(&project).unwrap();
    workspace.chats[0].cli_model = Some("claude-opus-5-5-high".into());
    workspace.chats[0].cli_mode = Some("review".into());
    let encoded = serde_json::to_value(&workspace).unwrap();
    let mut legacy = encoded.clone();
    legacy["chats"][0]
        .as_object_mut()
        .unwrap()
        .remove("cli_model");
    legacy["chats"][0]
        .as_object_mut()
        .unwrap()
        .remove("cli_mode");
    let legacy: quasar::model::Workspace = serde_json::from_value(legacy).unwrap();
    assert!(legacy.chats[0].cli_model.is_none());
    assert_eq!(legacy.chats[0].id, chat);
    let db = dir.path().join("db");
    {
        let mut store = quasar::store::Store::open(&db).unwrap();
        store.load().unwrap();
        store.save(&workspace).unwrap();
    }
    let store = quasar::store::Store::open(&db).unwrap();
    let restored = store.load().unwrap();
    assert_eq!(
        restored.chats[0].cli_model.as_deref(),
        Some("claude-opus-5-5-high")
    );
    assert_eq!(restored.chats[0].cli_mode.as_deref(), Some("review"));
}

#[test]
fn pin_archive_search_export_and_truncate_work_consistently() {
    let mut ws = Workspace::default();
    let project = ws
        .add_remote_project("App", vec!["/srv/app".into()], None, "devbox")
        .unwrap();
    let chat = ws.add_chat(&project).unwrap();
    let u1 = ws
        .append_message(&chat, "user", "Почини баг в авторизации", "complete")
        .unwrap();
    let a1 = ws
        .append_message(
            &chat,
            "assistant",
            "Готово, обновил JWT проверку.",
            "complete",
        )
        .unwrap();
    let _u2 = ws
        .append_message(&chat, "user", "Добавь тесты", "complete")
        .unwrap();

    assert!(ws.toggle_pin_chat(&chat).unwrap());
    assert!(ws.chats[0].pinned);
    assert!(ws.toggle_archive_chat(&chat).unwrap());
    assert!(ws.chats[0].archived);
    assert!(!ws.chats[0].pinned);

    assert!(ws.chat_matches_query(&ws.chats[0], "jwt"));
    assert!(ws.chat_match_snippet(&chat, "jwt").is_some());
    assert!(!ws.chat_matches_query(&ws.chats[0], "несуществующий"));

    let md = ws.export_chat_markdown(&chat).unwrap();
    assert!(md.contains("Почини баг в авторизации"));
    assert!(md.contains("JWT"));

    let (prev_id, prev_text) = ws.preceding_user_prompt(&chat, &a1).unwrap();
    assert_eq!(prev_id, u1);
    assert_eq!(prev_text, "Почини баг в авторизации");

    let removed = ws.truncate_from_message(&chat, &a1).unwrap();
    assert_eq!(removed, 2);
    assert_eq!(ws.messages.len(), 1);
    assert_eq!(ws.clamped_sidebar_width(), 294.0);
    ws.sidebar_width = Some(999.0);
    assert_eq!(ws.clamped_sidebar_width(), 520.0);
}

#[test]
fn fork_templates_settings_and_project_group_deletion_work() {
    let mut ws = Workspace::default();
    let group = ws.add_group("Backend").unwrap();
    let project = ws
        .add_remote_project(
            "API",
            vec!["/srv/api".into()],
            Some(group.clone()),
            "devbox",
        )
        .unwrap();
    ws.projects[0].default_model = Some("gemini-3-pro".into());
    ws.projects[0].default_mode = Some("policy".into());
    ws.projects[0].starter_prompt = "Контекст: Rust API".into();

    let chat = ws.add_chat(&project).unwrap();
    assert_eq!(ws.chats[0].cli_model.as_deref(), Some("gemini-3-pro"));
    assert_eq!(ws.chats[0].cli_mode.as_deref(), Some("policy"));
    assert_eq!(ws.chats[0].draft, "Контекст: Rust API");

    let u1 = ws
        .append_message(&chat, "user", "Шаг 1", "complete")
        .unwrap();
    let _a1 = ws
        .append_message(&chat, "assistant", "Ответ 1", "complete")
        .unwrap();
    let forked = ws.fork_chat_from_message(&chat, &u1).unwrap();
    assert_ne!(forked, chat);
    assert_eq!(
        ws.messages.iter().filter(|m| m.chat_id == forked).count(),
        1
    );

    let tid = ws
        .add_template("/deploy", "Деплой", "Подготовь релиз")
        .unwrap();
    assert!(ws.all_templates().iter().any(|t| t.slash == "deploy"));
    assert!(ws.all_templates().iter().any(|t| t.slash == "review"));
    ws.remove_template(&tid);
    assert!(!ws.templates.iter().any(|t| t.id == tid));

    ws.remove_group(&group).unwrap();
    assert!(ws.groups.is_empty());
    assert!(ws.projects[0].group_id.is_none());

    let removed_chats = ws.remove_project(&project).unwrap();
    assert_eq!(removed_chats.len(), 2);
    assert!(ws.projects.is_empty());
    assert!(ws.chats.is_empty());
    assert!(ws.messages.is_empty());
}

#[test]
fn fork_and_truncate_create_context_handoff_and_reset_session() {
    let mut ws = Workspace::default();
    let project = ws
        .add_remote_project("App", vec!["/srv/app".into()], None, "devbox")
        .unwrap();
    let chat = ws.add_chat(&project).unwrap();
    ws.chats[0].session_id = Some("live-session-1".into());
    let u1 = ws
        .append_message(&chat, "user", "Изучи модуль auth", "complete")
        .unwrap();
    let a1 = ws
        .append_message(&chat, "assistant", "Готово, там JWT", "complete")
        .unwrap();
    let u2 = ws
        .append_message(&chat, "user", "Добавь refresh token", "complete")
        .unwrap();

    // Fork at a1 preserves context handoff and consumes it once.
    let forked = ws.fork_chat_from_message(&chat, &a1).unwrap();
    let handoff_prompt = ws.take_prompt_with_handoff(&forked, "А теперь тесты");
    assert!(handoff_prompt.contains("Изучи модуль auth"));
    assert!(handoff_prompt.contains("Готово, там JWT"));
    assert!(handoff_prompt.ends_with("А теперь тесты"));
    // Second call has no duplicate handoff.
    assert_eq!(
        ws.take_prompt_with_handoff(&forked, "Следующий шаг"),
        "Следующий шаг"
    );

    // Truncating resets session_id and creates handoff from remaining messages.
    ws.truncate_from_message(&chat, &u2).unwrap();
    let orig = ws.chats.iter().find(|c| c.id == chat).unwrap();
    assert!(orig.session_id.is_none());
    assert!(orig.context_handoff.is_some());
    assert!(ws.messages.iter().any(|m| m.id == u1));
}

#[cfg(feature = "storage")]
#[test]
fn persisted_thinking_tool_duration_and_turn_summary_survive_reopen() {
    use quasar::model::MessageTurnSummary;
    use quasar::store::Store;

    let data = tempfile::tempdir().unwrap();
    let mut ws = Workspace::default();
    let project = ws
        .add_remote_project("App", vec!["/srv/app".into()], None, "devbox")
        .unwrap();
    let chat = ws.add_chat(&project).unwrap();
    let tool_id = ws
        .append_message(&chat, "tool", "run_command", "complete")
        .unwrap();
    let ans_id = ws
        .append_message(&chat, "assistant", "Готово", "complete")
        .unwrap();
    ws.messages
        .iter_mut()
        .find(|m| m.id == tool_id)
        .unwrap()
        .tool_duration_ms = Some(1420);
    let ans = ws.messages.iter_mut().find(|m| m.id == ans_id).unwrap();
    ans.thinking = Some("Проверяю diff и тесты".into());
    ans.turn_summary = Some(MessageTurnSummary {
        duration_ms: 3500,
        tool_count: 1,
        model_label: Some("Gemini 4".into()),
        status: "complete".into(),
    });
    ws.split_width = Some(520.0);

    {
        let mut store = Store::open(data.path()).unwrap();
        store.save(&ws).unwrap();
    }
    let restored = Store::open(data.path()).unwrap().load().unwrap();
    assert_eq!(restored, ws);
}

#[test]
fn quick_chat_without_folders_validates_locally_but_not_over_ssh() {
    use quasar::model::Project;

    let mut ws = Workspace::default();
    ws.projects.push(Project {
        id: "quick".into(),
        name: "Без проекта".into(),
        group_id: None,
        folders: Vec::new(),
        collapsed: false,
        ssh_host: None,
        default_model: None,
        default_mode: None,
        starter_prompt: String::new(),
        pinned: false,
    });
    ws.add_chat("quick").unwrap();
    ws.validate().unwrap();

    ws.projects[0].ssh_host = Some("devbox".into());
    assert!(ws.validate().is_err());
}

#[cfg(feature = "storage")]
#[test]
fn pin_project_persists_across_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("proj");
    std::fs::create_dir_all(&folder).unwrap();

    let mut store = quasar::store::Store::open(dir.path()).unwrap();
    let mut ws = Workspace::default();
    let group_id = ws.add_group("Работа").unwrap();
    let project_id = ws
        .add_project(
            "Quasar",
            vec![folder.to_string_lossy().into_owned()],
            Some(group_id.clone()),
        )
        .unwrap();

    assert!(!ws.projects[0].pinned);
    assert!(ws.toggle_pin_project(&project_id).unwrap());
    assert!(ws.projects[0].pinned);
    assert_eq!(ws.projects[0].group_id.as_deref(), Some(group_id.as_str()));

    store.save(&ws).unwrap();
    drop(store);

    let reopened = quasar::store::Store::open(dir.path())
        .unwrap()
        .load()
        .unwrap();
    assert_eq!(reopened.projects.len(), 1);
    assert!(reopened.projects[0].pinned);
    assert_eq!(
        reopened.projects[0].group_id.as_deref(),
        Some(group_id.as_str())
    );
}
