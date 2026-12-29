//! Filling a form with the person's contact details (`contact_details`): the server types each part the bot names
//! into the field the bot points at, only while the person reads the chat, on an https page, and on a site the person
//! agreed to on a card (this once, or from now on). A field must be one that part can go in: a password's, a card's
//! or a field the page names as another part is refused.

use crate::App;
use crate::browser::{Session, with_page};
use crate::browser_login::{bot_name, finish, frame_allows, here, numbered, secure, type_into};
use crate::cards::{self, Allowed};
use crate::contact_details::{self, name_of};
use crate::vault_access::{self, Used};
use crate::mcp::{Caller, Tool};
use anyhow::{Context, bail};
use i18n::{Key, Text};
use protocol::{ContactDetails, VaultKind};
use serde_json::{Value, json};

pub fn is_tool(name: &str) -> bool {
    name == "browser_fill_contact"
}

/// The parts a field can be given, as the bot names them.
const PARTS: &[&str] = &["name", "given_name", "family_name", "email", "phone", "organization", "address", "address1", "address2", "city", "region", "postal_code", "country"];

pub fn tools() -> Vec<Tool> {
    vec![Tool {
        name: "browser_fill_contact",
        description: "Fill the person's contact details, kept in their vault, into fields of the page you are on: read the page, then give \
                      each field's number and the part that goes in it. The server types them. The first time on a site the person \
                      is asked on a card (this once, or from now on). Only while the person reads this chat, on https. A part \
                      the record does not have is left empty and named in the answer; ask the person for it in the chat.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "contact": { "type": "string", "description": "The record's name, when the person keeps several." },
                "fields": {
                    "type": "array",
                    "minItems": 1,
                    "maxItems": 20,
                    "items": {
                        "type": "object",
                        "properties": {
                            "n": { "type": "integer", "minimum": 1, "description": "The field's number from the last read." },
                            "part": { "type": "string", "enum": PARTS, "description": "name is the given and family name together; address the street lines together." },
                            "which": { "type": "integer", "minimum": 1, "description": "For email and phone: which of the record's addresses or numbers, 1 (the main one) when left out." }
                        },
                        "required": ["n", "part"]
                    }
                }
            },
            "required": ["fields"]
        }),
    }]
}

/// The value a part has in a record; empty when it has none.
fn value(c: &ContactDetails, part: &str, which: usize) -> String {
    let p = &c.parts;
    let join = |a: &str, b: &str, by: &str| [a, b].iter().filter(|v| !v.is_empty()).copied().collect::<Vec<_>>().join(by);
    match part {
        "name" => join(&p.given_name, &p.family_name, " "),
        "given_name" => p.given_name.clone(),
        "family_name" => p.family_name.clone(),
        "email" => p.emails.get(which.saturating_sub(1)).cloned().unwrap_or_default(),
        "phone" => p.phones.get(which.saturating_sub(1)).cloned().unwrap_or_default(),
        "organization" => p.organization.clone(),
        "address" => join(&p.address1, &p.address2, ", "),
        "address1" => p.address1.clone(),
        "address2" => p.address2.clone(),
        "city" => p.city.clone(),
        "region" => p.region.clone(),
        "postal_code" => p.postal_code.clone(),
        "country" => p.country.clone(),
        _ => String::new(),
    }
}

/// The autofill names a page gives a field that this part may go in.
fn autofill(part: &str) -> &'static [&'static str] {
    match part {
        "name" => &["name"],
        "given_name" => &["given-name", "name"],
        "family_name" => &["family-name"],
        "email" => &["email", "username"],
        "phone" => &["tel", "tel-national", "tel-local"],
        "organization" => &["organization"],
        "address" | "address1" => &["street-address", "address-line1"],
        "address2" => &["address-line2"],
        "city" => &["address-level2"],
        "region" => &["address-level1"],
        "postal_code" => &["postal-code"],
        "country" => &["country", "country-name"],
        _ => &[],
    }
}

