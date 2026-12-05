# CLI migration ledger

Base: 5b550977912ca96122bff680812887c6c1fe20aa
Worktree: feat/cli-adapter

Ruling: use per-turn processes for model changes, preserving --conversation; startup overhead is accepted in exchange for explicit configuration and simpler cancellation.
Ruling: remote hook relay requires Python 3, avoiding a compiled Linux helper installation; connections fail clearly if absent.

Live: agy models --output-format json is rejected; plain models returns 20 tab-separated choices. -p /hooks --output-format json confirms helper-folder hooks are loaded via --add-dir.

Tasks 1–3 implemented: 4 parser tests, 3 mailbox tests, 4 process transport tests and 2 remote relay tests passed after RED. Baseline 33 tests passed. Windows heartbeat requires write access for set_modified; full transport tests caught and verified the fix. Real installed PreInvocation hook blocked a prompt with zero model tokens. Structured -p /model exited 1 without output, so use actual tab-separated agy models. UI integration and data migration in progress.

Live probe found --settings agentMode=default invalid in installed agy. Reproduced RED in CLI subprocess test; use documented installed --help value accept-edits together with request-review and per-tool hooks.

All 45 Rust tests passed; Windows and Ubuntu Python relay tests passed (2 each), fmt/clippy -D warnings/build succeeded. Packaged GUI executable --quasar-cli-hook returned denial correctly without opening a GUI. Installed CLI adapter reached Ready after model selection, then provider returned FAILED_PRECONDITION region unsupported. No successful live tool execution claimed. Independent review requested for 5b55097..11c20ad.

Final review: 5 important findings accepted, no deferred minors.
- Missing/unmediated hook success: missing_or_unmediated_hooks_are_not_reported_as_success RED→GREEN; require a granted root gate, correlate action stepIdx with mediated hook replies.
- Premature terminal UI state: completion_means_the_next_saved_prompt_is_accepted RED→GREEN; defer terminal until process exits and streams drain.
- Retired model deadlock: retired_model_can_be_replaced_without_losing_the_chat RED→GREEN; show unavailable choice, permit explicit replacement.
- Network partition: test_open_pipe_without_client_heartbeat_expires RED→GREEN on Ubuntu; client heartbeat each second, relay expires after 12 seconds without client control.
- Root identity: early_hook_cannot_establish_root_identity_before_init and mismatched_root_hook_is_rejected_even_when_init_is_correct RED→GREEN; only init establishes identity; child hooks proceed only after the root is acknowledged.
Final: Ruling: live VPS review remains unverified because no SSH host was supplied; the relay and process-group termination are exercised in real Ubuntu. Connection-specific setup errors may remain.
Live Claude Sonnet 5.5 probe succeeded end-to-end: catalog, model selection, session ID gate, PreToolUse permission, allow-once for exact echo QUASAR_BRIDGE_OK, final response. Gemini remains region-blocked. Packaged GUI hook entry separately verified; no automated visual window claim.

Final event-order fix: the real CLI announces a tool as ACTIVE before PreToolUse. Correlation is enforced for DONE actions; the permission subprocess fixture reproduces ACTIVE → hook → DONE. All 9 transport tests passed, followed by a fresh live Claude Sonnet 5.5 run with one exact echo command, one UI-channel approval and successful end_turn.

Final validation: 50 Rust tests passed; cargo fmt --all --check, cargo clippy --locked --all-targets -- -D warnings and cargo build --locked passed. The adapter resolves and reports the actual local executable path.
Python relay suite: all 3 tests passed on Windows and real Ubuntu, including permission round-trip, stdin disconnect and 12-second missing-heartbeat shutdown. The final GUI executable hook returned a denial JSON without opening a window. Packaged outputs/Quasar.exe SHA-256: ae2496bb55b67bcd7f0a1c653a609a232b53211cfe3c9fe256aa8abad6658a6b.
