//! What starts a routine besides its time, on the settings: a new email, a row the person adds or changes, a message
//! in a Slack or Teams channel or a Telegram group, an event of the calendar, new messages in a WhatsApp chat. Each is a switch with the fields it needs and a filter written one
//! condition a line. The settings window and the page both show them through [`section`].

use protocol::{BotTable, CalendarTrigger, CalendarWhen, EmailTrigger, RoutineHealth, RoutineSettings, SlackTrigger, TableTrigger, TeamsTrigger, TelegramTrigger, WhatsAppStatus, WhatsAppTrigger};
use rune::{El, TextEdit, TextStyle, col, text};
use rune_kit::{Select, SelectAppearance};
use session_view::palette::Pal;

use crate::botpage::{input, labelled};
use crate::panels::Loaded;
use crate::routine_settings::{Draft as Settings, card, card_head, switch_card};
use crate::text::t;
use crate::{Host, ui};

/// The longest a trigger waits on the minutes, as the server takes it.
const MINUTES_MAX: u32 = 1440;

/// Where the mail that starts the routine comes.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Mailbox {
    #[default]
    Gmail,
    Outlook,
    /// The bot's own address.
    Own,
}

impl Mailbox {
    const ALL: [Mailbox; 3] = [Mailbox::Gmail, Mailbox::Outlook, Mailbox::Own];

    fn of(t: &EmailTrigger) -> Mailbox {
        match (t.own, t.outlook) {
            (true, _) => Mailbox::Own,
            (false, true) => Mailbox::Outlook,
            (false, false) => Mailbox::Gmail,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Mailbox::Gmail => t!("routine_triggers_email_from_gmail"),
            Mailbox::Outlook => t!("routine_triggers_email_from_outlook"),
            Mailbox::Own => t!("routine_triggers_email_from_own"),
        }
    }
}

/// The triggers as they are being written.
pub struct Draft {
    email: bool,
    email_from: Mailbox,
    email_open: bool,
    email_filter: TextEdit,
    table: bool,
    /// The chosen table's id.
    table_id: String,
    table_open: bool,
    table_filter: TextEdit,
    /// A table read before a run at its time, whose rows must pass `check_filter` for the run to go.
    check: bool,
    check_id: String,
    check_open: bool,
    check_filter: TextEdit,
    /// The bot's tables, to choose from; none until they are read.
    pub tables: Option<Vec<BotTable>>,
    slack: bool,
    slack_channel: TextEdit,
    slack_filter: TextEdit,
    slack_reactions: bool,
    teams: bool,
    teams_channel: TextEdit,
    teams_filter: TextEdit,
    telegram: bool,
    telegram_chat: TextEdit,
    telegram_filter: TextEdit,
    calendar: bool,
    when: CalendarWhen,
    when_open: bool,
    minutes: TextEdit,
    calendar_filter: TextEdit,
    whatsapp: bool,
    /// The chosen WhatsApp account's id.
    wa_link: String,
    wa_open: bool,
    /// One chat to watch; empty watches every direct chat the account reads.
    wa_chat: TextEdit,
    wa_filter: TextEdit,
    wa_answer: bool,
    /// Seconds a chat stays quiet before a run; 0 runs for each message.
    wa_wait: TextEdit,
    /// The person's WhatsApp accounts, to choose from; none until they are read.
    pub whatsapp_links: Option<Vec<WhatsAppStatus>>,
}

impl Default for Draft {
    fn default() -> Draft {
        Draft::of(&RoutineSettings::default())
    }
}

