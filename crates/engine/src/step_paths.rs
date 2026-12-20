//! Which places a permission request of an agent names, and whether they are inside the folders its chat may use:
//! the check behind the answer an agent speaking the Agent Client Protocol gets (see [`crate::agents`]).

use crate::ChatSetup;
use serde_json::Value;
use std::path::{Component, Path, PathBuf};

/// Whether a permission request is for a step inside the bot's working folder or one of the `extra` folders it is
/// given beside it. It is refused when any path it names is outside them, when it is a request to change the agent's mode, and when it is the agent's own
/// outside-the-folder question (`external_directory`) with no path to show it is not. A request that names no path
/// is a command or a tool of the agent's, which runs in the working folder: the one thing this cannot see is a
/// command that names a path inside its own text.
pub fn allowed(workdir: &Path, extra: &[PathBuf], params: &Value) -> bool {
    let call = &params["toolCall"];
    if call["kind"].as_str() == Some("switch_mode") {
        return false;
    }
    let paths = request_paths(params);
    if paths.is_empty() && params.to_string().contains("external_directory") {
        return false;
    }
    paths.iter().all(|p| inside(workdir, workdir, p) || extra.iter().any(|dir| inside(workdir, dir, p)))
}

/// Whether a permission request of a chat that reaches the whole computer may be let through: anything but a change
/// of the agent's mode and a path in the server's data outside the chat's own folders (see [`crate::reach`]).
pub fn reaches(setup: &ChatSetup, params: &Value) -> bool {
    params.pointer("/toolCall/kind").and_then(Value::as_str) != Some("switch_mode") && crate::reach::ServerData::of(setup).is_none_or(|data| !data.closes_request(params))
}

/// Whether a request would change something in a folder the person keeps as it is: any step but one that only
/// looks, naming a path in such a folder (a command naming it by its place in the working folder too).
pub fn changes_locked(workdir: &Path, locked: &[PathBuf], params: &Value) -> bool {
    if locked.is_empty() || matches!(params.pointer("/toolCall/kind").and_then(Value::as_str), Some("read" | "search" | "fetch" | "think")) {
        return false;
    }
    if request_paths(params).iter().any(|p| locked.iter().any(|dir| inside(workdir, dir, p))) {
        return true;
    }
    let text = params.get("toolCall").map(Value::to_string).unwrap_or_default();
    locked.iter().any(|dir| crate::locked::named_in(workdir, dir, &text))
}

/// The paths a permission request names: the tool call's locations, the path-like fields of its input, and any
/// string anywhere in the request that is written as an absolute, home or parent path (an agent may put the paths it
/// asks about in a pattern or a list).
pub(crate) fn request_paths(params: &Value) -> Vec<String> {
    let call = &params["toolCall"];
    let mut out = vec![];
    for l in call["locations"].as_array().into_iter().flatten() {
        out.extend(l["path"].as_str().map(str::to_owned));
    }
    let input = &call["rawInput"];
    for key in ["path", "filePath", "file_path", "filepath", "directory", "dir", "cwd", "workdir", "workingDirectory", "parentDir"] {
        out.extend(input[key].as_str().filter(|p| !p.is_empty()).map(str::to_owned));
    }
    fn leaves(v: &Value, depth: usize, out: &mut Vec<String>) {
        match v {
            Value::String(s) if path_like(s) => out.push(s.clone()),
            Value::Array(a) if depth < 8 => a.iter().for_each(|x| leaves(x, depth + 1, out)),
            // Text to run, match or write is not a place: a command names no path this can see (see `allowed`), and a
            // pattern to search for or a file's new content may start with `/` without being one.
            Value::Object(m) if depth < 8 => m.iter().filter(|(k, _)| !FREE_TEXT.contains(&k.as_str())).for_each(|(_, x)| leaves(x, depth + 1, out)),
            _ => {}
        }
    }
    leaves(input, 0, &mut out);
    for key in ["patterns", "paths", "metadata"] {
        leaves(&params[key], 0, &mut out);
    }
    out.sort();
    out.dedup();
    out
}

/// The fields of a tool's input that hold text to run, search for or write, not a place.
const FREE_TEXT: &[&str] =
    &["command", "cmd", "content", "text", "new_string", "old_string", "newString", "oldString", "description", "prompt", "query", "regex", "replacement"];

/// Whether a string found in a request is written as a place: from home, from the parent folder, or from the root when
/// its first part is there (`/etc/x`, `/Users/ada`), as every place on this computer is. A route or a pattern written
/// from the root (`/api/v1/users`, `/foo|bar/`) names no folder that is there, so it is no place.
fn path_like(s: &str) -> bool {
    if s.starts_with('~') || s.starts_with("../") || s == ".." {
        return true;
    }
    s.strip_prefix('/').is_some_and(|rest| {
        let first = rest.split('/').next().unwrap_or_default();
        first.is_empty() || Path::new("/").join(first).symlink_metadata().is_ok()
    })
}

/// Whether `path` (relative to the working folder when it is not absolute) is `folder` or inside it, with
/// `..` and links resolved as far as the path exists.
pub(crate) fn inside(workdir: &Path, folder: &Path, path: &str) -> bool {
    let base = resolve(folder);
    let p = match (path.strip_prefix('~'), crate::platform::home()) {
        (None, _) => PathBuf::from(path),
        // With no home known here the agent still finds one of its own: what `~` names is not known, so not the folder.
        (Some(_), None) => return false,
        (Some(""), Some(home)) => home,
        (Some(rest), Some(home)) if rest.starts_with('/') => home.join(rest.trim_start_matches('/')),
        // `~name` is another user's home: not the folder.
        (Some(_), Some(_)) => return false,
    };
    let full = if p.is_absolute() { p } else { workdir.join(p) };
    resolve(&full).starts_with(base)
}

/// The path with `.` and `..` taken out and its links followed, in order: a link is followed before a `..` after it
/// is applied, so `link/../x` is read where the link really goes (`ln -s / link` makes it `/x`), not as `x` beside it.
fn resolve(path: &Path) -> PathBuf {
    let mut real = PathBuf::new();
    for c in path.components() {
        match c {
            Component::ParentDir => {
                real.pop();
            }
            Component::CurDir => {}
            other => {
                real.push(other);
                // A part that does not exist is no link, and is kept as written.
                if let Ok(r) = real.canonicalize() {
                    real = r;
                }
            }
        }
    }
    real
}
