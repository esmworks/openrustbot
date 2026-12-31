# The desktop app and its local server

The desktop app is built for macOS (Apple silicon), Windows and Linux (x86_64), each with the server beside it, and
the releases carry the three.

## The server on this computer

Started without `OPENRUSTBOT_URL`, the desktop app runs the server on this computer. It joins the server already
running on its data folder, or starts `openrustbot-server` from next to itself (or `OPENRUSTBOT_SERVER_BIN`) as a
process of its own, writing to `server.log` in that folder. A development build, which builds in
`apps/desktop/target`, also takes the server built in its checkout's `target` for the same profile
(`cargo build --bin openrustbot-server`).

| System | Data folder |
| --- | --- |
| macOS | `~/Library/Application Support/openrustbot` |
| Windows | `%LOCALAPPDATA%\openrustbot` |
| Linux | `$XDG_DATA_HOME/openrustbot`, or else `~/.local/share/openrustbot` |
| Any | `OPENRUSTBOT_DATA_DIR`, when set |

- **It stays on.** Closing the window, quitting the app or the app failing leaves the server and its bots running, so
  their routines and links stay within reach of the phone. It runs fully while the window shows another server.
- **It is light when idle.** The agents, the browser and a bot's computer start only when there is work.
- **One server per data folder.** A second one, or an import, refuses to start while it runs. A running server names
  its pid and port in `server.json` in the data folder; the app trusts that file only once the port answers with the
  folder's key.

With `OPENRUSTBOT_URL` (and `OPENRUSTBOT_ACCESS_KEY`), the app talks to that server instead.

### On a computer with little memory, or in WSL

The app and its idle server take a few hundred megabytes together. Each agent at work takes a few hundred more, and so
does a bot's browser; a bot's own computer takes two gigabytes or more. On Linux, while less than a tenth of the memory
is free, and on a Mac that says its memory is critically short, the server closes browsers left alone for half a minute
and agents left alone for two minutes; an agent starts again with the next message.

WSL holds only the memory `.wslconfig` gives it, for everything that runs in it. With 4 GB, leave the bots' own computers
off, or give it more (`memory=8GB` under `[wsl2]`, then `wsl --shutdown`). The server can also run in WSL alone, with the
app on Windows opening it by its address and access key.

### When the window or the graphics driver misbehaves

Started from a terminal with `RUNE_GPU_LOG=1`, the app names the graphics card it draws with. On Windows it takes the
one that drives the main display; over Remote Desktop, where no card drives one, the faster card. On Linux it takes a
graphics card where there is one, and draws on the processor where there is only a software driver.

| Variable | What it does |
| --- | --- |
| `WGPU_ADAPTER_NAME` | Draws with the card whose name holds these words (`NVIDIA`), and with no other. |
| `WGPU_POWER_PREF` | `high` draws with the faster card, `low` with the one that uses the least power. |
| `RUNE_GPU_BACKEND=gl` | On Linux, draws through OpenGL instead of Vulkan. |
| `RUNE_CPU_FIRST=only` | Draws on the processor, and starts the graphics driver only for what cannot be drawn without it. |

## Other servers

The app can also keep other servers and move between them without being restarted. The menu over the person at the
foot of the list, and Settings › Bağlantı, list this computer's server first and the others under it.

- **Adding one:** by its address and access key, or by the pairing link its own Bağlantı page shows, which the app
  trades for a device session of its own (listed, and ended, among that server's signed-in devices). The app checks
  that the server answers and takes the key before it saves or opens it.
- **Moving to one** makes the window anew on it; this computer's server keeps running meanwhile.
- **The list** and the one open last are kept in `desktop-servers` in the platform's app data folder, beside the app's
  other choices and readable by this user alone. The app opens on that server next time; `OPENRUSTBOT_URL` still wins
  over it.

### One bot on several servers

The same bot can live on more than one of your servers, for instance at home and at the office. Its page has "On other
servers", which takes it to a server you pick: the window moves there and asks which bot of that server it is, or makes
it anew. From then on both are one bot to you. The list shows a small server mark beside it, and its menu and its page
open it on the other server.

- **What stays apart.** Each server has a bot of its own, with its own chats, tasks, files, notes, accounts,
  connections, folders and rights. The servers never speak to each other. Each only holds a random link for its bot,
  which lets nobody in; which servers the bot is on is known to your apps alone.
- **Taking the settings along.** Press "Take the settings there" to make the bot on the other server the same as this
  one: its name, face, description, instructions, model, labels, skills and routines. You see each change before
  anything is done. Nothing is carried over by itself, and nothing that is only on the other server is removed.
- **What it asks only grows.** Rules that hold a bot back are added and never taken away, and what it asks before it
  acts changes only to something stricter. What it may do without asking is not carried at all. New routines come
  switched off.
- **Separating.** "Separate" on the bot's page ends it for this server's bot; both bots stay as they are.

The iPhone app does all of this too: it shows the mark, opens the bot on the other server, makes a bot there or joins
one that is already there, takes the settings along and separates them. Both servers need this version.

## The window

The window has three columns.

| Column | What is in it |
| --- | --- |
| Left | The bots by group, each with its face, its latest line, when it was written and a dot for unread words. Pressing one opens its main chat. |
| Middle | The chat, under a header whose bot button lists the bot's other chats (its own, its routines' and those other bots opened), starts a new one and renames the one on screen. |
| Right | The bot's panel, hidden when the window is narrow: what it is for, its routines (run now, on or off), its notes and who it is shared with. |

### A bot's page

Pressing a bot's face, or the model in the header, opens the bot's page:

- its face (a shape or an emoji) and colour, name, and a short description (shown under its name in the panel);
- its group (or a new one), instructions, engine and model;
- sharing, and whether it is a manager;
- its routines and notes;
- its version history, task checks, behaviour checks and GitHub repositories (`working-with-bots.md`);
- Archive, which takes it out of the list until it is brought back from the groups in the settings.

Changes wait for Save. The plus at the top of the list opens the same page empty, to make a bot, which then opens in its
chat.

### Settings

The person at the foot of the list shows whether the server is reached and opens a menu with the profile and settings.
The gear at the top of the list (or ⌘,) opens the settings over the whole window, with their sections on the left and a
search over them:

- your profile and the look;
- the model providers of codezal bots and their keys, and the model and effort of each of your bots, which can also be
  given to all of them at once;
- your own notes, every routine, and the groups and which bot is in which;
- the people on the server;
- a QR code that pairs a phone (only when the server runs with `--public-url`), with the signed-in devices;
- the app's version.

### Finding chats and sending files

- ⌘K finds a chat by its title or its bot's name.
- Files go with a message through the composer's attach button, a paste or a drop on the chat, up to 25 MB each.
- While a bot waits on a secret answer, the composer masks what is typed.
