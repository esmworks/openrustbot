# The desktop app and its local server

The desktop app is built for macOS (Apple silicon), Windows and Linux (x86_64), each with the server beside it, and
the releases carry the three.

Started without `OPENRUSTBOT_URL`, the desktop app runs the server on this computer: it joins the server already
running on its data folder (`~/Library/Application Support/openrustbot` on macOS, `%LOCALAPPDATA%\openrustbot` on
Windows, `$XDG_DATA_HOME/openrustbot` or else `~/.local/share/openrustbot` on Linux, or `OPENRUSTBOT_DATA_DIR`), or
starts `openrustbot-server` from next to itself (or `OPENRUSTBOT_SERVER_BIN`) as a process of its own, writing to
`server.log` in that folder. The server stays on: closing the window, quitting the app or the app failing leaves it
and its bots running, so their routines and links stay within reach of the phone, and it runs fully while the window
shows another server. Idle it holds little memory, since the agents, the browser and a bot's computer start only when
there is work. Only one server works on a data folder: a second one, or an import, refuses to
start while it runs. A running server names its pid and port in
`server.json` in the data folder; the app trusts that file only once the port answers with the folder's key.

With `OPENRUSTBOT_URL` (and `OPENRUSTBOT_ACCESS_KEY`), the app talks to that server instead.

The app can also keep other servers and move between them without being restarted: the menu over the person at the
foot of the list, and Settings › Bağlantı, list this computer's server first and the others under it. A server is
added by its address and access key, or by the pairing link its own Bağlantı page shows, which the app trades for a
device session of its own (listed, and ended, among that server's signed-in devices). The app checks that the server
answers and takes the key before it saves or opens it. Moving to another server makes the window anew on it; this
computer's server keeps running meanwhile. The list and the one open last are kept in `desktop-servers` in the
platform's app data folder, beside the app's other choices and readable by this user alone, and the app opens on that server next time; `OPENRUSTBOT_URL` still wins over
it.

The window has three columns. On the left are the bots by group, each with its face, its latest line, when it was
written and a dot for unread words; pressing one opens its main chat. In the middle is the chat, under a header whose
bot button lists the bot's other chats (its own, its routines' and those other bots opened), starts a new one and
renames the one on screen. On
the right, hidden when the window is narrow, is the bot's panel: what it is for, its routines (run now, on or off),
its notes and who it is shared with. Pressing its face, or the model in the header, opens the bot's page: its face (a
shape or an emoji) and colour, name, a short description (shown under its name in the panel), group (or a new one), instructions, engine and model, sharing, whether it is a manager, its
routines and notes, and Archive, which takes it out of the list until it is brought back from the groups in the
settings. Changes wait for Save. The plus at the top of the list opens the same page empty, to make a bot, which then
opens in its chat. The person at the foot of the list shows whether the server is reached and opens a menu with the
profile and settings. The gear at the top of the list (or ⌘,) opens the settings
over the whole window, with
their sections on the left and a search over them: your profile, the look, the model providers of codezal bots and their keys, your
own notes, every routine, the groups and which bot is in which, the people on the server, a QR code that pairs a
phone (only when the server runs with `--public-url`) with the signed-in devices, and the app's version. ⌘K finds a chat by its title or its bot's name. Files go with a message through the composer's
attach button, a paste or a drop on the chat, up to 25 MB each. While a bot waits on a secret answer, the composer
masks what is typed.
