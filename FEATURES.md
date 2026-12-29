# Features

What works today. Anything planned or known to be weak is listed at the end, and measured numbers are in
[BENCHMARKS.md](BENCHMARKS.md).

## Getting started

- **Guided setup** connects a Claude or ChatGPT plan or an API key, downloads and verifies the voice models, tests your
  microphone and sets your shortcuts. Every step can be skipped and reopened later.

## Talking to it

- **From any app:** press `Ctrl+Alt+S` to start listening and again to stop, or switch to hold-to-talk in Settings. The app you
  are using keeps the keyboard. If the bar was hidden it appears, and leaves again when nothing is happening.
- **An orb, not a window.** It moves with your voice, opens into a small bar under the pointer and closes by itself. What Skyfall has to say appears in a card below it and leaves once you had time to read it.
- **Words appear as you speak, and commands run at once.** A short pause after "open YouTube" is enough. Say "open YouTube and then…" and YouTube opens while you are still talking, because it is
  clear and easily undone. The rest of the sentence goes on from there, to the AI if it needs one.
- **Actions, not chat:** a finished task shows a tick. Answers, questions and problems appear as text. Skyfall never speaks.
- **Everyday speech:** filler words, restarts ("open Chrome, no, Edge"), common mishearings, Hinglish and Devanagari.
- **A second model** checks unclear speech and can correct the first one; a command never runs twice because of it.
- **Interrupting:** a task freezes the moment a voice starts. Real words pause or replace it; a cough or a click lets it carry on.
- **Voice profile (optional):** with your consent, only your voice is accepted. Stored on this PC, deleted with one button.

## Doing things

- **On this PC, no model needed:** open apps, websites, files and folders; switch, snap, minimise and close windows; volume
  and media; typing, key presses, scrolling; file search in your user folder; several of these in one sentence.
- **With Claude or ChatGPT:** anything longer. The AI reads windows through Windows accessibility, takes a screenshot when it must, and acts
  through the same checked actions.
- **Pictures and recordings to keep or send:** "make a three second recording of this window", "take a screenshot of this chart". Up to a minute, without sound, with a red dot while it runs.
- **Show it something (off by default, not yet tried with a real camera):** hold it up and ask. After your yes and a short countdown the AI gets one still picture.
- **Four modes:** Ask answers, Guide points at the screen, Execute acts, Workflow repeats steps you saved.
- **Memory you can edit:** aliases, websites, vocabulary, corrections, preferences and workflows.

## Staying in control

- **Take over any time:** touch the mouse or keyboard and Skyfall lets go; it carries on a second after you stop.
- **Emergency stop** (`Ctrl+Alt+Backspace`) runs on its own thread and works when the rest of Skyfall is stuck.
- Pause, resume and stop by button or voice. Approval before sending, buying, deleting for good and similar actions, with
  the full text shown before it is typed anywhere it could be sent.
- Asked where something is, Skyfall moves the view in on it for about two seconds and comes back; its pointer and a label stay there. Any
  mouse or key press of yours ends the movement. With "Animation effects" off in Windows, or a private app in sight, it only dims the rest.
- Marks that show you where to click stay until the window changes, at most two minutes.
- Private apps are blacked out of screenshots; blocked apps are never touched. A log lists every action.
- **Shortcuts are checked before they are saved:** against each other, Windows, common in-app keys and other running apps.

## The app

- A floating bar that grows into the conversation: each request with its own steps, replies and timing.
- Light and dark, multiple monitors and scaling, keyboard use throughout, reduced motion, high contrast.
- Tray icon that shows when the microphone is on. Diagnostics with live response times.

## Not there yet

- The installer is not code-signed, so Windows shows a warning.
- The interface is in English only.
- Echo cancellation depends on the PC's audio driver. Without it, talking over loud speakers is often missed.
- Risky buttons are recognised mainly by their English names.
- Elevated windows cannot be controlled, because Skyfall does not run as administrator.
