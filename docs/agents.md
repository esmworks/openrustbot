# The agents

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
