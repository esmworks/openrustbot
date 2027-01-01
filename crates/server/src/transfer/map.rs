//! A transfer's records as this server's. Nothing is written here; what has no place on this server becomes a line of
//! the report.

use super::manifest::{Agent, Choice, Manifest, McpServer, Routine, Section, Settings};
use super::report::Line;
use super::source::{Source, names};
use super::{Connection, File, Plan, Skill, schedules, skill_text};
use crate::hub::{ImportBot, ImportHold, ImportNote, ImportRoutine};
use i18n::{Key, Text};
use protocol::{FallbackTarget, Missed, RoutineSettings, Schedule};
use serde_json::Value;
use sha2::Digest;
use std::collections::{BTreeMap, HashMap, HashSet};

const DESCRIPTION_MAX: usize = 500;
const NAME_MAX: usize = 80;
const GROUP_NAME_MAX: usize = 60;
/// The largest text file read whole: an instruction file, a `SKILL.md`, the list of a bot's conversations.
const TEXT_FILE_MAX: u64 = 8 << 20;
/// Where the command-line AI programs keep their settings in a folder, some of which run commands by themselves. They were
/// written for another computer, and nobody would see them start here.
const TOOL_FOLDERS: &[&str] = &[".claude", ".agents", ".codex", ".opencode", ".cursor", ".gemini", ".openbot", ".git"];
const TOOL_FILES: &[&str] = &[".mcp.json", "opencode.json", "opencode.jsonc"];

/// An id of this server's own for a record of the file, the same each time the file is read for this person.
fn id_of(parts: &[&str]) -> String {
    let mut hash = sha2::Sha256::new();
    for p in parts {
        hash.update((p.len() as u64).to_le_bytes());
        hash.update(p.as_bytes());
    }
    let digest = hash.finalize();
    format!("t-{}", digest.iter().take(16).map(|b| format!("{b:02x}")).collect::<String>())
}

/// A bot's id. A file may name a bot only by its place in the list (`agent-2`) or by a word two apps both use, so
/// such a name counts together with the bot's own.
fn bot_id(owner: &str, a: &Agent) -> String {
    if uuid::Uuid::try_parse(&a.key).is_ok() { id_of(&["bot", owner, &a.key]) } else { id_of(&["bot", owner, &a.key, a.name.trim()]) }
}

fn cut(text: &str, max: usize) -> String {
    text.trim().chars().take(max).collect()
}

fn longer(text: &str, max: usize) -> bool {
    text.chars().count() > max
}

