//! The connection tool a routine watches: at each of its times the server calls it with no AI, and the run goes only
//! when its answer changed. Only tools that read are offered, since nobody looks at the call.

use protocol::{RoutineSettings, WatchedTool};
use rune::{El, TextEdit, col};
use rune_kit::{Select, SelectAppearance};
use session_view::palette::Pal;

use crate::botpage::{input, labelled};
use crate::panels::Loaded;
use crate::text::t;
use crate::{Host, ui};

/// A tool to choose: the connection's slug, the tool's name, and how it is shown.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub connection: String,
    pub tool: String,
    pub label: String,
}

#[derive(Default)]
pub struct Draft {
    /// The connection and tool chosen; none watches nothing.
    pub picked: Option<(String, String)>,
    pub open: bool,
    /// What it is called with, as JSON.
    pub args: TextEdit,
    /// The tools that read of the connections the bot sees; none until they are read.
    pub choices: Option<Vec<Choice>>,
}

impl Draft {
    pub fn of(s: &RoutineSettings) -> Self {
        let w = s.watch_tool.as_ref();
        Self { picked: w.map(|w| (w.connection.clone(), w.tool.clone())), args: TextEdit::new(w.map_or("", |w| w.arguments.as_str())), ..Default::default() }
    }

    /// The setting, or why it cannot be saved.
    pub fn setting(&self) -> Result<Option<WatchedTool>, String> {
        let Some((connection, tool)) = &self.picked else { return Ok(None) };
        let arguments = self.args.text.trim();
        if !arguments.is_empty() && !serde_json::from_str::<serde_json::Value>(arguments).is_ok_and(|v| v.is_object()) {
            return Err(t!("routine_watch_tool_args_format").into());
        }
        Ok(Some(WatchedTool { connection: connection.clone(), tool: tool.clone(), arguments: arguments.to_owned() }))
    }
}

/// The tools a routine of `bot` may watch, from the person's connections.
pub fn choices(connections: &[protocol::Connection], bot: &str) -> Vec<Choice> {
    connections
        .iter()
        .filter(|c| c.all_bots || c.bots.iter().any(|b| b == bot))
        .flat_map(|c| {
            c.tools.iter().filter(|t| t.enabled && t.reads).map(move |t| Choice {
                connection: c.slug.clone(),
                tool: t.name.clone(),
                label: format!("{} › {}", c.name, t.title.as_deref().unwrap_or(&t.name)),
            })
        })
        .collect()
}

impl Host {
    pub(crate) fn load_routine_watch_tools(&self) {
        let (api, bot) = (self.api.clone(), self.routine_page.bot.clone());
        self.job(async move {
            let list = api.connections().await.map(|c| choices(&c.connections, &bot)).unwrap_or_default();
            Ok(Loaded::RoutineWatchTools(bot, list))
        });
    }

    pub(crate) fn routine_watch_tools_loaded(&mut self, bot: String, list: Vec<Choice>) {
        if self.routine_page.bot == bot {
            self.routine_page.set.watch_tool.choices = Some(list);
        }
    }
}

/// The field: which tool, if any, and what it is called with once one is chosen.
pub(crate) fn field(d: &Draft, p: &Pal, popups: &mut Vec<El>) -> El {
    let choices = d.choices.as_deref().unwrap_or_default();
    let none = t!("routine_watch_tool_none").to_owned();
    let current = match &d.picked {
        None => none.clone(),
        Some((c, tool)) => choices.iter().find(|x| &x.connection == c && &x.tool == tool).map_or_else(|| format!("{c} › {tool}"), |x| x.label.clone()),
    };
    let mut names = vec![none.clone()];
    names.extend(choices.iter().map(|c| c.label.clone()));
    if !names.contains(&current) {
        names.push(current.clone());
    }
    let select = Select::new("set-watch-tool-select", &names)
        .label(t!("routine_watch_tool"))
        .current(Some(current.as_str()))
        .appearance(SelectAppearance::Field)
        .width(320.0)
        .menu_width(320.0)
        .open(d.open)
        .on_toggle(|s: &mut Host| s.routine_page.set.watch_tool.open = !s.routine_page.set.watch_tool.open)
        .on_close(|s: &mut Host| s.routine_page.set.watch_tool.open = false)
        .on_choose(move |s: &mut Host, chosen: &str, _: &mut rune::Tx| {
            let d = &mut s.routine_page.set.watch_tool;
            if chosen == none {
                d.picked = None;
            } else if let Some(c) = d.choices.as_deref().unwrap_or_default().iter().find(|c| c.label == chosen) {
                d.picked = Some((c.connection.clone(), c.tool.clone()));
            }
            d.open = false;
        });
    let hint = if d.choices.as_ref().is_some_and(Vec::is_empty) { t!("routine_watch_tool_empty") } else { t!("routine_watch_tool_hint") };
    let mut out = col().key("watch-tool").w_full().gap(12.0);
    out = out.child(labelled(p, "set-watch-tool", t!("routine_watch_tool"), Some(hint)).child(select.build(&ui::kit(p), popups)));
    if d.picked.is_some() {
        out = out.child(
            labelled(p, "set-watch-tool-args", t!("routine_watch_tool_args"), Some(t!("routine_watch_tool_args_hint")))
                .child(input(p, "set-watch-tool-args", t!("routine_watch_tool_args"), "{\"query\": \"is:unread\"}", &d.args, false, |s| &mut s.routine_page.set.watch_tool.args)),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_tools_that_read_of_the_bots_connections_are_offered() {
        let tool = |name: &str, reads: bool| protocol::ConnectionTool { name: name.into(), enabled: true, reads, ..Default::default() };
        let c = |slug: &str, all: bool, bots: &[&str]| protocol::Connection {
            slug: slug.into(),
            name: slug.to_uppercase(),
            all_bots: all,
            bots: bots.iter().map(|b| (*b).to_owned()).collect(),
            tools: vec![tool("search", true), tool("send", false)],
            ..Default::default()
        };
        let got = choices(&[c("crm", true, &[]), c("other", false, &["b2"])], "b1");
        assert_eq!(got, [Choice { connection: "crm".into(), tool: "search".into(), label: "CRM › search".into() }]);
        let mut d = Draft { picked: Some(("crm".into(), "search".into())), args: TextEdit::new("[1]"), ..Default::default() };
        assert!(d.setting().is_err());
        d.args = TextEdit::new(" {\"q\": 1} ");
        assert_eq!(d.setting().unwrap().unwrap().arguments, "{\"q\": 1}");
    }
}
