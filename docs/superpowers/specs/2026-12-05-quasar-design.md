# Quasar v0.1

Build a native Windows desktop application with GPUI Kit. The owner selected
this approach over Electron/React and Tauri/React and explicitly asked to start.
The purpose is persistent organization of agent work, following the provided
Codex sidebar reference. The application is named Quasar. Repository:
`lasteris/quasar` (private); local checkout: `C:/asus/repo/GitHub/quasar`.

## Required behavior

- Create and rename groups, projects and chats. Move projects between groups.
- Attach one or more local or remote Linux folders; first is the working directory.
- Choose local agy or SSH per project; chats snapshot folders and host at creation.
- Collapse groups/projects, select chats, retain organization after restart.
- Folder cards, native multi-folder picker and file drop; remove associations, select working folder, auto-name new projects.
- Compact group dropdown with inline creation; project context menus and drag/drop to groups.
- Ship a Quasar icon in the Windows executable and sidebar.
- New chats only; do not import or modify unrelated existing agy conversations.
- Send prompts to installed `agy acp`, render streaming text and tool activity,
  surface permission requests, stop an active turn, and resume the same session.
- Save user messages before sending and partial replies before marking a turn finished.
- Show clear errors for unavailable agy, authentication, invalid folders, and lost connections.
- Show native model, thought-level and permission-mode dropdowns inside the composer before the first prompt; apply only confirmed agent configuration.
- Use actual agy model/session configuration; do not impersonate another ACP client.
- UI must remain responsive during agent operations and database writes.

## Decisions

- UI and application code: Rust and GPUI Kit, latest released version. Breaking
  changes are accepted and adapted on upgrades; Cargo.lock preserves reproducibility.
- Backend: a separate child process, JSON-RPC on stdin/stdout. Existing agy
  sign-in is reused; Quasar never reads or copies credentials.
- Persistence: embedded SurrealDB with SurrealKV, selected by the owner.
- Remote execution: OpenSSH config/key authentication, strict known-host checks,
  stdio ACP over SSH. No public agent port, file sync or credential copying.
- One active turn per chat. Switching chats must not mix events or permission decisions.
- First version targets Windows; no cloud synchronization, editor replacement,
  scheduled agent tasks or browser embedding are required.

## Validation

Persistence roundtrip and isolation; protocol parsing and permission replies;
real agy handshake and two-turn continuation; Windows build; native window
inspection for creation, grouping, chat switching, sending and cancellation.
