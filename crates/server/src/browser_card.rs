//! Filling a checkout page with one of the person's payment cards (`payment_cards`): the server types the card into
//! the fields the bot points at, only while the person reads the chat, on an https page, and on a site the person
//! agreed to on a card (this once, or from now on). Each field must say it is that part of a card, by its autofill name
//! or its words; anything else is refused. The bot never reads the number or the security code: they are hidden from
//! what it reads of the page and kept out of pictures of it.
//!
//! A payment provider's fields in a frame of its own site (most hosted checkouts) are numbered by the page reader with
//! the page's (`browser_frames`) and filled alike, once the browser says the frame is on https; the person's yes is
//! for the shop's site, where the frame is.

use crate::App;
use crate::browser::{Session, with_page};
use crate::browser_login::{bot_name, finish, here, numbered, secure, type_into_provider};
use crate::cards::{self, Allowed};
use crate::mcp::{Caller, Tool};
use crate::payment_cards::{self, Open, expired, name_of};
use crate::vault_access::{self, Used};
use anyhow::{Context, bail};
use i18n::{Key, Text};
use protocol::{CardProblemReason, VaultKind};
use serde_json::{Value, json};
use std::time::Duration;

/// How long the number and security code stay hidden from what the bot reads: as long as a checkout page may stay open.
const CARD_HIDDEN: Duration = Duration::from_secs(24 * 3600);

pub fn is_tool(name: &str) -> bool {
    matches!(name, "browser_fill_card" | "browser_card_declined")
}

/// The parts of a card a field can be given, as the tool's arguments name them.
const PARTS: &[&str] = &["number", "expiry", "month", "year", "cvc", "name"];

pub fn tools() -> Vec<Tool> {
    let field = |what: &str| json!({ "type": "integer", "minimum": 1, "description": format!("The number of the field for {what}, from the last read.") });
    vec![
        Tool {
            name: "browser_fill_card",
            description: "Fill one of the person's payment cards, kept in their vault, into the checkout form of the page you are on: read \
                          the page, then give the number of each card field. The server types the card; you never see its number or \
                          security code. The first time on a site the person is asked on a card (this once, or from now on). Only while \
                          the person reads this chat, and on https: card fields inside a payment provider's frame are read and numbered \
                          with the page (marked \"in a frame of\" its site) and filled alike. Never press pay or place an order without \
                          the person's yes in this chat.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "card": { "type": "string", "description": "The card's name or last four digits, when the person keeps several or the card has a note." },
                    "number": field("the card number"),
                    "expiry": field("the expiry as one field (MM/YY)"),
                    "month": field("the expiry month, when month and year are apart"),
                    "year": field("the expiry year, when month and year are apart"),
                    "cvc": field("the security code"),
                    "name": field("the name on the card")
                },
                "required": ["number"]
            }),
        },
        Tool {
            name: "browser_card_declined",
            description: "Tell the vault that the page you are on turned the person's card down, so they see it on the card and you pick \
                          another next time. Say why, as the page said it.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "reason": { "type": "string", "enum": ["declined", "expired", "details"], "description": "declined: the bank or site refused it; expired: the site said it is out of date; details: the site said a detail is wrong." },
                    "card": { "type": "string", "description": "The card's name or last four digits, when the person keeps several." }
                },
                "required": ["reason"]
            }),
        },
    ]
}

/// A card as the bot reads it when it must choose: its name, a site's refusal, the person's note.
fn line(o: &Open) -> String {
    let c = &o.card;
    let mut out = format!("- {}", name_of(c));
    if let Some(p) = &c.problem {
        let why = match p.reason {
            CardProblemReason::Declined => "declined",
            CardProblemReason::Expired => "said to be expired",
            CardProblemReason::Details => "its details were said to be wrong",
            CardProblemReason::Other => "refused",
        };
        out.push_str(&format!(" [{why} on {}]", p.site));
    }
    if let Some(n) = &c.note {
        out.push_str(&format!(" (when to use: {n})"));
    }
    out
}

