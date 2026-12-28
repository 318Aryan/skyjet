# Skyfall

A voice-first operator for Windows. Say or type what you want; common commands run on your PC at once, and longer tasks
go to Claude, which works in your real apps through a small set of checked actions.

![The Skyfall bar in its main states](docs/screens/after/states-dark.png)

## Requirements

- Windows 11 (Windows 10 is untested), WebView2, a microphone for voice
- About 1.3 GB of disk for the speech models and up to 1.6 GB of memory with both loaded
- For tasks beyond local commands: [Claude Code](https://code.claude.com), installed and signed in, or an Anthropic API key

## Build and run

Needs Rust (MSVC), Node 22 and pnpm.

```powershell
pnpm --dir ui install
powershell -File scripts\get-models.ps1 -Target "$env:LOCALAPPDATA\app.skyfall.desktop\models"
pnpm --dir ui dlx @tauri-apps/cli@2 build --config ..\app\tauri.conf.json
```

Without the models Skyfall still works by typing.

## Use

| To do this | Use |
|---|---|
| Talk from any app | `Ctrl+Alt+S`: press on, press off, or hold (Settings, Shortcuts) |
| Show or hide the bar | `Ctrl+Alt+Space` |
| **Stop everything**, even if the interface has hung | `Ctrl+Alt+Backspace` |
| Interrupt by voice | Speak. "Stop", "wait" and "ruko" act on their own |
| Settings, quit | The buttons in the open panel, or right-click the tray icon |

Try "open Notepad and type hello", "volume 30", "chrome kholo", or "work out 47 times 89 in Calculator".

## What it will not do on its own

Sending, publishing, buying, paying, deleting permanently and changing sensitive settings wait for you to press Allow.
This relies partly on the English names of buttons, so stay with it around payments and important messages.
See [SECURITY.md](SECURITY.md).

What Claude needs to see, including window titles and sometimes a screenshot, goes to Anthropic. Speech recognition runs
on your PC and audio is never saved.

## Test

```powershell
cargo test --workspace
pnpm --dir ui test
cargo test --release -p skyfall -- --ignored --nocapture speech_to_action
```

More: [FEATURES.md](FEATURES.md), [ARCHITECTURE.md](ARCHITECTURE.md), [BENCHMARKS.md](BENCHMARKS.md), [ROADMAP.md](ROADMAP.md).

MIT licensed. The speech models have their own licences, listed in `scripts/get-models.ps1`.
