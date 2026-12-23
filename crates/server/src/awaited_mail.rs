//! Whether mail came from someone a bot waits to hear from: a follow-up's watch (`followup_watch`) set by the bot, or by
//! a look at a chat where the person said they will do something once that someone writes (`loose_ends`). The person's
//! own mailbox is asked, Gmail or Outlook, with no AI, and only whether such a mail is there: its words are someone
//! else's, so the bot reads them itself with its mail tools, as in any turn. A mailbox the bot may not use, or in a
//! group chat one its owner did not open there, is not asked: that a mail came would tell the group of it.

use crate::App;
use crate::connections::{GMAIL, Row};
use protocol::{ConnectionStatus, FollowUpWatch, WatchKind};

/// The longest name or address waited for, in characters.
pub const WHO_MAX: usize = 120;
/// Minutes between two looks when none are given: someone waits for this mail, and asking costs one small read.
pub const EVERY_DEFAULT: u32 = 5;

/// The person's connected mailboxes that `bot` may read in `chat`.
pub(crate) async fn mailboxes(app: &App, owner: &str, bot: &str, chat: &str) -> anyhow::Result<Vec<Row>> {
    let mut out = Vec::new();
    for row in crate::connections::of_person(app, owner).await? {
        let mail = matches!(row.catalog.as_deref(), Some(GMAIL | crate::outlook::CATALOG));
        if mail && row.status == ConnectionStatus::Connected && row.sees(bot) && (!app.hub.is_group_chat(chat) || app.hub.group_connection_open(chat, &row.id).await?) {
            out.push(row);
        }
    }
    Ok(out)
}

/// Whom to wait for, cleaned: a name or an address with nothing in it a mail search would read as more than words.
pub fn who(text: &str) -> Option<String> {
    let clean = engine::unseen::clean(text);
    let clean: String = clean.chars().map(|c| if c.is_control() || "\"\\(){}<>:".contains(c) { ' ' } else { c }).collect();
    let clean: String = clean.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(WHO_MAX).collect();
    (clean.chars().filter(|c| c.is_alphanumeric()).count() >= 2).then_some(clean)
}

/// The watch for a mail of `who`'s that came after `since`.
pub fn watch(who: &str, since: i64) -> FollowUpWatch {
    FollowUpWatch { kind: WatchKind::Mail, target: who.to_owned(), holds: None, every_minutes: EVERY_DEFAULT, checked_at: None, trouble: None, since: Some(since) }
}

/// Whether a mail of `who`'s came after `since` to one of the person's mailboxes; the reason when none could be read.
pub(crate) async fn came(app: &App, owner: &str, bot: &str, chat: &str, who: &str, since: i64) -> Result<bool, String> {
    let rows = mailboxes(app, owner, bot, chat).await.map_err(|e| format!("{e:#}"))?;
    if rows.is_empty() {
        return Err("No Gmail or Outlook of the person's is connected here.".into());
    }
    let mut trouble = None;
    for row in rows {
        let read = if row.catalog.as_deref() == Some(GMAIL) { in_gmail(app, &row, who, since).await } else { crate::outlook::wrote(app, &row, who, since).await };
        match read {
            Ok(true) => return Ok(true),
            Ok(false) => {}
            Err(e) => trouble = Some(format!("{e:#}")),
        }
    }
    trouble.map_or(Ok(false), Err)
}

async fn in_gmail(app: &App, row: &Row, who: &str, since: i64) -> anyhow::Result<bool> {
    let api = app.connections.gmail().api;
    let query: String = url::form_urlencoded::byte_serialize(format!("from:\"{who}\" after:{} -in:sent -in:chats", since / 1000).as_bytes()).collect();
    let token = crate::connections::bearer(app, row).await?;
    let url = format!("{api}/messages?includeSpamTrash=false&maxResults=1&q={query}");
    let found = crate::gmail::gmail(&crate::connections::client_of(app, row), &token, reqwest::Method::GET, &url, None).await?;
    anyhow::ensure!(found.is_object(), "Gmail's answer could not be read");
    Ok(found.get("messages").and_then(serde_json::Value::as_array).is_some_and(|m| !m.is_empty()))
}

/// Whether a sender, a name and an address, is `who`: each word of it is a word of one of them ("Ada" is not in "Canada
/// Post"), and an address is the sender's whole one. A name in letters written without spaces is found inside one.
pub(crate) fn is(who: &str, name: &str, address: &str) -> bool {
    let (address, sender) = (crate::search::fold(address), crate::search::fold(&format!("{name} {address}")));
    let words = |text: &str| text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_owned).collect::<Vec<_>>();
    let theirs = words(&sender);
    crate::search::fold(who).split_whitespace().all(|given| {
        if given.contains('@') {
            return address == given;
        }
        words(given).iter().all(|word| theirs.contains(word) || (word.chars().any(crate::search::is_cjk) && sender.contains(word)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_waited_for_is_words_alone() {
        assert_eq!(who(" Ada \"Lovelace\" ").as_deref(), Some("Ada Lovelace"));
        assert_eq!(who("ada@x.io\" OR in:trash").as_deref(), Some("ada@x.io OR in trash"), "no way out of the quotes and no operator");
        assert_eq!(who("\"\""), None);
        assert_eq!(who("a"), None, "one letter is in every name");
    }

    #[test]
    fn a_sender_is_told_by_name_or_address_whatever_the_case() {
        assert!(is("ayşe yılmaz", "Ayşe YILMAZ", "a.yilmaz@x.io"));
        assert!(is("Ada@X.io", "", "ada@x.io"));
        assert!(!is("Ada Byron", "Ada Lovelace", "ada@x.io"));
        assert!(is("Ada Lovelace", "Lovelace, Ada", "al@x.io"));
        assert!(!is("Ada", "Canada Post", "post@canada.ca"), "a word, not a part of one");
        assert!(!is("ada@x.io", "", "canada@x.io") && !is("ada@x.io", "", "ada@x.io.example.com"), "a whole address");
        assert!(is("田中", "田中太郎", "t@x.jp"));
    }
}