impl Draft {
    pub fn of(s: &RoutineSettings) -> Draft {
        let calendar = s.calendar.clone().unwrap_or_default();
        let table = s.table.clone().unwrap_or_default();
        let check = s.check_table.clone().unwrap_or_default();
        let wa = s.whatsapp.clone().unwrap_or_default();
        Draft {
            email: s.email.is_some(),
            email_from: s.email.as_ref().map(Mailbox::of).unwrap_or_default(),
            email_open: false,
            email_filter: TextEdit::new(s.email.as_ref().map_or("", |e| e.filter.as_str())),
            table: s.table.is_some(),
            table_id: table.table,
            table_open: false,
            table_filter: TextEdit::new(&table.filter),
            check: s.check_table.is_some(),
            check_id: check.table,
            check_open: false,
            check_filter: TextEdit::new(&check.filter),
            tables: None,
            slack: s.slack.is_some(),
            slack_channel: TextEdit::new(s.slack.as_ref().map_or("", |c| c.channel.as_str())),
            slack_filter: TextEdit::new(s.slack.as_ref().map_or("", |c| c.filter.as_str())),
            slack_reactions: s.slack.as_ref().is_some_and(|c| c.reactions),
            teams: s.teams.is_some(),
            teams_channel: TextEdit::new(s.teams.as_ref().map_or("", |c| c.channel.as_str())),
            teams_filter: TextEdit::new(s.teams.as_ref().map_or("", |c| c.filter.as_str())),
            telegram: s.telegram.is_some(),
            telegram_chat: TextEdit::new(s.telegram.as_ref().map_or("", |c| c.chat.as_str())),
            telegram_filter: TextEdit::new(s.telegram.as_ref().map_or("", |c| c.filter.as_str())),
            calendar: s.calendar.is_some(),
            when: calendar.when,
            when_open: false,
            minutes: TextEdit::new(&calendar.minutes.to_string()),
            calendar_filter: TextEdit::new(&calendar.filter),
            whatsapp: s.whatsapp.is_some(),
            wa_link: wa.link,
            wa_open: false,
            wa_chat: TextEdit::new(wa.chat.as_deref().map(|c| if c.contains('@') { c.to_owned() } else { format!("+{c}") }).as_deref().unwrap_or_default()),
            wa_filter: TextEdit::new(&wa.filter),
            wa_answer: wa.answer,
            wa_wait: TextEdit::new(wa.wait.to_string()),
            whatsapp_links: None,
        }
    }

    /// Whether a table is checked before a run.
    pub fn checks(&self) -> bool {
        self.check
    }

    /// Writes the triggers into `out`, or says why they cannot be.
    pub fn apply(&self, out: &mut RoutineSettings) -> Result<(), String> {
        let filter = |e: &TextEdit| e.text.trim().to_owned();
        out.email = self.email.then(|| EmailTrigger { filter: filter(&self.email_filter), own: self.email_from == Mailbox::Own, outlook: self.email_from == Mailbox::Outlook });
        out.table = None;
        if self.table {
            if self.table_id.is_empty() {
                return Err(t!("routine_triggers_table_pick_first").into());
            }
            out.table = Some(TableTrigger { table: self.table_id.clone(), filter: filter(&self.table_filter) });
        }
        out.check_table = None;
        if self.check {
            if self.check_id.is_empty() {
                return Err(t!("routine_triggers_table_pick_first").into());
            }
            out.check_table = Some(TableTrigger { table: self.check_id.clone(), filter: filter(&self.check_filter) });
        }
        out.slack = None;
        if self.slack {
            let channel = self.slack_channel.text.trim();
            let shaped = (9..=15).contains(&channel.len()) && channel.starts_with(['C', 'G']) && channel.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit());
            if !shaped {
                return Err(t!("routine_triggers_channel_format").into());
            }
            out.slack = Some(SlackTrigger { channel: channel.to_owned(), filter: filter(&self.slack_filter), reactions: self.slack_reactions });
        }
        out.teams = None;
        if self.teams {
            let channel = self.teams_channel.text.trim();
            if !channel.starts_with("19:") || channel.contains(char::is_whitespace) {
                return Err(t!("routine_triggers_teams_channel_format").into());
            }
            out.teams = Some(TeamsTrigger { channel: channel.to_owned(), filter: filter(&self.teams_filter) });
        }
        out.telegram = None;
        if self.telegram {
            let chat = self.telegram_chat.text.trim();
            // The server checks its shape; an empty one is told here, before anything is sent.
            if chat.is_empty() {
                return Err(t!("routine_triggers_telegram_chat_format").into());
            }
            out.telegram = Some(TelegramTrigger { chat: chat.to_owned(), filter: filter(&self.telegram_filter) });
        }
        out.calendar = None;
        if self.calendar {
            let minutes = self.minutes.text.trim().parse::<u32>().ok().filter(|m| *m <= MINUTES_MAX).ok_or_else(|| t!("routine_triggers_minutes_format").to_owned())?;
            out.calendar = Some(CalendarTrigger { when: self.when, minutes, filter: filter(&self.calendar_filter) });
        }
        out.whatsapp = None;
        if self.whatsapp {
            if self.wa_link.is_empty() {
                return Err(t!("routine_triggers_whatsapp_pick_first").into());
            }
            let chat = Some(chat_as_kept(&self.wa_chat.text)).filter(|c| !c.is_empty());
            let wait = self.wa_wait.text.trim().parse::<u32>().ok().filter(|w| *w <= protocol::WHATSAPP_WAIT_MAX).ok_or_else(|| t!("routine_triggers_whatsapp_wait_format").to_owned())?;
            out.whatsapp = Some(WhatsAppTrigger { link: self.wa_link.clone(), chat, filter: filter(&self.wa_filter), answer: self.wa_answer, wait });
        }
        Ok(())
    }

    /// Whether a menu of these fields is open.
    pub fn any_open(&self) -> bool {
        self.table_open || self.when_open || self.wa_open || self.email_open
    }

    /// Closes the menus; whether one was open.
    pub fn close_menus(&mut self) -> bool {
        std::mem::take(&mut self.table_open) | std::mem::take(&mut self.when_open) | std::mem::take(&mut self.wa_open) | std::mem::take(&mut self.email_open)
    }
}

