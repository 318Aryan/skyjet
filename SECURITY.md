# Security

Skyfall can click and type on a real computer. The design assumes the model can be fooled, so safety does not depend on it.

## What protects you

| Risk | Control | Where |
|---|---|---|
| A page or document tells Claude to do something harmful | Every action passes `policy::judge`, which the model cannot influence. Sends, purchases, deletes, installs, terminals and system settings need your approval. | `crates/skyfall-core/src/policy.rs` |
| The screen changes while you decide | The target is looked up again after approval; a different target cancels the step | `app/src/runtime.rs`, `perform_inner` |
| A task approves itself | Tasks cannot click Skyfall's own windows, and agent actions are serial, so nothing runs while a question is open | `runtime.rs`, `target`, `act` |
| A video says "yes" | Spoken approval works only with an enrolled voice; otherwise you must press Allow | `runtime.rs`, `control` |
| A stopped task keeps going | Stop bumps one counter. Every permit issued before it is dead, checked before each input event | `gate.rs` |
| Skyfall freezes | The emergency shortcut has its own OS thread and takes no locks: it closes the gate, releases held keys and buttons, and kills Claude | `skyfall-win/src/hotkeys.rs` |
| Claude Code uses other tools | It starts with no built-in tools, no user settings, hooks or connectors, only Skyfall's server | `app/src/claude.rs` |
| Another program calls Skyfall's tools | Random pipe name plus a random token, local connections only, and only while a task runs | `app/src/mcp.rs` |
| Private apps appear in screenshots | Listed apps are blacked out and cannot be inspected. Password managers are listed by default | Settings, Privacy |
| Data leaks through a link | Only http(s) links open; long or disguised links from Claude need approval | `policy.rs` |

## What leaves your computer

Speech recognition and local commands stay on this machine. When a request needs Claude, your words, the text Claude
reads from windows, and screenshots it asks for go to Anthropic under your own account. Turn screen capture off in
Settings to stop screenshots.

## What is stored

In `%LOCALAPPDATA%\app.skyfall.desktop`: settings, the memory you can see and edit in Settings, a list of actions without typed
text or link parameters, and an error log. No microphone audio and no screenshots. A voice profile, if you make one,
is a numeric fingerprint and can be deleted. An API key, if you use one, is in Windows Credential Manager.

## Claude sign-in

Skyfall starts the official, unmodified Claude Code program. To see whether it is signed in, it runs `claude auth status` and
keeps only three answers: signed in or not, by which method, and the plan name. It never reads the credentials or your account
details. Signing in happens in Claude Code's own window.

An API key you enter is checked against Anthropic's model list, stored in Windows Credential Manager, and passed only to Claude Code.

## Downloads

Speech models come from the sherpa-onnx project's GitHub releases. Each file must match a SHA-256 written into Skyfall
(`scripts/models.json`) before it is unpacked. A release installer is not code-signed yet, so compare its checksum.

## Known gaps

- Risky buttons are recognised by their accessible name, mostly in English. Unnamed buttons ask; a button with a
  misleading name can pass.
- Any program already running as you can control your computer without Skyfall. Skyfall does not defend against that.
- Elevated windows, the UAC prompt and the lock screen are out of reach by Windows design.

## Reporting a problem

Please do not open a public issue for a security problem. Use **Security, Report a vulnerability** on the GitHub page.
