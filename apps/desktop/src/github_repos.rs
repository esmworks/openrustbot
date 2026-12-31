//! The GitHub repositories whose issues become tasks of a bot, on its page, and what an open task shows of the issue it
//! came from: where that stands, the pull requests that settle it, and whether it was told that the task is done.

use crate::botpage::parts::{block, switch_row};
use crate::botpage::{input, labelled};
use crate::bot_webhooks::copy_line;
use crate::panels::choice;
use crate::settings::{card, empty};
use crate::text::{plural, t};
use crate::ui::{Ask, YesFor};
use crate::{Host, Incoming, shell};
use protocol::{EditGithubRepo, GithubRepo, GithubRepos, GithubWebhook, IssueReport, NewGithubRepo, PullState, Task};
use rune::tok::type_;
use rune::{El, TextEdit, TextStyle, col, row, spacer, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

#[derive(Default)]
pub struct Page {
    /// The bot the rest is of.
    bot: String,
    /// None until read, for one who does not own the bot, and on a server that has none.
    read: Option<GithubRepos>,
    form: Option<Form>,
    /// The address just made, with its repository's name: its secret is shown this once.
    made: Option<(String, GithubWebhook)>,
    busy: bool,
}

struct Form {
    /// None for a new one.
    id: Option<String>,
    repo: TextEdit,
    labels: TextEdit,
    connection: String,
    start: bool,
    close: bool,
    report: bool,
    merged_done: bool,
    backfill: bool,
}

impl Form {
    fn new(connection: String) -> Form {
        Form { id: None, repo: TextEdit::new(""), labels: TextEdit::new(""), connection, start: false, close: true, report: false, merged_done: true, backfill: false }
    }

    fn of(r: &GithubRepo) -> Form {
        Form {
            id: Some(r.id.clone()),
            repo: TextEdit::new(&r.name),
            labels: TextEdit::new(r.labels.join(", ")),
            connection: r.connection.clone().unwrap_or_default(),
            start: r.start,
            close: r.close,
            report: r.report,
            merged_done: r.merged_done,
            backfill: false,
        }
    }

    fn labels(&self) -> Vec<String> {
        self.labels.text.split(',').map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned).collect()
    }

    fn to_new(&self) -> NewGithubRepo {
        NewGithubRepo {
            repo: self.repo.text.trim().to_owned(),
            connection: Some(self.connection.clone()).filter(|c| !c.is_empty()),
            labels: self.labels(),
            start: self.start,
            close: Some(self.close),
            report: self.report,
            merged_done: Some(self.merged_done),
            backfill: self.backfill,
        }
    }

    /// What changed of `before`; an account that is the same is not looked up again.
    fn change(&self, before: Option<&str>) -> EditGithubRepo {
        EditGithubRepo {
            connection: Some(self.connection.clone()).filter(|c| !c.is_empty() && Some(c.as_str()) != before),
            labels: Some(self.labels()),
            start: Some(self.start),
            close: Some(self.close),
            report: Some(self.report),
            merged_done: Some(self.merged_done),
            enabled: None,
        }
    }
}

pub(crate) enum Got {
    Read(String, GithubRepos),
    /// The form was kept.
    Saved,
    Made(String, GithubWebhook),
    Refused(String),
}

fn state(s: &Host) -> &Page {
    &s.bot_rules.github
}

fn form(s: &mut Host) -> &mut Form {
    s.bot_rules.github.form.get_or_insert_with(|| Form::new(String::new()))
}

/// What the bot's page says of them beside their name; none when it has no such part.
pub(crate) fn of_bot(s: &Host, bot: &str) -> Option<String> {
    let read = state(s).read.as_ref().filter(|_| state(s).bot == bot)?;
    Some(match read.repos.len() {
        0 => t!("github_none").to_owned(),
        n => plural!("github_count", n),
    })
}

pub(crate) fn page(s: &Host, p: &Pal, bot: &str) -> Option<Vec<El>> {
    let g = state(s);
    let read = g.read.as_ref().filter(|_| g.bot == bot)?;
    let mut out: Vec<El> = g.made.iter().map(|(name, made)| shown_once(s, p, name, made)).collect();
    if let Some(f) = &g.form {
        out.push(form_card(p, read, f, g.busy));
        return Some(out);
    }
    out.extend(read.repos.iter().map(|r| repo_card(s, p, r)));
    if read.accounts.is_empty() {
        out.push(card(p, "github-no-account", None, None, vec![empty(p, "github-sign-in", t!("github_sign_in"))]));
    } else {
        let first = read.accounts.first().map(|a| a.id.clone()).unwrap_or_default();
        let add = button(p, "github-add", t!("github_add"), Variant::Neutral, None, true).on_press(move |s: &mut Host| s.bot_rules.github.form = Some(Form::new(first.clone())));
        out.push(row().key("github-add-row").w_full().child(add).child(spacer()));
    }
    Some(out)
}