/// A chat as the server keeps it: a number as its digits, an address as written. The server checks its shape; this
/// only writes it the same way, so a routine read back is not taken for one changed.
fn chat_as_kept(given: &str) -> String {
    let given = given.trim();
    if given.contains('@') || given.chars().any(|c| !(c.is_ascii_digit() || " +-().".contains(c))) {
        return given.to_owned();
    }
    let digits: String = given.chars().filter(char::is_ascii_digit).collect();
    digits.strip_prefix("00").map(str::to_owned).unwrap_or(digits)
}

impl Host {
    /// Reads the tables of the routine's bot, which the table trigger chooses from.
    pub(crate) fn load_routine_tables(&self) {
        let (api, bot) = (self.api.clone(), self.routine_page.bot.clone());
        self.job(async move { Ok(Loaded::RoutineTables(bot.clone(), api.bot_tables(&bot).await.map(|l| l.tables).unwrap_or_default())) });
    }

    /// Reads the person's WhatsApp accounts, which the WhatsApp trigger chooses from, and the numbers a saved routine
    /// may write to (`routine_recipients`).
    pub(crate) fn load_routine_whatsapp(&self) {
        let (api, routine) = (self.api.clone(), self.routine_page.saved.as_ref().map(|r| r.id.clone()));
        self.job(async move {
            let links = api.whatsapp().await.map(|l| l.links).unwrap_or_default();
            Ok(Loaded::RoutineWhatsApp(links, crate::routine_recipients::Read::of(&api, routine).await))
        });
    }

    pub(crate) fn routine_whatsapp_loaded(&mut self, links: Vec<WhatsAppStatus>, read: Option<crate::routine_recipients::Read>) {
        self.routine_recipients_loaded(read, &links);
        let d = &mut self.routine_page.set.triggers;
        // With one account there is nothing to choose.
        if d.wa_link.is_empty()
            && let [only] = links.as_slice()
        {
            d.wa_link = only.id.clone();
        }
        d.whatsapp_links = Some(links);
    }

    pub(crate) fn routine_tables_loaded(&mut self, bot: String, list: Vec<BotTable>) {
        if self.routine_page.bot == bot {
            self.routine_page.set.triggers.tables = Some(list);
        }
    }
}

fn filter_field(p: &Pal, key: &str, label: &str, hint: &str, example: &str, value: &TextEdit, get: fn(&mut Host) -> &mut TextEdit) -> El {
    labelled(p, key, label, Some(hint)).child(input(p, key, label, example, value, true, get))
}

