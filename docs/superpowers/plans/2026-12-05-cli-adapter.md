# CLI Adapter Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans. Execute in this session as already authorized.

**Goal:** Replace ACP with ordinary agy, preserving model selection, permissions, local/SSH operation.
**Architecture:** Normalize CLI NDJSON into existing UI events; per-turn process plus isolated hook mailbox; SSH Python relay.
**Tech Stack:** Rust, GPUI Kit, SurrealDB, OpenSSH, Python 3 on remote host.
**Spec:** ../specs/2026-12-05-cli-adapter-design.md

## Global Constraints
- Preserve data and exact session identities; no automatic fallback to a new conversation.
- No skip-permissions or credentials copying; preserve explicit agy rules.
- Do not modify user/global hook configuration.
- Retain current GPUI Kit and SurrealDB.

## Review Focus
- Stale approvals after cancel/reconnect must not authorize later calls.
- Parent and subagent session IDs must not overwrite each other.
- SSH EOF must terminate remote descendants and reject requests.
- Configuration changes/restarts must not change conversation or lose drafts.
- Broken/missing hook must never be reported as a successful GUI approval.

## Tasks
- [x] 1. Capture live CLI catalog/hooks fixtures; add failing parser tests for text/tool/result/session mismatch and model options. Implement src/cli/protocol.rs with independent fixture expectations.
- [x] 2. Add failing mailbox/relay tests for allowed/rejected/stale/malformed decisions, timeout/EOF and session persistence. Implement src/cli/hooks.rs and src/cli/remote.py, isolating all side effects in owned directories.
- [x] 3. Add subprocess tests of ordinary CLI launch flags, streaming, exact resume, cancellation, model change and durable ID gate. Implement src/cli/mod.rs and shared agent handle; preserve command/event API consumed by UI.
- [x] 4. Persist CLI selections in Chat with optional fields for old records. Wire existing GPUI pickers/permissions to CLI, including catalog-before-first-prompt. Add database migration/reopen tests.
- [x] 5. Run cargo test --locked, cargo fmt --check, cargo clippy --locked --all-targets -- -D warnings, cargo build --locked. Probe installed CLI, perform fresh independent review, fix important findings, package updated executable, commit and deliver.
