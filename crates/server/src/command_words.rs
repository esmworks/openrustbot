//! How an approval rule reads a shell command: the program it runs, its words one space apart, whether it is one plain
//! command, and whether it runs what a rule names wherever the rule's words stand in it.

/// Programs that run whatever they are given next: allowing one by its name would allow every command.
const RUNS_ANYTHING: &[&str] = &[
    "sh", "bash", "zsh", "dash", "ksh", "fish", "csh", "tcsh", "env", "sudo", "doas", "su", "xargs", "eval", "exec", "command", "nohup",
    "nice", "time", "timeout", "stdbuf", "watch", "busybox", "ssh", "script", "setsid", "strace", "find", "pkexec", "runuser", "chroot",
    "unshare", "nsenter", "flock", "ionice", "taskset", "chrt", "systemd-run", "caffeinate", "arch", "tmux", "screen", "parallel", "cmd",
];

/// Programs that run code they are given in their arguments: a rule for every command starting with one of them would
/// allow anything (`python -c …`), so such a rule can only name one exact command.
const RUNS_CODE: &[&str] = &[
    "python", "python3", "python2", "node", "deno", "bun", "perl", "ruby", "php", "lua", "awk", "gawk", "osascript", "npx", "pnpx",
    "bunx", "uvx", "make", "rscript", "julia", "pwsh", "powershell", "tclsh", "expect",
];

/// Whether a word sets a variable for the command after it (`LC_ALL=C`), rather than naming the program.
fn is_assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(n, _)| n.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
}

/// The names a shell may run for a word: as written past its folder (`/bin/sh`, `C:\\bin\\sh.exe`), and with the quotes
/// and backslashes a shell drops taken out (`'sh'`, `\\sh`, `s\\h`), in small letters, as a disk that ignores case runs `SH`.
fn program_names(word: &str) -> [String; 2] {
    let name = |w: &str| {
        let base = w.rsplit(['/', '\\']).next().unwrap_or(w).to_ascii_lowercase();
        base.strip_suffix(".exe").map(str::to_owned).unwrap_or(base)
    };
    let unquoted: String = word.chars().filter(|c| !matches!(c, '\'' | '"')).collect();
    let unescaped: String = unquoted.chars().filter(|c| *c != '\\').collect();
    [name(&unquoted), name(&unescaped)]
}

/// The program a command runs: its first word past the variables set for it.
pub(crate) fn program_of(command: &str) -> String {
    command.split(' ').find(|w| !is_assignment(w)).unwrap_or_default().to_owned()
}

pub(crate) fn runs_anything(program: &str) -> bool {
    program_names(program).iter().any(|n| RUNS_ANYTHING.contains(&n.as_str()))
}

pub(crate) fn runs_code(program: &str) -> bool {
    program_names(program).iter().any(|base| {
        // `python3.12`, `node18`: the name without its version.
        let name = base.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
        RUNS_CODE.contains(&base.as_str()) || RUNS_CODE.contains(&name)
    })
}

/// Whether a command is one plain command: nothing that starts another, redirects, or substitutes.
pub(crate) fn is_simple(command: &str) -> bool {
    !command.chars().any(|c| matches!(c, ';' | '&' | '|' | '`' | '<' | '>' | '\n' | '\r' | '\0' | '(' | ')'))
        && !command.contains("$(")
        && !command.contains("${")
}

pub(crate) fn words(command: &str) -> String {
    command.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether `prefix` starts `command` at a word boundary.
pub(crate) fn starts_with_words(command: &str, prefix: &str) -> bool {
    command == prefix || command.strip_prefix(prefix).is_some_and(|rest| rest.starts_with(' '))
}

/// Whether one command runs what an ask or block rule names, which must hold it wherever it is written: the rule's
/// program at any word (after `sudo`, `env X=1` or a folder: `/usr/bin/git`), then each of its other words in order,
/// past options and a value each (`git -C . push`, `git --no-pager push` are `git push`). It may hold a command that
/// only names those words (`echo git push`); asking once too often is the safe side.
pub(crate) fn runs_words(command: &str, rule: &str) -> bool {
    let said: Vec<&str> = command.split(' ').collect();
    let mut wanted = rule.split(' ');
    let Some(first) = wanted.next() else { return false };
    let first = program_names(first);
    let rest: Vec<&str> = wanted.collect();
    let is_program = |w: &str| program_names(w).iter().zip(&first).any(|(a, b)| a == b);
    (0..said.len()).filter(|&i| said.get(i).is_some_and(|w| is_program(w))).any(|i| follows(said.get(i + 1..).unwrap_or_default(), &rest))
}

/// Whether `wanted` follow in `said` in order, with only options (and a value each) between them.
fn follows(said: &[&str], wanted: &[&str]) -> bool {
    let mut at = 0;
    for want in wanted {
        loop {
            let Some(word) = said.get(at) else { return false };
            at += 1;
            if word == want {
                break;
            }
            if !word.starts_with('-') {
                return false;
            }
            // The option's value, unless it is joined to it or is the word wanted.
            if !word.contains('=') && said.get(at).is_some_and(|v| v != want && !v.starts_with('-')) {
                at += 1;
            }
        }
    }
    true
}
