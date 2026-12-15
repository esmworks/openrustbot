<p align="center">
  <img src="assets/icon/icon-1024.png" width="112" alt="OpenRustBot">
</p>

<h1 align="center">OpenRustBot</h1>

<p align="center">
  <b>The open-source Grok Bot alternative, written in Rust.</b><br>
  A team of AI bots on your own server or your own computer, in one chat app.
</p>

<p align="center">
  <a href="https://www.openrustbot.com">openrustbot.com</a> ·
  <a href="https://github.com/esmworks/openrustbot/releases/latest">Download</a> ·
  <a href="#on-a-server-of-your-own">Install on a server</a> ·
  <a href="#why-rust">Why Rust</a>
</p>

<p align="center">
  <a href="https://github.com/esmworks/openrustbot/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/esmworks/openrustbot?label=release&color=A54725"></a>
  <img alt="Written in Rust" src="https://img.shields.io/badge/written_in-Rust-A54725?logo=rust">
  <img alt="macOS, Windows, Linux, iPhone" src="https://img.shields.io/badge/runs_on-macOS_·_Windows_·_Linux_·_iPhone-3D4553">
  <img alt="Claude Code, Codex, codezal" src="https://img.shields.io/badge/agents-Claude_Code_·_Codex_·_codezal-3D4553">
  <a href="LICENSE"><img alt="MIT license" src="https://img.shields.io/badge/license-MIT-3D4553"></a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: light)" srcset="assets/readme/chat-light.png">
    <img src="assets/readme/chat.png" width="880" alt="Ada, a research bot, writes the morning brief of what the other bots did overnight">
  </picture>
</p>