/// Things that stay behind, each with how many.
#[derive(Default)]
struct Left(BTreeMap<&'static str, (Option<Key>, usize)>);

impl Left {
    fn add(&mut self, what: Key, count: usize) {
        let entry = self.0.entry(what.id()).or_default();
        entry.0 = Some(what);
        entry.1 += count;
    }

    fn lines(self) -> impl Iterator<Item = Line> {
        self.0.into_values().filter(|(_, n)| *n > 0).filter_map(|(k, n)| Some(Line::Left(k?, n)))
    }
}

/// The models the file's own added providers serve, which this server does not reach.
struct Ai {
    custom: HashSet<String>,
}

impl Ai {
    /// The engine and model that run what `provider` ran there, when this server has them.
    fn of(&self, provider: &str, model: &str) -> Option<(String, Option<String>)> {
        let model = model.trim();
        if model.split_once('/').is_some_and(|(p, _)| self.custom.contains(p)) {
            return None;
        }
        let (engine, model) = match provider {
            "claude" | "codex" => (provider, model.to_owned()),
            // Reached there by a program of their own, and here with the person's key.
            "openrouter" | "deepseek" => ("codezal", format!("{provider}/{model}")),
            other if engine::agents::spec(other).is_some() => (other, model.to_owned()),
            _ => return None,
        };
        let model = Some(model).filter(|m| !m.is_empty() && m != "default");
        crate::fallback_chain::runs(engine, model.as_deref()).then(|| (engine.to_owned(), model))
    }
}

pub fn plan(source: &mut Source, manifest: Manifest, owner: &str) -> anyhow::Result<Plan> {
    let mut plan = Plan::default();
    let mut left = Left::default();
    let settings: Settings = match manifest.settings {
        None => Settings::default(),
        Some(v) => serde_json::from_value(v).unwrap_or_else(|_| {
            plan.facts.push(Line::say(Key::TransferSettingsUnread, vec![]));
            Settings::default()
        }),
    };
    let text_of = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
    let ai = Ai { custom: settings.custom_providers.iter().map(|p| text_of(p, "id")).filter(|id| !id.is_empty()).collect() };

    let mut bots: HashMap<String, String> = HashMap::new();
    let mut unread = 0;
    for v in manifest.agents {
        match serde_json::from_value::<Agent>(v) {
            Ok(a) if names(&a.key).is_some_and(|n| n.len() == 1) && !a.name.trim().is_empty() && !bots.contains_key(&a.key) => {
                let id = bot_id(owner, &a);
                bots.insert(a.key.clone(), id.clone());
                bot(source, &mut plan, &mut left, &ai, a, id)?;
            }
            _ => unread += 1,
        }
    }
    if unread > 0 {
        plan.facts.push(Line::say(Key::TransferBotsUnread, vec![("count", unread.to_string())]));
    }
    groups(&mut plan, &settings.sidebar_sections, &bots, owner);
    connections(&mut plan, &mut left, &settings.mcp_servers);
    if let Some(shared) = &manifest.shared {
        files(source, &mut plan, &mut left, shared, None, &[]);
    }

    left.add(Key::ImportBehindAiAccounts, manifest.signed_in.len());
    left.add(Key::TransferBehindChannels, manifest.channels.len());
    left.add(Key::TransferBehindSharedSkills, manifest.shared_skills.len());
    left.add(Key::TransferBehindProviders, settings.custom_providers.len());
    left.add(Key::TransferBehindPrograms, settings.custom_agents.len());
    left.add(Key::TransferBehindWorkflows, settings.workflows.len());
    plan.facts.extend(left.lines());
    Ok(plan)
}

fn bot(source: &mut Source, plan: &mut Plan, left: &mut Left, ai: &Ai, a: Agent, id: String) -> anyhow::Result<()> {
    let now = crate::now_ms();
    let name = cut(&a.name, NAME_MAX);
    let prefix = format!("agents/{}/", a.key);
    let inside = |p: &String| p.starts_with(&prefix) && names(p).is_some();
    let mut lost: Vec<Text> = vec![];

    let (engine, model) = ai.of(&a.provider, &a.model).unwrap_or_else(|| {
        let was = if a.model.trim().is_empty() { a.provider.clone() } else { format!("{} {}", a.provider, a.model) };
        lost.push(Text::with(Key::TransferLostAi, [("ai", cut(&was, 120))]));
        ("claude".to_owned(), None)
    });

    let workspace = a.files.clone().filter(inside);
    let (written, used) = match &workspace {
        Some(folder) => instructions(source, folder)?,
        None => (None, vec![]),
    };
    if workspace.is_none() {
        lost.push(Key::TransferLostInstructions.into());
    }
    let about = [a.title.trim(), a.description.trim()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" — ");
    // A description here is a line; a longer one, or the only words the bot has, goes on in its instructions.
    let in_full = longer(&about, DESCRIPTION_MAX) || written.is_none();
    let instructions = [Some(about.clone()).filter(|t| in_full && !t.is_empty()), written].into_iter().flatten().collect::<Vec<_>>().join("\n\n");
    let max = crate::api::INSTRUCTIONS_MAX;
    if longer(&instructions, max) {
        lost.push(Text::with(Key::TransferLostInstructionsEnd, [("max", max.to_string())]));
    }

    let asks = a.preferences.get("autoApprove").and_then(Value::as_bool) == Some(false);
    let can_ask = crate::approvals::can_ask(&engine);
    if asks && !can_ask {
        lost.push(Key::TransferLostAsking.into());
    }
    let order = a.preferences.get("backupModels").and_then(|b| b.get("order")).and_then(Value::as_array).cloned().unwrap_or_default();
    let mut fallbacks: Vec<FallbackTarget> = vec![];
    for choice in &order {
        let found = serde_json::from_value::<Choice>(choice.clone()).ok().and_then(|c| ai.of(&c.provider, &c.model));
        if let Some((engine, model)) = found {
            let target = FallbackTarget { engine, model, account: None };
            if fallbacks.len() < protocol::FALLBACKS_MAX && !fallbacks.contains(&target) {
                fallbacks.push(target);
            }
        }
    }
    if fallbacks.len() < order.len() {
        lost.push(Text::with(Key::TransferLostBackups, [("count", (order.len() - fallbacks.len()).to_string())]));
    }
    plan.data.holds.insert(id.clone(), ImportHold {
        folder_only: a.preferences.get("access").and_then(Value::as_str) == Some("workspace"),
        asks: asks && can_ask,
        fallbacks,
    });

    for path in a.skills.iter().chain(&a.more_skills) {
        let folder = path.rsplit('/').next().unwrap_or_default();
        match skill(source, &id, path, folder).filter(|_| inside(path)) {
            Some(s) if !plan.skills.iter().any(|o| o.bot == id && o.folder == s.folder) => plan.skills.push(s),
            _ => lost.push(Text::with(Key::TransferLostSkill, [("skill", cut(folder, 64))])),
        }
    }

    let mut seen = HashSet::new();
    for m in &a.memories {
        let text = m.text.trim();
        let note = id_of(&["note", &id, text]);
        if text.is_empty() || longer(text, crate::notes::TEXT_MAX) || !seen.insert(note.clone()) {
            continue;
        }
        plan.data.notes.push(ImportNote {
            id: note,
            bot: Some(id.clone()),
            text: text.to_owned(),
            essential: m.inclusion.as_ref().or(m.agent_inclusion.as_ref()).is_some_and(|i| i == "essential"),
            origin: if m.inclusion.is_some() { "person" } else { "bot" },
            created_at: now,
            updated_at: now,
        });
    }

    if let Some(folder) = &workspace {
        files(source, plan, left, folder, Some(&id), &used);
    }
    if let Some(history) = a.history.as_ref().filter(|h| inside(h))
        && let Some(index) = source.text(history, TEXT_FILE_MAX)?
    {
        let index: Value = serde_json::from_str(&index).unwrap_or_default();
        left.add(Key::TransferBehindChats, index.get("threads").and_then(Value::as_array).map_or(0, Vec::len));
    }
    left.add(Key::TransferBehindArchivedNotes, a.archived_memories.len());
    left.add(Key::TransferBehindWebhooks, a.webhook_routines.len());
    left.add(Key::ImportBehindBotPictures, usize::from(a.avatar.is_some()));
    left.add(Key::ImportBehindApiKeys, a.preferences.get("apiKeyNames").and_then(Value::as_array).map_or(0, Vec::len));

    if !lost.is_empty() {
        plan.facts.push(Line::Without { key: Key::TransferBotWithout, name: name.clone(), what: lost });
    }
    routines(plan, ai, &id, &engine, a.routines.into_iter().chain(a.one_time_routines));
    plan.data.bots.push(ImportBot {
        id,
        name,
        group: None,
        avatar: None,
        color: a.avatar_color.filter(|c| crate::api::is_hex_color(c)),
        description: Some(cut(&about, DESCRIPTION_MAX)).filter(|d| !d.is_empty()),
        instructions: Some(instructions.chars().take(max).collect::<String>()).filter(|i| !i.is_empty()),
        model,
        // The steps are the model's own words where both name them alike.
        effort: a.reasoning_effort.filter(|e| protocol::EFFORTS.contains(&e.as_str())),
        engine,
        archived_at: None,
        created_at: now,
    });
    Ok(())
}

/// The instruction file at the root of a workspace, and the files there that are only that: given to the bot with every
/// message here, they would be read a second time from its folder.
fn instructions(source: &mut Source, folder: &str) -> anyhow::Result<(Option<String>, Vec<&'static str>)> {
    let mut read = |name: &str| -> anyhow::Result<Option<String>> {
        Ok(source.text(&format!("{folder}/{name}"), TEXT_FILE_MAX)?.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty()))
    };
    let (agents, claude) = (read("AGENTS.md")?, read("CLAUDE.md")?);
    Ok(match (agents, claude) {
        (Some(a), Some(c)) if c == a || c == "@AGENTS.md" => (Some(a), vec!["AGENTS.md", "CLAUDE.md"]),
        (Some(a), _) => (Some(a), vec!["AGENTS.md"]),
        (None, Some(c)) => (Some(c), vec!["CLAUDE.md"]),
        (None, None) => (None, vec![]),
    })
}

