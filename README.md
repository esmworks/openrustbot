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
CLI (Claude Code, Codex, codezal with a model provider's key, Antigravity, OpenCode or another coding agent), keeps
its own folder, notes, skills and routines, and can browse the web and use a desktop computer of its own. People reach
their bots from the desktop app (macOS, Windows and Linux), the iPhone app, and Telegram, Slack, Discord and Microsoft
Teams.

They run on the Claude, ChatGPT, Copilot or Gemini plan you already have, ask before they do anything that matters,
and keep their data in a folder of yours.

## Download

| Where | Get it |
| --- | --- |
| **macOS** (Apple silicon) | [OpenRustBot.dmg](https://github.com/esmworks/openrustbot/releases/latest), about 80 MB, signed and notarized |
| **Windows** (x64) | [OpenRustBot-windows.zip](https://github.com/esmworks/openrustbot/releases/latest), about 65 MB |
| **Linux** (x64) | [OpenRustBot-linux.tar.gz](https://github.com/esmworks/openrustbot/releases/latest), about 75 MB |
| **A server** (Ubuntu or Debian) | `curl -fsSL https://openrustbot.com/install.sh \| sudo bash` ([details](#on-a-server-of-your-own)) |
| **iPhone** | Pairs with your server from its Connection page ([People and phones](docs/people.md#people-and-phones)) |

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

And more, each described in [the documentation](#documentation):

- **[Routines](docs/working-with-bots.md#routines)**: a bot works on a schedule, on each new email or on each new row, and tells you what it did.
- **[Its own computer](docs/computers.md)**: a bot can browse and use a Linux desktop of its own, in a sandbox.
- **[Bots working together](docs/working-with-bots.md#bots-working-together)**: group chats where bots hear each other and pass work on.
- **[Chat apps](docs/chat-apps.md)**: reach your bots from Telegram, Slack, Discord and Microsoft Teams.
- **[Files](docs/working-with-bots.md#files), [cards](docs/working-with-bots.md#cards) and [skills](docs/working-with-bots.md#skills)**: bots read and write files, show cards you answer, and learn kinds of work.
- **[People and phones](docs/people.md#people-and-phones)**: invite others to your server and pair the iPhone app.
- **[Backups](docs/backups.md)**: the whole data folder in one password-sealed archive, made while the server runs.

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

It installs the server as systemd services, with Caddy and a Let's Encrypt certificate in front of it unless another
program holds ports 80 and 443, and on a machine with 8 GB of memory or more the bots' computers too. Afterwards
`sudo openrustbot status`, `logs`, `update` and `access-key` manage it. What it installs, where it keeps the data and
every command are in [Installing the server](docs/install.md).

## Running the server in Docker

```sh
docker compose -f docker/compose.yaml up -d
docker compose -f docker/compose.yaml exec openrustbot openrustbot-server access-key
```

The second line prints the key the desktop app asks for. Signing the agents in, Dokploy and what the image changes
are in [Installing the server](docs/install.md#running-the-server-in-docker).

## Documentation

| | |
| --- | --- |
| [Installing the server](docs/install.md) | The install script, the `openrustbot` command, Docker and Dokploy |
| [The desktop app](docs/desktop-app.md) | The app's own server, other servers, and what is in the window |
| [The agents](docs/agents.md) | Claude Code, Codex, codezal and the other CLIs, how they are pinned and updated |
| [Working with bots](docs/working-with-bots.md) | Bots working together, files, cards, skills and routines |
| [The bots' computers](docs/computers.md) | A Linux desktop per bot, its browser, and using the screen of your Mac |
| [What a bot can reach](docs/sandbox.md) | Its folders or the whole computer, and the sandboxes that keep the server's data closed |
| [Chat apps](docs/chat-apps.md) | Telegram, Slack, Discord, Microsoft Teams and WhatsApp |
| [Outlook](docs/outlook.md) | Connecting a Microsoft account's mail and calendar |
| [From a script](docs/scripts.md) | Asking a bot, giving it a task or making a team from a script or a CI job |
| [In other programs](docs/other-programs.md) | Your bots, tasks and routines as tools for Claude Desktop, Codex and other agents |
| [Team files](docs/team-files.md) | Making a team of bots from a file, and what the file holds |
| [GitHub](docs/github.md) | Connecting with a code or a token, from the apps or a terminal |
| [People, phones and accounts](docs/people.md) | Pairing a phone, inviting people, sharing bots, the account service |
| [Backups](docs/backups.md) | One password-sealed archive of the data folder |

## Moving from the earlier Leaf Bot app

OpenRustBot replaces the earlier Leaf Bot app and does not update it in place. What changes, and how to bring the
data over from a backup, is in [Moving from the earlier Leaf Bot app](docs/leaf-bot.md).

Bots can also be brought over from an OpenBot export, with a preview first: [Bringing bots over](docs/import-bots.md).

## Trademarks

Rust and the Rust logo are trademarks of the Rust Foundation. This project is not affiliated with or endorsed by the
Rust Foundation. Grok is a trademark of xAI; OpenRustBot is an independent project, not affiliated with xAI.

## License

OpenRustBot is licensed under the MIT License: anyone may use, change and pass it on, commercially too, and no
account anywhere is needed to run it. The full text is in [LICENSE](LICENSE). The license covers the code, not the
OpenRustBot name and logo, so a modified version that is passed on needs a name of its own ([NOTICE](NOTICE)). Code copied from other projects keeps its own license; see
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
