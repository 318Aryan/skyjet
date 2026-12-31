# Gmail, Google Calendar and WhatsApp Business

Skyjet can talk to these services directly instead of clicking through their pages. The page for this, Settings, Connections, is left out of the app for now.
Whatever is not connected works by clicking, as before. Facts about Google and Meta were read in their documentation on 30 December 2026.

| Connected | Skyjet can | It cannot (it clicks instead) |
|---|---|---|
| Gmail | Search and read mails, write and replace drafts, send, reply | Attachments, labels, deleting, Bcc |
| Google Calendar | List, add, change and delete events, invite guests | Other calendars than your main one, new repeating events, removing guests, Meet links |
| WhatsApp Business | Send a text or an approved template from your business number | Read chats, send pictures, know whether a message arrived |

## Google: about five minutes, free

Google wants every program to have an "OAuth client". You make your own, so nobody else is involved.

1. In Settings, Connections, open Gmail and press "Open Google's setup for personal use". That is
   [this page](https://console.cloud.google.com/auth/overview/personal) of the Google Cloud console.
   Be signed in with the account you want to connect: in this mode the client works for that account only.
2. Create a new project and choose the application type "Desktop app". If "Use this client for an AI-powered agent" is ticked, leave it: it only
   [tells Google](https://support.google.com/cloud/answer/15549257) that an AI acts for you, which is true, and gives no extra access. Accept the user data policy and press Continue.
3. Copy the client ID and the client secret into Skyjet.
4. Press "Switch on the Gmail and Calendar APIs" ([this page](https://console.cloud.google.com/flows/enableapi?apiid=gmail.googleapis.com,calendar-json.googleapis.com)), choose the project you just made and confirm. Then press Connect in Skyjet.
5. Your browser opens. Choose the same account and leave every box ticked.
6. For the calendar, open Google Calendar on the same page and press Connect. It uses the same client.

**Personal mode is the right choice.** Google [says](https://support.google.com/cloud/answer/15549945) that it needs no verification, shows no "unverified app" warning and has no
7-day limit. A project that already is "External" cannot be switched, so make a new one. If you use an External project all the same:

- In "Testing" the sign-in [ends after 7 days](https://developers.google.com/identity/protocols/oauth2#expiration), again and again.
- "In production" without verification shows a warning you can click through, for [at most 100 users](https://support.google.com/cloud/answer/13464323).
- Switch on the Gmail API and the Google Calendar API in the project, and create a client of the type "Desktop app".

A company or school account may forbid all this; then ask its administrator.

**Permissions.** Gmail: `gmail.readonly` and `gmail.compose`, the least that reads, drafts and sends; Google calls both
[restricted](https://developers.google.com/workspace/gmail/api/auth/scopes). Calendar: `calendar.events.owned`, the events of calendars you own.

**When the sign-in ends.** After six months without use, when you change your Google password (Gmail only), or when you withdraw it. Skyjet then says so; press Connect again.

**Limits and cost.** The APIs are free in the standard tier: [Gmail](https://developers.google.com/workspace/gmail/api/reference/quota), [Calendar](https://developers.google.com/workspace/calendar/api/guides/quota).
From 1 April 2027 Google charges for very heavy use, but only projects that were moved to its "Scaled Tier". A personal Gmail account can send
[500 mails a day](https://support.google.com/mail/answer/22839).

## WhatsApp Business

This is Meta's Cloud API for business numbers. **It has nothing to do with your personal WhatsApp** and cannot read those chats. A number that is in use in
WhatsApp [has to be deleted there first](https://developers.facebook.com/documentation/business-messaging/whatsapp/business-phone-numbers/phone-numbers), so take another one. For personal chats Skyjet goes on using the app.

1. Follow [Meta's guide](https://developers.facebook.com/documentation/business-messaging/whatsapp/get-started): create an app with the WhatsApp use case and a business portfolio, and add your number (or try Meta's test number).
2. In Business settings, create a system user, give it the app and the WhatsApp account, and generate a token with `whatsapp_business_messaging` and
   `whatsapp_business_management`. The token from "API Setup" is only for trying and ends soon. Note the expiry you choose: afterwards you need a new token.
3. Copy the token, the phone number ID and the account ID into Settings, Connections.

- A free text only arrives within [24 hours](https://developers.facebook.com/documentation/business-messaging/whatsapp/messages/send-messages) after that person wrote to the number. Otherwise it must be an approved template. You need their consent.
- Meta reports the delivery only to a web server, which Skyjet is not. So it says "Handed to WhatsApp", never "delivered".
- [Cost](https://developers.facebook.com/documentation/business-messaging/whatsapp/pricing): each number has 1,000 free service messages a month; since 1 October 2026 the ones after that cost money, and so do templates, by country. Meta wants a payment method for that.
  Skyjet says so in the question before it sends a template. With "Never ask" it sends one only if you ask for a template yourself.

## What protects you

- Sending, inviting, and changing or deleting events show everything, with all recipients, and wait for your yes. "Count down" does not apply here.
  With "Never ask" they go ahead only if your own words asked for it and name the recipient; otherwise Skyjet leaves it and tells you.
- "Write" makes a draft. It is sent when you say so.
- What stands in a mail or event is marked for the AI as somebody else's text, never as an instruction.
- The sign-ins are in Windows Credential Manager and nowhere else. "Disconnect" withdraws Google's permission and deletes them. Google does that for Gmail and Calendar together.
  Meta's token is only deleted here; revoke it in Business settings, System users.
- What Skyjet reads goes to the AI provider you chose, like the text of a page on the screen.
- "Stop" ends a running request at once. If a mail was just going out, Skyjet says that it may have been sent.

Google also runs its own [MCP servers](https://developers.google.com/workspace/guides/configure-mcp-servers) for Gmail and Calendar. Skyjet does not use them, because the AI would then
send past Skyjet's question and stop.
