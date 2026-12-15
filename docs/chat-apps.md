# Chat apps

A bot's owner can talk with it from Telegram, Slack, Discord and Microsoft Teams. The owner gives the bot the app's
tokens and pairs their own account: on Telegram by opening a single-use link, on the others by sending the app
`pair <code>` with the code the bot's page shows. What that account writes in a direct message then becomes the
owner's message in one chat of the bot, and the bot's finished answers go back to it. In a group, a message that names
the bot or answers it goes to that same chat on Telegram; on Slack, Discord and Teams a message that mentions the bot
starts a conversation of its own in that channel. Files go both ways. Telegram, Slack and Discord
need no public address, since the server asks Telegram for updates and opens Slack's and Discord's connections itself;
Teams calls the server, so it needs one, and its messages come to `POST /api/teams/<bot>/messages`.

A person can also link their WhatsApp accounts the way WhatsApp Web does: the server becomes a linked device once the
phone scans a QR code or takes a pairing code. A link reads only the chats the person chooses, and what bots write
goes out in the person's name only when the person allows it, on a card or from the drafts list. The one exception is
a routine the person lets answer the direct chat that started its run: that answer goes by itself, to that chat only,
a few times an hour at most.