OpenRustBot runs AI agents as bots, on a server of your own or on your own computer. Each bot works through an agent
CLI (Claude Code, Codex, codezal with a model provider's key, Antigravity or another coding agent), keeps its own
folder, notes, skills and routines, and can browse the web and use a desktop computer of its own. People reach their
bots from the desktop app (macOS, Windows and Linux), the iPhone app, and Telegram, Slack, Discord and Microsoft Teams.

They run on the Claude, ChatGPT, Copilot or Gemini plan you already have, ask before they do anything that matters,
and keep their data in a folder of yours.

## Download

| Where | Get it |
| --- | --- |
| **macOS** (Apple silicon) | [OpenRustBot.dmg](https://github.com/esmworks/openrustbot/releases/latest), about 80 MB, signed and notarized |
| **Windows** (x64) | [OpenRustBot-windows.zip](https://github.com/esmworks/openrustbot/releases/latest), about 65 MB |
| **Linux** (x64) | [OpenRustBot-linux.tar.gz](https://github.com/esmworks/openrustbot/releases/latest), about 75 MB |
| **A server** (Ubuntu or Debian) | `curl -fsSL https://openrustbot.com/install.sh \| sudo bash` ([details](#on-a-server-of-your-own)) |
| **iPhone** | Pairs with your server from its Connection page ([People and phones](#people-and-phones)) |

## What it does

<table>
  <tr>
    <td width="50%" valign="top">
      <b>A team, not one assistant.</b> Every bot has its own job, model, folder and memory. Put a few in a group
      chat and they hear each other and pass the work on.
    </td>
    <td width="50%" valign="top">
      <b>Real work on your code.</b> A coding bot runs Claude Code, Codex or codezal in your repository: it reads,
      edits, runs the tests and opens the pull request.
    </td>
  </tr>
  <tr>
    <td>
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="assets/readme/group-light.png">
        <img src="assets/readme/group.png" alt="A group chat where Ada, Max and Nova prepare a launch together">
      </picture>
    </td>
    <td>
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="assets/readme/coding-light.png">
        <img src="assets/readme/coding.png" alt="Max, a coding bot, fixes a login timeout and opens a pull request">
      </picture>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <b>Ready-made bots.</b> Add a researcher, a day planner, a ghostwriter or a subscription watcher with one
      press; each comes with its skills and routines.
    </td>
    <td width="50%" valign="top">
      <b>Yours to shape.</b> Pick a bot's face, write its instructions, give it a model and an effort, and a voice
      that reads its replies aloud.
    </td>
  </tr>
  <tr>
    <td>
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="assets/readme/discover-light.png">
        <img src="assets/readme/discover.png" alt="Discover: ready-made bots to add">
      </picture>
    </td>
    <td>
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="assets/readme/bot-settings-light.png">
        <img src="assets/readme/bot-settings.png" alt="A bot's settings: avatar, name, instructions, model and voice">
      </picture>
    </td>
  </tr>
</table>

And more, each described further down:

- **[Routines](#routines)**: a bot works on a schedule, on each new email or on each new row, and tells you what it did.
- **[Its own computer](#the-bots-computers)**: a bot can browse and use a Linux desktop of its own, in a sandbox.
- **[Bots working together](#bots-working-together)**: group chats where bots hear each other and pass work on.
- **[Chat apps](#chat-apps)**: reach your bots from Telegram, Slack, Discord and Microsoft Teams.
- **[Files](#files), [cards](#cards) and [skills](#skills)**: bots read and write files, show cards you answer, and learn kinds of work.
- **[People and phones](#people-and-phones)**: invite others to your server and pair the iPhone app.
- **[Backups](#backups)**: the whole data folder in one password-sealed archive, made while the server runs.

## Why Rust

OpenRustBot began as an Electron app. We rewrote the desktop app and its server in Rust, and measured both on the
same Mac in December 2026:

| | Earlier Electron app | OpenRustBot (Rust) |
| --- | --- | --- |
| Memory, both idle | 664 MB | **223 MB** |
| Download for macOS | 393 MB | **77 MB** |
| App on disk | 724 MB | **180 MB** |

Memory is the macOS footprint of all of each app's processes. The disk sizes leave out the agent CLIs: the Electron
app carried Claude's inside it, while OpenRustBot downloads the agents you pick.

The parts inside are Rust and ours as well: [codezal](https://github.com/esmworks/codezal), the coding agent a bot
runs with a model provider's key, and [kulube](https://github.com/esmworks/kulube), which runs the virtual machines a
bot's computer lives in.

## On a server of your own

On Ubuntu (22.04 or later) or Debian (12 or later), with at least 1 GB of memory:

```sh
curl -fsSL https://openrustbot.com/install.sh | sudo bash
```

`docker/install.sh` installs the server without Docker, as systemd services: it downloads the server and the
bots' computer service for the machine's processor from the latest release (`--version <tag>` for another one),
checks them against the release's checksums, and puts Caddy in front of the server on ports 80 and 443 with a Let's
Encrypt certificate, at an sslip.io name made from the machine's public address (`203.0.113.7` →
`203-0-113-7.sslip.io`) or at `--domain bot.example.com`. The server itself listens on the machine's loopback only.
When another program already holds ports 80 and 443, it installs without Caddy and says so (`--no-web` makes that
choice by hand). It also installs what the bots use: git, ripgrep, poppler, fonts, bubblewrap and Google Chrome.

The server runs as the `openrustbot` user. Its data is in `/var/lib/openrustbot/data`, apart from the home its agents
see (`/var/lib/openrustbot/home`, with their logins), so Claude Code's and Codex's own sandboxes keep a bot's commands
away from the data, as Chrome's sandbox keeps the pages it opens; in a container none of them can run. The programs
are in `/opt/openrustbot/releases`, with `current` pointing at the one in use, and the settings in `/opt/openrustbot/.env`.
Running the command again, or `openrustbot update`, installs the newest release and keeps the settings and the data;
a new release that does not answer is taken back and the previous one started again. On Ubuntu 23.10 and later, which
let a program make user namespaces only under an AppArmor profile that allows it, the services run under
`openrustbot-userns`, a profile that confines nothing and allows that.

On a machine with 8 GB of memory or more it also runs the bots' computers (see below): the computer service runs as a
user of its own, and each desktop in a bubblewrap sandbox of its own over the desktop's file system, which it
downloads from `ghcr.io/esmworks/openrustbot-computer-root` into `/var/lib/openrustbot-computer/root`. It checks that
the kernel lets the sandboxes open user namespaces and has `/dev/net/tun`, and that the system has pasta (the `passt`
package: Ubuntu 24.04 and Debian 12 and later), and gives the computers half of the memory left after a gigabyte, a
gigabyte for each desktop. `--computer` and `--no-computer` choose by hand, and the choice is kept for updates. Where
something is missing it installs the server without them, says what to change, and bots browse with the server's own
Chrome.

To run the server in Docker instead, on these systems or any other, see "Running the server in Docker" below; the
script does not.

The "Add a server" page of an openrustbot.com account gives the same command with an install code in a line before the
script, and the server joins that account at the end of the install:

```sh
{ echo OPENRUSTBOT_INSTALL_CODE=ABCDE-FGHJK-LMNPQ-RSTUV; curl -fsSL https://openrustbot.com/install.sh; } | sudo bash -s
```

The code is not an argument or a sudo variable, because sudo's log and `ps` show both. It lasts 15 minutes; one that
no longer works leaves the server installed and unlinked.

Afterwards the `openrustbot` command manages the installation:

```sh
sudo openrustbot status        # the services, the version and whether the server answers
sudo openrustbot logs          # logs (server, computer, caddy; all by default)
sudo openrustbot update        # the newest script and server; settings and data stay
sudo openrustbot restart       # restarts the server
sudo openrustbot access-key    # the key the desktop app asks for
sudo openrustbot login         # link to your openrustbot.com account with your email and the code sent to it
sudo openrustbot link          # link to an openrustbot.com account with an install code
sudo openrustbot claude-login  # Claude Code's login; type /login in it
sudo openrustbot uninstall     # removes the programs and services; the data stays (--purge deletes it too)
```

## Running the server in Docker

```sh
docker compose -f docker/compose.yaml up -d
docker compose -f docker/compose.yaml exec openrustbot cat /data/access-key
```

The data folder is the `openrustbot-data` volume. Set `OPENRUSTBOT_ALLOW_HOSTS` to the names clients use to reach the
host (for example its address on the local network). The agent CLIs are not in the image: the server downloads them
on its first start (see below), so that start needs the internet.

The CLIs then need a login to a subscription, kept in the volume: Claude Code to Claude, Codex to ChatGPT and
Antigravity to Google. The owner or an admin signs each in from the desktop app (Settings › Subscriptions): the sign-in
runs on the server, and the app shows the page to open, on any device, with the device code to enter there (ChatGPT) or
a field for the code the page gives back (Claude, Google). Claude Code can still be signed in by hand in the container
once the server's log says `installed cli=claude`; type `/login` in it:

```sh
docker compose -f docker/compose.yaml exec -it -e DISABLE_AUTOUPDATER=1 -e CLAUDE_CODE_SUBPROCESS_ENV_SCRUB=0 \
  openrustbot sh -c 'exec "$(ls -d /data/runtimes/claude/*/package/claude | tail -n 1)"'
```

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

### On a Dokploy server

1. Add a Compose service from this repository and set its Compose Path to `./docker/compose.dokploy.yaml`. That file
   binds no host port: the proxy brings the domain to the server, and the server's plain HTTP stays off the internet.
2. In Environment, set `OPENRUSTBOT_PUBLIC_URL=https://bots.example.com`, the address people will use. The server
   takes requests for that name only.
3. In Domains, add that name for the service `openrustbot`, port `7420`, with HTTPS, and point its DNS record at the
   server.
4. Deploy. The image is built on the server, so the first deploy takes a while; then the server downloads the agent
   CLIs, which needs the internet.
5. Optionally, put the server on your openrustbot.com account: in the service's container terminal, `openrustbot-server login` asks for
   your email and the code sent to it. The account's server list then shows it, and the desktop app opens it from
   there. Alternatively, `cat /data/access-key` gives the key to add it in the desktop app by its address (Settings ›
   Bağlantı); signed in to openrustbot.com there, the app's Link to account button puts it on the account too. Then sign
   the CLIs in from the app's Settings › Subscriptions.

Everything the server keeps is in the `openrustbot-data` volume; back it up with Dokploy's volume backups or with
`openrustbot-server backup` (below).

#### The bots' computers

Every bot has a computer: a Linux desktop with Google Chrome that the owner watches and takes over in the app. On a
Dokploy server they run in the `computer` service, one bubblewrap sandbox per bot in a single container, with no
privilege and no Docker socket; a server set up with `docker/install.sh` runs the same service from the published
image. Each sandbox has its own files, processes and network: a bot cannot see another's
files or reach another's browser. The server gives the service the same commands it would give Docker, through
`orb-docker` and a socket in the `computer-socket` volume; the bots' files are in the `computer-data` volume.

The service's container must be able to open user namespaces, which Ubuntu 23.10 and later refuse to containers unless
an AppArmor profile allows it: `openrustbot-userns`. `docker/install.sh` loads it, and on a Dokploy server the
one-shot `computer-apparmor` service does, before the computer service starts at each deploy: it writes the profile to
the host's `/etc/apparmor.d`, loads it, and exits. It runs privileged and shares the host's processes, which it needs
to reach the host's AppArmor; it runs only the script built into the image, `docker/apparmor/load-on-host.sh`.

If a deploy stops with `service "computer-apparmor" didn't complete successfully`, its log says why. A host whose
AppArmor is older than the profile (AppArmor 4, Ubuntu 24.04 and later) and that does not restrict user namespaces, such
as Debian 12, sets `OPENRUSTBOT_APPARMOR=unconfined` in the Environment tab, and the service then loads nothing. A host
that still shows `apparmor failed to apply profile: write ... attr/apparmor/exec: no such file or directory` for the
computer service runs an older compose file; load the profile by hand once:

```bash
sudo install -m 0644 docker/apparmor/openrustbot-userns /etc/apparmor.d/openrustbot-userns
sudo apparmor_parser -r /etc/apparmor.d/openrustbot-userns
```

At most
`ORB_COMPUTER_MAX` computers (4) run at once, in `ORB_COMPUTER_MEMORY` (10g) together; one left unused sleeps after 30
minutes. Where the service cannot start sandboxes, it says why in its log, and bots browse with the server's Chromium.

When one more computer is needed than may run, the one left alone longest is put to sleep to make room; it keeps its
files and sign-ins and wakes in seconds when its bot needs it. A computer a bot is working on, a step waits for, a
person controls or watches, or a background command holds is never put to sleep for another; when all of them are in
use, the new one says so and starts once one is free. On the desktop app's own server, whose computers (kulube's virtual
machines or Docker's containers) share the person's machine, as many run at once as fit beside 8 GB kept for the
person's own work, at most six: 2 GB each under kulube, 4 GB under Docker. `OPENRUSTBOT_COMPUTER_MAX` sets the number
on any server.

On the desktop app's own server a bot browses in a headless Chrome on the Mac, so opening a page does not wake its
computer: Google's Chrome for Testing headless shell, pinned by version and digest, downloaded into the data folder the
first time a bot needs a browser (about 100 MB to download and 210 MB on disk, once for all bots) unless the Mac
already has a headless Chromium. Until
it is there, a bot browses in its computer's Chrome. When a site turns the headless browser away (a refusal or a bot
check that does not pass), the page is opened again in the Chrome on the bot's computer in the same step, and the bot
browses there while it keeps at it and for 30 minutes after; a step that clicked or typed is not taken again there,
the bot is told to read the page, which moves it. The bot's panel opens the headless browser beside its computer. Sign-ins go along as cookies, through the bot's browser profile;
what a site keeps only in the page's own storage stays with the browser it was made in.

Opening the bot's headless browser in the app watches it: the page is shown live while the bot works in it, with
what the bot is doing, its tabs, and a box to write to the bot. The pictures come over a DevTools connection of the
server's own to the tab the bot drives, so watching never makes the bot wait. "Take over" holds the browser as a step
of the bot's holds it: the bot's step under way ends first, its next ones wait, and the person's mouse and keys, the
address field, back, forward, reload and the tabs work until they give it back. A message sent from the box gives it
back first. The app asks for this with `?watch=1` on the browser's screen; a server without it gives the browser to
the person at once, as before.

A bot can also use the screen of the Mac the desktop app runs on, beside its own computer, with the tools
`mac_screenshot`, `mac_click`, `mac_type`, `mac_key`, `mac_scroll` and `mac_drag`, offered to the person's own bots
while the window is on this Mac's server. The first time in a turn it asks on a card in its chat: this once, always for
this bot, or not. Settings › This Mac turns asking off, shows the macOS permissions and lists the bots that no longer
ask, each with a way to have it ask again. These choices are kept on this Mac only.
The app takes each step itself, so the screen is used only while the app runs, and it needs the Screen Recording and
Accessibility permissions. The screen is used only in a turn the person's own message started, in the app or from
their own paired Telegram, Slack or Discord account: a routine's, a task's, another bot's or a published page's turn,
and work between turns, are refused, and a guest on a chat app gets none of the server's tools. A bot set to ask before its
steps asks before each one except looking. While a bot uses the screen, the strip at the top of the screen says so and
the menu bar can stop it, also part way through a step. A chat of someone the bot is shared with never gets these
tools. A bot chooses for each step where to work: its browser, its own computer or this screen; its own computer
starts only when a step needs it, so a bot that works on this screen alone leaves it asleep.

## The desktop app and its local server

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

## The agent CLIs

The server reads what the agent CLIs print, so it runs the versions it was tested with: Claude Code, Codex, codezal
and Antigravity are pinned with their digests in `crates/runtimes/runtimes.lock.json`. Unless it is given a CLI with
`--claude-bin`, `--codex-bin` and `--codezal-bin` (or `OPENRUSTBOT_CLAUDE_BIN`, `OPENRUSTBOT_CODEX_BIN` and
`OPENRUSTBOT_CODEZAL_BIN`), or Antigravity with `--agent-bin antigravity=<path>`, it downloads each into
`<data>/runtimes/` in the background when it starts, checks the digest before unpacking anything, and keeps Claude
Code from updating itself. A turn that comes before the download is done says so. Pinned builds exist for macOS and
for Linux with the GNU C library (2.39 or newer for codezal), on arm64 and x64; elsewhere, Windows included, give the
CLIs. Backups leave
`runtimes/` out; it is downloaded again on the next start. A CLI given by path whose version is known to break with
this server is warned about in the log.

The desktop app's own server first looks for the person's own `claude` and `codex` on their shell's search path, when
its data folder has no install of the pinned one yet: one that starts, names its version with `--version`, is not
known to break and is not older than the pinned version is run as it is, so a computer that has Claude Code or Codex
needs no download before its bots answer, and they sign in with the logins those CLIs already have. That install keeps
updating itself as the person set it to; a version that breaks is noticed only at the server's next start. A data
folder that has the pinned install keeps it, so an update of the app does not move it to a version not tested; a
server elsewhere (a VPS, Docker) downloads the pinned CLIs as before.

The other coding agents (OpenCode, Gemini CLI, Kimi Code, Cursor and GitHub Copilot, as `opencode`, `gemini`, `kimi`,
`cursor` and `copilot`) are not pinned: the server takes each from `--agent-bin <agent>=<path>` (repeatable, or
`OPENRUSTBOT_AGENT_BINS` separated by commas) or looks it up on the PATH, and reports one it finds in neither as not
installed.

The agents run each CLI through `<data>/runtimes/<name>/current-<platform>`, a link to one install beside it. A new
version is linked only after it starts and names its version with `--version`; turns wait for that, and the chats at
work go on with the program they started. When the new version cannot be downloaded or does not start, the install
before it is run until the next start tries again. The one install it replaced is kept, older ones are removed. A
version found broken after a release goes in `crates/runtimes/blocked.json` on `main`: servers read that list at start
and every six hours (keeping the last one read in `<data>/runtimes/blocked.json`) and move off a version it names to
the newest earlier install that is not named. The list only names versions; it cannot make a server download anything.

## Languages

The server's error texts come in English or Turkish, as the request's `Accept-Language` asks; English when it asks
for neither. Agents get English.

## Bots on models with an API key (codezal)

A bot on the `codezal` engine runs `codezal acp` (the pinned one, or `--codezal-bin`), one process per chat, with a
home of its own in the chat's private folder so the person's own codezal settings and instructions stay out. Its
model names the provider: `openrouter/moonshotai/kimi-k2`, `anthropic/claude-haiku-4-5`, or `custom/llama3.2` for an
OpenAI-compatible endpoint of your own (Ollama, a gateway). Give the key once per provider:

```sh
curl -X PUT -H "Authorization: Bearer $KEY" -H 'Content-Type: application/json' \
  http://127.0.0.1:7420/api/providers/openrouter -d '{"key":"sk-or-…"}'
```

Keys are stored sealed with the server's secret key (`<data>/secret-key`, or `OPENRUSTBOT_SECRET_KEY` with 32 random
bytes in base64) and are never sent back. They reach codezal over its standard input, not its command line or
environment. A bot with full access runs as the same user as the server and can read them anyway; give a shared bot
a key you can revoke.

## Bots working together

A bot can list its person's other bots and write to them: `bot_ask` waits for the answer (up to ten minutes),
`bot_send` gives work and the answer comes back to the asking chat later as a new message. Each pair has its own chat
("From <bot>"), so the person sees what was asked and answered. Bots writing to bots stop after three steps from the
person's message, and one turn writes to other bots at most ten times. A bot marked `manager` (`PATCH /api/bots/<id>`
with `{"manager": true}`) may also read the person's chats with the other bots.

## Chat apps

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

## Files

A file goes up on its own and then with a message (up to ten, 25 MB each):

```sh
curl -X POST -H "Authorization: Bearer $KEY" -H 'Content-Type: application/pdf' --data-binary @plan.pdf \
  'http://127.0.0.1:7420/api/files?name=plan.pdf'
curl -X POST -H "Authorization: Bearer $KEY" -H 'Content-Type: application/json' \
  http://127.0.0.1:7420/api/chats/<chat>/messages -d '{"clientNonce":"1","text":"Read this","files":["<id>"]}'
```

The bytes are kept once under `<data>/files/`, named by their SHA-256. The agent gets a copy in its bot's folder,
under `attachments/<person>/`, and the path in its prompt. Only the sender downloads a file (`GET /api/files/<id>`).
Everyone who uses a shared bot shares its folder, so a bot shared with others can read what each of them sent it.

## Cards

A bot asks the person through a card instead of a question in its reply: `ask_user` (one to three questions,
answered by choosing an option or in words; a secret one is asked alone, masked and never saved), `ask_form` (text, longer text,
a choice of options, a date) and `show_status` (what it is doing, changed in place). The bot's tool call waits for
the answer and gets it as its result; after two minutes it returns "still waiting" and `wait_for_card` goes on.
The card closes when the person answers or skips it, when the turn ends, or after an hour.

The apps answer with `POST /api/cards/<id>/answer` (`{"values":[{"id":"q1","values":["2"]}]}`, option ids or the
text written) or `POST /api/cards/<id>/skip`. The server checks the answer against the card it saved, so only what
the card offered is taken. Words written in the chat while a card waits answer it and start no turn of their own;
a message with files goes as a message, and while a secret waits a message is refused. Only someone reading the chat can answer, so a bot that another bot or a
routine started cannot ask.

## Skills

A skill is an Agent Skills folder: a `SKILL.md` saying when to use it and what to do. The server writes it into the
bot's folder, under `.claude/skills/` for Claude Code and `.agents/skills/` for codezal, and the CLI reads it on its next
start. Other files in a skill's folder (a script, say) are left as they are.

```sh
curl -X PUT -H "Authorization: Bearer $KEY" -H 'Content-Type: application/json' \
  http://127.0.0.1:7420/api/bots/<bot>/skills/weekly-report \
  -d '{"description":"Writes the weekly report on Fridays.","body":"1. Collect the week'"'"'s notes.\n2. Write a short report."}'
```

`GET /api/bots/<bot>/skills` lists them, `DELETE` on the same path removes one. Those who may only talk with a shared
bot see its skills but do not change them.

## Routines

A routine is a prompt a bot runs on a schedule, in a chat of its own: hourly, daily, Monday to Friday, weekly, every
two to four weeks from a chosen week, monthly, every few minutes (five at least), a five-field cron expression or once
at a set time, read in the routine's time zone; or only when it is started. Besides its clock, a routine can be
started by a call to its own address, a new mail in the owner's Gmail, a row added to or changed in a table, a Slack
message, a Google Calendar event or WhatsApp messages. It can be split into steps whose conditions send the run on or
back, and check a page, a file or a mail with no AI before a run at its time.

```sh
curl -X POST -H "Authorization: Bearer $KEY" -H 'Content-Type: application/json' \
  http://127.0.0.1:7420/api/bots/<bot>/routines \
  -d '{"name":"Morning","prompt":"Summarise the day ahead.","schedule":{"type":"weekdays","time":"08:30"},"timezone":"Europe/Istanbul"}'
```

`POST /api/routines/<id>/run` runs it now, `GET /api/routines/<id>/runs` shows its history. A run that is due while
the previous one still goes is skipped, and so is one the server missed by more than 15 minutes. A bot can also set
up its own routines from a chat (`routine_create`).

## People and phones

On its own the server has one person, its owner, who uses the access key. A phone pairs with a QR code the desktop
shows (`POST /api/pair`): the code holds the server's address and a one-time code that lives two minutes, and the
phone trades it for a session of its own. Start the server with `--public-url` (or `--allow-host`) so the code
carries an address the phone can reach.

The iPhone app is in `apps/ios`: run `xcodegen` there and open `OrbPhone.xcodeproj`. It scans the QR code, or takes
the same `openrustbot://pair?...` link opened or pasted, and keeps its session in the Keychain. Typing the address and the access key is the fallback.

To let other people in, link the server to an OpenRustBot account on openrustbot.com. On the machine it runs on (in a
container, `docker exec -it <container> openrustbot-server login`):

```sh
openrustbot-server login
```

It asks for the owner's email and the code openrustbot.com sends to it, signs in once to make an install code for the
server, links the server with it and signs out again. A desktop app signed in to openrustbot.com does the same for a
server it has open by its address (Link to account on Settings › Bağlantı), and for its own server without being
asked. An install code from the site's "Add a server" page works too: `openrustbot-server link` redeems it, read from
`OPENRUSTBOT_LINK_TOKEN` so it stays out of the command line.

The server gives itself an id, makes an Ed25519 key and signs the code with it; openrustbot.com keeps the key and gives
the server a token for its own calls. The id outlives an unlink, so a server linked again by the same owner comes
back as the same server. People then come with short tickets openrustbot.com signs for this server (checked against
`https://api.openrustbot.com/.well-known/jwks.json`, for the key the server holds now), and the person a ticket names is
made on first sight. The owner and the admins invite people by address and change or end their access through the
server (`/api/account/invites`, `/api/account/members/{person}`), which passes it on to openrustbot.com; only the owner
brings in an admin. openrustbot.com tells a server of access changes only by raising an access counter, which the server
reads once a minute: every session made from a ticket signed before the counter rose ends, and a session from a
ticket lasts at most ten minutes, so a signed-out device loses the server within that. The apps reach a linked
server at its own address or, when it has none, through the openrustbot.com relay: the server keeps a connection to
the relay, and a device the account lets in meets it there and opens a WebRTC connection that carries its requests to
the server. Neither end trusts the relay; each checks the other by the fingerprints of the connection they actually
have.

The server's own account service (below) still works the same way, with the token from its server list:
`openrustbot-server link --account https://account.example.com --token "$LINK_TOKEN"`. The owner then invites people
by email there. Each person signs in with their account, has their own bots, chats, notes and routines, and sees
nobody else's. Removing someone there, or signing out one of their devices, signs them out of the server within a
minute.

A bot's owner can share it with some people or with everyone (`PUT /api/bots/<bot>/shares`), to talk with or also
to edit. Each person talks with a shared bot in chats of their own, and what the bot remembers about them stays
theirs. A shared bot runs on its owner's API key and, for Claude, the server's Claude login, so whoever shares a bot
shares that subscription too; an API key is the safer choice for a shared bot. A full-access bot can read the
server's files whoever talks to it, so share one only with people you trust with the server.

## The account service

`apps/account` is an OpenRustBot account service to run yourself: people sign in with a code sent to their email,
link their servers, invite others by address and get short tickets a server checks on its own, against the keys
the service publishes at `/.well-known/jwks.json`.

```sh
cargo run -p openrustbot-account -- --data-dir ./account-data --issuer https://account.example.com \
  --smtp-url 'smtps://user:password@smtp.example.com:465' --mail-from 'OpenRustBot <hello@example.com>'
```

`--mail-to-log` writes the emails to the log instead, for trying the service out; the sign-in codes are then in the
log. A plain `smtp://` URL to another machine is sent with STARTTLS.

## Backups

The server binary writes the whole data folder (the access key and CLI logins included) to one archive sealed with a
password of at least 12 characters. It can run while the server runs.

```sh
OPENRUSTBOT_BACKUP_PASSWORD=… openrustbot-server backup --data-dir data --out ~/backups/openrustbot.orb
OPENRUSTBOT_BACKUP_PASSWORD=… openrustbot-server verify ~/backups/openrustbot.orb
OPENRUSTBOT_BACKUP_PASSWORD=… openrustbot-server restore ~/backups/openrustbot.orb --data-dir new-data
```

The archive must be written outside the data folder; keep it somewhere else too. When the secret key is given with
`OPENRUSTBOT_SECRET_KEY` it is not in the archive: keep it as well, or set the provider keys again after a restore. `restore` needs a missing or
empty data folder and refuses a backup from a newer server. In Docker, write the backup to `/tmp` in the container,
copy it out with `docker cp`, and restore it into a new volume with a one-off container.

## Moving from the earlier Leaf Bot app

OpenRustBot replaces the earlier Leaf Bot app (its Node server and Electron apps) and does not update it in place. What
changes for someone coming from it:

- The apps: a desktop app for macOS, Windows and Linux, and an iPhone app. There is no Android app, no Chrome
  extension, and no web app; www.openrustbot.com/bots and the earlier phone app cannot open this server. The iPhone app
  is a new app, not an update of the earlier one, so it is installed and paired again.
- A server of your own: `docker/install.sh` installs into `/opt/openrustbot`, on loopback port 7420, and its `openrustbot`
  command takes the place of the earlier one at `/usr/local/bin/leafbot`. It does not read the earlier installation
  in `/opt/leafbot` or its data, and when the earlier Caddy still holds ports 80 and 443 it installs without one. Bring
  the data over with a backup (below) and stop the earlier installation before installing this one.

### Bringing the data over

Make a backup in the earlier app's Settings › Import and backup. The earlier app must be 0.17 or later (its database
at version 161); an older one is refused, and updating it and backing up again fixes that. Then, in the desktop app,
Settings › İçe aktar takes the file and its password while the server runs. On the server's computer the same is:

```sh
OPENRUSTBOT_IMPORT_PASSWORD=… openrustbot-server import-leafbot ~/Downloads/leafbot.ybk --data-dir data
```

with the server stopped.

It brings everyone's bots (with their faces, colours and descriptions), groups, conversations with their own bots and
the messages in them, the bots' folders, what the bots remember, the skills turned on for them, their routines, the
task board, saved apps, the bots' tables, and dashboards (as apps). Rooms become group chats. Each person's records
stay theirs; a conversation someone had with another person's bot, and a routine someone set on another person's bot,
stay behind. Routines come in turned off, and what one did beyond its instruction and schedule is listed. The other
people come in without a way to sign in: the importer prints each one's id, and an invite from the linked account that
names the id gives that person their records. Running it again adds only what is new.

These stay behind and are set up again here; the report counts each one the backup holds: AI accounts and sign-ins,
keys for web services, connected apps, chat app links (Telegram, WhatsApp, Slack, Discord, Teams), the vault (sign-ins,
cards, contact details, password managers), meeting minutes, follow-ups, the bots' own mail addresses, paired phones,
usage history, and pictures uploaded as a bot's face.

## Trademarks

Rust and the Rust logo are trademarks of the Rust Foundation. This project is not affiliated with or endorsed by the
Rust Foundation. Grok is a trademark of xAI; OpenRustBot is an independent project, not affiliated with xAI.

## License

OpenRustBot is licensed under the MIT License: anyone may use, change and pass it on, commercially too, and no
account anywhere is needed to run it. The full text is in [LICENSE](LICENSE). The license covers the code, not the
OpenRustBot name and logo, so a modified version that is passed on needs a name of its own ([NOTICE](NOTICE)). Code copied from other projects keeps its own license; see
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
