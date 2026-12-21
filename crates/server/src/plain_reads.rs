//! Shell commands that only read the chat's own files, which a bot that asks first runs without a card. Reading a file
//! of its working folder through the shell (`cat notes.md`, `ls -la`, `grep -rn todo src | head -20`) is what the
//! agent's own read tools already do unasked there, and a card for each made "ask first" a stream of cards for nothing.
//!
//! What counts is narrow on purpose, and anything this module cannot read for certain asks as before:
//! - each command is one of a few readers ([`READERS`]), named bare, with options from its own short list only: none
//!   that follows links out of a folder (`grep -R`, `rg -L`), runs a program (`rg --pre`, `rg -z`), follows a file
//!   forever (`tail -f`), reads a list of names or patterns from a file (`grep -f`, `wc --files0-from`) or writes
//!   (`sed -i`, `sort -o`); `sed` only prints lines (`sed -n '1,20p'`);
//! - commands are joined by `&&`, `;` or `|` and nothing else; `cd` into a folder of the chat, written whole, may come
//!   first; the line may be handed to a shell whole (`bash -lc '…'`);
//! - every word is plain or quoted whole: no variable, substitution, glob, `~`, brace, backslash, history mark,
//!   variable set for the command, or redirection but the output joined or dropped (`2>&1`, `2>/dev/null`);
//! - every file named is inside the chat's folders: an absolute path once links are followed (one that does not exist
//!   is taken as written), a relative one without `..`. Where the engine says where the command runs, a relative
//!   path is followed from there. Where it does not, the agent's shell is still inside its working folders (the CLI
//!   brings it back when a command leaves them), and the path is followed from each folder, so a link there that leads
//!   out asks; a link in a folder below, where the shell may have gone with `cd`, is not seen, and the walls around
//!   a bot that works in its own folders are what hold that read.
//!
//! `git`, `find` and everything else still ask: `git` can run hooks and helpers and `find` can run or delete.

use std::path::{Component, Path, PathBuf};

/// The folders a chat's agent works in: where it works, which a kept command rule is bound to, and every folder it
/// may read (that one, the folders beside it and those it keeps as they are).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Folders {
    pub work: PathBuf,
    pub reach: Vec<PathBuf>,
}

/// What stands first among a reader's words that are not options.
#[derive(Clone, Copy, PartialEq)]
enum First {
    /// Only files.
    Paths,
    /// A pattern, then files (unless `-e` gave the pattern).
    Pattern,
    /// A `sed` script that only prints lines, then files.
    Script,
    /// Words that are not files at all (`echo`).
    Words,
}

/// A program that only reads what it is given, with the options that keep it so.
struct Reader {
    name: &'static str,
    /// One-letter options, which may be joined (`-la`).
    letters: &'static str,
    /// One-letter options that take a value, joined (`-n20`) or as the next word.
    valued: &'static str,
    /// Long options, exactly as written.
    long: &'static [&'static str],
    first: First,
    /// The most files it may name: `uniq` would write to a second.
    most: usize,
    /// `head -20`: a number alone is an option.
    number: bool,
}

const fn reader(name: &'static str, letters: &'static str, valued: &'static str, first: First) -> Reader {
    Reader { name, letters, valued, long: &[], first, most: usize::MAX, number: false }
}

const READERS: &[Reader] = &[
    reader("cat", "nbsvAET", "", First::Paths),
    Reader { number: true, ..reader("head", "qv", "nc", First::Paths) },
    Reader { number: true, ..reader("tail", "qv", "nc", First::Paths) },
    reader("wc", "lwcmL", "", First::Paths),
    reader("ls", "laAhRt1SrdFpGicU", "", First::Paths),
    reader("file", "bLi", "", First::Paths),
    reader("stat", "L", "", First::Paths),
    reader("du", "shkac", "d", First::Paths),
    reader("tree", "adfFC", "L", First::Paths),
    Reader { long: &["--color=never"], ..reader("grep", "nilcvwxHhEFsoqLrI", "ABCme", First::Pattern) },
    Reader {
        long: &["--color=never", "--no-heading", "--hidden", "--files", "--line-number", "--ignore-case", "--count", "--files-with-matches"],
        ..reader("rg", "nilcvwxHhFsSoNI", "ABCmgte", First::Pattern)
    },
    reader("sed", "n", "", First::Script),
    reader("sort", "nrufhbV", "kt", First::Paths),
    Reader { most: 1, ..reader("uniq", "cdui", "", First::Paths) },
    reader("cut", "s", "dfcb", First::Paths),
    Reader { most: 0, ..reader("pwd", "", "", First::Paths) },
    Reader { most: 0, ..reader("whoami", "", "", First::Paths) },
    reader("echo", "", "", First::Words),
];

