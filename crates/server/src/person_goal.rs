//! The goal a person sets for a chat ("the tests pass"), with the command that shows it is reached. The bot goes on by
//! itself, turn after turn, so nobody has to sit there writing "continue". What ends it is the command's own exit code
//! and never the bot saying it is done: the server does not run the command, as only the bot stands in the folder or
//! computer the work is in and under its permissions, but it sees each step the bot takes, and a step that ran exactly
//! that command says how it ended (`engine::step_input::command_digest`, or `computer_run`, which the server runs).
//!
//! Going on without anyone there spends the person's money, so a goal always has an end: the command ends well, its
//! turns run out, its chat has spent what it may, or the person stops it. A turn that failed (a usage limit, a sign-in)
//! would fail again at once, so the goal then waits for the next turn the person starts. A goal's turns are the
//! person's own work going on and start as such, so a card in them waits for the person; those that lead to another
//! turn are kept from their phone, as only the last has something to tell.

use crate::api::{AppState, Body, Failure, bad, body, member_chat};
use crate::hub::ChatRow;
use crate::{App, runner::Command};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::{Json, Router, routing::post};
use engine::{End, Event};
use i18n::{Key, Text};
use protocol::{ChatGoal, ErrorCode, Person, ServerMsg, SetChatGoal};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

const TEXT_MAX: usize = 1000;
const COMMAND_MAX: usize = 1000;
const TURNS: u32 = 10;
const TURNS_MAX: u32 = 50;
/// How often a goal its bot's plan holds is weighed again: the plan may have room before it starts over.
const HELD_CHECK: Duration = Duration::from_secs(60);

/// The first and last words of what a goal's turn is told, by which one that waited is found when its goal is over.
const FIRST: &str = "[The person set a goal for this chat, and you go on by yourself until it is reached.";
const LAST: &str = "If the goal cannot be reached, say plainly what stops you.";

struct Active {
    goal: ChatGoal,
    command: u64,
    /// The steps running the command now, and whether how they ended can be told.
    running: HashMap<String, bool>,
    /// How the command ended in this turn, the last time the bot ran it.
    ended_well: Option<bool>,
    /// What the goal's next turn is told, while it waits to start.
    next: Option<String>,
    /// The turn that runs is the goal's alone, not one with words of the person's.
    its_turn: bool,
}

impl Active {
    fn new(goal: ChatGoal) -> Self {
        let command = engine::command_digest(&goal.command);
        Active { goal, command, running: HashMap::new(), ended_well: None, next: None, its_turn: false }
    }
}

/// Each chat's goal, as its row holds it, with what is known of the running turn.
#[derive(Default)]
pub struct Goals(Mutex<HashMap<String, Active>>);

/// What a turn's end means for the chat's goal.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum After {
    /// The bot goes on with another turn.
    GoesOn,
    Reached,
    NoTurnsLeft,
    Spent(f64),
    Stopped,
}

impl Goals {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Active>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Every chat's goal, for an app that just connected.
    pub fn all(&self) -> Vec<ServerMsg> {
        self.lock().iter().map(|(chat, a)| ServerMsg::Goal { chat: chat.clone(), goal: Some(a.goal.clone()) }).collect()
    }

    pub(crate) fn has(&self, chat: &str) -> bool {
        self.lock().contains_key(chat)
    }

    pub(crate) fn forget(&self, chat: &str) {
        self.lock().remove(chat);
    }

    /// A step of the chat's running turn: one that runs the goal's command tells how it ended.
    pub(crate) fn see(&self, app: &App, chat: &str, event: &Event) {
        let ended_well = {
            let mut goals = self.lock();
            let Some(a) = goals.get_mut(chat) else { return };
            match event {
                Event::ToolAsked { id, command: Some(command), .. } if *command == a.command => {
                    a.running.insert(id.clone(), true);
                    return;
                }
                Event::CommandUnsure { id } => {
                    a.running.entry(id.clone()).and_modify(|sure| *sure = false);
                    return;
                }
                Event::ToolEnded { id, failed } => match a.running.remove(id) {
                    Some(sure) => sure && !failed,
                    None => return,
                },
                _ => return,
            }
        };
        self.ran(app, chat, ended_well);
    }

    /// The server itself ran `command` for the chat's bot, in its computer.
    pub(crate) fn ran_here(&self, app: &App, chat: &str, command: &str, ended_well: bool) {
        if self.lock().get(chat).is_some_and(|a| a.command == engine::command_digest(command)) {
            self.ran(app, chat, ended_well);
        }
    }

    fn ran(&self, app: &App, chat: &str, ended_well: bool) {
        if let Some(a) = self.lock().get_mut(chat) {
            a.ended_well = Some(ended_well);
            a.goal.ended_well = Some(ended_well);
        }
        self.tell(app, chat);
    }

