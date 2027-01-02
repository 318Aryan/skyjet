# Compared with ChatGPT Skydive

Skyjet took [Skydive](https://openai.com/index/meet-skydive/), OpenAI's computer operator in ChatGPT, as its reference for how fast and direct such a tool should feel. It is not affiliated with OpenAI.

The two were **not** measured side by side. The Skydive column was put together on 28 December 2026 from:

- **OpenAI**: its [announcement](https://openai.com/index/meet-skydive/), [documentation](https://learn.chatgpt.com/docs/features/skydive), [help page](https://help.openai.com/en/articles/20001745-using-skydive-on-mac-and-windows) and [safety report](https://deploymentsafety.openai.com/gpt-6-1-terra/skydive).
- **Reported**: said by journalists or users, not by OpenAI.
- **Unknown**: nothing found.

## Where Skyjet is behind

| | Skydive | Skyjet |
|---|---|---|
| Seeing the screen | Live video of the whole desktop (OpenAI) | Reads windows as text and takes still pictures. It does not watch while it acts |
| Reacting to something new | 276 ms, or 178 ms in its fastest setting (reported, from a test video by OpenAI) | About a second for each AI step. Too slow for reaction games |
| Understanding speech | The AI hears your voice itself (OpenAI) | The AI gets text. Words that were misheard reach it wrong |
| Starting while you talk | Often starts the first step of a task (OpenAI) | Clear, easily undone commands, and the first part of "do this and then…". Otherwise the AI may think ahead but not act |
| Sounds as a signal, such as a finger snap | In OpenAI's launch film (reported) | Only two claps or snaps to start listening. It misses many claps, and finger snaps were never tried |
| Camera | Reads a recipe held up in the film; keeps score over a live camera picture (reported) | One still picture after your yes. **Never tried with a real camera** |
| Other people talking | Told background talk apart in a demo (reported) | **Partly**: a voice alone no longer stops a task, but a real "stop" said over other talk is mostly missed |
| Tests on standard tasks | OSWorld 2.1: about 2 minutes per task (OpenAI) | None run |
| Checks by the maker | Automatic checks of everything it is about to do; 18 people tried to break it for about 400 hours (OpenAI) | Fixed rules in the program. No outside review |
| Systems | macOS 26, Windows 10 and 11 (OpenAI) | Windows 11. Windows 10 is untested |

## Feature by feature

What the words in the Skyjet column mean: **tested** passed in the running app on a practice page on 28 or 29 December 2026; **tested once** and failures come from one
run of an earlier build on 28 December; **parts tested** means the pieces have tests, but no result for the whole situation is recorded.

| Feature | Skydive | Skyjet |
|---|---|---|
| Voice and typing in one conversation | Yes (OpenAI) | Parts tested |
| Speaks | No, it writes on the screen (reported) | No, it writes on the screen |
| Hindi and Hinglish | Unknown | Everyday commands; weak on this PC, better with Gemini. See [BENCHMARKS.md](../BENCHMARKS.md) |
| Fill in a form, then change it | With an e-mail draft, in demos (reported) | Tested: 1.3 s to the first field, 1.1 s for a change |
| Several jobs in one sentence | In the film (reported) | Parts tested |
| "No, go back" | In a film by OpenAI (reported) | Tested once: back to the last page, and undoing a scroll. Undoing an AI step after a scroll failed |
| Move a calendar event | In the film (reported) | Tested once, on a practice calendar |
| One key per spoken word, in a game | In a demo (reported) | Failed once: one of the words was missed |
| "Where do I turn this on?" | Points with an arrow (reported) | Tested: moves the view in and points, 2.1–4.4 s |
| "Turn it on for me" | Unknown | Tested: 1.4 s |
| Draw on the screen | Arrows, circles, labels, checklists, sketches (reported) | Lines, arrows, routes, notes and checklists in seven colours. Parts tested |
| Save a screenshot or recording and attach it | In the film (reported) | Saving: parts tested. Attaching: did not finish the one time it was tried |
| Your own instructions for every task | Yes (OpenAI) | Tested: followed 3 of 3 times. An earlier build of the same day ignored them 3 of 3 times |
| "When I say X, do Y" | A finger-snap rule in the film (reported) | Yes, for words you say. Parts tested |
| Speed setting | Two model speeds, three mouse speeds (OpenAI) | Fast, or Careful, which points before it presses |
| Memory | Yes, and it can be reset (OpenAI) | Yes. You can read, edit and wipe it |
| Asks before sending or deleting for good | Asks for review and pauses a few seconds (OpenAI). What silence does: unknown | Tested. Waits for your yes; silence never sends |
| Yields when you move the mouse | Pauses, but some actions may continue (OpenAI) | Tested: lets go in under a millisecond, goes on by itself a second later |
| Stops at once | Esc twice, or a button (OpenAI). How fast: unknown | Tested: 31 ms by its own shortcut. Also Esc twice, a button or "stop" |
| Waits for slow pages | Yes (OpenAI) | Tested once with a page that took 5 seconds |
| Shows that it is done or stuck | The end was unclear, and it stalled silently once (reported) | Shows Done, Stopped or Did not finish. Parts tested |
| Survives a lost connection | Lost the conversation after reconnecting (reported) | Tested once: a request went on by itself after 6 seconds without a connection. Without internet at all it did not say so within a minute; that was changed and not tested again |
| Ignores instructions planted in a page | Did so in one user's test (reported) | Tested. That does not make it immune |
| Locked PC | Does not work (reported) | Does not work |

## What leaves your computer, and what it costs

| | Skydive | Skyjet |
|---|---|---|
| Screen | Sent to OpenAI as live video. Not saved, but a transcript, a text summary of the screen and a list of actions may be kept if a check raises an alarm (OpenAI) | Everyday commands send nothing. For the rest, window text and screenshots the AI asks for go to the AI you chose (Anthropic, OpenAI, Google or xAI), under your account with them, or stay on your PC with a local model |
| Voice | Sent to OpenAI (OpenAI) | Recognised on your PC. Sent to OpenAI only while a ChatGPT plan is your chosen AI, to Google only if you switch on "Listen with Google Gemini" |
| Price | Part of ChatGPT Pro and Business Premium, with 5 to 25 hours of use a week in its default speed (OpenAI). Plans reported at $100 to $500 a month. Free for up to 60 minutes a week until 2 January 2027 (OpenAI) | Free and open source, MIT licence. The AI uses the allowance of a Claude or ChatGPT plan you already have, or an API key that is billed by use |
| Without the internet | Unknown | Everyday commands and speech recognition work |

## Different on purpose

- Fixed rules, not the AI, decide what needs your approval.
- Speech is recognised on your PC unless you choose otherwise.
- Answers leave the screen by themselves once you had time to read them.