/// Whether a field a page describes so can take `part`: a text field (a list for a city, region or country; a text
/// box for the street), not a search box, and not one whose autofill name is another part's, a card's or a password's.
fn fits(part: &str, tag: &str, kind: &str, role: &str, autocomplete: &str) -> bool {
    let tag_fits = match tag {
        "INPUT" => matches!(kind, "text" | "email" | "tel" | "number" | ""),
        "TEXTAREA" => matches!(part, "address" | "address1"),
        "SELECT" => matches!(part, "city" | "region" | "country"),
        _ => false,
    };
    let named: Vec<&str> = autocomplete
        .split_whitespace()
        .filter(|w| !(w.starts_with("section-") || matches!(*w, "shipping" | "billing" | "home" | "work" | "mobile" | "on" | "off")))
        .collect();
    let other = !named.is_empty() && !named.iter().any(|w| autofill(part).contains(w));
    tag_fits && role != "searchbox" && !other
}

/// The field of number `n` if `part` can go in it, and whether it is a list.
async fn field(s: &mut Session, n: u64, part: &str) -> anyhow::Result<(String, bool)> {
    let handle = numbered(s, n).await?;
    let r = s
        .call(
            "Runtime.callFunctionOn",
            json!({ "objectId": handle, "returnByValue": true, "functionDeclaration": "function () { return { tag: this.tagName, kind: this.tagName === 'INPUT' ? (this.getAttribute('type') || '').toLowerCase() : '', role: (this.getAttribute('role') || '').toLowerCase(), autocomplete: (this.getAttribute('autocomplete') || '').toLowerCase(), action: this.form ? this.form.action : '', shut: !!(this.disabled || this.readOnly || this.closest('fieldset:disabled, [inert]')) }; }" }),
        )
        .await?;
    let info = r.pointer("/result/value").cloned().unwrap_or_default();
    let get = |k: &str| info.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
    // A field that cannot take focus or words would leave what is typed to whichever field has the focus.
    if info.get("shut").and_then(Value::as_bool).unwrap_or(false) {
        bail!("Field {n} is disabled or read-only, so nothing was filled; give the number of a field that can be written in.");
    }
    if !fits(part, &get("tag"), &get("kind"), &get("role"), &get("autocomplete")) {
        bail!("Field {n} is not one the {} can go in, so nothing was filled; give the number of the right field.", part.replace('_', " "));
    }
    let action = get("action");
    if !action.is_empty() && !action.to_ascii_lowercase().starts_with("javascript:") && !secure(&action) {
        bail!("Field {n}'s form sends to {action}, not over https, so nothing was filled.");
    }
    Ok((handle, get("tag") == "SELECT"))
}

/// Picks the option of a list whose value or words are `wanted`, case and accents aside; false when none is.
async fn choose(s: &mut Session, list: &str, wanted: &str) -> anyhow::Result<bool> {
    let r = s
        .call(
            "Runtime.callFunctionOn",
            json!({
                "objectId": list,
                "returnByValue": true,
                "arguments": [{ "value": wanted }],
                "functionDeclaration": "function (wanted) { const fold = v => (v || '').toLocaleLowerCase('tr').normalize('NFKD').replace(/\\p{M}/gu, '').trim(); const w = fold(wanted); const o = [...this.options].find(o => fold(o.value) === w || fold(o.text) === w); if (!o) return false; this.value = o.value; this.dispatchEvent(new Event('input', { bubbles: true })); this.dispatchEvent(new Event('change', { bubbles: true })); return true; }"
            }),
        )
        .await?;
    Ok(r.pointer("/result/value").and_then(Value::as_bool).unwrap_or(false))
}

struct Want {
    n: u64,
    part: String,
    which: usize,
}