fn skill(source: &mut Source, bot: &str, path: &str, folder: &str) -> Option<Skill> {
    let (name, description, body) = skill_text::read(&source.text(&format!("{path}/SKILL.md"), TEXT_FILE_MAX).ok()??);
    let name = crate::skills::folder_name(&name).or_else(|| crate::skills::folder_name(folder))?;
    // One written without a description is told by its first words.
    let description = Some(description).filter(|d| !d.is_empty()).or_else(|| body.lines().map(|l| l.trim_start_matches('#').trim()).find(|l| !l.is_empty()).map(str::to_owned))?;
    let description = crate::skills::clean_description(&description);
    crate::skills::check(&name, &description, &body).ok()?;
    let files = source
        .under(path)
        .filter(|(_, rest, _)| *rest != "SKILL.md")
        .filter_map(|(from, rest, e)| Some(File { from: from.to_owned(), bot: Some(bot.to_owned()), to: names(rest)?, size: e.size, executable: e.executable }))
        .collect();
    Some(Skill { bot: bot.to_owned(), text: crate::skills::text(&name, &description, &body), folder: name, files })
}

/// The files under `folder`, for a bot's own folder or the shared one; `used` came over another way.
fn files(source: &Source, plan: &mut Plan, left: &mut Left, folder: &str, bot: Option<&str>, used: &[&str]) {
    let named = |list: &[&str], name: &String| list.iter().any(|n| n.eq_ignore_ascii_case(name));
    for (from, rest, e) in source.under(folder) {
        let Some(to) = names(rest) else { continue };
        let [first, others @ ..] = to.as_slice() else { continue };
        if others.is_empty() && named(used, first) {
            continue;
        }
        if to.iter().any(|n| named(TOOL_FOLDERS, n)) || (others.is_empty() && named(TOOL_FILES, first)) {
            left.add(Key::TransferBehindToolSettings, 1);
            continue;
        }
        plan.files.push(File { from: from.to_owned(), bot: bot.map(str::to_owned), to, size: e.size, executable: e.executable });
    }
}