    fn tell(&self, app: &App, chat: &str) {
        let goal = self.lock().get(chat).map(|a| a.goal.clone());
        app.hub.announce(ServerMsg::Goal { chat: chat.to_owned(), goal });
    }
}

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/chats/{chat}/goal", post(set).delete(end))
}

/// The chat, when it is `me`'s own with a bot they still use: what goes on by itself there spends and acts for its
/// owner, so nobody else sets it going, nor in a chat others write in.
async fn own_chat(app: &App, me: &Person, chat: &str) -> Result<ChatRow, Failure> {
    let chat = member_chat(app, me, chat).await?;
    if chat.owner != me.id || chat.group || chat.guest.is_some() || app.hub.is_together(&chat.id) {
        return Err(bad(Key::GoalOwnChat));
    }
    if app.hub.use_of(&me.id, &chat.bot.id).is_none() {
        return Err(Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, Key::NoLongerShared.into()));
    }
    Ok(chat)
}

async fn set(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(chat): Path<String>, b: Body<SetChatGoal>) -> Result<Json<ChatGoal>, Failure> {
    let given = body(b)?;
    let chat = own_chat(&app, &me, &chat).await?;
    if chat.archived {
        return Err(bad(Key::BotArchived));
    }
    let (text, command) = (given.text.trim(), given.command.trim());
    if text.is_empty() || text.chars().count() > TEXT_MAX {
        return Err(bad(Text::with(Key::GoalTextNeeded, [("max", TEXT_MAX.to_string())])));
    }
    // One line, as the bot is to run exactly it.
    if command.is_empty() || command.chars().count() > COMMAND_MAX || command.chars().any(char::is_control) {
        return Err(bad(Text::with(Key::GoalCommandNeeded, [("max", COMMAND_MAX.to_string())])));
    }
    let turns = given.turns.unwrap_or(TURNS);
    if !(1..=TURNS_MAX).contains(&turns) {
        return Err(bad(Text::with(Key::GoalTurnsRange, [("max", TURNS_MAX.to_string())])));
    }
    let max_usd = crate::usage::check_limit(given.max_usd).map_err(bad)?;
    // Said at once, rather than as a first turn that fails.
    if let Some(why) = crate::usage::reached(&app, &chat).await? {
        return Err(Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, why));
    }
    let goal = ChatGoal { text: text.to_owned(), command: command.to_owned(), turns, max_usd, set_at: crate::now_ms(), ..ChatGoal::default() };
    save(&app, &chat.id, &goal).await?;
    app.goals.lock().insert(chat.id.clone(), Active::new(goal.clone()));
    app.goals.tell(&app, &chat.id);
    say(&app, &chat, Text::with(Key::GoalSet, [("goal", goal.text.clone()), ("command", goal.command.clone()), ("turns", turns.to_string())])).await;
    go_on(&app, &chat.id);
    Ok(Json(goal))
}