fn wants(args: &Value) -> anyhow::Result<Vec<Want>> {
    let list = args["fields"].as_array().filter(|l| !l.is_empty() && l.len() <= 20).context("Give 1 to 20 fields.")?;
    list.iter()
        .map(|f| {
            let n = f["n"].as_u64().context("Each field needs its number n.")?;
            let part = f["part"].as_str().filter(|p| PARTS.contains(p)).with_context(|| format!("A field's part is one of: {}.", PARTS.join(", ")))?;
            Ok(Want { n, part: part.to_owned(), which: f["which"].as_u64().unwrap_or(1).max(1) as usize })
        })
        .collect()
}

/// The record to fill: the one named, or the only one.
fn pick<'a>(all: &'a [ContactDetails], named: Option<&str>) -> anyhow::Result<&'a ContactDetails> {
    let lines = || {
        all.iter()
            .map(|c| match &c.note {
                Some(n) => format!("- {} (when to use: {n})", name_of(c)),
                None => format!("- {}", name_of(c)),
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    match (named, all) {
        (_, []) => bail!("The person keeps no contact details in their vault. Ask for what the form needs in the chat; they can also add their details in Settings, under the vault."),
        (Some(n), _) => all.iter().find(|c| name_of(c).to_lowercase() == n.trim().to_lowercase()).with_context(|| format!("No record is called {n}; the person keeps:\n{}", lines())),
        (None, [one]) => Ok(one),
        (None, _) => bail!("The person keeps several records of contact details; call browser_fill_contact again with contact set to one of:\n{}", lines()),
    }
}

pub async fn call(app: &App, caller: &Caller, _name: &str, args: &Value) -> anyhow::Result<String> {
    // A message from another bot or a routine's turn could read the details back from the page.
    if !cards::person_here(app, caller).await {
        bail!("Contact details are filled only while the person reads this chat (not in a routine or for another bot); ask them to fill the form instead.");
    }
    let wants = wants(args)?;
    let bot = caller.bot.as_str();
    let (url, host) = with_page(app, bot, async |s| here(s).await).await?;
    if !secure(&url) {
        bail!("The page is not on https, so nothing is filled into it from the vault.");
    }
    let site = crate::vault_logins::site_of(&host, crate::connections::private_allowed(app, &caller.person)).map_err(|e| anyhow::anyhow!("Nothing is filled on {host}: {e}"))?;
    let allowed = vault_access::of(app, caller).await?;
    let mut all = contact_details::of(app, &caller.person).await?;
    let kept = !all.is_empty();
    all.retain(|c| allowed.own(VaultKind::Contact, &c.id));
    if kept && all.is_empty() {
        bail!(vault_access::held_back("contact details"));
    }
    let c = pick(&all, args["contact"].as_str().filter(|n| !n.trim().is_empty()))?.clone();
    let (given, missing): (Vec<&Want>, Vec<&Want>) = wants.iter().partition(|w| !value(&c, &w.part, w.which).is_empty());
    let missing: Vec<String> = missing.iter().map(|w| w.part.replace('_', " ")).collect();
    if given.is_empty() {
        bail!("The record {} has none of these: {}. Ask the person for them in the chat.", name_of(&c), missing.join(", "));
    }
    // Every field is looked at before the person is asked, so a wrong one costs them no question.
    with_page(app, bot, async |s| {
        for w in &given {
            field(s, w.n, &w.part).await?;
        }
        anyhow::Ok(())
    })
    .await?;
    if !c.sites.iter().any(|s| s == &site) {
        let locale = app.locales.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&caller.person).copied().unwrap_or_default();
        let parts: Vec<String> = given.iter().map(|w| Text::from(part_key(&w.part)).render(locale)).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
        let question = Text::with(Key::ContactFillAsk, [("bot", bot_name(app, caller).await), ("contact", name_of(&c)), ("site", site.clone()), ("parts", parts.join(", "))]).render(locale);
        match cards::allow_on_site(app, caller, &question, "").await? {
            Allowed::Once => {}
            Allowed::Always => contact_details::allow_site(app, &caller.person, &c.id, &site).await?,
            Allowed::No => return Ok("The person did not allow it; nothing was filled.".into()),
            Allowed::Expired => return Ok("Nobody answered; nothing was filled.".into()),
        }
    }
    vault_access::still(app, caller, VaultKind::Contact, &c.id).await?;
    let done = with_page(app, bot, async |s| {
        let mut unmatched = vec![];
        let (url, host) = here(s).await?;
        if !secure(&url) || !crate::vault_logins::site_has(&site, &host) {
            bail!("The page moved to {url} while the person was asked, so nothing was filled.");
        }
        for w in &given {
            let (handle, list) = field(s, w.n, &w.part).await?;
            let v = value(&c, &w.part, w.which);
            if list {
                // A list in a frame is chosen in with no typing, so its frame is held to the site here, as a field's
                // is when it is typed into.
                frame_allows(s, &handle, &site, None).await?;
                s.call("Runtime.callFunctionOn", json!({ "objectId": handle, "functionDeclaration": "function () { this.scrollIntoView({ block: 'center' }); }" })).await?;
                if !choose(s, &handle, &v).await? {
                    unmatched.push(format!("{} (field {}: no option is {v})", w.part.replace('_', " "), w.n));
                }
            } else {
                type_into(s, &handle, &v, &site).await?;
            }
        }
        let mut said = format!("Filled from {}: {}.", name_of(&c), given.iter().map(|w| w.part.replace('_', " ")).collect::<Vec<_>>().join(", "));
        if !missing.is_empty() {
            said.push_str(&format!(" The record has no {}; ask the person in the chat.", missing.join(", ")));
        }
        if !unmatched.is_empty() {
            said.push_str(&format!(" Not chosen: {}.", unmatched.join("; ")));
        }
        finish(s, false, said).await
    })
    .await?;
    contact_details::used(app, &c.id).await;
    vault_access::used(app, caller, Used { kind: VaultKind::Contact, item: &c.id, name: &name_of(&c), place: &site }).await;
    Ok(done)
}

fn part_key(part: &str) -> Key {
    match part {
        "name" => Key::ContactPartName,
        "given_name" => Key::ContactPartGivenName,
        "family_name" => Key::ContactPartFamilyName,
        "email" => Key::ContactPartEmail,
        "phone" => Key::ContactPartPhone,
        "organization" => Key::ContactPartOrganization,
        "address" | "address1" | "address2" => Key::ContactPartAddress,
        "city" => Key::ContactPartCity,
        "region" => Key::ContactPartRegion,
        "postal_code" => Key::ContactPartPostalCode,
        _ => Key::ContactPartCountry,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_takes_a_part_only_when_its_kind_and_autofill_name_allow_it() {
        assert!(fits("email", "INPUT", "email", "", "email"));
        assert!(fits("given_name", "INPUT", "", "", "shipping given-name"));
        assert!(fits("city", "SELECT", "", "", ""));
        assert!(fits("address", "TEXTAREA", "", "", "street-address"));
        assert!(!fits("email", "INPUT", "password", "", ""));
        assert!(!fits("phone", "INPUT", "text", "", "cc-number"));
        assert!(!fits("email", "INPUT", "text", "searchbox", ""));
        assert!(!fits("phone", "TEXTAREA", "", "", ""));
        assert!(!fits("given_name", "INPUT", "text", "", "family-name"));
    }

    #[test]
    fn a_part_is_made_from_the_record() {
        let c = ContactDetails {
            parts: protocol::ContactParts { given_name: "Ada".into(), family_name: "Lovelace".into(), emails: vec!["a@x.io".into(), "b@x.io".into()], address1: "1 Main St".into(), ..Default::default() },
            ..Default::default()
        };
        assert_eq!(value(&c, "name", 1), "Ada Lovelace");
        assert_eq!(value(&c, "email", 2), "b@x.io");
        assert_eq!(value(&c, "email", 3), "");
        assert_eq!(value(&c, "address", 1), "1 Main St");
    }
}
