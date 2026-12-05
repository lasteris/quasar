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
