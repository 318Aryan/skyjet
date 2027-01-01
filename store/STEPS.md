# Putting the extension into the stores

Edge first: it is free. Chrome takes 5 dollars once. Texts are in LISTING.md, pictures in `images`.

## Before the first upload

1. Put the Skyjet installer on a page that anyone can open. Reviewers have to install it, and this repository is private.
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