/// The card to use: the one named by its name or last four digits, or the only one. A card with a note or a site's
/// refusal is never taken unnamed, so the bot reads those first.
fn pick<'a>(all: &'a [Open], named: Option<&str>, tool: &str) -> anyhow::Result<&'a Open> {
    let lines = || all.iter().map(line).collect::<Vec<_>>().join("\n");
    if all.is_empty() {
        bail!("The person keeps no payment card in their vault. Ask them to pay themselves, or to add a card in Settings, under the vault.");
    }
    let found: Vec<&Open> = match named.map(|n| fold(n.trim())) {
        Some(n) => all.iter().filter(|o| o.card.last4 == n || fold(&o.card.label) == n || fold(&name_of(&o.card)) == n).collect(),
        None => all.iter().collect(),
    };
    match found.as_slice() {
        [one] if named.is_some() || (one.card.note.is_none() && one.card.problem.is_none()) => Ok(one),
        _ => bail!("Call {tool} again with card set to one of the person's cards (read each one's note and any refusal first):\n{}", lines()),
    }
}

/// Lower case without a language's own rules, Turkish letters as their plain ones, so "YIL", "yıl" and "Yıl" match.
fn fold(v: &str) -> String {
    v.to_lowercase()
        .chars()
        .filter(|c| *c != '\u{307}')
        .map(|c| match c {
            'ı' => 'i',
            'ç' => 'c',
            'ğ' => 'g',
            'ö' => 'o',
            'ş' => 's',
            'ü' => 'u',
            other => other,
        })
        .collect()
}

/// What a page says a field is, as the page reader finds it.
#[derive(Default)]
struct FieldInfo {
    tag: String,
    kind: String,
    role: String,
    autocomplete: String,
    /// Its name, id, placeholder, label and title together, folded.
    words: String,
    placeholder: String,
    max_length: i64,
    /// Where the form sends itself: its action, and that of each of its buttons that names its own (`formaction`),
    /// one placed outside the form and joined to it by `form` included.
    actions: Vec<String>,
    /// The form, or one of its buttons, sends by GET, which puts what it holds in the address.
    by_get: bool,
}

/// Whether a field the page describes so says it is `part` of a card: its autofill name is that part's, or it has
/// none and its words name the part. A search box, a list where a list cannot be, or a field named for anything else
/// is refused.
fn names_part(part: &str, f: &FieldInfo) -> bool {
    let tag_fits = match f.tag.as_str() {
        "INPUT" => matches!(f.kind.as_str(), "text" | "tel" | "number" | "password" | ""),
        "SELECT" => matches!(part, "month" | "year"),
        _ => false,
    };
    if !tag_fits || f.role == "searchbox" || f.kind == "search" {
        return false;
    }
    let named: Vec<&str> = f
        .autocomplete
        .split_whitespace()
        .filter(|w| !(w.starts_with("section-") || matches!(*w, "shipping" | "billing" | "on" | "off")))
        .collect();
    let own = match part {
        "number" => "cc-number",
        "expiry" => "cc-exp",
        "month" => "cc-exp-month",
        "year" => "cc-exp-year",
        "cvc" => "cc-csc",
        _ => "cc-name",
    };
    if !named.is_empty() {
        return named.contains(&own);
    }
    let w = f.words.as_str();
    let tokens: Vec<&str> = w.split(|c: char| !c.is_alphanumeric()).filter(|t| !t.is_empty()).collect();
    let has = |list: &[&str]| list.iter().any(|x| w.contains(x));
    let token = |list: &[&str]| tokens.iter().any(|t| list.contains(t));
    match part {
        "number" => {
            has(&["cardnumber", "card number", "card-number", "card_number", "card num", "ccnum", "cc-num", "cc_num", "kart no", "kartno", "kart numara", "kartnumara"])
                || token(&["pan"])
        }
        "expiry" => has(&["expir", "exp date", "exp-date", "exp_date", "expdate", "son kullanma", "mm/yy", "mm / yy", "mm/jj", "ablauf", "caducidad", "validade", "scadenza"]) || token(&["skt"]),
        "month" => has(&["month", "exp-m", "exp_m", "expm"]) || token(&["mm", "ay", "monat", "mes", "mois", "mese"]),
        "year" => has(&["year", "exp-y", "exp_y", "expy", "yil"]) || token(&["yy", "yyyy", "jahr", "ano", "annee", "anno"]),
        "cvc" => has(&["cvc", "cvv", "csc", "cv2", "security code", "securitycode", "security-code", "card code", "guvenlik"]),
        _ => has(&["holder", "name on", "nameon", "card name", "cardname", "cc-name", "ccname", "cc name", "kart sahibi", "kartsahibi", "sahibi", "ad soyad"]),
    }
}

