# Chat apps

A bot's owner can talk with it from Telegram, Slack, Discord and Microsoft Teams, and a person can link their
WhatsApp accounts.

## Telegram, Slack, Discord and Teams

**Pairing.** The owner gives the bot the app's tokens and pairs their own account:

- on Telegram, by opening a single-use link;
- on Slack, Discord and Teams, by sending the app `pair <code>` with the code the bot's page shows.

**Direct messages.** What that account writes in a direct message then becomes the owner's message in one chat of the
bot, and the bot's finished answers go back to it.

**Groups.**

- On Telegram, a message that names the bot or answers it goes to that same chat.
- On Slack, Discord and Teams, a message that mentions the bot starts a conversation of its own in that channel.

**Files** go both ways.

### A Telegram group that starts a routine

A routine of the bot can run for each message of a Telegram group, whoever writes it; what the paired account says to
the bot there is answered as before and starts no run.

1. Add the Telegram bot to the group and let it see the messages: make it an admin there, or turn its privacy mode off
   in @BotFather (`/setprivacy`) and then add it to the group again. Until then Telegram gives it only the messages
   that speak to it.
2. From the paired account, write `/id@<your bot's username>` in the group. The bot answers with the group's number.
3. In the routine's settings, turn on "Run for each message in a Telegram group" and give that number, or the
   `@username` of a public group.

The routine names its group because anyone can add a Telegram bot to a group of theirs. For the same reason, name a
person in the filter by their `@username` or number (`from=@ada_l`): the name shown is whatever the sender chose. When
Telegram gives the group another number, as when it becomes a supergroup, the routine follows it.

### A public address

It is needed only for Teams:

| App | Needs a public address | Why |
| --- | --- | --- |
| Telegram | No | The server asks Telegram for updates |
| Slack, Discord | No | The server opens their connections itself |
| Teams | Yes | Teams calls the server; its messages come to `POST /api/teams/<bot>/messages` |

## WhatsApp

A person can link their WhatsApp accounts the way WhatsApp Web does: the server becomes a linked device once the
phone scans a QR code or takes a pairing code.

- A link reads only the chats the person chooses.
- A message whose content WhatsApp gives only to the phone, as one to be seen once, is shown to the bot as a message it
  cannot read; it starts no routine.
- In a group that is read, a message that mentions the person is marked as said to them, and the group's chat says since
  when it has no written answer.
- What bots write goes out in the person's name only when the person allows it, on a card or from the drafts list.
- The one exception is a routine the person lets answer the direct chat that started its run: that answer goes by
  itself, to that chat only, a few times an hour at most.
