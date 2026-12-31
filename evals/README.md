# Behaviour scenarios

Small scenarios taken from mistakes bots made, checked without a model: the steps a turn took, the words it wrote,
whether it asked on a card. They run real turns and spend the bot's plan, so they are run by hand against a server,
never in CI:

```bash
OPENRUSTBOT_URL=http://127.0.0.1:7420 OPENRUSTBOT_KEY=<access key> cargo run -p client --example behave -- --bot <name> evals/*.json
```

What each check in a scenario's `expect` means is written at the top of `crates/client/examples/behave.rs`.

A bot can also keep cases of its own on its page, which run in a trial that changes nothing (`docs/working-with-bots.md`,
Behaviour checks). The object of such a file is taken there as it is.
