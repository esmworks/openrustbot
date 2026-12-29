# Installing the server

There are two ways to run the server on a machine of its own: the install script, which sets it up as systemd
services on Ubuntu or Debian, and Docker, on any system. On your own computer, the
[desktop app](desktop-app.md) runs the server itself. The script does not use Docker; for Docker, see
[Running the server in Docker](#running-the-server-in-docker).

## On a server of your own

On Ubuntu (22.04 or later) or Debian (12 or later), with at least 1 GB of memory:

```sh
curl -fsSL https://openrustbot.com/install.sh | sudo bash
```

### What the script installs

`docker/install.sh` installs the server without Docker, as systemd services. It:

- downloads the server and the bots' computer service for the machine's processor from the latest release
  (`--version <tag>` for another one), and checks them against the release's checksums;
- puts Caddy in front of the server on ports 80 and 443 with a Let's Encrypt certificate, at an sslip.io name made
  from the machine's public address (`203.0.113.7` → `203-0-113-7.sslip.io`) or at `--domain bot.example.com`. The
  server itself listens on the machine's loopback only. When another program already holds ports 80 and 443, it
  installs without Caddy and says so (`--no-web` makes that choice by hand);
- installs what the bots use: git, ripgrep, poppler, fonts, bubblewrap and Google Chrome.

### Where things are

| What | Where |
| --- | --- |
| The server's data | `/var/lib/openrustbot/data` |
| The home its agents see, with their logins | `/var/lib/openrustbot/home` |
| The programs | `/opt/openrustbot/releases`, with `current` pointing at the one in use |
| The settings | `/opt/openrustbot/.env` |

The server runs as the `openrustbot` user. The agents' home is kept apart from the data so that Claude Code's and
Codex's own sandboxes keep a bot's commands away from the data, as Chrome's sandbox keeps the pages it opens; in a
container none of them can run.

On Ubuntu 23.10 and later, which let a program make user namespaces only under an AppArmor profile that allows it, the
services run under `openrustbot-userns`, a profile that confines nothing and allows that.

### Updates

Running the command again, or `openrustbot update`, installs the newest release and keeps the settings and the data. A
new release that does not answer is taken back and the previous one started again.

With `--auto-update` (on an install or an update; `--no-auto-update` turns it off) a timer looks for a newer release
every hour and installs it by itself. It runs the script attached to that release, checked against the release's
checksums, not the one on the site. Before the server stops it waits for the turns running, and a person's turn is
cut between two steps and goes on after the start. A release that does not answer is taken back and not tried again
by the timer; `--version` still installs it by hand. An installation pinned to a version with `--version` stays on it,
and `openrustbot update --version latest` lets the timer go on again.
The timer installs a found release the way `openrustbot update` does, with the settings the last install kept, and
waits for an install or update already running. `openrustbot status` says whether updates by themselves are on.

### The bots' computers

On a machine with 8 GB of memory or more the script also runs [the bots' computers](computers.md):

- the computer service runs as a user of its own, and each desktop in a bubblewrap sandbox of its own over the
  desktop's file system, which it downloads from `ghcr.io/esmworks/openrustbot-computer-root` into
  `/var/lib/openrustbot-computer/root`;
- it checks that the kernel lets the sandboxes open user namespaces and has `/dev/net/tun`, and that the system has
  pasta (the `passt` package: Ubuntu 24.04 and Debian 12 and later);
- it gives the computers half of the memory left after a gigabyte, a gigabyte for each desktop.

`--computer` and `--no-computer` choose by hand, and the choice is kept for updates. Where something is missing it
installs the server without them, says what to change, and bots browse with the server's own Chrome.

### Joining an openrustbot.com account while installing

The "Add a server" page of an openrustbot.com account gives the same command with an install code in a line before the
script, and the server joins that account at the end of the install:

```sh
{ echo OPENRUSTBOT_INSTALL_CODE=ABCDE-FGHJK-LMNPQ-RSTUV; curl -fsSL https://openrustbot.com/install.sh; } | sudo bash -s
```

The code is not an argument or a sudo variable, because sudo's log and `ps` show both. It lasts 15 minutes; one that
no longer works leaves the server installed and unlinked.

### The `openrustbot` command

Afterwards the `openrustbot` command manages the installation:

```sh
sudo openrustbot status        # the services, the version and whether the server answers
sudo openrustbot logs          # logs (server, computer, caddy; all by default)
sudo openrustbot update        # the newest script and server; settings and data stay
sudo openrustbot restart       # restarts the server
sudo openrustbot access-key    # the key the desktop app asks for
sudo openrustbot access-key --rotate   # a new one in its place; the old one stops working at once
sudo openrustbot second-factor-off     # stops asking for an authenticator app's code, when the phone is lost
sudo openrustbot login         # link to your openrustbot.com account with your email and the code sent to it
sudo openrustbot link          # link to an openrustbot.com account with an install code
sudo openrustbot claude-login  # Claude Code's login; type /login in it
sudo openrustbot uninstall     # removes the programs and services; the data stays (--purge deletes it too)
```

## Running the server in Docker

```sh
docker compose -f docker/compose.yaml up -d
docker compose -f docker/compose.yaml exec openrustbot openrustbot-server access-key
```

`openrustbot-server access-key --rotate` and `openrustbot-server second-factor --off` in the container do what the two
commands above do ([Signing in as the owner](people.md#signing-in-as-the-owner)).

- The data folder is the `openrustbot-data` volume.
- Set `OPENRUSTBOT_ALLOW_HOSTS` to the names clients use to reach the host (for example its address on the local
  network).
- The agent CLIs are not in the image: the server downloads them on its first start (see [The agents](agents.md)), so
  that start needs the internet.

What a bot may reach in the image, and why the image turns the agents' own sandboxes off, is in
[What a bot can reach](sandbox.md).

### Signing the agents in

The CLIs then need a login to a subscription, kept in the volume:

| CLI | Signs in to |
| --- | --- |
| Claude Code | Claude |
| Codex | ChatGPT |
| Antigravity | Google |
| OpenCode | OpenCode |

The owner or an admin signs each in from the desktop app (Settings › Subscriptions). The sign-in runs on the server,
and the app shows the page to open, on any device, with the device code to enter there (ChatGPT, OpenCode) or a field for the
code the page gives back (Claude, Google).

More accounts of each are added on its own page there (**Manage**): a Claude account with the token `claude setup-token`
prints, the others with a sign-in of their own. A bot's page then picks the account it runs on and the ones it moves to
when that one is at its limit ([More accounts of one subscription](agents.md#more-accounts-of-one-subscription)).

Claude Code can still be signed in by hand in the container once the server's log says `installed cli=claude`; type
`/login` in it:

```sh
docker compose -f docker/compose.yaml exec -it -e DISABLE_AUTOUPDATER=1 -e CLAUDE_CODE_SUBPROCESS_ENV_SCRUB=0 \
  openrustbot sh -c 'exec "$(ls -d /data/runtimes/claude/*/package/claude | tail -n 1)"'
```

### On a Dokploy server

1. Add a Compose service from this repository and set its Compose Path to `./docker/compose.dokploy.yaml`. That file
   binds no host port: the proxy brings the domain to the server, and the server's plain HTTP stays off the internet.
2. In Environment, set `OPENRUSTBOT_PUBLIC_URL=https://bots.example.com`, the address people will use. The server
   takes requests for that name only.
3. In Domains, add that name for the service `openrustbot`, port `7420`, with HTTPS, and point its DNS record at the
   server.
4. Deploy. The image is built on the server, so the first deploy takes a while; then the server downloads the agent
   CLIs, which needs the internet.
5. Optionally, put the server on your openrustbot.com account: in the service's container terminal,
   `openrustbot-server login` asks for your email and the code sent to it. The account's server list then shows it,
   and the desktop app opens it from there. Alternatively, `cat /data/access-key` gives the key to add it in the
   desktop app by its address (Settings › Bağlantı); signed in to openrustbot.com there, the app's Link to account
   button puts it on the account too.
6. Sign the CLIs in from the app's Settings › Subscriptions.

Everything the server keeps is in the `openrustbot-data` volume; back it up with Dokploy's volume backups or with
`openrustbot-server backup` ([Backups](backups.md)).
