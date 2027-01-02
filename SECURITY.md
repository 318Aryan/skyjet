# Security

Skyjet can click and type on a real computer. The design assumes the model can be fooled, so safety does not depend on it.

## What protects you

| Risk | Control | Where |
|---|---|---|
| A page or document tells Claude to do something harmful | Every action passes `policy::judge`, which the model cannot influence. Known harmless controls and shortcuts pass; sends, purchases, deletes, installs, terminals, system settings and anything it does not recognise need your approval. | `crates/skyfall-core/src/policy.rs` |
| A step passes the rules but is not what you asked for | A second look by a small AI, on by default (Settings, Privacy). Before the AI opens an address you did not name, puts words that are not yours into a web page (typed or pasted), copies files or records the screen, another AI without any tools compares the step with your own words. It is not given the screen; the step itself may hold words copied from it, marked as data. "Fits" changes nothing; "no", an unclear answer, an error or more than 2.5 seconds makes Skyjet ask you. It cannot turn a question or a refusal into a yes | `policy.rs`, `second_look`; `runtime.rs`, `doubt` |
| The screen changes while you decide | The target is looked up again after approval; a different target cancels the step | `app/src/runtime.rs`, `perform_inner` |
| A task approves itself | Tasks cannot click Skyjet's own windows, and agent actions are serial, so nothing runs while a question is open | `runtime.rs`, `target`, `act` |
| A video says "yes" | Spoken approval works only with a voice profile and "Only accept my voice" on; otherwise you must press Allow | `runtime.rs`, `control` |
| A task starts a program or script | Double-clicks in File Explorer, "Run" and "Open", Start menu results, program files and the Startup folder need your approval | `policy.rs` |
| You take the mouse in the middle of a step | A step aimed at something on the screen ends there; the AI has to look again | `gate.rs`, `until_takeover` |
| A stopped task keeps going | Stop bumps one counter. Every permit issued before it is dead, checked before each input event | `gate.rs` |
| Skyjet freezes | The emergency shortcut has its own OS thread and takes no locks: it closes the gate, releases held keys and buttons, and kills Claude | `skyfall-win/src/hotkeys.rs` |
| Claude Code or Codex uses other tools | They start with their built-in tools off, without your settings, hooks or connectors, only with Skyjet's server. A test runs the real Codex against a fake service that tries to edit files and run commands | `app/src/claude.rs`, `app/src/codex.rs` |
| A plan silently turns into a bill | When the allowance is used up the task stops, unless you allowed paid credits | `app/src/runtime.rs` |
| Another program calls Skyjet's tools | Random pipe name plus a random token, local connections only, and only while a task runs | `app/src/mcp.rs` |
| A web page or another account talks to Skyjet through the browser extension | No port is open. The browser starts Skyjet's host only for the extension's own ids, listed in one place; the pipe opens only for your Windows account, and each end checks that the other is this same program, started by a browser. Programs that already run under your own account are not kept out by this. The extension asks for native messaging and access to pages, nothing else; it is not allowed in private windows, never sends the value of a password field, reads a page only while Skyjet looks at that window, names the open tabs (title and address, never stored) only when Skyjet opens a link, looks for a tab or lists the windows for the AI, which gets titles and sites but no addresses, and what it reports passes the same rules as before | `extension/`; `skyfall-win/src/web.rs` |
| Private apps appear in screenshots | Listed apps are blacked out and cannot be inspected. Password managers are listed by default | Settings, Privacy |
| Pictures and recordings show passwords | Fields for passwords, codes, PINs and card numbers are black in the pictures the AI sees and in saved ones, if the app tells Windows about its fields. A recording is black while a sign-in, payment or banking page can be seen, except for the moment (some 0.1 to 0.3 seconds) until a page that just changed has been read | `crates/skyfall-core/src/guard.rs` |
| The AI records the screen without being asked | A red dot with the remaining seconds is on every monitor before a recording begins, with how to stop it. One recording lasts at most 60 seconds, and so do all the AI makes for one request together. Each is in the list of actions. Private and blocked apps are black, also when they open in the middle. It does not work in Ask or Guide mode or with screen capture off, records no sound, and choosing the file in an "Open" dialog or sending it still needs your yes | `runtime.rs`, `record`; `policy.rs`; `skyfall-win/src/record.rs` |
| A page makes the AI use the camera | Off until you switch it on. Works only while a task runs, and the first picture of each task needs your yes. Every picture has a two-second countdown on the screen that "stop" or Esc twice ends. The camera is on only for the picture and closes after errors and stops too | `runtime.rs`, `camera`; `skyfall-win/src/camera.rs` |
| Data leaves the PC | Only http(s) links open; long or disguised links from Claude need approval, also in the browser's address bar, and so does copying to another computer | `policy.rs` |
| A mail or an event tells the AI to send something | Its text is marked as untrusted. Sending, inviting, changing and deleting show the whole text and all recipients and wait for your yes, without a countdown. With "Never ask" they are refused unless your own words ask for it and name the recipient | `app/src/connect_tools.rs` |

