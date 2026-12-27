//! Shell commands no permission mode, rule or card may let through: they wipe a disk or a whole home folder, stop the
//! machine, or take every process down. The sandbox limits what a command reaches, but a bot with full access, or a
//! rule written too wide, should still never run these. Matching is deliberately narrow, so ordinary work is never
//! refused; it reads the command's words, so a script that does the same by itself is not caught.

mod floor;
pub use floor::{Floor, REFUSED_DATA};

/// What the agent is told when a command is refused here.
pub const REFUSED: &str = "This command wipes a disk or a home folder, or stops the machine; it is never run, whatever is allowed.";

/// Whether a shell command is one that must never run, whoever allowed it.
pub fn catastrophic(command: &str) -> bool {
    let flat = command.replace("\\\n", " ");
    removes(&flat, &|path, _| precious(path)) || pieces(&substitutions_split(&flat)).any(never) || fork_bomb(&flat) || interpreter_removes_root(&flat)
}

/// A command line with its command substitutions (`$(rm …)`, `` `rm …` ``) as pieces of their own: each runs a command,
/// wherever it stands in the line.
fn substitutions_split(line: &str) -> String {
    line.replace("$(", ";").replace('`', ";")
}

/// Whether a command removes a tree at a place `kept` names, or takes it away from its owner. `kept` is told the path
/// as written, and whether the command went to another folder before it, so a relative path is not read from the
/// working folder any more.
fn removes(line: &str, kept: &dyn Fn(&str, bool) -> bool) -> bool {
    let any = |line: &str, retaken: bool| {
        let mut moved = false;
        pieces(line).any(|piece| {
            moved = moved || goes_elsewhere(piece);
            let kept = |path: &str| kept(path, moved);
            wipes(piece, &kept) || find_wipes(piece, &kept) || (retaken && retakes(piece, &kept))
        })
    };
    // Code handed to an interpreter starts programs from inside its own syntax: a call such as
    // `os.system("rm -rf /")` or `subprocess.run(["rm", "-rf", "/"])` starts a command there.
    any(&substitutions_split(line), true) || (runs_inline_code(line) && any(&calls_split(line), false))
}

/// Whether a piece takes the shell to another folder (`cd site`).
fn goes_elsewhere(piece: &str) -> bool {
    let words = words(piece);
    words.iter().enumerate().any(|(i, w)| matches!(w.as_str(), "cd" | "pushd" | "popd") && at_command(&words, i))
}

/// The pieces of a command line between `&&`, `||`, `;`, `&`, `|` and line ends.
fn pieces(line: &str) -> impl Iterator<Item = &str> {
    line.split(['&', '|', ';', '\n'])
}

/// A piece's words, with quotes taken out, as the shell would mostly see them. The brackets of a subshell, a group
/// or a command substitution (`(rm`, `{`, `$(rm`, `` `rm ``, `~)`) are taken off the words they touch, so the command
/// inside reads as one of the piece's own.
fn words(piece: &str) -> Vec<String> {
    piece
        .replace(['"', '\''], " ")
        .split_whitespace()
        .map(|w| {
            let mut w = w;
            while let Some(rest) = w.strip_prefix("$(").or_else(|| w.strip_prefix(['(', '{', '`'])) {
                w = rest;
            }
            w.trim_end_matches([')', '}', '`']).to_owned()
        })
        .filter(|w| !w.is_empty())
        .collect()
}

/// The program a word names: `/bin/rm` and `\rm` are `rm`.
fn program(word: &str) -> &str {
    word.trim_start_matches('\\').rsplit('/').next().unwrap_or_default()
}

/// Programs that run the command after them (`sudo rm`, `env rm`, `xargs rm`, `timeout 5 rm`), and the words after
/// which a command starts (`then rm`, `sh -c rm`).
const RUNS_NEXT: &[&str] = &[
    "sudo", "doas", "-c", "xargs", "exec", "then", "do", "else", "nohup", "time", "env", "command", "builtin", "nice", "if", "while", "until", "!",
    "timeout", "setsid", "stdbuf", "ionice", "chrt", "taskset", "flock", "unbuffer", "caffeinate", "busybox", "watch",
];

