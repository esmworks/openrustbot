# People, phones and accounts

On its own the server has one person, its owner, who uses the access key. Phones pair with it, and linking it to an
account lets other people in.

## People and phones

### Pairing a phone

A phone pairs with a QR code the desktop or another phone shows (`POST /api/pair`): the code holds the server's address
and a one-time code that lives two minutes, and the phone trades it for a session of its own. Start the server with
`--public-url` (or `--allow-host`) so the code carries an address the phone can reach.

The iPhone app is in `apps/ios`: run `xcodegen` there and open `OrbPhone.xcodeproj`.

The phone does what the computer's app does: chats and groups, bots and their pages, skills, connections, the vault,
routines, tasks, meetings, the day page, a bot's computer and browser, and the settings of the person and of the server.
What stays on the computer is what belongs to it: the server an app runs on the same machine and its updates, bots
using that computer and its browser, the notch, dock and tray, keyboard shortcuts, bringing over what other assistants
on that computer know, and lending its network or its security key to a bot. A routine's steps show as a list on the
phone, not as a drawing.

- It scans the QR code, or takes the same `openrustbot://pair?...` link opened or pasted.
- It keeps its session in the Keychain.
- Typing the address and the access key is the fallback.

### Signing in as the owner

The access key opens the server as its owner. The apps trade it for a session of their own (`POST /api/sessions/key`),
which the owner can end by itself under Settings › Connection.

- **An authenticator app.** Turned on under Settings › Connection › Security, the key alone opens nothing: a new device
  also needs the six-digit code of the owner's authenticator app, and so does showing a new pairing code. Devices
  already signed in are not asked. Ten recovery codes, each good for one use, stand in for a lost phone. After five
  wrong codes the server takes no code of the app for 15 minutes; recovery codes still work.
- **Changing the key.** On the same page, or with `openrustbot-server access-key --rotate` on the server's machine. The
  old key stops at once, open connections included; paired devices stay signed in. A key given with
  `OPENRUSTBOT_ACCESS_KEY` is changed where it is set.
- **Locked out.** `openrustbot-server second-factor --off` on the server's machine turns the codes off. Both commands
  prove themselves with the `local-key` file in the data folder, made anew at each start and left out of backups, so
  whoever can read that folder can use them.
- **What it does not cover.** Signing in with an openrustbot.com account goes by that account's own rules, and a key for
  asking a bot from a script opens only that.
- **Guessing.** Ten wrong pairing codes or access keys from one address within 15 minutes, and the server refuses that
  address for the rest of them. The owner's access log shows it.

### Letting other people in

To let other people in, link the server to an OpenRustBot account on openrustbot.com. On the machine it runs on (in a
container, `docker exec -it <container> openrustbot-server login`):

```sh
openrustbot-server login
```

It asks for the owner's email and the code openrustbot.com sends to it, signs in once to make an install code for the
server, links the server with it and signs out again.

Other ways to link:

- **From the desktop app.** A desktop app signed in to openrustbot.com does the same for a server it has open by its
  address (Link to account on Settings › Bağlantı), and for its own server without being asked.
- **With an install code** from the site's "Add a server" page: `openrustbot-server link` redeems it, read from
  `OPENRUSTBOT_LINK_TOKEN` so it stays out of the command line.

### How a linked server trusts openrustbot.com

- **The link.** The server gives itself an id, makes an Ed25519 key and signs the code with it; openrustbot.com keeps
  the key and gives the server a token for its own calls. The id outlives an unlink, so a server linked again by the
  same owner comes back as the same server.
- **Tickets.** People then come with short tickets openrustbot.com signs for this server (checked against
  `https://api.openrustbot.com/.well-known/jwks.json`, for the key the server holds now), and the person a ticket names
  is made on first sight.
- **Invites.** The owner and the admins invite people by address and change or end their access through the server
  (`/api/account/invites`, `/api/account/members/{person}`), which passes it on to openrustbot.com. Only the owner
  brings in an admin.
- **Ending access.** openrustbot.com tells a server of access changes only by raising an access counter, which the
  server reads once a minute: every session made from a ticket signed before the counter rose ends. A session from a
  ticket lasts at most ten minutes, so a signed-out device loses the server within that.
- **Reaching the server.** The apps reach a linked server at its own address or, when it has none, through the
  openrustbot.com relay: the server keeps a connection to the relay, and a device the account lets in meets it there
  and opens a WebRTC connection that carries its requests to the server. Neither end trusts the relay; each checks the
  other by the fingerprints of the connection they actually have.

### With your own account service

The server's own [account service](#the-account-service) still works the same way, with the token from its server
list:

```sh
openrustbot-server link --account https://account.example.com --token "$LINK_TOKEN"
```

The owner then invites people by email there. Each person signs in with their account, has their own bots, chats,
notes and routines, and sees nobody else's. Removing someone there, or signing out one of their devices, signs them
out of the server within a minute.

### Sharing a bot

A bot's owner can share it with some people or with everyone (`PUT /api/bots/<bot>/shares`), to talk with or also to
edit.

