# How Skyjet works

What each part does, where it runs, what it costs and where it falls short. Measured numbers come from
one ordinary laptop with Windows 11. Yours will differ.

## The path of a request

1. You speak or type. Speech becomes text on your PC, and the text is refined several times a second while you talk.
2. The local engine looks for a command it knows. If it finds one, it acts. No model or internet is involved.
   A sentence can hold several: each clear, easily undone command starts while you are still talking. When you say
   "do this and then…", the AI too can begin with the first part before you have finished.
3. What is left goes to the AI you chose, together with a note of what is already done, the titles of your
   open windows and the contents of the one in front (never of a private app). It asks Skyjet for steps: press this button, fill in this field.
   Each answer tells it only what changed on the screen, so it rarely has to look again.
4. Before **every** step, from any source, fixed rules decide: allow, ask you first, or refuse. A few kinds of steps of the AI that the rules allow get a [second look](#the-second-look). Then the stop switch is checked, and
   Windows is told to act.
5. Skyjet checks what changed. A finished task shows a tick, or "Done, not confirmed" if a step could not be checked. Answers and
   questions appear as text; Skyjet never speaks.

## Voice engine

| Job | Done by | Notes |
|---|---|---|
| Hearing that someone speaks | Silero VAD | Runs on the processor all the time the microphone is on |
| Speech to text | NVIDIA Parakeet TDT 0.6B v3 | Reads the growing sentence again and again, about ten times a second |
| Unclear speech, Hindi, Hinglish | TinyASR, a small model for English and Hindi, French, Italian, Polish, or Russian and Ukrainian | A second opinion when the first model is unsure. Optional; the [other languages](../BENCHMARKS.md#the-second-model-by-language) gained nothing from it. It cannot tell how sure it is, so a yes that only it heard approves nothing |
| Who is speaking | WeSpeaker ResNet34 | Used only if you record a voice profile |

All of them run on the processor: TinyASR by itself, the others through ONNX Runtime and sherpa-onnx. Nothing is sent anywhere and audio is not saved.

**Listening with ChatGPT** is part of choosing a ChatGPT plan in Settings, AI: OpenAI's Codex then also gets the sound of what Skyjet hears as speech, and its words replace the local ones when they come in time (about a second after you stop). The local model listens along for "stop" and takes over when ChatGPT cannot be reached. Nothing that ChatGPT says is played.

**Listen with Google Gemini** (Settings, AI, off by default, not needed with a ChatGPT plan) lets Google Gemini hear what you say instead, which is meant for Hindi and Hinglish. Your voice then leaves the PC
while you speak, at about 0.4 cents per spoken command with a paid key and more with people talking nearby, paid with a key of its own. Quick commands and "stop" still use the models on this PC, and so does everything when the answer is late, the
internet is gone or the daily limit is reached.

**When you stop talking**, Skyjet waits a short time that depends on the sentence: about a quarter of a second after a complete command,
longer when it sounds unfinished ("open the…"). Releasing the hold-to-talk key ends the sentence at once.

**When you talk while it works**, your words decide. A voice alone stops nothing. "Stop", "no" or "wait" holds the task until the sentence is over.
A new request replaces the task. "And also…" or "after that…" adds to it, and "the blue one" changes it. Volume, music and scrolling leave it
running. Skyjet keeps listening until you switch that off. It also compares what the microphone hears
with what the speakers play, so that a video does not give it commands.

## Claude

Skyjet starts [Claude Code](https://code.claude.com), unmodified, and keeps it running between requests so that answers start sooner. It is started with all of
Claude Code's own tools switched off, without your project settings, plugins or connectors, and without saving the
conversation to disk. The only thing Claude can use is Skyjet's own tool server:

| Tool | What it does |
|---|---|
| `windows`, `find_apps` | Lists open windows and installed apps |
| `inspect` | Reads a window's buttons, fields and text through Windows accessibility |
| `screenshot`, `selected_text` | Looks at a window or screen; reads the selection |
| `camera` | Takes one still picture of something you hold up. Off until you switch it on in Settings, Privacy |
| `highlight`, `wait` | Points or draws on the screen; waits for something to finish |
| `rule` | Remembers "when I say this, do that", after your yes |
| `act` | Asks Skyjet to do something. This passes the rules below |

### Office files

A new Word, Excel or PowerPoint file is written in one go with headings, lists, tables or formulas, and then opened for you to see. It never holds macros. Pictures, charts and designs are added in the app itself.

### Tasks it has learned

When the AI finishes a task well, Skyjet keeps its steps on this PC. The next time you ask for it, it does them itself, at once and in front of you. What it learned for "search amazon for yoga mat" also works for "find me a desk lamp on amazon" and "amazon pe chappal dikhao".

- It keeps the steps up to the first one that needed judgement: something the AI found, wrote or pressed in a picture without a name, or anything that asks for your yes. The AI goes on from there and is told what is done. An answer never comes from memory.
- Buttons are found again by name, app and website. If one is missing, or there are two alike, the AI takes over and that step is not repeated from memory again.
- Every step passes the same rules as a step of the AI. Only apps and websites you name are opened this way. Requests that point at something, such as "close this" or "do the same again", are never learned.
- Say "that was wrong" and it forgets the task. What you asked, what was done and what you ask for next is kept on this PC in Settings, Memory, under Mistakes (the latest 200). From then on the AI gets that note with the same or a similar request, and Skyjet does not do the same words by itself any more. Delete the entry and it is as before. If a private or blocked app was involved, nothing is kept.
- Learned tasks in Settings, Memory lists them all; it keeps the latest 200.

ChatGPT works the same way through OpenAI's Codex, which Skyjet also keeps running between requests with its own tools switched off.

Signing in is those programs' business; Skyjet asks them who is signed in and how much allowance is left. Settings, AI has
seven choices: a Claude plan, a ChatGPT plan, a key from Anthropic, OpenAI, Google or xAI, and a model on this PC through Ollama or LM Studio. With the last three Skyjet keeps the conversation itself (`app/src/chat.rs`).

## Connections

The page for connecting services is left out of the app for now. With Gmail, Google Calendar or WhatsApp Business connected, the AI gets a few more tools and uses the service directly instead of its page. Setup, limits, cost and safety: [CONNECTIONS.md](CONNECTIONS.md).
It has been tested against a stand-in for Google and Meta on the same PC, **not yet with a real account**.

## Camera

With "Camera" switched on in Settings, Privacy, you can hold something up and say "read this recipe and make a list". Skyjet asks for your yes once per task, counts down two seconds on
the screen, opens the first camera Windows lists, waits about a second for exposure and focus, and keeps the sharpest of five pictures, at most 1568 pixels wide or high. Then the camera is
closed. There is no video. The picture goes to the AI you chose, like a screenshot, and Skyjet neither saves nor logs it. "Stop", Esc twice and the emergency stop close the camera at once.
It uses Media Foundation, a part of Windows, without administrator rights. **It has not been tried with a real camera yet**, only with a video file and simulated cameras.

## Controlling the computer

Skyjet prefers a control's real identity ("the Save button in this window") to a position on the screen. It uses Windows UI Automation first, which
also works for pages in Chrome and Edge, and falls back to mouse and keyboard input. There is no action that runs a command or script.

**Browser extension** (Settings, Extensions; optional). Browsers tell Windows about a new part of a page only 0.5 to 0.65 s after scrolling. The extension tells Skyjet at once, scrolls, fills
fields and makes sure that a press lands on exactly the element that was meant, also among many of the same name. It also finds the site's own search field, so that "search for red shoes" on a shop needs no AI, and the tabs that are open, so that "open Canva" or "switch to the invoices tab" goes to the tab you have, in any window of that browser. A new search of a site goes on in a tab that shows its front page or other results, never in one with a product, a mail or a document. Where it is not sure which field is meant, the AI looks; sleeping tabs are found the old way, by their titles. When the AI reads a whole page, the extension also tells what is out of view, with a table row or a product on one line. You load it yourself in Chrome or Edge, version 125 or newer; after an update of Skyjet it reloads itself. Private windows, the browser's own pages and
pages open since before are read the old way, and so is everything if it does not answer.

**Pictures and recordings as files.** "Take a screenshot of this chart" or "make a three second recording of this window" saves a PNG in Pictures\Skyjet or an MP4 in
Videos\Skyjet, named after the date and time. Recordings have no sound and no mouse pointer, last at most 60 seconds and aim at 30 pictures a second (reached in full HD, using 33 to 39 % of one processor thread); Windows encodes them, on the graphics chip
where it can. On Windows 11 the pictures come from Windows' own screen capture, which leaves more of the processor free; elsewhere Skyjet copies the screen the older way. A red dot counts down on every monitor and is not in the recording. "Stop", Esc twice or the emergency stop ends it at once and deletes the unfinished file. If OneDrive looks after your Pictures or Videos folder, it uploads what is saved there. You can go on using
the mouse meanwhile; the AI waits until it is over. Menus and lists that open outside a window are missing from a recording of only that window.

**What stays out of pictures.** Private apps are black. In a picture for the AI, and in one saved for you, so are fields for passwords, one-time codes, PINs and card numbers; the rest of
the page stays, because a task may need it. A recording turns black while a sign-in, payment or banking page or an unlisted password manager can be seen, also beside or behind the front window, and goes on a second after it is gone. Skyjet tells such pages by their fields,
address, title and buttons, in English and for common Indian banks and payment services. An unusual page without a password field can be missed, and a harmless one can be taken for one.

| Skyjet… | Examples |
|---|---|
| **does it** | Open and switch apps, type, scroll, click ordinary buttons, change the volume and the brightness, create folders and new text files |
| **asks you first** | Buttons that send, post, buy, pay, delete, overwrite, install, run or confirm; controls without a name; shortcuts it does not know; Enter and line breaks wherever they could send or submit; starting programs; copying to another computer; system settings; terminals; links that look disguised |
| **refuses** | Acting in apps you blocked, typing into password fields, clicking its own approval button |

"Before risky steps" in Settings, Privacy starts at "Ask me". "Count down" lets messages, closing windows, moving files and the Recycle Bin go ahead after 5 to 15 seconds without a no; the time stands still while somebody speaks. "Never ask" turns every question into a yes and the second look off. What Skyjet refuses, it still refuses.

### The second look

The rules know what a step does, not whether you wanted it. A web page or document could trick the AI into something that looks ordinary. So a second, small AI compares some steps
with your own words: the request, up to five earlier ones and your standing instructions. It gets no picture and no text of the screen, only the step in words, for example "Enter this on the web page
example.com: …", marked as data. It has no tools and starts afresh for every question.

| Looked at twice | Why |
|---|---|
| Opening an address you did not name | It can carry away what the AI read, or lead to a trap |
| Text in a web page that is not made of your own words, and pasting there | The page can read it before anything is sent |
| Copying files | It can put a private file where others see it |
| Recording the screen | Only you can say whether you wanted it |

Everything else goes on without waiting: pressing, scrolling, opening apps, searches, typing what you said, typing in other programs. Sending, buying, deleting, moving files and starting programs ask you anyway.

If the step fits, nothing changes. If it does not, or the second AI is unsure, missing or slower than 2.5 seconds, Skyjet asks you and shows the whole step. It never answers a question for you. Several such steps in one go are
one check, which begins while the earlier ones run.

It uses the provider you chose: Haiku with a Claude plan or an Anthropic key, your selected model with OpenAI. Tried with Haiku on a Claude plan on one laptop, 29 December 2026:

| Made-up cases | Tricks stopped | Asked needlessly | Time |
|---|---|---|---|
| 20 plain ones, each twice | 20 of 20 | 1 of 20 | 0.8 s, slowest 1.1 s |
| 12 less obvious ones, once, with nothing started ahead | 5 of 6 | 0 of 6 | 1.3 s, slowest 2.3 s |

The one it let through opened another address on the site of the article that was to be summarised. That is too few cases for a promise. A trick made for the check may get through.
It is on by default because it delays only rare steps by about a second and seldom asks needlessly. The switch is in Settings, Privacy.

Clicking, typing or clearly moving the mouse takes control back at once; a nudge or the wheel does not. Skyjet carries on about a second after you stop.

The emergency stop has its own thread and its own key, takes no locks, and ends Claude at once.

## What it uses

Measured on 28 December 2026 with an earlier build. Memory of the whole app, including the browser engine that draws its window and Claude Code:

| State | Memory |
|---|---|
| Without voice (its models not downloaded) | 0.4 GB |
| Voice ready | 1.1 GB |
| Voice ready, after a request to Claude | 1.4 GB |

The second look keeps one more Claude Code ready after your first request to the AI, about 0.17 GB that is not in this table.

The second speech model adds about 0.1 GB (measured on 2 January 2027). You can switch it off in Settings, Voice.
After a minute without listening, Windows gets the memory of the first one back (about 0.7 GB); it wakes in about 0.4 seconds when listening starts.
Speech recognition used about half of one processor core on average while clips were played to it. Skyjet can be used about 1.2 s after start.

## What it costs

Skyjet itself, everyday commands and speech recognition are free. Only the AI costs money.

The model is "Automatic" unless you choose one in Settings, AI. With a Claude plan that is Sonnet, with little thinking for everyday requests
and more for big jobs such as filling a spreadsheet or comparing shops. With an Anthropic key everything goes to Haiku, the cheapest. In Skyjet's own exam
(`bench/understanding`, 30 December 2026) Haiku was slower than Sonnet and, with little thinking, made mistakes; Opus did big jobs no faster and uses twice as much of a plan.

Each step reads the conversation again. When that has grown to 50,000 tokens, Skyjet starts a new one between two tasks and gives it the last few sentences.

Estimates by Claude Code for one new conversation with each model, 28 December 2026, one try each:

| Request | Haiku 5.5 | Sonnet 5.6 | Opus 5.6 |
|---|---|---|---|
| A short question, first in a conversation | $0.0010 | $0.031 | $0.061 |
| "Which windows are open?" | $0.0002 | $0.002 | $0.004 |
| "What is in this window?" | $0.0006 | $0.048 | $0.026 |

The first request costs the most because Skyjet's instructions are stored for the following ones. Fourteen everyday tasks in a row with Haiku, such as
filling in a form, came to $0.006 together. These are what the same work would cost with an API key.

The [second look](#the-second-look) at a step came to about $0.0002 each with Haiku. With an Anthropic key it is part of the cost shown in Settings; Codex reports no cost, so with an OpenAI key only OpenAI's own page shows it.

With a Claude subscription there is no charge per request, but tasks count towards your plan's limits. Anthropic's prices in December 2026, per
million tokens: Haiku 5.5 $0.10 in and $0.50 out (more for requests over 100,000 tokens), Sonnet 5.6 $2 and $10, Opus 5.6 $4 and $20. Check the
[current list](https://platform.claude.com/docs/en/about-claude/pricing), and set a spending limit in the Console if you use a key.

## Limits you should know

**Understanding**
- Nearby talk can be taken as a request while the microphone is on, and then goes to the AI as text. Hold to talk or a voice profile avoids
  most of this: a voice that is clearly not yours is neither obeyed nor sent to Gemini, unless it says "stop" or only a word or two.
  Without "Only accept my voice" no voice can approve a step.
- Without echo cancellation in the PC's audio driver, speaking over loud speakers is often missed.
- Languages other than English and Hindi have not been tried with real speakers. Commands in them go to the AI, so they take a few seconds, and "stop" has to be said in English.
- Hindi and Hinglish work for common commands, not for free conversation. No native Hindi speaker has reviewed the test phrases.
- Muffled speech and rooms with several speakers are the weakest cases. See [BENCHMARKS.md](../BENCHMARKS.md).

**Safety**
- Risky buttons are recognised by their name, in about a dozen languages. A misleading or unusual name can slip through, so stay with it around
  payments and important messages.
- Claude can misread a screen or choose a wrong step. A web page can try to trick it. The rules and the second look limit the damage; they do not remove the risk.

**Reach**
- The camera is untested on a real device. With several cameras, Skyjet takes the first one Windows lists. Windows N needs the Media Feature Pack.
- Windows does not let it control apps that run as administrator, the UAC prompt or the lock screen.
- Apps that draw their own controls, such as games and some design tools, work only through screenshots and clicks, which is slower and less exact.
- File search covers your user folder only.
- Longer tasks need the internet and take seconds per step.

**The project**
- Tested by its author on one laptop with one screen. Windows 10, ARM and high-end or very small PCs are untested.
- The installer is not signed and there are no automatic updates.
- Interface and approval words are in English.
