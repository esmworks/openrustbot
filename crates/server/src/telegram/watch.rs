//! The Telegram trigger: a message of a group the bot's Telegram bot is in starts the routines that watch the group.
//!
//! Only the routines of the bot the Telegram bot belongs to are looked at, and only of the person who connected it:
//! the messages came to that bot. Anyone can add a Telegram bot to a group of theirs, so a routine names its group,
//! and the group is known by its number or its public name, never by its title, which anyone can give a group.
//!
//! Words the paired account says to the bot are not offered: they are answered in the group already.

use super::{Link, load};
use crate::App;
use crate::hub::write_event;
use crate::notes::Error;
use crate::routine_filter;
use crate::routine_triggers as triggers;
use crate::routines::{COLUMNS, from_row};
use i18n::Key;
use protocol::{ServerMsg, TelegramTrigger};
use serde_json::Value;

/// A group as it is kept: its number, or `@name` in lower case for a public one, also given as its link. None when it
/// is neither.
pub(crate) fn group_as_kept(given: &str) -> Option<String> {
    let given = given.trim();
    // A person's number is above zero, a group's below.
    if let Ok(number) = given.parse::<i64>() {
        return (number < 0).then(|| number.to_string());
    }
    let name = ["https://t.me/", "t.me/", "@"].iter().find_map(|start| given.strip_prefix(start))?.trim_end_matches('/');
    let named = (4..=32).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    named.then(|| format!("@{}", name.to_ascii_lowercase()))
}

/// Refuses a Telegram trigger for a bot whose Telegram bot is not there to read the group, or is another person's.
pub(crate) async fn check_watching(app: &App, owner: &str, bot: &str) -> Result<(), Error> {
    match load(app, bot).await? {
        Some(link) if link.person == owner => Ok(()),
        _ => Err(Error::Refused(Key::RoutineTriggerTelegramNotLinked.into())),
    }
}

/// Who wrote a message, as a filter may name them: the name shown, `@username` and the number. The name is the
/// sender's to choose, so the others are there to tell someone for certain: a name loses its `@` and one that is only
/// a number is left out, or anyone could take the name `@ada` and pass a filter that asks for her account. One written
/// as a group or a channel (an admin who stays unnamed) is that chat; a bot's message is nobody's, so two bots never
/// keep each other running.
fn sender(m: &Value) -> Option<Vec<String>> {
    let word = |at: &str| m.pointer(at).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    let (name, who) = if m.get("sender_chat").is_some() {
        (word("/sender_chat/title").unwrap_or_default().to_owned(), "/sender_chat")
    } else if m.pointer("/from/is_bot").and_then(Value::as_bool) == Some(true) {
        return None;
    } else {
        ([word("/from/first_name"), word("/from/last_name")].into_iter().flatten().collect::<Vec<_>>().join(" "), "/from")
    };
    // The combining dot goes too, as the filter drops it when it compares.
    let name = name.replace(['@', '\u{307}'], "");
    let name = Some(name.trim().to_owned()).filter(|n| !n.is_empty() && n.parse::<i64>().is_err());
    let username = word(&format!("{who}/username")).map(|u| format!("@{u}"));
    let number = m.pointer(&format!("{who}/id")).and_then(Value::as_i64).map(|n| n.to_string());
    Some([name, username, number].into_iter().flatten().collect())
}

/// Offers message `id` of a group, whose words are `text`, to the routines that watch the group.
pub(super) async fn offer(app: &App, link: &Link, m: &Value, tg_chat: i64, id: i64, text: &str) {
    if link.paired_user.is_none() || text.is_empty() {
        return;
    }
    let number = tg_chat.to_string();
    let public = m.pointer("/chat/username").and_then(Value::as_str).map(|u| format!("@{}", u.to_ascii_lowercase()));
    let watched = |t: &TelegramTrigger| t.chat == number || public.as_ref() == Some(&t.chat);
    let routines: Vec<_> = triggers::with(app, "telegram", Some(&link.person))
        .await
        .into_iter()
        .filter(|(_, r)| r.bot == link.bot && r.settings.telegram.as_ref().is_some_and(watched))
        .collect();
    if routines.is_empty() {
        return;
    }
    let Some(from) = sender(m) else { return };
    let title = m.pointer("/chat/title").and_then(Value::as_str).unwrap_or_default();
    let value = |field: &str| match field {
        "from" => from.clone(),
        "chat" => vec![title.to_owned()],
        "text" => vec![text.to_owned()],
        _ => vec![],
    };
    let who = from.iter().take(2).map(String::as_str).collect::<Vec<_>>().join(", ");
    let given = triggers::cut(&format!("New message in the Telegram group {title} ({number})\nFrom: {who}\n\n{text}"));
    for (owner, routine) in &routines {
        let filter = routine.settings.telegram.as_ref().map(|t| t.filter.as_str()).unwrap_or_default();
        if routine_filter::passes(filter, value) {
            triggers::offer(app, owner, routine, &format!("tgmsg:{tg_chat}:{id}"), given.clone()).await;
        }
    }
}

