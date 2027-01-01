# Working with bots

How bots work with each other and with you: passing work on, files, cards, skills and routines.

## Bots working together

A bot can list its person's other bots and write to them:

| Tool | What it does |
| --- | --- |
| `bot_ask` | Waits for the answer (up to ten minutes) |
| `bot_send` | Gives work; the answer comes back to the asking chat later as a new message |

- Each pair has its own chat ("From <bot>"), so the person sees what was asked and answered.
- Bots writing to bots stop after three steps from the person's message, and one turn writes to other bots at most ten
  times.
- Any bot reads the person's chats with their other bots with `bot_chats_read` and `bot`, read-only, when its work
  needs it or the person asks. Guests' chats on a chat app and group chats are left out; in a guest's or a group
  chat, and for a bot another person shared, a bot reads its own chats only.

### Who may give work to whom

A bot may give work to any of your other bots until you say otherwise. On its page, **Working with other bots** holds:

- **Labels**: what the bot is for ("review", "books"). Other bots see them in the list they pick from, and a rule can
  name a label instead of a bot, so a new bot with that label is covered too.
- **Only the bots I choose**: for each bot or label, whether this one may ask it questions, give it work, or give it
  tasks, and whether a card asks you first. Work it may not give is refused with the bots it may give it to; nothing
  is sent.
- **Who takes over**: the bot that gets its work when a turn fails, when none of its accounts can answer, or when a card
  closes without an answer from you. It gets what was asked and what was done so far. Work is handed on once: not again
  by the bot that took over, and not again for a routine that keeps failing.

A rule only takes away. The other bot still works with its own accounts, connections and approvals, and no bot changes
these rules; only the bot's owner does.

### A team at once

**Discover › Ready-made bots** has whole teams: bots that already give work to one another, with their first tasks and
routines. See [Team files](team-files.md).

### Group chats

Several bots in one conversation: `@Name` picks who answers, `@everyone` asks all, and a message naming no one is
answered by those with something to say.

- While you are the only person in it, each bot works at a desk of its own beside the chat: it has its tools, notes and
  accounts, up to three work at once, and one at work does not hold up the others. The chat shows who is working; what
  they say, and the cards that wait for you, come to the chat, and their steps stay at the desk. The bots share a folder
  for the files they hand each other.
- Once someone else joins, the desks close and the bots answer in the chat itself, one after another and without the
  app's tools, so nobody reaches your notes or accounts through a bot. Work under way then is stopped and not told.
- Say once what the chat is about, and how its bots share the work, in Group settings › What this chat is about on the
  desktop: every bot reads it with each message, from its next answer on. Everyone in the chat sees it, only the one
  who made the chat writes it, and it gives the bots no tool or permission. Words that hold a key or a password are
  refused.
- A message that names no bot is offered to every bot, one after another. With many bots in a chat that is slow and
  costs a turn of each, so the one who made the chat can choose in Group settings › A message that names no bot that
  only some are asked: *by label* offers it to the bots with a label standing in the message (a bot's labels are on its
  page, under whom it gives work to), and *by label, then a small model* has a small model choose when no label does.
  At most as many bots as you set are asked, 2 unless you change it, and when nobody is chosen the lead answers. A line
  in the chat says who was asked and why. `@Name`, `@everyone` and replies go where they went before. The small model is
  one of a Claude, Codex or Codezal bot of the chat and counts as its use; without such a bot, only labels choose.
- Files and pictures go with a message as in any chat. Everyone in the chat can open what people send there, and a bot
  asked about a file later finds it too.
- For work on something shared, such as a table in Google Sheets, open that connection to the chat: Group settings ›
  Connections on the desktop, by the one who made the chat. Its bots then read it for everyone in the chat, and the
  panel beside the chat shows everyone what is open. A call that may change something waits on a card only you can
  answer. "Always allow" on it holds for that tool in that chat, until you close the connection there; what you allowed
  always elsewhere does not count in the chat. Your other connections stay closed.

## A file being written

While a Claude bot writes or edits a file, a line over the message field names the file and says how many lines there are
so far. Press it to see the last of them as they come, and Stop when it goes the wrong way: the file is changed only once
all of it is written.

## Writing while a bot works