/// How two commands of a line are joined.
#[derive(Clone, Copy, PartialEq)]
enum Join {
    Start,
    And,
    Then,
    Pipe,
}

/// Output joined or dropped, which sends nothing into a file.
const HARMLESS: &[&str] = &["2>&1", "2>/dev/null", ">/dev/null", "&>/dev/null", "1>/dev/null"];

/// The commands of a line, each as its words with what joins it to the one before; none when the line does more than
/// run commands one after another (see the module's notes).
fn commands(line: &str) -> Option<Vec<(Join, Vec<String>)>> {
    let mut out: Vec<(Join, Vec<String>)> = vec![];
    let mut words: Vec<String> = vec![];
    let mut word = String::new();
    // A word was started, though it may be empty (`''`).
    let mut started = false;
    let mut join = Join::Start;
    let mut chars = line.char_indices().peekable();
    let end_word = |words: &mut Vec<String>, word: &mut String, started: &mut bool| {
        if *started {
            words.push(std::mem::take(word));
            *started = false;
        }
    };
    while let Some((at, c)) = chars.next() {
        match c {
            '\'' => {
                started = true;
                loop {
                    match chars.next() {
                        Some((_, '\'')) => break,
                        Some((_, ch)) => word.push(ch),
                        None => return None,
                    }
                }
            }
            '"' => {
                started = true;
                loop {
                    match chars.next() {
                        Some((_, '"')) => break,
                        // The shell still expands these inside double quotes.
                        Some((_, '$' | '`' | '\\' | '!')) | None => return None,
                        Some((_, ch)) => word.push(ch),
                    }
                }
            }
            ' ' | '\t' => end_word(&mut words, &mut word, &mut started),
            '&' | '|' | ';' | '>' | '1' | '2' if !started => {
                // A harmless redirection stands alone as a word.
                let rest = line.get(at..).unwrap_or_default();
                if let Some(r) = HARMLESS.iter().find(|r| rest.starts_with(**r) && rest.get(r.len()..).is_some_and(|after| after.is_empty() || after.starts_with([' ', '\t', ';', '|', '&']))) {
                    for _ in 1..r.chars().count() {
                        chars.next();
                    }
                    continue;
                }
                let next = match c {
                    '&' if chars.peek().is_some_and(|(_, n)| *n == '&') => {
                        chars.next();
                        Join::And
                    }
                    '|' if chars.peek().is_none_or(|(_, n)| *n != '|' && *n != '&') => Join::Pipe,
                    ';' => Join::Then,
                    '1' | '2' => {
                        word.push(c);
                        started = true;
                        continue;
                    }
                    _ => return None,
                };
                if words.is_empty() {
                    return None;
                }
                out.push((join, std::mem::take(&mut words)));
                join = next;
            }
            '&' | '|' | ';' => {
                end_word(&mut words, &mut word, &mut started);
                // Handled above once the word is ended: go round again on this character.
                let rest = line.get(at..).unwrap_or_default();
                return commands_after(out, words, join, rest);
            }
            c if c.is_ascii_alphanumeric() || "._/+@%:,=-".contains(c) => {
                word.push(c);
                started = true;
            }
            // Anything else the shell reads in a plain word: `$`, a backtick, a glob, `~`, a brace, a backslash, a
            // redirection, a group, a comment, a history mark, a new line.
            _ => return None,
        }
    }
    end_word(&mut words, &mut word, &mut started);
    if words.is_empty() {
        return None;
    }
    out.push((join, words));
    Some(out)
}

