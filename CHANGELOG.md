# Changelog

Notable changes to OpenRustBot, newest first. It was released as Leaf Bot from 0.18.0 to 0.33.0, and continues the
version numbers of the earlier Leaf Bot app, whose last release was 0.17.1, so that a person moving over sees a newer
release, not an older one.
While the version is 0.x, a minor release may change the data format or the API; the server migrates its database on
start.

## 0.85.1 — 2027-01-02

### Fixed

- No notification comes on a Mac for the chat that is open in the window while you work in another app beside it, as on
  a second display. It still comes for other chats, when another window lies over OpenRustBot's, and when you have not
  used the computer for a minute. Needs this version of the computer app.

## 0.85.0 — 2027-01-02

### Added

- Bots can be brought over from an OpenBot export: their instructions, skills, notes, routines, backup models and the
  connections whose whole address is in the file, and the files in their folders if you want them. You see what would
  come and what would not before anything is added, and importing again adds only what is new. Routines come in off, and
  a bot that worked only in its folder or asked before each step still does. In Settings › Import, or with
  `openrustbot-server import-transfer`. See `docs/import-bots.md` (#164). Needs this version on the server and in the
  computer app.
- A bot can work on each task in a copy of the project of its own, on a branch of its own, so two tasks of one project do
  not get in each other's way and your own folder changes only when you merge. The checks run in that copy. The open task
  shows what the work changed, file by file, and merges what you saw at a press; a conflict, or changes of your own that
  are not committed, stops it with the reason and leaves everything as it was. Off unless you turn it on for a bot, on
  its page under Checks on its work (#165). Needs this version on the server and in the computer app, and git 2.38 or
  newer on the server.

### Changed

- A Markdown file opened from a chat or the library is drawn as a page, with its tables, links, headings and code,
  instead of as its plain words. A line's end in the file is read as a space, so a file whose lines were broken at a
  width of its own fills the preview. A file that is not UTF-8, or too large to draw at once (over 256 KB on the
  computer), is still shown as before. Needs this version of the computer app or the iPhone app.

### Fixed

- A command a bot adds to a routine is refused when it names the bot's working folder, which the computer the command
  runs in does not have. Such a check did not find its script, and could wake the bot every time instead of only when
  there was work. Needs this version on the server.
- A bot can write to another by name when an archived bot has the same name. Needs this version on the server.

## 0.84.0 — 2027-01-01

### Added

- A group chat can say what it is about: its owner writes a short text in Group settings, and every bot of the chat reads
  it with each message, so it need not be said again or stand in each bot's instructions. Everyone in the chat sees it
  (#160). Needs this version on the server and in the computer app.
- A bot's page has a Version history: its instructions, permission rules and handover as they were after each change, who
  changed them, and what each change took out and put in. An earlier version can be brought back, which is itself a new
  version, so nothing is lost by it. Someone the bot is shared with for editing brings back words only, not the owner's
  rules. Versions are kept for 90 days after they are replaced, at most 50 of them; what the bots do now is kept as
  their first version when the server starts with this one (#154).
- `openrustbot-server trigger <routine> --key <key>` starts a routine from a script or a CI job on the server's machine,
  with no address open to the outside. The same key starts it once, also across restarts, and an event given while the
  server is stopped waits in its data folder until it runs (#155).
- `openrustbot-server ask`, `task` and `team apply` do the bots' work from a script or a CI job on the server's machine:
  they ask a bot, give it a task and wait for it, or make a team from a file, print one JSON object, write out the files
  the bot made, and end with a code that tells done, waiting for you, failed and late apart. See `docs/scripts.md`
  (#156).
- An ask key can open more than asking: when you make one in Settings › Connection you choose whether another program
  (Claude Desktop, Codex or another agent over MCP) may also read your tasks, routines and own chats, make tasks and
  comment on them, and start routines, and wait for what comes of it. Keys made before only ask, as they did. Words a
  program gives stay a program's: routine steps that change something wait for your yes, and a task's bot changes no
  note, routine or setting from them. Every call is listed under its key for 30 days, without the words. Approvals,
  settings, passwords, notes and deleting anything are not open to any key. See `docs/other-programs.md` (#157). Needs
  this version on the server and in the computer app; the iPhone app makes keys that only ask.
- A group chat can have fewer bots asked about a message that names none: those whose labels stand in it, or those a
  small model chooses, and otherwise the chat's lead. Its owner turns this on in Group settings, and a line in the chat
  says who was asked. Chats that do not turn it on work as before (#159). Needs this version on the server and in the
  computer app.
- A bot's work on a task can have checks to pass: commands you write on the bot's page (tests, a build, a linter), run in
  its project folder when it says it is done. The task goes to review once each ends with code 0. When one does not, the
  bot gets what it printed and mends its work, up to the number of times you set (2 at first); after that the task is
  blocked and shows what failed. You can run the checks again, write to the bot, or move the task on yourself, which is
  noted. The commands run apart from the server's data and the sign-ins in your home folder, one at a time for a folder,
  and only one who runs the server can set them. Off until you write one (#152). Needs Linux or macOS on the server, and
  this version on the server and in the computer app.
- After you correct a bot or refuse it a step on an approval card, the server may suggest one small change to the bot's
  instructions, with what would go, what would come, why, and your words it rests on. It shows on the bot's page and in
  Settings › Memory, and nothing changes until you accept it; one you dismiss is not suggested again (#161). Needs this
  version on the server and in the computer app.
- A bot can keep behaviour checks: small cases of what it is told and what it must and must not do, on its page. They run
  in a trial that changes nothing, when you ask and when a change to its instructions, a skill or a routine is proposed.
  A bot whose text fails one mends it before you are asked, and the proposal comes with what passed and what did not. A
  bot can propose a case after a mistake, which waits for your yes. Needs this version on the server and in the computer
  app (#153).
- Issues of a GitHub repository can become tasks of a bot on your board, each once: the server asks GitHub every five
  minutes with your connection, so it needs no public address, and can take GitHub's signed calls where it has one. Pull
  requests that settle an issue show on its task, a merged one can finish it, and a done task comments on its issue and
  closes it. Off until you add a repository on a bot's page. Needs this version on the server and in the computer app
  (#158).
- A bot can learn from its finished work: turned on under its notes, a small model goes over its tasks and routine runs
  every day or week, failures and your comments among them, and suggests notes, skills or a small change to its
  instructions, each with the work it came from. Nothing changes until you accept it, and what you dismiss is not
  suggested again. Off until you turn it on. Needs this version on the server and in the computer app (#162).

### Fixed

- Long model names, such as an OpenCode model's with its provider before it, can be read wherever a model is picked in
  the computer app: the lists are as wide as their names, the chat's model menu breaks a long one into lines, and a
  field shows the model's own name, with the whole one when the pointer rests on it (#163).

## 0.83.0 — 2026-12-31

### Added

- One bot can be shared with someone who is not on the server: on the bot's page, under Sharing, the owner or an admin
  writes their email address. Whoever accepts the invite comes in as a guest. They talk with that bot, in chats of their
  own, keep their own tasks and reminders, and have nothing else there: no bots of their own, no assistant, no team
  spaces, nothing that is open to everyone, and no list of the server's people. A second bot shared with the same
  address needs no second invite, and Settings › People makes a guest a member. Needs a server linked to
  openrustbot.com, this version on it and in the app the invite is sent from.

## 0.82.0 — 2026-12-31

### Added

- DİA can be connected, with the company's server code, a DİA user and the API key DİA sends: bots read its customer
  accounts, stock, invoices, orders, cash and bank records, and change none of them. What they ask may count against the
  company's kontör, so the assistant that follows your work does not look there by itself. Needs this version on the
  server and in the app it is connected from.

### Fixed

- A chat's goal is no longer said to be reached when its command found nothing (`grep`, `diff`) on a Claude bot, or was
  left in the background on a Codezal bot.
- A goal ends when its bot is archived or no longer shared with the person, when its chat is opened to others, and when a
  model's price is not known though the goal has a spending limit. "stop" ends one that waits too, as does `/stop` in
  Telegram, and ending one from its line stops the turn that works on it in every case.
- A goal set anew while the bot is busy is told alone, without the one before it, and a goal no longer gets stuck after a
  restart, a crash or a failure in the server.
- Trying a bot's web address no longer waits without end after the address was given another routine.

## 0.81.0 — 2026-12-31

### Added

- A goal you set for a chat keeps its bot going by itself until a command ends well: write `/goal` in the message box of
  the computer app and give the goal, the command that shows it is reached (`cargo test`, say), how many turns it may
  take and, if you like, how much it may spend. The bot runs the command itself at the end of each turn, and the server
  goes by how it ended, not by the bot's word. The chat shows how far it is; Stop ends it, on the phone too, and only its
  last turn sends a notice. Needs this version on the server and in the computer app.
- A bot's web address can be tried before a service calls it: on the bot's page, an opened address has "Try an example".
  It begins with a call made from the address's filter, or takes one pasted from the service, and shows whether the filter
  lets it through and what the bot would do with it, without doing it. Needs this version on the server and in the
  computer app.
- ↑ in the empty message box of the computer app brings back what you last wrote in the chat, and further presses what
  you wrote before it, to send again or change a little. ↓ goes back.
- The phone app does what the computer's chat does. A chat can be searched, exported, started over, snoozed, archived
  and deleted, and shows its action log. A message can be read aloud, shown as Markdown, forked into a new chat, saved
  as a skill, or gone back to; its link can be previewed. Messages waiting for the bot show over the field, each to
  send now, edit or delete. `/` lists the commands and the bot's skills, and a next message can be suggested.
- Group chats, folders and team spaces are made and changed on the phone too: a group's bots, people and connections; a
  space's members, requests and who sees it; where a bot is kept. With a team on the server the list switches between
  the person's own bots and the team's, a bot waiting for an answer moves to the top, and archived bots are restored or
  deleted in Settings › Spaces and folders.
- The phone's vault keeps all the computer's does: contact details, payment cards, password managers, API documents,
  trap keys, sign-ins brought in from a passwords file, and whether the database is encrypted. WhatsApp accounts are
  linked on the phone, with a code to type when WhatsApp is on that same phone; what bots read of them is chosen there,
  and the messages bots wrote are sent or deleted.
- The phone's settings hold what the computer's do: sign-ins to Claude, ChatGPT, Gemini and OpenCode with added
  accounts, new bots' model and every bot's at once, the models for speech, pictures and videos, rules for all bots,
  mail without asking, the bots' own mail addresses, server health and problems, keys other programs ask with, a QR
  code that connects another device, people's invites, roles and limits with the log of access changes, usage by day,
  plan, routine and person with a CSV, the profile photo, and the import of a Leaf Bot backup. The app's theme, shade
  of dark, accent colour and text size are chosen there.
- Routines are set up on the phone as fully as on the computer: starting from a template, runs on a table's rows, on
  Slack, Teams, Telegram and WhatsApp messages and on calls from known apps, checks on a connection's tool, a table or a
  number's average, hours an interval keeps to, and the WhatsApp numbers a routine writes to by itself. A run waiting
  for approval is answered there with what it brought in view, all routines are paused and resumed together, and the
  days ahead show when each runs, also as an address the phone's calendar follows.
- The phone has the meetings: a transcript pasted or read from a file becomes minutes a bot writes, and their action
  items become tasks. Its day page also shows the promises to keep, what the person keeps asking by hand and could be a
  routine, who is new on the server, the steps waiting for a second yes and what the bots found they don't know.
- A bot's page on the phone has its library with folders, the reviews of its conversations, the rows of its tables to
  add, change and share as CSV, its voice for reading aloud, a face from an emoji or a description, every permission
  mode with its rules, and the steps two people have to allow. A team is made from the person's bots, kept and shared
  as a file, and skills are given to every new bot.
- A bot is taken to another of the person's servers from the phone, as a new bot or as one already there, which changes
  only after what would change was read. On the phone's openrustbot.com page a bot can be asked to set up a new server.
- A bot's computer and its browser are used from the phone. The computer is seen live, woken and taken over with taps,
  drags and the phone's keyboard; the browser is taken over with its tabs and address, a site is forgotten, and a part
  of the page is pointed at for the bot to read about. The bot's answer shows over the page it works on.
- On the phone, the short answers a bot offers under its reply are buttons over the field, and with the whole
  conversation always open what a bot thinks shows as it thinks it. Connections and the profile follow what was changed
  on another device.
- On the phone, the pictures and videos a bot makes or names show under its reply and open one after another, and a
  file a person sent opens from their own message. The cells of a workbook are changed there and the changed copy goes
  back with the next message. With a speech-to-text model chosen, a message can be dictated and read before it is sent.
- Connections are set up on the phone as on the computer: further accounts with names of their own, one's own OAuth app
  or the one another account uses, request headers, a company's certificate, a ready routine once a service is
  connected, and links that fill in a server's form.
- The phone shows a picture of the person's own behind the bot list and the chats, dimmed and blurred as they like, and
  its icon comes in the computer app's colours.
- On the phone a table in a reply is sorted by pressing a column's name and copied as Markdown or CSV, a page a bot
  made opens over the chat and is saved among the apps from its card, and a form's days, numbers and switches are
  picked rather than typed. Notes can be written, pinned, searched and read whole there, with how full the pinned ones
  are; a bot's page lists its skills, which can be deleted together; and tasks can be searched.

### Changed

- A bot's instructions can run to 32,000 characters instead of 20,000, written on its page, by a bot or in a document
  (#147).

### Fixed

- Chats on OpenCode that answer at once no longer wait on, or fail at, one another's writes where OpenCode runs without
  an account or on providers' keys: each has a database of its own. Signed in to an OpenCode account they still share
  one, as copies of that sign-in would sign each other out (#149).
- A picture a bot sends and a message written while it works stay where they came in its answer, on the computer and the
  phone. Before, pictures stood above all of the bot's words, and the whole answer moved under the person's last
  message. Answers saved before this keep the old order.
- The phone's dark theme was called "look.dark" in English.
- On the phone, a group chat goes by its own name and faces instead of its first bot's.
- On the phone, a page moves to what went wrong when a save fails, instead of leaving it out of sight below.
- On the phone, a name changed in the profile shows under the bot list at once, and a bot that runs is no longer said to
  have stopped its work in its settings.
- The iPhone app no longer stays unable to connect once a server holds a very long reply. The phone refused any change
  over 1 MiB, asked for it again at every try and never got past it.
- On Windows over Remote Desktop, the app draws with the faster graphics card instead of the one built into the
  processor, whose AMD driver could hang and restart the computer seconds after the window opened (#144).

## 0.80.0 — 2026-12-30

### Added

- The context limit can also be 300K, 500K or 750K tokens, on the computer and on the phone.
- A skill, "Credit OpenRustBot", for bots that write code: the commits and pull requests the bot makes name OpenRustBot
  as a co-author. Only bots given the skill do so.
- A task on the board can be part of another and can wait for others to be done. A task given to a bot while it waits
  starts by itself once the last of them is done; a goal shows its parts and how many are done. Bots can set both when
  they add or change a task. Needs this version on the server and in each app.
- A skill can be given to all of a person's bots at once, and, by those who look after the server, to every bot on it.
  Changing it there changes it on each bot. A bot's own skill of the same name wins, and one bot can turn the shared one
  off, unless it is locked. Needs this version on the server and in each app.
- Settings › Memory shows what the bots learned: the skills they propose, how many notes and skills each has, and what
  changed in the notes and the skills lately. A change to a skill can be taken back, as one to a note could. Needs this
  version on the server and in each app.
- Settings › Features, for those who look after the server: what the server can do beyond its usual work, each off until
  turned on. The first is "Propose skills for repeated work": once a week each bot looks over what its owner asked it and
  proposes a skill for work that keeps coming back. Nothing is added until the owner accepts.
- You choose what each bot may use of your vault. A bot uses all of it as before until you turn on "Only what I give it"
  under Settings > Vault or on the bot's page; then it has what you give it and what it asked you for. What you take back
  is out of reach at once.
- The server has a vault of its own: those who look after the server keep a key or a sign-in there once and give it to
  the bots that need it. A bot has none of it ungiven.
- Settings > Vault shows what bots used lately from the vault and where it went, for 90 days.
- A bot can have web addresses for other services to call, such as GitHub or a shop, on the bot's page. Each has its own
  signing secret, filter and list of its last calls, and runs one of the bot's routines or work written there. The
  address and the secret are shown once and can be renewed at any time; the bot asks before it changes anything because
  of a call. Needs this version on the server and in each app.
- GitHub can be connected with a short code entered at GitHub from any device, so the server needs no public address and
  the app at GitHub no secret. Other services that offer it can be signed in to that way too. On the server,
  `openrustbot-server github login` does the same from a terminal; see [GitHub](docs/github.md). Needs this version on
  the server and in each app.
- The server's owner can ask for an authenticator app's code beside the access key, under Settings > Connection >
  Security. A new device then needs both, and so does a new pairing code; recovery codes stand in for a lost phone. See
  [Signing in as the owner](docs/people.md#signing-in-as-the-owner). Needs this version on the server and in each app.
- The access key can be changed from the apps, or on the server with `openrustbot access-key --rotate`. The old one stops
  at once and paired devices stay signed in.
- A bot's page says whom it may give work to: labels for what a bot is for, the bots and labels it may ask, give work or
  give tasks, a card before it does, and the bot that takes over when it can't go on. Without a rule every bot may
  write to every other, as before. Needs this version on the server and in each app.
- A bot can have fallback models of its own: when none of its accounts can answer, its message goes down a list of other
  models, accounts and services, and after them to the server's fallback model. Work that already did something is not
  started over. Needs this version on the server and in each app.
- Settings > General says what bots may start by themselves: nothing, reminders, or reminders and following your work,
  with a number of turns a day and, if you want one, a cost of their own. Today shows what they started and can pause it
  until the next morning. What you ask for, your routines included, is never held back by it. Nothing changes until you
  choose; the assistant's switch and the reminder settings moved there from Settings > General and Settings > Memory.
  Needs this version on the server and in each app.
- A bot can look after the server for its owner and admins: see its health, usage and access log, and, with a yes on a
  card each time, repair it and change spending limits. Off until turned on under Settings > Features, then given bot by
  bot, for some days or until taken back. The bot gets no key to the server, and uses its rights only in answer to your
  own message. See [A bot that looks after the server](docs/people.md#a-bot-that-looks-after-the-server). Needs this
  version on the server and in each app.
- A whole team of bots can be made at once, with its first tasks and routines: four come ready under Discover ›
  Ready-made bots, a team can be opened from a file, and one can be written out from bots you have. The page shows all a
  team would make before it is made; no task is begun and routines come switched off. Files are opened and written on the
  computer; see [Team files](docs/team-files.md). Needs this version on the server and in each app.
- One bot can live on several of your servers. Its page takes it to another server, where you pick which bot it is or
  have it made anew; the list then marks it, and its menu opens it there. Its settings are taken from one server to the
  other when you ask, after you have seen what changes. The servers never speak to each other, and chats, files,
  accounts and rights stay where they are. Needs this version on both servers and in the app.
- Files and pictures can be sent in a group chat. The bots it goes to read them, a bot asked about one later finds it,
  and everyone in the chat can open what people sent there. The server refused them until now. The phone attaches
  them there too, and records voice notes.

### Changed

- What a bot comes back to on its own idea no longer wakes it in the night, outside your reminder hours; it comes in the
  morning. A reminder you asked for still comes at its time. Several that come to one chat at once are told in one
  answer.
- An app added with the access key gets a session of its own instead of keeping the key, so it is listed among the
  signed-in devices and can be signed out there. An app added earlier keeps using the key until it is added again.
- The server refuses an address for a while after ten wrong pairing codes or keys from it.
- The computer shows no notification while the app's window is in front, whatever chat it shows: the window marks the
  chats with something new itself. In the background they come as before.

### Fixed

- A service that refuses a sign-in while answering as if it went well, as GitHub does, is now shown with its reason. It
  was reported as having sent no access token.
- A bot kept from the person's other bots because its chat is shared tries again when the person asks again. It took the
  refusal for a lasting rule, noted it down, and went on refusing after the sharing had ended.
- The box of the chat beside grows with its text, up to eight lines. It kept to one line, and a longer message pushed
  the send button out of the window. Enter there also follows the choice of key that sends.
- A power cut while the server makes its secret key no longer leaves a damaged file that keeps it from starting. A key
  file damaged some other way is named, with what to do about it; an access key filled with zeros was taken for
  a good one.
- When the server on this computer cannot start, the app says why at once. It showed its opening screen for fifteen
  seconds and then one line that was cut off before the reason, which stood only in the server's log.
- While a Mac or a Linux computer runs low on memory, agents left open without work are closed after two minutes. Up to
  six stayed open however little memory was left, which could bring a small machine to a standstill.

## 0.79.0 — 2026-12-29

### Fixed

- A bot that stops in the middle of its answer to sum up a long chat says so, and for how long it has been at it. For a
  minute or two the chat only said that it worked, which read as stuck, and stopping it there started the summary over.
  Claude and Codex bots; the apps need this version, and the server too.
- A Claude chat that is nearly full is summed up after five minutes of rest, as a Codex one is, rather than after fifty,
  so the next message seldom has to wait for it.

## 0.78.0 — 2026-12-28

### Added

- A chat read on one device is read on the person's others: the dot goes there too, and the chat opens after what was
  read. An answer that comes in a window left open stays new on the phone until the person is back at the computer. Each
  app needs this version, and the server too.

### Fixed

- A bot signs in again on pages that ask for the password "once more", as many languages say with the same word as
  "new", on pages with a sign-up beside the sign-in, and where a PIN stands under the password. It took these for pages
  that ask for a new password. A field the bot names itself gets the username with it.
- A message written while a chat's session was filling up for the last time goes to the new session too. It went to the
  old one and failed.
- Forgetting a site in a bot's browser also forgets a sign-in that another bot on the profile made meanwhile, and what
  the site's pages keep under its other addresses, with or without www and below it.
- A bot also moves to its backup account early when the limit that is nearly used up is of its own model only. The
  choice is no longer shown for Antigravity, whose limits cannot be read that way.
- A bot whose backup accounts were taken off by a change of engine no longer asks to save changes nobody made.
- A skill given to new bots can be taken back after the bot it came from is gone. The button shows the skill of the bot
  it was chosen on, not another bot's of the same name, and is not shown on bots of other people, where it only failed.
- The problems page no longer says that a device found no way to the server when a phone's app was only put away while it
  connected. The device now says it itself, once it has tried every way; what was guessed before is taken off the page.
- A device that finds no way to its server tries again after ten seconds. It waited thirty.

## 0.77.0 — 2026-12-28

### Fixed

- A bot fills in fields whose value is picked rather than typed in its browser: dates, times, months, weeks, colours and
  sliders. Text put into one left it empty, and pressed as keys it became another date. A value the field does not take
  is refused with how the field is written and its limits.
- A bot that reads a WhatsApp chat is told which message an answer quotes, and in the chat with yourself your quote goes
  with your words. Which message was meant was kept but never told.
- A message sent from the phone while the connection broke off no longer comes twice when it is sent again before the app
  is closed, and one that had arrived after all is not put back into the field.
- A routine's schedule that names something its kind does not have, such as a time zone inside it, is refused and says
  so. It was left out in silence, and the routine ran at another time than the bot had said.
- A voice call whose session Google no longer takes up goes on in a new one. It ended.
- The chat says so when OpenAI gives a message to another model than the bot's.
- An emoji a Claude bot leaves as its whole answer costs no second request, which asked it for words after all.
- A Claude account at its spending limit is told in plain words what to do, not with a command of Claude Code's terminal.
- Searching names finds them without their accents, on the phone and in the desktop app: "gunay" finds "Günay".
- The address of an own model server is kept with its `/v1` when only that lists models, so one typed without it works.
- When a bot asks a second one and that one passes the work to a third, the third's answer comes back to the bot that
  asked first. It stopped at the second until now, and the person waited for something that had already come.
- An answer that is only an emoji leaves nothing else in the chat. Claude Code could add a stray line to it.
- A damaged PDF no longer passes for one with empty pages: the bot is told what could not be read, and still reads the
  other pages when one cannot be drawn.
- A WhatsApp message to a number without an account says so, and that the number may be mistyped or lack its country
  code.
- A chat on Gemini whose kept session the service refuses goes on in a new one.
- `/start` in a paired Telegram chat is answered. It was met with silence.
- On the phone, what was filled in on a card stays when the chat or the app is left before it is sent. Secret fields
  are not kept.
- The phone reaches a server on a Tailscale address over plain http, and so does sharing to a bot from another app.
- A voice note that cannot start says that a call or another app may be using the microphone.

## 0.76.0 — 2026-12-28

### Fixed

- A laptop taken from a network with a proxy to one without, or the other way, keeps its bots working. The proxy was read
  once, as the server started, and the server goes on after the app is closed.
- The proxy of one network interface alone, such as a VPN's, is no longer taken for the whole computer's, and a model on
  the local network whose name has no dot is reached without the proxy where the settings say so.
- The desktop's update check leaves the proxy out for the addresses the computer's settings leave out.
- Correcting the username of a login a site refused changes that login. It was kept as a second one, and the bot then had
  to ask which to use.
- A Codex turn that meets a connection too old to be used is asked again over a new one. It ended with the advice to check
  the internet connection.
- A bot reading another bot's chat is told that work still runs there however many chats that bot works in.
- `<br>` in a table's cell breaks the line in the bot dock and in answers about the screen too.
- What a mail says after a picture placed in its text is read too, in a bot's own mailbox and in a saved mail. The bot
  saw only what came before the first picture.
- A bot on Google's Antigravity or Gemini gets the answer of a tool that takes longer than three minutes, such as a card
  answered late, another bot's answer or a video. Its agent gave the call up at three minutes, and the answer was lost
  or the work done twice.
- A video asked for still comes to the chat when its turn is stopped while it is made. It was paid for and lost.
- Deleting a chat, a bot or a routine, or taking a bot out of a group chat, also removes what the agents keep of it in
  their own folders: Claude's record of the session and its notes on a folder made for that chat or bot, and the
  sessions of an agent that can delete them, such as OpenCode's. Those stayed there. A chat started over keeps no note
  of its session before, so that one stays until the agent clears it itself.
- The card that asks about a Gmail draft shows all of its text, also what comes after a picture. It showed the first
  part only, while all of it was sent. A routine started by a mail reads the whole mail the same way.
- A routine whose agent was not ready in time is tried again once after a few minutes, as is one whose agent crashed at
  the start.
- "Run out of credits" and "add a payment method" are read as money having run out, so the bot goes on with its backup.
- A one-time routine whose last day is before its time is refused with the reason. It was saved and never ran.
- A bot sees which of the person's other bots are working now, and is told that one that did not answer in time still
  has its message, so that the same work is not given twice.
- A bot moves to its backup account when a provider closed the account it runs on, as Google does for a breach of its
  terms. It stopped with the provider's error.
- A page that fills its password field with stars no longer has them kept in the vault as the password.
- A file sent in a Slack channel shared with another workspace reaches the bot, voice clips too. Such a message, when it
  had no words, got no answer.
- A WhatsApp message whose content only the phone gets, as one to be seen once, keeps its place in what a bot reads, so
  the bot knows it is there.
- A WhatsApp message to a Brazilian or Mexican number goes to the way of writing it that has the account; it went to the
  one the bot was given, which may reach nobody.
- Sites that save a sign-in only as their page is left get to do so before a bot's tab or browser is closed.

## 0.75.0 — 2026-12-28

### Added

- A bot may keep its page open for the person, up to an hour: a code to scan or a sign-in left for them was often gone
  when they came, as the browser closes a few minutes after the bot's last step. A shortage of memory still closes it.
- What is written in the desktop app and not sent is there again after a restart, in each chat, and so are the messages
  that had not gone yet. Files are not kept: a message that had some waits, and says so.
- A bot with backup accounts can move to the next one a little before the limit, with 2 to 30% of its plan left, so a
  limit no longer stops it halfway through a piece of work. A chat at work when it moves says so, and the bot goes back
  to its own account once that plan starts over. The choice is on the bot's page, with its backup accounts.
- A skill can be given to every new bot: the button is on the skill's line in the box of a bot's skills. A new bot gets
  the skill as that bot has it then.
- One site can be forgotten in a bot's browser, its sign-in included, from the bar over the page. The other sites stay
  signed in.
- A bot that asks a question may say on the card what it does if nobody answers; it then goes on after ten minutes and
  says what it assumed, instead of waiting an hour. It does so only for choices that are easy to undo.
- A bot reads places, polls, contacts and stickers sent on WhatsApp, and gets round videos as files. It was told
  nothing of them.

### Fixed

- Work that waits for an account at its limit goes on as soon as the account has room again: when the plan is bought up
  or the limit is lifted before its time. It waited for the time first said.
- A recording made while the microphone was muted is no longer sent, on the desktop and the phone, where words were made
  up for it. The app says that no sound comes while there is time to record again.
- A routine whose agent crashed before its first step starts once more a few minutes later, instead of at its next time.
- In a WhatsApp chat a bot reads whom a message names, instead of a row of digits.
- When a thread's or a task's report says only what the person already read in the chat, the bot may leave it there
  without another message and notice. Work that stopped before it was done is always told.
- A password or a code a bot asks for in the chat beside the main one is typed masked, as in the main one, and what was
  written there comes back when the pane is opened again.
- A bot that asks a question with an option no card can show in full is told so, instead of the option losing a part.
- Behind a proxy, agents reach the tools the server gives them again. Codex sent even its calls to this computer to the
  proxy, so its bots worked without their tools; addresses of the computer itself never go through it now.
- Token counts of agents that report what they read from their cache beside what they were sent are right.
- A bot's page says when Slack, Discord or Telegram cannot be reached, and why, until it is reached again. It said it was
  connected through the whole outage.
- Signing in again to a connection whose service forgot this app works. It failed every time, until the connection was
  removed and added anew.
- A bot can give a file through the button of a form that a page shows from another site, as many job and support forms
  are.
- Pictures inside a mail's text are kept with its other files, also when they have no name.
- An API key pasted with characters that show as nothing is cleaned, and one with a letter no key has is refused at once.
  Such a key was taken, and every request with it failed.
- A page that asks for a new password no longer gets the one kept in the vault, which the site would have set again as
  the new one; the bot is told what the page asks for.
- The field for a sign-in code is found on pages in other languages too, not only by its English label.
- A chat whose session filled up again right after each time it was summed up stopped at every message. The next message
  goes to a new session that is told the recent conversation. So does one whose session holds a picture the AI's service
  cannot read.
- A connection's sign-in whose renewal was cut off on its way is asked for again at once, instead of failing until the
  next try.
- The phone's list of bots shows at once which bots were muted or unmuted on a computer, also when it happened while
  the phone was away.

## 0.74.0 — 2026-12-28

### Fixed

- A bot muted or unmuted on the phone, or on another computer, shows so at once in a desktop app that is already open.
  It showed only once the app had read the choices again.
- A chat on Codex whose saved session was left empty, as by a full disk or a cut in power, goes on in a new session that
  is told the chat. Every message in it failed until now.
- Work a bot left running in the background is no longer ended when the bot could go back to its first account. The
  bot goes back once the work is done, or at once when the account it is on reaches its limit.
- OpenCode's "rate-limit" is taken for the limit it is, so the next account answers. A Codex connection that reached its
  age is not taken for one, and the account does not rest for it.
- Words in angle brackets, as in "put `<name>` here", were missing from a bot's answers on the desktop. They are shown as
  written, and `<br>` in a table's cell breaks the line there, on the desktop and the phone.
- A mail whose plain text only says "view this mail in your browser" is read with the words of its HTML.
- Dictation with OpenAI's `gpt-transcribe` is told the language in the field that model reads.
- When a site refuses a password kept in the vault, the bot asks for the right one on a card, and it replaces the old
  one. For a login of a password manager the bot says to change it there.
- A bot that reads the person's other chats is told when a bot is still working in one, so it does not take that work
  for lost.
- On a Mac or a PC whose network settings name a proxy, the server the app starts, its agents and the app's update
  check go through it. A configuration script (PAC) and a SOCKS proxy are not read.

## 0.73.0 — 2026-12-28

### Added

- In Arabic the desktop app is laid out from right to left: the list of bots is at the right, and menus, arrows, drags
  and the window's own buttons follow. Charts, a routine's canvas, documents, spreadsheets, the bot's computer and the
  pages in its browser keep their own direction.

### Fixed

- About 500 texts of the app, the server and the phone came in English in the languages other than English and Turkish.
  They are written in all fifteen now, and the names of macOS's permissions are the ones System Settings shows.
- A failed run that will be tried again said in English that it had been tried already.

## 0.72.0 — 2026-12-28

### Added

- The server downloads OpenCode itself, at a pinned version (2.4.4, about 130 MB), after the other agents. An `opencode`
  on the server's PATH that is not older is run in its place.
- OpenCode is signed in to an OpenCode account from Settings › Subscriptions, with a code to enter on opencode.ai, and
  signed out there.
- A bot on OpenCode can ask first, and run routines that only look. Every step but reading in its folders is asked
  about, whatever its working folder's or the person's OpenCode settings say. The note under 0.22.0 said so already,
  but the server refused such a bot until now.
- ChatGPT, Google and OpenCode can have more than one account, as Claude could: each is added and signed in on the
  service's page under Settings › Subscriptions. A bot's page picks its account and its backups, on the phone too, and a
  bot at its account's limit goes on with the next one.

### Changed

- A turn waits only for the download of its own agent, not for all of them.
- OpenCode Go is used through the OpenCode account it belongs to: its models are among OpenCode's, the chat shows how
  much of it is used, and its limit rests apart from the account's free models. Settings › Providers offers a key for it
  only to who already gave one or whose bots run on it by key; their bots go on as they were.

### Fixed

- On the phone too a chat with new messages opens on the first of them, under a "New messages" line, and not at its end.
  It does so when a notice opened the app and the messages come a moment later, and when you come back to the app on the
  chat you left. With nothing new it opens at its end as before.
- "Check for Updates…" in the app's menu, in the menu bar icon's menu and in the finder opens Settings › About, where
  the answer is shown, and not the page of Settings that was open last.
- Settings › About shows the app's own icon, in the colour picked for it, and not a green bot's face.
- In the desktop app the line of a message between two bots opens when pressed and shows what they wrote, and its count
  follows their messages. The line stayed as it was first drawn.
- A muted bot carries a struck-out bell in the desktop app's list, beside the time, and on its face among the pinned bots
  and in the folded list. A mute with an end set on the phone is over in the app too once that time passes.

## 0.71.0 — 2026-12-27

### Added

- Settings › Problems, for the server's owner, in the desktop app: what went wrong on the server, a line for each kind
  with how often and when it last came. Errors and crashes come first; warnings and trouble in the network or a library
  are kept apart. A line opens to its words, which can be copied as a report, taken as dealt with or silenced. What
  looks like a password or a key is hidden before it is kept, and nothing leaves the server unless the owner sends it.
- The owner's phones are told when something new goes wrong on the server, or a known problem suddenly comes far more
  often: at most every three hours, and only that there is a problem. It can be turned off on the same page. What
  comes in the first day is taken as known.
- The desktop and phone apps' own crashes come to the same page. An app keeps why it stopped and tells the server it opens
  next, for everyone who uses that server. On the phone iOS tells of the crash, as places in the app's code rather than
  words. A crash inside the system's own parts, such as the graphics driver, is not seen on a computer.
- "Send report" on a problem sends it to the makers of OpenRustBot. The whole text shows first, and nothing goes without
  a yes. The button shows once the server is linked to openrustbot.com and openrustbot.com takes reports.
- An answer that failed can be reported from the chat it failed in, on the phone and in the desktop app. The phone shows
  the error in a box that stays short, and "Details" opens all of it there, in a part that scrolls. The server's owner
  reads there what a report says, with what looks like a password or a key hidden and none of the chat's words in it,
  and can send it, or copy it where no report can be sent. On the desktop "Details" opens the same words in a window.
- In the Docker image, Claude bots and the agents that speak the Agent Client Protocol run behind the system's walls, as
  Codex and codezal bots do: their commands reach the bot's own folders, and not the database, the keys or another bot's
  folders. Chats go on where they were. Each gets a home of its own, with the programs installed for the bots, the
  person's git settings and folders like `Downloads` in it; anything else a bot had put in the home (`/data`) is closed
  to it from now on: move it to the bot's folder. `OPENRUSTBOT_CLAUDE_WALLS=false` and `OPENRUSTBOT_AGENT_WALLS=false` turn the
  walls off (docs/sandbox.md).
- An archived bot can be deleted for good, by its owner, under Settings › Spaces and folders in the desktop app. Its
  chats, routines, notes, files and computer go with it, and the chats of those it was shared with. A project folder it
  worked in, the group chats other bots are in, the tasks on a board and what was spent stay.

### Changed

- The desktop's dark look is a dark grey instead of near black, with cards, menus and the message box a clear step over
  the page and softer words. The list's column stands a little over the chat, and the bot's panel shares the chat's
  ground. What is open in the list, in the settings and in a row of tabs takes a little of the accent colour. Graphite
  is the base, and the other three shades are made from the same steps.
- The desktop's light look has a white page, bot panel and message box, with replies on a light grey and the list's
  column a grey beside them. What is open takes a pale tint of the accent colour there too.
- The desktop has a pure black look beside the dark greys, and Settings › Appearance can give the right panel the
  sidebar's colour instead of the chat's.
- Following the computer's light or dark is a card among the looks, drawn half light and half in the dark shade picked
  last, instead of a switch under them.

### Fixed

- Settings › Problems no longer fills with errors from every connection of a phone or computer from elsewhere. The
  connection library tries each way there might be and logged the ones that lead nowhere as errors, though another
  worked. It now leaves out IPv6 on a server without it and TURN addresses it cannot use, its tries are not kept as
  problems, and the server says so itself when a device really found no way to it. The relay being away for a moment,
  as during an update, is no problem either; two minutes is.
- With the narrow reading width, a message's buttons stand at the middle of its height rather than by its last line. Of
  an answer longer than the window they stay in view at the top while it is read from its end. The other widths keep
  them under the message.
- A bot is told the full path of the file a connection's long answer is kept in, beside its place in the working folder.
  A search from the root does not find that file behind the system's walls, so a bot could go on without the rest.
- A bot with full access is no longer stopped by the paths written in its commands. Its own files named from a folder
  inside its own (`cd site; cat ../notes`), a pattern or a script it wrote were taken for the server's data and the step
  was refused, which left long work halfway. The file tools are still refused that data, the commands that wipe a disk
  are still never run, and the system's walls hold what a bot's commands reach (docs/sandbox.md).
- A command that would remove the server's data folder, or a folder in it that holds every bot's work (`rm -rf ../*`
  from a bot's own folder), is never run, in any chat.
- A file left in a chat's Codex home replaces the login of every Codex bot only when it renews that login: it still holds
  its keys and is the same account's. A renewed login that cannot be read at that moment is kept for the next try.
- Command rules and hooks written into a chat's Codex home are removed at each start, so a bot cannot let its own commands
  past the check.
- On the computer a chat with new messages opens on the first of them, under the "New messages" line, and not at its
  end, where a long answer had to be scrolled back to its start. The chat already open does the same when you come back
  to the window. With nothing new it opens at its end as before.
- The computer's notifications come only for what is meant for you, as the phone's do. They came as well for a bot with
  nothing to tell (`NO_REPLY`), for what bots write to each other, for an answer you stopped, for each part of a long
  work in a group chat and for a routine's trial. The last two need the server updated too.

## 0.70.0 — 2026-12-26

### Added

- While someone writes in a group chat, or in a bot's chat shared with others, the others see "Ada is typing…" under the
  messages and in the list, in the desktop app and on the phone. It goes when their message comes, when they empty the
  box, or a few seconds after they stop. Only that they write is told, not what.

### Fixed

- A press on the picture of an item on a card opens it large, in the desktop app and on the phone. The card shows only
  the part of it that fits, and there was no way to see the rest.
- Phones stay quiet while you work in the OpenRustBot window on a computer whose system settings refuse the app's
  notifications. Each question you answered there went to the phones as well.
- A bot with a computer can give a web page the files in its own folders: they are copied to the computer first, whose
  browser reads only its own disk. Before, the site got an empty file while the bot was told that it had been given. A
  path that is neither in the bot's folders nor on the computer is now refused in words.
- A file opened on the phone can always be closed: its name, sharing and a close button stay above it. The close button
  hid itself once a picture had loaded and came back only at a tap on the picture, so there seemed to be no way back.
- A bot in a group chat with other people finishes its work instead of stopping after each part of it. It is told to do
  the whole of what it was asked, and when it ends a turn with work left it goes on by itself, up to 30 times after a
  message; the chat is told when it stops there. What someone writes goes first, and Stop ends it. Before, a long work
  waited for someone to write "go on" after every part.
- A Codex bot no longer loses its commands and file changes for a whole answer after the server restarts. A goal the
  model had set in Codex made it start a turn of its own, in a sandbox that cannot run in a container, and could go on
  after an answer where no one saw it. Codex's own goals are off in chats; the server lets a bot go on with its work.
- A call to a connected service that answers "too many requests" waits as long as the service asks, up to a minute, and
  is made again. Before, the bot was told of each refusal and asked again at once.
- A routine that only looks and reports can read your connected services, such as mail and sheets, with the tools that
  only read. It was refused those too, and could only report that it had seen nothing. Your rules
  for the bot hold there as well, a run that words from outside started keeps out of them, and once a run has read one
  it opens no web address any more.
- A daily routine that asks a question no longer leaves out every other day. The question of the day before, still
  unanswered, held the next run back when it was about to run out anyway; now it makes way for that run.
- A connected service may answer with up to 32 MB, where 8 MB was the most: files of a few megabytes from Drive could
  not be read.
- A Claude bot with full access on a server without the command sandbox can go through the long tool results of its own
  session, and its own notes, with commands. They were refused as part of the server's data.
- The question whether to open a chat to those its bot is shared with no longer comes when there is nobody to open it
  to, and such a chat is not held to a shared one's limits.
- A file given to a connection's tool by its path arrives as it is where the tool encodes it itself, as GitHub's does.
  It was encoded twice, and nobody could read it.

## 0.69.0 — 2026-12-25

### Added

- "Send now" beside a message the bot has yet to read, in the desktop app: the work under way stops and the bot reads the
  message at once. A routine or a task is stopped only after you confirm it.
- KolayBi can be connected, in two parts, as each takes a key of its own. "KolayBi" is its tool server: reading and
  adding invoices, customers, products and payments. "KolayBi API" does what that one cannot: send and cancel e-invoices
  and e-archive invoices, keep a document's PDF, read the movements of connected banks and match them with invoices,
  delete records, and transfer between accounts. Before each step that sends an official document, deletes or books
  money, a card asks you, naming the record as KolayBi has it, whatever the bot's mode; so does preparing a document
  with an e-mail address or payment details of the bot's.

### Changed

- The following of the person's work keeps fifty open matters, not twenty. A person with much going on filled the list,
  and what came after was only named in the chat, where it was easily forgotten.
- In a chat you share with those who use the bot, the bot can again change itself and your other bots when you ask:
  their settings, their skills, archiving one. It shows the change on a card first, as others write there too. When
  someone else wrote last, it still changes nothing. Another bot's instructions are not changed from there, as the bot
  cannot read them first.

### Fixed

- In a shared chat, someone else could answer the cards that ask before a mail is sent from your account or a saved
  password is used. Only the chat's owner answers them now, as was already so for a bot's approvals, and the apps show
  the others no buttons on them. What the others write no longer answers a card another bot shows there either.
- A bot's skills open as one list with a switch each: its own, those of your other bots and the catalog's, so a skill
  you have is turned on for another bot there. A bot without skills opened an empty form and offered none of them.
- A long skill could not be given to another bot by asking for it, nor long instructions changed: past 6,000 characters
  the bot sent you to the bot's page. The card now shows them whole, however long, in a box that scrolls, and your yes
  is enough. In Telegram a card too long for one message says that it waits in the app.
- What a shared chat keeps from those it is shared with could be had by asking the bot to do it in a thread, through a
  task or by another bot. Such work is now held to the same limits as the chat it came from.
- A link in a bot's reply to a file with spaces in its name did nothing when pressed, on the desktop and the phone. It
  opens the file now.
- The desktop app said a message was waiting when the bot had already read it. The server now tells which messages wait,
  and whether the bot reads them once the step it is on ends or in a turn of their own.
- The phone app looked stuck when you came back to it, then all the messages appeared at once. What came while you were
  away is now shown in one go instead of message by message, and a connection that died meanwhile is made again at
  once, without waiting for it to answer.
- A bot that corrects what it asks of a tool after each error is no longer stopped at the fifth: only the same call
  made again unchanged is, and one that keeps changing is stopped at the twelfth. For a Codex bot, or one of another
  engine, any five failures in a row through a connection with many tools counted as the same step.
- When a connection's tool answers a Codex bot with an error, the step and the line that says why the turn was stopped
  show that error. A step that runs a tool by name says which one.
- A step that failed shows the end of what its command wrote, where the error is, rather than its first lines.
- A bot is no longer told to wait for a card that is not its own to wait for, and hears that nobody answered before its
  own call runs out of time.
- Bots searching earlier chats see which messages were a routine's prompt rather than typed by you, and can read a long
  message they found whole.
- A bot refused a step into the server's data folder is told which path was refused and which folders it may use.
- A codezal bot is told why a step was refused, instead of that you declined it, once its codezal reads the reason.
- A routine that hands part of its work to a helper is told to wait for the result before it ends, and to say so when it
  could not do its work instead of being shown as done.
- A bot no longer says it has no browser because of a switch that is gone.

## 0.68.0 — 2026-12-24

### Added

- What to follow up and what the assistant found can be put off with "Later", on the desktop and the phone: it leaves
  Today and comes back the next morning, and nothing about it is sent till then. Until now a matter not for today could
  only be closed, or passed over every time.
- Settings › Memory sets the hours you are reminded in, eight to nine in the evening until you change them. They are
  read in the time zone of the app you used last, not the server's, whose morning could be your night.
- A bot can wait for someone's mail: "I'll send the contract once Ada approves" wakes it in that chat within minutes of
  Ada writing, through Gmail or Outlook. It looks with no AI for two weeks at most, and only whether a mail came; the bot
  then reads it as it reads any other. A look at what a chat leaves to do sets this by itself, and a bot can set it when
  asked.
- The assistant following your work compares what is ahead in your calendar with what you agreed to in chats and mails,
  and brings up two plans that cannot both be kept, with a message ready to move one. This reaches those who switched it
  on before, too.

### Changed

- What a server asks a small model beside the chats now works for Codex bots too: noticing what to follow up, going over
  a chat to update notes, and the checks a routine makes before it runs. It is asked of the light model Codex offers,
  with no tools, and is counted on your Codex plan; the switches in Settings › Memory turn off the first two.
- The looks at what chats leave to do are counted for each person, 12 a day, where a whole server shared 12.
- When six notices of the assistant following your work in a row get no reaction, it looks once a day until you write in
  that chat, react to one or close or put off a matter.

### Fixed

- A chat that went quiet after the day's looks were used up was never looked at, unless more was said in it. It is
  looked at in the days after, a few a day, so that what you say on a new day is still noticed that day.
- The server's memory grew with every chat used since it started: each thread, task and routine run kept its worker for
  good. A chat at rest now lets it go, and the next message is answered as before. What is kept in memory about a chat
  goes when the chat is deleted.
- The desktop app kept every picture and video frame it had shown in memory until it was closed. When you move to
  another chat, those seen longest ago are let go of past 64 MB, and come back from the disk when you return.
- An answer of a bot on ChatGPT that went on while its steps ran came out in several bubbles, cut in the middle of
  words. It stays one message.
- On the phone, a file a bot links in its reply opens when the link is pressed, and a link to a chat opens that chat in
  the app.

## 0.67.0 — 2026-12-23

### Fixed

- A file a bot on ChatGPT made and linked in its reply, such as a table or a report, opens on the desktop when the link
  is pressed. Such a link starts with `sandbox:`, which the app took for a kind of address it does not open, so the
  press did nothing and said nothing. This holds for links in earlier messages too, as long as the file is still there.

## 0.66.0 — 2026-12-23

### Added

- The one who made a group chat can open connections of theirs to it, one by one, in its settings on the desktop, so its
  bots can work in a shared table while others are in the chat. Until now they reached none, whoever asked. A call that
  may change something waits on a card that only the one who made the chat can answer; "Always allow" on it holds for
  that chat alone, and closing the connection there takes it back.

### Changed

- In a group chat with others in it, every card is answered by the one who made the chat, on the desktop and the phone.

## 0.65.0 — 2026-12-23

### Added

- Work a Claude bot leaves running in the background (a command, a sub-agent) shows over the message field on the
  desktop and the phone, each with a Stop of its own. It went on unseen before, and Stop, which ends an answer, did not
  reach it.
- Bots, routines and the assistant following your work see when someone mentions you in a WhatsApp group they may read,
  and that you have not written there since. Before, a question put to you in a group looked like the rest of its talk.
- A bot searching its chats finds the steps it took there too: the tool, what it was for and why it failed. It read only
  what was said, so what it had done without speaking of it was not found, and could be done again.
- While a Claude bot writes or edits a file, a line over the message field on the desktop and the phone names it and counts
  its lines as they come; a press shows the last of them. A long file showed nothing until it was done, so one that went
  the wrong way could not be stopped sooner.
- The person's own bots on a server elsewhere can use the Mac the desktop app runs on, which only the bots of that
  Mac's own server could. It is off until switched on for that server in Settings › This Mac. The app itself then asks
  on the Mac, not the server on a card, and the yes ends with the bot's work, half an hour at the longest.
- A voice note goes to a Codex bot as sound, beside its words, for a model that hears; so it does to a command-line
  agent that says it takes sound.
- A bot's page sent to someone shows its name, and its own description where it has one, in the chat or social app it
  is sent in, instead of a bare address.
- The account service holds back sign-in codes asked for from one network (20 an hour) and for addresses new to it (200
  an hour in all), so nobody can have it mail strangers. `--caller-header` names the proxy's header with the caller's
  address.
- A routine can run for each new mail in the person's Outlook inbox, with the same filter as for Gmail. The routine says
  so when it cannot read the mailbox.
- A routine can run for each message in a Telegram group the bot is in, whoever writes it. The routine names its group,
  by the number the bot tells when its person writes `/id` there or by a public group's `@username`, and a filter picks
  by sender, group and words. `docs/chat-apps.md` says what Telegram needs for the bot to see a group's messages.
- Settings › Providers on the desktop lists the person's bots with the connection, the model and the effort of each, to
  change in one place, and gives all of them the same model or effort at once.

### Changed

- A bot asks before a connected app's tool spends credits there, whatever its mode: one with full access asks too, and one
  that decides by itself does not decide this. A tool counts when its own description says a call costs credits. "Always
  allow" on the card, or for 12 hours, lets that tool go on; a routine whose step uses such a tool asks once this way.
  A routine can no longer watch such a tool for a change, as each look would spend credits with nobody asked.
- A turn cut off by a lost connection or an overloaded model after the bot had taken a step carries on once, by itself,
  from where it stopped, and the chat says so. It ended there before, as running it again could repeat the step.
- Work nobody asked for just now (a routine, a follow-up) waits for a Codex bot too once its plan's allowance is 95%
  used, as it did for Claude, so what is left is kept for the person's own messages.
- A long Codex chat is summed up while it rests, once it fills three quarters of what the model can take in, so the
  person does not wait for that in the middle of a turn.

### Fixed

- A bot uses the buttons and fields of a dialog open on a web page that the site marks as hidden from screen readers, as
  some sign-in windows are. It saw the dialog's words and could press nothing in it.
- One tool refused for a permission no longer signs the whole connection out. The others go on working, the bot says
  what is missing, and signing in again in Settings › Connections asks for that permission too.
- A chat on a Gemini or Antigravity bot that gathered more pictures than the service takes goes on in a new session.
  Every message after failed the same way.
- In a voice call the bot's question is told, with its choices, as soon as it is asked. The call fell silent until the
  question was answered on the screen.
- An update whose download is refused offers the release's page beside "Check now", which could bring the same file.
- The first turn of a Claude bot after the server starts counts what its sub-agents wrote.
- An app whose sign-in server refuses tokens that renew themselves connects. The registration asked for them always, and
  such a server turned the whole registration down; it is asked again without them.
- On Linux an agent and what it left running in the background end with the server when it crashes or is killed. They
  went on with nobody reading them.
- A bot does not use the Mac's screen from a chat others write in too: their words could have steered it on a machine
  that is not theirs. The person asks for it in a chat of their own.
- Words a speech-to-text model writes over and over, as it can on silence or music, are kept once.
- A file in a WhatsApp message that waited so long that WhatsApp let it go is asked of the phone again, as WhatsApp's
  own apps do. The bot was told it could not be fetched.
- A question with very long words, such as a bot's new instructions to allow, can be answered in the strip at the top of
  the Mac's screen: the words scroll, and the buttons stay below them. They were pushed out of sight.
- `NO_REPLY`, with which a bot says it has nothing to tell, no longer shows in the chat or in a phone's notice when the
  bot wrote something before it. A routine's run that ends so is taken out with the notes on the way; elsewhere what the
  bot wrote stays, without the word.
- A connected service that asks to be signed in to again has a button for it on the phone too.

## 0.64.0 — 2026-12-23

### Added

- Sharing a bot shares its owner's main chat with it: the others see its latest messages, both write in it, and what
  either writes reaches the other at once. A line over the chat says who reads it. A bot shared before this keeps its
  chat to the owner until they say yes once. Deleting the chat and answering an approval stay with the owner, and the
  bot does not read the owner's other chats there.
- Venice can be chosen as the provider of a bot that runs with an API key, with its models' names and prices.
- The assistant's panel, on the desktop and the phone, says whether it follows the person's work, when it last looked
  and when it looks next, with the switch and "Look now".
- The phone opens with the figures running in under the name, as the desktop does.
- On the desktop a picture or a video pressed in a chat or the library opens large over the window, with arrows (and the
  arrow keys) to the others there. Animated GIF, WebP and PNG pictures play.
- A bot reads a mail kept as a file (`.eml`): who it is from and to, its words, and the files in it, which it keeps in
  its folder to open. Before, it saw the raw text, with attachments as unreadable letters.
- A link on a web page can fill in a tool server for the desktop to connect to
  (`openrustbot://mcp/install?name=…&config=…`). The form opens with the name and the address, says that a link filled
  it, and nothing is added until the person presses the button. A link that would run a command on the computer or
  brings a key of its own is refused.
- Outlook can be connected, with a work or a personal Microsoft account: bots find and read mail, keep its files, write
  drafts, send and answer, look at the calendar, find free time, and make, change and answer events. A bot set to
  ask first shows a mail, or an event with people invited, on a card before it goes, as with Gmail. It signs in
  through the person's own app at Microsoft; `docs/outlook.md` says how to make it.
- A cell of an Excel file open beside the chat is changed by hand: select it and type, or press it twice. The totals
  follow at once. The changed file goes with the person's next message, so the bot sees what they changed, and the file
  they opened stays as it was.
- Pointing at a part of the page: in the desktop's view of the bot's browser, a press marks a button, a picture or a
  paragraph, and the next message tells the bot which one is meant.
- Each person chooses which kinds of news they are told of, on the desktop and the phone.
- Usage says what the work done on AI plans would have cost by the call this month. Turns from before this version are
  not counted, as it was not kept whether they ran on a plan.
- The phone has a widget for the home and lock screens with what the bots wrote last, a number on the app's icon for the
  chats that wait to be read, and "Ask a bot" and "Open the chat" for Shortcuts, Siri, Control Center and the Action
  button. With the app's lock on, the widget shows no words and "Ask a bot" does not run.

### Changed

- The following of the person's work no longer shows as a routine, which they never made: it is left out of the
  routines in Settings, on Today, in search, in the days ahead and in the calendar feed, "Pause all" leaves it to its
  own switch, the chat says "Looking over your work", and what it found has a list of its own on Today. When the
  assistant's sign-in is refused, or its looks keep failing, the message says it cannot look over the work, not that a
  routine waits or fails.
- The assistant following the person's work no longer spends their AI allowance on a look with nothing to find. Before
  each look at its time, but the day's first and the one that goes over the week, the server checks without AI whether
  anything came since the last one: words to a bot or in a chat others write in, WhatsApp, Gmail (promotions and
  social mail aside), a changed event in Google Calendar, a meeting's minutes, a task, a bot's question, a connection
  just signed in. With nothing new the look is left out and counts as one. It goes as before when that cannot be told:
  another connected service it can read, a chat app the assistant is in, a read that failed, or instructions or
  settings the person changed. "Look now" always looks.
- Resting the pointer on a face in the desktop's folded list shows a card beside it with the bot's or the group chat's
  name and last words, or the question it waits on, where only the name showed.
- Moving to another server, on the desktop and the phone, shows the figures running in until the server is there,
  rather than the bots of the one being left. The desktop is back on the one it had when the other does not answer.
- After a step in the browser the bot is given what changed on a long page, not the whole page again.
- A long chat is summed up while it rests, before the model's cache of it runs out, so the next message neither waits
  for the summary nor pays for reading the chat anew.
- Claude bots run Claude Code 2.1.354, which has Opus 5.6 and Sonnet 5.6. A bot left on Claude's default uses them; the
  5.5 models stay in the list.
- A chat no longer shows a "Connection lost" line among its messages, on the desktop and the phone: the foot of the
  list already says it is connecting.

### Fixed

- The desktop's opening screen goes away on time when its server does not answer. It could stay until something else
  happened in the window.
- The following of the person's work loses no matter it noticed. It kept six at most, and what found no place was seen
  by no later look, which read only what came since. It keeps twenty now and says so when something had no room. The
  first look of a week goes over the whole last week, WhatsApp chats not answered among it; the others read only what
  came since the one before. Today shows the first six, with "Show all" for the rest.
- A bot on a person's own computer is no longer told that a program is missing when only the app does not see it, such
  as one installed with Homebrew.
- Stopping a Codex bot also ends the command it was running, which went on in the background until it finished.
- A message written to a Claude bot while a tool runs or an answer is being written no longer cuts it off. The bot reads
  it when that is done, and a long command or a sub-agent goes on in the background so that it need not wait long.
- A Codex turn's usage counts its sub-agents, and a chat whose Codex thread is broken goes on in a new one.
- A codezal turn that failed is counted in the usage.
- A Claude session taken up again no longer has its earlier use counted a second time. What was counted before this
  version stays as it was recorded.
- An alert on Today opens the chat its report is in. The phone opened the bot's latest chat, which could be another one.
- An answer to a mail goes where the mail asks for it (`Reply-To`), as with a site's contact form that writes from an
  address nobody reads. It went to that address. The card says so; where no card is shown, the bot is told the address
  and sends again. A bot reading its own mailbox is told it too.
- A model's answer is read when the words around it hold braces of their own. It was thrown away, and with it a look
  over the notes, over what is left to do or over how the person writes.

## 0.63.0 — 2026-12-22

### Added

- The phone has "Have my assistant follow my work" too, in Settings › General, and Today there shows the open alerts of
  the person's routines, what the assistant found to do among them, with where each comes from and what was prepared;
  "Done" and "None like this" close one as on the desktop.

### Fixed

- A connection through openrustbot.com no longer goes silent after about ten minutes. What bots and people wrote
  stopped arriving then, until the app connected again. The app and the server both need this release for it.
- Someone who joins or leaves the server, or gets another role or name, shows in the apps already open. Before, a bot
  could not be shared with them, and the team side of the list stayed away, until the app was opened again.
- A server the person was invited to shows on the Connection page when they come back from accepting the invite in the
  browser, without opening the app again.
- A day that cost nothing reads "$0.00" on Today, not "-$0.00".

## 0.62.0 — 2026-12-22

### Added

- Everyone has an assistant: a bot at the head of the list that is there from the start, is theirs alone, and is not
  archived, shared or put in a folder. A new server's first bot is it; anyone with bots of their own gets it beside
  them, on the AI those run on. It sees every connection open to all bots, not one kept for some of them.
- "Have my assistant follow my work" in Settings › General, off until switched on: on weekdays, in the morning, after
  noon and at 17:50, the assistant goes over what the person said in their chats and what came in the apps they
  connected, finds what is theirs to do, prepares what it can in words (an answer, a search) and tells them only what
  is new. It is a routine they can change. Its runs only read, whatever the bot's mode: a connection's tool that
  changes or sends something is refused, and no address is opened.
- An alert a routine keeps on Today says where it comes from and what was prepared, and the person closes it: "Done",
  or "None like this". A closed one is not raised again for thirty days, and the routine's runs are told of it.

### Fixed

- A long message of the person's own stays inside the small chat beside the dock, where it was cut at the right side.
- The cards below the strip at the top of the screen are solid, so their words read over a white window with the Mac in
  its light appearance.

## 0.61.0 — 2026-12-22

### Added

- A bot is handed, with the person's turn, what they said lately in their other chats with it and their other bots,
  and what they still have to see to, so a matter talked over in the morning is known at noon in another chat.
- `search_chats` gives messages holding some of the words when none holds them all, keeps to the last hours when
  asked, and reaches the person's chats with their other bots; a bot is told to search before saying it was not told.
- What a bot writes in the person's name is written the way they write: it looks at how they wrote to that same person
  before, and once a week their bot's model learns their manner from the mails and WhatsApp messages they sent
  themselves and from what they changed on a card before it went. What it learned is a note in Settings › Memory; one
  they change or forget is not written over.
- A message that corrects the bot ("I told you", "sana söylemiştim") has its chat reviewed at once, and the review
  writes the lesson as a note about the bot's work.
- Every bot, with a computer or without, makes PDF, Word, Excel, CSV and HTML files the person downloads:
  `document_create` writes headings, lists, tables and pictures, or prints the bot's own page, and
  `spreadsheet_create` keeps numbers, formulas, dates and money formats.
- `file_convert` turns a Word, Excel or PowerPoint file, an old .doc or .xls among them, into a PDF or another format
  with LibreOffice, now part of the server; it runs kept out of the server's data and fetches nothing.
- The desktop app opens a file beside the chat, which stays in sight: Word, Excel and PowerPoint files as Quick Look
  draws them, and HTML pages drawn without their scripts or anything from the network.
- A bot that asks first runs a shell command that only reads files of its own folders (`ls -la`, `cat notes.md`,
  `grep -rn todo src | head`) without a card, as its read tools already did; a command that writes, runs a program,
  names a file outside its folders or matches an always-ask rule is asked about as before.
- While you use a Mac or Windows computer where OpenRustBot shows your bots' news, your phones stay quiet; they hear of
  it once you have not touched the computer for 30 seconds. News you were there for is not repeated on the phone, and a
  question still waiting when you leave is sent. How long, or to have the phones told at once as before, is chosen
  under Settings > Notifications in the desktop app and on the iPhone.
- The desktop app keeps the bots a person picks on a strip at the edge of the screen, over whatever app they are in: a
  face opens a small chat to write in and to answer what the bot asks, and a dot tells who waits, wrote or works. It is
  off until turned on under Settings, which also has its side, screen, size and whether it hides.
- The iPhone app shows a bot's browser while the bot works in it: a small picture of the page over the message field with
  what the bot does there, and a press shows the page filling the screen as it changes, to bring closer with two
  fingers. It is only watched: nothing reaches the page.
- In a group chat you are alone in, your bots work as a team: each has its tools, notes and accounts there, up to three
  work side by side, and one at a long job does not hold up the others. Their steps stay out of the chat; what they say
  and the cards that wait for you come to it, and they share a folder for files. Once someone else joins, the bots
  answer one after another without tools, as before.
- A bot changes a Word, Excel or PowerPoint file there already is: `office_read` lists its text and cells and
  `office_edit` changes only what is named (words, paragraphs, table rows, cells, rows, sheets, slides) and keeps the
  rest of the file as it was, its look, formulas, tables and charts included. The changed file is a new one.
- A bot makes a picture out of pictures there already are: `image_create` takes up to five files to work from, so a
  logo can be recoloured or a photo put on another background.
- A bot knows the date, the time and the person's time zone at every turn.
- A bot that makes the same call again and again without a word in between is told so, so it tries something else
  before it uses up the plan.

### Changed

- Settings › Memory shows each note as one line that opens to the whole note and what can be done with it, the first
  six until all are asked for, with a search over them. A bot's own notes, how notes are updated and their history
  are under its advanced row, and a bot's page no longer lists its notes.
- "Always allow" and "Allow for 12 hours" on a command keep it for the folder the bot works in
  (`Bash(npm test) in /home/me/app`): the same words run another project's own scripts elsewhere. A rule written
  without a folder holds everywhere as before, and "Never allow" still refuses the command everywhere.
- The shell of a Claude bot that asks first comes back to its working folder after each command, so a command is judged
  by the folder it really runs in; a `cd` holds only for the line it is written in.
- A command on a bot's computer that outruns its time is no longer cut off: it goes on in the background, and the bot
  is told how to look at its output and how to stop it.

### Fixed

- Answering a bot's question in words from the strip at the top of the screen no longer takes along the files and the
  reply waiting in the window's composer.

## 0.60.0 — 2026-12-21

### Added

- A new approval mode, "auto": a bot decides by itself and puts a step to Claude's small model, which reads only the
  person's own words; the card asks only when the model doubts the step, and with its reason. Two-person steps,
  lookalike sites, plans and the owner's always-ask rules always ask. The desktop and phone pickers offer it.
- In a group chat a reply to a bot's message goes to that bot, and after a bot asks something it answers the person's
  next words first.

### Changed

- After a bot read a page or a mail, routines, follow-ups, waits, task changes and a bot's settings it sets up go by
  its approval setting like its notes do; a change a card or the approval model would see only in part is refused.
- A bot's settings open as a short page of groups; each part has a page of its own laid out as rows in cards, and a
  bot's notes have their own page.
- The chat is spaced by who speaks: close within one sender's run, wider where the sender changes, and a day and time
  line after fifteen quiet minutes, on the desktop and the phone. A reply after one that ended well follows with no
  "new reply" line.
- The phone shows working sub-agents in one card as the desktop does; neither app draws a file line under replies.

### Fixed

- Commands in the bots' computers on a server can no longer reach private networks or a cloud's metadata address.

## 0.59.0 — 2026-12-20

### Added

- A bot notices what the person still has to see to in a quiet chat and reminds them before it is due, and goes over a
  short chat once it has gone quiet.
- A bot is handed the notes that fit the person's message with each turn; the reviews judge notes and skills by how
  the work they led to went, and a person's comment on a board task is learned from.
- When a routine keeps failing, its bot is asked how to mend it. A routine runs on its bot's own model when the
  routine's model is for another engine.
- Faces move smoothly with big eyes and lids, turn round like a ball, and a large face turns toward the pointer. Every
  face is drawn and timed by us; the ones that did not read as their thing were redrawn or dropped.
- Each phone gets its notices in its own language, and each person keeps their language across server restarts.

### Changed

- The server's headless browser is driven over a DevTools pipe instead of a port; its proxy stays off this machine and
  reaches the public web only.
- Approval cards hold to the person's answer and to the frames and form targets the person was shown, and keep secrets
  off them; an agent's permission request is never answered with a yes it keeps.
- Older apps read a doctor status, profile focus, push level, password manager or WhatsApp value they don't know from a
  newer server.
- The desktop app's main file and window, the server's hub, HTTP routes and routines, and the protocol crate are split
  into modules by concern.

### Fixed

- Routine trigger items and trials are no longer lost or cut short, and routine runs stay out of guest and archived
  chats.
- The Discord session lasts through short drops and slow messages, Slack events, marks and threads stay right, relay
  tunnels stay up through account hiccups and half-closes, and a Telegram message that could not be taken is kept.
- A cut-off answer resumes only from the pieces that went, and code blocks stay whole across pieces.
- A backup keeps going when files change, have odd names or come from Windows.
- Local mode no longer doubles, misreads or leaves behind the server it manages, and a killed server's browsers end on
  Windows too.
- A browser's connection is told apart even when a closed one from the same port is still listed, so it goes through
  its owner's computer as it should.

### Security

- A secret is hidden however a bot writes it (with spaces, quotes, another label or as `password:x`), in every form an
  answer can echo, in the browser's log as the bot reads it, in notes and in the protocol types' Debug output. The
  vault hands a secret only to the field that was checked, and contact records' and payment cards' notes are sealed.
- Codex, codezal and other agents are held to the folders and modes their gate keeps; Claude's project settings and
  git's credential store stay behind the walls, and a Codex bot stays out of the server's data where Codex's own
  sandbox is off.
- Every file a bot names is read from what was opened, without following links, and picture decoding is bounded.
- A signed webhook is known by what its sender signed, a Teams message is taken only from a token for its address and
  channel, tickets stay used once across restarts, and the phone's sign-in and seed stay private.
- The server's own cards are kept from bots, and no bot is made freer than its maker.

## 0.58.0 — 2026-12-19

### Added

- A bot's face can be a picture: uploaded, or drawn from a description with the person's own key for a provider that
  makes pictures. The server keeps it once as a 256-pixel square under the hash the bot's avatar names, and every app
  fetches it once. The iPhone app shows it too, and its bot editor can pick a photo for it.
- A bot's threads show as sub-agents in one card over the composer, each with its title and a way to stop it, while
  they work; the card goes away when none is left. A sub-agent's own chat leads back to the chat it came from.
- A codezal bot can ask before each step that changes something when its chat has a gate, so a routine run started by
  a watched page or outside words works on it; codezal's reads go by the names every engine's steps go by.

### Changed

- A WhatsApp account that reads every chat reads its groups too, and a group is set aside like any chat.
- Narrow reading: a message's buttons stand beside it, a prompt and its reply sit closer, and a reply's card is capped
  at 560 pt.
- Code in replies is drawn in the mono font and the reply's own ink, and long lines wrap; each block's button still
  unwraps them.
- A bot's line breaks are kept in its reply, so rows meant as a table no longer run together.
- On a bubble filled with the bot's colour, quotes, list markers, links and the Read more toggle take the bubble's
  ink; on the light page a reply sits on a grey of its own; the lines between messages sit closer to them.

### Fixed

- With older desktops, "Stop reading" on a WhatsApp group did nothing once the server read groups in the every-chat
  mode; this desktop sets the group aside.
- Calls a bot sends together count as one try, so a turn is no longer stopped before the bot reads the first error.
- A development build finds its own server, and a long note breaks inside a word instead of running off the window.
- A bot's picture kept loading when the face that asked for it scrolled away, and is asked for again once the server
  answers.

## 0.57.0 — 2026-12-18

### Added

- A further Google account can sign in through an app of its own: adding it picks the app of any earlier account of
  the provider or takes a new one, and an account's page shows which app it signs in through and can change it (which
  signs it out, since a sign-in through one app does not carry over). Changing to a new client id asks for its secret,
  as adding one does.

### Changed

- Keşfet › Bağlantılar: a connected service always opens its own page, which lists its accounts, each with sign-in,
  open and remove, and one button under them to add another. Adding an account is a page of its own with its button
  at the end. An account's page goes back to its service and holds its rename, sign-in and remove; reading the tools
  again sits with the tools.
- An account's tools are folded into two groups, reading and writing, each showing how many of its tools are on;
  pressing a group lists its tools.
- The iPhone app opens a chat at its last message, and its latest-message button reaches it; a running turn shows as
  the bot's face and what it is doing; the bot list leaves the connection's state to the bar at the bottom.
- A linked WhatsApp device shows as "Google Chrome (Mac OS)", like an ordinary web session.

### Fixed

- Every account of a service can be removed from its row; removing the open one no longer ends on a page saying the
  connection is gone.
- A service's ready routine showed "{name}" and "{bot}" in place of its name and the bot's.

## 0.56.0 — 2026-12-17

### Added

- Codezal bots run codezal 2.11.2: when a chat reaches its context limit within a turn, its summary reads the
  conversation from the provider's cache instead of paying for all of it again.
- The server's settings choose how long bots on Anthropic API keys keep their prompt cache, five minutes or an hour,
  and how much context a chat builds up before it is summarised (200K unless set). An hour pays when people write
  again after a pause of five minutes to an hour; a routine with nothing due soon keeps five minutes either way. The
  hour takes effect on codezal bots, which now run codezal 2.11.0.
- A routine run started by outside words asks the person before it keeps a note or sets an alert; a routine switched
  off takes its alerts off the Today page; how the person asked their bots to talk reaches chats already open; and
  "Save as skill" and a connection made run at once while the AI plan is nearly used up.
- A person can tell any bot how to talk to them, in everyday words or plainly technical (`talk_style`); it holds for
  all their bots' chats with them until they change it. Unset, bots talk as before.
- A bot that opens the site of a service the person can connect (Gmail, GitHub, Linear, Notion, Slack and others) is
  first pointed at the connection's tools, or at asking for a Connect card; opening the same site again opens it.
- A routine can wait, with no AI, for what the person's own work needs: a card unanswered for 12 hours, a turn of
  their bots that failed, or a task a day in work or blocked (`checkArrived` waiting, failed, stuck). A "look after
  things" routine then runs its model only when one of these crossed its mark since its last run.
- A connected Gmail, Google Calendar, GitHub or Linear offers a ready routine on its page (mail waiting for an answer,
  today's plan, pull requests waiting, my open issues): one press switches it on for a bot that sees the connection
  and runs it at once, and the note's Undo deletes it.
- An approval card reads in the order a decision is made: one warning before what the bot wants, then the bot's own
  reason in at most three lines, then the whole of what it would run; other warnings come before the command.
- A connection's tool call whose link breaks after it went out is asked again once if the tool only reads; a tool
  that may send or change something is not, and the bot is told it may have been done and to check first.
- When macOS refuses a bot's command on this Mac (Apple events, assistive access, screen recording, a guarded folder),
  the desktop app says over the composer which permission it needs and opens that pane of System Settings.
- A routine whose work is done can switch itself off from its own run (`routine_finish`), saying why in its chat:
  "tell me when the parcel arrives, then stop" no longer runs on. Its runs stay, and switching it on runs it again.
- "Save as a skill" on a bot's answer that took steps asks the bot to propose those steps as a skill, with the
  values from the person's message as what the skill asks for; nothing is saved until the person accepts it.
- A routine that watches something keeps its warnings as at most six open alerts (`routine_alerts`) instead of writing
  them into the chat each run: one line per matter while its key stays, gone once a run leaves it out. They show on
  the Today page, and the person is told once of a new one due within 36 hours. The iPhone app does not show them yet.
- The card before a bot sends a mail or a WhatsApp message has "Edit first": it opens the parts the person may change
  filled in (a mail's subject, words and Bcc; a message's words), and what they leave is what goes, to the same
  recipients from the same account. The bot is told what changed.
- A plain "yes" or "no" written in the chat while an approval card waits answers it as its buttons would, from a
  phone or a chat app too; more than that stays words for the bot and allows nothing. Approval cards also offer
  "Allow for 12 hours", which lets the same step through without asking until then.
- A person's turn that failed because the AI provider was out of reach or overloaded, before it did anything, is
  tried again by itself after 2, 15, 30 and 60 minutes, then every hour, for up to a day, also after a restart; the
  failed answer says when. Writing to the bot again drops it. A turn that took a step is never run again.
- A Claude bot's work that nobody asked for just now (a goal's extra turn, a connection made, a follow-up or task
  coming due, a thread's turn) waits while every account it runs on has used 95% of its five-hour or weekly window or
  rests at its limit, and goes on by itself when the plan starts over, also after a restart; the person is told once,
  and writing to the bot goes on at once. The person's own messages always run. From 90% the bot reads how full its
  plan is with the person's words. A routine set to skip its times at the limit skips them from 95% too.
- Bots are told not to give up a task at the first empty or blocked result: they try another word, source or tool
  (the browser, another bot) before saying they cannot, name what only the person can give (a sign-in, a code, a
  payment, a decision), and wait once they have asked the person something. Greetings still get an answer without
  tools.
- Once a turn read something from outside the chat (a fetched page, a web search, the bot's mail, the browser, or a
  connection's answer), a note the bot writes or forgets waits for the person's yes on a card that shows it, through
  the turns that follow until the person's next message; the notes review leaves those turns' answers out. A routine's
  run, with nobody to answer, keeps its notes as before.
- A routine woken by calls to its web address can hold back the same alert when it keeps coming, a setting of the
  routine the person turns on: an alert is known by its words with the numbers and ids left out (a link keeps its
  numbers), so a time or a count that changes makes no new alert. A call whose alert a run still goes on, or a call
  waits in line with, is not run again, and one alert wakes the routine at most three times a day. Each call held is
  a line in the routine's history, lines alike folding into one, and the person is told once a day in its chat.
- A connection's field that takes a file's bytes as base64 (a picture to post) also takes `file:<path>`, a file in
  the bot's own folders, which the server reads and encodes; a bot writing the bytes itself ran out of answer before
  the call was made.

### Changed

- Turns on an API key cost less to cache. A chat sums up its history at 200K tokens instead of 400K, on codezal and
  on Claude alike. The person's profile and notes no longer sit in the bot's instructions: a session is told them
  with its first turn and again when they change, so a changed note no longer starts the agent again and the next
  turn no longer writes the whole conversation to the cache again.
- A routine's run in the person's main chat goes on in a session of its own, beside the chat's: it is told the
  person's notes, what earlier runs reported and the newest of the chat, its steps go on in that session, and the
  routine's model and looking-only hold apply there, so the chat's agent is not started again for a run. Its answer
  still shows in the chat, and the chat's own session is told in short what the runs reported with its next turn.

### Fixed

- The call button works in the desktop app on macOS: the app plays the voice, asks for the microphone, and keeps
  the microphone open while the voice is silent, so the voice hears the person. The app moved to a newer rune for
  this. On OpenAI the voice passes requests to the bot instead of answering them itself.
- The first turn of a codezal bot after its process started again costs what codezal charged for it, a summary of
  the conversation and the advisor's and reviewer's calls included. The total codezal tells while it opens the
  session again was not read, and the turn was priced from its own calls' tokens alone.
- A codezal bot's chat says once a turn that its conversation was summed up, and only when it was: clearing old
  tool output, which loses nothing the bot cannot get again, showed the notice as well, twice in one turn. Codezal
  2.11.2 also stops clearing that frees next to nothing from repeating within a turn, each time rewriting the
  provider's cache.
- A message written just as the bot began answering the one before it is answered after a restart that cuts that
  answer. It was counted as taken by the cut answer, because it was saved before that answer opened, and was left
  unanswered.

## 0.55.0 — 2026-12-16

### Added

- A bot can turn the mechanical part of a routine into a command that runs in its computer with no AI: a command
  check that wakes it only when there is work, or a command step. The person sees the command whole on a card, with
  the bot's reason, and only their yes adds it. After a routine's first five runs that go well, its bot is asked
  once whether part of the work could be such a command, and offers it in its answer with roughly what it would
  save; it changes nothing until the person says yes.
- A bot that needs a service the person has not connected asks for it on a card instead of saying it cannot: the
  card names the service and what the bot needs it for, and its button opens the service's page in the app. When the
  person connects it and the bot may use it, the chat is woken and the bot goes on with the work it described, once.
  Only services of the connection catalog can be asked for, never an address; a request waits up to two weeks.
  A connection added with a token now reaches the person's bots at once, as a sign-in or a change already did.
- A bot's answer shows, on a quiet line under it, what its turn did as the server saw it: the files it left changed
  in the bot's folder, the tasks and routines it made, the mail that went and the changes it made through a
  connection. That each thing was done is what the server saw, not what the bot says, so a claim of work done can be
  checked against it; names such as a task's title come as one short line that cannot pass for another thing.
- A bot can set a goal for work of several steps, with one to three checks the server can see for itself (a file in
  its folder, a task, a routine, mail sent, a change through a connection). The goal and its checks show on the same
  line. A bot that ends its turn saying it is done while a check is open is woken once more to finish or say what
  stops it; a new message, a stop or a met goal ends the goal, and no model judges whether the work is done.
- A restart no longer holds people's new messages behind a person's long turn: once one of its steps has ended and
  the agent goes on to words or a thought, the turn is cut there and the server stops without waiting for it; when it
  starts again it goes on with that turn by itself, once, as Continue would, and with the ask-key mark of the words
  that started it. Stop ends a cut turn for good. This is done only for engines that tell of a step before they run
  it (Claude Code, Codex), so a step is not cut half run; other turns end as before.
- A server installed without Docker can update itself: with `--auto-update` a timer looks for a newer release every
  hour and installs it with that release's own script, checked against its checksums; a release that does not answer
  is taken back and not tried again. Releases now carry their installer for this.

- A person can talk with a bot in a live voice call, from the desktop composer or the iPhone chat, once they chose a
  live voice (Gemini Live or OpenAI's) in the AI services settings. The voice is only the bot's ears and mouth: each
  request it hears becomes the person's message in that chat, the bot works on it with its own tools, approvals and
  limits, and the voice says the answer. The voice is told the bot's name and the person's language, not the chat or
  the notes; spoken words answer no card; a call lasts 30 minutes at most and hanging up stops no work. Calls are
  refused in group chats, guests' chats and chats between bots.
- A note a bot writes keeps the person's message it learned it from; the desktop memory list and the iPhone's bot
  page say when it was learned and open that chat. A note the person rewrites is theirs and loses its source.
- A follow-up can wait for a page (any change, words, or JSON field conditions) or a file in the bot's folder
  instead of a time. The server looks with no AI every few minutes and wakes the bot once, with a line of its own
  saying what was seen, never the page's or the file's words; the apps show what it waits for.
- Proposed skills are kept short (at most eight steps, five pitfalls and one check) and are proposed only when the
  conversation shows the bot lacked the way; one close to a skill the bot has is refused unless it updates it.

### Changed

- Every bot reads the person's chats with their other bots again, read-only, when its work needs it or the person
  asks, so a bot that looks over the others sees what was said, not only what they answer. A guest's chat on a chat
  app and a bot another person shared still keep to their own chats, the chats of a bot another person shared are
  not read by the person's other bots, and another bot's guests' chats and group chats are left out.
- Words sent to a bot with an ask key (`POST /api/ask/{bot}` or the ask MCP server) are taken as a script's, not as
  the person's own. The bot answers them as before, but a turn they start, what that turn leaves running after it,
  and the threads, continues and bots it leads to no longer write or forget notes, make or change routines, change a
  bot's settings, instructions or skills, set up or drop follow-ups, waits or tasks, or use the person's Mac screen;
  the bot says what it would have changed instead. What still asks the person on a card (making bots, a Gmail
  filter, keeping a password) still does. The words no longer answer a card or a routine run waiting for the person,
  the notes review leaves them out, and another bot reading the chat sees them marked as a script's. A script that
  had a bot save notes or set up routines this way now gets that refusal; the person asks for it in the app.
- Characters that show as nothing (zero-width spaces, direction marks and isolates, tag characters, soft hyphens,
  runs of variation selectors) are taken out of what a bot reads through the server: the answers of the server's own
  tools and of connections, and a connection's tool descriptions, pages read by `web_fetch`, a routine's fetch step
  and watched pages, and the words that start a turn, as a guest, a chat app or a script wrote them. The person still
  sees a message as written. What an engine reads by itself (Claude Code's own web fetch and search, files, command
  output) does not pass the server and is not cleaned. Joiners between letters or emoji outside ASCII and one
  selector after a character stay, so emoji and Persian words read the same. A tool answer that had characters taken
  out that hide words on purpose says so to the bot. A page's own hidden parts (the `hidden` attribute, or an inline
  style with no display, no size, no opacity or far off the page, never on the page's `html` or `body`) are left out
  of its words, ending where a browser ends them, and `web_fetch` says how many; an HTML-only mail to a bot's own
  address is read the same way. Watched pages look once more without counting it as a change, as
  their words are read differently now. The check for a bot's private line also finds it split by such characters.

### Fixed

- An admin could take another member off the server by revoking an "invite" whose id climbed out of the account
  service's address; an invite's id is now only letters, digits, `-` and `_`.
- Only the server's owner can lend the desktop app's browser engine or the machine's screen to the bots; another member
  could cut the owner's link and point the bots' browser at a port of their choosing.
- The commands no access lets run are also caught when written as `/bin/rm`, `\rm`, after `FOO=1`, `env`, `command`
  or `sudo -u …`, inside `( … )`, `{ … }`, `$( … )` or backquotes, and `shutdown` by its path.
- A connection's own tool named `find_tool` or `describe_tool` is asked about like its other tools, not let through as
  the server's search.
- A codezal bot with a gate is refused a step on a folder kept as it is, or on the server's data, before the person is
  asked, as the other agents are.
- The desktop app reveals instead of opening Windows shortcuts, HTML applications, screen savers, registry files and
  other files Windows runs (`.lnk`, `.hta`, `.scr`, `.reg`, `.wsf`, `.cpl` and more) and macOS configuration profiles.
- The server's owner stays owner when the account service's member list names them with another role.
- A message, a routine's step or another bot's question waiting behind a turn that could not start (a spending limit, an
  engine that cannot run) is taken up at once, instead of waiting until something else is sent to the chat; in a
  group chat, the next bot answers when one before it is paused, archived or no longer shared.
- A turn that runs out of steps while the server stops for a restart ends and asks the person, instead of saying it
  goes on by itself and then being lost with the restart.
- A failed routine run can be taken up again, by hand or by itself, after a time was skipped since (a backoff, a run
  still waiting), and a bot can stop a run that has waited while later times were skipped; the skipped time's line
  had counted as the latest run.
- A webhook call the server turned away (its bot paused, its line full, an error) is not counted as delivered, so the
  sender's next try of it runs; and a delivery sent again to a run that waits for a call no longer starts a new run.
- An item a routine's pre-check let through but whose run could not start is offered again by its trigger instead of
  being dropped.
- A long answer to Telegram, Slack, Discord or Teams that was cut off part way goes on from the piece that did not go,
  instead of being sent again from its start.
- Gmail's list of changes no longer leaves out changes past its length: it ends at the change before and says there
  is more, so the next call goes on from there.
- A WhatsApp message is no longer taken for a sign-in code because a word in it has "otp" inside it ("Hotpoint").
- An edit of a connection with a certificate that is not one changes nothing, instead of saving its other fields
  first; a bot named twice in its list no longer leaves the list half written.
- Two approval cards of one bot answered "always" or "never" at once both keep their rule.
- When the browser engine lent in place of the browser on the server does not start, steps use the browser on the
  server instead of failing.
- In the desktop app, a question one bot asks another is marked on the bot it asked, where it is answered, not on the
  bot that asked.
- In the desktop app, answering a card from the box under the browser keeps what was already written in the chat's
  composer, with the words after it.
- In the iPhone app, "Add a check" opens the check just added, not the one after it, which lost what was typed.
- In the iPhone app, a number with a fraction (1.5) can be typed in a number check's limits.
- In the iPhone app, saving a routine sends only what was changed on the page, not fields another device or a run
  changed meanwhile.
- In the iPhone app, "Run with other values" no longer closes the app when the routine's inputs change while it is
  open.
- A server linked to openrustbot.com sends phone notices again, through the account the phone is signed in to;
  Live Activities do not go that way, and the phone ends them.
- A server that updates itself by its timer installs the found release the whole way, as `openrustbot update` does,
  only when it is newer, and never at the same time as a person's update.
- In the desktop app, the quote, explain, copy and close buttons over a selection in the composer work again.

## 0.54.0 — 2026-12-15

### Added

- The form that adds a server offers, for a Linux machine with no server yet, to have one of the person's bots set
  it up: the app gets a one-time install code from the openrustbot.com account and writes the task in that bot's
  chat, where the person adds the machine's SSH address and sends it. The bot installs the server with the code, so
  it joins the account and shows in the account's list; its access key never goes through the chat.
- While a bot works in its browser, the Browser card in its panel lights green, says what the bot does there and
  shows a small picture of the page that changes with it, so the person sees the bot at work without opening the
  browser. The last picture stays once the bot is done. Looking at it this way starts no browser, keeps none open and
  is not told to the bot.

### Changed

- On a computer that already has Claude Code or Codex, the desktop app's own server runs those rather than
  downloading its own copies first, when it has none yet and they are not older than the versions it was tested with,
  so its bots answer at once with the logins those CLIs have. A server elsewhere downloads them as before. While the
  first setup waits for a CLI being downloaded, its row now opens as soon as the download is done, and while the
  window shows this computer's server the setup names this computer rather than "the server".
- The bot a new server starts with is no longer left named "Claude" and on Claude: when the first setup moves past
  its AI step, that bot is named "Assistant" in the app's language and, when Claude is not signed in, put on the
  subscription that is (ChatGPT, else Google). A bot the person already named, moved or gave a model is left alone.
- A bot left on Claude's default model now shows which model that default stands for, as in "Default (Opus 5.5)",
  in the chat header, the model menu and the first setup. Claude Code names it when it lists its models, so it shows
  before the bot has answered and follows the plan of the Claude account the server is signed in with.

## 0.53.0 — 2026-12-15

### Added

- A card a bot asks while it answers another bot shows where the work began, not in the chat between the two bots,
  which the person does not open: in the asking bot's chat, or the chat its routine runs in. Down a chain of bots
  every card goes where the first one's went, and words written there answer it. An app that does not know where a
  card shows can still answer it from the card's own chat.

### Changed

- There is no manager bot any more: every bot reads, changes, gives skills to, archives and makes the person's other
  bots, and keeps their routines, when the person asks. Outside a turn the person's own message started, such a
  change waits for their yes on a card whatever the bot's mode; new instructions for another bot and archiving one
  always ask. A bot reads only its own chats with the person, no bot answers another bot's card in their place, and
  the reports-to choice, the team cards, the pinned shield and the Manager switch are gone. A guest's chat on a chat
  app and a bot another person shared work on themselves only.

### Fixed

- On Linux a new Claude, Codex or other agent install that the server had just written could be taken for broken and
  passed over, when another program started at that moment; the start check now tries again.

## 0.52.0 — 2026-12-15

### Added

- A routine's checks before a run at its time take a command the person writes, run in the bot's computer: the time
  runs only when it ends with code 0 (and its output holds the words asked for, when given), so a script that finds
  no new work keeps the bot asleep and spends no model. What it printed reaches the run as `{{output}}`. Only the
  person writes one, in the app, as with a command step; a routine that only looks holds none. Each check starts the
  bot's computer at the routine's time, if it is not running.
- A connection with more than 30 tools is given to Codex, codezal and the other agents that take every tool with each
  request as three tools: one finds tools by words, one shows a tool's arguments, one runs it. Rules, approval cards
  and what the bot did name the tool that ran, as before. Claude finds tools on its own and keeps the whole list.

### Changed

- "New chat" pressed again on an empty new chat stays in it, instead of leaving one more empty chat in the list.
- A bot's command killed at its time limit tells the bot that part of its work may be done, so it looks before
  running it again rather than doing it twice.
- More kinds of keys are hidden in what agents say and in the logs: SendGrid, PyPI, Notion, Stripe restricted keys,
  Hugging Face, npm and Shopify tokens, and the password in a `user:password@` address.
- The apps, the server and the phone are faster: the API packs its larger answers for an app that asks, pictures are
  made small two at a time and kept beside their files, and the phone draws a chat's list once for each change.
- An update that does not answer goes back to the release before with the database as it was before the update, when
  that release cannot open the one the new release migrated; before, the server stayed down.

## 0.51.0 — 2026-12-15

### Added

- Coding agents on any computer (Claude Code, Codex, Cursor) reach the person's bots as an MCP server at
  `/api/ask-mcp`, let in by an ask key: `bots_list` lists the bots and `bot_ask` hands one a job and gives its answer.
  The words and the answer are in the person's chat with the bot, as with the ask route. Settings › Connection shows,
  with a new key, the command that adds the bots to Claude Code.
- "Pause all" in the routines list switches off every routine that is on. The note's Undo, or "Resume paused" in the
  list later on, switches the same ones on again; those that were off before, or were switched on and off by hand
  since, stay as they are.
- A message that is only "stop" ("dur", and the word in the apps' other languages) stops the bot's turn as the Stop
  button does while a turn runs, in the apps' chats, the ask box and chat apps; with no turn going it is an ordinary
  message. "stop" alone in a chat app stops the bot at any time, as before.

### Changed

- A routine that keeps failing is no longer switched off after ten failures in a row. After three it runs at its times
  at most once an hour, and after six at most once every four hours, until a run goes well; a run by hand still tries
  at once. A failure on a usage limit, a sign-in or the provider does not count. The weekly note in its chat says so.
- A turn that runs out of steps goes on by itself in a new turn, up to five times an hour for each bot, instead of
  waiting for "continue". Only a turn the person started does; a routine's run or another bot's message still stops.
- A connection's tool answer longer than 50 KB is written to a file in the bot's folder (`mcp-results/`, the last 50
  kept), and the bot gets its start and the file's path, instead of the whole answer filling its context.

## 0.50.0 — 2026-12-15

### Added

- A bot with full access reaches the whole computer in its owner's own chats, when the owner runs or administers the
  server: it reads and changes a project wherever it is, such as one in the owner's Documents, instead of stopping at
  the first file outside its folder. The server's own data stays closed to it, but for its own folders there, and so
  do the folders kept as they are; commands no access lets run are still refused. "Only its own folders" in a bot's
  advanced settings keeps it to its folders as before, and a guest's, a group's or another person's chat always does.

- Emoji go both ways in a bot's chat. The person's emoji on a bot's reply reaches the bot a few seconds after it
  stays put: the bot answers briefly when there is something to say, such as asking what to change after a 👎, and
  otherwise stays quiet with nothing left in the chat. A bot can put an emoji on the message it answers, now and then,
  and for a thanks or an ok may answer with the emoji alone. The desktop and iPhone apps show the bot's emoji under
  the person's message. Group chats and guests on chat apps get neither.
- On the desktop the person puts an emoji on any reply of a bot, not only a turn's last, and answers messages and
  presses a reply's buttons in the chat shown beside the main one as in the main one.
- The bot's browser in the app can be watched while the bot works in it: the page is shown live with what the bot is
  doing, its tabs, an address field, back, forward and reload, and the bot goes on meanwhile. On a Mac that has the
  app's own Chromium engine (downloaded once, about 130 MB packed, the first time a bot needs a browser), the page is
  drawn by it, and the person and
  the bot use it together: the person clicks, types
  and scrolls in it at any time, and the bot's next step waits until they pause. Sites that check for a person,
  such as Cloudflare's, let the person through, as the engine is a real browser. The bot's mouse is shown gliding to
  where it points and clicks. The bot's chat slides over the page from the right, and with it hidden a box to write
  to the bot floats over the page, with the bot's last reply above it. Elsewhere "Take over" gives the person the
  page's mouse and keys while the bot's browser steps wait.
- On the desktop app's own server a bot has a computer of its own only when its owner gives it one, in the bot's
  advanced settings: the bots work on the Mac itself. Turned off, a bot's computer stops and keeps its files.
- This Mac's server is always on: quitting the app no longer stops it, and it runs fully while the window shows
  another server, so the bots, routines and links on this Mac stay within reach of the phone. The button that stopped
  it is gone.

- On the desktop app's own server a bot browses in a headless Chrome on the Mac instead of waking its computer for a
  page: the browser is downloaded once, about 100 MB, the first time a bot needs one. When a site turns it away and
  the bot has a computer of its own, the page is opened again in the Chrome on that computer at once, and the bot
  goes on there for a while.

- A server the person runs gets a setup over the whole window the first time it is opened without an AI: the AI
  its bots work with (a subscription's sign-in or a provider's key, on that server), the model of the person's main
  bot, and ready-made bots to start with. On a computer the app has not run on it always comes up, showing a login
  the server found already as connected. It replaces the first steps in an empty chat.
- A new server's first bot wears the app's green figure rather than a drawn face. Bots made before keep theirs.
- A bot can use this Mac's screen: when it needs an app or a file that is only here, it asks on a card in its chat
  (this once, always, or not), then looks at the screen and uses the mouse and keyboard in the apps open here, as well
  as its own computer. Settings › This Mac turns asking off, shows the macOS permissions and the bots that no longer
  ask. Only the person's own bots get it, only on the desktop app's own
  server, and only in a turn the person's own message started, never a routine's, another bot's or a page's. A bot
  that asks before its steps asks first. While a bot uses the screen, the strip at the top says so and the menu bar
  can stop it, also part way through a step. Its own computer stays asleep until a step needs it.
- The bots' computers no longer fill the machine: on the desktop app's own server only as many run at once as fit
  beside the person's own work, and when one more is needed, the one left alone longest goes to sleep for it. A
  computer in use, controlled or watched is never put to sleep for another. A server's computer service that already
  runs as many as it may makes room the same way instead of refusing.
- A new version of an agent CLI is used only once it starts; when it cannot be downloaded or does not start, the
  server runs the one before it instead of leaving bots without their agent. A version found broken after a release
  can be stopped on every server from a published list, and the server moves back to the version before it. One
  earlier version is kept, older ones are removed.
- The phone edits all of a routine the desktop does, except where its boxes sit on the canvas: its steps with their
  conditions and where each goes next, its triggers, webhook and settings, its checks before a run and its inputs. It
  runs a routine with other values, tries a failed run again from where it stopped, rehearses it, asks for better
  instructions, reads its health and acts on what it finds, and brings back a saved version. Routines every two to
  four weeks, once, or only when started are set there too, and Today lists the routines that need a look. The phone
  keeps steps it cannot read as they are rather than writing over them.
- A manager bot reads another bot's whole setup in one step: what it runs on, whom it reports to, how it asks
  before its steps, what it is given, its skills, its routines and its instructions in full. It no longer has to
  ask each bot about itself. Any bot reads its own setup the same way. The server must be on this version.
- A bot gives a routine a model of its own, lets its runs only look, or gives it a last day. In a turn the person's
  own message did not start, a new model or lifting the hold to looking only waits for the person's yes.
- Routines run every two, three or four weeks, counted from a chosen week.
- A wait step waits for a mail, the person's reply in the run's chat or a call to the routine's address, taking only
  those its filter passes, for up to 30 days.
- A step's condition reads fields of what the step before gave (`price<100`) and, when it does not hold, can send the
  run to another step, an earlier one too; a run goes back at most 20 times.
- Up to five more checks with no AI before a run at its time: a page that holds some words or passes conditions, a
  file in the bot's folder, a mail or WhatsApp message that came, or a number read from a page compared with a limit
  or with its own average. A skipped time can write a line of the person's in its chat.
- A routine started from outside can first ask a small model whether what came brings anything new, and skip the run
  with the reason when it does not.
- A call to a routine's address can be posted in its chat as it came, with no run. Its filter can be picked from a
  list of apps and their events (GitHub, GitLab, Stripe, Shopify, Linear, Sentry, PagerDuty, Calendly, Typeform),
  and a filter on `event` reads the event GitHub, GitLab, Shopify and Sentry name in a header.
- A run that failed because the AI service was busy, the connection dropped or a limit was reached is tried again by
  itself, once, before the next time; a signed-out AI account holds the routine's runs and says so once.
- A call that comes while the routine runs waits its turn, up to 20, rather than being turned away.
- An approval can send the bot step before it back with what to change.
- A routine's health names what its runs show could be mended: failing runs, a step that keeps failing, a wait that
  runs out, runs that mostly have nothing to say, 30 idle days, and a routine that turned itself off. A wait that
  runs out can be made to wait twice as long in one press, and any finding hidden for 30 days. Settings lists the
  routines that need a look, and the routine's chat is told once a week when one keeps failing.
- Each saved version of a routine says how its runs went, and shows what its save changed: the instruction lines
  taken out and put in, the steps and the model.
- A finding can be taken to the routine's bot: its chat opens with a question about it in the text box, to send or
  not. A bot whose routine fails carries a red mark in the sidebar until the routine is opened, and Settings can list
  only the routines that need a look.
- A new routine can start from a template: a reply drafted and approved, follow-ups on unanswered mail, an urgent
  mail alert, preparing before a meeting and writing up after one, a morning brief, a weekly report, and a bug
  report answered when its issue closes.
- Picking an app for a routine's web address says where in that app the address goes.
- A rehearsal can use another model, the words a past run was given, or one bot step alone, and the last rehearsals
  show side by side.
- A routine can be duplicated; the copy starts off.
- An idea for a routine from words sent by hand comes with the rhythm they were sent on, and opens with that
  schedule.
- Routines brought over from the earlier app keep their every-few-weeks schedules, waits on mail or a reply, ways
  back, and the checks they can bring over.
- Run a routine now with words of your own, as a call to its address would give them.
- A routine on Slack messages can leave out those an app posted (`bot` in its filter).
- A time held back by a check can be looked at again 5 to 180 minutes later, within 12 hours.
- A file check matches a pattern (`*.pdf`, `reports/**/*.csv`), can ask for at least some number of files, and for
  files changed in the last hours.
- A watched page tells the run what was taken out and what was added since the last look, not only that it changed.
- Going back to a saved version can bring back the instruction alone, and a version keeps the checks too.
- A routine's web address warns when only this computer or its network can reach it.
- An idea for a routine can be turned down for good; it is not offered again, nor the same task written otherwise.
  Words written a little differently each day count as one task.
- A rehearsal can try the words of the last five runs one after another, and its advice also proposes new words for
  the routine's own bot steps.
- A routine can start on mail to its bot's own address.
- Rewinding a chat takes back what its bot did to routines in the turns taken back: a routine it made is deleted, a
  changed one gets back what it was, a deleted one is made again.
- Each change to a routine, by the person or by a bot for them, is in the server's record of changes.
- A skill of a bot becomes a routine in one press.
- Every page a bot made has an ask button at its corner: the person asks the bot about the page, or presses Point,
  picks a part of the page (a figure, a chart, a row) and asks for a change there. The bot gets the words in their
  chat with the page's file and the part picked, and when it shows the page again the open page reloads itself. The
  box answers no card and approves nothing, as the page's own buttons do, and a page a bot looks at before showing it
  has none.
- An items card for things to choose among: products with their price and the price before, places with their
  rating and free times, payments, options side by side. Each has a picture from the bot's folder, a badge, a link,
  choices and up to two buttons; a press sends the person's message in the words the card shows, and nothing while
  another card waits. Chat apps get it as lines of text.
- A donut chart, in the chat's chart card (`chart: "donut"`) and in the page kit (`ui.donut`): the shares of one
  whole, with the total in the middle and each slice's share and amount beside it.

### Changed

- A message a bot sends another is one line in its chat, "2 messages · Deneme", that opens in place to show what was
  asked and what came back, each under its bot's face and name; the answer no longer draws a line of its own, and a
  dot shows while the other bot is still at it. The whole chat in which the two talk opens from there. The desktop
  app and the iPhone app show it alike.

- A question asked about the screen (⌥Space) goes to the bot's main chat instead of a chat of its own, so it stays
  with the rest of the talk with that bot. The panel shows only its own part of that chat.
- The install command for a server of your own (`install.sh`) installs it without Docker, as systemd services, on
  Ubuntu 22.04 and later and Debian 12 and later. The agents' own sandboxes and Chrome's can run there, so a bot's
  commands no longer reach the server's data. An update that does not answer goes back to the previous release, and
  `openrustbot uninstall` removes it. The bots' computers run as a service of their own user over the desktop's file
  system. A server installed in Docker before keeps running; to move it, take the sealed backup, install again and
  restore it. To run it in Docker, use `docker/compose.yaml`. It needs a release with the Linux programs attached.
- Every routine's runs write in the bot's main chat, so the person reads their bot in one place; a chat apart is
  one they open themselves. A model of the routine's own, or looking only, holds the main chat while its run goes
  on, the person's own messages there included, and lets go when it waits or ends. The choice of a chat of its own, or a new one for each run, is gone, and
  routines that had it run in the main chat. A routine's own chat shows in the chats menu only while it holds
  something unread or a question, as when a chat app writes into the main chat and the run wrote there instead.
- The list of the other bots shows each bot's description, engine, model and manager.
- Reading a routine shows its model, where its runs write, what else starts it and each of its steps.
- A manager reads another manager's routines too. Changing them is still the person's.
- A bot no longer writes or changes a routine's command steps; only the person does.
- The desktop app saves the routine settings it does not show as they came, rather than clearing them.
- A routine run that someone else's words started (a call to its address, a mail, a watched page, an item a trigger
  found, an event a wait step waited for) asks on a card before every step that changes something, whatever the
  bot's mode and rules; a run the person starts with their own words is not held.
- A routine that runs only when started can no longer watch a page or have checks, which it would never read.
- Codezal bots run codezal 2.10.1, whose Linux build is a static binary and starts on any Linux, not only on systems
  with glibc 2.39 or newer.

### Fixed

- The iPhone app draws a bot's Markdown tables as tables, a bold header over rows with lines between them, instead of
  lines of pipes and dashes. A table of more than three columns scrolls sideways.
- The iPhone app draws a quote in a bot's words in a softer colour behind a bar, as the desktop app does, instead of
  lines that start with `>`.

- `openrustbot update` on a server installed in Docker stops with what to do instead of failing on an option the new
  script did not know, and every command there says so, rather than that nothing is installed.
- A published page's words never drive this Mac's screen, even when the person writes in the chat before the page's
  turn starts; a page's message that comes during the person's own turn no longer takes the screen from it.
- Opening a bot's browser in the app while the Mac's browser is still downloading no longer moves the bot to its
  computer for half an hour. A browser view that fails to connect shows that, instead of opening the bot's computer.
- The setup of a server waits for its Claude accounts too before it decides, so a server with one added comes up
  without it; and a server whose AI list cannot be read opens at once without the setup, rather than after a wait
  and then over the window later.
- The Mac app no longer leaves an ended process behind for every link or file it opens and every file it shows in
  the Finder; they piled up in the process table until the app quit.
- The account service counts a sign-in code's tries in the same step that checks them, and sends one code when
  several are asked for at once. Requests sent together no longer each get a free guess, and one code signs in once.
- On the account service, only the owner makes, changes or removes an admin, as on the server.
- Only a bot's owner points its instructions at a new document. It is read with the owner's reach, which takes in
  the server's own network, and someone who may only edit the bot read back what it said.
- A made picture's or video's address is checked at every redirect, and only the provider's own origin may be on the
  server's network. A picture with no stated length is read only up to its limit.
- On the phone, an `openrustbot://connect` link asks before it signs the phone in, and a pair link asks before it
  adds even the first server. Anyone can send a link with a code for their own account.
- On the phone, a link in a bot's card opens only as a web or mail address; on the desktop, so do the addresses the
  server gives for a sign-in, a Telegram pairing and a page.
- A Telegram group message that names the bot after a letter like `İ` reaches the bot.
- The desktop names a sent file's folder by the plain characters of its id, and the viewer of a bot's computer holds
  at most one screen-sized update while it waits for the rest.

## 0.49.0 — 2026-12-13

### Added

- Pictures and videos show in the chat as themselves: a picture where it is, a video as its first frame with a play
  mark, and a press opens either in the window's preview. This holds for a file sent with a message and for a file a
  bot names in its reply by the path it wrote, such as a video it made with its own commands in the shared folder.
  Any other file a reply names in its code, or links to, opens in the preview too.
- The server hands over a file a bot names in a chat by its path, from that chat's own folders only: the bot's folder
  as the library shows it to the person, the project folder and the chat owner's shared folder.
- The desktop app is built for Windows and Linux on GitHub and attached to each release. Those copies are unsigned:
  they say a new version is out and open its page instead of replacing themselves.

### Changed

- The account link, the phone's sign-in and the host's AppArmor profile are named openrustbot. A signed-in desktop
  or phone signs in to openrustbot.com once more, and a server added through the relay is added again.
- The shape faces' eyes are white, so they stand out on dark face colours.

### Fixed

- The server builds on Windows, where there is no Unix socket for the computer service.

## 0.48.0 — 2026-12-13

### Added

- The browser the server runs keeps a file a page gives to download, such as an export or an invoice behind a
  sign-in, and puts it in the chat and in the bot's folder. A file larger than 25 MB is stopped.
- A bot clicks an element by a CSS selector, or a point of its last screenshot, for rows, maps and canvases that a
  page read gives no number.
- A bot signs in to a site that asks in the browser's own sign-in box (HTTP Basic or Digest) with a login from the
  vault, without seeing the password.
- A bot called into a Discord channel reads what was said there in the two hours before, as it reads a Slack thread.

### Changed

- Answers in Microsoft Teams show their bold, italics, lists, links and code instead of the Markdown marks.

## 0.47.0 — 2026-12-12

### Fixed

- A bot that plans first no longer stops for a plan to be approved when another bot asks it something, as no person
  is there to approve it.
- Coming back to the iPhone app also clears the notices of the chat left open, which came while it was away.

## 0.46.0 — 2026-12-12

### Fixed

- Opening a chat on the iPhone clears its notices from Notification Center, as what they said is read there.

## 0.45.0 — 2026-12-12

### Added

- Authenticator secrets whose codes have seven or eight digits are kept and used.

### Fixed

- A voice note on the iPhone that held only silence is not sent, where the model made up words for it; the chat says
  so.

## 0.44.0 — 2026-12-12

### Fixed

- A routine's quiet answer stays unshown when the turn's usage comes in just before its end.
- Turns without a token count are counted only among those without a cost.
- While turns keep running, Claude Code's sign-in is still asked about every ten minutes.
- Why a CLI could not be installed is shown only to the people who manage the server, as it may name its folders.

## 0.43.0 — 2026-12-12

### Fixed

- A tool server Codex could not start is told in the chat with the turn, as Claude Code's already were.

## 0.42.0 — 2026-12-12

### Fixed

- A question Codex or Claude Code asks through its own question tool, which no one sees on a server, is answered with
  where to ask it so the person sees it: the bot's question card, or its answer.

## 0.41.0 — 2026-12-12

### Fixed

- The usage page tells turns whose agent gave no token count apart from turns whose price is not known yet, which
  are priced once the price list has their model.
- A skill whose file has no header the bot can read is marked in the desktop's skill list, rather than shown with an
  empty description.
- Subscriptions say why the server could not install a CLI, rather than only that it is not there yet.

## 0.40.0 — 2026-12-12

### Fixed

- A routine's answer that it has nothing to report is no longer shown while it comes in, before the run takes it
  out.
- After the server stopped part way through a turn, the bot is told so with the next message, when the person goes
  on rather than asking it to continue.
- A routine run that could not start is tried again a minute later, while its time is still on.
- Claude Code is not asked whether it is signed in while a turn runs; its last answer stands meanwhile.

## 0.39.0 — 2026-12-12

### Fixed

- A model list that cannot be read again shows the last one that was read, with why, instead of none.
- A coding agent's download is tried again when the network or the download server fails for a moment.
- A failed turn is written to the server's log with its bot, engine and model.
- A new bot cannot be made on a coding agent the server does not have; a new-bot setting that names one falls back
  to the server's own engine.
- The server image draws Chinese, Japanese and Korean on the pages the bots' browser reads, and takes the security
  fixes published since its base image was made.
- A skill file saved with a byte-order mark is read; one whose header cannot be read is written to the log.
- Notes taken from a conversation are written in the person's language.
- An own endpoint at OpenAI's address is spoken to as OpenAI, whose newer models answer only there.

## 0.38.0 — 2026-12-12

### Added

- A failed step says why, in its tool's words, under the step on the desktop and the iPhone; Claude, Codex and the
  other agents all tell it.
- Speech to text keeps a language of its own for recordings, for a person who speaks another language than the app
  shows. OpenAI's models are also shown a punctuated line in that language, which models follow when punctuating.
- A server that needs a newer app says so: a bar over the desktop's composer with a press that looks for the update,
  and a line in the iPhone's chat.
- A name, profile or picture changed on one device shows on the person's other devices without opening the profile
  again.

### Fixed

- A dictation of silence is no longer sent to be written out, where the model made up words for it.
- Read aloud no longer reads `+` list marks, task boxes or the lines under a heading.
- The iPhone keeps a step's title once its status changes.

## 0.37.0 — 2026-12-12

### Fixed

- iPhone: a file in a chat opens with a tap, in Quick Look, where it can be shared or saved to Files.
- iPhone: a bot's words show their headings, lists and code blocks, and are no longer read as the app's own texts;
  its card questions are drawn as Markdown too.
- iPhone: a card the bot waits on shows in the chat though its turn is older than the messages loaded or folded
  away above them.
- iPhone: reading further up, the chat keeps its place as words come, with a button to the latest message.
- iPhone: a voice note that reached its longest, or lost the microphone to a call, says so and keeps what was
  recorded.
- iPhone: an address pasted without `https://` connects; a day of another year shows its year; the system's Reduce
  Motion setting is followed.
- Desktop: dictation ends when a page covers the chat, and says so when the microphone went away.

## 0.36.0 — 2026-12-12

### Fixed

- Desktop: opening a chat puts the cursor in its message box, and coming back to the window gives it back where it
  was.
- Desktop: Return answers yes in a box that asks; making someone an admin or a member, and disconnecting a chat app
  or Telegram, are asked first.
- Desktop: a message search in the finder that fails says so, with a way to try again, instead of showing nothing.
- Desktop: a sent message shows from the server's answer, so it is not missing until the chat is read again when the
  live feed missed it.
- Desktop: the strip over the menu bar says when an answer given there did not go.
- Desktop: a card's question or note written in Markdown is drawn as Markdown.
- Desktop: the system's Reduce motion setting is followed.
- Desktop: a bot's row shows the last words of its chats with the person, not of its routine runs; the providers in
  the model menu are read again each time it opens; an update that could not be installed as the app quit is told at
  the next start; an account file that cannot be read is copied aside before a new one is written.
## 0.35.0 — 2026-12-12

### Changed

- The product is named OpenRustBot again, in the apps, the server's pages and messages, and the docs. "Leaf Bot" now
  names only the earlier app, whose backups can still be imported.
- Settings are named `OPENRUSTBOT_*` again, and `LEAFBOT_*` ones are no longer read: give them under the new name
  (a Dokploy service's `OPENRUSTBOT_PUBLIC_URL`, an installation's `.env`). The installer's command is `openrustbot`
  only, and a routine command reads its inputs as `OPENRUSTBOT_INPUT_<NAME>`.
- The programs are `openrustbot-server`, `openrustbot-computer`, `openrustbot-account` and `openrustbot-desktop`, and
  the image's user is `openrustbot` (the same user id).
- The Mac app is `OpenRustBot.app`, and updates come from the `esmworks/openrustbot` releases, described as
  `openrustbot-desktop-mac-<arch>.json`. An installed `Leaf Bot.app` does not find this version: install it once from
  the disk image.
- The apps' links are `openrustbot://` only: a pairing QR code, a chat's address. The phone still takes the
  leafbot.app website's `leafbot://` sign-in and connect links, which move with the domain.

### Added

- A bot can make a small CRM as a page. The page kit has stat figures with change and trend, a meter, tabs, windows,
  a searchable and sortable table, forms made from a table's columns, a customer list with add and edit, a stage
  board whose cards move by button or drag, stacked bar, line and funnel charts, and a view that refreshes itself.
  It writes its own words in Turkish or English and keeps one palette, checked for colour blindness, light and dark.
- A page's button can write to its bot (`openrustbot.tell`): the bot gets it in the main chat, marked as from the
  page, a few times a minute at most, and it never answers a card that waits.
- A bot looks at its page before it shows it (`page_preview`): a picture, desktop or phone, light or dark, after
  pressing buttons if asked, with the script errors, blocked requests and overflow found. The person sees nothing of
  it. It needs a browser on the server.
- `page_guide` gives a bot the kit, the tables API and a worked CRM example, read once in a chat.
- The plan meter in a chat's header shows ChatGPT's limits for a bot on Codex and OpenCode Go's for a bot on an
  OpenCode Go model, beside Claude's and Gemini's. Codex tells its login's windows as a turn runs and is asked once
  when an app connects; OpenCode Go is asked at its usage address with the bot owner's key, and that plan is sent to
  the owner alone. A monthly window (ChatGPT's free plan, OpenCode Go's allowance) counts toward the header's figure.

### Fixed

- Search finds a word inside Chinese, Japanese or Korean text, which is written without spaces; messages, notes and
  meetings already kept are indexed again once, as the server starts.
- A file is sent in the part a player asks for (a byte range), so a video can be skipped through without
  fetching all of it first.
- An empty file is refused when sent, and a file name typed on a Mac (`é` as `e` and an accent) is kept in the one
  form other systems use, so the same name matches.
- A server given data a newer version wrote says so and stops, and the desktop app says to check for updates rather
  than showing the database's error.
- A message written after the computer's clock was put back still comes after the ones written before.
- A file or page put in a library folder stays in it when 300 newer ones come after it.
- Use of a model the price list did not know yet is priced once the list, or a new version, knows it.
- The database keeps more of itself in memory, so a search or a long chat opened again reads less from the disk.

## 0.34.0 — 2026-12-12

### Fixed

- A chat app gets the words a bot wrote after its last step, not each short "let me check" it wrote on the way;
  an answer written before a closing step is still sent whole.
- Telegram: naming the bot in a group no longer joins the message's lines into one, and a GIF is taken once rather
  than as a document and an animation; marks that cross (`**a *b** c*`) no longer make Telegram refuse the message.
- Slack: a bot's mention of a person or channel (`<@U123>`, `<#C123>`) reaches them and a quote shows as one, while
  a call to everyone stays plain text; a user group no longer reads as "@@design", nor a mail link as its address
  twice. The history a bot reads names the files sent.
- Discord: a reply to a picture, a link card or a forwarded message brings what it answers, and a forwarded message
  reaches the bot with its words and files.
- A webhook call or trigger item longer than a run takes tells the bot it was cut.
- A message one bot writes to another, and the answer to it, send no notice to the phone; the asking bot tells the
  person what came of it. A failure there is still told.
- A Live Activity's updates are sent at the priority Apple asks for them, so they are not dropped once its budget
  for urgent ones runs out; the end still shows at once.
- Sign-in mail says a program sent it, so an out-of-office reply does not answer it.

## 0.33.0 — 2026-12-12

### Added

- Settings › AI services has a Pictures and a Videos card: the provider and model bots make them with. With nothing
  chosen the first provider with a key makes them, with its usual model, as before.
- Google Gemini is a provider. Its key makes pictures (`gemini-3.1-flash-image` by default) and videos
  (`gemini-omni-1.1-flash`, landscape or portrait, its own length), and it is listed for codezal bots through
  Google's OpenAI-compatible address.
- The browser takes F13 to F24 and Insert as keys.

### Fixed

- A video job that was asked about while xAI was busy is asked again rather than lost after it was paid for, and
  one that cannot be fetched names its job at xAI.
- A picture sent with a message is given to the model as the kind its bytes are, so a JPEG saved as `.png` no longer
  makes the provider refuse the whole message; a file that is no picture stays a file.
- A login just saved in a password manager is found at once, and a manager that could not be read is named when no
  login is found, rather than the page being said to have none.
- A password manager's export whose logins are "password" items is imported.
- On a page that also offers to make an account, the sign-in's own fields get the login; a code field known only by
  its label is found.
- A browser reload fetches the page again rather than showing the cached copy, and a crashed page ends the browser
  session at once instead of after each call's wait.

## 0.32.0 — 2026-12-12

### Fixed

- The desktop app starts its server with the search path of the person's own shell, so an agent or tool installed
  through a version manager or Homebrew is found when the app was opened from the Finder.
- A connection whose authorization server fails in itself or cannot be reached keeps its sign-in and tries again on
  the next call, instead of being signed out; a refusal still signs it out.
- A connection's server that refuses the connection is tried once more half a second later, and an error from it
  names its host.
- Whether Claude Code is signed in is asked twice before a missing answer counts, and a missing answer keeps the
  last one rather than showing the account as signed out.
- A password manager's program gets the server's proxy and certificate settings, so it reaches its server behind a
  company proxy.
- A Codex sign-in that fails says to check that sign-in with a device code is allowed in ChatGPT's security
  settings.

## 0.31.0 — 2026-12-12

### Fixed

- Deleting a routine stops the run it has going, and a run still waiting in a chat's queue is dropped; before, the
  run went on with nothing to report to.
- A routine edited or deleted while the scheduler was starting it keeps the edit, or stays deleted, instead of the
  scheduler writing its older copy back.
- A routine or follow-up a bot sets up without a time zone takes the server's (Settings, or the machine's own),
  not UTC, which put a 09:00 report hours off for most people.
- An interval routine may run in a window over midnight, such as from 22:00 to 06:00.
- A routine run is told not to end on a question, as nobody answers one in its chat; one that runs only when
  started is no longer told a time zone.
- An approval card shows a long command whole, up to 6000 characters, and says in the card's language how much it
  leaves out past that, also on Telegram, so a command is not approved for a part no one read.
- An interval window over midnight can be set in the desktop app too.
- A bot is told whether the person skipped a sign-in card, let it time out, or sent it empty, rather than the same
  words for all three.

## 0.30.0 — 2026-12-12

### Fixed

- A bot that answers another and fails part way tells the asking bot what it had written and how many steps it took,
  not only that it failed, so the work is not done twice.
- A new session told the chat (after a session was lost or the bot moved to another engine) is told the steps the
  bot took, each tool and what it did, and not only what it said.
- A bot's tools that change a bot refuse a field they do not take by its name, rather than passing it over as if it
  had been set, and a bot name a letter or two off gets "Did you mean …?".
- Replying to a bot's message that holds only a file quotes the file's name to the bot, rather than nothing.

## 0.29.0 — 2026-12-12

### Fixed

- An ACP agent (OpenCode, Gemini CLI and the others) that hangs or fails inside while it starts or opens the chat's
  session is started once more before the turn fails, as a first start after an update often does. An agent that
  hangs is reported after both starts have waited.
- The thinking level of a bot on an ACP agent is set from the levels its own model offers: when the agent lists them
  only after the model is chosen, the effort was never set.
- An ACP agent's steps show what they do once the agent says it, often only in an update after the step started,
  instead of a bare "bash"; and a skill such an agent reads (a read of its SKILL.md, or a shell command showing it) is
  counted as used, as it is for Claude and Codex.

## 0.28.0 — 2026-12-12

### Fixed

- A turn a person started that the agent calls done, but in which it said and did nothing, now fails with "The agent
  ended its turn without an answer" instead of showing an empty answer as if it were one; a routine's, a bot's or the
  agent's own turn may still say nothing. A Claude turn the account's limit refused, which the CLI ends as a success
  with nothing said and no step taken, fails as a limit, so a backup account or the fallback model takes it (taken
  from reports of that shape, not seen here).
- A turn cut short by the model's limit on one answer or on a turn's steps says so and that "continue" lets it go on:
  an ACP agent's (`max_tokens`, `max_turn_requests`) keeps what it wrote and gets a line under it, and Claude's
  `error_max_turns` failure is put in words instead of its code.
- A failure that reads as a provider out of reach ("error sending request", connection refused, a name that does not
  resolve) gets a plain sentence to check the network, a proxy or a firewall, and the fallback model is tried when one
  is set. 502 and 504 from a provider count as a brief outage like 503, and a 410 or "no longer available" that names
  a model as a model that is gone.
- An agent that stops in the middle of a turn says why when its exit tells: killed (most often out of memory), an
  instruction the processor lacks, a crash, or a sandbox that needs user namespaces.
- An ACP agent's error shows the details it gives under `data` in any of the usual places (a plain string,
  `message`, `detail`, `errorName`), and an agent that does not get ready in time says what it was doing.
- A Codex turn that keeps summing up its conversation without writing or taking a step is ended after three times,
  rather than looping until the turn's time runs out (not tried against Codex itself).
- Telegram and the other outgoing requests say what kept a connection from being made (a name not found, an untrusted
  certificate, a refused connection, no route) instead of "error sending request" or "it cannot be reached".

## 0.27.0 — 2026-12-12

### Fixed

- A Claude bot that leaves a command running in the background now says what came of it when the command ends, as
  a message of its own in the chat. Until now that answer came after the bot's turn had ended, was read as the start
  of the person's next turn and dropped. Words written while the bot is about to answer this way wait for that
  answer, a few seconds at most, and then get their own. While such work runs, the bot's process is kept for up to
  six hours instead of being closed after ten idle minutes, which lost the answer; a change to the bot's settings
  still closes it. Tried against the Claude CLI with a background shell command; other engines are unchanged.

## 0.26.0 — 2026-12-12

### Fixed

- A bot on a Gemini model (the Gemini CLI, Antigravity, or a Gemini model through OpenCode or codezal) is listed its
  tools in a shape Google takes: a lookahead pattern, a number enum, a list of types or an array that does not name
  its items is loosened, and what was taken off is said in the tool's description. One such schema in a connection
  could refuse every message of the chat. Which shapes Google refuses is taken from reports, not tried here.
- A message to a bot in WhatsApp's chat with oneself that WhatsApp hands over late (the computer slept) is answered
  when it was written after the bot's last answer and while the server ran, up to twelve hours back. A run of such
  messages arriving at once no longer pauses the talk as a flood. They were dropped as history after two minutes;
  what was written while the server was stopped still is.
- A bot's answer that WhatsApp would not take, or that was written while the link was down, is sent before the next
  answer or when the link connects again, in order, up to twelve hours back. It was only logged and never reached
  the person.

## 0.25.0 — 2026-12-12

### Fixed

- On the desktop, words dictated, or a waiting message taken back to edit, go to the draft of the chat they were
  meant for when the person has moved to another chat meanwhile. They went into the open chat's draft, or were lost.
- The live feed notices a connection that died without closing (a Mac or phone that slept, another Wi-Fi network,
  a VPN switched on or off) and opens it again: after a minute with nothing from the server, message or pong, or
  half a minute for an opening that never finishes. A reply the server had saved never reached the chat, which
  kept showing "working" until the app was restarted.
- On the iPhone, the words of a message that could not be sent come back to be sent again even when something was
  written since or the person moved to another chat: into the field, or into that chat's draft. Its files come back
  while the chat is open, and a secret answer that could not be sent while its card still asks it. They were lost.
- The iPhone app keeps what was written and not sent in each chat when it is ended, not only while it runs; a secret
  being typed for a card is never kept.

## 0.24.0 — 2026-12-12

### Fixed

- A turn whose end the database refused (a full disk) is saved again every half minute, so the chat stops showing
  it as running once there is room. It showed as running until the server restarted.
- A Codex, ACP or Codezal chat whose session has grown past what the model takes in goes on in a new session told
  the recent conversation, as a Claude chat does. Every turn after it failed until the person started the chat over.
- A message that waits because every account of a Claude bot rests is weighed again when the bot changes and every
  minute: a backup account added answers it at once, and a fallback model set answers it within a minute, instead
  of after the rest.
- A question a script asks through the ask API while the person's turn runs gets a turn and an answer of its own.
  It was sent into the person's turn, so the script waited for an answer that never came.
- A bot switched to full access while an approval card waits goes on with that step allowed. The card stayed open,
  and the turn waited until it expired and the step was refused. A step that needs two people is still asked.

## 0.23.0 — 2026-12-12

### Fixed

- On the desktop, a file a bot sent that would run a program when opened (a script, an installer, a disk image, a
  file that points at another program) is shown in its folder instead of opened, with a note why. The app writes
  such files itself, so the system ran them at once with no warning.
- An ACP agent's permission request that names its tool call by id alone is judged with what the agent said of that
  call before: its kind, input and paths. Read alone it named no path, so a bot kept to its folder could be let
  write outside it without a card.
- A line an agent writes is kept to 64 MiB and the rest of it passed over, for Claude, Codex and the ACP agents
  alike. An agent that wrote without ever ending a line filled the server's memory.
- Words written to a Claude bot just as its turn ended wait for the next turn. They were sent into the turn after
  its end was read, where the CLI answered them in a turn of its own that nobody showed, so they went unanswered.
- A bot on OpenCode that is set to ask first is asked about its commands, edits and web fetches. OpenCode lets
  them through unless told to ask, so they ran with no card. OpenCode 2 runs one background service for every
  client and takes these settings only when the server is the one that starts it; one already running keeps its own.
- What a failed turn says is shown without the keys the bot may run on, by their value: every added Claude account's
  secret and a Codezal provider's key, which a provider may echo back. JSON web tokens, AWS access keys, Slack app tokens and
  private key blocks are hidden by their shape too, in failures, the log and approval cards.
- An account session not used for 180 days ends, and the servers it reached end what they made from it: a lost
  device no longer stays signed in for ever. The account service also tells browsers to reach it over HTTPS only.

## 0.22.0 — 2026-12-12

### Added

- A bot can offer up to six short answers under its reply, which the person picks with one tap instead of typing.
- Any bot reads its own chats with `bot_chats_read`; one answer stays within 8,000 characters, and what it leaves
  out is read on with each message's id, an older cursor or a long message's offset.
- A bot keeps a Gmail mail's files, or the whole mail as an .eml file, in its folder and opens them with its own
  tools; it labels or marks read up to 1000 mails at once, and reads only what changed in the mailbox since it last
  looked. It sends from another verified address of the account and with its signature, and reads the account's
  addresses, forwarding and vacation reply.
- A bot adds and deletes Gmail filters and turns the vacation reply on, each only after the person presses Apply on
  a card, whatever the bot's mode. This asks Gmail for permission to change settings: a Gmail connection signed in
  before needs signing in again for these two, and keeps the rest.
- A bot can read one of its routines with how its last runs went, stop a run that goes or waits when the person
  asks, and say that the run it answers failed, so the run shows failed with the reason and its later steps do not
  run.
- A bot can change or take back a message it posted on Slack or Discord: a post gives its message's id, and the
  bot's own messages show theirs when it reads a channel. On Discord it touches only messages it wrote.
- A script can ask a bot and get its answer back: `POST /api/ask/{bot}` with `{"text": ...}` waits for the bot's
  turn to end (two minutes unless it asks for up to ten). Settings › Connection makes ask keys for scripts, each
  opening that route alone; the words and the answer are in the person's chat with the bot.
- A bot can attach files from its folders to a Gmail mail or draft, and forward a message with its attachments;
  the card names the files with their sizes, and the message a forward carries.
- Settings › Import lists the skills and MCP servers set up in Claude Code, Codex, Cursor and Gemini CLI on this
  computer; a skill goes to the bot the person picks, a server reached over the network becomes their connection.
- The owner makes someone an admin, or a member again, from Settings › People.
- The menu bar icon checks for updates and shows the log of the server the app started.
- Settings › Routines shows the routines' days two or four weeks ahead.
- Today shows the words the person sent one bot by hand on three days or more in the last four weeks, with a way
  to make them a routine, and, to the server's managers, who joined this week.
- A routine can check one of the person's tables before it runs at its time: unless a row passes its filter, the
  time is skipped and no AI is spent.
- The desktop app's accent can take one of seven tones (Settings › General), and a bot's face can be an emoji picked
  from a grid or written by hand.
- A connection to a server inside a company can trust the certificate of the company's own authority, for that
  connection only.
- A bot can look at what the browser said of the pages of its steps (script and network errors, blocked content)
  and at the requests they made, to find out why a page does not do what it should.
- A routine can watch a connected app: at its time a tool of the connection that only reads is called with no AI,
  and the routine runs only when the answer changed, with the new answer in hand.
- A routine can wait at its time for a file in its bot's folder, or for mail or a WhatsApp message that came since
  its last run; without them the time is skipped and no AI is spent.
- What a meeting decided is kept in one note about the person, so every bot of theirs knows it; minutes written
  again change that note.
- The panel that asks a bot about the screen moves by its head, and a button makes it a round button with the bot's
  face in the lower right corner of the display, with a dot once the bot answers; a press brings it back where it was.
- Every change to a note is kept for 90 days, by whom (the bot, the weekly review, the tidy, the person), and
  Settings › Memory lists them with a way to take one back.
- A manager checks the server's own data from Settings › General: turns and cards left running by a crash, folders
  of bots and chats that are gone, the database and the disk. A repair ends what is stuck as a restart would and
  moves folders aside into `doctor-trash`, never deleting them.
- A person writes rules once for all their bots that ask first (never, always ask, always allow), read before each
  bot's own.
- A bot flags what it needed but could not find in its notes, or a note it found wrong; the person answers it in
  Settings › Memory, and the answer becomes a note.
- A bot keeps the promises the person makes to others, with a day when one was said; Today lists them, the late
  ones in red, and the bot reminds the person that morning.
- "Always allow" lets through the bot's other waiting cards it covers, unless an always-ask or never rule holds them.
- Forms have a checkbox (yes or no; a required one must be ticked) and a counter between a min and a max.
- The command palette opens Today, Tasks, Meetings, Apps and Discover; `/today` in a chat opens Today.
- Today counts the questions answered, meeting minutes written and mail to the bots over the last seven days, and
  says how many gaps in the bots' knowledge wait for an answer.
- A bot reads the person's day with `today_read` (waiting cards, open promises with their ids, failing routines),
  which the daily brief skill now uses.
- Routine filters compare numbers (`price<100`, `amount>=500`), and the page a routine checks first is read by its
  JSON fields when it answers JSON, with no AI.
- Messages written while the app was not connected go by themselves once it is, in the order written.
- The task board has a search box over titles, descriptions, labels, bots and `#numbers`.
- A reply's menu sorts its tables by a column, numbers as numbers.
- Replies can be read aloud slow, normal, fast or faster.
- Settings › Routines shows the next two weeks of routine runs, day by day.
- A note a bot read from a page keeps the page; each week it is read again with no AI, and when it changed where the
  note reads it, the person is asked whether the note still holds, with the lines that went and came. Only a bot
  that may read pages without asking keeps one.
- A message's menu previews its links (up to three): the server reads the page's head and the chat shows its site,
  title and description. A link is never read by itself.
- A message the server refused while the app was not connected shows the server's reason instead of waiting.
- Settings › General can suggest your next message: after a bot answers, a small model writes what you are likely to
  send next, faded in the empty message box; Tab puts it there. Off unless turned on, as each is a model call.
- The first steps include choosing the open bot's model, with what a larger or smaller one means.
- A routine watching a Slack channel can also run when someone reacts to a message there, filtered by the emoji.
  The Slack app needs the `reaction_added` event and the `reactions:read` permission, now in its setup text.
- A routine can run for each message in a Microsoft Teams channel the bot's Teams app reads, with a filter on who
  wrote it and what it says.
- A manager bot lists, makes, changes, runs and deletes the routines of the person's other bots itself, naming the bot,
  instead of asking that bot to; each change leaves its line in the manager's chat. Other bots keep to their own, and
  another manager's routines stay the person's. It reads and stops their runs the same way.

### Changed

- A bot with full access, the default, sends mail and WhatsApp messages, removes tasks and sets up or changes
  bots without a card; a bot set to ask before its steps still asks. The vault's secrets and logins always ask.
- Every bot changes its own name, description, color, engine, model and effort, and takes a catalog skill, when the
  person asks it, without a card; a manager changes the other bots the same way. Only new instructions still ask on a
  card. In a turn a routine, a task or another bot started, a change of what a bot runs on, or a skill given or taken
  away, still waits for a card.

### Fixed

- A new session is told the chat whenever the old one cannot go on: after the bot's engine changed, after a turn
  the fallback model answered, and when a Codex or Codezal session cannot be resumed. The recap names who wrote each
  line, so another bot's words no longer read as the bot's own.
- Words waiting for an answer are no longer taken as answered after a restart, and a turn's last words are saved
  when the server stops mid-turn. Taking a message back stops the threads its turns opened; deleting messages deletes
  the files only they had.
- A meeting keeps its own decisions note: two meetings of one title on a day no longer share it, and rewritten or
  deleted minutes change or take it away.
- A trap key saved again by the phone's form or a bot stays a trap, and a chat between two bots offers no quick
  answers.
- Searching as you type a single letter matches only that letter.

## 0.21.0 — 2026-12-12

### Added

- The desktop app asks a bot about anything on the screen without leaving the app it is in: ⌥Space (or "Ask about
  the screen…" in the menu bar icon's menu) frames the element under the pointer as it moves, a press picks it and a
  drag picks an area, and a small panel opens beside it to ask a bot. The question goes in a new chat with a picture of
  what was picked and the words it shows; the answer comes into the panel, and the chat is in the app's list. It needs
  the Screen Recording permission for the picture and the Accessibility one for elements; without the latter whole
  windows are picked. macOS only for now.
- Bots have mail addresses of their own. A manager sets a domain and a relay secret; a relay that receives the
  domain's mail posts each message to the server, and a bot's owner gives it a name before the @. The bot reads its
  inbox in its owner's chats; attachments are kept under plain names, and a bot's mail is held to 500 mails and
  500 MB.
- A bot's owner lists steps that need a second manager's yes: after the person in the chat allows one, another
  manager answers it on their day page within an hour. A bot with full access on an engine that cannot hold such a
  step does not run until it moves to one that can or asks first.
- Rewinding a chat puts back the files the rewound turns changed in the bot's folder; a file changed again since is
  kept, and the app lists what happened to each.
- A bot's page keeps a 90-day record of each step that changed something and what let it through or held it back,
  fifty at a time and as CSV.
- An owner who lets guests talk with a bot on Slack, Discord or Teams writes yes/no questions and pieces of
  information to take out; once a guest's conversation is quiet for 30 minutes a small model answers them, and a yes
  can send the owner a notice.
- The usage page shows what each routine costs, counted from its turns, and saves the usage days as CSV.
- An interval routine runs only on chosen weekdays and between chosen hours.
- A routine that reads a page before it runs may look again every 5 to 60 minutes, for up to an hour, when the page
  is not ready yet.
- Webhook routines check the signatures of GitLab, Shopify, Linear, Sentry, PagerDuty, Calendly and Typeform, and
  run a delivery sent again once.
- A bot's instructions end with a private line it is told never to repeat; a step, a step's title or a reply that
  carries it, as written or encoded, is refused and the turn stops, the owner gets a notice, and a bot with full
  access is moved to asking first (a guest's or a group's chat, which takes no steps, keeps its mode).
- A step that opens an address imitating a known site (look-alike letters, a letter doubled, dropped or swapped, the
  name inside another domain or joined to a word such as "login") is always asked about, and the card says which
  site it copies.
- A person keeps trap keys: made-up keys with a real-looking name and address that guard nothing; a bot that uses one
  or reaches its address is stopped as if it had copied its instructions out.
- Once a week each set of notes that changed (five or more) is gone over whole: what repeats is merged and what
  disagrees is settled in favour of the newer note.
- The desktop app and the server's messages read in all fifteen languages; thirteen of them lacked about a thousand
  texts.

### Fixed

- A web or mail link in a chat opens in the person's browser or mail program from the desktop app, and the app says
  when it could not; a click on one did nothing.
- A Codex chat whose thread Codex could not open for a passing reason fails that turn and goes on in the same thread
  at the next; it started a new thread that knew nothing of the chat.
- The live feed refuses a message from a client larger than 64 KiB, as a client only subscribes there; it held one of
  up to 64 MB in memory.
- A bot's browser is asked to close before it is ended, when it is left alone, turned off or the server stops, so
  what a site kept just before (the page's own storage, a sign-in's cookie) is there the next time; it was lost.
- A Claude answer whose last pieces the CLI left out of its stream is shown and kept whole, from the whole block the
  CLI writes after them; it stayed short, in the chat and in what was saved.
- A card that timed out or was stopped is no longer written in a bot's record as its owner's no.

## 0.20.1 — 2026-12-11

### Added

- A bot's owner blocks steps outright: rules have a third list, read before the others, that refuses a step without a
  card, and the approval card offers "Never allow". A tool's rule may hold an amount limit (`Tool(amount > 500)`),
  so a payment past a size is refused or asked about while smaller ones go through.

### Fixed

- The person's messages from long ago that were sent two in a row no longer show over the composer as waiting while
  a bot works; only those sent since the bot last answered wait their turn.
- A chat that an archived or deleted bot opened to write to another bot goes with that bot's archived chats once
  read, and such chats are called by the writing bot's name rather than "From …".
- The list of addresses bots mail without asking (Settings → General) sits in one box like the other cards, with the
  field to add one as its last row.

## 0.20.0 — 2026-12-11

### Added

- Bots send mail from the person's Gmail without a card to the addresses listed once under Settings → General →
  Mail without asking (`@domain` for every address of a domain), so a routine's mail goes out while nobody watches.
  A mail with anyone else on it still asks first.
- A routine whose last 10 runs all failed turns itself off and says so in its chat, rather than spending its bot's
  turns and filling the chat while nobody looks; it is turned on again once mended.
- A server set up with `docker/install.sh` runs the bots' computers too, from a published image, where the machine has
  8 GB of memory or more (`--computer`, `--no-computer`); an installed server gets them at its next `leafbot update`.
  Before, only a Dokploy server had them, and the others' bots browsed with the server's own Chromium.
- Replies are read aloud by the person's own text-to-speech model when they choose one under Settings → AI services:
  any OpenAI-shaped `/audio/speech` (OpenAI, an own endpoint such as Kokoro), or Google Cloud Text-to-Speech added as
  an own endpoint at its address, with a voice of the person's choosing. Without one, the computer's voice reads.
- The owner and the admins choose what bots made without a choice of their own start on: Claude, Codex, another coding
  agent or a provider's model (Settings → Providers → Defaults).
- Bots make decks of slides with `slides_create`: a PowerPoint file (.pptx) in a light or dark theme with one accent
  colour, from title, section, content and picture slides, with speaker notes, shown in the chat. Long text is set
  smaller so it stays on its slide.
- Bots find a file shared before with `files_search`: by its name, or by words inside text files and PDFs, among the
  files sent in their chats with the person, their pages and their folder. A file found in a chat is put where the bot
  can open it.
- Bots make pictures with `image_create`, through the OpenAI or xAI key the bot's owner saved, and show them in the
  chat; a copy stays in the bot's folder for it to work on. A turn makes at most four, as each is paid for.
- Bots make short videos (1 to 15 seconds, 720p) with `video_create`, through the owner's xAI key, one a turn. A video
  too large for a chat is still kept in the bot's folder, and the bot says so.
- Bots read PDFs page by page with `pdf_read`: each page's text, and the page as a picture where it has little or no
  text, so a scanned invoice, a photo or a form filled in by hand is read as a person would read it. A long PDF is
  read up to 10 pages at a time. The server image carries poppler for it, and the bots' computers carry LibreOffice
  (Calc, Writer, Impress), so a bot turns a document, a spreadsheet or slides into a PDF.
- WhatsApp can be linked under Settings → WhatsApp, the way WhatsApp Web is: the server becomes one of the account's
  linked devices once the phone scans the QR code shown, or once the pairing code shown for the number given is typed
  on the phone. The link survives a restart, says when WhatsApp removed the device or the code was not used in time,
  and a new link leaves the working device alone until the phone accepts the new one; unlinking takes the device off
  the phone's list and deletes its keys. The device never shows the account online, which would keep the phone from
  notifying. It is an unofficial linked
  device, so the account carries a small risk of being restricted.
- WhatsApp messages: up to five accounts can be linked (your own number, a firm's line). Each reads nothing until you
  choose, under Settings → WhatsApp, every direct chat but those you set aside, or only the chats you pick; groups are
  read only when picked. Messages of the chats read are kept for 30 days, codes sent to the account without their
  words, and a chat no longer read loses what was kept of it. Bots read those chats and take the files sent in them;
  what they write goes out only when you press Send, on a card while you read their chat or from the drafts listed on
  the page. Routines can start from new messages in a read chat, once it has been quiet for a minute, and a routine
  you let answer the chat that started it replies by itself, a few times an hour at most and never to a group.
- Team spaces take bots from the person's own side of the list: a space's heading and an empty space show "Add
  bots", which lists the bots that may go there, says who will be able to talk with them, and moves the ones chosen.
  The owner and the admins can also turn a folder of their own into a team space, its bots with it; it starts secret,
  with only them in it, until they add people. A bot moved keeps its chats with its owner.
- A group chat someone made with only their own bots is listed under "Me", with their bots; one with other people in
  it stays under "Team".
- Voice: with a transcription model chosen under Settings → Voice (`openai/gpt-4o-mini-transcribe`, or any
  OpenAI-compatible endpoint through the person's own key; off until chosen, as the recording goes to that provider),
  the Mac app gets a dictation button that writes what is said into the message box, and a voice-note button that
  records and attaches the note. A voice note, from the app, Telegram, Slack or Discord, is written out under the
  message with a 🎤, so both the person and the bot read it, and the recording stays attached. When transcription is
  off or fails, the message goes as it was.
- A server can name an advisor model, a stronger one that bots consult while they work: Claude bots on another model
  family are given it as the Claude CLI's advisor, and codezal bots get an `advisor` tool that asks it (at most three
  times a turn, on the owner's provider key). Its use is billed at its own rates.
- A bot paired with Slack, Discord or Teams answers in channels too, not only in direct messages: when the paired
  account mentions the bot in a channel, a private channel, a group DM, a server channel, a Teams group chat or a
  channel thread, the bot starts a chat of its own for that thread and answers in the same Slack thread, Discord reply
  chain or Teams thread. The bot is told where it is speaking and that others there read its answer. Slack apps
  made before this need the new events and scopes listed on the pairing page, and a reinstall.
- Files, photos and voice notes sent in Telegram, Slack and Discord reach the bot as files, and the files the bot
  makes go back as files. Teams gets a note pointing to the app instead.
- A manager bot looks after the person's bots once they are made: it changes a bot's name, description,
  instructions, engine, model or manager, archives a bot, gives a bot one of its own or a catalog skill or takes one
  away, and lists the models a bot can be given. A change to what a bot does or runs on, and every skill given or
  taken, waits for the person's yes on a card, for the manager itself too; another manager is left to the person.
  Archiving a bot also stops what it was doing.
- A bot's notes can be searched by meaning, not only by their words: with an embeddings model chosen under
  Settings → Memory (off until chosen, as the notes' text goes to that provider with the person's own key), a search
  also finds notes that say the same thing in other words. A note can be given an end date; after it, the bot is no
  longer given it and search leaves it out, but the person still sees it, marked as ended. Every 20 turns of the
  person's (10, 40 or never, in the same settings) the bot goes over the chat and writes, corrects or forgets its
  own notes, with Haiku on Claude and with its own model on codezal (bots on other agents are not reviewed); it never
  changes what the person wrote or pinned.
- A routine can be started by a new email in the person's Gmail, by a row the person adds or changes in one of
  their tables, by a message in a Slack channel, or some minutes before or after an event in their Google Calendar,
  each with a filter of simple conditions (`from~=invoice`, `status=open`). Each email, row, message or event starts
  it once, mail that came before the trigger was turned on never does, and rows a bot writes do not, so a routine
  cannot keep starting itself.
- A routine step can run a command in its bot's own computer, with what the step before gave as its input and the
  routine's values as its environment, never pasted into the command; with no computer it fails rather than run on
  the server. A step's condition can be a yes-or-no question the bot's model answers about what the step before
  gave. An agent step can run on a model of its own, and the step after it goes back to the routine's. A backup of
  the earlier Leaf Bot app now brings in command steps, steps' own models, and table, Slack and calendar triggers.
- A server can hold more Claude accounts beside its own sign-in, each a token or an API key added by its managers,
  and a Claude bot can be given an account of its own and up to five backups. When an account hits its limit before
  the bot has done anything in that turn, the turn runs again on the next account in the same conversation, the chat
  says so, and the spent account rests until its limit resets. A fallback model (`provider/model`) in the server's
  settings answers such a turn when no account is left or the bot is not on Claude, in a session of its own, so the
  bot's own conversation is untouched. A turn that already did something is never run again.
- A Claude bot's chat header shows how much of the Claude subscription is used: a ring and the share of the fuller of
  the five-hour and weekly limits, amber when it is being used faster than the window passes and red near the limit.
  Pressed, it lists every window with when it starts over. It keeps current as chats run, and the server asks
  Claude Code for it when nothing has run lately; a login with an API key has no such limits and shows none.

### Changed

- A Claude bot's commands run in the operating system's sandbox again, as they did in the earlier Leaf Bot app: on a
  Mac and on a Linux host without Docker they may not read the home folder or the server's data, apart from the chat's
  own folders and the git settings, and they write only in those folders. A command may not ask to leave the sandbox,
  and one that reaches a host is asked about first: a bot that asks first shows a card for it, with no "always"
  answer since that would let every command reach every host, and one that only looks is refused. Programs installed in the home folder and sign-ins kept there are out of reach of the commands. A Linux
  host without Docker needs bubblewrap and socat; the Docker image keeps the container as the boundary
  (`LEAFBOT_CLAUDE_SANDBOX=false`).
- A Claude bot's file tools stay in the chat's folders, and the hooks of a working folder's own Claude settings no
  longer run, since a bot could write one into its own folder.
- Commands that wipe a disk or a home folder, or stop the machine, are refused whatever a bot may do: on Claude and on
  the other coding agents with full access, and on every engine that asks first, without a card. A Codex bot with full
  access on a server, where the container is its only sandbox, now has each command looked at too.
- The report of an import from the earlier Leaf Bot app counts what the backup holds and does not come over, so it is
  set up again rather than missed: AI accounts, keys for web services, connected apps, chat app links, the vault,
  meeting minutes, follow-ups, the bots' own mail addresses, paired phones, usage history and uploaded bot pictures.
- Settings → Providers holds everything bots reach their models through: the defaults (new bots, the fallback model,
  the advisors, picked from lists rather than written as `provider/model`), the subscriptions' sign-ins and the Claude
  accounts, which had a page of their own, and the providers' keys.
- Search by meaning and speech to text moved from the Memory page to the new Settings → AI services, each with a
  provider list and a model field.
- An answer from the server with no words of its own (a bare "404 Not Found") names the path that failed.
- A new bot is made from a name and a face in a small box, and then sets itself up: its chat opens, it greets the
  person, asks what it is for with choices drawn from what it knows of them (several may be picked where more than
  one can be true), and writes its own description and instructions from the answers. It may write them only while
  it has none, in its owner's chat. The page with every field is still one press away in the box.
- The plus at the top of the bot list opens a menu: a new bot, a new group chat or a new folder. A group chat could
  be started only from the group chats section, which shows once there is one, so nobody could start the first.
- Panolar (dashboards) is gone, as apps do what it did and more. Each dashboard becomes an app of its bot's the next
  time the server starts, among the person's apps: it reads the bot's tables whenever it opens, so its numbers stay
  current, and it draws without the network. A backup of the earlier Leaf Bot app brings its dashboards in as apps
  too. Asked for a dashboard, a bot makes a page.
- The ready-made bots come with one of the app's figures for a face, each in its figure's colour, instead of a drawn
  shape: the figures are the faces a bot can be given, so a ready-made bot looks like one made by hand.
- Every bot has a browser and opens it when its work needs a page; the switch for it is gone from the bot's page.
  The bot's computer card, its image and how long it sleeps are gone too, and the instructions document and the
  project folder show only for a bot that already has one.
- Every bot keeps and reads notes: the memory switch is gone, and a bot that had it off has its memory back. The
  bot's own tool lists ("only the tools listed", "tools it never gets") are gone too, with the API fields `memory`
  and `tools`: which bots use a connection's tools is chosen on the connection, in one place.
- A bot made a manager is pinned at the top of its owner's list, where its shield shows whose chats it may read.
  Unpinned, it stays a manager.
- The bot page's chat apps (Telegram, Slack, Discord, Teams) are a row each under one heading, saying whether the
  app is connected; a row opens to set the app up, one at a time, instead of four forms standing open.

### Fixed

- A codezal bot no longer reads the server's data folder. Its tools ran as the server's user, so a bot's commands
  could read the database (every person's chats) and the owner's access key, and with that key reach the whole API.
  Codezal now runs behind walls the system puts up (Landlock on Linux, the sandbox on macOS): it reads and writes its
  own folders, its owner's shared folder and its chat's codezal home, and nothing else of the data. Where those walls
  cannot be put up a codezal chat does not start; `LEAFBOT_CODEZAL_SANDBOX=false` turns them off where something
  else keeps bots from the data.
- A file sent in a group chat reaches the bots: it was copied into the bot's own folder, which a group chat's agent
  does not reach, and is now copied into the chat's folder. In a project the bot is told the file's full path, since a
  path relative to its working folder pointed into the project.
- The chat header named a Claude bot's model by its saved id ("opus") until its model menu had been opened; it now
  names it as the model list does ("Opus 5.5").
- A message that did not reach the server (the server restarting, the network dropping) is noted under its own chat
  only, not under every chat for as long as the app stays open, and its words go back to the message box. A failed
  command, attachment or voice note is likewise noted where it happened, and the note goes once the person writes in
  that chat again.
- A remote MCP server added with "no sign-in" that answers with its OAuth metadata becomes an OAuth connection and
  opens its sign-in, instead of saying "Sign in to use it." with no way to. One added earlier switches the next time
  it is refreshed.
- A Leaf Bot backup's rooms come over as group chats with their bots, in their order, instead of as a chat with its
  first bot; a person who was in a room comes too when they may use each of its bots. The people of a team space get
  its bots shared with them (to edit, where the space let its people edit), as they saw them in Leaf Bot. Importing
  the backup again fixes a room an earlier import brought in as a plain chat, and the report counts both.
- A connection signed in to in the browser shows as connected in the Mac app at once; before, its page kept saying
  it was not signed in until Yenile was pressed.
- The Mac app's opening screen stays until the chats' messages and cards have all come, so the window shows
  everything at once instead of filling in piece by piece. On a server with more than one person, an app no longer
  waits for a change that was someone else's before it counts itself caught up (the iPhone app too).

## 0.18.0 — 2026-12-08

The first release of the Rust Leaf Bot: a server, a Mac app and an iPhone app in place of the earlier Leaf Bot's
Node server and Electron apps. A backup of the earlier app is brought over from Settings › İçe aktar; what does not
come over is listed when the import ends.

### For people moving from the earlier Leaf Bot app

- The apps are a Mac app and an iPhone app. There is no Windows or Linux desktop app, no Android app, no Chrome
  extension and no web app; www.leafbot.app/bots and the earlier phone app do not open this server.
- The iPhone app is a new app, not an update of the earlier one: it is installed and paired again.
- `docker/install.sh` installs into `/opt/openrustbot` on port 7420 and its `leafbot` command replaces the earlier
  one. It does not read an earlier installation in `/opt/leafbot`; the data comes over with a backup.
- An import brings bots, chats, notes, skills, routines (turned off), tasks, apps, tables and dashboards. AI
  accounts, keys, connected apps, chat app links, the vault, meeting minutes and follow-ups are set up again.
- Features of the earlier app this release does not have yet include using the person's own computer, conversation
  reviews, joining calls, signed app events as routine starts, and other people writing to a bot in Slack, Discord
  or Teams. README.md, "Moving from the earlier Leaf Bot app", says how to move.

### Added

- Team spaces: the owner and the admins make spaces whose bots their members use, and say who sees each one (open:
  anyone joins; closed: anyone asks to join; secret: only its members know of it) and whether members may change its
  bots or only talk with them. A bot's owner puts it in a space they are in, asked first, since that opens it to the
  space's people. Spaces are made, joined, left and looked after in Settings, under Alanlar ve klasörler.
- A Ben / Takım switch over the bot list: Ben shows the person's own folders and bots, Takım the spaces, the bots
  shared with them and the group chats, so a bot others use is never mistaken for one only the person sees. The
  choice is kept on the computer for each person, and a dot marks the other side when something waits there.
- Settings › İçe aktar brings a backup of the earlier Leaf Bot app (a `.ybk` file and its password) to the server:
  bots, chats, notes, skills, routines with their steps and inputs, tasks, apps, tables and dashboards. Routines
  arrive switched off, and the report lists what could not come over and why.
- Bots work web pages more fully: scroll, choose in a list, press keys, hover, wait, switch tabs, fill a form,
  upload a file and answer a page's dialog.
- A vault of web sign-ins: bots sign in with a saved password and a one-time code without seeing either, ask the
  person for a password with a card when none is saved, and save one the person types. Settings › Kasa lists them.
- Tables are edited in the desktop app: add, change and delete rows, search them and save them as CSV.
- Chat cards for a chart, a figure, a timeline and a total, and a preview of a file a bot sends.
- ⌘K finds words in messages, not only chat and bot names.
- The desktop app is built as `Leaf Bot.app` (`apps/desktop/bundle.sh`), with the server beside it and its icon, and
  can be signed, notarized and put in a disk image for people to install.
- The desktop app updates itself from Leaf Bot's GitHub releases: it looks at start and every six hours, downloads a
  newer version, takes it only when it is signed by the same developer, and installs it on a restart (Settings ›
  Hakkında, or the question it asks) or when it quits. A copy that cannot replace itself (unsigned, run from a disk
  image, or in a folder that is not yours to write) says a new version is out and opens its page.
  `apps/desktop/bundle.sh --update` makes the files a release needs for it.
- Links carry the product's name: a pairing link and a copied chat link start with `leafbot://`. The desktop app
  now opens such links itself (a chat link opens the chat, a pairing link fills the add-server form for you to
  confirm), as does the phone app; `openrustbot://` links, and the earlier app's `leafbot://thread/` links, still
  open.
- The desktop app shows a bot's answer or question as a Mac notification while its window is in the background or
  shows another chat; clicking one opens that chat. Settings › Bildirimler › Bu Mac sets how much comes (all, only
  what waits for you, none), and muted bots stay quiet.