/// The field of number `n` if it says it is `part` of a card and its form sends over https.
async fn field(s: &mut Session, n: u64, part: &str) -> anyhow::Result<(String, FieldInfo)> {
    let handle = numbered(s, n).await?;
    let r = s
        .call(
            "Runtime.callFunctionOn",
            json!({
                "objectId": handle,
                "returnByValue": true,
                "functionDeclaration": "function () { const a = k => this.getAttribute(k) || ''; const labels = this.labels ? [...this.labels].map(l => l.textContent || '').join(' ') : ''; \
                    return { tag: this.tagName, kind: this.tagName === 'INPUT' ? a('type').toLowerCase() : '', role: a('role').toLowerCase(), autocomplete: a('autocomplete').toLowerCase(), \
                    words: [a('name'), a('id'), a('placeholder'), a('aria-label'), a('title'), labels].join(' '), placeholder: a('placeholder'), maxLength: this.maxLength || 0, \
                    actions: this.form ? [this.form.action, ...[...this.form.elements].filter(e => e.hasAttribute('formaction')).map(e => e.formAction)] : [], \
                    byGet: !!this.form && ((this.form.getAttribute('method') || '').toLowerCase() === 'get' || [...this.form.elements].some(e => (e.getAttribute('formmethod') || '').toLowerCase() === 'get')) }; }"
            }),
        )
        .await?;
    let v = r.pointer("/result/value").cloned().unwrap_or_default();
    let get = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
    let info = FieldInfo {
        tag: get("tag"),
        kind: get("kind"),
        role: get("role"),
        autocomplete: get("autocomplete"),
        words: fold(&get("words")),
        placeholder: fold(&get("placeholder")),
        max_length: v.get("maxLength").and_then(Value::as_i64).unwrap_or(0),
        actions: v.get("actions").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect()).unwrap_or_default(),
        by_get: v.get("byGet").and_then(Value::as_bool).unwrap_or(false),
    };
    if !names_part(part, &info) {
        let what = match part {
            "number" => "a card number",
            "expiry" => "a card's expiry",
            "month" => "a card's expiry month",
            "year" => "a card's expiry year",
            "cvc" => "a card's security code",
            _ => "the name on a card",
        };
        bail!("Field {n} does not say it is for {what}, so nothing was filled; give the number of the right field, or ask the person to type the card.");
    }
    if info.by_get && matches!(part, "number" | "cvc") {
        bail!("Field {n}'s form sends by GET, which would put the card in the page's address, so nothing was filled.");
    }
    if let Some(action) = info.actions.iter().find(|a| !a.is_empty() && !a.to_ascii_lowercase().starts_with("javascript:") && !secure(a)) {
        bail!("Field {n}'s form sends to {action}, not over https, so nothing was filled.");
    }
    Ok((handle, info))
}

/// The origin of the frames the card's fields are in, none when they are all of the page itself. A card goes into the
/// frames of one site only: a payment provider splits its fields over frames of its own, and a field of another
/// site's frame beside them (an advert, a widget) is no part of that form.
fn one_provider(s: &Session, given: &[(&str, u64)]) -> anyhow::Result<Option<String>> {
    let origins = crate::browser_frames::origins(s, given.iter().map(|(_, n)| *n));
    match origins.as_slice() {
        [] => Ok(None),
        [one] => Ok(Some(one.clone())),
        many => bail!("The card's fields are in frames of different sites ({}), so nothing was filled; give the fields of one form.", many.join(", ")),
    }
}

/// A card's expiry written as its field asks: in the form its placeholder shows (`MM/YY`, `MM / YYYY`, `MMYY`, an
/// example such as `12/25`), else by the length the field takes (4 `MMYY`, 6 `MMYYYY`, 7 or more `MM/YYYY`). A
/// placeholder of words ("Expiry date", "Son kullanma tarihi") shows no form, and the length decides.
fn expiry_text(placeholder: &str, max_length: i64, mm: &str, yyyy: &str) -> String {
    let yy = &yyyy[yyyy.len().saturating_sub(2)..];
    let p = placeholder.trim();
    // The letters a form is written with: month and year, as M and Y, or a language's own (AA, JJ).
    let form = !p.is_empty() && p.chars().all(|c| "mayj0123456789/-. ".contains(c));
    let lettered = p.chars().any(|c| c.is_alphabetic());
    let digits = p.chars().filter(char::is_ascii_digit).count();
    let (long, sep) = if form && (lettered || digits >= 4) {
        let sep: String = p.chars().skip_while(|c| c.is_alphanumeric()).take_while(|c| !c.is_alphanumeric()).collect();
        let year = p.chars().rev().take_while(|c| c.is_alphanumeric()).count();
        // A field written without a mark between (MMYY) has its year as what follows the month's two places.
        let year = if sep.is_empty() { p.chars().count().saturating_sub(2) } else { year };
        (year >= 4, sep)
    } else {
        match max_length {
            4 => (false, String::new()),
            6 => (true, String::new()),
            7.. => (true, "/".to_owned()),
            _ => (false, "/".to_owned()),
        }
    };
    let text = format!("{mm}{sep}{}", if long { yyyy } else { yy });
    // A field too short for the form taken gets the shortest that fits.
    if max_length > 0 && text.chars().count() as i64 > max_length {
        let short = format!("{mm}/{yy}");
        return if short.len() as i64 <= max_length { short } else { format!("{mm}{yy}") };
    }
    text
}

