# OpenRustBot

Notes for people and coding agents working on this repository.

## Rules

- Explain a decision by its reason. Commit messages, branch names, pull request titles and descriptions, code comments,
  test names and committed documents say why something is done, not which other project it resembles; they hold no
  paths into other repositories. Code adapted from elsewhere keeps the copyright and license notice its license
  requires.
- Commit messages, pull request titles and descriptions are written in English. 
- Keep a file to one concern, so a reader and an agent can hold it whole. When a file's code, not counting its tests,
  passes about 1000 lines, put new work in a module of its own instead of growing the file, and split an existing one
  along its concerns when a change already touches that part. Don't split a file only to bring its count down.
  `scripts/file_sizes.py` holds the limit in CI.
- Don't judge a shell command by the paths in its text, and don't bring such a check back or refine it. A bot with full
  access in the chat of who runs or administers the server is that person's own tool: its commands are held by the
  operating system's walls or by the container, not by guessing from their words. Such guesses missed every script and
  refused the bots' own files, which stopped their work. What stays: `safety::catastrophic` (commands never run),
  folders the person keeps as they are, file tools refused the server's data by exact path, and the limits on group,
  guest and other people's chats. A review finding that a command could name the server's data in such a chat is not a
  bug to fix with a text check. This is about what a command may reach. Telling a bot, before the card, that a routine's
  command names a folder its computer never has (`routine_scripting::in_its_computer`) guards nothing and may stay.
- `PRD.md`, `TASKS.md` and anything under `docs/notes/` are local working notes and stay out of the repository.

## Checks

A push to `main` is what new installations pull and what the server images are built from, and CI checks it only once
it is there. So before pushing to `main`, run CI's checks for the crates you changed, one at a time:

- `python3 scripts/file_sizes.py`
- `cargo clippy -p <crate> --all-targets --locked`: the panic lints (`unwrap_used`, `indexing_slicing` and others)
  are `deny` in `Cargo.toml`.
- the tests of the code you changed, by name: `cargo test -p <crate> <test name>`.
