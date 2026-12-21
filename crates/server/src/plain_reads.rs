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
//! - every file named is there and inside the chat's folders once links are followed, a relative one from where the
//!   command runs: the folder the step names, or else the chat's working folder. Each engine starts a command there;
//!   Claude's shell, which would stay where a `cd` left it, is told to come back after each command
//!   (`engine::claude`), or a link in a folder below could lead a read out unseen;
//! - the step asks for nothing more: not to leave the sandbox, nor to run in a place named in more than one way.
//!
//! `git`, `find` and everything else still ask: `git` can run hooks and helpers and `find` can run or delete.

use serde_json::Value;
use std::path::{Component, Path, PathBuf};

/// The folders a chat's agent works in: where it works, which a kept command rule is bound to, and every folder it
/// may read: that one and the folders beside it. A folder the owner has the bot keep as it is, is not among them for
/// that: it may lie anywhere, and was named to be protected.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Folders {
    pub work: PathBuf,
    pub reach: Vec<PathBuf>,
}

impl Folders {
    /// As the server sees them: its data folder may be given as a relative path, which means another place to an
    /// agent and cannot be written in a rule.
    pub fn new(work: &Path, beside: &[PathBuf]) -> Folders {
        let full = |p: &Path| std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
        let work = full(work);
        let reach = std::iter::once(work.clone()).chain(beside.iter().map(|p| full(p))).collect();
        Folders { work, reach }
    }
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
    // The pattern was given by an option, wherever it stands: then every plain word is a file, those before it too.
    let mut pattern_given = false;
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
            pattern_given |= word == "--files";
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
                    pattern_given |= c == 'e';
                    break;
                }
                if !reader.letters.contains(c) {
                    return None;
                }
            }
            continue;
        }
        files.push(word.clone());
    }
    match reader.first {
        First::Pattern if !pattern_given => {
            if files.is_empty() {
                return None;
            }
            files.remove(0);
        }
        // `sed` with no script, or without `-n`, would print or do something else.
        First::Script => {
            if !files.first().is_some_and(|script| prints_lines(script)) || !args.iter().any(|a| a == "-n") {
                return None;
            }
            files.remove(0);
        }
        _ => {}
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

/// Whether `written`, looked for from `cwd`, is there and inside `roots` (already followed) once links are followed.
fn inside(written: &str, cwd: &Path, roots: &[PathBuf]) -> bool {
    if written.is_empty() || Path::new(written).components().any(|c| matches!(c, Component::ParentDir)) {
        return false;
    }
    cwd.join(written).canonicalize().is_ok_and(|real| roots.iter().any(|r| real.starts_with(r)))
}

/// The fields a step may name the folder it runs in with, by engine.
const PLACES: &[&str] = &["cwd", "workdir", "workingDirectory", "working_directory", "directory", "dir"];

/// The programs a shell step runs, when all it does is read files inside `folders`; none when it may do more. `input`
/// is the step as the engine gave it.
pub fn programs_of(command: &str, input: &Value, folders: &Folders) -> Option<Vec<String>> {
    // A command given as a list was joined into one line, where its words can no longer be told apart.
    if input.get("command").is_some_and(|c| !c.is_string()) || input.get("dangerouslyDisableSandbox").is_some_and(|v| *v != Value::Bool(false)) {
        return None;
    }
    let mut places = PLACES.iter().filter_map(|key| input.get(key)).filter(|v| !v.is_null());
    let cwd = match (places.next(), places.next()) {
        (None, _) => None,
        (Some(Value::String(place)), None) => Some(Path::new(place)),
        _ => return None,
    };
    only_reads_inside(command, cwd, folders)
}

/// The programs `line` runs, when it only reads files inside `folders`. It runs in `cwd`, or else in the working folder.
fn only_reads_inside(line: &str, cwd: Option<&Path>, folders: &Folders) -> Option<Vec<String>> {
    if cfg!(windows) || line.chars().count() > 2000 {
        return None;
    }
    let roots: Vec<PathBuf> = folders.reach.iter().filter_map(|r| r.canonicalize().ok()).collect();
    let cwd = cwd.unwrap_or(&folders.work);
    if !cwd.is_absolute() {
        return None;
    }
    let cwd = cwd.canonicalize().ok().filter(|real| roots.iter().any(|r| real.starts_with(r)))?;
    // A shell started to run the line (`bash -lc '…'`, as one engine sends every command) runs what it is given.
    if let [(Join::Start, words)] = commands(line)?.as_slice()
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

/// [`only_reads_inside`] for the line a shell runs, with the folders and the place it runs in followed.
fn script_reads_inside(line: &str, mut cwd: PathBuf, roots: &[PathBuf]) -> Option<Vec<String>> {
    let commands = commands(line)?;
    let count = commands.len();
    let mut programs = vec![];
    for (i, (join, words)) in commands.iter().enumerate() {
        // zsh reads a word that starts with `=` as the path of the program it names.
        if words.iter().any(|w| w.starts_with('=')) {
            return None;
        }
        let (program, args) = words.split_first()?;
        programs.push(program.clone());
        if program == "cd" {
            // Only first, into one folder of the chat written whole, before what runs there; never in a pipe. A
            // relative folder could be found through `CDPATH`, and `-` is the folder before.
            let piped = *join == Join::Pipe || commands.get(i + 1).is_some_and(|(j, _)| *j == Join::Pipe);
            let [dir] = args else { return None };
            if i != 0 || piped || i + 1 == count || !Path::new(dir).is_absolute() || !inside(dir, &cwd, roots) {
                return None;
            }
            cwd = Path::new(dir).canonicalize().ok()?;
            continue;
        }
        let reader = READERS.iter().find(|r| r.name == program)?;
        if !named_files(reader, args)?.iter().all(|f| inside(f, &cwd, roots)) {
            return None;
        }
    }
    Some(programs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn folders(root: &Path) -> Folders {
        Folders::new(root, &[])
    }

    #[test]
    fn plain_reads_of_the_chats_files_pass() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir(root.join("src")).unwrap();
        std::fs::write(root.join("notes.md"), "x").unwrap();
        std::fs::write(root.join("src/a.rs"), "x").unwrap();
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
            "grep notes.md -e foo",
            "grep notes.md -n",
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
            assert!(only_reads_inside(line, None, &f).is_some(), "{line:?} only reads the chat's files");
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
            // The pattern stands after the file, or no pattern is needed: the first word is a file too.
            "grep /etc/passwd -e .",
            "grep -n /etc/passwd -e.",
            "rg /etc/passwd -e .",
            "rg /etc --files",
            "cat gone.md",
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
            assert!(only_reads_inside(line, None, &f).is_none(), "{line:?} must ask");
        }
    }

    #[test]
    fn a_link_out_of_the_folder_is_followed() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("secret"), "x").unwrap();
        std::fs::write(dir.path().join("notes.md"), "x").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(outside.path(), dir.path().join("out")).unwrap();
        let f = folders(dir.path());
        let through = dir.path().join("out").join("secret").display().to_string();
        assert!(only_reads_inside(&format!("cat {through}"), None, &f).is_none(), "an absolute path through a link out asks");
        assert!(only_reads_inside("cat out/secret", None, &f).is_none(), "so does a relative one");
        assert!(only_reads_inside("ls out", None, &f).is_none());
        // Where the command runs is known: a relative path is followed from there.
        assert!(only_reads_inside("cat out/secret", Some(dir.path()), &f).is_none());
        assert!(only_reads_inside("cat notes.md", Some(dir.path()), &f).is_some());
        // A command said to run outside the folders asks.
        assert!(only_reads_inside("ls", Some(outside.path()), &f).is_none());
    }

    #[test]
    fn a_folder_beside_the_working_one_is_read_too() {
        let work = tempfile::tempdir().unwrap();
        let beside = tempfile::tempdir().unwrap();
        std::fs::write(beside.path().join("a.txt"), "x").unwrap();
        let file = beside.path().join("a.txt").display().to_string();
        let only_work = folders(work.path());
        assert!(only_reads_inside(&format!("cat {file}"), None, &only_work).is_none());
        let both = Folders::new(work.path(), &[beside.path().to_path_buf()]);
        assert!(only_reads_inside(&format!("cat {file}"), None, &both).is_some());
        assert!(only_reads_inside(&format!("cd {} && cat a.txt", beside.path().display()), None, &both).is_some());
        assert!(only_reads_inside("cat x", None, &Folders::default()).is_none(), "no folders, nothing passes");
    }

    #[test]
    fn a_step_runs_where_it_says_and_a_link_is_followed_from_there() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("notes.md"), "x").unwrap();
        std::fs::write(outside.path().join("notes.md"), "x").unwrap();
        std::fs::create_dir(dir.path().join("src")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(outside.path(), dir.path().join("src/link")).unwrap();
        let f = folders(dir.path());
        let runs = |command: &str, input: Value| programs_of(command, &input, &f);
        assert_eq!(runs("cat notes.md | head -1", json!({ "command": "cat notes.md | head -1", "cwd": null })), Some(vec!["cat".into(), "head".into()]));
        // Every name an engine may give the place by.
        for key in PLACES {
            assert!(runs("cat notes.md", json!({ *key: outside.path() })).is_none(), "{key}");
            assert!(runs("cat notes.md", json!({ *key: dir.path() })).is_some(), "{key}");
        }
        assert!(runs("ls", json!({ "cwd": dir.path(), "workdir": outside.path() })).is_none(), "two places");
        assert!(runs("ls", json!({ "cwd": "src" })).is_none(), "a place from who knows where");
        assert!(runs("ls", json!({ "cwd": ["src"] })).is_none());
        // A link in a folder below is not there from the working folder, and is followed from its own.
        assert!(runs("cat link/notes.md", json!({})).is_none());
        assert!(runs("cat link/notes.md", json!({ "cwd": dir.path().join("src") })).is_none());
        assert!(runs(&format!("cd {} && cat link/notes.md", dir.path().join("src").display()), json!({})).is_none());
        assert!(runs("ls", json!({ "dangerouslyDisableSandbox": true })).is_none());
        assert!(runs("cat notes.md", json!({ "command": ["cat", "notes.md"] })).is_none());
    }

    #[test]
    fn folders_given_as_relative_paths_are_made_whole() {
        let f = Folders::new(Path::new("data/workspaces/b"), &[PathBuf::from("data/shared/p")]);
        assert!(f.work.is_absolute() && f.work.ends_with("data/workspaces/b"));
        assert!(f.reach.iter().all(|r| r.is_absolute()) && f.reach.len() == 2);
    }
}
