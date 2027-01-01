<img src="app/icons/icon.png" width="96" alt="">

# Skyjet

**Tell your Windows PC what to do, by voice or text, and it does it in your real apps.**

Everyday commands ("open Calculator", "volume 30", "snap this left") run on your PC in milliseconds, offline and free. Longer
tasks ("find last month's invoices and put them in one folder") go to the AI you choose (Claude, ChatGPT, Gemini, Grok or a model on your own PC), which works through a small set of checked actions
that you can watch, approve and stop.

![The orb at rest, while it listens, and at work on a task](docs/screens/bar.png)
![Asked where something is, Skyjet moves the view in on it](docs/screens/point.png)

> Skyjet is young software that clicks and types on a real computer. Watch it when something matters, and remember the emergency
> stop: `Ctrl+Alt+Backspace`.

## Install

1. Download `Skyjet_…_x64-setup.exe` from the [latest release](../../releases/latest) and open it. It does not need administrator
   rights.
2. Windows may say **"Windows protected your PC"**, because the installer is not signed with a paid certificate. Compare its
   SHA-256 with `SHA256SUMS.txt` on the release page, then choose **More info**, **Run anyway**.
3. Skyjet opens its setup, which takes you through everything below.

**You need** Windows 11 on an x64 PC, 8 GB of memory (16 GB is better), 2.5 GB of free disk while setting up, and a microphone if you want voice. Windows 10
is untested.

### What setup does

1. **Listening:** on this PC, which downloads the speech models once (515 MB, plus 475 MB for unclear speech, Hindi and Hinglish), or with Google Gemini and a key of yours. You choose what you speak: English, alone or with Hindi, Spanish, French, German, Italian, Portuguese, Dutch, Polish, Russian or Ukrainian. You can practise here, and nothing you say is carried out.
2. **AI:** connects a Claude or ChatGPT account, an API key (Claude, ChatGPT, Gemini, Grok) or a model on this PC, if you want one. How careful Skyjet is before risky steps is in Settings, Privacy.
3. **Extension:** makes Skyjet faster in your browser, if you want it.

At the end you say "open YouTube" and it opens.

You can skip it: everything in it is also in Settings, under Voice, AI and Privacy.

### Connecting an AI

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

## Use

| To do this | Use |
|---|---|
| Talk from any app | `Ctrl+Alt+S`: press on and off, or hold (you choose) |
| Show or hide the orb | `Ctrl+Alt+Space` |
| **Stop everything** | `Ctrl+Alt+Backspace`, or `Esc` twice while it works |
| Interrupt by voice | Just speak. "Stop", "wait" and "ruko" act on their own |
| Microphone, pause, settings | Point at the orb. The buttons leave again 2.5 s after the pointer does |
| Type instead | Turn on "Text box" in Settings, General |
| Have it point before it presses | Set "Speed" there to Careful |
| Tell it how you like things done | "Custom instructions" in Settings, Memory. They go with every task |
| Teach it a phrase | Say "when I say *good night*, mute the sound" and confirm, or use Settings, Memory |
| Find a picture or recording it made | Pictures\Skyjet and Videos\Skyjet. OneDrive uploads them if it looks after those folders |
| Quit | Right-click the tray icon |

If another app already uses the talk keys, Skyjet picks free ones and tells you. Things to try: "open Notepad and type hello",
"Chrome kholo", "work out 47 times 89 in Calculator", "what is on my screen?"

![An answer, a question before a risky step, and a choice when it is not sure what you mean](docs/screens/panel.png)
![Home, with a box to type or talk and what Skyjet did last](docs/screens/home.png)
![The first page of setup](docs/screens/setup.png)

## What stays on your PC

| Part | Where it runs | Needs |
|---|---|---|
| Everyday commands, memory, settings | Your PC | Nothing |
| Speech recognition | Your PC. Audio is never saved, and never sent unless you choose a ChatGPT plan, which also listens, or switch on "Listen with Google Gemini" | One download |
| Listen with Google Gemini (Settings, AI; optional, off) | Your voice goes to Google Gemini, which understands Hindi, Hinglish and English and does quick things at once | Your own Gemini key, separate from every plan above. Free keys let Google use what it hears; paid ones cost about 0.4 US cents per spoken command, more with people talking nearby. Daily limit |
| Longer tasks | The AI you chose: Anthropic, OpenAI, Google or xAI over the internet, or a model on this PC. It receives your words, the window text the AI reads, screenshots it asks for and, if you switch the camera on, pictures of what you hold up | A plan or an API key |

There is no Skyjet account, server or telemetry. You can switch screenshots off, black out private apps and block others completely.
[How it works](docs/HOW-IT-WORKS.md) explains every part, what it costs and where it falls short. [SECURITY.md](SECURITY.md) explains the protections.

## If something goes wrong

| Problem | Try this |
|---|---|
| "Claude Code is not signed in" | Settings, AI, **Connect Claude**. The page updates by itself after you sign in |
| Claude Code or Codex was installed but is not found | Open another page in Settings and come back to AI. If it stays that way, restart Skyjet |
| "Your plan's allowance is used up" | Wait for the reset time shown there, select another provider, or allow paid credits |
| Voice is off | Settings, Voice shows what is missing. A stopped download continues where it left off |
| The download fails | Your network may block `github.com`. Developers can run `scripts\get-models.ps1` elsewhere and copy the folder to `%LOCALAPPDATA%\app.skyfall.desktop\models` |
| It does not hear me | Choose the right microphone in Settings, Voice. Check Windows Settings, Privacy & security, Microphone, "Let desktop apps access your microphone" |
| It reacts to other people or a video | Choose hold to talk in Settings, Shortcuts, or press "Teach my voice" in Settings, Voice and read 12 short lines |
| A shortcut does nothing | Settings, Shortcuts says which one is taken |
| It cannot click in one window | That app runs as administrator. Windows does not let normal apps control it |
| It uses a lot of memory | Turn off the second recognition pass in Settings, Voice. This saves about 700 MB for as long as that model is loaded: from the first unclear phrase until five minutes after the last one |
| Anything else | Look in `%LOCALAPPDATA%\app.skyfall.desktop\skyfall.log`, then [open an issue](../../issues). Remove private details first |

**Uninstall** from Windows Settings, Apps. Your settings and models stay in `%LOCALAPPDATA%\app.skyfall.desktop`, unless you tick
**Delete the application data**.
If you saved an API key or a voice profile, delete it in Settings first: those are kept elsewhere.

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

## Project

| Read | For |
|---|---|
| [FEATURES.md](FEATURES.md) | Everything it can do today |
| [docs/HOW-IT-WORKS.md](docs/HOW-IT-WORKS.md) | Voice, Claude, control, resources, costs, limits |
| [ARCHITECTURE.md](ARCHITECTURE.md) | Code layout and design decisions |
| [BENCHMARKS.md](BENCHMARKS.md) | Measured results, including the missed targets |
| [docs/COMPARISON.md](docs/COMPARISON.md) | Point by point against ChatGPT Skydive |
| [CONTRIBUTING.md](CONTRIBUTING.md) | Developing, testing, sending changes |

[MIT licence](LICENSE). Included software is listed in [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt). The speech models are downloaded
separately under their own licences: Parakeet and WeSpeaker (CC BY 4.0), Nemotron (OpenMDW 1.1), Silero VAD (MIT). Claude and Claude Code are
products of Anthropic; ChatGPT and Codex are products of OpenAI. They need their own accounts.
