# Architecture

## Shape

One process, `skyfall.exe`, plus a Claude Code or Codex child process while the AI is needed. Which one depends on the
provider chosen in Settings.

```
 mic ─► skyfall-voice ─► VoiceEvent ─┐
                                     ▼
 text ──────────────────────────► runtime ──► skyfall-brain (Tier 1 + 2, local)
                                     │              │ Escalate
                                     │              ▼
                                     │         Claude Code / Codex ─stdio MCP─► skyfall.exe --mcp
                                     │                                             │ named pipe
                                     ▼                                             ▼
                              policy::judge ◄───────────────── every tool call ────┘
                                     │ allow / approved
                                     ▼
                              Permit::check ─► skyfall-win ─► Windows
                                     ▲
              emergency-stop thread ─┘ (own OS thread, own hotkey, no locks)
```

| Crate | Owns |
|---|---|
| `skyfall-core` | Types, the stop gate, the permission policy, task states, metrics. No OS calls. |
| `skyfall-brain` | Local intent resolution, speech correction, SQLite memory. |
| `skyfall-voice` | WASAPI capture, voice detection, recognition while you speak, barge-in, optional listening through Gemini. |
| `skyfall-win` | App discovery, windows, input, UI Automation, screen capture, recording, camera, volume, media, files. |
| `app` (Tauri) | Runtime, Claude integration, MCP server, Gmail, Calendar and WhatsApp Business connections, tray, shortcuts, windows. |
| `ui` (React) | Orb, answers, setup, settings, and the overlay that points and draws. |

## Decisions

- **One gate.** Every state change goes through `policy::judge`, then `Permit::check` immediately before each input
  event. Cancelling bumps one atomic counter, which invalidates all outstanding work, so a late result cannot act.
- **Policy is code, not a prompt.** Text on a page can fool a model; it cannot change `judge`. Target lookup happens
  just before the action and is repeated after an approval.
- **No shell action exists.** Claude Code runs with its built-in tools switched off and only Skyfall's MCP server.
- **UI Automation first, pixels last.** UI Automation also exposes page content in Chromium browsers, so web pages are
  controlled as elements through the same gate. A separate Playwright server would bypass the gate.
- **Accurate recogniser, run early and often.** The primary model re-decodes the growing sentence about every 100 ms.
  On this laptop that gave earlier and far more accurate words than the true streaming models that were tried. A second
  model that knows Hindi checks doubtful sentences; the runtime waits for it only when the first reading is not already
  a local command, and acts on an utterance once.
- **Freeze first, decide after.** The start of any voice silently freezes the running task. Words turn that into an
  interruption; a cough or a rejected sound lets the task continue. After three needless freezes within 20 s
  (a television, a crowded room) Skyfall waits for words before it freezes again.
- **The AI sees the front window without asking.** `skyfall-win` follows the front window through UI Automation events and
  keeps its controls under lasting ids. The first message to the AI carries them, and each result carries only what
  changed, which saves a round trip on most steps. It stops 30 s after the last question. Private apps are never read.
- **Web pages through an extension, if there is one.** Browsers describe a page to UI Automation late after scrolling. The extension in
  `extension/` reads it in the page and sends it over native messaging and a named pipe (`skyfall-win/src/web.rs`), into the same rows with the
  same kind of ids, so rules and prompts know no difference. It only reads after `look`. If it is silent for 0.3 s, UI Automation answers.
  Windows still makes the press, since pages trust only that; the page stops one that would land on another element.
- **Judged again at the last moment.** If time passed since the target was looked up, or a control was read anew, the
  target is looked up and judged once more right before the input. If it is something else now, the step is refused.
- **Enter is a decision.** A line break or Enter sends, submits or starts programs in most places, so the AI may press it
  without a question only where it is known to be harmless.
- **The hand on the mouse wins.** Raw input tells real input from Skyfall's own. Touching the mouse or keyboard pauses the AI
  at once, and it goes on from the current screen a second after the last touch.
- **Text only.** Skyfall never speaks. A finished task shows a tick; words appear only for answers, questions and problems.
- **Synchronous desktop trait.** Windows calls block, so they run on worker threads and never on audio or UI threads.

## Known limits

- An unelevated process cannot control elevated windows, the UAC prompt or the lock screen (Windows UIPI).
- Risk detection for clicks relies on accessible names. Unnamed controls ask instead of assuming.
- UI Automation can hang on a hung app; calls carry timeouts.
- AI steps take about a second each, not milliseconds. Tier 1 exists so that common commands never wait for them.

## Reference projects

Studied, no code copied: [OpenSky](https://github.com/saadkamal/opensky) (MIT) and
[OpenSkyDrive](https://github.com/OpenSkyDrive/openskydrive) (MIT/Apache-2.0).

Adopted ideas: early decoding with no side effects before it is safe; endpoint delay that depends on whether the
command could continue; sound holds the next step while words cancel; turn counters on every result; re-checking
the target after approval; integrity-level checks before input.

Different here: neural instead of energy voice detection; a second Hindi-capable model for doubtful sentences; echo handling; fuzzy and phonetic local commands; editable fields through UI Automation.