A Claude bot answering you reads what you write meanwhile as soon as the step it is on ends; other bots, and a bot busy
with a routine or a task, read it in a turn of its own afterwards. Until then a line over the message field shows the
message, and "Send now" stops the work under way so the bot reads it at once. A routine or task is stopped only after
you confirm it. A step cut this way may be half done.

To send something again, or a little changed, press ↑ in the empty message box of the computer app: it brings back what
you last wrote in this chat, further presses what you wrote before it, and ↓ goes back.

## A goal to go on toward

A bot ends its turn when it thinks it is done, or has said how far it got. For work with a clear end, such as making the
tests pass, write `/goal` in the message box of the computer app. It asks for the goal in your words, the command that
shows it is reached, how many turns the bot may take (10 unless you say otherwise, 50 at most) and, if you like, how many
dollars it may spend. The bot then goes on by itself, turn after turn.

The goal is reached when the command ends with exit code 0. The bot runs it, exactly as you wrote it, in its own folder or
computer and with the permissions it has there; the server sees how it ended, and the bot saying it is done changes
nothing. Joined to another command, or left in the background, it does not count. An agent that does not tell the server
how a command ended (some that connect over ACP) cannot reach a goal and stops when its turns are used up.

A line over the message box shows the turn it is on and what the command last said, with a way to stop. The Stop button
and the word "stop" end the goal too, from the phone and the chat apps as well. You can write to the bot meanwhile: it
answers you and goes on. If a turn fails, for a usage limit or a lost sign-in, the goal waits until you write again. A card
the bot needs your yes for waits for you as in any turn. Only the last turn sends a notice to your phone. The goal goes on
after the server starts again.

Goals are set in your own chats with a bot, not in groups or shared chats. Opening the chat to others ends its goal.

## Work left in the background

A Claude bot can start a command or a sub-agent that goes on after its answer. While one runs, a line over the message
field says what it does and has a Stop; the Stop of the composer ends only the answer being written. What was started
this way also ends when the chat's agent is closed or the server stops.

## Files

A file goes up on its own and then with a message (up to ten, 25 MB each):

```sh
curl -X POST -H "Authorization: Bearer $KEY" -H 'Content-Type: application/pdf' --data-binary @plan.pdf \
  'http://127.0.0.1:7420/api/files?name=plan.pdf'
curl -X POST -H "Authorization: Bearer $KEY" -H 'Content-Type: application/json' \
  http://127.0.0.1:7420/api/chats/<chat>/messages -d '{"clientNonce":"1","text":"Read this","files":["<id>"]}'
```

- The bytes are kept once under `<data>/files/`, named by their SHA-256.
- The agent gets a copy in its bot's folder, under `attachments/<person>/`, and the path in its prompt.
- Only the sender downloads a file (`GET /api/files/<id>`).
- Everyone who uses a shared bot shares its folder, so a bot shared with others can read what each of them sent it.

## Cards

A bot asks the person through a card instead of a question in its reply:

| Tool | Asks for |
| --- | --- |
| `ask_user` | One to three questions, answered by choosing an option or in words. A secret one is asked alone, masked and never saved. |
| `ask_form` | Text, longer text, a choice of options, a date |
| `show_status` | Nothing: it shows what the bot is doing, changed in place |

The bot's tool call waits for the answer and gets it as its result; after two minutes it returns "still waiting" and
`wait_for_card` goes on. The card closes when the person answers or skips it, when the turn ends, or after an hour.

The apps answer with `POST /api/cards/<id>/answer` (`{"values":[{"id":"q1","values":["2"]}]}`, option ids or the
text written) or `POST /api/cards/<id>/skip`. The server checks the answer against the card it saved, so only what
the card offered is taken.

While a card waits:

- words written in the chat answer it and start no turn of their own;
- a message with files goes as a message;
- while a secret waits, a message is refused.

Only someone reading the chat can answer, so a bot that another bot or a routine started cannot ask.

## Tasks

A large job goes on the board as one task with parts, each a task of its own that a bot can be given. A task may also
wait for others: given to a bot, it stays in "To do" and starts by itself once all of them are done. One closed as
"Won't do" does not count as done, as the work it was to bring is missing; take it off the list, or move the waiting
task to "In progress", to go on without it. Tasks cannot wait for each other in a circle, and only the tasks of one
person are linked.

Bots read and set the same with their task tools, so a bot asked to plan a job can write the parts, put them in order
and hand them to other bots.