fn routines(plan: &mut Plan, ai: &Ai, bot: &str, engine: &str, all: impl Iterator<Item = Value>) {
    let mut taken = 0;
    let mut seen = HashSet::new();
    for v in all {
        let named = cut(v.get("name").and_then(Value::as_str).unwrap_or_default(), 100);
        let named = if named.is_empty() { "Routine".to_owned() } else { named };
        let mut lost: Vec<Text> = vec![];
        let Ok(r) = serde_json::from_value::<Routine>(v) else {
            plan.facts.push(Line::say(Key::TransferRoutineUnread, vec![("name", named.clone())]));
            continue;
        };
        let prompt = r.instruction.trim().to_owned();
        let id = id_of(&["routine", bot, &r.key]);
        if !seen.insert(id.clone()) {
            continue;
        }
        if prompt.is_empty() || longer(&prompt, crate::routines::PROMPT_MAX) {
            plan.facts.push(Line::say(Key::TransferRoutineLong, vec![("name", named.clone()), ("max", crate::routines::PROMPT_MAX.to_string())]));
            continue;
        }
        if taken >= crate::routines::PER_BOT_MAX {
            plan.facts.push(Line::say(Key::TransferRoutineFull, vec![("name", named.clone()), ("max", crate::routines::PER_BOT_MAX.to_string())]));
            continue;
        }
        taken += 1;
        let schedule = schedules::schedule(&r.schedule);
        if schedule == Schedule::Unknown {
            lost.push(Key::ImportLostSchedule.into());
        }
        let timezone = Some(r.timezone.trim().to_owned()).filter(|tz| crate::schedule::time_zone(tz).is_ok()).unwrap_or_else(|| {
            lost.push(Key::ImportLostTimeZone.into());
            "UTC".into()
        });
        // Its first step there was a script that decided whether to run at all.
        if r.check_script.is_some() {
            lost.push(Key::ImportLostCheck.into());
        }
        let model = r.model.as_ref().map(|m| ai.of(&m.provider, &m.model));
        let model = match model {
            Some(Some((e, m))) if e == engine => m,
            Some(_) => {
                lost.push(Key::ImportLostModel.into());
                None
            }
            None => None,
        };
        let ends_on = r.ends_at.as_deref().and_then(|at| last_day(at, &timezone));
        if r.ends_at.is_some() && ends_on.is_none() {
            lost.push(Key::ImportLostLastDay.into());
        }
        let settings = RoutineSettings {
            ends_on,
            missed: if r.missed_policy.as_deref() == Some("run-once") { Missed::Run } else { Missed::Skip },
            skip_at_limit: r.limit_policy.as_deref() == Some("skip"),
            model,
            ..Default::default()
        };
        if !lost.is_empty() {
            plan.facts.push(Line::Without { key: Key::ImportRoutineWithout, name: named.clone(), what: lost });
        }
        plan.data.routines.push(ImportRoutine {
            chat: format!("routine-{id}"),
            id,
            bot: bot.to_owned(),
            name: named,
            baked_prompt: prompt.clone(),
            prompt,
            schedule,
            timezone,
            last_run_at: None,
            created_at: crate::now_ms(),
            steps: vec![],
            settings,
            layout: Default::default(),
            notes: vec![],
        });
    }
}

