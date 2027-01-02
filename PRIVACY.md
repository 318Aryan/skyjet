# Privacy

This page is for Skyjet 0.1.0. It says what leaves your PC, who gets it, when, and how to turn it off.

**In short:** Skyjet has no account, no server and no telemetry of its own. Its makers receive nothing. Until you connect an AI or switch on listening with Google, no words, sound or screen content go to either.
Once you do, that company gets what it needs for your requests, under your own account or key.

## What leaves your PC

| What | To whom | When | How to turn it off |
|---|---|---|---|
| Your request and what is on the screen (the full list is below) | The AI you chose: Anthropic, OpenAI, Google or xAI | When Skyjet does not know a command itself. While the microphone is on, this can include talk it took for a request, and the start of a sentence before you finish it | Settings, AI: disconnect, or choose a model on this PC |
| The sound of your voice | OpenAI | While a ChatGPT plan is your chosen AI and Skyjet hears speech. The connection opens when you switch the microphone on, and carries silence until somebody speaks | Settings, AI: choose anything else. An OpenAI key does not do this |
| The sound of your voice, and the language you chose | Google | Only with "Listen with Google Gemini" on, while Skyjet hears speech. Off at first. It stops at the daily limit you set | The same switch in Settings, AI |
| One picture from the camera | The AI you chose | Only with "Camera" on, after your yes in each task. Off at first | Settings, Privacy, "Camera" |
| An API key | The company it belongs to | When you save it, when Skyjet asks for the list of models, and with every request | Settings, AI: remove the key |
| A download of the speech models | GitHub | When you press Download. GitHub sees your internet address, as with any download | Do not download them. Typing still works |
| A download of Claude Code or Codex | Microsoft's package service, and Anthropic or OpenAI | When you connect a plan and the program is missing | Use a key for Gemini or Grok, or a model on this PC |
| A download of Microsoft Edge WebView2 | Microsoft | While installing, only if Windows does not have it yet | It is needed to show Skyjet's windows |
| Searches and pages | The website | When you ask for it. They open in your own browser, as if you had typed them | |

With a model on this PC (Ollama or LM Studio), Skyjet sends your requests and the screen only to that program, on the same PC.

The code can also talk to Gmail, Google Calendar and WhatsApp Business, but this version has no page to connect them, so nothing goes there.

### What the AI gets with a request

- Your words, and your last few requests when they matter. Your custom instructions.
- The names and titles of up to 15 open windows, and the text and controls of the window in front.
- Your country as set in Windows, and where your Desktop, Documents, Downloads and Pictures folders are. Those paths usually contain your Windows user name.
- Your notes about earlier mistakes with a similar request.
- What it asks for while it works: the text of another window or a whole page, selected text, names of apps and files, the titles and sites of other browser tabs, and screenshots.

For some steps, a second request to the same company checks that the step fits your words. It gets your last few requests, your custom instructions and the step. It is the switch "Second look" in Settings, Privacy.

### What is held back

- Windows of apps listed under "Private apps" or "Blocked apps" are not read or listed, and are black in screenshots. Password managers are listed at first.
- Password fields, and fields Skyjet recognises as being for codes, PINs and card numbers. An app that does not tell Windows about its fields can defeat this.
- "Screen capture" off in Settings, Privacy means no screenshots. The text of windows is still sent.
- If you made a voice profile, speech that is clearly from someone else is left out. Skyjet also tries to leave out what your speakers play. Neither is perfect, and sound that was already sent cannot be taken back.

### Other programs and their rules

Skyjet uses these under your account. What they keep, and whether they learn from it, is up to them and your settings there.

- **Anthropic:** [privacy policy](https://www.anthropic.com/legal/privacy), [Claude Code's data use](https://code.claude.com/docs/en/data-usage). Claude Code also sends Anthropic its own usage numbers and error reports. Skyjet does not turn that off. Set the Windows environment variable `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC` to `1` and restart Skyjet to stop it.
- **OpenAI:** [privacy policy](https://openai.com/policies/privacy-policy/). Skyjet starts Codex with its analytics switched off.
- **Google:** [Gemini API terms](https://ai.google.dev/gemini-api/terms). With a free key, Google may use what you send to improve its products.
- **xAI:** [privacy policy](https://x.ai/legal/privacy-policy).
- **Microsoft:** WebView2 is a part of Windows made by Microsoft, under [its privacy statement](https://privacy.microsoft.com/privacystatement).

## The browser extension

It is optional. It gives the page in front, and the titles and addresses of open tabs, only to the Skyjet app on the same PC. It sends nothing over the internet, stores nothing, does not pass on password fields and does not run in private windows.
What the app does with a page is described above. Without the extension, Skyjet reads pages through Windows, in private windows too, unless the browser is a private app.

## What is stored on your PC

| What | Where | How to delete it |
|---|---|---|
| Settings and custom instructions | `%LOCALAPPDATA%\app.skyfall.desktop\skyfall.db` | Uninstall with "Delete the application data" |
| What Skyjet remembers: your own words and websites, rules, workflows, scheduled tasks with their times, up to 200 learned tasks and up to 200 mistakes, with the words of those requests | The same file | Settings, Memory: one by one, or "Wipe memory" |
| The last 10,000 actions, with names of apps, files and pages, without the text you typed | The same file | Settings, History, "Clear", or "Wipe memory" |
| What listening with Gemini cost each day | The same file | Uninstall with "Delete the application data" |
| An error log of this start and the one before | `skyfall.log` and `skyfall.old.log` in the same folder | Delete the files |
| Speech models, the data of Skyjet's own windows, Codex's folder, the extension's files | The same folder | Uninstall with "Delete the application data" |
| Voice profile, if you made one: numbers that describe your voice, no sound | `%LOCALAPPDATA%\Skyfall\voice_profile.json` | Settings, Voice, "Your voice", "Delete" |
| API keys | Windows Credential Manager, names with "Skyfall" | Settings, AI, "Remove key" |
| Sign-in of Claude or ChatGPT | Kept by Claude Code and Codex, not by Skyjet | Settings, AI, "Disconnect". For Claude this also signs out other programs that use Claude Code |
| Pictures and recordings you asked for | `Pictures\Skyjet` and `Videos\Skyjet` | Delete the files. OneDrive uploads them if it looks after those folders |
| An entry that lets your browser find Skyjet | Your part of the Windows registry | Settings, Extensions, "Remove" |
| With Ollama: a model entry named `skyjet-…` | In Ollama | `ollama rm` and its name |

The app from the Microsoft Store keeps its files in its own folder instead, `%LOCALAPPDATA%\Packages\…Skyjet…`. Windows deletes that folder, and a voice profile made there, when you uninstall.

The sound from the microphone, camera pictures and the screenshots the AI looks at are not saved.

**To remove everything:** first delete the voice profile, keys and sign-ins and press "Remove" on the Extensions page, as in the table. Then uninstall from Windows Settings, Apps, and tick **Delete the application data**. What a company already received has to be deleted there.

## Questions

[Open an issue](https://github.com/318Aryan/skyjet/issues), without private details. For security problems see [SECURITY.md](SECURITY.md).
