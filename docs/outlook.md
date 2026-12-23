# Outlook

Your bots can work with the mail and the calendar of a Microsoft account: a work or school one, or a personal one such
as Outlook.com, Hotmail or Live. You sign in through an app of your own at Microsoft, so no one else's app stands
between your server and your mail.

## Make the app

You do this once. Further Outlook accounts can sign in through the same app.

1. Open Discover › Connections › Outlook in OpenRustBot. It shows a **return address**; you need it in step 4.
2. Go to [entra.microsoft.com](https://entra.microsoft.com), then **Entra ID › App registrations › New registration**.
   A personal account may first be asked to set up a directory of its own.
3. Give the app any name. Under **Supported account types** choose the one that takes any organisation's accounts
   *and* personal Microsoft accounts. An app for a single organisation does not work here.
4. Once it is registered, open **Authentication** and add the return address as a redirect address, on the platform
   that fits your server:

   | The return address starts with | Platform | Secret |
   | --- | --- | --- |
   | `http://localhost` (the server is on your own computer) | Mobile and desktop applications | None |
   | `https://` (the server has an address of its own) | Web | Make one under **Certificates & secrets** |

   Microsoft takes no `http://` address other than `localhost`, so a server elsewhere needs `https`.
5. Copy the **Application (client) ID** from the app's overview into OpenRustBot, with the secret if you made one, and
   sign in.

Microsoft asks you to allow reading and changing your mail, sending mail, and reading and changing your calendar. An
organisation may let only its administrator allow an app; the sign-in then says so.

## What a bot does with it

- **Mail:** finds and reads mails and conversations, keeps their files in its folder, marks and moves them, writes
  drafts, sends, answers and forwards.
- **Calendar:** lists events, finds when you are free, makes, changes and deletes events, and answers invitations.

**What asks you first.** That depends on the bot's mode, as with Gmail. A bot with full access, which a new bot has,
sends without asking. One that asks first, or plans first, shows each mail on a card, and it goes only when you press
Send; mail to people on your "Mail without asking" list goes without the card. The same holds for an event with people
invited, because Outlook mails each of them when it is made, changed or cancelled, and for answering an invitation. To
see each mail before it goes, set the bot to ask first.

**What it does not do.** A file attached from here can be up to 3 MB. A repeating event is made in Outlook itself. Free
time is worked out from your own calendar, not from other people's.

**Starting a routine.** In a routine's settings, under "Run for each new email", pick your Outlook inbox. The server
looks there every two minutes and starts a run for each new mail that passes the filter; mail that was there before is
left alone. It looks in the inbox only: a mail that a rule of yours moves to another folder as it arrives starts
nothing.
