//! Settings › Import's "From other assistants": the skills and MCP servers set up in Claude Code, Codex, Cursor and
//! Gemini CLI on this computer, read from those programs' own files when the person asks, and brought over one by one:
//! a skill to the bot they pick, a server as a connection of theirs.
//!
//! A server those programs start as a command on this computer stays here, since the bots' server may be another
//! machine; so does a key the files only name by its environment variable. Only a skill's `SKILL.md` comes over, not
//! the files beside it, and a skill is not written over one of the same name the bot already has.

pub mod transfer;

use std::path::Path;

use rune::{El, Tx};
use serde_json::Value;
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::Host;
use crate::panels::Loaded;
use crate::settings::{card, empty, item};
use crate::text::t;

/// The most of a skill's text and of its description brought over, as the server takes them.
const SKILL_MAX: usize = 100_000;
const DESCRIPTION_MAX: usize = 300;

#[derive(Clone, Debug, PartialEq)]
pub struct FoundSkill {
    /// The program it was found in.
    pub from: &'static str,
    pub name: String,
    pub description: String,
    pub body: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FoundServer {
    pub from: &'static str,
    pub name: String,
    /// Its address, for one reached over the network.
    pub url: Option<String>,
    pub headers: Vec<(String, String)>,
    /// A header's value names an environment variable instead of holding the key.
    pub hidden_key: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub skills: Vec<FoundSkill>,
    pub servers: Vec<FoundServer>,
}

/// What the person's assistants have set up under `home`.
pub fn look(home: &Path) -> Found {
    let mut found = Found::default();
    found.skills.extend(skills_in(&home.join(".claude/skills"), "Claude Code"));
    found.skills.extend(skills_in(&home.join(".codex/skills"), "Codex"));
    let json = |path: &str| std::fs::read_to_string(home.join(path)).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
    if let Some(v) = json(".claude.json") {
        found.servers.extend(servers_of_json(&v, "Claude Code"));
    }
    if let Some(v) = json(".cursor/mcp.json") {
        found.servers.extend(servers_of_json(&v, "Cursor"));
    }
    if let Some(v) = json(".gemini/settings.json") {
        found.servers.extend(servers_of_json(&v, "Gemini CLI"));
    }
    if let Ok(text) = std::fs::read_to_string(home.join(".codex/config.toml")) {
        found.servers.extend(servers_of_codex(&text));
    }
    found
}

fn skills_in(dir: &Path, from: &'static str) -> Vec<FoundSkill> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<FoundSkill> = entries
        .flatten()
        .filter_map(|e| {
            let folder = e.file_name().to_string_lossy().into_owned();
            let text = std::fs::read_to_string(e.path().join("SKILL.md")).ok()?;
            skill_of(&text, &folder, from)
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// A skill from its `SKILL.md`: the `name` and `description` of its front matter, and the text after it.
fn skill_of(text: &str, folder: &str, from: &'static str) -> Option<FoundSkill> {
    let text = text.trim_start_matches('\u{feff}');
    let (head, body) = match text.strip_prefix("---") {
        Some(rest) => match rest.find("\n---") {
            Some(end) => (&rest[..end], rest[end + 4..].trim_start_matches(['-', '\r', '\n'])),
            None => ("", text),
        },
        None => ("", text),
    };
    let field = |key: &str| {
        head.lines().find_map(|l| l.trim().strip_prefix(key).and_then(|r| r.trim_start().strip_prefix(':')).map(|v| v.trim().trim_matches(['"', '\'']).to_owned()))
    };
    let name = folder_name(&field("name").filter(|n| !n.is_empty()).unwrap_or_else(|| folder.to_owned()))?;
    let body = body.trim();
    if body.is_empty() || body.len() > SKILL_MAX {
        return None;
    }
    // The server wants a line saying when to use it; a skill written without one is told by its first words.
    let description = field("description").filter(|d| !d.is_empty()).unwrap_or_else(|| {
        let first = body.lines().map(|l| l.trim().trim_start_matches('#').trim()).find(|l| !l.is_empty()).unwrap_or(&name);
        first.chars().take(DESCRIPTION_MAX).collect()
    });
    Some(FoundSkill { from, name, description: description.chars().take(DESCRIPTION_MAX).collect(), body: body.to_owned() })
}

/// A skill's name as the server keeps it: lowercase letters and digits joined by single hyphens, 64 at most.
fn folder_name(given: &str) -> Option<String> {
    let mut out = String::new();
    // The accented Latin letters a name is most often written with keep their base letter, as the server's own
    // folding does; any other letter becomes a hyphen.
    let base = |c: char| match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'è' | 'é' | 'ê' | 'ë' => 'e',
        'ğ' => 'g',
        'ı' | 'ì' | 'í' | 'î' | 'ï' => 'i',
        'ñ' | 'ń' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o',
        'ş' | 'ś' | 'š' => 's',
        'ù' | 'ú' | 'û' | 'ü' => 'u',
        'ý' | 'ÿ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        other => other,
    };
    for c in given.chars().flat_map(char::to_lowercase).map(base) {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let out: String = out.trim_end_matches('-').chars().take(64).collect();
    let out = out.trim_end_matches('-').to_owned();
    (!out.is_empty()).then_some(out)
}

/// The servers of an `mcpServers` object, as Claude Code, Cursor and Gemini CLI write it.
fn servers_of_json(v: &Value, from: &'static str) -> Vec<FoundServer> {
    let Some(servers) = v.get("mcpServers").and_then(Value::as_object) else { return Vec::new() };
    servers
        .iter()
        .map(|(name, s)| {
            let url = ["url", "httpUrl", "serverUrl"].iter().find_map(|k| s.get(*k).and_then(Value::as_str)).map(str::to_owned).filter(|u| u.starts_with("https://") || u.starts_with("http://"));
            let headers: Vec<(String, String)> =
                s.get("headers").and_then(Value::as_object).into_iter().flatten().filter_map(|(k, v)| v.as_str().map(|v| (k.clone(), v.to_owned()))).collect();
            let hidden_key = headers.iter().any(|(_, v)| v.contains("${") || v.starts_with('$'));
            FoundServer { from, name: name.clone(), url, headers, hidden_key }
        })
        .collect()
}

/// The servers of Codex's `config.toml`: each `[mcp_servers.<name>]` table, with its `url` when it has one. Read line
/// by line; a server written another way is passed over.
fn servers_of_codex(text: &str) -> Vec<FoundServer> {
    let mut out: Vec<FoundServer> = Vec::new();
    for line in text.lines().map(str::trim) {
        if let Some(table) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            let name = table.strip_prefix("mcp_servers.").filter(|n| !n.contains('.')).map(|n| n.trim_matches('"').to_owned()).unwrap_or_default();
            // Any other table, a server's environment among them, gets a nameless place, so its keys are not taken
            // as a server's.
            out.push(FoundServer { from: "Codex", name, url: None, headers: Vec::new(), hidden_key: false });
            continue;
        }
        let Some(last) = out.last_mut() else { continue };
        if let Some((key, value)) = line.split_once('=') {
            let value = value.trim().trim_matches('"');
            match key.trim() {
                "url" if value.starts_with("https://") || value.starts_with("http://") => last.url = Some(value.to_owned()),
                "bearer_token_env_var" => last.hidden_key = true,
                _ => {}
            }
        }
    }
    out.retain(|s| !s.name.is_empty());
    out
}

pub(crate) fn card_of(s: &Host, p: &Pal) -> El {
    let f = &s.settings;
    let look = button(p, "assistants-look", t!("assistant_import_look"), Variant::Neutral, None, true).on_press(|s: &mut Host| s.look_for_assistants());
    let mut rows = vec![item(p, "assistants-start", None, t!("assistant_import_where"), None, vec![look])];
    let Some(found) = &f.assistants else {
        return card(p, "assistants", Some(t!("assistant_import_title")), Some(t!("assistant_import_hint").into()), rows);
    };
    if found.skills.is_empty() && found.servers.is_empty() {
        rows.push(empty(p, "assistants-none", t!("assistant_import_none")));
    }
    let bots: Vec<(String, String)> = s.store.bots().iter().filter(|b| b.archived != Some(true) && s.can_change(b)).map(|b| (b.id.clone(), b.name.clone())).collect();
    for (i, skill) in found.skills.iter().enumerate() {
        let key = format!("assistants-skill-{i}");
        let mut hint = t!("assistant_import_from", from = skill.from);
        if !skill.description.is_empty() {
            hint = format!("{hint} · {}", skill.description);
        }
        let mut controls = Vec::new();
        if !bots.is_empty() {
            let (menu_key, names, skill) = (format!("{key}-add"), bots.clone(), skill.clone());
            controls.push(button(p, &menu_key, t!("assistant_import_skill_add"), Variant::Ghost, None, true).on_press(move |_: &mut Host, tx: &mut Tx| {
                let mut menu = rune::PopupMenu::new();
                for (id, name) in &names {
                    menu = menu.item(rune::PopupItem::new(id.clone(), name.clone()));
                }
                let (names, skill) = (names.clone(), skill.clone());
                tx.popup_menu(menu, menu_key.clone(), move |s: &mut Host, picked, _| {
                    if let Some((bot, bot_name)) = picked.and_then(|id| names.iter().find(|(b, _)| b == id)) {
                        s.bring_skill(skill.clone(), bot.clone(), bot_name.clone());
                    }
                });
            }));
        }
        rows.push(item(p, &key, None, skill.name.clone(), Some(hint), controls));
    }
    for (i, server) in found.servers.iter().enumerate() {
        let key = format!("assistants-server-{i}");
        let from = t!("assistant_import_from", from = server.from);
        let (hint, controls) = match &server.url {
            None => (format!("{from} · {}", t!("assistant_import_local")), Vec::new()),
            Some(url) if server.hidden_key => (format!("{from} · {url} · {}", t!("assistant_import_hidden_key")), Vec::new()),
            Some(url) => {
                let server = server.clone();
                let add = button(p, &format!("{key}-add"), t!("assistant_import_server_add"), Variant::Ghost, None, true).on_press(move |s: &mut Host| s.bring_server(server.clone()));
                (format!("{from} · {url}"), vec![add])
            }
        };
        rows.push(item(p, &key, None, server.name.clone(), Some(hint), controls));
    }
    card(p, "assistants", Some(t!("assistant_import_title")), Some(t!("assistant_import_hint").into()), rows)
}

impl Host {
    fn look_for_assistants(&self) {
        let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE").filter(|_| cfg!(windows)));
        self.act(async move {
            let Some(home) = home else { return Ok(Loaded::Assistants(Found::default())) };
            let found = tokio::task::spawn_blocking(move || look(Path::new(&home))).await?;
            Ok(Loaded::Assistants(found))
        });
    }

    pub(crate) fn assistants_found(&mut self, found: Found) {
        self.settings.assistants = Some(found);
    }

    fn bring_skill(&self, skill: FoundSkill, bot: String, bot_name: String) {
        let api = self.api.clone();
        self.act(async move {
            if api.skills(&bot).await?.iter().any(|s| s.name == skill.name) {
                return Ok(Loaded::Said(t!("skills_copy_exists", name = skill.name, bot = bot_name)));
            }
            api.put_skill(&bot, &skill.name, &skill.description, &skill.body).await?;
            Ok(Loaded::Said(t!("skills_copied", name = skill.name, bot = bot_name)))
        });
    }

    fn bring_server(&self, server: FoundServer) {
        let Some(url) = server.url.clone() else { return };
        // A bearer token in the headers is the connection's token; the other headers go as they are.
        let token = server.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("authorization")).and_then(|(_, v)| v.strip_prefix("Bearer ").map(str::to_owned));
        let headers = server
            .headers
            .iter()
            .filter(|(k, _)| token.is_none() || !k.eq_ignore_ascii_case("authorization"))
            .map(|(k, v)| protocol::RequestHeader { name: k.clone(), value: v.clone() })
            .collect();
        let new = protocol::NewConnection {
            name: Some(server.name.clone()),
            url: Some(url),
            auth: if token.is_some() { protocol::ConnectionAuth::Token } else { protocol::ConnectionAuth::None },
            token,
            headers,
            ..Default::default()
        };
        let api = self.api.clone();
        self.act(async move {
            let made = api.new_connection(&new).await?;
            Ok(Loaded::Said(t!("assistant_import_server_added", name = made.name)))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_skill_is_read_from_its_front_matter_and_text() {
        let s = skill_of("---\nname: Weekly Report\ndescription: \"Writes the weekly report\"\n---\n\n# Steps\nRead the board.\n", "weekly", "Claude Code").unwrap();
        assert_eq!((s.name.as_str(), s.description.as_str(), s.body.as_str()), ("weekly-report", "Writes the weekly report", "# Steps\nRead the board."));
        let s = skill_of("# Plain one\nJust do it.", "plain_one", "Codex").unwrap();
        assert_eq!((s.name.as_str(), s.description.as_str()), ("plain-one", "Plain one"));
        assert_eq!(folder_name("Çok  Güzel__Rapor!"), Some("cok-guzel-rapor".to_owned()));
        assert!(skill_of("---\nname: x\n---\n", "x", "Codex").is_none(), "a skill with no text is passed over");
    }

    #[test]
    fn servers_are_read_from_each_programs_file_and_only_the_networked_ones_can_come() {
        let v = serde_json::json!({ "mcpServers": {
            "docs": { "type": "http", "url": "https://docs.example.com/mcp", "headers": { "Authorization": "Bearer abc" } },
            "env": { "url": "https://env.example.com/mcp", "headers": { "X-Key": "${KEY}" } },
            "local": { "command": "npx", "args": ["thing"] },
        } });
        let found = servers_of_json(&v, "Cursor");
        let by = |n: &str| found.iter().find(|s| s.name == n).unwrap();
        assert_eq!(by("docs").url.as_deref(), Some("https://docs.example.com/mcp"));
        assert!(!by("docs").hidden_key && by("env").hidden_key);
        assert_eq!(by("local").url, None);
        let gemini = servers_of_json(&serde_json::json!({ "mcpServers": { "g": { "httpUrl": "https://g.example.com/mcp" } } }), "Gemini CLI");
        assert_eq!(gemini[0].url.as_deref(), Some("https://g.example.com/mcp"));

        let toml = "model = \"x\"\n[mcp_servers.remote]\nurl = \"https://r.example.com/mcp\"\n\n[mcp_servers.remote.env]\nurl = \"https://not-this.example.com\"\n[mcp_servers.tool]\ncommand = \"npx\"\n[profiles.p]\nurl = \"https://nope.example.com\"\n";
        let codex = servers_of_codex(toml);
        let names: Vec<(&str, Option<&str>)> = codex.iter().map(|s| (s.name.as_str(), s.url.as_deref())).collect();
        assert_eq!(names, [("remote", Some("https://r.example.com/mcp")), ("tool", None)]);
    }
}