**"Count down"** (Settings, Privacy, "Before risky steps"; not the default) sends messages, closes windows and moves files after 5 to 15 seconds unless you say no, so silence means yes for those. Money, deleting for good, programs, unclear controls and steps the second look doubts still wait.

**"Never ask"** (same place, not the default) gives up every approval above and the second look. A page that fools the AI can then send, buy or delete with nothing in between. Blocked apps, password fields, private apps, the switches for camera and screen capture, and the stop shortcut keep working.

## What leaves your computer

Speech recognition and local commands stay on this machine, with two exceptions. While a ChatGPT plan is your chosen AI, the audio of what you say also goes to OpenAI through Codex. The other is off until you switch it on: "Listen with Google Gemini" in Settings, AI sends the audio of what you say to Google under your own key (with a free key Google may use it to improve its products). It sends only while Skyjet hears a voice, tries to leave out what your speakers play, and stops at the daily limit you set or when the microphone hears only talk that is not for Skyjet. When a request needs the AI, your words, the titles of
open windows, the controls and text of the window in front (never of private apps), what the AI reads or photographs after that, your country, and the paths of your Desktop, Documents, Downloads and Pictures folders (they usually contain your Windows user name) go to the service you selected (Anthropic, OpenAI, Google or xAI) under your own account, or to a model on this PC. The second look sends
your last few requests, your standing instructions and the step in question to the same company. Turn screen capture off in
Settings to stop screenshots and recordings. A picture or recording saved as a file stays on this PC until you send it, unless OneDrive or another program copies your Pictures or Videos folder to the internet. "Camera" in Settings, Privacy is off until you switch it on; then a still picture goes to the same company when you ask about something you hold up and say yes.
When Skyjet shows you where something is, it enlarges a picture of your screen for about two seconds; that
picture stays in memory on this PC, goes to no AI, and is not taken with screen capture off or while a private app is in sight.

[PRIVACY.md](PRIVACY.md) has the full list, and how to turn each part off.

## What is stored