/// The triggers' cards. Menus go into `popups`.
pub fn section(s: &Host, p: &Pal, popups: &mut Vec<El>) -> El {
    let d = &s.routine_page.set.triggers;
    let mut out = col().key("routine-triggers").w_full().gap(12.0);
    out = out.child(switch_card(p, "trg-email", t!("routine_triggers_email"), t!("routine_triggers_email_hint"), d.email, |d: &mut Settings| d.triggers.email = !d.triggers.email));
    if d.email {
        out = out.child(mailbox_choice(d, p, popups));
        out = out.child(filter_field(
            p,
            "trg-email-filter",
            t!("routine_triggers_email_filter"),
            t!("routine_triggers_email_filter_hint"),
            t!("routine_triggers_email_filter_example"),
            &d.email_filter,
            |s| &mut s.routine_page.set.triggers.email_filter,
        ));
    }

    out = out.child(switch_card(p, "trg-table", t!("routine_triggers_table"), t!("routine_triggers_table_hint"), d.table, |d: &mut Settings| d.triggers.table = !d.triggers.table));
    if d.table {
        out = out.child(table_choice(d, p, popups));
        out = out.child(filter_field(
            p,
            "trg-table-filter",
            t!("routine_triggers_table_filter"),
            t!("routine_triggers_table_filter_hint"),
            t!("routine_triggers_table_filter_example"),
            &d.table_filter,
            |s| &mut s.routine_page.set.triggers.table_filter,
        ));
    }

    out = out.child(switch_card(p, "trg-slack", t!("routine_triggers_slack"), t!("routine_triggers_slack_hint"), d.slack, |d: &mut Settings| d.triggers.slack = !d.triggers.slack));
    if d.slack {
        out = out.child(
            labelled(p, "trg-slack-channel", t!("routine_triggers_slack_channel"), Some(t!("routine_triggers_slack_channel_hint")))
                .w(320.0)
                .child(input(p, "trg-slack-channel", t!("routine_triggers_slack_channel"), t!("routine_triggers_slack_channel_example"), &d.slack_channel, false, |s| {
                    &mut s.routine_page.set.triggers.slack_channel
                })),
        );
        out = out.child(filter_field(
            p,
            "trg-slack-filter",
            t!("routine_triggers_slack_filter"),
            t!("routine_triggers_slack_filter_hint"),
            t!("routine_triggers_slack_filter_example"),
            &d.slack_filter,
            |s| &mut s.routine_page.set.triggers.slack_filter,
        ));
        out = out.child(switch_card(
            p,
            "trg-slack-reactions",
            t!("routine_triggers_slack_reactions"),
            t!("routine_triggers_slack_reactions_hint"),
            d.slack_reactions,
            |d: &mut Settings| d.triggers.slack_reactions = !d.triggers.slack_reactions,
        ));
    }

    out = out.child(switch_card(p, "trg-teams", t!("routine_triggers_teams"), t!("routine_triggers_teams_hint"), d.teams, |d: &mut Settings| d.triggers.teams = !d.triggers.teams));
    if d.teams {
        out = out.child(
            labelled(p, "trg-teams-channel", t!("routine_triggers_teams_channel"), Some(t!("routine_triggers_teams_channel_hint")))
                .w(420.0)
                .child(input(p, "trg-teams-channel", t!("routine_triggers_teams_channel"), t!("routine_triggers_teams_channel_example"), &d.teams_channel, false, |s| {
                    &mut s.routine_page.set.triggers.teams_channel
                })),
        );
        out = out.child(filter_field(
            p,
            "trg-teams-filter",
            t!("routine_triggers_teams_filter"),
            t!("routine_triggers_teams_filter_hint"),
            t!("routine_triggers_teams_filter_example"),
            &d.teams_filter,
            |s| &mut s.routine_page.set.triggers.teams_filter,
        ));
    }

    out = out.child(switch_card(p, "trg-telegram", t!("routine_triggers_telegram"), t!("routine_triggers_telegram_hint"), d.telegram, |d: &mut Settings| {
        d.triggers.telegram = !d.triggers.telegram
    }));
    if d.telegram {
        out = out.child(
            labelled(p, "trg-telegram-chat", t!("routine_triggers_telegram_chat"), Some(t!("routine_triggers_telegram_chat_hint")))
                .w(420.0)
                .child(input(p, "trg-telegram-chat", t!("routine_triggers_telegram_chat"), "-1001234567890", &d.telegram_chat, false, |s| {
                    &mut s.routine_page.set.triggers.telegram_chat
                })),
        );
        out = out.child(filter_field(
            p,
            "trg-telegram-filter",
            t!("routine_triggers_telegram_filter"),
            t!("routine_triggers_telegram_filter_hint"),
            t!("routine_triggers_telegram_filter_example"),
            &d.telegram_filter,
            |s| &mut s.routine_page.set.triggers.telegram_filter,
        ));
    }

    out = out.child(switch_card(
        p,
        "trg-calendar",
        t!("routine_triggers_calendar"),
        t!("routine_triggers_calendar_hint"),
        d.calendar,
        |d: &mut Settings| d.triggers.calendar = !d.triggers.calendar,
    ));
    if d.calendar {
        out = out.child(calendar_timing(d, p, popups));
        out = out.child(filter_field(
            p,
            "trg-calendar-filter",
            t!("routine_triggers_calendar_filter"),
            t!("routine_triggers_calendar_filter_hint"),
            t!("routine_triggers_calendar_filter_example"),
            &d.calendar_filter,
            |s| &mut s.routine_page.set.triggers.calendar_filter,
        ));
    }

    out = out.child(switch_card(
        p,
        "trg-whatsapp",
        t!("routine_triggers_whatsapp"),
        t!("routine_triggers_whatsapp_hint"),
        d.whatsapp,
        |d: &mut Settings| d.triggers.whatsapp = !d.triggers.whatsapp,
    ));
    if d.whatsapp {
        out = out.child(whatsapp_choice(d, p, popups));
        out = out.child(
            labelled(p, "trg-wa-chat", t!("routine_triggers_whatsapp_chat"), Some(t!("routine_triggers_whatsapp_chat_hint")))
                .w(320.0)
                .child(input(p, "trg-wa-chat", t!("routine_triggers_whatsapp_chat"), "+90 532 123 45 67", &d.wa_chat, false, |s| &mut s.routine_page.set.triggers.wa_chat)),
        );
        out = out.child(
            labelled(p, "trg-wa-wait", t!("routine_triggers_whatsapp_wait"), Some(t!("routine_triggers_whatsapp_wait_hint")))
                .w(320.0)
                .child(input(p, "trg-wa-wait", t!("routine_triggers_whatsapp_wait"), "60", &d.wa_wait, false, |s| &mut s.routine_page.set.triggers.wa_wait)),
        );
        out = out.child(filter_field(
            p,
            "trg-wa-filter",
            t!("routine_triggers_whatsapp_filter"),
            t!("routine_triggers_whatsapp_filter_hint"),
            t!("routine_triggers_whatsapp_filter_example"),
            &d.wa_filter,
            |s| &mut s.routine_page.set.triggers.wa_filter,
        ));
        out = out.child(switch_card(
            p,
            "trg-wa-answer",
            t!("routine_triggers_whatsapp_answer"),
            t!("routine_triggers_whatsapp_answer_hint"),
            d.wa_answer,
            |d: &mut Settings| d.triggers.wa_answer = !d.triggers.wa_answer,
        ));
    }
    out
}