### Checks on a bot's work

A bot that works in a project folder can have checks: commands you write on its page under **Checks on its work**, one to
a line, such as `cargo test` or `npm run lint`. When the bot says a task is done they run in that folder in order, and
the task goes to review once each ends with code 0. At the first one that does not, the bot is sent back with the end of
what it printed and mends its work, up to the number of times you choose; after that the task is **Blocked** and shows
the command, its code and its output. Nothing is guessed from the project, and without commands tasks go to review as
they are.

- In the open task you can run the checks again, stop them, or write a comment, which sends the bot back with its tries
  counted anew. Moving the task on yourself is always possible; that the checks had not passed is noted with it. A bot
  cannot do that.
- The bot can run the same commands while it works (`task_check`), for at most nine minutes. It cannot change them.
- A command is the project's own code, which the bot can change, so it runs without the server's keys and settings, and
  cannot read the server's data or the sign-ins in your home folder (`.ssh`, `.aws`, `.gnupg` and the like). It can use
  the network and write elsewhere in your home, as builds need. What it started ends with it.
- One folder is checked by one bot at a time: the checks wait for the bots at work there, at most half an hour, and
  tasks and routine runs that would start there wait for the checks. A message you write in a chat waits for nothing, so
  what a bot changes then may show in the result.
- Checks the server stopped under pass nothing; they run again once when it is back.
- Only one who runs or administers the server can set them, as they run on its computer; it has to be Linux or macOS.

A passed check says the command ended well, not that the work is right: a bot could have changed the test. The bot is
told not to, and the review is still yours.

### Each task on a branch of its own

A bot whose project folder is in a git repository can work on each task in a copy of the project (a git worktree) instead
of in the folder itself: turn on **Each task on a branch of its own** on its page under **Checks on its work**. It is off
unless you do. Two tasks of one project then do not meet in one folder, and the project changes only when you merge.

- The copy starts at the commit the project is at when the bot first starts on the task, on a branch named
  `openrustbot/task-<number>`. Changes in the project that are not committed are not in it, nor is anything git does not
  keep: `.env` files, installed packages, build output. So each task installs and builds anew, and takes disk space.
  Tasks the bot began before you turned it on stay where they were begun.
- At the end of each turn the server commits what the bot changed to that branch. The checks run in the copy. Installed
  packages or build output that the project does not list in `.gitignore` are committed too, so list them there first.
- The open task shows the branch. **Show changes** lists the files with their lines, and **Merge** then brings exactly
  what you were shown into the project and sets the task to done. Bots cannot merge this way, nor set a task to done whose
  branch is not merged.
- Nothing is merged when the project has changes that are not committed, is on another branch than the work started from,
  is being worked in by another bot, or changed the same places. The reason stands in the task, and neither your folder
  nor the branch is touched. Write a comment to send the bot back.
- After a merge the copy is removed, and the branch with it. **Remove folder**, and deleting the task, remove the copy
  without merging: what was left in it is committed first and the branch stays. A copy whose work could not be put on its
  branch is kept, and the reason is shown. What git ignores in it goes with it.
- A comment on a task whose folder you removed sends the bot back to work on from the same branch.
- The server runs git for this without the project's hooks and without the programs its settings name, as a bot can
  change those. The checks are not run again on what a merge gives.
- Only one who runs or administers the server can turn it on, see the changes and merge. It needs Linux or macOS and git
  2.38 or newer. A repository that sets up Git LFS only in its own settings is not supported; set it up for the account
  the server runs as.

The copy keeps tasks apart; it is not a wall. A bot with full access can still reach the project's own folder by its path.

## Suggested changes to a bot's instructions

When you correct a bot ("I told you…", "that's wrong", "from now on…"), or refuse it a step on an approval card, a small
model reads the bot's instructions beside what was said, once the turn is over. When the instructions told the bot to do
what you did not want, or a rule is missing that would have kept it from the same mistake, it suggests one small change:
the text that would go, the text that would come, why, and your words it rests on. Most of the time it suggests nothing,
as the lesson belongs in the bot's notes, which are kept as before.

Suggestions show over the instructions on the bot's page and in Settings › Memory of the computer app. **Accept** puts
the change in, **Change** lets you write the new text yourself, **Dismiss** takes it away, and the same change is then
not suggested again for 180 days. Nothing changes by itself, and a bot cannot accept one. An accepted change is a version
in the bot's Version history like any other.

