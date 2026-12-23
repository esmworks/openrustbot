# The bots' computers

Every bot has a computer of its own: a Linux desktop with Google Chrome. The owner watches it, and can take it over,
in the app.

## How they run

- On a Dokploy server they run in the `computer` service: one bubblewrap sandbox per bot in a single container, with
  no privilege and no Docker socket.
- A server set up with `docker/install.sh` runs the same service from the published image.
- Each sandbox has its own files, processes and network: a bot cannot see another's files or reach another's browser.
- The server gives the service the same commands it would give Docker, through `orb-docker` and a socket in the
  `computer-socket` volume. The bots' files are in the `computer-data` volume.

Where the service cannot start sandboxes, it says why in its log, and bots browse with the server's Chromium.

## How many run at once

| Server | At once |
| --- | --- |
| A Dokploy server | At most `ORB_COMPUTER_MAX` (4), in `ORB_COMPUTER_MEMORY` (10g) together |
| A server set up with `docker/install.sh` | Worked out from the machine at every install and update: `ORB_COMPUTER_MEMORY` is half of the memory left after a gigabyte (2 GB at least), and `ORB_COMPUTER_MAX` one desktop for each gigabyte of it, 16 at most. `OPENRUSTBOT_SIZING=manual` in `/opt/openrustbot/.env` keeps numbers set there by hand. |
| The desktop app's own server | As many as fit beside 8 GB kept for the person's own work, at most six: 2 GB each under kulube, 4 GB under Docker. Its computers (kulube's virtual machines or Docker's containers) share the person's machine. |

`OPENRUSTBOT_COMPUTER_MAX` sets the number on any server.

A computer left unused sleeps after 30 minutes. When one more computer is needed than may run, the one left alone
longest is put to sleep to make room; it keeps its files and sign-ins and wakes in seconds when its bot needs it.

A computer is never put to sleep for another while a bot is working on it, a step waits for it, a person controls or
watches it, or a background command holds it. When all of them are in use, the new one says so and starts once one is
free.

## AppArmor on Ubuntu 23.10 and later

The service's container must be able to open user namespaces. Ubuntu 23.10 and later refuse that to containers unless
an AppArmor profile allows it, so OpenRustBot brings one: `openrustbot-userns`.

- `docker/install.sh` loads it.
- On a Dokploy server, the one-shot `computer-apparmor` service loads it before the computer service starts, at each
  deploy: it writes the profile to the host's `/etc/apparmor.d`, loads it, and exits. It runs privileged and shares
  the host's processes, which it needs to reach the host's AppArmor, and it runs only the script built into the image,
  `docker/apparmor/load-on-host.sh`.

If a deploy stops with `service "computer-apparmor" didn't complete successfully`, its log says why. Then:

- **A host whose AppArmor is older than the profile** (AppArmor 4, Ubuntu 24.04 and later) and that does not restrict
  user namespaces, such as Debian 12: set `OPENRUSTBOT_APPARMOR=unconfined` in the Environment tab, and the service
  then loads nothing.
- **A host that still shows this error** for the computer service runs an older compose file:

  `apparmor failed to apply profile: write ... attr/apparmor/exec: no such file or directory`

  Load the profile by hand once:

```bash
sudo install -m 0644 docker/apparmor/openrustbot-userns /etc/apparmor.d/openrustbot-userns
sudo apparmor_parser -r /etc/apparmor.d/openrustbot-userns
```

## Browsing on the desktop app's own server

There a bot browses in a headless Chrome on the Mac, so opening a page does not wake its computer.

- **The browser:** Google's Chrome for Testing headless shell, pinned by version and digest. It is downloaded into the
  data folder the first time a bot needs a browser (about 100 MB to download and 210 MB on disk, once for all bots),
  unless the Mac already has a headless Chromium. Until it is there, a bot browses in its computer's Chrome.
- **When a site turns it away** (a refusal, or a bot check that does not pass): the page is opened again in the Chrome
  on the bot's computer in the same step, and the bot browses there while it keeps at it and for 30 minutes after. A
  step that clicked or typed is not taken again there; the bot is told to read the page, which moves it.
- **Sign-ins** go along as cookies, through the bot's browser profile. What a site keeps only in the page's own
  storage stays with the browser it was made in.

The bot's panel opens the headless browser beside its computer.

## Watching and taking over the browser

Opening the bot's headless browser in the app shows the page live while the bot works in it, with what the bot is
doing, its tabs, and a box to write to the bot. The pictures come over a DevTools connection of the server's own to
the tab the bot drives, so watching never makes the bot wait.

"Take over" holds the browser as a step of the bot's would: the bot's step under way ends first and its next ones
wait. The person's mouse and keys, the address field, back, forward, reload and the tabs then work until they give it
back. A message sent from the box gives it back first.

The app asks for this with `?watch=1` on the browser's screen; a server without it gives the browser to the person at
once, as before.

The iPhone app shows the headless browser too, while one of your own bots browses: a small picture of the page over the
message field, and the page filling the screen when pressed. There it is only looked at, with `?watch=1&glance=1`: that
starts no browser, keeps none open and takes no input.

## Using the screen of your Mac

Beside its own computer, a bot can use the screen of the Mac the desktop app runs on, with the tools
`mac_screenshot`, `mac_click`, `mac_type`, `mac_key`, `mac_scroll` and `mac_drag`. They are offered to the person's
own bots while the window is on this Mac's server, or on a server elsewhere they are switched on for.

**It asks first.** The first time in a turn, the bot asks on a card in its chat: this once, always for this bot, or
not. Settings › This Mac turns asking off, shows the macOS permissions and lists the bots that no longer ask, each with
a way to have it ask again. These choices are kept on this Mac only. A bot set to ask before its steps asks before
each one except looking.

**On a server elsewhere the Mac itself asks.** Whoever runs that server could answer a card in the chat for the person,
so there:

- it is off until switched on for that server, in Settings › This Mac with the window on it;
- the app asks in a box of its own, on the Mac, and sends the server nothing before the yes; with nobody there to
  answer within two minutes, the bot goes on without the screen;
- there is no "always": the yes ends with the bot's turn, when the bot is stopped, when the window leaves the server, and
  after half an hour at the longest;
- the step that waited for the yes is taken only if it was a look, as the screen may have changed meanwhile.

With the app open on several of your Macs, the one that linked last is used. When that changes in the middle of a bot's
work, the bot has to look at the screen again before it clicks or types.

While a yes holds, whoever runs the server could still act through the bot. Switch it on only for a server you trust.

**Only while the app runs.** The app takes each step itself, so the screen is used only while the app runs, and it
needs the Screen Recording and Accessibility permissions.

**Only for the person's own messages.** The screen is used only in a turn the person's own message started, in the app
or from their own paired Telegram, Slack or Discord account. These are refused:

- a routine's, a task's, another bot's or a published page's turn;
- work between turns;
- a shared bot's chat that others write in too, as their words could steer it.

A guest on a chat app gets none of the server's tools, and a chat of someone the bot is shared with never gets these
tools.

**You can see it and stop it.** While a bot uses the screen, the strip at the top of the screen says so, and the menu
bar can stop it, also part way through a step.

**It works where the step needs it.** A bot chooses for each step where to work: its browser, its own computer or this
screen. Its own computer starts only when a step needs it, so a bot that works on this screen alone leaves it asleep.