fn repo_card(s: &Host, p: &Pal, r: &GithubRepo) -> El {
    let small = |words: String| text(words).font(type_::LABEL).color(p.muted).wrap();
    let read = match (r.enabled, r.polled_at) {
        (false, _) => t!("github_paused").to_owned(),
        (_, Some(at)) => t!("github_read", when = shell::day_label(at, s.now_ms)),
        _ => t!("github_unread").to_owned(),
    };
    let labels = if r.labels.is_empty() { t!("github_every_issue").to_owned() } else { t!("github_only", labels = r.labels.join(", ")) };
    let mut words = col().key("words").w_full().gap(4.0).child(small(format!("{labels} · {read}")));
    if let Some(why) = &r.problem {
        words = words.child(small(why.clone()).color(p.danger));
    }
    if r.waiting > 0 {
        words = words.child(small(plural!("github_waiting", r.waiting as usize)));
    }
    let key = |what: &str| format!("github-{what}-{}", r.id);
    let act = |what: &str, label: &str, on: bool| button(p, &key(what), label, Variant::Neutral, None, on);
    let (edit, id) = (r.clone(), r.id.clone());
    let mut actions = row().key("actions").w_full().gap(8.0).flex_wrap().child(act("edit", t!("github_edit"), true).on_press(move |s: &mut Host| s.bot_rules.github.form = Some(Form::of(&edit))));
    if r.enabled {
        let id = id.clone();
        actions = actions.child(act("look", t!("github_look"), true).on_press(move |s: &mut Host| s.look_at_github(&id)));
    }
    let (pause, on) = (id.clone(), !r.enabled);
    actions = actions.child(act("pause", if on { t!("github_resume") } else { t!("github_pause") }, true).on_press(move |s: &mut Host| {
        s.edit_github(&pause, EditGithubRepo { enabled: Some(on), ..Default::default() });
    }));
    let (hook, name, open) = (id.clone(), r.name.clone(), r.webhook);
    actions = actions.child(act("webhook", if open { t!("github_webhook_off") } else { t!("github_webhook_on") }, true).on_press(move |s: &mut Host| s.github_webhook(&hook, &name, open)));
    let words_gone = t!("github_remove_words", name = r.name);
    actions = actions.child(button(p, &key("remove"), t!("logins_remove"), Variant::Ghost, None, true).on_press(move |s: &mut Host| {
        s.asking = Some(Ask::Yes { title: t!("github_remove_title").into(), words: words_gone.clone(), yes: t!("webhooks_yes"), then: YesFor::RemoveGithubRepo(id.clone()) });
    }));
    card(p, &key("card"), Some(&r.name), None, vec![block("about", words), block("actions", actions)])
}

