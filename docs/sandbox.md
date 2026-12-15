# What a bot can reach

A bot reaches either its own folders or the whole computer. In its owner's own chats, when the owner runs or
administers the server, a bot reaches the whole computer, as a coding agent its owner started would: a request to
work on a project in the owner's Documents is carried out where the project is. The owner can keep a bot to its own
folders in its advanced settings ("Only its own folders"). In a guest's, a group's or another person's chat, in a chat
that may only look and in a routine run that words from outside started, every bot stays in its folders. Even with
the whole computer, the server's own data folder (its database, keys and every other person's chats) stays closed
but for the chat's own folders in it, the folders the person keeps as they are stay unchanged, and commands that wipe
a disk or a home folder, or stop the machine, are refused.

Outside a container, a Claude bot's commands run in the operating system's sandbox. In its folders they may not read
the home folder or the server's data, apart from the chat's own folders and the git settings, and they write only in
those folders; the file tools stay in the chat's folders everywhere, and programs installed in the home folder
(`~/.cargo`, `~/.nvm`) and sign-ins kept there (ssh keys, `gh`) are out of reach of the commands. With the whole
computer the sandbox hides only the server's data and lets the commands write anywhere else, and the file tools go
anywhere but there. A command that reaches a host is asked about first; a bot with full access lets it through, a bot
that asks first shows a card. A Claude command may still make a new file at the top of the data folder, beside the
folders that lead down to the chat's own; what is there already stays closed. Codex runs without its sandbox for the
whole computer, and an agent that speaks the Agent Client Protocol or codezal is let through outside its folder: a
step they ask about that names the server's data is refused, but a command Codex knows only reads (`cat`, `ls`) runs
unasked, as it could read anywhere in its sandbox before, and a command that builds a path as it runs is not seen.
For those engines the data stays out of reach of the file tools and of the commands that name it, not of every
command.

In the image, Claude Code does not strip login secrets from the environment of a bot's commands
(`OPENRUSTBOT_CLAUDE_ENV_SCRUB=false`) or keep them in its sandbox (`OPENRUSTBOT_CLAUDE_SANDBOX=false`), and Codex is told
its sandbox is outside it (`OPENRUSTBOT_CODEX_SANDBOX=false`), so it runs a bot's commands as they are: on Linux all three
need bubblewrap, which a container's default limits do not let run. The container is the boundary, and the server
passes the CLIs no secrets in their environment. On a Linux host without Docker, install bubblewrap and socat instead:
a Claude chat does not start without them.

A codezal bot runs its tools in its own process, which is kept out of the server's data folder wherever the server
runs, the image included: Landlock on Linux, which a container's default limits allow, and the system's sandbox on
macOS. It reads and writes its own folders, its owner's shared folder and its chat's codezal home, and nothing else
there; in the image, where the home is the data folder, its tools get a home of the chat's own. A codezal chat does
not start where Landlock is missing (a Linux kernel before 5.13, or one that leaves it out); turn the walls off with
`OPENRUSTBOT_CODEZAL_SANDBOX=false` only where something else keeps bots from the data.

The image carries Chromium for the bots' own browser, which runs without its own sandbox there
(`OPENRUSTBOT_BROWSER_SANDBOX=false`) for the same reason, and without `/dev/shm`, which a container keeps small.