/// The mailbox the email trigger watches.
fn mailbox_choice(d: &Draft, p: &Pal, popups: &mut Vec<El>) -> El {
    let names = Mailbox::ALL.map(Mailbox::name);
    let select = Select::new("trg-email-from", &names)
        .label(t!("routine_triggers_email_from"))
        .current(Some(d.email_from.name()))
        .appearance(SelectAppearance::Field)
        .width(320.0)
        .menu_width(320.0)
        .open(d.email_open)
        .on_toggle(|s: &mut Host| s.routine_page.set.triggers.email_open = !s.routine_page.set.triggers.email_open)
        .on_close(|s: &mut Host| s.routine_page.set.triggers.email_open = false)
        .on_choose(|s: &mut Host, chosen: &str, _: &mut rune::Tx| {
            let d = &mut s.routine_page.set.triggers;
            d.email_from = Mailbox::ALL.into_iter().find(|m| m.name() == chosen).unwrap_or_default();
            d.email_open = false;
        });
    let hint = match d.email_from {
        Mailbox::Own => t!("routine_triggers_email_from_own_hint"),
        Mailbox::Gmail | Mailbox::Outlook => t!("routine_triggers_email_from_hint"),
    };
    labelled(p, "trg-email-from-field", t!("routine_triggers_email_from"), Some(hint)).child(select.build(&ui::kit(p), popups))
}