/// Picks the option of a list that names `wanted` (a month as 3, 03 or "March 03", a year as 2034 or 34).
async fn choose(s: &mut Session, list: &str, wanted: &[u32]) -> anyhow::Result<bool> {
    let r = s
        .call(
            "Runtime.callFunctionOn",
            json!({
                "objectId": list,
                "returnByValue": true,
                "arguments": [{ "value": wanted }],
                "functionDeclaration": "function (wanted) { const names = o => [o.value, o.text].flatMap(x => (x || '').match(/\\d+/g) || []).map(Number); \
                    const o = [...this.options].find(o => names(o).some(n => wanted.includes(n))); if (!o) return false; this.value = o.value; \
                    this.dispatchEvent(new Event('input', { bubbles: true })); this.dispatchEvent(new Event('change', { bubbles: true })); return true; }"
            }),
        )
        .await?;
    Ok(r.pointer("/result/value").and_then(Value::as_bool).unwrap_or(false))
}

pub async fn call(app: &App, caller: &Caller, name: &str, args: &Value) -> anyhow::Result<String> {
    match name {
        "browser_card_declined" => declined(app, caller, args).await,
        _ => fill(app, caller, args).await,
    }
}

/// The cards the bot may use of those the person keeps.
async fn given_to(app: &App, caller: &Caller) -> anyhow::Result<Vec<Open>> {
    let allowed = vault_access::of(app, caller).await?;
    let mut all = payment_cards::of(app, &caller.person).await?;
    let kept = !all.is_empty();
    all.retain(|o| allowed.own(VaultKind::Card, &o.card.id));
    if kept && all.is_empty() {
        bail!(vault_access::held_back("payment cards"));
    }
    Ok(all)
}

