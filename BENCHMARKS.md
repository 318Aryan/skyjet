# Benchmarks

Measured on one ordinary laptop with Windows 11. Yours will differ. The samples are small.
P50 is the middle result, P95 the one that only 5 in 100 exceed. With fewer than 20 tries, P95 is close to the slowest.

Voice was measured with **recorded clips**, never with a person at a microphone. Raw voice results: [bench/voice/results.json](bench/voice/results.json).

## Everyday tasks in the real app

A release build of 29 December 2026, before the last changes of that day. The AI was Claude Haiku 5.5, the default then, on a Claude plan through Claude Code. "Automatic" now uses Sonnet 5.6 with a Claude plan, which these tables do not cover. Requests were typed, and
the AI worked on a practice page in Edge. Times count from sending the request.

| Task | Time |
|---|---|
| Point at a control | 2.1–4.4 s until the answer |
| Turn on a setting | 1.4 s |
| Fill in three fields without sending | 1.3 s to the first field, 2.2 s for all |
| Change one field afterwards | 1.1 s |
| Ask before sending | 1.1 s until the question |
| Scroll, without AI | 7 ms to the first movement |
| Emergency stop | 31 ms |
| Moving the view in on a control | 60 pictures a second: 16.6 ms each at P50, 18.5 ms the longest |

- **16 of 17 tasks passed** in the first run. The other one, reading text far down a page, passed 3 of 3 times afterwards.
- **Standing instructions** were followed 0 of 3 times in that build. Since then they are sent with every request, and the next build followed them 3 of 3 times.
- **Later builds of the same day,** each round being the 17 everyday tasks and 17 checks of newer features:

  | Round | Everyday tasks | Newer features | What failed |
  |---|---|---|---|
  | 1 | 17 of 17 | 16 of 17 | Scrolled to the answer, then said nothing |
  | 2 | 17 of 17 | 17 of 17 | |
  | 3, same build as 2 | 13 of 17 | 14 of 17 | Gave up on a long page after one scroll, and three tasks after it suffered; left out the standing instructions 3 times |

  So the same build can pass everything and then miss something the AI was told. The reminders now stand at the end of each request, where the model reads them last. After that both weak spots passed
  8 of 8 checks in two fresh starts, and one more full round passed all 34. That is one round, so an occasional miss is still to be expected.
- **Opening Calculator through the Start menu** worked 4 of 4 times and took 0.5–0.7 s, opening it directly 0.15 s (2 times).
- **Long scrolls in a browser:** all 40 arrived. On an idle page it took 0.70 s at P50 and 0.73 s at most until the new place was confirmed, on a busy page up to 3.2 s.

**Recording the screen** at 1920 x 1080 reached 30 pictures a second and used 33–39% of one processor thread (29 December 2026).

## Everyday tasks, Claude against ChatGPT

1 January 2027, one round each of the same 40 tasks (`bench/live`): opening, searching, comparing prices, practice mail and editor pages, files and Office. The words were those a speech model on this PC had heard from a computer voice, mistakes included. Real sites and practice pages; nothing was sent.

| | Claude Sonnet 5.6, plan | ChatGPT, plan, automatic model |
|---|---|---|
| Right | 38 of 40 | 36 of 40 |
| Average time | 6.0 s | 5.7 s |

- Both missed the two tasks whose names had been misheard ("Eiffel Tover", "Knoid the place").
- ChatGPT also wrote into an old copy of a file, and into a mail page that was not told of the text. The second was a fault of Skyjet and is fixed: the same task then passed 3 of 3 times with each.
- The two ran on builds one version apart, and one round is too few to tell a difference of two tasks from chance.
- Eight tasks on real shops, Wikipedia, Canva and YouTube with Claude: 8 of 8, 3.1 to 20.9 s, each in one tab.

## Long tasks

2 January 2027, one run of 30 long requests (`bench/live/long.mjs`) in the real app: shopping with conditions, long forms with corrections, work across programs, several pages, files, planning, things that go wrong, and requests changed halfway. Five are in Hinglish. Each is judged by what is there at the end, not by what the AI says, and has limits on time, steps and new tabs.