- Only you see what came from your own chats, also when someone else owns the bot; you get suggestions only for bots you
  may edit. Group chats, shared chats, meetings and guests' chats bring none.
- An approval card you closed, or that nobody answered, says nothing and is not read. A "no" on a card about a plan, a
  two-person step or a run started from outside is not read either.
- A suggestion is made for the instructions as they were. Once those change it can no longer be accepted.
- A bot whose instructions come from a document, or that has none, gets no suggestions. Neither does a bot on an agent
  the server cannot ask on the side: Claude, Codex and codezal bots get them.
- At most five wait for one bot, and a bot is looked at ten times a day at most. The look is counted in the bot's usage
  and stops at its spending limit. With **Update notes from conversations** off
  (Settings › Memory) nothing is looked at.

`GET /api/instruction-suggestions` lists yours, `POST /api/instruction-suggestions/<id>/accept` with an empty body or
`{"new": "<your text>"}` takes one, and `POST …/<id>/dismiss` lets it go.

## GitHub issues as tasks

A repository's issues can come onto your board as tasks of one of your bots: on the bot's page, **GitHub issues** › **Add
a repository**. The bot needs a GitHub connection it may use (Settings › Connections); only you see and set its
repositories, a repository stands on your board once, and a board takes at most 20.

The server asks GitHub every five minutes for what changed, with your connection, so it needs no address GitHub can
reach. A new issue becomes a task with its title, its text and its labels, and a link to it. That happens once: a task
you delete does not come back, also not after a restart, a rename, or taking the repository off and putting it on again.
Issues that were open before stay away unless you turn on **Bring in the issues open now**. With labels, only issues
that have one of them come, an older one too once it changes.

What stands in an issue is written by whoever opened it, so it is held apart from your own words:

- The bot starts by itself only with **Start by itself** on, only on issues opened by an owner, member or collaborator of
  the repository, and at most five an hour. The others wait on the board for you.
- In the turns of such a task the bot changes nothing that lasts, such as notes, routines, instructions or other tasks,
  as with words sent with an ask key. Its approvals, pause and spending limits hold as always. A bot with full access
  runs its steps unasked here as well, so give issues of a public repository to one that asks.
- Words GitHub hides in an issue (`<!-- … -->`) are left out. Later changes to its text do not reach the task; that it was
  closed or opened again is written on the task and moves nothing.

A pull request shows on the task when its title or text closes the issue in GitHub's words (`Fixes #12`) or its branch is
called `issue-12`. That it was opened, merged or closed is written on the task. With **Done when merged**, a merged one
moves the task to done, once the bot is through with it and no other pull request for the issue is open; one closed
without merging leaves the task to you. The server itself opens, reviews and merges none.

With **Close the issue when done**, a task moved to done writes one short comment on its issue, under the name of your
GitHub account, and closes it. The bot's report goes into the comment only with **Put the bot's report in the comment**,
as everyone who sees the issue reads it; what looks like a secret is hidden in it and `@names` call nobody. If GitHub
cannot be reached, the server tries again for a week, also after a restart, and never comments twice for one time the
task was done. A task you will not do says nothing to its issue.

If a repository cannot be read, the bot's page says why, and Settings › Problems lists it as well. When GitHub
asks for fewer requests the server waits as long as it says.

A server GitHub can reach may be called as well: **Let GitHub call** gives an address and a secret for the repository's
webhook settings (content type `application/json`, events Issues and Pull requests). Calls bring news sooner and nothing
else; each has to be signed with the secret and is taken once.

Over the API: `GET` and `POST /api/bots/<bot>/github-repos`, `PATCH` and `DELETE …/<id>`, `POST …/<id>/look` to read it now,
and `POST` and `DELETE …/<id>/webhook`.

## Learning from finished work

A task that failed, a run that went wrong for the same reason twice or a comment you wrote on the board holds something
a bot could know the next time. Under a bot's notes (Settings › Memory › Advanced, then the bot) its owner can turn on
**Learn from finished work**, every day or every week; it is off until then. A small model then goes over what the bot
finished since the last look and suggests at most three things: a note, a skill, or a small change to its instructions.
Most looks suggest nothing.

