# Bringing bots over from OpenBot

An OpenBot export (a `.zip` with an `openbot-transfer.json` in it) can be imported by the server's owner. What the file
would bring, and what it would not, is shown before anything is written.

- **In the desktop app:** Settings › Import, "Import from OpenBot". The file goes to the server, which reads it and
  answers with the preview; the import starts when you press Import.
- **On the server's computer,** with the server stopped. The folder the `.zip` was unpacked into works too:

```sh
openrustbot-server import-transfer ~/Downloads/export.zip --preview
openrustbot-server import-transfer ~/Downloads/export.zip --data-dir data --with-files
```

Running it again, also with a newer export of the same bots, adds only what is new. What you changed here since stays as
you left it; what you deleted here comes back.

## What comes over

- bots, with their description, colour and the folder they were in on the list;
- their instructions (`AGENTS.md`, or `CLAUDE.md` when there is no other), when the export was made with files;
- their skills, with the files beside each `SKILL.md`;
- what they remember;
- their routines, which come in turned off;
- their backup models;
- connections to tool servers reached over the network, when the export holds the whole address and no key is needed;
- with `--with-files`, or the switch in the app: the files in the bots' folders and in the shared one. A file that is
  here already is kept.

A bot that worked only in its folder, or asked before each step, does so here too. When its AI cannot ask here, the
report says so; give such a bot narrower access before you use it.

A bot whose AI this server does not have runs on Claude until you choose another.

## What stays behind

The report names or counts what the file holds of these:

- conversations and group channels;
- sign-ins and keys, which an export never holds;
- connections whose address the export cut short or that need a key: add them under Connections;
- tool servers and AI programs that ran as a command on the other computer;
- AI providers added by address, workflows, and routines started by a web address;
- archived notes, the shared skill library and uploaded pictures;
- settings files of AI programs in the bots' folders (`.claude`, `.codex` and the like, apart from skills), as some of
  them run commands by themselves.