/// A group got another number, as Telegram gives one that grows or changes its settings: the routines that watch it by
/// the old one watch the new, or they would wait on a group that is no more. Those switched off follow too. Only the
/// number is written, without the checks of a person's change: a routine whose other settings would not be taken today
/// (an account unlinked since) has to follow its group all the same.
pub(super) async fn moved(app: &App, link: &Link, from: i64, to: i64) -> anyhow::Result<()> {
    let from = from.to_string();
    let mut conn = app.hub.writer().await;
    let mut tx = sqlx::Connection::begin(&mut *conn).await?;
    let rows = sqlx::query(&format!("SELECT {COLUMNS} FROM routines WHERE owner = ? AND bot = ? AND json_extract(settings, '$.telegram.chat') = ?"))
        .bind(&link.person)
        .bind(&link.bot)
        .bind(&from)
        .fetch_all(&mut *tx)
        .await?;
    let mut events = vec![];
    for row in &rows {
        let (owner, mut routine) = from_row(row)?;
        let Some(watched) = routine.settings.telegram.as_mut() else { continue };
        watched.chat = to.to_string();
        sqlx::query("UPDATE routines SET settings = ?, updated_at = ? WHERE id = ?")
            .bind(serde_json::to_string(&routine.settings)?)
            .bind(crate::now_ms())
            .bind(&routine.id)
            .execute(&mut *tx)
            .await?;
        events.push(write_event(&mut tx, None, Some(&owner), |rev| ServerMsg::Routine { rev, routine: Box::new(routine) }).await?);
    }
    tx.commit().await?;
    drop(conn);
    for event in events {
        app.hub.publish(event);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_group_is_its_number_or_its_public_name() {
        for (given, kept) in [(" -1001234567890 ", "-1001234567890"), ("-42", "-42"), ("@Leaf_Team", "@leaf_team"), ("https://t.me/Leaf_Team/", "@leaf_team")] {
            assert_eq!(group_as_kept(given).as_deref(), Some(kept), "{given}");
        }
        for given in ["", "123456", "Leaf Team", "leaf_team", "@a b c d", "https://t.me/+AbCdEf123", "@abc"] {
            assert_eq!(group_as_kept(given), None, "{given}");
        }
    }

    #[test]
    fn a_sender_is_known_by_name_username_and_number_and_a_bot_is_nobody() {
        let ada = json!({ "from": { "id": 5, "first_name": "Ada", "last_name": "L", "username": "ada_l" } });
        assert_eq!(sender(&ada).unwrap(), ["Ada L", "@ada_l", "5"]);
        let unnamed = json!({ "from": { "id": 1_087_968_824, "is_bot": true, "first_name": "Group" }, "sender_chat": { "id": -100, "title": "Orders" } });
        assert_eq!(sender(&unnamed).unwrap(), ["Orders", "-100"]);
        // A shown name is anyone's to choose, so it never reads as an account.
        let posing = |name: &str| sender(&json!({ "from": { "id": 7, "first_name": name } })).unwrap();
        assert_eq!((posing("@ada_l"), posing(" 5 ")), (vec!["ada_l".to_owned(), "7".into()], vec!["7".to_owned()]));
        assert_eq!(posing("5\u{307}"), ["7"]);
        assert!(sender(&json!({ "from": { "id": 6, "is_bot": true, "first_name": "Bot" } })).is_none());
    }
}
