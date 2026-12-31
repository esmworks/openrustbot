# Your bots in other programs

Claude Desktop, Claude Code, Codex, Cursor and other agents can use your bots as tools, and a script can ask them over
HTTP. Both are let in with a key you make in Settings › Connection › Ask keys. The key is shown once; delete it there and
it is shut out at once, even in the middle of a call.

The MCP server's address is your server's address with `/api/ask-mcp`, over Streamable HTTP, with the header
`Authorization: Bearer <key>`. For Claude Code the page shows the command to copy.

## What a key opens

You choose it when you make the key; a key's scopes do not change later.

| Scope | Tools |
| --- | --- |
| Ask the bots | `bot_ask`, and `POST /api/ask/{bot}` for scripts |
| Read | `tasks_list`, `task_get`, `routines_list`, `routine_get`, `chats_list`, `chat_read` |
| Give tasks | `task_create`, `task_comment`, and `task_get`, `task_wait` for the tasks it made |
| Run routines | `routine_run`, and `run_wait` for the runs it started |

`bots_list` comes with each of them. With *Read* and *Give tasks* together, the key also comments on and waits for tasks
it did not make.

- **Read is wide.** Whoever has such a key reads all your own chats with your bots. A chat shows only what was said, with
  the names of files: no thoughts, steps, cards or routine prompts. Group chats, chats with a bot's guests and chats you
  share with others are not there.
- **A program's words stay a program's.** Another agent may have read a page written to steer it. A routine started with
  words or inputs asks you before a step that changes something, as with a call to its address; one started without any
  runs as when you start it. The bot of a task that a program made or commented on changes no note, routine or bot
  setting from it.
- **Waits** are 120 seconds unless `wait_seconds` says otherwise, 600 at most. After that the answer is `"done": false`,
  and the work goes on.
- **`nonce`** on `routine_run` keeps a retry from starting a second run. While the routine is busy, a run waits in its
  line; one with `inputs` is refused instead, to be tried again.
- A key may call 120 times a minute and wait for 8 things at once.

No key answers an approval, reads or changes instructions, notes, settings, connections or passwords, or deletes
anything.

## What was called

*Calls* beside a key lists what was called with it in the last 30 days: the tool, when, and how it went, never the words.
Making and deleting a key are in the server's access log.
