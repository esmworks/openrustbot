# Team files

A team is a set of bots that hand work to one another, with their first tasks and routines, made in one go. Four come
ready under **Discover › Ready-made bots**: a software team, a research team, a content team and one for the house. A
team can also be opened from a file, or written out from bots you already have, to make the same one again or on
another server.

## Making one

The team's page shows all of it before anything is made: each bot's instructions and rules, who gets which task and in
what order, and each routine with its steps. Read these for a file that came from somebody else. Fill in what the team
asks (a project's name, a topic) and press **Make the team**.

- The bots, tasks and routines are ordinary ones afterwards; nothing ties them to the file.
- No task is begun. Move the first to **In progress** and its bot starts; the ones that wait for it follow by
  themselves.
- Routines come switched off.
- Accounts and connections are never made. The services a team works best with are only named, and you connect each
  with your own account.
- When something is not on this server, such as the engine a bot should run on, the bot is made without it and the
  result says so.

## Writing one from your bots

**Make a team of your bots**, in the computer's app, writes the bots you pick with their instructions, skills, rules and
whom they give work to, and their routines and open tasks if you want them. What cannot go into a file, such as a chat,
a file, an account, a connection or a rule that lets a bot do something without asking, is left out and listed. Text
that looks like a key stops the writing until you take it out. The team is kept with your own; **Save to a file** puts it
in Downloads.

## The file

A JSON file. A field that is not listed here is refused by its name, so a misspelling is not passed over.

```json
{
  "version": 1,
  "name": "Newsletter",
  "description": "Finds what is new, writes it up and checks it.",
  "group": "Newsletter",
  "params": [{ "key": "topic", "label": "What is it about?", "default": "home gardening" }],
  "agents": [
    {
      "key": "writer",
      "name": "Writer",
      "instructions": "You write a short weekly newsletter about <<topic>>.",
      "gates": { "ask": ["Bash(git push *)"] },
      "handover": { "to": [{ "agent": "checker" }], "limited": true }
    },
    { "key": "checker", "name": "Checker", "instructions": "You check each claim against its source." }
  ],
  "tasks": [
    { "key": "draft", "title": "Write the first issue about <<topic>>", "agent": "writer" },
    { "key": "check", "title": "Check the first issue", "agent": "checker", "needs": ["draft"] }
  ],
  "routines": [
    {
      "key": "weekly",
      "agent": "writer",
      "name": "Weekly issue",
      "prompt": "Write this week's issue.",
      "schedule": { "type": "weekly", "days": [5], "time": "09:00" }
    }
  ],
  "connections": ["github"]
}
```

| Field | What it holds |
| --- | --- |
| `params` | What is asked before the team is made, at most 10. `<<key>>` in any text except a command stands for the answer. |
| `agents` | The bots, at most 12. `key` is the name the rest of the file uses. Also `description`, `avatar`, `color`, `browser`, `engine`, `model`, `skills` (of the catalog, by name) and `newSkills` (written in the file: `name`, `description`, `body`). |
| `gates` | What holds a bot back: `approval` (`ask`, `auto` or `plan`), `reviewer`, and rules under `ask`, `block` and `secondYes`. A file has no way to let a bot do more than a new bot may. |
| `handover` | `labels`, `to` (an `agent` or a `label`, with `ways` and `askFirst`), `limited` (only these), `escalateTo` and `escalateOn`. |
| `tasks` | At most 50: `agent`, `priority`, `labels`, `parent` and `needs`, by the keys of other tasks. |
| `routines` | At most 30: `agent`, `prompt`, `schedule`, `steps` and `settings`. |
| `connections` | Services of the connection catalog, by id. |

There is no field for an account, a sign-in, a folder on the server, a person or a right over the server.