- **28 of 30 were scored right,** all 28 within their limits. All 30 took 12.4 s on average, 5.1 to 24.4 s, with 3 to 27 steps and no extra tab.
- **The two scored wrong were mail drafts.** Both had been saved for the right person with all that was asked for, but the check read only one line of a message and these had several. The check is corrected; on the saved results of that run it accepts both. They have not been run again.
- **Limits:** practice pages on the same PC, which are simpler and faster than real sites, and files made for the test. The words were typed as written, not spoken, so mishearing is not covered. It was one run, so chance is not ruled out, and the tasks were written by the same hand as some of the fixes before it.

`node bench/live/check.mjs` tests the checks themselves, without Skyjet: nothing done and nearly right must fail, done rightly must pass.

## Where the time of a task goes

2 January 2027, Claude Sonnet 5.6 on a plan, on a made-up desktop where every step takes no time (`bench/understanding/steps.mjs`), so this is the AI alone. Few tries each.

- Eight short tasks took 30.2 s together, for 20 answers: 56% waiting for an answer to begin (about 0.85 s each), 23% writing, 12% thinking, 9% the rest. So what counts is the number of answers.
- Less thinking saved little: 29.9 s for the same eight.
- **Three pages to look up** took 5.7 and 6.0 s with one answer for each, and 3.0 and 3.1 s since one call can open and read them all. Real pages add their loading time to both.
- **A long session is slower:** an answer began after 1.1 and 1.3 s with 39,500 tokens before it, and after 0.7 s with 1,100 (two tries each).

- **Three products into a basket**, medium effort: 9.5, 9.8 and 12.2 s with 7 to 9 answers, and 5.3 and 5.6 s with 3 since one call can open a page and press a button on it by its label.
- **The closing "ok"** took 0.76 to 1.12 s in six tasks. When the AI said beforehand that only this was left, as it did in four of them, and the end was seen on the screen, the task now shows as done without waiting for it. The times of the live exam end with the last step, so they do not show this.
- **What a shop page costs to read:** a made-up list of 40 products with the long link addresses shops use took 8,521 tokens and was cut off after 30, so the cheapest was missed. Without the addresses all 40 took 3,991 tokens, the answer began after 0.8 instead of 1.2 s, and it was right. One try each.
- **Smaller pictures did not help:** 1092 instead of 1568 pixels saved 934 tokens, but the answer took 7.0 instead of 1.9 s and gave places that do not lie in the smaller picture. One try each; the size stays.

- **Three open pages into a Word document with its sources** took 7.0 s with 2 answers and the closing one: one reads all three tabs, one writes the file. Three towns from a list of links into an Excel sheet took 6.5 s, also with 2. One try each.
- **"The PDF I got today, as a Word file"** took one answer and 1.7 s until its step began; said as "convert the PDF I downloaded today to Word" it needs no AI. The conversion itself comes on top, see below.

In the real app, 27 of the long tasks above took 12.1 s on average, 3.1 s of that until the first step. What the steps themselves take there was not measured; the log now has a line for each task, "time of a task".

## Understanding what is meant

`python -I bench/understanding/exam.py 3` gives the AI Skyjet's instructions and made-up screens in 22 situations, such as "search how to factor the numerator" with the fraction on the screen, and checks the first step it answers with. Nothing is clicked.

29 December 2026, Claude Haiku 5.5: **66 of 66** right (22 situations, 3 times each), 2.0 s at P50 for a whole answer. The run before, 40 of 44, had found messages in Hinglish and "Send" pressed when only writing was asked for; the instructions were
changed until the same situations passed, so this shows that they work now, not how other situations go.

## Listening with Gemini against listening on this PC

29 December 2026: 70 randomly chosen clips that nobody had tuned for, spoken by computer voices. 47 are commands, 23 are not.