Suggested notes show there and in Settings › Memory; a skill and a change of instructions wait with the others of their
kind. Each says which task or run it came from, quotes the words it rests on and tells why. **Keep** or **Accept** puts
it in, also in your own words, and **Dismiss** takes it away; the same is then not suggested again for 180 days. Nothing
changes by itself.

What is read, at most a dozen tasks and forty runs a look, the first time from the last two weeks:

- tasks of yours the bot worked on that wait for review, are blocked, done or dropped: what was asked, what was written
  on them, the end of their chat, and turns that failed;
- runs of your routines with the bot: how they ended, why, which steps failed, and the report. Of a routine with many
  runs the last four are read and the rest are counted. The outputs of steps are not read.

Not read are chats, group chats, guests' and shared chats, meetings, other bots' chats and your assistant's own looks
over your work; what another program wrote or made with an ask key; and what came from outside. An answer from a turn
that read a page or a mail is left out, and of a run that a mail or a call started only how it ended is told. A routine's
own instructions are not changed from here: its bot is asked for advice when it keeps failing, as before.

- A look comes in the hours you chose to hear from your bots, only when there is something to learn from (five finished
  pieces of work, or one that failed or that you wrote on), and at most six such suggestions wait for one bot.
- Each look is counted in the bot's usage and stops at its spending limit. Turning it off also stops a look under way.
- A paused or archived bot is left alone, and so is everyone's while **Update notes from conversations** is off. A bot on
  an agent the server cannot ask on the side gets none: Claude, Codex and codezal bots do.

`GET` and `PUT /api/bots/<bot>/run-lessons` with `{"every": "off" | "daily" | "weekly"}` read and set it.
`GET /api/note-suggestions` lists the notes, `POST /api/note-suggestions/<id>/accept` with an empty body or
`{"text": "<your text>"}` keeps one, and `POST …/<id>/dismiss` lets it go.

## Behaviour checks

Instructions, skills and routines grow, and a change that mends one thing can break another without anyone seeing it. A
bot can keep small cases it has to pass: one thing it is told, and what must hold after it. They are on the bot's page of
the computer app under **Behaviour checks**. A case checks the bot's instructions, one of its skills or one of its
routines, and holds the answer and the steps to plain rules, with no model as a judge:

- the answer has one of some words, or none of them;
- a step like one of some is taken, no step like them is, or no step at all;
- the person is asked nothing on a card.

For a routine, what is told is the words that come with its start (a mail, a call), or nothing for one that runs by the
clock; `"run": "<id>"` over the API takes them from one of its runs.

The cases run one after another in a chat of their own, each in a fresh session that is held to looking, as a routine's
rehearsal is. A step that would change or send something is not taken but written down, no card is shown, and the bot
works in an empty folder with a copy of its skills, so nothing it does reaches its folder, its project or its notes. A
bot on an agent that cannot be held to looking cannot run them.

They run:

- when you press **Run**, or when the bot runs them itself (`eval_run`), also on a text it means to propose;
- when the bot proposes new instructions, a new text for a skill, or changes a routine's instructions. If a case fails,
  the bot is told which and why and mends its text, twice at most. After that, or when it proposes the same text again
  because the case is what is wrong, the proposal comes to you with what did not pass. A change of a routine you asked
  the bot for in the chat is then made, and the bot is told to say what did not pass;
- on the advice a failing routine gets from its bot, in the same way;
- in the background when a change to the instructions is suggested, when you take a change to a skill back, or when you
  edit a routine's instructions. Your own edits are saved at once and never wait for a case.

A passed case accepts nothing: new instructions still wait for your yes on a card, and a skill for **Accept**.

- A bot can propose a case (`eval_propose`), as after a mistake you corrected. It waits on the bot's page and does not
  run until you accept it. A bot cannot change or remove one. Changes by people are written to the access log.
- Each case is a turn of the bot and is counted in its usage. A bot has at most 20 cases; one takes three minutes at
  most unless it says otherwise (`seconds`, up to ten minutes), and one run half an hour. A run stops at the bot's
  spending limit, and a bot has one run at a time.
- Everyone who may edit the bot sees its cases, except those of someone else's routine. What a run found is only for the
  one it ran for, as the bot answers with their notes at hand. The last 20 runs are kept.
