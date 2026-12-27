# What a bot can reach

A bot works either in **its own folders** or on **the whole computer**.

## Its own folders or the whole computer

| A bot reaches | When |
| --- | --- |
| The whole computer | In its owner's own chats, when the owner runs or administers the server. It works as a coding agent its owner started would: asked to work on a project in the owner's Documents, it works where the project is. |
| Only its own folders | When the owner turns on "Only its own folders" in the bot's advanced settings, and always in a guest's, a group's or another person's chat, in a chat that may only look, and in a routine run that words from outside started. |

Even with the whole computer:

- the server's own data folder (its database, keys and every other person's chats) stays closed to the file tools, and
  to commands where the system walls them off (below), except the chat's own folders in it;
- the folders the person keeps as they are stay unchanged;
- commands that wipe a disk or a home folder, or stop the machine, are refused, and so is removing the server's data
  folder or a folder in it that holds other bots' work (`rm -rf ../*` from the bot's folder);
- a connected app's tool that says it spends credits is asked about first, until the person allows it always.

## Claude Code

Outside a container, a Claude bot's commands run in the operating system's sandbox.

| | In its own folders | With the whole computer |
| --- | --- | --- |
| Commands read | Not the home folder or the server's data, apart from the chat's own folders and the git settings | Everything but the server's data |
| Commands write | Only in the chat's own folders | Anywhere but the server's data |
| File tools | Only the chat's folders, everywhere | Anywhere but the server's data |

In its own folders, programs installed in the home folder (`~/.cargo`, `~/.nvm`) and sign-ins kept there (ssh keys,
`gh`) are out of reach of the commands.

A command that reaches a host is asked about first: a bot with full access lets it through, a bot that asks first
shows a card.

One gap remains: a Claude command may still make a new file at the top of the data folder, beside the folders that
lead down to the chat's own. What is there already stays closed.

## Codex, Agent Client Protocol agents and codezal

With the whole computer, Codex runs without its sandbox, and an agent that speaks the Agent Client Protocol, or
codezal, is let through outside its folder. Then:

- a file tool that names a path in the server's data is refused;
- a command is not judged by the paths in its text. Its text does not tell what it reaches: a script goes unseen, while
  a bot naming its own files was refused and its work stopped.

What keeps commands out of the data is the system around them: Claude's sandbox outside a container, the walls codezal
has everywhere, and those the server puts around every agent in the Docker image. Outside a container, Codex and an
agent that speaks the Agent Client Protocol have none, in any chat: their commands can read the data folder, and there
the computer is the boundary. Give such a bot, and a chat with it, only to people you trust with that.

## codezal's own walls

A codezal bot runs its tools in its own process, which is kept out of the server's data folder wherever the server
runs, the Docker image included:

- on Linux by Landlock, which a container's default limits allow;
- on macOS by the system's sandbox.

In the data folder it reads and writes its own folders, its owner's shared folder and its chat's codezal home, and
nothing else. In the image, where the home is the data folder, its tools get a home of the chat's own.

A codezal chat does not start where Landlock is missing (a Linux kernel before 5.13, or one that leaves it out). Turn
the walls off with `OPENRUSTBOT_CODEZAL_SANDBOX=false` only where something else keeps bots from the data.

## Codex's reads

Codex's own sandbox writes only in the chat's folders, but its commands read anywhere, and those it knows only read
(`cat`, `ls`) run unasked. So outside a container a Codex bot's commands can read the server's data folder, its
database, access key and secret key included. Codex can keep a folder from its own sandbox's reads only through
permission profiles that its app server offers as an experiment, and on Windows it refuses such a profile; the server
does not use them yet.

Where Codex's own sandbox is off, as in the Docker image, the server puts the whole Codex process behind the same walls
as codezal (Landlock on Linux, the sandbox on macOS): it reads and writes the chat's own folders and its Codex home,
reads Codex's own install, and reaches nothing else of the data. It reads the login from a copy in its home; a token
it renews there goes back to the login when the chat's Codex next starts. Such a Codex chat does not start where the
walls cannot be put up; turn them off with `OPENRUSTBOT_CODEX_WALLS=false` only where something else keeps bots from
the data. The walls are not put up around Codex's own sandbox: neither Landlock nor macOS lets that sandbox start
inside them.

## Walls around Claude Code and the other agents

Where Claude Code's own sandbox is off on Linux, as in the Docker image, the server puts its whole process behind the
same walls. In the data folder it reads and writes the chat's own folders, the notes Claude keeps for the bot's working
folder, and the login, and reads its own install. Each chat gets a config folder of its own, so it does not see another
chat's records. A chat begun before the walls goes on with its session, and can read the long results saved in it.

The login is one for all chats, because a renewal makes the one before it stale. It lies in `login` in Claude's config
folder, and its usual place holds a link to it. So a Claude bot's commands can read that login, as they could before.

An agent that speaks the Agent Client Protocol keeps its sign-in, settings and sessions in folders of the home. Behind
its walls (`OPENRUSTBOT_AGENT_WALLS=true`, set in the image) those folders stay open to it. So what such an agent keeps
there is open to all chats with the same agent; another agent's folders, the database, the keys and the other bots'
folders are not. The server lists the agent's models behind the same walls, as a chat can change the agent's settings.

In the image the home is the data folder itself, so a chat with any of these bots gets a home of its own in its private
folder. Of the server's home it gets there:

- the programs and Python packages installed for the bots in `.local`, to run and not to change. What a bot installs
  goes to its own home, which comes first on its `PATH`;
- the person's git settings (`.gitconfig`, `.config/git`), under the bot's own;
- `Desktop`, `Documents`, `Downloads`, `Music`, `Pictures` and `Videos`, in chats that reach the whole computer.

Anything else a bot had put in the home before the walls is closed to it: move it to the bot's folder. So are the keys
kept there (`.ssh`, `.git-credentials`): connect the service to the bot instead.

On a Mac neither is put up: Claude's login lies in the keychain there, and macOS starts no sandbox inside another. These
bots ran without walls before, so where the system cannot put them up the server warns in its log and starts them without. `OPENRUSTBOT_CLAUDE_WALLS=false` and `OPENRUSTBOT_AGENT_WALLS=false` turn the walls off. A Claude session begun
behind them lies in the chat's own folder, so once they are off that chat starts a new one.

## In the Docker image

On Linux, the agents' own sandboxes need bubblewrap, which a container's default limits do not let run. So the image
turns them off, and puts the walls above around each agent. The container is the boundary for everything else. The
server passes the CLIs no secrets in their environment.

| Setting in the image | What it turns off |
| --- | --- |
| `OPENRUSTBOT_CLAUDE_ENV_SCRUB=false` | Claude Code stripping login secrets from the environment of a bot's commands |
| `OPENRUSTBOT_CLAUDE_SANDBOX=false` | Claude Code keeping a bot's commands in its sandbox: they run behind the walls above |
| `OPENRUSTBOT_CODEX_SANDBOX=false` | Codex's sandbox: Codex is told its sandbox is outside it, so it runs a bot's commands as they are, behind the walls above |
| `OPENRUSTBOT_BROWSER_SANDBOX=false` | The sandbox of Chromium, which the image carries for the bots' own browser. It also runs without `/dev/shm`, which a container keeps small. |

On a Linux host without Docker, install bubblewrap and socat instead: a Claude chat does not start without them.
