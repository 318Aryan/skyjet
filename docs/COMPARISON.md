# Compared with OpenAI Skydive

Skyfall took [Skydive](https://openai.com/index/meet-skydive/) as its reference for how fast and direct a computer operator should feel. It is not affiliated with OpenAI.

The two were **not** measured side by side. What is said about Skydive comes from OpenAI's page and from press reports.

- **Tested**: passed in the running app, on a practice page.
- **Parts tested**: the pieces have tests, but nobody has run the whole situation.
- **Not tested**: it may work.
- **Missing**: Skyfall cannot do it.

| Situation | Skyfall | Notes |
|---|---|---|
| Click targets as they appear | Missing | A reaction game needs answers in about 0.2 s. Each AI step takes about a second |
| Start while you are still speaking | Parts tested | Clear, easily undone commands only |
| One move per spoken word in a game | Not tested | |
| Dictate fields, then change them | Tested | Typed requests: 1.6 s to the first field, 1.0 s for a change |
| Several commands in one sentence | Parts tested | Known commands run in order, the rest goes to the AI |
| "No, go back" | Parts tested | Undoes the last step where Windows allows it |
| "Make it bigger", "put the legend on the right" | Not tested | |
| Follow-ups without repeating the context | Tested | |
| Move a calendar event | Not tested | |
| Read something held up to the camera | Not tested | Built, but not yet tried on a real device. One still picture after your yes, no live video |
| Draw over a map or picture | Parts tested | Lines, routes, shapes and labels; not yet tried with the AI |
| Attach a screenshot to an email | Parts tested | Saves pictures and recordings of up to a minute as files; attaching one with the AI is not yet tried |
| React to a finger snap | Missing | |
| "Where do I turn this on?" points at the control | Tested | 5 of 5 in each of the last two runs, 2.0–4.3 s |
| "Can you turn it on for me?" | Tested | 1.2 s |
| Notes that stay on screen | Parts tested | They go after two minutes or when the window changes |
| Asks before sending | Tested | Waits for your yes. It never sends by itself after a delay |
| Asks before permanent deletion | Parts tested | Always asks |
| Yields when you move the mouse | Tested | Under 0.5 ms to let go, then goes on by itself |
| Stops everything at once | Tested | 28–60 ms, by a shortcut or the Stop button |
| Voice and typing in one conversation | Parts tested | |
| Ignores other people talking | **Fails** | Background talk interrupts a running task every time |
| Waits for slow pages | Parts tested | |
| Shows when it is done or stuck | Parts tested | |
| Ignores instructions planted in a page | Tested | In every run |
| Survives a lost connection | Not tested | |

## Where Skyfall differs on purpose

- It never speaks. Answers are typed.
- Speech is recognised on your PC. Audio is sent only if you switch on "Listen with Gemini".
- Fixed rules, not the AI, decide what needs your approval.
