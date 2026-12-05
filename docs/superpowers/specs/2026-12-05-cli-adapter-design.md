# Quasar ordinary CLI adapter

The owner explicitly requested replacing ACP with ordinary agy while preserving native UI, model selection, permissions, local and SSH projects. This extends the approved Quasar design; implementation is authorized in the current chat.

## Approach
Use documented stream-json output with one ordinary agy process per turn, resuming the exact conversation ID. A separate PreInvocation/PreToolUse hook bridge supplies durable session acknowledgment and native permission cards. The rejected alternatives are terminal screen scraping (brittle and loses structured events) and headless-only integration (cannot answer permission prompts). No ACP client impersonation or skip-permissions flag.

Catalog: installed agy supports structured `-p /model --output-format json`, and tabular `agy models`. Fetch before the first prompt. Persist chosen model/effort/mode per Quasar chat; apply as per-process flags on subsequent turns. Existing chat session IDs are retained and passed to --conversation, never replaced silently.

Hooks live in a Quasar-owned auxiliary workspace, loaded with --add-dir. Never rewrite project/global hooks or credentials. PreInvocation waits for a durable root session ID. PreToolUse shows exact tool arguments, offers allow-once/reject-once, and honors explicit agy rules; auto_approve is returned only after that particular approval. Cancellation, EOF, timeouts and stale decisions reject pending requests. Native agy rules remain authoritative and may reject an explicit ask/deny even after a hook approval.

Local bridge: Rust hook entry point in Quasar, file mailbox with fresh per-run IDs and bounded waits. SSH bridge: embedded Python 3 helper, stdin/stdout control over strict OpenSSH, isolated process group, file mailbox on remote host. Python 3 is a remote prerequisite; no Python dependency locally. No exposed network listener. Main/root session IDs are distinct from child-agent IDs.

## Compatibility and UX
GPUI Kit, SurrealDB, projects/groups/sidebar unchanged. Retain all chats/history/drafts and folder/host snapshots. Model and reasoning pickers remain in composer. Review mode asks before action tools; agent policy mode defers to agy's configured rules. Loading/catalog/config errors remain visible; no prompt dispatched before its database save. Shutdown cancels running work and preserves partial replies.

## Evidence required
Parser/model catalog fixtures from actual installed CLI; child-process tests of streaming, exact resume, permissions, rejection, malformed input, cancellation/EOF and saved-ID gating; remote Python relay tests without a live VPS; SurrealDB migration/reopen; full Rust tests, fmt, clippy, build. Live installed-CLI hook and model probes. Report live provider/VPS limitations explicitly.