| | Gemini 4 Live | On this PC |
|---|---|---|
| Right command, Hindi | 23 of 23 | 15 of 23 |
| Right command, Hinglish | 19 of 24 | 3 of 24 |
| A wrong command ran, Hindi | 0 of 23 | 0 of 23 |
| A wrong command ran, Hinglish | 5 of 24 | 1 of 24 |
| Acted on something that was not a command | 4 of 23 | 0 of 23 |
| P50 after the end of speech, Hindi | 868 ms until it acts | 811 ms until the words are ready |
| P50 after the end of speech, Hinglish | 1,023 ms until it acts | 812 ms until the words are ready |
| Cost | about 0.41 US cents a clip at paid prices | none |

Gemini understands far more Hinglish, and also acts wrongly more often. The two delays do not measure the same thing. What Gemini is asked
to do changed slightly after this test; that change was checked on 4 clips only.

2 January 2027: what the app itself then did. 99 computer-voice clips were heard once before and once after the changes below, on the
slower cores of this PC. Gemini's answers were then played through the app's code, with the AI replaced by a stand-in.

| | Before | After |
|---|---|---|
| Wrong thing done, 24 commands the changes were made with | 2 | 0 |
| Wrong thing done, 35 other commands | 3 | 3, and 2 after one more fix that one of these clips led to |
| Acted on no command, 11 clips the changes were made with | 2 | 0 |
| Acted on no command, 29 other clips | 0 | 0 |
| P50 from the end of speech to Gemini's answer, tuned / other | 1,658 / 1,680 ms | 1,590 / 1,767 ms |

