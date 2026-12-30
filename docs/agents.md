# The agents

A bot works through an agent CLI. The server downloads the main ones itself, in versions it was tested with, and
takes the others from where they are installed.

## The agent CLIs

### Pinned agents

The server reads what the agent CLIs print, so it runs the versions it was tested with: Claude Code, Codex, codezal,
Antigravity and OpenCode are pinned with their digests in `crates/runtimes/runtimes.lock.json`.

When it starts, the server downloads each into `<data>/runtimes/` in the background, checks the digest before
unpacking anything, and keeps Claude Code and OpenCode from updating themselves. A turn that comes before its own
agent's download is done waits for it, up to ten minutes; the other agents' downloads do not hold it up. OpenCode comes
last: about 130 MB to download, 270 MB on the disk.
It skips the download for a CLI it is given:

| CLI | Flag | Environment variable |
| --- | --- | --- |
| Claude Code | `--claude-bin` | `OPENRUSTBOT_CLAUDE_BIN` |
| Codex | `--codex-bin` | `OPENRUSTBOT_CODEX_BIN` |
| codezal | `--codezal-bin` | `OPENRUSTBOT_CODEZAL_BIN` |
| Antigravity | `--agent-bin antigravity=<path>` | `OPENRUSTBOT_AGENT_BINS` (`antigravity=<path>`) |
| OpenCode | `--agent-bin opencode=<path>` | `OPENRUSTBOT_AGENT_BINS` (`opencode=<path>`) |

- Pinned builds exist for macOS and for Linux with the GNU C library (2.39 or newer for codezal), on arm64 and x64.
  Elsewhere, Windows included, give the CLIs.
- Backups leave `runtimes/` out; it is downloaded again on the next start.
- A CLI given by path whose version is known to break with this server is warned about in the log.

### The person's own Claude Code and Codex

The desktop app's own server first looks for the person's own `claude` and `codex` on their shell's search path, when
its data folder has no install of the pinned one yet. One that starts, names its version with `--version`, is not
known to break and is not older than the pinned version is run as it is. So a computer that has Claude Code or Codex
needs no download before its bots answer, and they sign in with the logins those CLIs already have.

- That install keeps updating itself as the person set it to; a version that breaks is noticed only at the server's
  next start.
- A data folder that has the pinned install keeps it, so an update of the app does not move it to a version not
  tested.
- A server elsewhere (a VPS, Docker) downloads the pinned CLIs as before.

### More accounts of one subscription

The server's own sign-in is one account of each service. The owner and the admins add others in Settings ›
Subscriptions, on the service's page: a Claude account by its token, a ChatGPT, Google or OpenCode one by a sign-in kept
in a folder of its own, `<data>/accounts/<id>`. A bot's page picks the account it runs on and up to five backups. A bot
whose account hits a limit moves to the next one in the middle of its answer:

- On Claude and ChatGPT it goes on with the same session.
- Google's and OpenCode's sessions stay with their account, so there it starts a new one, told what was said in the chat
  and what it had done of the work under way.
- OpenCode Go's limit holds only for its own models; the account's free ones go on.

### Fallback models

When none of a bot's accounts can answer, its turn can go on somewhere else. **Fallback models** on the bot's page is a
list tried from the top: another model on the same account, another account, or another service, such as Antigravity and
then OpenCode. A line without an account takes the first one that is free, one with room left before one that is nearly
used up. After the list comes the server's own fallback model from Settings, as before; a bot without a list has that
alone.

- The chat says which model answered and why, and names a line that was skipped because its account was signed out or
  removed. The next message starts on the bot's own model again.
- Each line runs in a session of its own that is told the recent conversation, with its service's own login. What holds
  the bot, its approvals and its steps that need two people's yes, holds it there too, and a service that cannot ask is
  not used for a bot that has to.
- A turn that already did something is never started over on another model, and nothing is tried twice in one turn.
- When the service cannot be reached at all, the list is not used; the message is tried again later by itself.

A bot of another service cannot be given the account. A bot made on or moved to an agent starts on that agent's own
sign-in; while the server is not signed in there, on the first added account that is, which its page then shows. Removing an
account deletes its folder.

### OpenCode