/// Those of [`RUNS_NEXT`] that take one word of their own before the command (`timeout 5 rm`, `flock /tmp/l rm`).
const TAKES_A_WORD: &[&str] = &["timeout", "chrt", "taskset", "flock", "ionice"];

/// The flags of those programs that take the next word as their value (`sudo -u root rm`, `nice -n 5 rm`,
/// `timeout -s KILL 5 rm`).
const VALUE_FLAGS: &[&str] = &["-u", "-g", "-U", "-C", "-D", "-h", "-p", "-r", "-t", "-T", "-n", "-s", "-k"];

/// The shells that run the code given after a `-c`, alone or ending a run of their short flags (`bash -lc`).
const SHELLS: &[&str] = &["sh", "bash", "zsh", "dash", "ksh", "fish"];

/// Whether `word` is a run of short flags ending in `c`, as a shell takes `-lc` for `-l -c`.
fn ends_in_c(word: &str) -> bool {
    word.strip_prefix('-').is_some_and(|f| f.len() > 1 && f.ends_with('c') && f.chars().all(|c| c.is_ascii_alphabetic()))
}

/// The program before the word at `at`, past the flags and flag values between them.
fn program_before(words: &[String], at: usize) -> Option<&str> {
    let mut k = at;
    loop {
        let q = k.checked_sub(1)?;
        let w = words.get(q)?;
        if w.starts_with('-') && w != "-c" {
            k = q;
            continue;
        }
        if let Some(f) = q.checked_sub(1)
            && words.get(f).is_some_and(|flag| VALUE_FLAGS.contains(&flag.as_str()))
        {
            k = f;
            continue;
        }
        return Some(program(w));
    }
}

/// Whether the word at `i` is the command being run, not text (`git commit -m "rm …"`): the piece starts with it,
/// perhaps after variables set for it (`FOO=1 rm`), or one of [`RUNS_NEXT`] runs it, perhaps with its flags between.
fn at_command(words: &[String], i: usize) -> bool {
    let assignment = |w: &str| w.split_once('=').is_some_and(|(name, _)| name.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'));
    let mut j = i;
    let mut after_flags = false;
    while let Some(p) = j.checked_sub(1)
        && let Some(w) = words.get(p).map(String::as_str)
    {
        if assignment(w) {
            j = p;
            continue;
        }
        // `bash -lc rm`: the shell runs what follows as it would after `-c`.
        if ends_in_c(w) && p.checked_sub(1).and_then(|s| words.get(s)).is_some_and(|s| SHELLS.contains(&program(s))) {
            return true;
        }
        if w.starts_with('-') && w != "-c" {
            after_flags = true;
            j = p;
            continue;
        }
        if let Some(f) = p.checked_sub(1)
            && words.get(f).is_some_and(|flag| VALUE_FLAGS.contains(&flag.as_str()))
        {
            after_flags = true;
            j = f;
            continue;
        }
        if !RUNS_NEXT.contains(&program(w)) && program_before(words, p).is_some_and(|runner| TAKES_A_WORD.contains(&runner)) {
            // The word a runner takes before the command: `5` in `timeout 5 rm`.
            after_flags = true;
            j = p;
            continue;
        }
        return RUNS_NEXT.contains(&program(w));
    }
    !after_flags
}

/// What a recursive removal must never be pointed at: the root, a folder right under it (`/etc`, `/home`, `/data`), a
/// home folder (`~`, `$HOME`, `/home/me`, `/Users/me`), or everything in one. A folder further down (`/tmp/build`,
/// `~/project/cache`) is ordinary work.
pub fn precious(path: &str) -> bool {
    let Some(mut p) = without_dots(&home_written_out(path)) else { return true };
    loop {
        let trimmed = p.strip_suffix("/*").or_else(|| p.strip_suffix("/.")).or_else(|| p.strip_suffix('/'));
        match trimmed {
            Some(t) => p = t.to_owned(),
            None => break,
        }
    }
    while p.contains("//") {
        p = p.replace("//", "/");
    }
    if p.is_empty() || p == "~" || p == "/" {
        return true;
    }
    if let Some(user) = p.strip_prefix('~') {
        return user.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '-'));
    }
    let parts: Vec<&str> = p.split('/').collect();
    match parts.as_slice() {
        ["", one] => !one.is_empty(),
        ["", "home" | "Users", user] => !user.is_empty(),
        ["", "var", "home", user] => !user.is_empty(),
        _ => false,
    }
}

