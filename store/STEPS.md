# The Skyjet app in the Microsoft Store

Microsoft signs Store apps for free, so nobody sees "Windows protected your PC". It costs nothing and needs no card.
The extension for browsers is a separate matter, in the second half of this page.

## What you do

**1. Account.** Open https://storedeveloper.microsoft.com and choose **Get started for free**, **Individual developer**. Only this address is free; other ways in may ask for money. If you are asked to pay, stop.
You need a personal Microsoft account, a government ID and a selfie, taken with your phone. Choose the publisher name with care: everyone sees it in the Store. It must not sound like a company.

**2. Name.** Open https://aka.ms/submitwindowsapp, **New product**, **MSIX or PWA app**, type `Skyjet`, **Check availability**, **Reserve product name**. The name is kept for three months. If it is taken, stop and tell me.

**3. Send me three values.** In the app's page: **Product management**, **Product identity**. Copy them exactly. They are not secret.

- Package/Identity/Name
- Package/Identity/Publisher (starts with `CN=`)
- Package/Properties/PublisherDisplayName

I put them at the top of `store\msix.ps1`. Then the workflow "Store package" makes the file, tries it on a clean Windows machine and offers it for download under "Artifacts".

**4. Fill in the submission.** Press **Start submission**:

| Page | What to enter |
|---|---|
| Pricing and availability | All markets, free |
| Properties | Category **Productivity**. Personal information: **Yes**. Privacy policy: `https://github.com/318Aryan/skyjet/blob/main/PRIVACY.md`. Website: `https://github.com/318Aryan/skyjet`. Support: `https://github.com/318Aryan/skyjet/issues` |
| Properties, declarations | Tick **generative AI**. Untick **automatic backups to OneDrive**, or Skyjet's history could be copied there. Leave accessibility and purchases empty |
| Properties, system requirements | Microphone: recommended. Memory: 8 GB |
| Age ratings | See below |
| Packages | Upload the `.msix` file. Only "Windows 10/11 Desktop" |
| Store listing, English | The texts below, `images\logo-300.png` as the app tile icon, screenshots |
| Submission options | The notes and the reasons below. Choose **Don't publish until I select Publish now** |

**5. Look at it once more, then press Submit for certification.** If Microsoft refuses, send me its report.

## Age rating

Choose the category for utilities and productivity, not game or social network. Answer what is true: no violence, sex, drugs, gambling or swearing of its own. No chat between users, no sharing of the place, no purchases. If it asks about AI or the open internet: yes, it shows answers of an AI the user connects, and opens websites in the user's browser. Accept the rating that comes out.

## Screenshots

At least one, better four. PNG, **1366 x 768 or larger**. The pictures in `images` are too small and show the extension.
Use an empty desktop, and close mail, chats and everything with a name in it. Press Win+PrintScreen for each:

1. The bar open, with "open YouTube" typed in
2. Skyjet at work in an app, with its pointer on a button
3. The question it asks before it sends something
4. Settings, AI

No added slogans or logos.

## Texts

**Short description**

> Tell your PC what to do, by voice or in writing. Skyjet opens your apps, presses the real buttons and shows every step. You can stop it at any moment.

**Description**