/// Goes on reading `rest`, which starts with a joining mark right after a word, with what was read before it.
fn commands_after(mut out: Vec<(Join, Vec<String>)>, words: Vec<String>, join: Join, rest: &str) -> Option<Vec<(Join, Vec<String>)>> {
    let (next, tail) = if let Some(t) = rest.strip_prefix("&&") {
        (Join::And, t)
    } else if let Some(t) = rest.strip_prefix(';') {
        (Join::Then, t)
    } else if let Some(t) = rest.strip_prefix('|').filter(|t| !t.starts_with(['|', '&'])) {
        (Join::Pipe, t)
    } else {
        return None;
    };
    if words.is_empty() {
        return None;
    }
    out.push((join, words));
    let mut more = commands(tail)?;
    if let Some(first) = more.first_mut() {
        first.0 = next;
    }
    out.extend(more);
    Some(out)
}

/// The words of a reader's command that name files, or none when it may do more than read them.
fn named_files(reader: &Reader, args: &[String]) -> Option<Vec<String>> {
    let mut files = vec![];
    let mut first_taken = reader.first == First::Paths;
    let mut options_end = false;
    let mut at = 0;
    while let Some(word) = args.get(at) {
        at += 1;
        if reader.first == First::Words {
            continue;
        }
        if !options_end && word == "--" {
            options_end = true;
            continue;
        }
        if !options_end && word.starts_with("--") {
            if !reader.long.contains(&word.as_str()) {
                return None;
            }
            // Listing files takes no pattern.
            if word == "--files" {
                first_taken = true;
            }
            continue;
        }
        if !options_end && word.starts_with('-') && word.len() > 1 {
            let letters = word.get(1..).unwrap_or_default();
            if reader.number && letters.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            for (i, c) in letters.char_indices() {
                if reader.valued.contains(c) {
                    // The rest of the word is the value, or the next word is.
                    if letters.get(i + c.len_utf8()..).is_none_or(str::is_empty) {
                        args.get(at)?;
                        at += 1;
                    }
                    if c == 'e' {
                        first_taken = true;
                    }
                    break;
                }
                if !reader.letters.contains(c) {
                    return None;
                }
            }
            continue;
        }
        if !first_taken {
            first_taken = true;
            if reader.first == First::Script && !prints_lines(word) {
                return None;
            }
            continue;
        }
        files.push(word.clone());
    }
    // `sed` with no script, or with the lines it prints not asked for (`-n`), would print or do something else.
    if reader.first == First::Script && (!first_taken || !args.iter().any(|a| a == "-n")) {
        return None;
    }
    (files.len() <= reader.most).then_some(files)
}

/// Whether a `sed` script only prints lines by number: `5p`, `1,20p`, `10,$p`, `$p`.
fn prints_lines(script: &str) -> bool {
    let Some(range) = script.strip_suffix('p') else { return false };
    let line = |s: &str| s == "$" || (!s.is_empty() && s.chars().all(|c| c.is_ascii_digit()));
    match range.split_once(',') {
        Some((from, to)) => line(from) && line(to),
        None => line(range),
    }
}

/// Whether `written` is a file inside `roots` (already followed), looked for from `cwd` when it is relative and the
/// folder the command runs in is known.
fn inside(written: &str, cwd: Option<&Path>, roots: &[PathBuf]) -> bool {
    let path = Path::new(written);
    if written.is_empty() || path.components().any(|c| matches!(c, Component::ParentDir)) {
        return false;
    }
    let full = match (path.is_absolute(), cwd) {
        (true, _) => path.to_path_buf(),
        (false, Some(cwd)) => cwd.join(path),
        // Where the agent's shell is, inside its folders, is not known: a relative path without `..` stays there,
        // unless a link on its way leads out, which is looked for from each folder.
        (false, None) => {
            return roots.iter().all(|r| r.join(path).canonicalize().map_or(true, |real| roots.iter().any(|x| real.starts_with(x))));
        }
    };
    let real = full.canonicalize().unwrap_or(full);
    roots.iter().any(|r| real.starts_with(r))
}