/// The day a moment falls on in `timezone`.
fn last_day(at: &str, timezone: &str) -> Option<String> {
    let tz = crate::schedule::time_zone(timezone).ok()?;
    Some(tz.to_datetime(at.parse::<jiff::Timestamp>().ok()?).date().to_string())
}

/// The folders its bots were in on the list.
fn groups(plan: &mut Plan, sections: &[Value], bots: &HashMap<String, String>, owner: &str) {
    for section in sections.iter().filter_map(|v| serde_json::from_value::<Section>(v.clone()).ok()) {
        let name = cut(&section.name, GROUP_NAME_MAX);
        let members: HashSet<&String> = section.agent_keys.iter().filter_map(|k| bots.get(k)).collect();
        if name.is_empty() || members.is_empty() {
            continue;
        }
        let id = id_of(&["group", owner, &name]);
        for b in plan.data.bots.iter_mut().filter(|b| members.contains(&b.id)) {
            b.group = Some(id.clone());
        }
        if !plan.data.groups.iter().any(|(known, ..)| *known == id) {
            let position = i64::try_from(plan.data.groups.len()).unwrap_or_default();
            plan.data.groups.push((id, name, position));
        }
    }
}

fn connections(plan: &mut Plan, left: &mut Left, servers: &[Value]) {
    for server in servers {
        let Ok(s) = serde_json::from_value::<McpServer>(server.clone()) else {
            left.add(Key::TransferBehindLocalServers, 1);
            continue;
        };
        // Started as a command on that computer.
        if s.transport != "http" {
            left.add(Key::TransferBehindLocalServers, 1);
            continue;
        }
        let Ok(url) = s.url.parse::<reqwest::Url>() else { continue };
        let name = cut(&s.name, 60);
        // An export cuts an address it does not know down to its host, since a path may hold a key, and it never holds
        // a header's value. Such a server has to be given again by the person, as does one they had turned off.
        if !s.enabled || !s.headers.is_empty() || url.path() == "/" {
            plan.facts.push(Line::say(Key::TransferConnectionByHand, vec![("name", name), ("host", url.host_str().unwrap_or_default().to_owned())]));
        } else if !plan.connections.iter().any(|c| c.url == s.url) {
            plan.connections.push(Connection { name, url: s.url });
        }
    }
}
