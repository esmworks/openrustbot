//! The email trigger on the person's Outlook inbox: new mail found by asking Graph, as Gmail's is
//! ([`crate::routine_mail`]).
//!
//! Each look lists only the ids and times of what came since the point mail counts from, the oldest first, and reads
//! whole just the mails it has not read before: most looks find nothing new, and should cost one small question.

use super::{AS_TEXT, CATALOG, Graph, checked, people, person, rows};
use crate::App;
use crate::connections;
use crate::routine_mail::{BATCH, Mail, OVERLAP, passes};
use crate::routine_triggers::{self as triggers, Fired};
use anyhow::Context;
use jiff::Timestamp;
use protocol::{ConnectionStatus, Routine};
use serde_json::Value;
use std::sync::OnceLock;

/// The mails one page of a listing gives, and the most pages one look asks for.
const PAGE: &str = "100";
const PAGES_MAX: usize = 10;
/// How long a mail that cannot be read is tried again before it is given up.
const TRIED_FOR: i64 = 60 * 60_000;
const READ: &str = "id,subject,from,toRecipients,receivedDateTime,body";

/// Offers the mail that came to the inbox since the trigger came on to the routine's filter.
pub(crate) async fn watch(app: &App, owner: &str, routine: &Routine, now: i64) -> anyhow::Result<()> {
    let row = connections::of_person(app, owner)
        .await?
        .into_iter()
        .find(|r| r.catalog.as_deref() == Some(CATALOG) && r.status == ConnectionStatus::Connected && r.sees(&routine.bot))
        .context("the person has no Outlook connection signed in")?;
    let token = connections::bearer(app, &row).await?;
    let Some(since) = triggers::noted(app, &routine.id, "since:email").await else {
        // A routine that got here without being saved after the trigger came (a restored one): count from now.
        triggers::note(app, &routine.id, "since:email", now).await;
        return Ok(());
    };
    let api = app.connections.microsoft().api;
    let client = app.connections.outbound.client(connections::private_allowed(app, owner));
    let graph = Graph { client, api: &api, token: &token, signed: Some((app, &row)), renewed: OnceLock::new() };

    // Graph tells when a mail came to the second, so the point is taken to the second too: a mail of that second
    // would else count as older.
    let from = since - since.rem_euclid(1000);
    let filter = format!("receivedDateTime ge {}", Timestamp::from_millisecond(from)?);
    let query = [("$filter", filter.as_str()), ("$orderby", "receivedDateTime"), ("$select", "id,receivedDateTime"), ("$top", PAGE)];
    let mut page = graph.get(&["mailFolders", "inbox", "messages"], &query, None).await?;
    let mut upto = since;
    let mut read_now = 0;
    // A mail that could not be read keeps the point mail counts from where it is, so it is met again, while those after
    // it go on.
    let mut held = false;
    for turned in 1.. {
        for listed in rows(&page) {
            let (Some(id), at) = (listed.get("id").and_then(Value::as_str), came(listed)) else { continue };
            let key = format!("mail:outlook:{id}");
            if !triggers::seen(app, &routine.id, &key).await {
                if read_now == BATCH {
                    return reached(app, routine, since, upto).await;
                }
                read_now += 1;
                match offer(app, owner, routine, &graph, id, &key).await {
                    // The previous run still goes: this mail and those after it are offered again later.
                    Ok(Fired::Later) => return reached(app, routine, since, upto).await,
                    Ok(_) => {}
                    Err(why) => held |= !given_up(app, routine, id, &key, now, &why).await,
                }
            }
            if !held {
                upto = upto.max(at);
            }
        }
        let Some(link) = page.get("@odata.nextLink").and_then(Value::as_str).map(str::to_owned) else { break };
        if turned == PAGES_MAX {
            return reached(app, routine, since, upto).await;
        }
        page = graph.next(&link, None).await?;
    }
    reached(app, routine, since, if held { upto } else { now }).await
}

/// Whether a mail that could not be read is let go now. Outlook may only be busy, or the mail was moved away since it
/// was listed, so it is tried again for a while; one that never opens must not be met first forever.
async fn given_up(app: &App, routine: &Routine, id: &str, key: &str, now: i64, why: &anyhow::Error) -> bool {
    let failing = format!("mail:failing:{id}");
    let Some(first) = triggers::noted(app, &routine.id, &failing).await else {
        triggers::note(app, &routine.id, &failing, now).await;
        tracing::debug!(routine = routine.id, "cannot read a mail yet, trying again: {why:#}");
        return false;
    };
    if now - first < TRIED_FOR {
        return false;
    }
    tracing::warn!(routine = routine.id, "a mail that cannot be read is left out: {why:#}");
    triggers::claim(app, &routine.id, key).await.is_ok()
}

/// Moves the point mail counts from to a little behind `upto`, as Outlook may show a mail a while after its time. The
/// mails up to there were all offered, so what is left is found from there on, however much came before it.
async fn reached(app: &App, routine: &Routine, since: i64, upto: i64) -> anyhow::Result<()> {
    if upto - OVERLAP > since {
        triggers::note(app, &routine.id, "since:email", upto - OVERLAP).await;
    }
    Ok(())
}

async fn offer(app: &App, owner: &str, routine: &Routine, graph: &Graph<'_>, id: &str, key: &str) -> anyhow::Result<Fired> {
    let mail = read(&graph.get(&["messages", checked(id, "id")?], &[("$select", READ)], Some(AS_TEXT)).await?);
    let filter = routine.settings.email.as_ref().map(|t| t.filter.as_str()).unwrap_or_default();
    if !passes(filter, &mail) {
        // Seen and left: a later change of the filter does not bring old mail back.
        let _ = triggers::claim(app, &routine.id, key).await;
        return Ok(Fired::Passed);
    }
    let given = triggers::cut(&format!("New email in Outlook\nFrom: {}\nTo: {}\nSubject: {}\n\n{}", mail.from, mail.to, mail.subject, mail.text));
    Ok(triggers::fire(app, owner, routine, key, given).await)
}

/// When a mail came, in milliseconds.
fn came(m: &Value) -> i64 {
    m.get("receivedDateTime").and_then(Value::as_str).and_then(|t| t.parse::<Timestamp>().ok()).map_or(0, |t| t.as_millisecond())
}

fn read(m: &Value) -> Mail {
    let word = |at: &str| m.pointer(at).and_then(Value::as_str).unwrap_or_default().trim().to_owned();
    Mail {
        id: word("/id"),
        at: came(m),
        from: m.get("from").and_then(person).unwrap_or_default(),
        to: people(m, "toRecipients").join(", "),
        subject: word("/subject"),
        text: word("/body/content"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_mail_of_outlook_passes_the_same_filters_as_one_of_gmail() {
        let mail = read(&json!({
            "id": "A1", "subject": "Invoice 7", "receivedDateTime": "2026-05-04T09:00:00Z",
            "from": { "emailAddress": { "name": "Lovelace; Ada", "address": "ada@x.io" } },
            "toRecipients": [{ "emailAddress": { "name": "Bob", "address": "bob@y.io" } }, { "emailAddress": { "address": "eve@y.io" } }],
            "body": { "contentType": "text", "content": "Please pay.\r\n" },
        }));
        assert_eq!((mail.at, mail.text.as_str()), (1_777_885_200_000, "Please pay."));
        for filter in ["from=ada@x.io", "to=eve@y.io\nsubject~=invoice", "text~=pay"] {
            assert!(passes(filter, &mail), "{filter}");
        }
        assert!(!passes("from=bob@y.io", &mail));
    }
}
