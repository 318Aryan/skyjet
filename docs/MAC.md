# Skyjet on a Mac

The Mac version is new. It is built and tested by machines only, on GitHub's Macs with Apple silicon. **Nobody has used it on a real Mac yet**, so this page says
what those tests show, what nobody has seen, and how you can help. It is not published as a release.

**You need** a Mac with Apple silicon (M1 or newer), macOS 14 or newer, 8 GB of memory (16 GB is better), 2.5 GB of free disk and a microphone if you want voice.

## What works

Tested means: a program did it on a Mac with real apps and looked at the result.

| Part | How far |
|---|---|
| Listening | Tested with a computer voice through a virtual microphone: the shortcut, "Open TextEdit", a whole spoken task. What the Mac itself plays is not taken for a request |
| A task with an AI | Tested with a stand-in for the AI: it writes a note, saves it, waits for a yes before it deletes, and goes on |
| Apps and windows | Tested: open, switch, left half, maximize, restore, minimize, read what is in a window, press, fill, click, type, scroll |
| Files | Tested: search, folders, new files, copy, move, Trash, delete for good. Nothing is overwritten |
| Web pages | Tested in Safari without an extension, and in Chromium with the Skyjet extension: read, press, fill, tabs, links |
| Sound | Tested: volume, play and pause |
| Pictures and recordings | Tested: a window, a part, the screen, up to a minute without sound. They are in Pictures/Skyjet and Movies/Skyjet |
| Looking closer | Tested: the view moves in on a control and back |
| Emergency stop | Tested: `Ctrl+Alt+Backspace` (Control, Option, Delete) ends typing and a recording at once |
| Camera | Built, **never tried**: GitHub's Macs have none |

**Kept out of sight, as on Windows:** password fields are never read or typed into. Private apps are left out of pictures. In a recording they are black, and all of it is black
while a password field, a sign-in page or a payment page is in sight.

## What is missing or different

- No brightness: macOS gives apps no supported way to change it.
- The extension works in Chrome, Edge, Brave and other browsers of that family. In Safari and Firefox, Skyjet uses what macOS tells about a page, which is slower.
- macOS corrects words while they are typed. Skyjet puts text into a field through Accessibility where the field takes it, and then nothing is corrected. Where only keys work, it reads the text again and repairs it once. Left over: a field that cannot be read, and a last word that macOS corrects only when Return already sends it.
  If it bothers you: System Settings, Keyboard, Input Sources, Edit, switch off "Correct spelling automatically".
- Some texts in the app still say "this PC".
- Not built for Macs with an Intel processor.
- Nobody has tried: signing in to Claude or ChatGPT, a real microphone in a room, several screens, several desktops (Spaces) or full-screen apps, and the camera.

## Install a test package

The package is not signed by Apple's rules, so macOS stops it the first time. Only go on if you got it from this repository.

1. On GitHub open **Actions**, **Mac**, and the newest green run of the branch `mac`. Under **Artifacts** download **skyjet-mac-unsigned**. You must be signed in to GitHub, and it is kept for 7 days.
2. Open the ZIP file, then the `.dmg` file in it. Agree to the licence (MIT).
3. **Drag Skyjet to Applications.** Do not start it from the window of the `.dmg`: macOS would forget its permissions.
4. Open Skyjet from Applications. macOS says that it could not check it. Press **Done**, not "Move to Trash".
5. Open **System Settings, Privacy & Security**, scroll down to the line about Skyjet and press **Open Anyway**. Confirm with your password. This is needed once for each package.
6. Skyjet opens its setup. The page **Permissions** asks for these one at a time:

| Permission | What for | Without it |
|---|---|---|
| Microphone | To hear you | You can type |
| Accessibility | To read windows, click and type, and to hear the stop keys everywhere | Skyjet only talks |
| Screen Recording | Pictures, recordings and looking closer. macOS starts Skyjet again after you allow it | Most apps still work, without pictures |

Input Monitoring is not needed, because Accessibility includes it. macOS asks by itself the first time Skyjet needs the camera, your Documents, Desktop or Downloads folder, or the sound of the Mac.

**After a newer package** macOS no longer knows Skyjet, although the switches look on. In Accessibility and in Screen Recording select Skyjet, press **−**, and allow it again.

**To remove it:** quit Skyjet, put it in the Trash, and delete `~/Library/Application Support/app.skyfall.desktop`.

## Twenty minutes of testing

Please do this on a Mac where nothing can go wrong, with no private windows open. Write down the number of every line that did not go as it says.

**Start (5 minutes)**

1. Install it as above. Does every step look as described?
2. In setup, press **Allow** for each permission. Does the right page of System Settings open, and does a tick appear within two seconds? After Screen Recording, does setup come back to the same page?
3. On the page Listening, download the voice models, press the orb and say something. Do your words appear?
4. Connect the AI you use. Does the sign-in come back to Skyjet?

**Voice (4 minutes)**

5. In another app, press Control, Option and S together. Does the orb listen while the app keeps the keyboard?
6. Say "open TextEdit", then "open YouTube". Does each happen about a second after you stop speaking?
7. Play a video in which someone talks, with the speakers on. Does Skyjet leave it alone, and still hear you?

**Work (5 minutes)**

8. Say "write a short note about the rain in TextEdit and save it in my documents". Does the file appear with the right words?
9. Say "delete that note". Does Skyjet ask first, and does **Allow** work with one click?
10. While it types, move the mouse. Does it let go at once, and go on a little after you stop?
11. Ask for something long, then press Control, Option and Delete together. Does everything stop?

**Looking (4 minutes)**

12. Open a page in Safari and ask "where do I find the address bar?". Does the view move in on it and come back, without flicker? With "Reduce motion" on in System Settings it stays still, as it should.
13. Say "record this window for five seconds". Does the file in Movies/Skyjet play, and is it sharp?
14. In Settings, Privacy add Notes as a private app, open Notes and say "take a screenshot of the screen". Is Notes missing in the picture in Pictures/Skyjet?
15. Open a sign-in page, and record the screen for three seconds. Is all of it black?
16. In Settings, Privacy switch on Camera, hold up a page and ask "what does this say?". Does Skyjet ask first and count down, does macOS ask, and does the green light go off right after?

**Living with it (2 minutes)**

17. With two screens or a full-screen app: is the orb where you expect it, and do its pointer and marks sit on the right place?
18. Open Activity Monitor and leave Skyjet alone for a minute. What does it show under % CPU and Memory?
19. Close the lid, open it again. Does it still listen and stop?
20. Restart the Mac. Does Skyjet still have its permissions?

Send the numbers and your macOS version as an [issue](../../../issues). The log is `~/Library/Application Support/app.skyfall.desktop/skyfall.log`.
It can hold what you said and the names of windows, so read it before you send it.