A server anywhere first looks for an `opencode` on its PATH and runs it in place of the pinned one, when it starts and is
not older. OpenCode keeps its sign-ins in one database in the home folder (or an added account's) whatever install runs
it, so an earlier version is not run on what a later one wrote.

While that database holds only providers' keys, or nothing, each chat keeps its sessions in a database of its own,
`<data>/private/<chat>/opencode`, so agents open at once do not wait on one another's writes. The keys are copied there
before the chat's first answer, with the session it had. They are compared each time its agent starts, and keys that were
added, changed or removed since are so for the chat too. A chat deleted takes its database along, and a backup leaves it
out: after a restore the chat starts a new session, told the exchange so far.

Signed in to an account, OpenCode's chats share the sign-in's database. Such a sign-in is renewed with a token that is
good once, so of two copies the first to renew would sign the other out. A chat that had a database of its own when an
account was signed in starts a new session, told the exchange so far.

The owner and the admins sign it in to an OpenCode account in Settings › Subscriptions, with a code to enter on
opencode.ai. It also runs without an account, on OpenCode's free models and on the providers whose keys were given to it
with `opencode auth login` on the server.

OpenCode Go is a subscription of an OpenCode account: signed in, its models are among OpenCode's (`opencode-go/…`) and
the chat shows how much of it is used. Settings › Providers offers a key for it only to
who gave one before or whose bots run on it by key, and those bots go on as they were.

A bot that asks first can run on OpenCode 2.4.4 or later. OpenCode decides by its own settings what it asks about, so
for such a bot the server starts it with settings a bot cannot loosen:

- Every step but reading inside the bot's folders is asked about, tools of connections included.
- The settings in the working folder (`opencode.json`, `.opencode/`) and the person's own (`~/.config/opencode`) are not
  read. Models and providers added there are missing for a bot that asks first; sign-ins stay.
- It has no helpers (subagents), no automations, no tool that runs code calling other tools, and none of the tools that
  manage OpenCode itself or take the chat to another folder.
- OpenCode ends its turn at a refusal without telling the model why. The server tells it the reason and has it go on.
- Should a step run without a question all the same, as settings that come with a signed-in account might allow, the
  turn is stopped and says so.

### Other coding agents

Gemini CLI, Kimi Code, Cursor and GitHub Copilot (as `gemini`, `kimi`, `cursor` and `copilot`) are not pinned, and a
bot that asks first cannot run on them. The server takes each from `--agent-bin <agent>=<path>` (repeatable, or `OPENRUSTBOT_AGENT_BINS`
separated by commas) or looks it up on the PATH, and reports one it finds in neither as not installed.

### How a new version is taken

The agents run each CLI through `<data>/runtimes/<name>/current-<platform>`, a link to one install beside it.

- A new version is linked only after it starts and names its version with `--version`. Turns wait for that, and the
  chats at work go on with the program they started.
- When the new version cannot be downloaded or does not start, the install before it is run until the next start
  tries again.
- The one install it replaced is kept; older ones are removed.

A version found broken after a release goes in `crates/runtimes/blocked.json` on `main`. Servers read that list at
start and every six hours (keeping the last one read in `<data>/runtimes/blocked.json`) and move off a version it names
to the newest earlier install that is not named. The list only names versions; it cannot make a server download
anything.

## Languages

The server's error texts come in English or Turkish, as the request's `Accept-Language` asks; English when it asks
for neither. Agents get English.

## Bots on models with an API key (codezal)

A bot on the `codezal` engine runs `codezal acp` (the pinned one, or `--codezal-bin`), one process per chat, with a
home of its own in the chat's private folder so the person's own codezal settings and instructions stay out.

Its model names the provider:

| Model | Provider |
| --- | --- |
| `openrouter/moonshotai/kimi-k2` | OpenRouter |
| `anthropic/claude-haiku-4-5` | Anthropic |
| `venice/zai-org-glm-5-2` | Venice, asked to leave out the system prompt it adds by default |
| `custom/llama3.2` | An OpenAI-compatible endpoint of your own (Ollama, a gateway) |

Give the key once per provider:

```sh
curl -X PUT -H "Authorization: Bearer $KEY" -H 'Content-Type: application/json' \
  http://127.0.0.1:7420/api/providers/openrouter -d '{"key":"sk-or-…"}'
```

How the keys are kept:

- They are stored sealed with the server's secret key (`<data>/secret-key`, or `OPENRUSTBOT_SECRET_KEY` with 32 random
  bytes in base64) and are never sent back.
- They reach codezal over its standard input, not its command line or environment.
- A bot with full access runs as the same user as the server and can read them anyway; give a shared bot a key you can
  revoke.
