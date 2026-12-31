# From a script

`openrustbot-server` has commands for scripts, cron jobs and self-hosted CI runners on the machine the server runs on.
They speak to the running server as its owner, so nothing has to be opened to the outside. In a container, run them
there: `docker exec -i <container> openrustbot-server ask …`.

```sh
openrustbot-server team apply team.json --param topic=coffee
openrustbot-server ask Writer "What changed in the last release?"
openrustbot-server task create --bot Writer --title "Write the release notes" --wait --export out --json
```

Each takes the server's data folder with `--data-dir` (or `OPENRUSTBOT_DATA_DIR`). With `--json` it prints one JSON
object and nothing else; an error goes to the error output, as `{"outcome":"error","error":"…"}`.

| Exit code | `outcome` | Meaning |
| --- | --- | --- |
| 0 | `done`, `accepted` | The answer came, the task is in review or done, the team is made; or it was taken and nobody waited |
| 1 | `error` | It could not be asked: a mistyped command, no server running, no such bot, a refusal |
| 2 | `blocked` | It waits for you: the bot said it is blocked, or asked something on a card. The command answers no card |
| 3 | `failed` | The turn failed or was stopped, or the task was dropped |
| 4 | `timed_out` | The wait ended first; the work goes on |

## Asking a bot

`ask <bot> [text]` sends the words, given as an argument or on standard input, to your main chat with the bot and prints
its answer. The bot is named by its id or its name. `--wait` says for how many seconds (120 unless given). With
`--nonce <id>` the same command run again waits for the same answer instead of asking twice.

They are a script's words, not yours: the bot changes no note, task, routine or setting for them. Give it a task when it
should.

## Tasks

- `task create --bot <bot> --title <title>` makes a task on your board, and its bot starts on it at once, or when the
  tasks named with `--needs` are done. It takes `--description` (`-` reads it from standard input), `--priority` and
  `--label` too.
- `task wait <task>` waits for one that is there; `--wait` on `create` and `comment` does the same at once. `--timeout`
  says for how many seconds (1800 unless given).
- `task start <task>` starts the bot of one that has not begun, as a team file's tasks have not.
- `task comment <task> [text]` sends the bot back to the work with your words.
- `task done <task>` closes it, and the tasks that wait for it begin. Nothing else closes one.

A task is named by its id or its number.

`--export <folder>`, on `ask` too, writes the files the bot sent in the chat and those it put in the chat's own folder.
A file that is there already is not written over: the new one takes a number. What a bot changed in its project folder
stays there.

## Teams

`team apply <file>` makes the bots, tasks and routines of a [team file](team-files.md) and prints their ids. Its tasks
are not started and its routines come switched off. The same command run again within 30 days gives the same team; pass
another `--run <id>` to make a second one. `--param key=value` answers what the team asks, `--timezone` says when its
routines run.

## Routines

`trigger <routine id> --key <key>` starts a routine once for each key, and keeps the event while the server is stopped:
see [Routines](working-with-bots.md#from-a-script-on-the-servers-machine).