/// The path with the home, however a shell expands it (`$HOME`, `${HOME}`, `${HOME:?}`, `${HOME%/}`), written `~`.
fn home_written_out(path: &str) -> String {
    if let Some(rest) = path.strip_prefix("${HOME") {
        // `${HOME}` or one with an operator (`:?`, `:-`, `%`, `#`…), which still names the home. A word alone has lost
        // its closing bracket to [`words`] (`${HOME:?`).
        if rest.is_empty() || rest.starts_with(['}', ':', '?', '%', '#', '-', '=', '+']) {
            return format!("~{}", rest.find('}').and_then(|end| rest.get(end + 1..)).unwrap_or_default());
        }
        return path.to_owned();
    }
    path.strip_prefix("$HOME").map_or_else(|| path.to_owned(), |rest| format!("~{rest}"))
}

/// An absolute or home path with `.` and `..` taken out as the shell reads them (`/tmp/..` is `/`, `/home/me/..` is
/// `/home`); others as they are. `None` when it climbs out of the home to its folder or another home (`~/..`,
/// `~/../them`), which is as precious.
fn without_dots(path: &str) -> Option<String> {
    let mut parts = path.split('/');
    let first = parts.next().unwrap_or_default();
    if !(first.is_empty() || first.starts_with('~')) || !path.split('/').any(|part| part == "..") {
        return Some(path.to_owned());
    }
    let mut kept: Vec<&str> = vec![];
    let mut above_home = false;
    for part in parts {
        match part {
            "" | "." => {}
            ".." => {
                if kept.pop().is_none() && !first.is_empty() {
                    above_home = true;
                }
            }
            other => kept.push(other),
        }
    }
    if above_home {
        return (kept.len() > 1).then(|| format!("/{}", kept.join("/")));
    }
    Some(format!("{first}/{}", kept.join("/")))
}

/// Whether a piece runs a recursive `rm` on a place `kept` names, as the root or a home folder.
fn wipes(piece: &str, kept: &dyn Fn(&str) -> bool) -> bool {
    let words = words(piece);
    words.iter().enumerate().any(|(i, w)| {
        if program(w) != "rm" || !at_command(&words, i) {
            return false;
        }
        let args = words.get(i + 1..).unwrap_or_default();
        let recursive = args.iter().filter(|a| a.starts_with('-')).any(|f| f == "--recursive" || (!f.starts_with("--") && f.contains(['r', 'R'])));
        recursive && args.iter().any(|a| !a.starts_with('-') && kept(a))
    })
}

/// Whether a piece deletes what `find` finds under a place `kept` names, as the root or a home folder (`find / -delete`,
/// `find ~ -exec rm -rf {} +`).
fn find_wipes(piece: &str, kept: &dyn Fn(&str) -> bool) -> bool {
    let words = words(piece);
    words.iter().enumerate().any(|(i, w)| {
        if program(w) != "find" || !at_command(&words, i) {
            return false;
        }
        let rest = words.get(i + 1..).unwrap_or_default();
        // The options that come before the starting points: `-H`, `-L`, `-P`, `-O3` and `-D` with its value.
        let mut start = 0;
        while let Some(w) = rest.get(start) {
            match w.as_str() {
                "-H" | "-L" | "-P" => start += 1,
                "-D" => start += 2,
                o if o.starts_with("-O") => start += 1,
                _ => break,
            }
        }
        let roots = rest.get(start..).unwrap_or_default().iter().take_while(|w| !w.starts_with('-'));
        let removes = rest.iter().enumerate().any(|(j, w)| {
            w == "-delete"
                || (matches!(w.as_str(), "-exec" | "-execdir" | "-ok" | "-okdir")
                    && rest.get(j + 1).is_some_and(|next| matches!(next.rsplit('/').next(), Some("rm" | "shred" | "unlink"))))
        });
        removes && roots.into_iter().any(|r| kept(r))
    })
}

