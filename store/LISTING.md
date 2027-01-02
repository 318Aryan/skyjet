# Texts for the store

The same for Edge and Chrome unless it says otherwise. Words in [BRACKETS] are for the publisher to fill in.
Do not name another browser in the Edge listing: its rules forbid it.

## Name

Skyjet

## Short description (comes from the manifest, at most 132 characters)

Lets the Skyjet app on your PC read and use the web page in front of you. Needs Skyjet for Windows.

## Long description

Skyjet is an assistant for Windows. You tell it what to do, by voice or in writing, and it does it in your apps.

This extension makes Skyjet faster on web pages. It needs the Skyjet app for Windows 11 and does nothing without it.

With the extension, Skyjet
- knows at once when the page changes, so you wait less
- scrolls the page and fills in fields directly
- makes sure that a press lands on the button you meant, even if many have the same name
- finds the search field of a site, and the tab you already have open

What happens with the page
- The extension reads the page in front when Skyjet listens and hears a voice, or works on a task for you, and for up to 30 seconds after.
- When Skyjet opens a link, looks for a tab or lists your windows, it also tells the titles and addresses of your open tabs. Skyjet does not keep them.
- It gives what it reads only to the Skyjet app on your PC.
- If a request needs AI, Skyjet sends what is on the page to the AI you chose in the app: Claude, ChatGPT, Gemini, Grok, or a model on your own PC.
- What is in password fields is never read out. The extension does not work in private windows.

How to start
1. Install Skyjet: [DOWNLOAD PAGE]
2. In Skyjet, open Extensions and press Add next to your browser.
3. Open a web page and tell Skyjet what to do.

## Category

Productivity. Where Chrome asks for a narrower one: Tools.

## Search terms (at most 7, each at most 30 characters, 21 words in all)

voice assistant, voice control, AI assistant, hands free, browser automation, Skyjet, fill in forms

## Single purpose

Lets the Skyjet app on the same PC read and use the web page in front.

## Why each permission is needed

One line for each permission in the manifest, and none that is not there.

| Permission | Reason |
|---|---|
| nativeMessaging | The extension works only together with the Skyjet app on the same PC. This is how the two talk to each other. Nothing goes over the internet. |
| Access to all pages (content script on `<all_urls>`) | The user can ask Skyjet for help on any page, so it cannot be known before which sites are needed. The script stays idle until Skyjet asks about the page in front. It then reads that page's text, links, buttons and fields, and scrolls, fills in or prepares a press when the user's task needs it. When Skyjet opens a link, looks for a tab or lists the open windows, the scripts in the open tabs tell the title and address of their page, so that Skyjet goes to the tab that is open already. |

Remote code: **No, I am not using remote code.**

## Data use

Tick:
- **Website content**: the text, links, buttons and field contents of the page in front.
- **Web history**: the address and title of the page in front and, when Skyjet needs to find a tab, of the open tabs. No list of visited pages is made.

Leave the others empty: the extension does not look for such data. A page may of course show some of it, such as a name or a mail; the privacy policy says so.

All three statements can be confirmed: the data is not sold, not used for anything else, and not used for credit decisions.

Privacy policy: [ADDRESS OF privacy.html ONCE IT IS ONLINE]

## Notes for the reviewers

The extension needs the Skyjet app for Windows 11. No test account is needed for the steps below.

Without the app: nothing is shown and no page is read. The extension tries to reach the app when a page opens, at most once every 30 seconds, and has no window or button of its own.

With the app:
1. Install Skyjet from [DOWNLOAD PAGE]. Windows may warn that the installer is not signed: choose "More info", "Run anyway".
2. Press "Skip" in the setup. The voice download is not needed.
3. Open Skyjet, Settings, Extensions, and press Add next to your browser. This allows the connection. Ignore the steps that appear, because the extension is installed already.
4. Wait half a minute, then open any long web page. Skyjet shows "Connected".
5. With the page in front, press Ctrl+Alt+Space, type "scroll down" and press Enter. The page scrolls.

Questions about a page need an AI account of the tester's own, connected in Skyjet's settings.

The code is not minified. There are two scripts: background.js passes messages on, page.js reads and uses the page.

## Pictures (folder images)

| Field | File |
|---|---|
| Logo, 300x300 (Edge) | logo-300.png |
| Small tile, 440x280 | tile-440x280.png |
| Screenshots, 1280x800 | screenshot-1.png, screenshot-2.png, screenshot-3.png |