async fn fill(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    // A message from another bot, a routine's turn or work going on after the turn could use the card unseen.
    if !cards::person_here(app, caller).await {
        bail!("A card is filled only while the person reads this chat (not in a routine or for another bot); ask them to pay themselves.");
    }
    let mut given: Vec<(&str, u64)> = vec![];
    for part in PARTS {
        if let Some(v) = args.get(*part).filter(|v| !v.is_null()) {
            given.push((part, v.as_u64().filter(|n| *n >= 1).with_context(|| format!("{part} is a field's number."))?));
        }
    }
    if !given.iter().any(|(p, _)| *p == "number") {
        bail!("Give the number of the card number's field.");
    }
    let bot = caller.bot.as_str();
    let (url, host) = with_page(app, bot, async |s| here(s).await).await?;
    if !secure(&url) {
        bail!("The page is not on https, so no card is filled into it.");
    }
    let site = crate::vault_logins::site_of(&host, crate::connections::private_allowed(app, &caller.person)).map_err(|e| anyhow::anyhow!("No card is filled on {host}: {e}"))?;
    let all = given_to(app, caller).await?;
    let o = pick(&all, args["card"].as_str().filter(|n| !n.trim().is_empty()), "browser_fill_card")?;
    let (c, secret) = (o.card.clone(), o.secret.clone());
    if secret.number.is_empty() {
        bail!("The card {} cannot be opened on this server; ask the person to add it again.", name_of(&c));
    }
    if expired(&c, payment_cards::this_month()) {
        bail!("The card {} is out of date ({:02}/{}); ask the person for another.", name_of(&c), c.exp_month, c.exp_year);
    }
    for (part, _) in &given {
        match *part {
            "cvc" if secret.cvc.is_none() => bail!("No security code is kept for {}; leave that field out and ask the person to type it.", name_of(&c)),
            "name" if secret.holder.is_none() => bail!("No name on the card is kept for {}; leave that field out and ask the person to type it.", name_of(&c)),
            _ => {}
        }
    }
    // Every field is looked at before the person is asked, so a wrong one costs them no question.
    let provider = with_page(app, bot, async |s| {
        for (part, n) in &given {
            field(s, *n, part).await?;
        }
        one_provider(s, &given)
    })
    .await?;
    if !c.sites.iter().any(|s| s == &site) {
        let locale = app.locales.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&caller.person).copied().unwrap_or_default();
        let question = Text::with(Key::PaymentCardFillAsk, [("bot", bot_name(app, caller).await), ("card", name_of(&c)), ("site", site.clone())]).render(locale);
        // The person sees whose frame the card goes into, when it is a payment provider's inside the shop's page.
        let detail = provider.as_deref().map(|p| Text::with(Key::PaymentCardFillFrame, [("frame", crate::browser_frames::site(p))]).render(locale)).unwrap_or_default();
        match cards::allow_on_site(app, caller, &question, &detail).await? {
            Allowed::Once => {}
            Allowed::Always => payment_cards::allow_site(app, &caller.person, &c.id, &site).await?,
            Allowed::No => return Ok("The person did not allow it; nothing was filled.".into()),
            Allowed::Expired => return Ok("Nobody answered; nothing was filled.".into()),
        }
    }
    vault_access::still(app, caller, VaultKind::Card, &c.id).await?;
    let (mm, yyyy) = (format!("{:02}", c.exp_month), c.exp_year.to_string());
    let yy = yyyy[yyyy.len().saturating_sub(2)..].to_owned();
    let done = with_page(app, bot, async |s| {
        let (url, host) = here(s).await?;
        if !secure(&url) || !crate::vault_logins::site_has(&site, &host) {
            bail!("The page moved to {url} while the person was asked, so nothing was filled.");
        }
        // Hidden from what the bot reads from here on, however the page shows them.
        s.hide.push((secret.number.clone(), CARD_HIDDEN));
        if let Some(cvc) = &secret.cvc {
            s.hide.push((cvc.clone(), CARD_HIDDEN));
        }
        // The fields' frames are still those the person was shown; each field's frame is asked of the browser again
        // as it is typed into.
        if one_provider(s, &given)? != provider {
            bail!("The card's fields are no longer in the frames the person was shown, so nothing was filled; read the page again.");
        }
        for (part, n) in &given {
            let (handle, info) = field(s, *n, part).await?;
            if info.tag == "SELECT" {
                let wanted = if *part == "month" { vec![c.exp_month] } else { vec![c.exp_year, c.exp_year % 100] };
                if !choose(s, &handle, &wanted).await? {
                    bail!("Field {n} has no option for the card's expiry {mm}/{yyyy}; ask the person to choose it.");
                }
                continue;
            }
            let value = match *part {
                "number" => secret.number.clone(),
                "expiry" => expiry_text(&info.placeholder, info.max_length, &mm, &yyyy),
                "month" => mm.clone(),
                "year" if info.max_length == 2 || (info.placeholder.contains("yy") && !info.placeholder.contains("yyyy")) => yy.clone(),
                "year" => yyyy.clone(),
                "cvc" => secret.cvc.clone().unwrap_or_default(),
                _ => secret.holder.clone().unwrap_or_default(),
            };
            type_into_provider(s, &handle, &value, &site, provider.as_deref()).await?;
        }
        let parts: Vec<&str> = given.iter().map(|(p, _)| *p).collect();
        let inside = provider.as_deref().map(|p| format!(" (in a frame of {})", crate::browser_frames::site(p))).unwrap_or_default();
        finish(s, false, format!("Filled {} on {site}{inside}: {}. Ask the person before you pay or place the order.", name_of(&c), parts.join(", "))).await
    })
    .await?;
    payment_cards::used(app, &c.id).await;
    vault_access::used(app, caller, Used { kind: VaultKind::Card, item: &c.id, name: &name_of(&c), place: &site }).await;
    Ok(done)
}

