# Claude Code 2.1.354 stdio fixture (22 Dec 2026)

`stdio.jsonl` holds both sides of the exchange between the `claude` driver (`crates/engine`) and the CLI, in order:
`{"dir":"in","line":…}` is what the driver wrote to stdin, `{"dir":"out","line":…}` what the CLI printed.

Recorded with `ORB_RECORD=… cargo test -p engine --test real_claude -- --ignored` (model `haiku`):

1. a turn that runs `echo` through the Bash tool and answers one word;
2. a turn stopped with `control_request` `interrupt` after the fifth text delta;
3. a new process with `--resume` that is asked about the first answer.

The account e-mail, organisation and local paths are replaced with placeholders. Re-record when the pinned CLI
version changes.
