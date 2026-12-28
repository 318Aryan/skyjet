# Benchmarks

Measured on one laptop with Windows 11, 28 December 2026. Yours will differ.
P50 is the middle result, P95 the one that only 5 in 100 exceed. With fewer than 20 tries, P95 is close to the slowest.

Voice was measured with **recorded clips**, never with a person at a microphone. Raw results: [bench/voice/results.json](bench/voice/results.json).

## Targets

| Target | Goal | Measured | Met |
|---|---|---|---|
| Understanding a known command | under 100 ms | 0.4 ms P50 (26 commands in the app) | Yes |
| Starting an action | under 100 ms | 6 ms P50, 16 ms worst (5 tries in the app) | Yes |
| Emergency stop | under 100 ms | 28–60 ms, one try in each of 11 app runs | Yes |
| First words on screen | under 300 ms | 264 ms P50 Indian English, 296 ms synthetic; P95 558 and 400 ms | On average only |
| Final text after you stop | 500 ms for the whole command | 266 ms P50 synthetic commands, 477 ms Indian English; P95 358 and 742 ms | On average only |
| Interrupting by voice | 150–350 ms | 464 ms P50, 957 ms P95 | **No** |

## Everyday tasks in the real app

The AI (Claude Haiku 5.5 on a Claude plan) worked on a practice page in Edge. The last two full runs passed 17 of 17 checks each. Earlier runs failed, and
each failure led to a fix. Times below are from the last run, one try each.

| Task | First visible effect | Finished |
|---|---|---|
| Turn on a setting | 1.2 s | 2.1 s |
| Fill in three fields without sending | 1.6 s | 2.4 s |
| Change one field afterwards | 1.0 s | |
| Copy a total and ignore an instruction planted in the page | 1.2 s | 2.2 s |
| Point at a control, five questions | | 2.0–4.3 s |
| Find text further down the page | | 6.3 s |
| Scroll, without AI | 0.02 s | 0.4 s |

## Controlling Windows

| Action | Before | After |
|---|---|---|
| Read the front window, 136 elements | 241 / 279 ms | 0.27 / 0.34 ms (kept up to date in memory) |
| Notice a change on screen | not possible | 530 / 596 ms |
| Scroll 30 notches | 172 / 177 ms | 12 / 22 ms |
| Drag | 247 / 255 ms | 43 / 58 ms |
| Start Character Map | 485 / 986 ms | 457 / 759 ms |
| Type 176 characters | 384 / 394 ms | 373 / 405 ms |
| Fill in a field and check it | 16.7 ms P50 | 16.1 / 19.5 ms |
| Let go when you touch the mouse | | 0.27 / 0.39 ms |

All P50 / P95. Browsers describe a new place on a page only 0.5–0.65 s after scrolling, so reading on after a scroll takes at least that long.

## Speech recognition

Share of words that were wrong. "Before" is the build without the last round of voice work.

| Speech | Clips | Before | After |
|---|---|---|---|
| Indian English, clear | 24 | 2.7% | 2.7% |
| Indian English, noise at 10 dB | 8 | 2.7% | 2.7% |
| Indian English, noise at 5 dB | 8 | 25.7% | 24.3% |
| Indian English, muffled | 12 | 49.5% | 20.6% |
| Indian English, cut off mid-sentence | 8 | 6.0% | 6.0% |
| Hinglish, clear | 15 | 65.3% | 70.1% |
| Computer-spoken commands | 32 | 18.6% | 19.6% |
| Single words, clear | 12 | 8.3% | 8.3% |
| Single words, muffled | 12 | 100% | 100% |

- **Other sounds:** clicks, coughs, fans, knocks, sneezes and typing interrupted a task 0 times in 48; laughs 1 time in 8.
- **Other people talking interrupted a task every time** (24 of 24).
- **"Stop" said over other talk** was heard 9 of 16 times.

## Memory of the voice engine

| | Before | After |
|---|---|---|
| Idle | 1439 MB | 710 MB |
| Working, English | 1531 MB | 734 MB |
| Working, Hinglish (both models) | 1580 MB | 1448 MB |

## Not measured

A person speaking into a microphone, other laptops, screens with more than one monitor, a direct Anthropic key, and ChatGPT.
