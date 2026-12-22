//! What a person does to one of their own chats from its menu: give it a title or an icon, keep it on top of their
//! list, put it out of the list until a time or in the archive, start it over, or delete it.
//!
//! A group chat is shared by its members, so it takes only a new title from its owner; its own route deletes it.
//! Starting over begins the bot's session again and leaves a note in the chat: the messages stay to read, and a later
//! recap of the chat (after a lost session, a rewind or a move to another engine) reads only what came after the note.
//! A group chat starts over the same way for every bot in it, by its owner.

use crate::App;
use crate::api::{Failure, bad, busy, name, visible_chat};
use i18n::Key;
use protocol::{EditChat, Person};

/// The longest icon taken, in characters: one emoji, with its joiners and modifiers.
const ICON_MAX: usize = 8;

/// Changes what `edit` names of the person's chat `id`.
pub async fn edit(app: &App, me: &Person, id: &str, edit: EditChat) -> Result<protocol::Chat, Failure> {
    let chat = visible_chat(app, me, id).await?;
    let places = edit.icon.is_some() || edit.on_top.is_some() || edit.archived.is_some() || edit.snoozed_until.is_some();
    if chat.group && places {
        return Err(bad(Key::ChatNotForGroup));
    }
    let title = match (&edit.title, places) {
        (Some(t), _) => Some(name(t, Key::ChatTitleLength, 120)?),
        (None, true) => None,
        // A change that names nothing is the rename it always was, which needs a title.
        (None, false) => Some(name("", Key::ChatTitleLength, 120)?),
    };
    let icon = match edit.icon.as_deref().map(str::trim) {
        None => None,
        Some("") => Some(None),
        Some(i) if is_icon(i) => Some(Some(i.to_owned())),
        Some(_) => return Err(bad(Key::ChatIcon)),
    };
    let now = crate::now_ms();
    let snoozed = match edit.snoozed_until {
        None => None,
        Some(0) => Some(None),
        Some(t) if t > now => Some(Some(t)),
        Some(_) => return Err(bad(Key::SnoozeInPast)),
    };
    {
        let mut conn = app.hub.writer().await;
        let mut tx = sqlx::Connection::begin(&mut *conn).await.map_err(anyhow::Error::from)?;
        if let Some(title) = &title {
            sqlx::query("UPDATE chats SET title = ? WHERE id = ?").bind(title).bind(id).execute(&mut *tx).await.map_err(anyhow::Error::from)?;
        }
        if let Some(icon) = &icon {
            sqlx::query("UPDATE chats SET icon = ? WHERE id = ?").bind(icon).bind(id).execute(&mut *tx).await.map_err(anyhow::Error::from)?;
        }
        if let Some(top) = edit.on_top {
            sqlx::query("UPDATE chats SET on_top = ? WHERE id = ?").bind(top as i64).bind(id).execute(&mut *tx).await.map_err(anyhow::Error::from)?;
        }
        if let Some(archived) = edit.archived {
            // A chat put away keeps the time; one brought back loses it. Archiving again keeps the first time.
            sqlx::query("UPDATE chats SET archived_at = CASE WHEN ? THEN COALESCE(archived_at, ?) END WHERE id = ?")
                .bind(archived)
                .bind(now)
                .bind(id)
                .execute(&mut *tx)
                .await
                .map_err(anyhow::Error::from)?;
        }
        if let Some(until) = snoozed {
            sqlx::query("UPDATE chats SET snoozed_until = ? WHERE id = ?").bind(until).bind(id).execute(&mut *tx).await.map_err(anyhow::Error::from)?;
        }
        tx.commit().await.map_err(anyhow::Error::from)?;
    }
    Ok(app.hub.chat_touched(id).await?)
}

/// Whether `icon` is one emoji: short, with no letter, digit, space or other plain text in it.
fn is_icon(icon: &str) -> bool {
    let n = icon.chars().count();
    n > 0 && n <= ICON_MAX && icon.chars().all(|c| !c.is_ascii() && !c.is_alphanumeric() && !c.is_whitespace() && !c.is_control())
}

/// Deletes the person's chat `id` with all it holds. A routine's own chat, a task's, a meeting's or a thread's stays,
/// since they write in it; so does one a routine's run still goes on in. The chat one run of a routine was given,
/// or that of a routine since deleted, may go.
pub async fn delete(app: &App, me: &Person, id: &str) -> Result<(), Failure> {
    let chat = visible_chat(app, me, id).await?;
    let (kept, running): (bool, bool) = sqlx::query_as(
        "SELECT task IS NOT NULL OR meeting IS NOT NULL OR thread_of IS NOT NULL OR id IN (SELECT chat FROM routines),
                EXISTS (SELECT 1 FROM routine_runs WHERE chat = chats.id AND status IN ('running', 'waiting'))
         FROM chats WHERE id = ?",
    )
    .bind(id)
    .fetch_one(&mut *app.hub.writer().await)
    .await
    .map_err(anyhow::Error::from)?;
    if kept {
        return Err(bad(Key::ChatKept));
    }
    if running {
        return Err(busy(Key::ChatBusy));
    }
    let together = app.hub.is_together(&chat.id);
    app.runners.close(&chat.id).await;
    crate::api::remove_chats(app, &me.id, &[chat.id]).await?;
    // A bot is always reachable from its row: with the person's last chat of their own with it gone, a fresh one
    // takes its place, as a bot is made with one. The chats bots write to it in do not count, as the person does not
    // write there.
    if !chat.bot.archived.unwrap_or(false) && app.hub.main_chat(&me.id, &chat.bot.id).await?.is_none() {
        let fresh = app.hub.create_chat(&me.id, &chat.bot.id, &chat.bot.name).await?;
        // It takes the shared chat's place for those the bot is shared with, too.
        if together {
            app.hub.set_together(&fresh.id, true).await?;
        }
    }
    Ok(())
}

/// Starts the person's chat `id` over: the bot's next turn begins a session of its own, told nothing of what was
/// said. A note in the person's language marks the place. Refused while a turn runs, which would go on in the old
/// session.
pub async fn start_over(app: &App, me: &Person, id: &str) -> Result<(), Failure> {
    let chat = visible_chat(app, me, id).await?;
    if chat.group {
        return crate::group_chats::start_over(app, me, &chat).await;
    }
    if app.hub.running(&chat.id).await {
        return Err(busy(Key::ChatBusy));
    }
    let words = i18n::Text::from(Key::ContextReset).render(app.locale_of(&me.id));
    let note = app.hub.add_system_message(&chat.id, &words).await?;
    sqlx::query("UPDATE chats SET session_id = ?, session_started = 0, handoff = 0, fresh_from = ? WHERE id = ?")
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(&note.id)
        .bind(&chat.id)
        .execute(&mut *app.hub.writer().await)
        .await
        .map_err(anyhow::Error::from)?;
    if let Some(row) = app.hub.chat(&chat.id).await? {
        app.runners.reload(&row).await;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::is_icon;

    #[test]
    fn an_icon_is_one_emoji_and_no_plain_text() {
        for icon in ["📌", "✈️", "❤️", "👩‍💻", "👍🏽"] {
            assert!(is_icon(icon), "{icon}");
        }
        for icon in ["", "a", "📌 x", "x📌", "1", "🙂🙂🙂🙂🙂🙂🙂🙂🙂"] {
            assert!(!is_icon(icon), "{icon}");
        }
    }
}