So the known mistakes are gone, but the clips not used for the changes do not show fewer wrong actions. Gemini can now name the top and
bottom of a page and a tab by its number, a "mat" (don't) that only the recogniser on this PC heard stops a command, and names of
Wikipedia pages and places on the map go to the AI. What the AI does with such a sentence was not measured.

## Targets

Except for the emergency stop, measured on 28 December 2026 with an earlier build.

| Target | Goal | Measured | Met |
|---|---|---|---|
| Understanding a known command | under 100 ms | 0.4 ms P50 (26 commands in the app) | Yes |
| Starting an action | under 100 ms | 6 ms P50, 16 ms worst (5 tries in the app) | Yes |
| Emergency stop | under 100 ms | 31 ms on 29 December; 28–60 ms in 11 earlier runs | Yes |
| First words recognised | under 300 ms | 264 ms P50 Indian English, 296 ms synthetic; P95 558 and 400 ms | On average only |
| Final text after you stop | 500 ms for the whole command | 266 ms P50 synthetic commands, 477 ms Indian English; P95 358 and 742 ms | On average only |
| Interrupting by voice | 150–350 ms | "Stop" holds the task after 520 ms P50, 1,256 ms P95 (real voices, 19 of 24 heard) and 458 / 1,181 ms (computer voices, 20 of 20); a correction after 677 / 1,257 ms (10 clips). No false stop in 58 other clips. 2 January 2027, recordings in real time on the slow cores of the PC, so not comparable with the 464 / 957 ms measured earlier; the version before took 629 / 1,236, 658 / 1,109 and 660 / 1,443 ms there | **No** |

## Controlling Windows

28 December 2026, earlier build. P50 / P95.

| Action | Time |
|---|---|
| Read the front window, 136 elements (kept up to date in memory) | 0.27 / 0.34 ms |
| Notice a change on screen | 530 / 596 ms |
| Scroll 30 notches | 12 / 22 ms |
| Drag | 43 / 58 ms |
| Start Character Map | 457 / 759 ms |
| Type 176 characters | 373 / 405 ms |
| Fill in a field and check it | 16.1 / 19.5 ms |
| Let go when you touch the mouse | 0.27 / 0.39 ms |

Browsers describe a new place on a page only 0.5–0.65 s after scrolling, so reading on after a scroll takes at least that long.

## Speech recognition on this PC

28 December 2026, earlier build. Share of words that were wrong.

| Speech | Clips | Wrong words |
|---|---|---|
| Indian English, clear | 24 | 2.7% |
| Indian English, noise at 10 dB | 8 | 2.7% |
| Indian English, noise at 5 dB | 8 | 24.3% |
| Indian English, muffled | 12 | 20.6% |
| Indian English, cut off mid-sentence | 8 | 6.0% |
| Hinglish, clear | 15 | 70.1% |
| Computer-spoken commands | 32 | 19.6% |
| Single words, clear | 12 | 8.3% |
| Single words, muffled | 12 | 100% |

- **Other sounds:** clicks, fans, knocks, sneezes and typing were taken for words 0 times in 40, coughs 1 time in 8, laughs 2 times in 8, each time for "yeah", which does not pause a task.
- **Other people talking** was heard as words every time (24 of 24). Since January 2027 words alone do not pause a task, but a sentence that sounds like a request can still replace it.
- **With a voice profile** (recordings, not a real microphone): the owner was never refused in 56 checks on real voices; 11 of 17 clips of strangers were ignored. Under 0.8 s of voice is never refused.
- **Cut off in mid-sentence** in meeting recordings nobody had tuned for: 8 of 25 turns, before the last change 10 of 29.
- **"Stop" said over other talk** at the same moment, 10 dB quieter, is mostly lost: read as "stop" 5 of 48 times (24 clips, two rounds, in real time). In 29 of 48 some words were heard, mostly those of the other talk; the "9 of 16" given here before counted those too. The version before read it as "stop" 8 of 72 times.

### The second model, by language

2 January 2027. 30 clips per language: 15 short commands by computer voices, one or two per language, each clean and with noise at 5 dB. The speech models were called directly, not through the whole app.
"Before" is the second model Skyjet had until then, Nemotron.

| Language | Commands right: first model alone | with TinyASR | before | Wrong words: first model alone | with TinyASR | before |
|---|---|---|---|---|---|---|
| French | 20 | 22 | 20 | 20% | 16% | 26% |
| Italian | 15 | 16 | 15 | 47% | 31% | 38% |
| Polish | 20 | 21 | 20 | 20% | 15% | 21% |
| Russian | 20 | 20 | 20 | 33% | 25% | 30% |
| Ukrainian | 13 | 16 | 13 | 43% | 26% | 39% |
| Spanish | 18 | 17 | 16 | 26% | 23% | 28% |
| German | 18 | 18 | 17 | 24% | 25% | 25% |
| Portuguese | 16 | 16 | 14 | 19% | 19% | 26% |
| Dutch | 24 | 23 | 24 | 8% | 8% | 11% |

Skyjet uses it for the first five, and for Hindi and English. In the last four it brought no more commands right, so the first model works alone there. One command more or less is chance at this size.

## Memory of the voice engine

28 December 2026, earlier build.

| State | Memory |
|---|---|
| Idle | 710 MB |
| Working, English | 734 MB |
| Working, Hinglish (both models; 2 January 2027) | 838 MB |

## Not measured

A person speaking into a microphone, a real camera, other laptops, more than one monitor, ChatGPT, and any AI model but Haiku 5.5
on everyday tasks.

## Converting files

2 January 2027, one-page files made for the test, each in an Office started for it that shows no window (`office_files_there_and_back` in `crates/skyfall-win/src/convert.rs`), on the slow cores of the PC. One to three runs.

| From | To | Seconds |
|---|---|---|
| Word | PDF | 2.3 to 4.9 |
| Excel | PDF | 1.9 to 3.4 |
| PowerPoint | PDF | 4.1 to 4.9 |
| PDF | Word, or text with its lines | 2.3 to 2.7 |
| PDF | png, without Office | 0.2 |

**What is lost:** Word rebuilds a PDF from where things stand on the page. Words and a simple table came through; a heading became ordinary text and two lines became one paragraph. Columns, forms and fonts were not tried. A scanned PDF becomes pictures in Word, and no text file is made of it; Skyjet says so. A wide Excel sheet is cut into pages as when printed. A picture loses a little in jpg and PDF.