/// Marks the card the page's site turned down; the site is the page's own, never the bot's word.
async fn declined(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let reason = match args["reason"].as_str() {
        Some("declined") => CardProblemReason::Declined,
        Some("expired") => CardProblemReason::Expired,
        Some("details") => CardProblemReason::Details,
        _ => bail!("reason is declined, expired or details."),
    };
    let (_, host) = with_page(app, caller.bot.as_str(), async |s| here(s).await).await?;
    let site = crate::vault_logins::site_of(&host, true).unwrap_or(host);
    let all = given_to(app, caller).await?;
    let named = args["card"].as_str().filter(|n| !n.trim().is_empty());
    // Which card was refused is known only by name when there are several, the note or not.
    let o = match (named, all.as_slice()) {
        (None, [one]) => one,
        _ => pick(&all, named, "browser_card_declined")?,
    };
    payment_cards::flag(app, &caller.person, &o.card.id, reason, &site).await?;
    Ok(format!("Noted on {} that {site} turned it down; the person sees it in their vault.", name_of(&o.card)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_expiry_is_written_as_its_field_asks() {
        let e = |p: &str, max: i64| expiry_text(&fold(p), max, "07", "2031");
        assert_eq!(e("MM/YY", 0), "07/31");
        assert_eq!(e("MM / YY", 7), "07 / 31");
        assert_eq!(e("MM/YYYY", 0), "07/2031");
        assert_eq!(e("AA/YYYY", 0), "07/2031");
        assert_eq!(e("MMYY", 4), "0731");
        assert_eq!(e("12/25", 5), "07/31");
        assert_eq!(e("", 4), "0731");
        assert_eq!(e("", 6), "072031");
        assert_eq!(e("", 7), "07/2031");
        assert_eq!(e("", 0), "07/31");
        assert_eq!(e("MM/YYYY", 5), "07/31");
        // Words show no form: the field's length decides.
        assert_eq!(e("Expiry date", 5), "07/31");
        assert_eq!(e("Son kullanma tarihi", 0), "07/31");
        assert_eq!(e("Expiration", 4), "0731");
        assert_eq!(e("MM/JJ", 0), "07/31");
    }

    fn info(tag: &str, kind: &str, autocomplete: &str, words: &str) -> FieldInfo {
        FieldInfo { tag: tag.into(), kind: kind.into(), autocomplete: autocomplete.into(), words: fold(words), ..Default::default() }
    }

    #[test]
    fn a_field_must_say_it_is_that_part_of_a_card() {
        assert!(names_part("number", &info("INPUT", "text", "cc-number", "")));
        assert!(names_part("number", &info("INPUT", "tel", "", "cardnumber Card number")));
        assert!(names_part("number", &info("INPUT", "text", "", "Kart Numarası")));
        assert!(names_part("cvc", &info("INPUT", "password", "", "cvv")));
        assert!(names_part("cvc", &info("INPUT", "text", "", "Güvenlik kodu")));
        assert!(names_part("year", &info("SELECT", "", "", "Yıl")));
        assert!(names_part("month", &info("SELECT", "", "billing cc-exp-month", "")));
        assert!(names_part("expiry", &info("INPUT", "text", "", "exp MM/YY")));
        assert!(names_part("name", &info("INPUT", "text", "cc-name", "")));
        // A field with nothing saying what it is, one named for something else, a search box or a comment box gets nothing.
        assert!(!names_part("number", &info("INPUT", "text", "", "q")));
        assert!(!names_part("number", &info("INPUT", "text", "email", "card number")));
        assert!(!names_part("cvc", &info("INPUT", "text", "cc-number", "cvc")));
        assert!(!names_part("number", &info("INPUT", "search", "", "card number")));
        assert!(!names_part("number", &info("TEXTAREA", "", "", "card number")));
        assert!(!names_part("expiry", &info("SELECT", "", "", "expiry")));
        assert!(!names_part("name", &info("INPUT", "text", "", "Your name")));
    }

    #[test]
    fn a_card_with_a_note_or_a_refusal_is_used_only_by_name() {
        let card = |label: &str, last4: &str| Open { card: protocol::PaymentCard { label: label.into(), last4: last4.into(), ..Default::default() }, secret: Default::default() };
        let one = vec![card("", "4242")];
        assert_eq!(pick(&one, None, "t").unwrap().card.last4, "4242");
        let mut noted = vec![card("İş", "4242")];
        noted[0].card.note = Some("only for work".into());
        assert!(pick(&noted, None, "t").err().unwrap().to_string().contains("only for work"));
        assert_eq!(pick(&noted, Some("iş"), "t").unwrap().card.last4, "4242");
        let two = vec![card("", "4242"), card("", "4444")];
        assert!(pick(&two, None, "t").is_err());
        assert_eq!(pick(&two, Some("4444"), "t").unwrap().card.last4, "4444");
        assert!(pick(&[], None, "t").err().unwrap().to_string().contains("no payment card"));
    }
}