/// Whether `line` only reads files inside `folders`. `cwd` is where it runs, when the engine says so.
pub fn only_reads_inside(line: &str, cwd: Option<&Path>, folders: &Folders) -> bool {
    if cfg!(windows) || line.chars().count() > 2000 {
        return false;
    }
    let roots: Vec<PathBuf> = folders.reach.iter().filter_map(|r| r.canonicalize().ok()).collect();
    if roots.is_empty() {
        return false;
    }
    let Some(commands) = commands(line) else { return false };
    let cwd: Option<PathBuf> = match cwd {
        Some(c) => match c.canonicalize() {
            Ok(real) if roots.iter().any(|r| real.starts_with(r)) => Some(real),
            _ => return false,
        },
        None => None,
    };
    // A shell started to run the line (`bash -lc '…'`, as one engine sends every command) runs what it is given.
    if let [(Join::Start, words)] = commands.as_slice()
        && let [shell, flag, script] = words.as_slice()
        && WRAPPING_SHELLS.contains(&shell.as_str())
        && matches!(flag.as_str(), "-c" | "-lc")
    {
        return script_reads_inside(script, cwd, &roots);
    }
    script_reads_inside(line, cwd, &roots)
}

/// The shells an engine may wrap a command in, by the names it gives them.
const WRAPPING_SHELLS: &[&str] = &["bash", "zsh", "sh", "/bin/bash", "/bin/zsh", "/bin/sh", "/usr/bin/bash", "/usr/bin/zsh", "/usr/bin/sh"];

