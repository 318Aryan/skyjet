# Skyfall

**Tell your Windows PC what to do, by voice or text, and it does it in your real apps.**

Everyday commands ("open Calculator", "volume 30", "snap this left") run on your PC in milliseconds, offline and free. Longer
tasks ("find last month's invoices and put them in one folder") go to Claude, which works through a small set of checked actions
that you can watch, approve and stop.

![Skyfall while idle, listening, working and asking for approval](docs/screens/bar.png)

> Skyfall is young software that clicks and types on a real computer. Watch it when something matters, and remember the emergency
> stop: `Ctrl+Alt+Backspace`.

## Install

1. Download `Skyfall_…_x64-setup.exe` from the [latest release](../../releases/latest) and open it. It does not need administrator
   rights.
2. Windows may say **"Windows protected your PC"**, because the installer is not signed with a paid certificate. Compare its
   SHA-256 with `SHA256SUMS.txt` on the release page, then choose **More info**, **Run anyway**.
3. Skyfall opens its setup, which takes you through everything below.

**You need** Windows 11 on an x64 PC, 8 GB of memory (16 GB is better), 2.5 GB of free disk while setting up, and a microphone if you want voice. Windows 10
is untested.

### What setup does

| Step | What happens | Can I skip it? |
|---|---|---|
| Claude | Finds Claude Code or installs it, then uses your API key or your existing sign-in | Yes. Everyday commands still work |
| Voice | Downloads the speech models once: 515 MB, plus 475 MB for Hindi and Hinglish. Lets you pick and test a microphone | Yes. You can type |
| Shortcuts | Shows the keys, warns about conflicts and lets you change them | Yes |

Open it again any time from **Settings, General, Set up Claude**.

### Connecting Claude

Skyfall talks to Claude through [Claude Code](https://code.claude.com), Anthropic's own program, unmodified. You choose how it is paid for:

- **API key (recommended).** Create one in the [Claude Console](https://platform.claude.com/settings/keys). You pay Anthropic for
  what you use, from a $5 minimum. Max, Ultra and Team plans [include monthly API credits](https://platform.claude.com/docs/en/about-claude/api-credits-for-subscribers).
- **Your Claude Code sign-in.** If you are already signed in to Claude Code, Skyfall detects it and can use it. The free Claude plan does not include Claude Code.
  Anthropic says subscription sign-in is for ordinary use of Claude Code and its own apps, and that developers of other products should
  use API keys. Read [the terms](https://code.claude.com/docs/en/legal-and-compliance) and decide for yourself.

Skyfall never sees or stores your Claude password or sign-in tokens. It is an independent project, not made or endorsed by Anthropic.

## Use

| To do this | Use |
|---|---|
| Talk from any app | `Ctrl+Alt+S`: press on and off, or hold (you choose) |
| Show or hide the bar | `Ctrl+Alt+Space` |
| **Stop everything** | `Ctrl+Alt+Backspace` |
| Interrupt by voice | Just speak. "Stop", "wait" and "ruko" act on their own |
| Settings, quit | The buttons in the open panel, or right-click the tray icon |

If another app already uses the talk keys, Skyfall picks free ones and tells you. Things to try: "open Notepad and type hello",
"Chrome kholo", "work out 47 times 89 in Calculator", "what is on my screen?"

![The open panel, with each request, its steps and its result](docs/screens/panel.png)
![First-launch setup](docs/screens/setup.png)

## What stays on your PC

| Part | Where it runs | Needs |
|---|---|---|
| Everyday commands, memory, settings | Your PC | Nothing |
| Speech recognition | Your PC. Audio is never saved or sent | One download |
| Spoken replies | Your PC, using a Windows voice | Nothing |
| Longer tasks | Anthropic, over the internet. It receives your words, the window text Claude reads, and screenshots it asks for | API key or paid plan |

There is no Skyfall account, server or telemetry. You can switch screenshots off, black out private apps and block others completely.
[How it works](docs/HOW-IT-WORKS.md) explains every part, what it costs and where it falls short. [SECURITY.md](SECURITY.md) explains the protections.

## If something goes wrong

| Problem | Try this |
|---|---|
| "Claude Code is not signed in" | Settings, General, **Set up Claude**. The page updates by itself after you sign in |
| Claude Code was installed but is not found | Wait a few seconds on the Claude step. If it stays that way, restart Skyfall |
| Voice is off | Settings, Voice shows what is missing. A stopped download continues where it left off |
| The download fails | Your network may block `github.com`. Developers can run `scripts\get-models.ps1` elsewhere and copy the folder to `%LOCALAPPDATA%\app.skyfall.desktop\models` |
| It does not hear me | Test the microphone in setup. Check Windows Settings, Privacy & security, Microphone, "Let desktop apps access your microphone" |
| It reacts to other people or a video | Choose hold to talk, turn off "Listen when Skyfall opens", or record a voice profile in Settings, Voice |
| A shortcut does nothing | Settings, Shortcuts says which one is taken |
| It cannot click in one window | That app runs as administrator. Windows does not let normal apps control it |
| It uses a lot of memory | Turn off the second recognition pass in Settings, Voice. This saves about 700 MB |
| Anything else | Look in `%LOCALAPPDATA%\app.skyfall.desktop\skyfall.log`, then [open an issue](../../issues). Remove private details first |

**Uninstall** from Windows Settings, Apps. Your settings and models stay in `%LOCALAPPDATA%\app.skyfall.desktop`; delete that folder to remove them.
If you saved an API key, remove it in Settings first.

## Build from source

Install these once:

```powershell
winget install Rustlang.Rustup OpenJS.NodeJS.LTS Git.Git
winget install Microsoft.VisualStudio.2022.BuildTools --override "--passive --wait --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
npm install -g pnpm
```

Open a new terminal in the project folder and run:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build.ps1
```

It checks the tools, then writes the installer to `target\release\bundle\nsis`. The first build takes several minutes and about 8 GB of disk.

## Project

| Read | For |
|---|---|
| [FEATURES.md](FEATURES.md) | Everything it can do today |
| [docs/HOW-IT-WORKS.md](docs/HOW-IT-WORKS.md) | Voice, Claude, control, resources, costs, limits |
| [ARCHITECTURE.md](ARCHITECTURE.md) | Code layout and design decisions |
| [BENCHMARKS.md](BENCHMARKS.md) | Measured results, including the missed targets |
| [CONTRIBUTING.md](CONTRIBUTING.md) | Developing, testing, sending changes |

[MIT licence](LICENSE). Included software is listed in [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt). The speech models are downloaded
separately under their own licences: Parakeet and WeSpeaker (CC BY 4.0), Nemotron (OpenMDW 1.1), Silero VAD (MIT). Claude and Claude Code are
products of Anthropic and need their own account.