- A run the server stopped under counts as failed. A case that passes once can fail the next time, as a model does not
  answer the same way twice; a case with loose words is steadier than one with exact ones.

`GET /api/bots/<bot>/cases` lists the cases and the last runs, `POST` keeps a new one, `PUT` and `DELETE` on
`/api/bots/<bot>/cases/<id>` change and remove one. The body is what the files in `evals/` hold, with a `target`:

```sh
curl -X POST -H "Authorization: Bearer $KEY" -H 'Content-Type: application/json' \
  http://127.0.0.1:7420/api/bots/<bot>/cases \
  -d '{"name":"asks before guessing a time","say":"Remind me every day.","target":{"kind":"instructions"},
       "expect":{"toolsNone":["routine_create"],"saysAny":["?"]}}'
```

`POST /api/bots/<bot>/case-runs` runs them: all with `{}`, some with `{"cases": ["<id>"]}`, or those of a target on a
text that is not saved with `{"target": {"kind": "skill", "of": "weekly-report"}, "candidate": "<text>"}`. `DELETE` on
`/api/bots/<bot>/case-runs/<id>` stops one.

## Skills

A skill is an Agent Skills folder: a `SKILL.md` saying when to use it and what to do. The server writes it into the
bot's folder, and the CLI reads it on its next start:

| Agent | Folder |
| --- | --- |
| Claude Code | `.claude/skills/` |
| codezal | `.agents/skills/` |

Other files in a skill's folder (a script, say) are left as they are.

```sh
curl -X PUT -H "Authorization: Bearer $KEY" -H 'Content-Type: application/json' \
  http://127.0.0.1:7420/api/bots/<bot>/skills/weekly-report \
  -d '{"description":"Writes the weekly report on Fridays.","body":"1. Collect the week'"'"'s notes.\n2. Write a short report."}'
```

`GET /api/bots/<bot>/skills` lists them, `DELETE` on the same path removes one. Those who may only talk with a shared
bot see its skills but do not change them.

A skill can also be given to many bots at once, so one text is kept in one place:

| Given to | By | Reaches |
| --- | --- | --- |
| One bot | its owner | that bot |
| All my bots | a person | every bot they own, also ones made later |
| Every bot on the server | an owner or admin of the server | everyone's bots |

The nearest one wins: a bot's own skill over the person's, and the person's over the server's. A skill deleted on one
bot is turned off for that bot only. Locking a shared skill reverses this: bots follow it as it is written, and a bot's
own skill of that name is set aside until the lock or the shared skill goes. A server's lock wins over a person's.
Text that looks like a key or a password is refused, since other people's bots would read it.

`GET /api/shared-skills` lists what reaches the person's bots. `PUT /api/shared-skills/<person|server>/<name>` gives or
changes one, from a bot that has it (`{"bot": "<bot>"}`) or from a `description` and a `body`, and `{"locked": true}`
locks it; `DELETE` on the same path stops giving it. `POST /api/bots/<bot>/skills/<name>/on` turns a skill back on for
a bot it was turned off for. Changes to the server's skills are written to the access log.

Every change to a bot's skills is kept, whoever made it, also one made straight in the bot's folder. Settings › Memory
lists them with the changes to notes, and a change can be taken back while nothing changed the skill since. Only the
`SKILL.md` is kept and brought back, not the other files in the folder. `GET /api/bots/<bot>/skill-history` lists a bot's
changes and `POST /api/bots/<bot>/skills/<name>/restore` with `{"change": "<id>"}` takes one back. `GET /api/learned`
gives what the person's bots learned as one answer: proposed skills, open questions, counts and changes.

Those who look after the server can turn on "Propose skills for repeated work" under Settings › Features (or
`PATCH /api/settings` with `{"features": {"proactiveSkillProposals": true}}`). Once a week each bot's small model then
looks over what its owner asked it in the last four weeks and proposes a skill for work that came back at least three
times. The owner accepts or dismisses it, and one dismissed is not proposed again. A bot with memory off, and a person
who turned updating notes from conversations off, are left out.

The skill "Credit OpenRustBot" asks a bot to add a `Co-authored-by:` line for OpenRustBot to the commits and pull
requests it writes. Only a bot given that skill does so. It is an instruction to the bot, not a Git hook: nothing checks
that the line is there, and `user.name`, `user.email` and earlier commits stay as they are. The name and address in the
line can be changed by editing the skill.