async fn end(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(chat): Path<String>) -> Result<StatusCode, Failure> {
    let chat = member_chat(&app, &me, &chat).await?;
    if chat.owner != me.id {
        return Err(bad(Key::GoalOwnChat));
    }
    // Ended first, so the turn's end does not go on with it.
    if app.goals.has(&chat.id) {
        let its_turn = app.goals.lock().get(&chat.id).is_some_and(|a| a.its_turn);
        over(&app, &chat.id, After::Stopped).await;
        // The answer to words of the person's own goes on.
        if its_turn {
            app.runners.send(&chat, Command::Stop).await;
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn save(app: &App, chat: &str, goal: &ChatGoal) -> anyhow::Result<()> {
    sqlx::query("INSERT INTO person_goals (chat, goal, set_at) VALUES (?, ?, ?) ON CONFLICT(chat) DO UPDATE SET goal = excluded.goal, set_at = excluded.set_at")
        .bind(chat)
        .bind(serde_json::to_string(goal)?)
        .bind(goal.set_at)
        .execute(&mut *app.hub.writer().await)
        .await?;
    Ok(())
}

/// Saves the goal as it is now and tells the apps.
async fn keep(app: &App, chat: &str) {
    let Some(goal) = app.goals.lock().get(chat).map(|a| a.goal.clone()) else { return };
    if let Err(e) = save(app, chat, &goal).await {
        tracing::warn!(chat, "cannot save how far a goal is: {e:#}");
    }
    app.goals.tell(app, chat);
}

async fn say(app: &App, chat: &ChatRow, line: Text) {
    if let Err(e) = app.hub.add_system_message(&chat.id, &line.render(app.locale_of(&chat.owner))).await {
        tracing::warn!(chat = chat.id, "cannot tell of a goal: {e:#}");
    }
}

/// What the goal's next turn is told.
fn prompt(goal: &ChatGoal) -> String {
    let last = match goal.ended_well {
        Some(false) => "The last time you ran it, it did not end well.\n\n",
        _ => "",
    };
    format!(
        "{FIRST} This is turn {} of {}.]\n\nThe goal: {}\n\nIt is reached when this command, which you run exactly as it is written here, ends with exit code 0:\n\n{}\n\n{last}\
         Do the next piece of the work, then run the command as the last step of your turn: by itself, with nothing added, and waiting for it to end. Joined to \
         another command or left in the background it does not count. The server sees how it ended, so saying that the goal is reached changes nothing. Do not \
         change what the command checks (a test, a script, a setting) only so that it ends well. {LAST}",
        goal.turn + 1,
        goal.turns,
        goal.text,
        goal.command
    )
}

/// The bot goes on with the chat's goal: its next turn waits behind what runs or waits now, and longer while the bot's
/// plan is nearly used up, which is kept for what the person asks themself (`plan_gate`).
fn go_on(app: &App, chat: &str) {
    let Some(app) = app.runners.app() else { return };
    let prompt = {
        let mut goals = app.goals.lock();
        let Some(a) = goals.get_mut(chat).filter(|a| a.next.is_none()) else { return };
        let prompt = prompt(&a.goal);
        a.next = Some(prompt.clone());
        prompt
    };
    tokio::spawn(start_next(app, chat.to_owned(), prompt));
}

async fn start_next(app: Arc<App>, chat: String, prompt: String) {
    let mut stopping = app.stopping.subscribe();
    let mut told = false;
    loop {
        // Ended or set anew meanwhile.
        if app.goals.lock().get(&chat).is_none_or(|a| a.next.as_ref() != Some(&prompt)) {
            return;
        }
        let Ok(Some(row)) = app.hub.chat(&chat).await else { return };
        let now = crate::now_ms();
        let Some(until) = crate::plan_gate::held_until(&app, &row, now).await else {
            app.runners.send(&row, Command::Message(prompt)).await;
            return;
        };
        if !std::mem::replace(&mut told, true) {
            let when = crate::plan_gate::span_words((until - now) / 60_000, app.locale_of(&row.owner));
            say(&app, &row, Text::with(Key::PlanHoldsWork, [("bot", row.bot.name.trim().to_owned()), ("when", when)])).await;
        }
        let wait = Duration::from_millis(u64::try_from(until - now).unwrap_or(0)).min(HELD_CHECK);
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            () = crate::stopped(&mut stopping) => return,
        }
    }
}

/// A turn of the person's is about to start with `text`: counts it when the goal's next turn is in it, and takes out
/// one whose goal ended while it waited. False when nothing is left to start a turn with.
pub(crate) async fn starts(app: &App, chat: &str, text: &mut String) -> bool {
    let Some(at) = text.find(FIRST) else { return true };
    let mine = {
        let mut goals = app.goals.lock();
        match goals.get_mut(chat) {
            Some(a) if a.next.as_ref().is_some_and(|next| text.contains(next)) => {
                a.its_turn = a.next.take().as_ref() == Some(text);
                a.goal.turn += 1;
                a.goal.waits = false;
                true
            }
            _ => false,
        }
    };
    if mine {
        keep(app, chat).await;
        return true;
    }
    let after = text.get(at..).and_then(|t| t.find(LAST)).map_or(text.len(), |n| at + n + LAST.len());
    let left = format!("{}\n\n{}", text.get(..at).unwrap_or_default().trim(), text.get(after..).unwrap_or_default().trim());
    *text = left.trim().to_owned();
    !text.is_empty()
}

/// As the chat's turn ends, before its message is saved: what comes of the goal. A routine's run or an answer the agent
/// began by itself changes nothing, as the goal's own turn waits behind it.
pub(crate) async fn at_end(app: &App, chat: &str, end: &End) -> Option<After> {
    let (goal, ended_well, waiting, its_turn) = {
        let mut goals = app.goals.lock();
        let a = goals.get_mut(chat)?;
        a.running.clear();
        (a.goal.clone(), a.ended_well.take(), a.next.is_some(), std::mem::take(&mut a.its_turn))
    };
    if !app.runners.last_by_person(chat) {
        return None;
    }
    let after = match end {
        // Stopped for a message the person wants read now: its turn comes next, and the goal goes on after it.
        End::Stopped if app.waiting_messages.any(chat) => return None,
        End::Stopped => After::Stopped,
        _ if ended_well == Some(true) => After::Reached,
        // The same turn goes on.
        End::Failed(why) if why == crate::out_of_steps::GOING_ON => return None,
        // Its next turn waits already.
        _ if waiting => return None,
        End::Failed(why) if why != engine::OUT_OF_STEPS => {
            if let Some(a) = app.goals.lock().get_mut(chat) {
                a.goal.waits = true;
            }
            keep(app, chat).await;
            return None;
        }
        _ if goal.turn >= goal.turns => After::NoTurnsLeft,
        _ => match (goal.max_usd, spent(app, chat, goal.set_at).await) {
            (Some(max), Ok(spent)) if spent >= max => After::Spent(spent),
            // What it spent cannot be told, so it does not go on spending.
            (Some(_), Err(e)) => {
                tracing::error!(chat, "cannot read what a goal has spent: {e:#}");
                After::Stopped
            }
            _ => After::GoesOn,
        },
    };
    if after == After::GoesOn && its_turn {
        app.hub.hush(chat).await;
    }
    Some(after)
}

/// Once the turn's message is saved, so that what is said of the goal comes after it.
pub(crate) async fn ended(app: &App, chat: &str, after: Option<After>) {
    match after {
        None => {}
        Some(After::GoesOn) => {
            if let Some(a) = app.goals.lock().get_mut(chat) {
                a.goal.waits = false;
            }
            go_on(app, chat);
        }
        Some(after) => over(app, chat, after).await,
    }
}

/// The person pressed Stop or wrote the word, which ends the goal too: the phone and the chat apps have no other way to
/// end one, and a bot that went on after "stop" would not be stopped.
pub(crate) async fn stopped(app: &App, chat: &str) {
    if app.goals.has(chat) {
        over(app, chat, After::Stopped).await;
    }
}

async fn over(app: &App, chat: &str, after: After) {
    let Some(Active { goal, .. }) = app.goals.lock().remove(chat) else { return };
    let gone = sqlx::query("DELETE FROM person_goals WHERE chat = ?").bind(chat).execute(&mut *app.hub.writer().await).await;
    if let Err(e) = gone {
        tracing::error!(chat, "cannot delete a goal that ended: {e:#}");
    }
    app.goals.tell(app, chat);
    let (key, values) = match after {
        After::GoesOn => return,
        After::Reached => (Key::GoalReached, vec![("command", goal.command)]),
        After::NoTurnsLeft => (Key::GoalNoTurns, vec![("turns", goal.turns.to_string())]),
        After::Spent(spent) => (Key::GoalSpent, vec![("spent", crate::usage::dollars(spent)), ("limit", crate::usage::dollars(goal.max_usd.unwrap_or_default()))]),
        After::Stopped => (Key::GoalStopped, vec![]),
    };
    let Ok(Some(row)) = app.hub.chat(chat).await else { return };
    say(app, &row, Text::with(key, values.into_iter().chain([("goal", goal.text)]))).await;
}

/// What the chat's turns have cost since the goal was set.
async fn spent(app: &App, chat: &str, since: i64) -> anyhow::Result<f64> {
    let sum: Option<f64> = sqlx::query_scalar("SELECT SUM(u.cost_usd) FROM turn_usage u JOIN turns t ON t.id = u.turn WHERE t.chat = ? AND u.at >= ?")
        .bind(chat)
        .bind(since)
        .fetch_one(&app.hub.read)
        .await?;
    Ok(sum.unwrap_or(0.0))
}

/// As the server starts: every goal goes on, but one that waits for the person.
pub(crate) async fn rearm(app: Arc<App>) {
    let rows: Vec<(String, String)> = match sqlx::query_as("SELECT chat, goal FROM person_goals").fetch_all(&app.hub.read).await {
        Ok(rows) => rows,
        Err(e) => return tracing::error!("cannot read the goals people set: {e:#}"),
    };
    for (chat, goal) in rows {
        let goal: ChatGoal = match serde_json::from_str(&goal) {
            Ok(goal) => goal,
            Err(e) => {
                tracing::error!(chat, "cannot read a goal: {e}");
                continue;
            }
        };
        let (waits, spent_up) = (goal.waits, goal.turn >= goal.turns);
        // One set since the server began to listen is newer than the row read.
        app.goals.lock().entry(chat.clone()).or_insert_with(|| Active::new(goal));
        app.goals.tell(&app, &chat);
        // Its last turn was cut by the stop; it goes on or not once that turn, taken up again, has ended.
        if !waits && !spent_up {
            go_on(&app, &chat);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turn_is_told_its_number_the_command_as_written_and_how_it_last_ended() {
        let goal = ChatGoal { text: "The tests pass".into(), command: "cargo test -p server 'a b'".into(), turn: 2, turns: 10, ended_well: Some(false), ..ChatGoal::default() };
        let told = prompt(&goal);
        assert!(told.starts_with(FIRST) && told.ends_with(LAST), "{told}");
        assert!(told.contains("This is turn 3 of 10") && told.contains("\n\ncargo test -p server 'a b'\n\n") && told.contains("did not end well"), "{told}");
        assert!(!prompt(&ChatGoal { ended_well: None, ..goal }).contains("did not end well"));
    }
}