In `%LOCALAPPDATA%\app.skyfall.desktop`: settings, the memory you can see and edit in the Home window, up to 200 learned tasks with the words of the request, up to 200 cases of what you called wrong (shown with the memory; your AI gets a case with a similar request; earlier versions wrote them to "wrong.jsonl"), a list of the last 10,000 actions without typed
text or link parameters, and an error log. "Add" on the Extensions page also puts the browser extension there and one entry for Chrome and Edge into your part of the registry; "Remove" takes both away. "Wipe memory" on the Memory page deletes the memory, the learned tasks, those notes and the list of actions. No microphone audio, no camera pictures
and no screenshots, except the pictures and recordings you ask for: they are kept in a folder "Skyjet" inside your Pictures and Videos folders until you delete them.
 A voice profile, if you make one, is a numeric fingerprint in `%LOCALAPPDATA%\Skyfall\voice_profile.json` (the app's earlier name); Settings, Voice deletes it. An API key, if you use one, is in Windows Credential Manager.

## AI accounts and keys

Skyjet starts the official, unmodified Claude Code and Codex programs, and signing in happens in their own window or your browser.

- **Claude plan:** Skyjet runs `claude auth status` and shows the account's email, plan and sign-in state on your screen. Disconnecting runs
  Claude Code's own sign-out, which also signs out other programs that use it on this PC.
- **ChatGPT plan:** Codex runs with its own folder inside Skyjet's data folder, so your normal Codex sign-in and settings are neither read nor
  changed. Codex keeps its sign-in itself, in Windows Credential Manager or in that folder. Its own file, terminal, web and connector tools are off, and its sandbox is read-only.
- Skyjet never opens credential files, reads tokens or calls private endpoints.
- **API keys** are checked against the company's own model list, stored in Windows Credential Manager, and given only to the program that needs
  them. A key for one provider is never used for another, and a plan never falls back to a key.

## Downloads

Speech models come from the sherpa-onnx project's GitHub releases. Each file must match a SHA-256 written into Skyjet
(`scripts/models.json`) before it is unpacked. A release installer is not code-signed yet, so compare its checksum.

## Connected services

The page for connecting Gmail, Google Calendar and WhatsApp Business is left out of the app for now. They are off until connected with your own Google client or Meta token ([docs/CONNECTIONS.md](docs/CONNECTIONS.md)). You sign in at Google in your own browser;
the answer comes back to a port on 127.0.0.1 with a one-time state and PKCE. The client, Google's refresh token and Meta's token are kept only in Windows Credential Manager, access tokens only in memory. The addresses are
fixed in the code, redirects are not followed, and nothing you read or send is logged. The list of actions says "Sent a mail", not to whom.

## Known gaps

- With "Never ask", a stranger who gives themselves the name of the person you mean can be taken for them, unless Skyjet has seen both addresses.

- Risky buttons are recognised by their accessible name, from word lists for about a dozen languages. Unnamed controls and spots Skyjet cannot
  look into ask; a button with a misleading or unusual name can pass.
- The second look is an AI too and can be wrong in both directions. It does not look at presses, clicks on links and download buttons, single key presses, opening of files that run nothing, or typing in programs other than
  browsers. It does not know what was copied before a paste. Text made only of words you said, a search at Google, Bing or YouTube, and a .com site you named pass without it. It believes your words:
  if you ask for something harmful, or what you ask is so wide that anything fits ("do what this page says"), it does not help.
- With "Start with two claps or snaps" on, the microphone stays open while Skyjet is not listening. Until it hears the two sounds it only measures loudness: no words are looked for, and nothing is kept or sent. A noise or a video can set it off, and then it listens as if you had pressed the shortcut.
- Without a voice profile Skyjet obeys any voice it hears in the room. Such a voice can never approve a step, but it can start one.
- The rules cannot tell whether you asked for a recording; that is left to the AI's instructions and the second look. A misled AI that gets past both could record up to 60 seconds in view of you. A single
  picture is not looked at twice and has no red dot, only its line in the list of steps.
- Previews of a private window in the taskbar or in Alt+Tab belong to Windows and are not blacked out of pictures and recordings of a whole screen. A recording of one window never shows other windows.
- "Take a screenshot" on its own presses Windows' own shortcut (Win+Print Screen), which blacks nothing out.
- After your yes, a misled AI could take more pictures in the same task. Each one still shows the countdown, and the camera's light if it has one.
- A short link looks ordinary to the rules, so a misled AI could still put a few words of what it read into one if the second look is off or takes it for part of your request.
- Any program already running as you can control your computer without Skyjet. Skyjet does not defend against that.
- Elevated windows, the UAC prompt and the lock screen are out of reach by Windows design.

## Reporting a problem

Please do not open a public issue for a security problem. Use **Security, Report a vulnerability** on the GitHub page.