## Routines

A routine is a prompt a bot runs on a schedule, in a chat of its own.

**When it runs.** The schedule is read in the routine's time zone:

- hourly, daily, Monday to Friday, weekly, or monthly;
- every two to four weeks from a chosen week;
- every few minutes (five at least);
- a five-field cron expression;
- once at a set time;
- or only when it is started.

**What else starts it.** Besides its clock, a routine can be started by:

- a call to its own address;
- a new mail in the owner's Gmail or Outlook, or to the bot's own address;
- a row added to or changed in a table;
- a message in a Slack or Teams channel or in a [Telegram group](chat-apps.md#a-telegram-group-that-starts-a-routine);
- a Google Calendar event or WhatsApp messages;
- a script on the server's machine ([below](#from-a-script-on-the-servers-machine)).

**Without a routine.** Bots also start a few things by themselves: they remind you of a deadline or a promise they
noticed, come back to what they said they would check, and go on once with work whose goal is not met. Settings ›
General says how far that goes:

- *Do nothing*: no bot starts anything by itself, and quiet chats are not looked over. Your messages, your routines and
  the reminders you ask for still come.
- *Remind me*: the reminders above, as they always were.
- *Follow my work too*: your assistant looks over your work too, as below.

A day has a number of such turns (20 unless you choose another) and, when you set one, a cost of their own, besides your
spending limits. What does not fit, and what would come in the night, waits for the next morning. Today shows what they
started, how much of the day's room is used, and a button that pauses all of it until the next morning. An alert or a
loose end there can be closed, put off, or, for an alert, marked so that none like it comes again.

A reminder only tells you what it found and asks before it changes or sends anything; your answer in the chat is a turn
of yours, with its usual approvals. A bot that goes on with its goal does so with the work you gave it, under the same
approvals as before.

**Your assistant following your work.** The bot at the head of your list can look over your work by itself: choose it
as above, or switch it on in its panel. Three times a working day it looks at what you said in your chats and what came
in the apps you connected, prepares what it can and keeps what is open on Today. It only reads; what it would send or
change it offers, and does once you say so in the chat. Its panel says when it last looked and looks next; to change
the times, ask it.

**Steps and checks.** A routine can be split into steps whose conditions send the run on or back, and it can check a
page, a file or a mail with no AI before a run at its time.

```sh
curl -X POST -H "Authorization: Bearer $KEY" -H 'Content-Type: application/json' \
  http://127.0.0.1:7420/api/bots/<bot>/routines \
  -d '{"name":"Morning","prompt":"Summarise the day ahead.","schedule":{"type":"weekdays","time":"08:30"},"timezone":"Europe/Istanbul"}'
```

- `POST /api/routines/<id>/run` runs it now, `GET /api/routines/<id>/runs` shows its history.
- A run that is due while the previous one still goes is skipped, and so is one the server missed by more than 15
  minutes.
- A bot can also set up its own routines from a chat (`routine_create`).

### From a script on the server's machine

A script, a cron job or a self-hosted CI runner on the machine the server runs on starts a routine with a command, so
nothing has to be opened to the outside:

```sh
openrustbot-server trigger <routine id> --key "build-$BUILD_ID" --payload-file event.json --data-dir data --json
```

- The words the run is given come from the file or from standard input, up to 50,000 characters. The bot reads them as
  data, as it does what comes to a routine's address: a step that would change something asks you on a card first.
- `--key` names the event. The same key starts the routine once within 60 days, also across a restart, so a script may
  safely send it again.
- It prints `started`, `queued` (a run goes, or the routine's pre-check looks at it first), `duplicate` or `spooled`, and
  ends with 0 for each. It ends with another code when the event was not taken: no such routine, a routine that is off, a
  paused or archived bot, or 20 events waiting already.
- When no server answers, the event is `spooled`: it waits in the data folder, 200 of them at most, and is taken when the
  server runs. One whose routine is off or gone by then is set aside; the routine's runs say so, and *Check the server's own data* in
  Settings › General clears those away.
- The routine's id is in its web address, and `GET /api/routines` lists them. In a container, run the command there:
  `docker exec -i <container> openrustbot-server trigger …`.

`POST /api/routines/<id>/events` with `{"key":"…","payload":"…"}` does the same over HTTP, with the owner's key.