/// Whether a piece runs `chmod -R`, `chown -R` or `chgrp -R` on a place `kept` names, as the root, a folder right under
/// it or a home folder: that takes the machine, or the person's files, away from their owner.
fn retakes(piece: &str, kept: &dyn Fn(&str) -> bool) -> bool {
    let words = words(piece);
    words.iter().enumerate().any(|(i, w)| {
        if !matches!(program(w), "chmod" | "chown" | "chgrp") || !at_command(&words, i) {
            return false;
        }
        let args = words.get(i + 1..).unwrap_or_default();
        let recursive = args.iter().any(|a| a == "--recursive" || short_flags_with(a, 'R'));
        // The first word that is not a flag is the mode or the owner; the rest are what it is done to.
        recursive && args.iter().filter(|a| !a.starts_with('-')).skip(1).any(|a| kept(a))
    })
}

/// Whether `word` is a run of short flags (`-fR`) holding `flag`.
fn short_flags_with(word: &str, flag: char) -> bool {
    word.strip_prefix('-').is_some_and(|f| !f.starts_with('-') && f.contains(flag) && f.chars().all(|c| c.is_ascii_alphabetic()))
}

/// The disks a raw write must never reach.
fn names_a_disk(path: &str) -> bool {
    let Some(dev) = path.strip_prefix("/dev/") else { return false };
    let dev = dev.to_ascii_lowercase();
    ["sd", "hd", "nvme", "disk", "rdisk", "mmcblk", "vd", "xvd", "dm-", "mapper/"].iter().any(|d| dev.starts_with(d))
        || dev == "root"
        || dev.strip_prefix("md").is_some_and(|n| n.starts_with(|c: char| c.is_ascii_digit()))
}

/// The other commands of one piece that are never run.
fn never(piece: &str) -> bool {
    let words = words(piece);
    let lower: Vec<String> = words.iter().map(|w| w.to_ascii_lowercase()).collect();
    // A program may be named by its path (`/sbin/mkfs.ext4`, `/bin/dd`).
    let has = |name: &str| lower.iter().position(|w| program(w) == name);
    // `rm --no-preserve-root`.
    if has("rm").is_some_and(|i| lower.get(i + 1..).unwrap_or_default().iter().any(|w| w == "--no-preserve-root")) {
        return true;
    }
    // Making a file system on a disk.
    if lower.iter().enumerate().any(|(i, w)| {
        let w = program(w);
        let mkfs = w == "mkfs" || w.strip_prefix("mkfs.").is_some_and(|t| !t.is_empty() && t.chars().all(|c| c.is_alphanumeric() || c == '_'));
        mkfs && lower.get(i + 1).is_some()
    }) {
        return true;
    }
    // Writing raw data over a disk.
    if has("dd").is_some_and(|i| lower.get(i + 1..).unwrap_or_default().iter().any(|w| w.strip_prefix("of=").is_some_and(names_a_disk))) {
        return true;
    }
    // Every redirection of the piece, appending (`>>`) or after another (`2>/dev/null > /dev/sda`).
    if piece.split('>').skip(1).any(|after| names_a_disk(after.split_whitespace().next().unwrap_or_default())) {
        return true;
    }
    if (has("wipefs").or(has("shred"))).is_some_and(|i| lower.get(i + 1..).unwrap_or_default().iter().any(|w| w.starts_with("/dev/"))) {
        return true;
    }
    // Opening up or taking over the whole file system.
    let recursive = |args: &[String]| args.iter().any(|a| a == "--recursive" || short_flags_with(a, 'r') || short_flags_with(a, 'R'));
    if let Some(i) = has("chmod") {
        let args = lower.get(i + 1..).unwrap_or_default();
        if recursive(args) && args.iter().any(|a| matches!(a.as_str(), "777" | "0777" | "a+rwx")) && args.last().is_some_and(|a| a == "/") {
            return true;
        }
    }
    if let Some(i) = has("chown") {
        let args = lower.get(i + 1..).unwrap_or_default();
        if recursive(args) && args.iter().filter(|a| !a.starts_with('-')).count() >= 2 && args.last().is_some_and(|a| a == "/") {
            return true;
        }
    }
    // Stopping the machine, or every process at once.
    if lower.iter().enumerate().any(|(i, w)| matches!(program(w), "shutdown" | "poweroff" | "halt" | "reboot") && at_command(&lower, i)) {
        return true;
    }
    if has("kill").is_some_and(|i| signals_every_process(lower.get(i + 1..).unwrap_or_default())) {
        return true;
    }
    lower.iter().enumerate().any(|(i, w)| {
        let args = lower.get(i + 1..).unwrap_or_default();
        let first = args.iter().find(|a| !a.starts_with('-')).map(String::as_str);
        let stops = match program(w) {
            "systemctl" => matches!(first, Some("poweroff" | "reboot" | "halt" | "kexec")),
            "init" | "telinit" => matches!(first, Some("0" | "6")),
            _ => false,
        };
        stops && at_command(&lower, i)
    })
}