/// [`only_reads_inside`] for the line a shell runs, with the folders followed and the place it runs in, when known.
fn script_reads_inside(line: &str, mut cwd: Option<PathBuf>, roots: &[PathBuf]) -> bool {
    let Some(commands) = commands(line) else { return false };
    let count = commands.len();
    for (i, (join, words)) in commands.iter().enumerate() {
        // zsh reads a word that starts with `=` as the path of the program it names.
        if words.iter().any(|w| w.starts_with('=')) {
            return false;
        }
        let Some((program, args)) = words.split_first() else { return false };
        if program == "cd" {
            // Only first, into one folder of the chat written whole, before what runs there; never in a pipe. A
            // relative folder could be found through `CDPATH`, and `-` is the folder before.
            let piped = *join == Join::Pipe || commands.get(i + 1).is_some_and(|(j, _)| *j == Join::Pipe);
            let [dir] = args else { return false };
            if i != 0 || piped || i + 1 == count || !Path::new(dir).is_absolute() || !inside(dir, None, roots) {
                return false;
            }
            let Ok(real) = Path::new(dir).canonicalize() else { return false };
            cwd = Some(real);
            continue;
        }
        let Some(reader) = READERS.iter().find(|r| r.name == program) else { return false };
        let Some(files) = named_files(reader, args) else { return false };
        if !files.iter().all(|f| inside(f, cwd.as_deref(), roots)) {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folders(root: &Path) -> Folders {
        Folders { work: root.to_path_buf(), reach: vec![root.to_path_buf()] }
    }

    #[test]
    fn plain_reads_of_the_chats_files_pass() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir(root.join("src")).unwrap();
        std::fs::write(root.join("notes.md"), "x").unwrap();
        let f = folders(root);
        let full = root.join("notes.md").display().to_string();
        for line in [
            "ls",
            "ls -la",
            "ls -la src",
            "cat notes.md",
            &format!("cat {full}"),
            &format!("cat '{full}'"),
            "head -20 notes.md",
            "head -n 5 notes.md",
            "tail -n20 notes.md",
            "wc -l notes.md src/a.rs",
            "grep -rn todo src",
            "grep -n 'a|b' notes.md | head -3",
            "grep -e foo -n notes.md",
            "rg -n --no-heading 'fn main' src",
            "rg --files src",
            "sed -n '1,20p' notes.md",
            "sed -n 5p notes.md",
            "bash -lc 'ls -la'",
            "/bin/zsh -c 'cat notes.md | head -3'",
            "cat notes.md 2>/dev/null | sort | uniq -c",
            "cat notes.md 2>&1 | head",
            "pwd; ls",
            "echo done",
            "cut -d , -f 1 notes.md",
        ] {
            assert!(only_reads_inside(line, None, &f), "{line:?} only reads the chat's files");
        }
    }

    #[test]
    fn anything_more_asks() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join("notes.md"), "x").unwrap();
        let f = folders(root);
        for line in [
            "cat /etc/passwd",
            "cat ../notes.md",
            "cat ~/.ssh/id_rsa",
            "cat $HOME/x",
            "cat \"$HOME/x\"",
            "cat `echo x`",
            "cat $(echo x)",
            "cat *.md",
            "cat notes.md > copy.md",
            "cat notes.md >> copy.md",
            "cat < notes.md",
            "cat notes.md || rm notes.md",
            "cat notes.md & rm notes.md",
            "cat notes.md && rm notes.md",
            "ls; rm notes.md",
            "LD_PRELOAD=./x.so cat notes.md",
            "/bin/cat notes.md",
            "./cat notes.md",
            "grep -R x .",
            "grep -f patterns.txt notes.md",
            "rg --pre ./x pattern",
            "rg -L x",
            "rg -z x",
            "tail -f notes.md",
            "sed -i 's/a/b/' notes.md",
            "sed 's/a/b/' notes.md",
            "sed -n '1,2p;w out' notes.md",
            "sed -n 1,2w notes.md",
            "sort -o out notes.md",
            "uniq notes.md out.md",
            "wc --files0-from=list",
            "find . -name x",
            "git status",
            "git log",
            "cd /etc && cat passwd",
            "cd ..",
            "ls | cd src",
            "cd src",
            "cd src && ls -la",
            "cd - && ls",
            "cat =ls",
            "bash -lc 'cat /etc/passwd'",
            "bash -c 'ls' extra",
            "bash -i 'ls'",
            "ls && bash -lc 'ls'",
            "ls {a,b}",
            "cat notes.md # comment",
            "cat notes.md\nrm notes.md",
            "cat 'unclosed",
            "echo \"a!b\"",
            "cat a\\ b",
            "",
            "ls |",
            "| ls",
        ] {
            assert!(!only_reads_inside(line, None, &f), "{line:?} must ask");
        }
    }

    #[test]
    fn a_link_out_of_the_folder_is_followed() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("secret"), "x").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(outside.path(), dir.path().join("out")).unwrap();
        let f = folders(dir.path());
        let through = dir.path().join("out").join("secret").display().to_string();
        assert!(!only_reads_inside(&format!("cat {through}"), None, &f), "an absolute path through a link out asks");
        assert!(!only_reads_inside("cat out/secret", None, &f), "so does a relative one");
        assert!(!only_reads_inside("ls out", None, &f));
        // Where the command runs is known: a relative path is followed from there.
        assert!(!only_reads_inside("cat out/secret", Some(dir.path()), &f));
        assert!(only_reads_inside("cat notes.md", Some(dir.path()), &f));
        // A command said to run outside the folders asks.
        assert!(!only_reads_inside("ls", Some(outside.path()), &f));
    }

    #[test]
    fn a_folder_beside_the_working_one_is_read_too() {
        let work = tempfile::tempdir().unwrap();
        let beside = tempfile::tempdir().unwrap();
        std::fs::write(beside.path().join("a.txt"), "x").unwrap();
        let file = beside.path().join("a.txt").display().to_string();
        let only_work = folders(work.path());
        assert!(!only_reads_inside(&format!("cat {file}"), None, &only_work));
        let both = Folders { work: work.path().to_path_buf(), reach: vec![work.path().to_path_buf(), beside.path().to_path_buf()] };
        assert!(only_reads_inside(&format!("cat {file}"), None, &both));
        assert!(only_reads_inside(&format!("cd {} && cat a.txt", beside.path().display()), None, &both));
        assert!(!only_reads_inside("cat x", None, &Folders::default()), "no folders, nothing passes");
    }
}