> For more than simple commands, Skyjet needs an AI that you connect yourself: a Claude or ChatGPT plan, a Gemini or Grok key, or a model on your own PC. Plans and keys can cost money, which you pay to those companies. For a Claude or ChatGPT plan, Skyjet also needs Claude Code or Codex. If it is missing, Skyjet offers to install it with Windows Package Manager.
>
> Skyjet is an open-source assistant for Windows that works in the apps you already have. You say or type what you want, and it opens the app, presses the buttons and fills in the fields, in front of you.
>
> Without any AI
> - "Open YouTube", "volume 30", "snap this left" and many more commands run on your PC
> - Speech is recognised on your PC, after a download of about 500 MB to 1 GB. Typing works without it
>
> With the AI you choose
> - It carries out longer tasks over several apps and websites
> - It answers questions about what is on the screen
> - It shows you where a button is
>
> You stay in charge
> - It asks before risky steps, such as sending, buying or deleting. You can change this
> - Touch the mouse and it lets go. Ctrl+Alt+Backspace stops everything
> - Apps you list as private are not read
>
> What you should know
> - Skyjet uses generative AI. Answers and actions can be wrong. Watch it when something matters
> - With an AI connected, your request, the text of the window in front and, when needed, screenshots go to the company you chose. The privacy policy lists everything
> - Skyjet itself has no account, no server and no telemetry
> - It is a young program, tested mostly in English
> - To report an answer that should not have been given, use the support link on this page
> - Before you uninstall, press Remove on the Extensions page if you use the browser extension, and remove saved keys in Settings. Windows deletes the rest

**Features**, one per line

> Voice or typing
> Simple commands work without AI and without internet
> Works in your normal apps and browser
> Shows every step and stops at once
> Asks before risky steps
> Use your own AI, or one on your PC
> Open source, MIT licence

**Search terms**: voice control, voice assistant, AI assistant, hands free, automation, desktop assistant, productivity

Name no other company's product in the search terms. Microsoft's rules forbid it.

**Notes for certification**

> Skyjet can be tested without any account.
> 1. Start it and press "Skip" in the setup. The voice download is not needed.
> 2. Press Ctrl+Alt+Space, type "open notepad" and press Enter. Notepad opens.
> 3. Type "type hello world" in Skyjet. The words appear in Notepad.
> 4. "volume 30" and "snap this left" work the same way. Ctrl+Alt+Backspace stops everything.
> Longer requests need the tester's own AI account or key (Settings, AI). Skyjet sells nothing and has no account of its own. An API key is optional, is checked with its own company and is kept in Windows Credential Manager.
> Skyjet uses UI Automation and simulated input only to carry out what the user asks for, in the user's own session, without administrator rights and without uiAccess. It asks before risky steps and refuses password fields. It does not change Windows settings by itself.
> Claude Code or Codex is installed only after the user chooses such a plan, in a visible window, with Windows Package Manager.
> Skyjet uses live generative AI from the service the user connects. Problems can be reported at the support link.

**Why runFullTrust**

> Skyjet is a desktop program (Rust, Win32, WebView2). It finds and presses buttons in other desktop programs with UI Automation and SendInput, uses global shortcuts including an emergency stop, takes screenshots when the user's task needs them, and starts the AI program the user has chosen. None of this is possible in an app container.

**Why unvirtualizedResources**

> For one registry key only: HKEY_CURRENT_USER\Software\Google\Chrome\NativeMessagingHosts. Chrome and Edge look there to find the program that belongs to an extension, and they cannot see the private registry of a package. Skyjet writes one value there, only after the user presses "Add" on its Extensions page, and "Remove" deletes it again. All other registry and file writes stay virtualized; the app's own files are in its package folder and go with the package.

## What could make Microsoft say no

The rules are at https://learn.microsoft.com/windows/apps/publish/store-policies (version 7.20).