fn form_card(p: &Pal, read: &GithubRepos, f: &Form, busy: bool) -> El {
    let mut rows = vec![];
    if f.id.is_none() {
        rows.push(block("repo", labelled(p, "github-repo", t!("github_repo"), Some(t!("github_repo_hint"))).child(input(p, "github-repo", t!("github_repo"), "owner/name", &f.repo, false, |s| &mut form(s).repo))));
    }
    if read.accounts.len() > 1 || f.id.is_some() && !read.accounts.iter().any(|a| a.id == f.connection) {
        let chips = read.accounts.iter().map(|a| {
            let id = a.id.clone();
            choice(p, &format!("github-account-{id}"), &a.name, f.connection == id).on_press(move |s: &mut Host| form(s).connection = id.clone())
        });
        rows.push(block("account", labelled(p, "github-account", t!("github_account"), None).child(row().key("chips").w_full().gap(8.0).flex_wrap().children(chips))));
    }
    rows.push(block("labels", labelled(p, "github-labels", t!("github_labels"), Some(t!("github_labels_hint"))).child(input(p, "github-labels", t!("github_labels"), "bot, bug", &f.labels, false, |s| &mut form(s).labels))));
    rows.push(switch_row(p, "github-start", t!("github_start"), t!("github_start_hint"), f.start).on_press(|s: &mut Host| form(s).start ^= true));
    rows.push(switch_row(p, "github-merged", t!("github_merged"), t!("github_merged_hint"), f.merged_done).on_press(|s: &mut Host| form(s).merged_done ^= true));
    rows.push(switch_row(p, "github-close", t!("github_close"), t!("github_close_hint"), f.close).on_press(|s: &mut Host| form(s).close ^= true));
    if f.close {
        rows.push(switch_row(p, "github-report", t!("github_report"), t!("github_report_hint"), f.report).on_press(|s: &mut Host| form(s).report ^= true));
    }
    if f.id.is_none() {
        rows.push(switch_row(p, "github-backfill", t!("github_backfill"), t!("github_backfill_hint"), f.backfill).on_press(|s: &mut Host| form(s).backfill ^= true));
    }
    let ready = !busy && !f.repo.text.trim().is_empty();
    let foot = row()
        .key("github-foot")
        .w_full()
        .gap(8.0)
        .child(spacer())
        .child(button(p, "github-cancel", t!("github_cancel"), Variant::Ghost, None, true).on_press(|s: &mut Host| s.bot_rules.github.form = None))
        .child(button(p, "github-save", t!("botpage_save"), Variant::Submit, None, ready).on_press(|s: &mut Host| s.save_github()));
    rows.push(block("foot", foot));
    card(p, "github-form", Some(if f.id.is_some() { &f.repo.text } else { t!("github_add") }), None, rows)
}

fn shown_once(s: &Host, p: &Pal, name: &str, made: &GithubWebhook) -> El {
    let base = s.api.endpoint().base;
    let near = crate::routine_settings::local_only(&base);
    let words = col()
        .key("made")
        .w_full()
        .gap(12.0)
        .child(text(t!("github_webhook_made")).font(type_::LABEL).color(p.muted).wrap())
        .child(copy_line(p, "github-hook-url", t!("webhooks_address"), format!("{base}{}", made.path)))
        .child(copy_line(p, "github-hook-secret", t!("webhooks_secret"), made.secret.clone()))
        .children(near.then(|| text(t!("routine_hook_local_only")).font(type_::LABEL).color(p.warning).wrap()))
        .child(row().key("done").w_full().child(spacer()).child(button(p, "github-hook-done", t!("webhooks_have_it"), Variant::Submit, None, true).on_press(|s: &mut Host| s.bot_rules.github.made = None)));
    card(p, "github-made", Some(&t!("webhooks_made", name = name)), None, vec![block("made", words)])
}

/// An open task's issue and its pull requests, each opening in the browser.
pub(crate) fn section(p: &Pal, t: &Task) -> Option<El> {
    let issue = t.issue.as_ref()?;
    let line = |key: String, words: String, url: String| {
        button(p, &key, &words, Variant::GhostMuted, None, true).on_press(move |s: &mut Host| s.open_in_browser(&url))
    };
    let stands = if issue.open { t!("github_issue_open") } else { t!("github_issue_closed") };
    let mut out = col()
        .key("task-github")
        .w_full()
        .gap(4.0)
        .child(crate::board::small_heading(p, "GitHub"))
        .child(row().key("issue").w_full().child(line("github-issue".into(), format!("{}#{} · {stands}", issue.repo, issue.number), issue.url.clone())).child(spacer()));
    for x in &issue.pulls {
        let state = match (x.state, x.draft) {
            (PullState::Open, true) => t!("github_pull_draft"),
            (PullState::Open, _) => t!("github_pull_open"),
            (PullState::Merged, _) => t!("github_pull_merged"),
            _ => t!("github_pull_closed"),
        };
        let words = format!("#{} {} · {state}", x.number, x.title.chars().take(80).collect::<String>());
        out = out.child(row().key(format!("pull-{}", x.number)).w_full().child(line(format!("github-pull-{}", x.number), words, x.url.clone())).child(spacer()));
    }
    let told = match issue.report {
        IssueReport::Waiting => Some(t!("github_told_waiting")),
        IssueReport::Sent => Some(t!("github_told")),
        IssueReport::GaveUp => Some(t!("github_told_gave_up")),
        _ => None,
    };
    let small = TextStyle::new(12.0, 400.0);
    out = out.children(told.map(|w| text(w).font(small).color(p.muted).wrap()));
    Some(out.children(issue.report_error.as_ref().map(|why| text(why.clone()).font(small).color(p.danger).wrap())))
}