/// The WhatsApp account to watch, from the person's; one that is no longer among them is shown by its id.
fn whatsapp_choice(d: &Draft, p: &Pal, popups: &mut Vec<El>) -> El {
    let links = d.whatsapp_links.as_deref().unwrap_or_default();
    if d.whatsapp_links.is_some() && links.is_empty() && d.wa_link.is_empty() {
        return card("trg-wa-none", p).child(card_head(p, t!("routine_triggers_whatsapp_label"), t!("routine_triggers_whatsapp_none")));
    }
    let mut names: Vec<String> = links.iter().map(crate::whatsapp::account_words).collect();
    let current = links.iter().find(|l| l.id == d.wa_link).map_or_else(|| d.wa_link.clone(), crate::whatsapp::account_words);
    if !d.wa_link.is_empty() && !names.contains(&current) {
        names.push(current.clone());
    }
    let select = Select::new("trg-wa-select", &names)
        .label(t!("routine_triggers_whatsapp_label"))
        .current(Some(&current).filter(|c| !c.is_empty()).map(String::as_str))
        .appearance(SelectAppearance::Field)
        .width(320.0)
        .menu_width(320.0)
        .open(d.wa_open)
        .on_toggle(|s: &mut Host| s.routine_page.set.triggers.wa_open = !s.routine_page.set.triggers.wa_open)
        .on_close(|s: &mut Host| s.routine_page.set.triggers.wa_open = false)
        .on_choose(|s: &mut Host, chosen: &str, _: &mut rune::Tx| {
            let d = &mut s.routine_page.set.triggers;
            if let Some(l) = d.whatsapp_links.as_deref().unwrap_or_default().iter().find(|l| crate::whatsapp::account_words(l) == chosen) {
                d.wa_link = l.id.clone();
            }
            d.wa_open = false;
        });
    labelled(p, "trg-wa-field", t!("routine_triggers_whatsapp_label"), None).child(select.build(&ui::kit(p), popups))
}

/// The table to watch, from the bot's tables; one that is no longer among them is shown by its id.
fn table_choice(d: &Draft, p: &Pal, popups: &mut Vec<El>) -> El {
    table_select(d, p, popups, "trg-table", &d.table_id, d.table_open, |d| &mut d.table_open, |d, id| d.table_id = id)
}

/// A choice of one of the bot's tables, for the trigger or the check before a run: `open` names the draft's flag for
/// the open menu, `pick` keeps the chosen id.
#[allow(clippy::too_many_arguments)]
fn table_select(d: &Draft, p: &Pal, popups: &mut Vec<El>, key: &str, id: &str, open: bool, flag: fn(&mut Draft) -> &mut bool, pick: fn(&mut Draft, String)) -> El {
    let tables = d.tables.as_deref().unwrap_or_default();
    if d.tables.is_some() && tables.is_empty() && id.is_empty() {
        return card(&format!("{key}-none"), p).child(card_head(p, t!("routine_triggers_table_label"), t!("routine_triggers_table_none")));
    }
    let mut names: Vec<String> = tables.iter().map(|t| t.name.clone()).collect();
    let current = tables.iter().find(|t| t.id == id).map_or_else(|| id.to_owned(), |t| t.name.clone());
    if !id.is_empty() && !names.contains(&current) {
        names.push(current.clone());
    }
    let select = Select::new(format!("{key}-select"), &names)
        .label(t!("routine_triggers_table_label"))
        .current(Some(&current).filter(|c| !c.is_empty()).map(String::as_str))
        .appearance(SelectAppearance::Field)
        .width(320.0)
        .menu_width(320.0)
        .open(open)
        .on_toggle(move |s: &mut Host| {
            let f = flag(&mut s.routine_page.set.triggers);
            *f = !*f;
        })
        .on_close(move |s: &mut Host| *flag(&mut s.routine_page.set.triggers) = false)
        .on_choose(move |s: &mut Host, chosen: &str, _: &mut rune::Tx| {
            let d = &mut s.routine_page.set.triggers;
            if let Some(t) = d.tables.as_deref().unwrap_or_default().iter().find(|t| t.name == chosen) {
                let id = t.id.clone();
                pick(d, id);
            }
            *flag(d) = false;
        });
    labelled(p, &format!("{key}-field"), t!("routine_triggers_table_label"), None).child(select.build(&ui::kit(p), popups))
}

