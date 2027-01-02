<div align="center">

<img src="app/icons/icon.png" width="112" alt="The green Skyjet orb">

# Skyjet

**Say it. Watch your PC do it.**

An open-source, voice-first operator for Windows. It opens your apps, clicks the real buttons<br>and finishes the job in front of you, and you can stop it at any moment.

![Windows 11](https://img.shields.io/badge/Windows-11-1f8a4c?style=flat-square)
![Rust](https://img.shields.io/badge/Rust-2024-1f8a4c?style=flat-square&logo=rust&logoColor=white)
![Tauri 2](https://img.shields.io/badge/Tauri-2-1f8a4c?style=flat-square&logo=tauri&logoColor=white)
![React 19](https://img.shields.io/badge/React-19-1f8a4c?style=flat-square&logo=react&logoColor=white)
[![MIT licence](https://img.shields.io/badge/licence-MIT-1f8a4c?style=flat-square)](LICENSE)

[Install](#install) · [What it can do](#what-it-can-do) · [How it works](#how-it-works) · [Numbers](#measured-not-promised) · [Privacy](#what-stays-on-your-pc) · [Build](#build-from-source)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screens/demo-dark.webp">
  <img src="docs/screens/demo-light.webp" width="820" alt="Skyjet listens, opens Amazon and Flipkart, searches both for a mouse and says which one is cheaper">
</picture>

<sub>The app's own window, replayed with sample steps. The prices are from a real run on both sites, which took 21 seconds.</sub>

</div>

## Why Skyjet

- ⚡ **Simple things happen at once.** "Open YouTube", "volume 30" and "snap this left" run on your PC without any AI, and cost nothing. Skyjet understands a known command in under a millisecond.
- 🧠 **Long things go to the AI you already have.** Use your Claude or ChatGPT plan, a Gemini or Grok key, or a model on your own PC.
- 👀 **You see every step.** A pointer leaves the orb, goes to the real button and presses it. No hidden browser, no second desktop.
- 🛑 **You stay in charge.** Touch the mouse and it lets go. `Ctrl+Alt+Backspace` stops everything, even when the rest of Skyjet is stuck.
- 🔒 **Your voice can stay home.** Speech is recognised on your PC and never saved. There is no Skyjet account, server or telemetry.

> [!WARNING]
> Skyjet is young software that clicks and types on a real computer. Watch it when something matters.

## What it can do

| Say | What happens |
|---|---|
| "Open YouTube and search for lofi music" | It opens while you are still talking, then searches in the same tab |
| "No, the second one" | It knows what you mean and opens the other video |
| "Compare the price of the Logitech M185 on Amazon and Flipkart" | It looks at both and tells you which is cheaper |
| "Write an email to Andrew and ask if Thursday at one works" | It fills in the page. Before it sends, it asks you |
| "Convert this PDF to Word" | It makes the new file beside the old one and shows it. Word, Excel and PowerPoint files need Office on the PC |
| "Where do I export this?" | It moves the view in on the button and points at it |
| "Ouvre YouTube et cherche du jazz" | You can speak English, Spanish, French, German, Italian, Portuguese, Dutch, Polish, Russian, Ukrainian or Hindi. The newer ones are not yet tried with native speakers |
| "When I say *good night*, mute the sound" | It learns your own commands |
| "That was wrong" | It remembers the mistake and does not repeat it by itself |

When the AI has done a task well, Skyjet learns the steps and next time does them itself, also when you word it differently.

![The orb at rest, while it listens, and at work on a task](docs/screens/bar.png)

![It answers in text, asks before risky steps, and lets you choose when it is not sure](docs/screens/panel.png)

Ask where something is, and it shows you:

![Skyjet dims the page and points at the Export button](docs/screens/point.png)

[Everything it can do today, and what it cannot](FEATURES.md)

## How it works

```mermaid
flowchart LR
    A(["🎙️ You speak or type"]) --> B["Speech to text"]
    B --> C{"Known command?"}
    C -- "yes, no AI" --> G
    C -- "no" --> D["The AI you chose"]
    D -- "one step at a time" --> G["Safety rules<br>allow · ask you · refuse"]
    G --> W["Your real Windows apps"]
    W -- "what changed" --> D
    S(["🛑 Emergency stop"]) -.-> G
```

Every step, from any source, passes the same fixed rules before Windows is told to act. The AI cannot run commands or scripts, type into password fields or press Skyjet's own approval button. [The full explanation](docs/HOW-IT-WORKS.md)

## Measured, not promised

On one ordinary laptop.

| What | Result |
|---|---|
| Understanding a known command | **0.4 ms** |
| Starting an action | **6 ms** |
| Emergency stop | **31 ms** |
| First words recognised, in English | **264 ms** after you start |
| 40 everyday tasks with Claude | **38 right**, 6.0 s on average |
| The same 40 tasks with ChatGPT | **36 right**, 5.7 s on average |

These are small samples from several builds. [BENCHMARKS.md](BENCHMARKS.md) has the details and the targets that were missed. [The comparison with ChatGPT Skydive](docs/COMPARISON.md) starts with where Skyjet is behind.

## Install

1. Get `Skyjet_…_x64-setup.exe` from [Releases](../../releases) and open it. It does not need administrator rights. You can also [build it yourself](#build-from-source) with one command.
2. Windows may say **"Windows protected your PC"**, because the installer is not signed with a paid certificate. Compare its SHA-256 with `SHA256SUMS.txt` on the release page, then choose **More info**, **Run anyway**. If there is no such button, Smart App Control is on and Skyjet cannot be installed; we do not advise switching it off for this.
3. Skyjet opens its setup: how it **listens**, which **AI** it uses and, if you want it, the browser **extension**. Then you say "open YouTube" and it opens.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screens/setup-dark.png">
  <img src="docs/screens/setup.png" width="640" alt="The first step of setup: listen on this PC or with Google Gemini">
</picture>

**You need** Windows 11 on an x64 PC, 8 GB of memory (16 GB is better), 2.5 GB of free disk while setting up, and a microphone if you want voice. Windows 10 (22H2) should work, but nobody has tried it yet. A Mac version is being built and cannot be downloaded yet. Listening on this PC downloads the speech models once (515 MB, plus 34 MB for unclear speech and Hindi).

<details>
<summary><b>Which AI can I use, and who pays?</b></summary>

Open **Settings, AI** (setup offers the same), connect one or more, and select the one to use. Skyjet never switches by itself.

| Choice | How you connect | Who pays for what |
|---|---|---|
| Claude plan | **Connect Claude**: signs you in through Anthropic's own [Claude Code](https://code.claude.com), unmodified | Included in a paid Claude plan, within its limits |
| ChatGPT plan | **Connect ChatGPT**: signs you in in your browser through OpenAI's own [Codex](https://developers.openai.com/codex), unmodified | Included in ChatGPT plans, within their limits |
| Anthropic API key | Paste a key from the [Claude Console](https://platform.claude.com/settings/keys) | Not part of any plan: billed by Anthropic for what you use. The [monthly API credits](https://platform.claude.com/docs/en/about-claude/api-credits-for-subscribers) of Max, Ultra and Team plans do not cover Claude Code, which Skyjet uses, so do not count on them |
| OpenAI API key | Paste a key from the [OpenAI platform](https://platform.openai.com/api-keys) | Not part of any plan: billed by OpenAI for what you use |
| Gemini or Grok API key | Paste a key from [Google AI Studio](https://aistudio.google.com/apikey) or the [xAI console](https://console.x.ai) | Billed by Google or xAI for what you use. New, and tried only against a stand-in for these services |
| A model on this PC | Start [Ollama](https://ollama.com) or LM Studio with a model that can use tools | Free. Small models are slow and often get longer tasks wrong |

An Anthropic or OpenAI key needs Claude Code or Codex too. When you connect a plan, Skyjet installs the program; with a key, the page links to it.

The page shows the account, how much of a plan's allowance is used, when it resets, and the last limit message. When an allowance runs
out, Skyjet stops and tells you. It goes on with paid credits, which cost extra, only if you switch that on.

**What the companies allow.** This is our reading, not legal advice:

- [Anthropic](https://code.claude.com/docs/en/legal-and-compliance) lets products run the unmodified Claude Code when each person signs in with
  their own account through Anthropic's own sign-in, under its commercial terms. It tells developers to use API keys, does not let other apps offer their own Claude
  sign-in, and describes plan sign-in as meant for ordinary, individual use.
- [OpenAI](https://learn.chatgpt.com/docs/app-server) lets local and open-source apps that already use ChatGPT sign-in through Codex go on using it, and
  recommends its newer "Sign in with ChatGPT", which Skyjet does not use yet. It has never allowed the Codex way in commercial or hosted
  services: if you build one from Skyjet, remove that option.

Skyjet never sees your passwords, or the sign-in tokens of Claude and ChatGPT. It is an independent project, not made or endorsed by Anthropic or OpenAI.

</details>

## Use

| To do this | Use |
|---|---|
| Talk from any app | `Ctrl+Alt+S`: press on and off, or hold (you choose) |
| Show or hide the orb | `Ctrl+Alt+Space` |
| **Stop everything** | `Ctrl+Alt+Backspace`, or `Esc` twice while it works |
| Interrupt by voice | Just speak. "Stop" and "wait" act on their own |
| Microphone, pause, settings | Point at the orb. The buttons leave again 2.5 s after the pointer does |
| Type instead | Turn on "Text box" in Settings, General |
| Have it point before it presses | Set "Speed" there to Careful |
| Tell it how you like things done | "Custom instructions" in Settings, Memory. They go with every task |
| Teach it a phrase | Say "when I say *good night*, mute the sound" and confirm, or use Settings, Memory |
| Find a picture or recording it made | Pictures\Skyjet and Videos\Skyjet. OneDrive uploads them if it looks after those folders |
| Quit | Right-click the tray icon |

If another app already uses the talk keys, Skyjet picks free ones and tells you. Things to try: "open Notepad and type hello",
"work out 47 times 89 in Calculator", "what is on my screen?"

<details>
<summary><b>If something goes wrong</b></summary>

| Problem | Try this |
|---|---|
| "Claude Code is not signed in" | Settings, AI, **Connect Claude**. The page updates by itself after you sign in |
| Claude Code or Codex was installed but is not found | Open another page in Settings and come back to AI. If it stays that way, restart Skyjet |
| "Your plan's allowance is used up" | Wait for the reset time shown there, select another provider, or allow paid credits |
| Voice is off | Settings, Voice shows what is missing. A stopped download continues where it left off |
| The download fails | Your network may block `github.com` or `huggingface.co`. Developers can run `scripts\get-models.ps1` elsewhere and copy the folder to `%LOCALAPPDATA%\app.skyfall.desktop\models` |
| It does not hear me | Choose the right microphone in Settings, Voice. Check Windows Settings, Privacy & security, Microphone, "Let desktop apps access your microphone" |
| It reacts to other people or a video | Choose hold to talk in Settings, Shortcuts, or press "Teach my voice" in Settings, Voice and read 12 short lines |
| A shortcut does nothing | Settings, Shortcuts says which one is taken |
| It cannot click in one window | That app runs as administrator. Windows does not let normal apps control it |
| It uses a lot of memory | Turn off the second recognition pass in Settings, Voice. This saves about 100 MB. Without voice Skyjet uses about 0.7 GB less |
| Anything else | Look in `%LOCALAPPDATA%\app.skyfall.desktop\skyfall.log`, then [open an issue](../../issues). Remove private details first |

**Uninstall** from Windows Settings, Apps. Your settings and models stay in `%LOCALAPPDATA%\app.skyfall.desktop`, unless you tick
**Delete the application data**.
First delete saved API keys, the ChatGPT sign-in and your voice profile in Settings, and press Remove on the Extensions page: those are kept elsewhere.

</details>

## What stays on your PC

| Part | Where it runs | Needs |
|---|---|---|
| Everyday commands, memory, settings | Your PC | Nothing |
| Speech recognition | Your PC. Audio is never saved, and never sent unless you choose a ChatGPT plan, which also listens, or switch on "Listen with Google Gemini" | One download |
| Listen with Google Gemini (Settings, AI; optional, off) | Your voice goes to Google Gemini, which is better when you mix languages and does quick things at once | Your own Gemini key, separate from every plan above. Free keys let Google use what it hears; paid ones cost about 0.4 US cents per spoken command, more with people talking nearby. Daily limit |
| Longer tasks | The AI you chose: Anthropic, OpenAI, Google or xAI over the internet, or a model on this PC. It receives your words, the titles of open windows, the window text the AI reads, screenshots it asks for and, if you switch the camera on, pictures of what you hold up | A plan or an API key |

There is no Skyjet account, server or telemetry. [PRIVACY.md](PRIVACY.md) lists everything that leaves your PC, and how to turn it off. You can switch screenshots off, black out private apps and block others completely.
[How it works](docs/HOW-IT-WORKS.md) explains every part, what it costs and where it falls short. [SECURITY.md](SECURITY.md) explains the protections.

## Build from source

Install these once:

```powershell
winget install Rustlang.Rustup OpenJS.NodeJS.LTS Git.Git pnpm.pnpm
winget install Microsoft.VisualStudio.2022.BuildTools --override "--passive --wait --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
```

Open a new terminal, so that it finds them. Get the code with the address under **Code** on the GitHub page, then build:

```powershell
git clone <address> skyjet
cd skyjet
powershell -ExecutionPolicy Bypass -File scripts\build.ps1
```

It checks the tools, then writes the installer to `target\release\bundle\nsis`. The first build takes about ten minutes and 5 GB of disk.

## Read more

| Read | For |
|---|---|
| [FEATURES.md](FEATURES.md) | Everything it can do today |
| [docs/HOW-IT-WORKS.md](docs/HOW-IT-WORKS.md) | Voice, Claude, control, resources, costs, limits |
| [ARCHITECTURE.md](ARCHITECTURE.md) | Code layout and design decisions |
| [BENCHMARKS.md](BENCHMARKS.md) | Measured results, including the missed targets |
| [docs/COMPARISON.md](docs/COMPARISON.md) | Point by point against ChatGPT Skydive |
| [PRIVACY.md](PRIVACY.md) | What leaves your PC, what is stored, how to delete it |
| [CONTRIBUTING.md](CONTRIBUTING.md) | Developing, testing, sending changes |

Found a bug or have an idea? [Open an issue](../../issues). Want to help? Start with [CONTRIBUTING.md](CONTRIBUTING.md).

## Code signing policy

Releases are not signed yet. [Code signing policy](CODE_SIGNING.md)

## Licence

[MIT licence](LICENSE). Included software is listed in [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt). The speech models are downloaded
separately under their own licences: Parakeet and WeSpeaker (CC BY 4.0), TinyASR (Apache 2.0), Silero VAD (MIT). Claude and Claude Code are
products of Anthropic; ChatGPT and Codex are products of OpenAI. They need their own accounts.