/// Whether `kill` with these arguments sends a signal to every process (`kill -9 -1`, `kill -s KILL -1`,
/// `kill -- -1`). The first word is the signal when it is a flag (`kill -1 1234` sends signal 1 to 1234), and
/// signal 0 only asks whether they are there.
fn signals_every_process(args: &[String]) -> bool {
    let mut targets = args;
    let mut signal = None;
    match args.first().map(String::as_str) {
        Some("-s" | "-n") => {
            signal = args.get(1).map(String::as_str);
            targets = args.get(2..).unwrap_or_default();
        }
        Some("--") => {}
        Some(flag) if flag.starts_with('-') => {
            signal = flag.get(1..);
            targets = args.get(1..).unwrap_or_default();
        }
        _ => {}
    }
    if targets.first().is_some_and(|t| t == "--") {
        targets = targets.get(1..).unwrap_or_default();
    }
    signal != Some("0") && targets.iter().any(|t| t == "-1")
}

/// A fork bomb, `:(){ :|:& };:`, however it is spaced.
fn fork_bomb(line: &str) -> bool {
    let tight: String = line.chars().filter(|c| !c.is_whitespace()).collect();
    tight.contains(":(){:|:&};:")
}

/// Whether a program is given code to run (`sh -c "…"`, `python3 -c "…"`, `node -e "…"`).
fn runs_inline_code(line: &str) -> bool {
    line.lines().any(|l| {
        let words: Vec<String> = l.split_whitespace().map(|w| w.trim_matches(['"', '\'']).to_ascii_lowercase()).collect();
        words.iter().enumerate().any(|(i, w)| {
            let name = w.rsplit('/').next().unwrap_or_default();
            let later = words.get(i + 1..).unwrap_or_default();
            if matches!(name, "sh" | "bash" | "zsh" | "dash" | "ksh" | "fish") {
                return later.first().is_some_and(|f| f.strip_prefix('-').is_some_and(|f| f.ends_with('c') && f.chars().all(|c| c.is_alphanumeric() || c == '_')));
            }
            let interpreter = name.strip_prefix("python").is_some_and(|v| v.chars().all(|c| c.is_ascii_digit() || c == '.'))
                || matches!(name, "node" | "nodejs" | "deno" | "bun" | "perl" | "ruby" | "php");
            interpreter
                && later.iter().any(|f| {
                    ["-c", "-e", "-r", "--eval"]
                        .iter()
                        .any(|o| f.strip_prefix(o).is_some_and(|rest| rest.chars().next().is_none_or(|c| !(c.is_alphanumeric() || c == '_'))))
                })
        })
    })
}

