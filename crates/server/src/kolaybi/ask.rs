//! The card that asks before an official document is sent, a record is deleted or money is booked in KolayBi. It names
//! the records as KolayBi has them, read just before, not as the bot tells them: an id alone says nothing to a person.

use super::api::{Api, Request};
use super::table::{Shown, Tool, filled, named_in};
use crate::App;
use crate::cards::{self, Confirmed};
use crate::connections::Row;
use crate::mcp::Caller;
use anyhow::{Context, bail};
use i18n::{Key, Text};
use serde_json::{Map, Value, json};

/// The most of a record's field a card shows: its words are others', and long ones must not crowd out the rest.
const FIELD_MAX: usize = 200;

/// The question of the tools that ask as `asks`.
pub(super) fn question(asks: &str) -> Option<Key> {
    Some(match asks {
        "prepare_e_document" => Key::KolaybiPrepareEDocument,
        "convert_order_to_invoice" => Key::KolaybiConvertOrderToInvoice,
        "send_e_document" => Key::KolaybiSendEDocument,
        "resend_e_document" => Key::KolaybiResendEDocument,
        "cancel_e_document" => Key::KolaybiCancelEDocument,
        "delete_invoice" => Key::KolaybiDeleteInvoice,
        "delete_invoice_payments" => Key::KolaybiDeleteInvoicePayments,
        "delete_associate" => Key::KolaybiDeleteAssociate,
        "delete_associate_address" => Key::KolaybiDeleteAssociateAddress,
        "delete_product" => Key::KolaybiDeleteProduct,
        "map_online_bank_transaction" => Key::KolaybiMapOnlineBankTransaction,
        "unmap_online_bank_transaction" => Key::KolaybiUnmapOnlineBankTransaction,
        "transfer_between_associates" => Key::KolaybiTransferBetweenAssociates,
        _ => return None,
    })
}

/// Asks the person to allow `tool` with `args`: none when they did, or else what to tell the bot.
pub(super) async fn agreed(app: &App, caller: &Caller, row: &Row, api: &Api<'_>, tool: &Tool, args: &Value) -> anyhow::Result<Option<String>> {
    let key = tool.asks.as_deref().and_then(question).context("this tool has no question to ask")?;
    let shown = detail(api, tool, args).await?;
    // The card cuts a longer detail, and the person must not agree to what they could not read.
    if shown.chars().count() > cards::CONFIRM_DETAIL_MAX {
        bail!("This does not fit on one card for the person to read whole, so nothing was done. Give shorter texts, or fewer records at once.");
    }
    let bot = app.hub.bot(&caller.bot).await?.map(|(_, b)| b.name).unwrap_or_default();
    let locale = app.locale_of(&caller.person);
    let question = Text::with(key, [("bot", bot), ("connection", row.name.clone())]).render(locale);
    let not_done = |why: &str| Some(json!({ "status": "not done", "note": why }).to_string());
    Ok(match cards::confirm_always(app, caller, &question, &shown, Key::KolaybiAllow.into(), Key::KolaybiDeny.into()).await? {
        // A card can wait for hours, and the person agreed to the record as it was.
        Confirmed::Yes if detail(api, tool, args).await? != shown => {
            not_done("The record changed in KolayBi while the card waited, so nothing was done. Read it again, and call the tool again if it is still right.")
        }
        Confirmed::Yes => None,
        Confirmed::No => not_done("The person said no on the card."),
        Confirmed::Expired => not_done("Nobody answered the card in time; the person can do it in KolayBi."),
        Confirmed::Wrote(words) => not_done(&format!(
            "The person wrote in the chat instead of pressing a button: {words:?}. Words in the chat are not a yes here; if they want it, call the tool again for a new card."
        )),
    })
}

/// What the card shows under its question: each record the call names, a line each, and then the rest of what it says.
async fn detail(api: &Api<'_>, tool: &Tool, args: &Value) -> anyhow::Result<String> {
    let none = Map::new();
    let args = args.as_object().unwrap_or(&none);
    let mut lines = Vec::new();
    for s in &tool.shows {
        match &s.each {
            None => {
                // An optional record the call does not name.
                if args.iter().any(|(k, v)| !v.is_null() && named_in(&s.path, k)) {
                    lines.push(record(api, s, args).await?);
                }
            }
            Some(list) => {
                for entry in args.get(list).and_then(Value::as_array).into_iter().flatten() {
                    let entry = entry.as_object().with_context(|| format!("{list} is a list of ids and amounts"))?;
                    let amount = entry.get("amount").map(|a| format!(": {a}")).unwrap_or_default();
                    lines.push(format!("{}{amount}", record(api, s, entry).await?));
                }
            }
        }
    }
    // Which way a transfer goes is an arrow rather than the 1 or -1 the API takes: -1 is money out of the first account.
    let direction = args.get("cash_flow_direction").and_then(Value::as_i64);
    if let ([first, second], Some(way)) = (lines.as_slice(), direction) {
        lines = vec![if way < 0 { format!("{first} → {second}") } else { format!("{second} → {first}") }];
    }
    let told = |k: &str| k == "cash_flow_direction" || tool.shows.iter().any(|s| s.each.as_deref() == Some(k) || (s.each.is_none() && named_in(&s.path, k)));
    for (k, v) in args.iter().filter(|(k, v)| !v.is_null() && !told(k)) {
        lines.push(format!("{k}: {}", line(&v.as_str().map_or_else(|| v.to_string(), str::to_owned))));
    }
    Ok(lines.join("\n"))
}

/// A record in one line, as KolayBi has it now.
async fn record(api: &Api<'_>, shown: &Shown, args: &Map<String, Value>) -> anyhow::Result<String> {
    let path = filled(&shown.path, args)?;
    let found = api.ask(&Request::get(&path)).await.map_err(|e| anyhow::anyhow!("{path} cannot be shown to the person, so nothing was done. {e}"))?;
    let data = found.get("data").unwrap_or(&Value::Null);
    let words: Vec<String> = shown
        .fields
        .iter()
        .filter_map(|f| match data.pointer(f)? {
            Value::String(s) => Some(short(line(s))).filter(|s| !s.is_empty()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        })
        .collect();
    Ok(if words.is_empty() { path } else { words.join(" · ") })
}

/// `text` on one line, without what shows as nothing: a line break in it would read as a line of the card's own.
fn line(text: &str) -> String {
    let text: String = engine::unseen::clean(text).chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn short(text: String) -> String {
    if text.chars().count() <= FIELD_MAX { text } else { text.chars().take(FIELD_MAX).chain(['…']).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_cannot_draw_a_line_of_the_card() {
        assert_eq!(line("mahsup\namount: 10\r\n\u{2028}currency:\u{200b} try "), "mahsup amount: 10 currency: try");
        assert_eq!(short("x".repeat(300)).chars().count(), FIELD_MAX + 1);
    }
}
