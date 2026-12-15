# Moving from the earlier Leaf Bot app

OpenRustBot replaces the earlier Leaf Bot app (its Node server and Electron apps) and does not update it in place.

## What changes

**The apps.** A desktop app for macOS, Windows and Linux, and an iPhone app.

- There is no Android app, no Chrome extension, and no web app; www.openrustbot.com/bots and the earlier phone app
  cannot open this server.
- The iPhone app is a new app, not an update of the earlier one, so it is installed and paired again.

**A server of your own.** `docker/install.sh` installs into `/opt/openrustbot`, on loopback port 7420, and its
`openrustbot` command takes the place of the earlier one at `/usr/local/bin/leafbot`.

- It does not read the earlier installation in `/opt/leafbot` or its data.
- When the earlier Caddy still holds ports 80 and 443, it installs without one.
- Bring the data over with a backup ([below](#bringing-the-data-over)) and stop the earlier installation before
  installing this one.

## Bringing the data over

1. Make a backup in the earlier app's Settings › Import and backup. The earlier app must be 0.17 or later (its
   database at version 161); an older one is refused, and updating it and backing up again fixes that.
2. In the desktop app, Settings › İçe aktar takes the file and its password while the server runs. On the server's
   computer the same is, with the server stopped:

```sh
OPENRUSTBOT_IMPORT_PASSWORD=… openrustbot-server import-leafbot ~/Downloads/leafbot.ybk --data-dir data
```

Running it again adds only what is new.

### What comes over

- everyone's bots (with their faces, colours and descriptions) and groups;
- conversations with their own bots and the messages in them;
- the bots' folders, what the bots remember, and the skills turned on for them;
- their routines, which come in turned off; what one did beyond its instruction and schedule is listed;
- the task board, saved apps, the bots' tables, and dashboards (as apps);
- rooms, which become group chats.

Each person's records stay theirs. A conversation someone had with another person's bot, and a routine someone set on
another person's bot, stay behind.

The other people come in without a way to sign in: the importer prints each one's id, and an invite from the linked
account that names the id gives that person their records.

### What stays behind

These are set up again here; the report counts each one the backup holds:

- AI accounts and sign-ins, keys for web services, and connected apps;
- chat app links (Telegram, WhatsApp, Slack, Discord, Teams);
- the vault (sign-ins, cards, contact details, password managers);
- meeting minutes and follow-ups;
- the bots' own mail addresses and paired phones;
- usage history;
- pictures uploaded as a bot's face.