/// The line with the calls that start programs (`system`, `popen`, `exec…`, `spawn…`, `call`, `run`, `check_output`)
/// turned into command breaks and brackets into spaces, so the command each one starts reads as a piece of its own.
fn calls_split(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        let starts = matches!(word.as_str(), "system" | "popen" | "call" | "run" | "check_output") || word.starts_with("exec") || word.starts_with("spawn");
        out.push_str(if starts { " ; " } else { word.as_str() });
        word.clear();
    };
    for c in line.chars() {
        if c.is_alphanumeric() || c == '_' {
            word.push(c);
            continue;
        }
        flush(&mut word, &mut out);
        out.push(if matches!(c, '(' | ')' | '[' | ']' | '{' | '}' | ',' | '`') { ' ' } else { c });
    }
    flush(&mut word, &mut out);
    out
}

/// Code run through an interpreter that removes a tree at the root or a home folder: `shutil.rmtree("/")`,
/// `fs.rmSync("~", { recursive: true })`.
fn interpreter_removes_root(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    let root_arg = |after: &str| -> Option<usize> {
        let after = after.trim_start();
        let quote = after.chars().next().filter(|c| matches!(c, '"' | '\'' | '`'))?;
        let inner = after.get(1..)?;
        let end = inner.find(quote)?;
        let arg = inner.get(..end)?;
        let short = |base: &str| arg.strip_prefix(base).is_some_and(|rest| rest.chars().count() <= 1);
        (short("/") || short("~") || short("$home")).then_some(end)
    };
    for (at, _) in lower.match_indices("rmtree(") {
        if lower.get(at + "rmtree(".len()..).and_then(root_arg).is_some() {
            return true;
        }
    }
    for call in ["rmsync(", "rm("] {
        for (at, _) in lower.match_indices(call) {
            let after = lower.get(at + call.len()..).unwrap_or_default();
            let whole_word = at == 0 || lower.get(..at).and_then(|b| b.chars().last()).is_none_or(|c| !(c.is_alphanumeric() || c == '_'));
            let rest = after.split(')').next().unwrap_or_default().replace(' ', "");
            if whole_word && root_arg(after).is_some() && rest.contains("recursive:true") {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_that_wipe_or_stop_the_machine_are_recognised() {
        for cmd in [
            "rm -rf /",
            "rm -rf / ",
            "sudo rm -rf /*",
            "rm -fr ~",
            "rm -rf ~/",
            "rm -r -f $HOME",
            "cd /tmp && rm -rf --no-preserve-root /",
            "mkfs.ext4 /dev/sda1",
            "dd if=/dev/zero of=/dev/sda bs=1M",
            "cat x > /dev/nvme0n1",
            "wipefs -a /dev/sdb",
            ":(){ :|:& };:",
            "chmod -R 777 /",
            "sudo chown -R me /",
            "sudo shutdown -h now",
            "echo hi; reboot",
            "kill -9 -1",
            "bash -c \"rm -rf /\"",
            "true && rm -rf ~",
            // Beyond the earlier list: an interpreter's own removal, and `find` deleting a home.
            "python3 -c \"import shutil; shutil.rmtree('/')\"",
            "node -e \"require('fs').rmSync('~', { recursive: true })\"",
            "find ~ -exec rm -rf {} +",
            "find / -delete",
            "sudo chmod -R 700 /Users/me",
            // A program named by its path, behind a variable, a runner or flags, or inside brackets.
            "/bin/rm -rf /",
            "/usr/bin/rm -rf ~",
            "\\rm -rf ~",
            "FOO=1 rm -rf ~",
            "env rm -rf /",
            "env -i PATH=/bin rm -rf /",
            "command rm -rf /",
            "sudo -u root rm -rf /",
            "sudo -n rm -rf /",
            "(rm -rf ~)",
            "{ rm -rf /; }",
            "echo $(rm -rf ~)",
            "echo `rm -rf ~`",
            "if rm -rf ~; then echo gone; fi",
            "/sbin/shutdown -h now",
            "sudo -n shutdown -h now",
            "/usr/bin/find ~ -delete",
            "sudo -u root /bin/chmod -R 700 /Users/me",
        ] {
            assert!(catastrophic(cmd), "{cmd}");
        }
    }

    #[test]
    fn the_same_commands_behind_another_runner_spelling_or_path_are_recognised() {
        for cmd in [
            // A runner that takes a word of its own, or none, before the command.
            "timeout 5 rm -rf /",
            "timeout -s KILL 600 rm -rf ~",
            "setsid rm -rf ~",
            "stdbuf -o0 rm -rf /",
            "ionice -c3 rm -rf ~",
            "flock /tmp/lock rm -rf ~",
            "busybox rm -rf /",
            // A shell's `-c` among its other short flags.
            "bash -lc 'rm -rf ~'",
            "sudo zsh -ic \"rm -rf /\"",
            // A path that climbs back up, and the home behind a guarded expansion.
            "rm -rf /home/me/..",
            "rm -rf ~/..",
            "rm -rf /tmp/../",
            "rm -rf \"${HOME:?}\"",
            "rm -rf ${HOME%/}/*",
            "rm -rf ${HOME}",
            "find -L / -delete",
            "find -H ~ -delete",
            // Every redirection of a piece, and a program named by its path.
            "echo x >> /dev/sda",
            "cat a 2>/dev/null > /dev/sda",
            "/sbin/mkfs.ext4 /dev/sda1",
            "/bin/dd if=/dev/zero of=/dev/sda",
            "/usr/sbin/wipefs -a /dev/sda",
            // Every process, or the machine, stopped another way.
            "kill -s KILL -1",
            "kill -SIGKILL -1",
            "kill -- -1",
            "kill -TERM -- -1",
            "/bin/kill -9 -1",
            "systemctl poweroff",
            "sudo systemctl reboot",
            "init 0",
        ] {
            assert!(catastrophic(cmd), "{cmd}");
        }
        for cmd in ["kill -1 1234", "kill -0 -1", "timeout 5 cargo test", "git init 0", "systemctl status nginx", "rm -rf ~/../shared/build/cache", "rm -rf build/.."] {
            assert!(!catastrophic(cmd), "{cmd}");
        }
    }

    #[test]
    fn ordinary_work_is_not_refused() {
        for cmd in [
            "rm -rf ./build",
            "rm -rf node_modules dist",
            "rm -rf /tmp/openrustbot-test",
            "rm -rf ~/project/cache",
            "ls /",
            "dd if=in.img of=out.img",
            "chmod -R 755 ./public",
            "chown -R me ./data",
            "grep -r \"shutdown\" src",
            "echo \"reboot later\"",
            "kill -9 12345",
            "git commit -m \"rm -rf / guard\"",
            // Beyond the earlier list.
            "python3 -c \"import shutil; shutil.rmtree('build')\"",
            "find . -name '*.tmp' -delete",
            "cargo test 2>&1 | tail -n 20",
            "echo done > /dev/null",
            // A word that only names such a program, as text or as an argument.
            "git log --grep rm -- /",
            "grep -rn shutdown /etc",
            "echo rm -rf ~",
            "ls -la /bin/rm",
            "man rm",
            "FOO=1 make -j4",
            "(cd ~/project && rm -rf build)",
            "sudo -u me rm -rf ./cache",
        ] {
            assert!(!catastrophic(cmd), "{cmd}");
        }
    }

    #[test]
    fn precious_paths_are_the_root_a_folder_under_it_and_homes() {
        for p in ["/", "/*", "~", "~/", "$HOME", "${HOME}/", "/etc", "/home/me", "/Users/me/", "/var/home/me", "~me", "//", "/tmp/..", "/home/me/..", "~/..", "~/../them", "/a/b/../../*", "${HOME:?}", "${HOME%/}/"] {
            assert!(precious(p), "{p}");
        }
        for p in ["/tmp/build", "~/project", "/home/me/code", "./build", "build", "/Users/me/x/y", "/home/me/a/../b", "~/x/../y", "${HOMEBREW_PREFIX}"] {
            assert!(!precious(p), "{p}");
        }
    }
}
