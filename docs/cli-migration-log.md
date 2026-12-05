# CLI migration ledger

Base: 5b550977912ca96122bff680812887c6c1fe20aa
Worktree: feat/cli-adapter

Ruling: use per-turn processes for model changes, preserving --conversation; startup overhead is accepted in exchange for explicit configuration and simpler cancellation.
Ruling: remote hook relay requires Python 3, avoiding a compiled Linux helper installation; connections fail clearly if absent.

Live: agy models --output-format json is rejected; plain models returns 20 tab-separated choices. -p /hooks --output-format json confirms helper-folder hooks are loaded via --add-dir.

Tasks 1–3 implemented: 4 parser tests, 3 mailbox tests, 4 process transport tests and 2 remote relay tests passed after RED. Baseline 33 tests passed. Windows heartbeat requires write access for set_modified; full transport tests caught and verified the fix. Real installed PreInvocation hook blocked a prompt with zero model tokens. Structured -p /model exited 1 without output, so use actual tab-separated agy models. UI integration and data migration in progress.

Live probe found --settings agentMode=default invalid in installed agy. Reproduced RED in CLI subprocess test; use documented installed --help value accept-edits together with request-review and per-tool hooks.
