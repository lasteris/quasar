# Implementation log

- 2026-12-05: Owner chose Quasar, GPUI Kit, private GitHub repository and new chats.
- Owner explicitly requested implementation; proceed without another design approval round.
- Owner chose embedded SurrealDB instead of the initially proposed SQLite.
- GPUI Kit resolves to 0.12.0. SurrealDB resolves to 4.0.2.
- GPUI Kit updates include breaking releases; retain Cargo.lock per tested build.
- ACP parser and permission tests: observed 4 expected failures, then 5/5 passing.
- Workspace model tests: observed 4 expected assertion failures before implementation.
- Installed agy 1.5.24 accepts initialize and session/new with honest Quasar client identity.
- Live two-turn probe returns provider text FAILED_PRECONDITION: User location is not
  supported for the API use. This is not a successful live-model response, even though
  ACP terminates each turn with end_turn. No credential or network settings modified.
- Default desktop compilation requires rustc >=1.95 through sysinfo 0.39.6.
  Install 1.95 per project, without replacing the machine's default 1.94 toolchain.
- GPUI macros also need stabilized str::trim_prefix; selected current stable 1.100.1
  per project. Existing global default retained.
- Owner selected local and VPS per project. Chats snapshot their execution environment.
- SSH argument injection regression observed RED, then GREEN after host validation and
  POSIX quoting. Remote-project snapshot regression observed RED, then GREEN.
- Core suite: 13 tests passed, including subprocess ACP initialize, new/load,
  replay suppression, Unicode streaming, permission wait/reply, cancel and disconnect.
- Fixture stdout explicitly uses UTF-8 on Windows; the first transport run exposed
  Python's legacy redirected-output encoding, not an ACP implementation defect.
- Ruling: use existing empty checkout as the isolated workspace for this new app;
  no unrelated code exists there. Staging permits writes under sandbox roots before sync.
- Ruling: projects move between groups through settings in v0.1. Drag/drop is deferred;
  organization and persistence work through explicit controls.

- Persistence RED observed with stub. SurrealDB 4 requires explicit table definitions.
- Real DB tests exposed a Windows debug stack overflow; identical test passed at 20 MiB.
  Set 20 MiB explicitly on the storage owner and Tokio workers; test harness matches it.
  Reference: https://surrealdb.com/docs/reference/cli/db/environment-variables
- Native executable builds with GPUI Kit 0.12.0 and Rust 1.100.1.

- Owner rejected the first project form as primitive. Replaced path textarea with folder cards,
  working-folder selection, removal, folder drop target and automatic name. Added real
  group dropdown/inline creation, project context menus and project-to-group drag/drop.
  This supersedes the earlier drag/drop deferral.
- Owner requested a real icon: generated PNG, packed ICO sizes 16–256, embedded resource ID 1
  (the ID GPUI Windows loads). ExtractAssociatedIcon confirmed 32x32 from the compiled exe.
- Native app launched and the owner exercised the first form. Computer Use helper failed
  list_windows on initial, retry, reset/retry and alternate supported frontend. Automated
  visual validation remains unavailable; do not claim a completed UI smoke.
- Owner explicitly authorized closing the test window; its identified process was stopped.

- Updated UI build: cargo test --locked passed 17/17; cargo clippy --locked --all-targets -- -D warnings passed; cargo build --locked passed.

- Final independent review of 3c867478 by gpt-6.2-astra: six correctness findings, all accepted and fixed; no deferred minor findings.
- Final: fixed Enter routing — submission_captures_origin_before_switching_to_another_host RED→GREEN; delayed_submission_keeps_text_typed_after_enter also passes.
- Final: fixed session durability and identity — first_prompt_waits_until_session_identity_is_durable and resuming_rejects_a_different_session_identity RED→GREEN. The UI releases a prompt only after its session-ID revision is acknowledged by storage.
- Final: fixed closing during a response — shutdown_retains_the_final_text_and_completion_for_draining RED→GREEN. All handles receive shutdown, join, and drain through the same event handler before the final database snapshot.
- Final: fixed initial database recovery — storage_recovers_when_an_initial_path_error_is_resolved RED→GREEN. Failed initial opens retry without replacing data.
- Final: fixed pending permission replies after a prompt error — failed_turn_replies_cancelled_to_outstanding_permission RED→GREEN.
- Final: fixed manually chosen chat names — explicit_chat_title_survives_agent_updates_after_reopening RED→GREEN; old records without the optional flag still load.
- Owner then explicitly requested a model picker matching the supplied composer screenshot. Connect the selected chat before its first prompt; show native dropdowns for actual model, thought-level and mode config. Disable further selection/submission until configuration is confirmed. No hardcoded model catalog.
- Final suite after model-picker changes: 27/27 tests, cargo fmt, Clippy -D warnings and native build passed. Model selection before the first prompt is covered by the subprocess integration fixture.
- Final: Ruling: live-model output remains unverified because agy rejects this environment's region. Keep this explicit; protocol success is not a successful answer. Cost: model execution can still fail for provider reasons.
- Final: Ruling: live SSH remains unverified without a supplied configured VPS. Keep strict host checks and document setup. Cost: environment-specific remote connection issues may remain.
- Final: Ruling: revised visual smoke remains unverified because the supported Computer Use helper repeatedly failed. Deliver the compiled build with this limitation. Cost: layout or pointer-interaction defects may remain despite source and core checks.
- Live installed agy validation also passed: 8 advertised models, successful session/set_config_option to gemini-4-carbon, thought-level available, no prompt sent.

- Owner requested the active agy path and a PanelLeft toggle matching the screenshot. Added an always-visible top toolbar with copyable path; the project sidebar is fully hidden and its state persisted in optional backward-compatible metadata.
- Local launch reports the exact executable argument after PATH resolution; SSH resolves agy with command -v, reports it on stderr, then execs that same quoted path. Agent stdout remains ACP-only.
- Verification: 28/28 tests, fmt, Clippy -D warnings and desktop build passed. Existing database roundtrip now includes a hidden sidebar; transport verifies the reported local path.

- Added chat deletion from the visible ellipsis and context menu, with a native GPUI confirmation dialog. Deletion removes the chat, draft and associated messages, cancels queued sends, and chooses a surviving chat without modifying project folders.
- Active agents are cancelled and retired outside the visible chat map; event queues are drained without blocking the UI, and app shutdown still joins those handles. Late events for deleted chats are ignored.
- Deletion model and real-database-reopen tests observed RED before implementation, then GREEN. Final validation: 30/30 tests, fmt, Clippy -D warnings and native build passed.

- Startup placement bug: GPUI Bounds::centered fits client bounds to the display work area, then the Windows backend expands that rectangle for the native frame. On scaled/small desktops the title bar could leave the work area; fixed 920x620 minimum could also override a smaller fitted size.
- Added startup_geometry using logical work-area bounds with room for native decorations and a resize minimum capped by the fitted size; explicitly target the same display used for placement.
- Three regression tests observed RED for scaled desktops, secondary-display/work-area offsets and small resize limits, then GREEN. Full suite: 33/33; fmt, Clippy -D warnings and native build passed.