| Rule | Its words | Where Skyjet stands |
|---|---|---|
| [unvirtualizedResources](https://learn.microsoft.com/windows/apps/package-and-deploy/app-capability-declarations#restricted-capability-list) | "It is not intended to be used for other scenarios, because it could compromise the system's ability to uninstall cleanly." | **The biggest risk.** Asked for one key only. If they refuse, we take it out, and the Store version does without the browser extension |
| 10.2.3 | "your product must not offer to install secondary software that is not developed by you and does not enhance the functionality of your product" | Claude Code and Codex do enhance it, and the user is asked. A strict reader may still object. Then the button has to become a link |
| 10.8.3 | "Products from individual accounts cannot require financial information for primary functionality." API secret keys are in its list | Keys are optional: plans, a model on the PC and simple commands work without |
| 10.2.8 | "Unsupported methods include but are not limited to use of accessibility APIs or undocumented or unsupported APIs in unsupported ways." | This is about changing Windows settings. Skyjet does so only when told to |
| 10.5.2 | "only after obtaining opt-in consent from those customers" | The user connects the AI themselves, the page says "sees your words and your screen while it works on a task", and "Disconnect" ends it |
| 10.2.4 | "if you disclose the dependency at the beginning of the description" | First paragraph of the description |
| 11.16 | "Provide a means for users to report inappropriate content to the developer." | The support link. There is no button in the app |
| 10.14 | A company account is needed "if a reasonable consumer would interpret your application or publisher name to be that of a business entity" | Use a personal publisher name |

Simulated input, reading other windows and the microphone are not forbidden by any rule we found.

## The package

- Windows 11 only. The normal installer stays as it is, and both can be installed. They do not share settings or models: the Store version keeps its files in its own folder, and Windows deletes them with the app. Saved keys are shared.
- Windows renews the app through the Store. Raise `version` in `Cargo.toml` each time. The Store allows no version that starts with 0, so 0.1.0 is 1.1.0.0 there.

# Putting the extension into the stores

Edge first: it is free. Chrome takes 5 dollars once. Texts are in LISTING.md, pictures in `images`.

## Before the first upload

1. Put the Skyjet installer on a page that anyone can open. Reviewers have to install it.
2. Fill in the [BRACKETS] in `privacy.html` and put it online, where anyone can open it.
3. Fill in the [BRACKETS] in LISTING.md.
4. Make the package: `powershell -ExecutionPolicy Bypass -File store\pack.ps1`. It writes `target\store\skyjet-extension-….zip`.

## Edge

1. Sign in at https://partner.microsoft.com/dashboard/microsoftedge with a personal Microsoft account (no work or school account) and register for the Edge program. Country and account type ("Individual" is quicker) cannot be changed later. The publisher name is shown to everyone.
2. **Create new extension**, upload the zip.
3. Find the extension's id on its overview page: 32 letters from a to p. **Do not publish yet.** See "The id" below.
4. **Availability**: Public, all markets.
5. **Properties**: category, and a support contact if you want one.
6. **Privacy**: single purpose, a reason for each permission, no remote code, data use, address of the privacy policy.
7. **Store listings**, English: long description, logo, small tile, screenshots, search terms.
8. **Publish**, paste the notes for the reviewers, **Publish** again. It can take up to seven business days.

## Chrome

1. Sign in at https://chrome.google.com/webstore/devconsole, pay the fee, switch on 2-step verification for the Google account.
2. **Add new item**, upload the same zip. The id is in the address of the page. See "The id" below.
3. **Store listing**, **Privacy** and **Distribution**: the same texts and pictures. The notes for the reviewers go under **Test instructions**.
4. Chrome wants one more sentence in `privacy.html`: "The use of information received from Google APIs will adhere to the Chrome Web Store User Data Policy, including the Limited Use requirements."
5. **Submit for review**.

## The id

Each store gives the extension an id of its own, and Skyjet refuses ids it does not know.

1. Add the id to `IDS` in `crates/skyfall-win/src/web.rs`. That is the only place.
2. Build a new installer and put it on the download page. Only then send the extension to review, or the reviewers see no connection.
3. Once it is in the store, let "Add" in `ui/src/browser.tsx` open its store page instead of showing the three steps.

## Later versions

Raise `version` in `extension/manifest.json`, run `pack.ps1`, upload. Copies from the store are renewed by the store, copies loaded by hand by Skyjet.

## What could stop it

Edge's rule 1.5.3 wants a yes in the extension itself before personal data goes to another company. Here the user chooses the AI in the app, not in the extension. If the reviewers object, the extension needs a small page with that question.