impl Host {
    pub(crate) fn load_github(&mut self, bot: &str) {
        if self.bot_rules.github.bot != bot {
            self.bot_rules.github = Page { bot: bot.to_owned(), ..Default::default() };
        }
        self.read_github();
    }

    /// Read quietly: a server from before them has none, and only the bot's owner may.
    pub(crate) fn read_github(&self) {
        let (api, bot) = (self.api.clone(), self.bot_rules.github.bot.clone());
        if bot.is_empty() {
            return;
        }
        self.spawn(async move { api.github_repos(&bot).await.ok().map(|r| Incoming::Github(Got::Read(bot, r))) });
    }

    fn github_job(&self, job: impl Future<Output = anyhow::Result<Option<Got>>> + Send + 'static) {
        self.spawn(async move {
            match job.await {
                Ok(got) => got.map(Incoming::Github),
                Err(e) => Some(Incoming::Github(Got::Refused(format!("{e:#}")))),
            }
        });
    }

    fn save_github(&mut self) {
        let g = &mut self.bot_rules.github;
        let Some(f) = g.form.as_ref().filter(|_| !g.busy) else { return };
        let before = g.read.iter().flat_map(|r| &r.repos).find(|r| Some(&r.id) == f.id.as_ref()).and_then(|r| r.connection.clone());
        let (id, new, change) = (f.id.clone(), f.to_new(), f.change(before.as_deref()));
        g.busy = true;
        let (api, bot) = (self.api.clone(), g.bot.clone());
        self.github_job(async move {
            match id {
                Some(id) => api.edit_github_repo(&bot, &id, &change).await?,
                None => api.add_github_repo(&bot, &new).await?,
            };
            Ok(Some(Got::Saved))
        });
    }

    fn edit_github(&self, id: &str, change: EditGithubRepo) {
        let (api, bot, id) = (self.api.clone(), self.bot_rules.github.bot.clone(), id.to_owned());
        self.github_job(async move { api.edit_github_repo(&bot, &id, &change).await.map(|_| None) });
    }

    fn look_at_github(&self, id: &str) {
        let (api, bot, id) = (self.api.clone(), self.bot_rules.github.bot.clone(), id.to_owned());
        self.github_job(async move {
            api.look_at_github_repo(&bot, &id).await?;
            // It is read by the server's own loop, which tells the apps only of what is new.
            tokio::time::sleep(std::time::Duration::from_secs(3)).await;
            Ok(Some(Got::Read(bot.clone(), api.github_repos(&bot).await?)))
        });
    }

    fn github_webhook(&self, id: &str, name: &str, open: bool) {
        let (api, bot, id, name) = (self.api.clone(), self.bot_rules.github.bot.clone(), id.to_owned(), name.to_owned());
        self.github_job(async move {
            if open {
                return api.close_github_webhook(&bot, &id).await.map(|()| None);
            }
            Ok(Some(Got::Made(name, api.github_webhook(&bot, &id).await?)))
        });
    }

    pub(crate) fn remove_github(&self, id: String) {
        let (api, bot) = (self.api.clone(), self.bot_rules.github.bot.clone());
        self.github_job(async move { api.remove_github_repo(&bot, &id).await.map(|()| None) });
    }

    pub(crate) fn github_got(&mut self, got: Got) {
        let g = &mut self.bot_rules.github;
        match got {
            Got::Read(bot, read) => {
                if g.bot == bot {
                    g.read = Some(read);
                }
            }
            Got::Saved => {
                (g.busy, g.form) = (false, None);
                self.read_github();
            }
            Got::Made(name, made) => {
                g.made = Some((name, made));
                self.read_github();
            }
            Got::Refused(why) => {
                g.busy = false;
                self.said = Some(t!("panels_failed", error = why));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_looks_an_account_up_again_only_when_another_was_picked() {
        let r = GithubRepo { id: "r1".into(), name: "ada/bots".into(), connection: Some("c1".into()), labels: vec!["bot".into()], ..Default::default() };
        let mut f = Form::of(&r);
        f.labels = TextEdit::new("bot, , bug fix ");
        let change = f.change(Some("c1"));
        assert_eq!((change.connection, change.labels), (None, Some(vec!["bot".to_owned(), "bug fix".to_owned()])));
        f.connection = "c2".into();
        assert_eq!(f.change(Some("c1")).connection.as_deref(), Some("c2"));
    }
}