/// The table a run at its time is checked against first, with no AI: a switch, the table and the filter its rows
/// must pass.
pub(crate) fn check_table(d: &Draft, p: &Pal, popups: &mut Vec<El>) -> El {
    let mut out = col().key("check-table").w_full().gap(12.0);
    out = out.child(switch_card(p, "set-check-table", t!("routine_check_table"), t!("routine_check_table_hint"), d.check, |d: &mut Settings| {
        d.triggers.check = !d.triggers.check
    }));
    if d.check {
        out = out.child(table_select(d, p, popups, "check-table", &d.check_id, d.check_open, |d| &mut d.check_open, |d, id| d.check_id = id));
        out = out.child(filter_field(
            p,
            "check-table-filter",
            t!("routine_check_table_filter"),
            t!("routine_check_table_filter_hint"),
            t!("routine_triggers_table_filter_example"),
            &d.check_filter,
            |s| &mut s.routine_page.set.triggers.check_filter,
        ));
    }
    out
}

/// Whether a table is checked before a run, so the choice of a second look shows.
pub(crate) fn checks_table(d: &Draft) -> bool {
    d.checks()
}

fn calendar_timing(d: &Draft, p: &Pal, popups: &mut Vec<El>) -> El {
    let labels = [t!("routine_triggers_calendar_before"), t!("routine_triggers_calendar_after")];
    let current = if d.when == CalendarWhen::After { labels[1] } else { labels[0] };
    let select = Select::new("trg-when", &labels)
        .label(t!("routine_triggers_calendar_when"))
        .current(Some(current))
        .appearance(SelectAppearance::Field)
        .width(320.0)
        .menu_width(320.0)
        .open(d.when_open)
        .on_toggle(|s: &mut Host| s.routine_page.set.triggers.when_open = !s.routine_page.set.triggers.when_open)
        .on_close(|s: &mut Host| s.routine_page.set.triggers.when_open = false)
        .on_choose(|s: &mut Host, chosen: &str, _: &mut rune::Tx| {
            let d = &mut s.routine_page.set.triggers;
            d.when = if chosen == t!("routine_triggers_calendar_after") { CalendarWhen::After } else { CalendarWhen::Before };
            d.when_open = false;
        });
    col()
        .key("trg-calendar-timing")
        .w_full()
        .gap(12.0)
        .child(labelled(p, "trg-when-field", t!("routine_triggers_calendar_when"), None).child(select.build(&ui::kit(p), popups)))
        .child(
            labelled(p, "trg-minutes", t!("routine_triggers_calendar_minutes"), Some(t!("routine_triggers_calendar_minutes_hint")))
                .w(220.0)
                .child(input(p, "trg-minutes", t!("routine_triggers_calendar_minutes"), "15", &d.minutes, false, |s| &mut s.routine_page.set.triggers.minutes)),
        )
}

/// What keeps a trigger from working now, as lines under the routine's health.
pub fn problems(p: &Pal, h: &RoutineHealth) -> Vec<El> {
    h.trigger_problems
        .iter()
        .filter_map(|code| match code.as_str() {
            "email-needs-gmail" => Some(t!("routine_triggers_problem_email")),
            "email-needs-outlook" => Some(t!("routine_triggers_problem_outlook")),
            "calendar-needs-google" => Some(t!("routine_triggers_problem_calendar")),
            "signin-lost" => Some(t!("routine_problem_signin")),
            _ => None,
        })
        .map(|words| text(words.to_owned()).key(format!("trigger-problem-{words}")).font(TextStyle::new(13.0, 400.0)).color(p.danger).wrap())
        .collect()
}