- The owner's main chat with the bot opens to those it is shared with, its last 300 messages included: they read and
  write in the same place, and each message says who wrote it. In that chat the bot works with its owner's files and
  accounts, and reads none of the owner's other chats. Deleting the chat, starting it over and allowing a step stay
  with the owner, who can also keep the chat to themself (the bot's chat menu, or `PUT /api/chats/<chat>/together`).
- The owner of a bot shared before this came is asked once, over that chat, whether it opens to those people.
- Every other chat belongs to whoever opened it, and what the bot remembers about a person stays theirs.
- A shared bot runs on its owner's API key or on the account its page picks among the server's subscriptions, so whoever shares a bot shares
  that subscription too. An API key is the safer choice for a shared bot.
- A full-access bot can read the server's files whoever talks to it, so share one only with people you trust with the
  server.

### Sharing one bot with someone outside

Someone who should have one bot, not the server, is invited to it: the bot's owner, who is also the server's owner or an
admin, writes their address on the bot's page (`POST /api/bots/<bot>/guests`). The server must be linked to
openrustbot.com. Whoever accepts the invite is a **guest**.

- A guest talks with the bots shared with them by name, in chats of their own. A share with everyone and a team space
  leave guests out, and a bot shared with one to edit is still only talked with.
- Their own tasks and reminders are theirs to work. They make and change nothing else: no bots, no assistant, no
  routines, goals, connections or vault through the apps. The routes a guest may write to are a list in
  `crates/server/src/guests.rs`, so a route added later is closed to them until it is put there.
- They are told of themselves and of the owners of the bots they have, not of the server's other people, and not of a
  bot's instructions, its approval rules, or who else has it.
- Sharing with a guest does not open the owner's main chat with the bot. If that chat is open to those the bot is shared
  with already, the guest reads it too.
- An address invited to one bot gets the next one with no second invite. The same address asked for again on the same bot
  is sent a new invite while the first is not accepted. openrustbot.com does not tell the server its members' addresses,
  so for someone who is on the server already it answers that they are: pick them from the list instead.
- openrustbot.com knows a guest as a member; that they are a guest is kept on the server and holds until someone makes
  them a member or an admin under Settings › People. Someone taken off the server, here or on openrustbot.com, comes back
  as what the new invite is for: invited to the server itself, a member; invited to a bot, a guest. What was shared with
  them before is not shared with that guest again, and the bots they had made are paused and out of their reach. The
  chats they had stay theirs to read.
- What is said above of a full-access bot holds for guests as well: it reads the server's files whoever talks to it. The
  list closes the apps' routes, not the bot's tools: what the bot may do in a chat, such as setting a routine, it may do
  when a guest asks.

### A bot that looks after the server

A bot can help its person run the server: see how it is doing, repair it and keep an eye on what it costs. This is off
until the owner or an admin turns on "Bots that look after the server" under Settings › Features. The bot's page then has
**Looking after the server**, for bots of the owner's and the admins', with what the bot may do and until when:

| Right | What the bot can do |
|---|---|
| See the server's health | Read the server's check of its data, and the errors it kept (the owner's bots) |
| See everyone's usage | Read what every bot used and cost |
| See people and the access log | Read who is on the server, their role and spending, and who changed who may do what |
| Repair what the check found | End stuck turns and cards, move folders left behind aside, take a problem as dealt with |
| Change spending limits | Set a person's monthly limit |

The last two ask you on a card each time, also for a bot with full access. The bot gets no key: it asks the server
through the tools it already has, and nothing it holds opens the server's address. It can use its rights only while it
answers your own message in your chat with it. A routine, a call from outside, another bot's request or a shared or
group chat never gets there, so words written by someone else cannot start it. Keys, paired devices, accounts, the
vault, settings, invites, roles and cards are not among the rights and cannot be given.

What the bot did with its rights is listed on the same page. Taking a right back, the end of its time, you no longer
being an admin and turning the feature off all hold at once, also for a bot at work. Turning the feature off takes back
what every bot had.

## The account service

`apps/account` is an OpenRustBot account service to run yourself: people sign in with a code sent to their email,
link their servers, invite others by address and get short tickets a server checks on its own, against the keys the
service publishes at `/.well-known/jwks.json`.

```sh
cargo run -p openrustbot-account -- --data-dir ./account-data --issuer https://account.example.com \
  --smtp-url 'smtps://user:password@smtp.example.com:465' --mail-from 'OpenRustBot <hello@example.com>'
```

- `--mail-to-log` writes the emails to the log instead, for trying the service out; the sign-in codes are then in the
  log.
- Sign-in codes are limited: five an hour to one address, 20 an hour from one place on the network, and 200 an hour to
  addresses that have no account yet. Past the last one, a new address is answered as always but gets no mail, so the
  answer does not tell who has an account; the log says so. Behind a proxy on the same machine or a private network, the caller is read from
  `X-Forwarded-For`; name another header with `--caller-header` (`cf-connecting-ip` behind Cloudflare).
- A plain `smtp://` URL to another machine is sent with STARTTLS.
