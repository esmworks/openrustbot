# The agents

A bot works through an agent CLI. The server downloads the main ones itself, in versions it was tested with, and
takes the others from where they are installed.

## The agent CLIs

### Pinned agents

The server reads what the agent CLIs print, so it runs the versions it was tested with: Claude Code, Codex, codezal
and Antigravity are pinned with their digests in `crates/runtimes/runtimes.lock.json`.

When it starts, the server downloads each into `<data>/runtimes/` in the background, checks the digest before
unpacking anything, and keeps Claude Code from updating itself. A turn that comes before the download is done says so.
It skips the download for a CLI it is given:

| CLI | Flag | Environment variable |
| --- | --- | --- |
| Claude Code | `--claude-bin` | `OPENRUSTBOT_CLAUDE_BIN` |
| Codex | `--codex-bin` | `OPENRUSTBOT_CODEX_BIN` |
| codezal | `--codezal-bin` | `OPENRUSTBOT_CODEZAL_BIN` |
| Antigravity | `--agent-bin antigravity=<path>` | `OPENRUSTBOT_AGENT_BINS` (`antigravity=<path>`) |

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

### Other coding agents

OpenCode, Gemini CLI, Kimi Code, Cursor and GitHub Copilot (as `opencode`, `gemini`, `kimi`, `cursor` and `copilot`)
are not pinned. The server takes each from `--agent-bin <agent>=<path>` (repeatable, or `OPENRUSTBOT_AGENT_BINS`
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
