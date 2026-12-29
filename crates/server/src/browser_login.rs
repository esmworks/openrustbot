//! Signing in with the person's vault (`vault_logins`): the password and the authenticator's code are typed into the
//! page by the server, so the bot never reads them, and only into a page of the login's own site, over https.
//!
//! Where the page is comes from the browser, not from the page's script, and is looked at again just before typing,
//! so a page that moved away in between is given nothing. What is typed is put out of sight in what the bot is told
//! afterwards (`browser::mask`), and no picture is taken while it shows in plain view.

use crate::App;
use crate::browser::{Session, page, script, with_page};
use crate::browser_requests::REACT;
use crate::cards::{self, Confirmed};
use crate::mcp::{Caller, Tool};
use crate::vault_access::{self, SERVER, Used};
use crate::vault_logins::{self, Opened, is_loopback, site_has};
use anyhow::{Context, bail};
use i18n::{Key, Text};
use protocol::{NewVaultLogin, VaultKind, VaultLogin};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

/// How long a password typed stays out of sight, and a code.
const PASSWORD_HIDDEN: Duration = Duration::from_secs(24 * 3600);
const CODE_HIDDEN: Duration = Duration::from_secs(600);
/// How long a sign-in that asks for the username first is given to show the password field.
const LATER_PASSWORD: Duration = Duration::from_secs(4);
/// A code with less time left than this is not typed; the next one is waited for.
const CODE_MARGIN: u64 = 4;

pub fn is_tool(name: &str) -> bool {
    matches!(name, "browser_login" | "browser_code" | "browser_save_password")
}

pub fn tools() -> Vec<Tool> {
    let n = |what: &str| json!({ "type": "integer", "minimum": 1, "description": format!("The {what} field's number from the last read; found by itself when left out.") });
    let account = json!({ "type": "string", "maxLength": 500, "description": "The username or email of the login to use, when there are several or none is kept yet." });
    vec![
        Tool {
            name: "browser_login",
            description: "Sign in on the page you are on with a login the person keeps in their vault: the server types the \
                          username and password and presses Enter (submit false to leave that to you). You never see the \
                          password. A site that asks in the browser's own sign-in box (HTTP sign-in) is answered the same way. Only on the \
                          login's own site over https. With no login kept for the site, just call it: \
                          the person is asked on one card for the username and the password (give account to fill the \
                          username in), and the login is kept in their vault. Do not ask for them in the chat. When the \
                          page says after a sign-in that the password is wrong, call it once more with refused true: the \
                          person is asked for the right one on the same card, and it takes the kept one's place. Not for \
                          a wrong code, a robot check or a locked account. On a sign-in \
                          that asks for the username first, the username is sent and the password typed when its field comes \
                          (with submit false, only the username is typed).",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "username_n": n("username"),
                    "password_n": n("password"),
                    "account": account.clone(),
                    "refused": { "type": "boolean", "description": "The site said the kept password is wrong; the person is asked for the right one." },
                    "submit": { "type": "boolean" }
                }
            }),
        },
        Tool {
            name: "browser_code",
            description: "Type the code of the site's authenticator into the page, made from the secret the person \
                          keeps with the site's login in their vault, and press Enter (submit false to leave that to you). \
                          You never see the code.",
            input_schema: json!({
                "type": "object",
                "properties": { "n": n("code"), "account": account.clone(), "submit": { "type": "boolean" } }
            }),
        },
        Tool {
            name: "browser_save_password",
            description: "Keep the password now in a password field of the page (one the site suggested, or a new one you \
                          set by its own generator) as the login's password in the person's vault, after they allow it on a \
                          card. The value goes from the page to the vault; you never see it.",
            input_schema: json!({
                "type": "object",
                "properties": { "n": { "type": "integer", "minimum": 1, "description": "The password field's number from the last read." }, "account": account },
                "required": ["n"]
            }),
        },
    ]
}

pub async fn call(app: &App, caller: &Caller, name: &str, args: &Value) -> anyhow::Result<String> {
    let bot = caller.bot.as_str();
    let account = args["account"].as_str().map(str::trim).filter(|a| !a.is_empty()).map(str::to_owned);
    let submit = args["submit"].as_bool().unwrap_or(true);
    let (url, host) = with_page(app, bot, async |s| here_or_asked(s).await).await?;
    if !secure(&url) {
        bail!("The page is not on https, so nothing is typed into it from the vault.");
    }
    let allowed = vault_access::of(app, caller).await?;
    let (logins, held_back): (Vec<VaultLogin>, Vec<VaultLogin>) = vault_logins::for_host(app, &caller.person, &host).await?.into_iter().partition(|l| allowed.own(VaultKind::Login, &l.id));
    // One the person keeps but has not given this bot: it is told so, and the person is not asked to type it again.
    let kept_back = |code: bool| held_back.iter().any(|l| (!code || l.has_totp) && account.as_deref().is_none_or(|a| l.username.eq_ignore_ascii_case(a)));
    // The logins the person's password managers hold for the page, read now; never kept, never copied into the vault.
    let managed = match name {
        "browser_login" | "browser_code" => crate::password_managers::for_host(app, &caller.person, &host, |m| allowed.own(VaultKind::Manager, m)).await,
        _ => vec![],
    };
    // The server's logins this bot was given, which come after the person's own of the same account.
    let shared: Vec<VaultLogin> = vault_logins::for_host(app, SERVER, &host).await?.into_iter().filter(|l| allowed.server(VaultKind::Login, &l.id)).collect();
    let mut known = logins.clone();
    known.extend(managed.iter().filter(|m| !logins.iter().any(|l| l.username.eq_ignore_ascii_case(&m.view.username))).map(|m| m.view.clone()));
    let more: Vec<VaultLogin> = shared.iter().filter(|s| !known.iter().any(|l| l.username.eq_ignore_ascii_case(&s.username))).cloned().collect();
    known.extend(more);
    let open = async |login: &VaultLogin| match managed.iter().find(|m| m.view.id == login.id) {
        Some(m) => anyhow::Ok(vault_logins::Opened { view: m.view.clone(), password: m.password.clone(), totp: m.totp.clone() }),
        None if shared.iter().any(|l| l.id == login.id) => vault_logins::open(app, SERVER, &login.id).await,
        None => vault_logins::open(app, &caller.person, &login.id).await,
    };
    let note_use = async |login: &VaultLogin| {
        vault_logins::used(app, &login.id).await;
        let (kind, item) = vault_access::manager_of(&login.id).map_or((VaultKind::Login, login.id.as_str()), |m| (VaultKind::Manager, m));
        vault_access::used(app, caller, Used { kind, item, name: &login.username, place: &host }).await;
    };
    match name {
        "browser_login" => {
            let kept = choose(&known, account.as_deref(), "browser_login")?.cloned();
            let refused = args["refused"].as_bool().unwrap_or(false);
            if refused && let Some(l) = kept.as_ref().filter(|l| managed.iter().any(|m| m.view.id == l.id)) {
                return Ok(format!(
                    "The password of {} is kept in the person's password manager, which only they change; nothing was typed. Tell them {host} refused it, and sign in again once they say it is changed there.",
                    l.username
                ));
            }
            if refused && let Some(l) = kept.as_ref().filter(|l| shared.iter().any(|s| s.id == l.id)) {
                return Ok(format!("The password of {} is kept by those who look after the server, and only they change it; nothing was typed. Tell the person that {host} refused it.", l.username));
            }
            if kept.is_none() && kept_back(false) {
                bail!(vault_access::held_back(&format!("a login for {host}")));
            }
            let login = match kept.filter(|_| !refused) {
                Some(l) => l,
                None => match ask(app, caller, &host, account.as_deref(), choose(&known, account.as_deref(), "browser_login")?).await? {
                    Ok(l) => l,
                    Err(why) => {
                        // A manager that could not be read may hold the login: the bot says so rather than that there is none.
                        let unread = crate::password_managers::unreadable(app, &caller.person, |m| allowed.own(VaultKind::Manager, m)).await;
                        if unread.is_empty() {
                            return Ok(why);
                        }
                        return Ok(format!(
                            "{why} The person's {} could not be read just now, so its logins were not looked at; the person can check it in Settings › Vault.",
                            unread.join(" and ")
                        ));
                    }
                },
            };
            let opened = open(&login).await?;
            let user_n = args["username_n"].as_u64();
            let pass_n = args["password_n"].as_u64();
            let done = with_page(app, bot, async |s| sign_in(s, &opened, user_n, pass_n, submit).await).await?;
            note_use(&login).await;
            Ok(done)
        }
        "browser_code" => {
            // A vault login without a secret does not hide a manager's login of the same account that keeps one.
            let mut with_code: Vec<VaultLogin> = logins.iter().filter(|l| l.has_totp).cloned().collect();
            let managed_codes: Vec<VaultLogin> = managed
                .iter()
                .map(|m| &m.view)
                .filter(|v| v.has_totp && !with_code.iter().any(|l| l.username.eq_ignore_ascii_case(&v.username)))
                .cloned()
                .collect();
            with_code.extend(managed_codes);
            let shared_codes: Vec<VaultLogin> = shared.iter().filter(|s| s.has_totp && !with_code.iter().any(|l| l.username.eq_ignore_ascii_case(&s.username))).cloned().collect();
            with_code.extend(shared_codes);
            let Some(login) = choose(&with_code, account.as_deref(), "browser_code")? else {
                if kept_back(true) {
                    bail!(vault_access::held_back(&format!("an authenticator secret for {host}")));
                }
                bail!("No login for {host} in the person's vault keeps an authenticator secret; the person can add it to the login in the vault.");
            };
            let opened = open(login).await?;
            let secret = opened.totp.clone().context("the login keeps no authenticator secret")?;
            let mut now = unix();
            if crate::totp::left(now) < CODE_MARGIN {
                tokio::time::sleep(Duration::from_secs(crate::totp::left(now))).await;
                now = unix();
            }
            let code = crate::totp::code(&secret, now);
            let n = args["n"].as_u64();
            let done = with_page(app, bot, async |s| {
                let field = match n {
                    Some(n) => numbered(s, n).await?,
                    None => found(s, &code_field()).await?.context("No code field was found; give its number as n.")?,
                };
                check_field(s, &field, Kind::Code, &opened.view.site).await?;
                s.hide_value(code.clone(), CODE_HIDDEN);
                type_code(s, &field, &code, &opened.view.site).await?;
                finish(s, submit, format!("The code for {} was typed.", opened.view.username)).await
            })
            .await?;
            note_use(login).await;
            Ok(done)
        }
        "browser_save_password" => {
            let n = args["n"].as_u64().context("n is needed")?;
            let site = match logins.first() {
                Some(l) => l.site.clone(),
                None => vault_logins::site_of(&host, crate::connections::private_allowed(app, &caller.person)).map_err(|e| anyhow::anyhow!("No login can be kept for {host}: {e}"))?,
            };
            let (value, site) = with_page(app, bot, async |s| {
                let field = numbered(s, n).await?;
                check_field(s, &field, Kind::Password, &site).await?;
                let r = s.call("Runtime.callFunctionOn", json!({ "objectId": field, "functionDeclaration": "function () { return this.value; }", "returnByValue": true })).await?;
                let value = r.pointer("/result/value").and_then(Value::as_str).unwrap_or_default().to_owned();
                if value.is_empty() {
                    bail!("Field {n} is empty; there is no password to keep.");
                }
                if only_a_mask(&value) {
                    bail!("Field {n} holds only mask characters, which the page put there in place of a password; nothing was kept. Type the new password into it first, or have the person add it in their vault.");
                }
                s.hide_value(value.clone(), PASSWORD_HIDDEN);
                anyhow::Ok((value, site.clone()))
            })
            .await?;
            let (site, username) = match choose(&logins, account.as_deref(), "browser_save_password")? {
                Some(l) => (l.site.clone(), l.username.clone()),
                None => match account {
                    Some(_) if kept_back(false) => bail!(vault_access::held_back(&format!("that login for {host}"))),
                    Some(a) => (site, a),
                    None => bail!("No login for {host} is kept yet; give account, the username or email it is for."),
                },
            };
            let locale = app.locales.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&caller.person).copied().unwrap_or_default();
            let question = Text::with(Key::VaultLoginSave, [("bot", bot_name(app, caller).await), ("username", username.clone()), ("site", site.clone())]).render(locale);
            match cards::confirm_always(app, caller, &question, "", Key::VaultAllow.into(), Key::VaultDeny.into()).await? {
                Confirmed::Yes => {}
                Confirmed::Wrote(_) | Confirmed::No => return Ok("The person did not allow it; the password was not kept.".into()),
                Confirmed::Expired => return Ok("Nobody answered; the password was not kept.".into()),
            }
            let new = NewVaultLogin { site, username: username.clone(), password: Some(value), ..Default::default() };
            match vault_logins::put(app, &caller.person, &new, false).await {
                Ok(l) => {
                    vault_access::made(app, caller, VaultKind::Login, &l.id).await;
                    Ok(format!("The new password of {username} on {} is kept in the person's vault.", l.site))
                }
                Err(why) => bail!("The password was not kept: {}", why.render(i18n::Locale::En)),
            }
        }
        other => bail!("unknown tool {other}"),
    }
}

pub(crate) async fn bot_name(app: &App, caller: &Caller) -> String {
    app.hub.bot(&caller.bot).await.ok().flatten().map(|(_, b)| b.name).unwrap_or_default()
}

/// Whether a password field holds nothing but the stars or dots a page fills it with to stand for the password it has:
/// kept, they would take the place of the real one.
fn only_a_mask(value: &str) -> bool {
    !value.is_empty() && value.chars().all(|c| matches!(c, '*' | '•' | '●' | '·' | '∙' | '⬤' | '○'))
}

fn unix() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Where the page is, as the browser has it: the top frame's address and host.
pub(crate) async fn here(s: &mut Session) -> anyhow::Result<(String, String)> {
    let tree = s.call("Page.getFrameTree", json!({})).await?;
    let url = tree.pointer("/frameTree/frame/url").and_then(Value::as_str).unwrap_or_default().to_owned();
    let host = url::Url::parse(&url).ok().and_then(|u| u.host_str().map(str::to_ascii_lowercase)).unwrap_or_default();
    Ok((url, host))
}

/// Where the page is, or, when the browser's own sign-in box stopped it, the address it was asked for: a browser
/// that ends such a load in its error page is at no site of its own then.
async fn here_or_asked(s: &mut Session) -> anyhow::Result<(String, String)> {
    let (url, host) = here(s).await?;
    match s.http_sign_in.clone() {
        Some(asked) if asked != url && !url.starts_with("http") => {
            let host = url::Url::parse(&asked).ok().and_then(|u| u.host_str().map(str::to_ascii_lowercase)).unwrap_or_default();
            Ok((asked, host))
        }
        _ => Ok((url, host)),
    }
}

/// https, or plain http on the person's own machine.
pub(crate) fn secure(url: &str) -> bool {
    match url::Url::parse(url) {
        Ok(u) => u.scheme() == "https" || (u.scheme() == "http" && u.host_str().is_some_and(is_loopback)),
        Err(_) => false,
    }
}

/// The login to use: the one named, or the only one. `None` when none is kept for the site (or none by that name).
fn choose<'a>(logins: &'a [VaultLogin], account: Option<&str>, tool: &str) -> anyhow::Result<Option<&'a VaultLogin>> {
    if let Some(a) = account {
        return Ok(logins.iter().find(|l| l.username.eq_ignore_ascii_case(a)));
    }
    match logins {
        [] => Ok(None),
        [one] => Ok(Some(one)),
        many => {
            let lines: Vec<String> = many
                .iter()
                .map(|l| match &l.note {
                    Some(n) => format!("- {} ({}; when to use: {n})", l.username, l.site),
                    None => format!("- {} ({})", l.username, l.site),
                })
                .collect();
            bail!("The person keeps several logins for this site; call {tool} again with account set to one of:\n{}", lines.join("\n"))
        }
    }
}

/// With no login kept: the person is asked for the username and its password on one card, the password masked,
/// and the login is kept. `account`, when the bot names one, fills the username in beforehand; the person may change
/// it. One card rather than a question in the chat first: the person sees at once what is asked and where it goes.
///
/// `refused` is the kept login whose password the site did not take: the card says so, and what the person gives takes
/// its place. Until they do, the kept one stays, since the site may have been wrong or the page not the site's answer.
async fn ask(app: &App, caller: &Caller, host: &str, account: Option<&str>, refused: Option<&VaultLogin>) -> anyhow::Result<Result<VaultLogin, String>> {
    let site = match refused {
        Some(l) => l.site.clone(),
        None => vault_logins::site_of(host, crate::connections::private_allowed(app, &caller.person)).map_err(|e| anyhow::anyhow!("No login can be kept for {host}: {e}"))?,
    };
    let account = refused.map(|l| l.username.as_str()).or(account);
    let locale = app.locales.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&caller.person).copied().unwrap_or_default();
    let card = cards::LoginCard {
        title: Text::with(if refused.is_some() { Key::VaultLoginCardRefused } else { Key::VaultLoginCard }, [("bot", bot_name(app, caller).await), ("site", site.clone())]).render(locale),
        username: Text::from(Key::VaultLoginCardUsername).render(locale),
        password: Text::from(Key::VaultLoginCardPassword).render(locale),
        submit: Text::from(Key::VaultLoginCardSubmit).render(locale),
    };
    let none = match refused {
        Some(l) => format!("{site} refused the password kept for {}", l.username),
        None => format!("No login for {site} is kept in the person's vault"),
    };
    let (username, password) = match cards::ask_login(app, caller, card, account).await? {
        cards::Login::Filled(username, password) => (username, password),
        cards::Login::Skipped => return Ok(Err(format!("{none} and the person skipped the sign-in card; nothing was typed. Do not ask again in this turn."))),
        cards::Login::Expired => return Ok(Err(format!("{none} and no one answered the sign-in card in time; nothing was typed. The person may not be here now."))),
        cards::Login::Empty => return Ok(Err(format!("{none} and the sign-in card came back without a name or a password; nothing was typed."))),
    };
    let new = NewVaultLogin { site, username, password: Some(password), ..Default::default() };
    let kept = match refused {
        Some(l) => vault_logins::correct(app, &caller.person, &new, &l.id).await,
        None => vault_logins::put(app, &caller.person, &new, false).await,
    };
    match kept {
        Ok(l) => {
            vault_access::made(app, caller, VaultKind::Login, &l.id).await;
            Ok(Ok(l))
        }
        Err(why) => bail!("The password was not kept: {}", why.render(i18n::Locale::En)),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Username,
    Password,
    Code,
}

/// The field of number `n`, as a handle of the browser's.
pub(crate) async fn numbered(s: &mut Session, n: u64) -> anyhow::Result<String> {
    let r = s.evaluate_at(n, json!({ "expression": script(&format!("return find({n});")) })).await?;
    r.pointer("/result/objectId").and_then(Value::as_str).map(str::to_owned).with_context(|| crate::browser::gone(n))
}

/// The element a script gives, as a handle; none when it gives none.
pub(crate) async fn found(s: &mut Session, body: &str) -> anyhow::Result<Option<String>> {
    let r = s.evaluate(json!({ "expression": script(body) })).await?;
    Ok(r.pointer("/result/objectId").and_then(Value::as_str).map(str::to_owned))
}

const VISIBLE: &str = "const seen = e => !!e && !e.disabled && (e.offsetWidth > 0 || e.offsetHeight > 0 || e.getClientRects().length > 0);";

/// The password field of a sign-in, `p`: the one the site marks as for the current password, else one that asks for no
/// new password. A field asks for a new one when the site marks it so, when its name or its words say so, or when it is
/// one of a pair, as a new password and its repeat are: the kept password typed there would be set as the new one. A
/// pair stands together in one form, with no field between the two: a sign-in's password and a sign-up's on one page
/// are none, nor is a password with the code beside it. "Again" is no "new", though many languages say it with the same
/// word ("yeniden", "à nouveau", "de nuevo"). `asks_new` says the page has only such fields.
const PICK_PASSWORD: &str = "const passwords = [...document.querySelectorAll('input[type=password]')].filter(seen);
    const marks = e => (e.autocomplete || '').split(/\\s+/);
    const said = e => [e.name, e.id, ...[...(e.labels || [])].map(l => l.textContent), e.getAttribute('aria-label') || '', e.placeholder].join(' ').normalize('NFC').toLowerCase();
    const again = /yeniden|(à|a|de) nouveau|de nuevo|nuevamente|nuovamente|di nuovo|novamente|de novo/g;
    const says_new = e => /new.?(pass|pw)|yeni|nuev[ao]|(^|[^a-z])nov[ao]|nouveau|neues|nuova|nowe|новый|новий|नया|baru|mới|جديد|新(的)?密[码碼]/.test(said(e).replace(again, ' '));
    const for_code = e => /(^|[^a-z])(pin|otp|tan)([^a-z]|$)|code|kod|c[oó]digo|codice|код|码|碼/.test(said(e).replace(/密[码碼]|pass.?code/g, ' '));
    const written = [...document.querySelectorAll('input')].filter(e => seen(e) && ['text', 'email', 'tel', 'password', ''].includes(e.type));
    const paired = e => {
        const one = o => !!o && o.type === 'password' && o.form === e.form && !for_code(o);
        if (!one(e)) return false;
        let [from, to] = [written.indexOf(e), written.indexOf(e)];
        while (one(written[from - 1])) from--;
        while (one(written[to + 1])) to++;
        return to - from === 1;
    };
    const p = passwords.find(e => marks(e).includes('current-password')) || passwords.find(e => !marks(e).includes('new-password') && !says_new(e) && !paired(e)) || null;
    const asks_new = !p && passwords.length > 0;";

fn password_field() -> String {
    format!("{VISIBLE} {PICK_PASSWORD} return p;")
}

/// What the bot is told of a page whose password fields are all for a new password.
const ASKS_NEW: &str = "The page asks for a new password, not for the one kept, so the password was not typed. If it is a sign-in after all, give password_n.";

async fn asks_new_password(s: &mut Session) -> anyhow::Result<bool> {
    let r = s.evaluate(json!({ "expression": script(&format!("{VISIBLE} {PICK_PASSWORD} return asks_new;")), "returnByValue": true })).await?;
    Ok(r.pointer("/result/value").and_then(Value::as_bool).unwrap_or(false))
}

/// The field a sign-in code goes in. A field's name and id are matched by the parts of a sign-in code's name; its label,
/// placeholder and spoken name are prose ("Postal code", "Promo code"), so there only words that mean a sign-in code
/// count, in the languages of `SAYS_CODE`, or a label that is the word "code" alone. A field the page marks for an
/// address, a card or a phone number is never taken, nor one for the letters of a picture.
fn code_field() -> String {
    format!(
        "{VISIBLE} {SAYS_CODE}
    const fields = [...document.querySelectorAll('input')].filter(e => seen(e) && ['text', 'tel', 'number', 'password', ''].includes(e.type));
    const boxes = fields.filter(e => e.maxLength === 1);
    const other = e => /(^|\\s)(cc-|postal|address|street|country|tel|email|username|bday|transaction|name|given|family|organization)/.test(e.autocomplete || '') || /captcha/i.test(e.name + ' ' + e.id);
    const named = e => !other(e) && (/otp|2fa|twofa|tfa|mfa|totp|one.?time|passcode|verif|auth.?code|sms.?code|login.?code/i.test(e.name + ' ' + e.id) || /^(code|pin|token)$/i.test(e.name) || /^(code|pin|token)$/i.test(e.id));
    const words = e => [...[...(e.labels || [])].map(l => l.textContent), e.getAttribute('aria-label') || '', e.placeholder || ''].map(w => w.normalize('NFC').trim());
    const labelled = e => !other(e) && words(e).some(w => says_code.test(w) && !of_a_picture.test(w));
    const only_code = e => !other(e) && words(e).some(w => just_code.test(w));
    return fields.find(e => e.autocomplete === 'one-time-code') || fields.find(named) || fields.find(labelled) || (boxes.length >= 4 ? boxes[0] : null) || fields.find(only_code) || (fields.length === 1 ? fields[0] : null);"
    )
}

/// How sign-in pages name their code, in the languages the server speaks. A card's security code ("güvenlik kodu",
/// "código de seguridad") is left out, and so is the code in a picture, which many Chinese pages call by the same word.
const SAYS_CODE: &str = r"const says_code = new RegExp([
        '\\b(otp|2fa|mfa|totp|one-time|passcode|(verification|authentication|authenticator|sign-in|login|\\d-digit) code)\\b',
        '(doğrulama|onay|giriş|tek kullanımlık|haneli) kod',
        '(bestätigungs|verifizierungs|authentifizierungs|anmelde|einmal)-?code',
        'c[oó]digo (de )?(verifica|autentica|confirma|inicio de sesi|acces|un solo uso|uso [uú]nico)',
        'code (de |d.)?(v[ée]rification|authentification|confirmation|connexion|validation)|code [àa] usage unique',
        'codice (di )?(verifica|autenticazione|conferma|accesso|monouso)',
        'kode (verifikasi|autentikasi|konfirmasi|masuk)',
        'kod (weryfikac|uwierzytelni|potwierdz|jednorazow)|jednorazowy kod',
        'код (подтвержд|провер|аутентиф|доступ|підтвердж|перевір|автентиф)|(проверочный|одноразовый|одноразовий) код',
        'mã (xác minh|xác thực|xác nhận)',
        '验证码|驗證碼|校验码|动态码|動態碼',
        '(सत्यापन|प्रमाणीकरण) कोड|ओटीपी',
        '(رمز|كود) (التحقق|التأكيد|المصادقة|الدخول)',
    ].join('|'), 'i');
    const just_code = /^(enter (the |your )?)?(code|kod|kodu|c[oó]digo|codice|kode|код|mã|कोड|رمز|代码|代碼)\s*[:*]?$/i;
    const of_a_picture = /captcha|图形|圖形|图片|圖片/i;";

/// A code asked one digit to a box: the boxes of one character from `this` on, the `i`th focused when there is one.
/// Gives how many there are.
const CODE_BOXES: &str = "function (i) {
    const seen = e => !!e && !e.disabled && (e.offsetWidth > 0 || e.offsetHeight > 0 || e.getClientRects().length > 0);
    if (this.maxLength !== 1) return 0;
    const all = [...document.querySelectorAll('input')].filter(e => e === this || (seen(e) && e.maxLength === 1));
    const boxes = all.slice(all.indexOf(this));
    const box = boxes[i];
    if (box) { box.scrollIntoView({ block: 'center' }); box.focus(); if (typeof box.select === 'function') box.select(); }
    return boxes.length;
}";

/// The `i`th box of one character from `this` on, as in [`CODE_BOXES`]; none when there is no such box.
const CODE_BOX: &str = "function (i) {
    const seen = e => !!e && !e.disabled && (e.offsetWidth > 0 || e.offsetHeight > 0 || e.getClientRects().length > 0);
    if (this.maxLength !== 1) return null;
    const all = [...document.querySelectorAll('input')].filter(e => e === this || (seen(e) && e.maxLength === 1));
    return all.slice(all.indexOf(this))[i] || null;
}";

/// The username field that goes before the password field `this`, whichever way that one was chosen.
const USERNAME_BEFORE: &str = "function () {
    const seen = e => !!e && !e.disabled && (e.offsetWidth > 0 || e.offsetHeight > 0 || e.getClientRects().length > 0);
    const before = [...(this.form || document).querySelectorAll('input')].filter(e => seen(e) && ['text', 'email', 'tel', ''].includes(e.type) && (this.compareDocumentPosition(e) & Node.DOCUMENT_POSITION_PRECEDING));
    return before.pop() || null;
}";

async fn username_before(s: &mut Session, password: &str) -> anyhow::Result<Option<String>> {
    same_frame(s, password, json!({ "objectId": password, "functionDeclaration": USERNAME_BEFORE })).await
}

/// The username field of a page that asks for the username first: the one the page marks as a sign-in's username or
/// that sits in a sign-in. Not an email field of any other kind, such as a newsletter's, nor one with a password field
/// of its own, as a sign-up beside the sign-in has.
fn username_first() -> String {
    format!(
        "{VISIBLE}
         const written = [...document.querySelectorAll('input')].filter(e => seen(e) && ['text', 'email', 'tel', 'password', ''].includes(e.type));
         const alone = e => e.type !== 'password' && !written.some(o => o.type === 'password' && o.form === e.form);
         const fields = written.filter(alone);
         const marks = e => (e.autocomplete || '').split(/\\s+/);
         const signs_in = e => /log.?in|sign.?in|auth|session|identifier|account/i.test([location.pathname, e.form ? e.form.id + ' ' + e.form.className + ' ' + (e.form.getAttribute('action') || '') : ''].join(' '));
         return fields.find(e => marks(e).includes('username')) || fields.find(e => /user|login|account|identifier/i.test(e.name + ' ' + e.id)) || fields.find(e => (e.type === 'email' || marks(e).includes('email')) && signs_in(e)) || null;"
    )
}

/// Refuses a field that is not of the kind it is used as, by what the browser says of it, or whose form sends to
/// another site.
async fn check_field(s: &mut Session, field: &str, kind: Kind, site: &str) -> anyhow::Result<()> {
    let node = s.call("DOM.describeNode", json!({ "objectId": field })).await?;
    let node = node.get("node").unwrap_or(&Value::Null);
    let attrs: Vec<&str> = node["attributes"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let attr = |name: &str| attrs.chunks(2).find(|p| p.first().is_some_and(|k| k.eq_ignore_ascii_case(name))).and_then(|p| p.get(1)).map(|v| v.to_ascii_lowercase());
    if node["nodeName"].as_str() != Some("INPUT") {
        bail!("That element is not a field to type into.");
    }
    let kind_of = attr("type").unwrap_or_else(|| "text".into());
    let fits = match kind {
        Kind::Username => matches!(kind_of.as_str(), "text" | "email" | "tel") && attr("role").as_deref() != Some("searchbox"),
        Kind::Password => kind_of == "password",
        Kind::Code => matches!(kind_of.as_str(), "text" | "tel" | "number" | "password"),
    };
    if !fits {
        let what = match kind {
            Kind::Username => "a username field",
            Kind::Password => "a password field",
            Kind::Code => "a code field",
        };
        bail!("That field ({kind_of}) is not {what}, so nothing from the vault is typed into it.");
    }
    let r = s.call("Runtime.callFunctionOn", json!({ "objectId": field, "functionDeclaration": SENDS_TO, "returnByValue": true })).await?;
    let sends: Vec<String> = r.pointer("/result/value").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect();
    for action in sends.iter().filter(|a| !a.is_empty() && !a.to_ascii_lowercase().starts_with("javascript:")) {
        let goes = url::Url::parse(action).ok();
        let ours = goes.as_ref().is_some_and(|u| secure(u.as_str()) && u.host_str().is_some_and(|h| site_has(site, h)));
        if !ours {
            bail!("The field's form sends to {action}, not to {site} over https, so nothing from the vault is typed into it.");
        }
    }
    Ok(())
}

/// Where the field's form sends what is typed: its own address and, when Enter would send it through a button that
/// names an address of its own (`formaction`), that one too. The form's address is read through the form's own
/// getter, which a field named "action" cannot stand in for.
const SENDS_TO: &str = "function () {
    const f = this.form;
    if (!f) return [];
    const action = Object.getOwnPropertyDescriptor(HTMLFormElement.prototype, 'action').get.call(f);
    const elements = Object.getOwnPropertyDescriptor(HTMLFormElement.prototype, 'elements').get.call(f);
    const button = [...elements].find(e => (e.localName === 'button' && (e.type || 'submit') === 'submit') || (e.localName === 'input' && (e.type === 'submit' || e.type === 'image')));
    const own = [this, button].filter(e => e && e.hasAttribute('formaction')).map(e => new URL(e.getAttribute('formaction'), document.baseURI).href);
    return [String(action), ...own];
}";

async fn code_boxes(s: &mut Session, field: &str, i: i64) -> anyhow::Result<u64> {
    let r = s.call("Runtime.callFunctionOn", json!({ "objectId": field, "functionDeclaration": CODE_BOXES, "arguments": [{ "value": i }], "returnByValue": true })).await?;
    Ok(r.pointer("/result/value").and_then(Value::as_u64).unwrap_or(0))
}

/// Types a code into `field`: a digit to a box when the site asks it one digit to a box, else all of it there.
async fn type_code(s: &mut Session, field: &str, code: &str, site: &str) -> anyhow::Result<()> {
    if code_boxes(s, field, -1).await? < code.chars().count() as u64 {
        return type_into(s, field, code, site).await;
    }
    for (i, digit) in code.chars().enumerate() {
        // Each box is checked and typed into as a field of its own: the boxes after the first are only the inputs of
        // one character that follow it, which may be in another form or have gone since.
        let Some(one) = code_box(s, field, i).await? else {
            bail!("The code's boxes changed while it was typed, so the rest of it was not.");
        };
        check_field(s, &one, Kind::Code, site).await?;
        type_into(s, &one, &digit.to_string(), site).await?;
    }
    Ok(())
}

/// The `i`th box of a code asked one digit to a box, from `field` on, as a handle in the field's frame.
async fn code_box(s: &mut Session, field: &str, i: usize) -> anyhow::Result<Option<String>> {
    same_frame(s, field, json!({ "objectId": field, "functionDeclaration": CODE_BOX, "arguments": [{ "value": i }] })).await
}

/// The element a function called on `field` gives, as a handle in the field's frame.
async fn same_frame(s: &mut Session, field: &str, call: Value) -> anyhow::Result<Option<String>> {
    let r = s.call("Runtime.callFunctionOn", call).await?;
    let Some(one) = r.pointer("/result/objectId").and_then(Value::as_str).map(str::to_owned) else { return Ok(None) };
    if let Some(frame) = s.objects.get(field).cloned() {
        s.objects.insert(one.clone(), frame);
    }
    Ok(Some(one))
}

/// Types `text` into `field`, after making sure once more that the page is still on `site`.
pub(crate) async fn type_into(s: &mut Session, field: &str, text: &str, site: &str) -> anyhow::Result<()> {
    type_checked(s, field, text, site, None).await
}

/// [`type_into`] where the field may be in a frame of a payment provider's site, over https: its card fields are on
/// its own site, in a frame of the shop's page. `provider` is the origin of the frames the person was shown, none when
/// the fields were all of the page itself; a field's frame anywhere else gets nothing, so a frame that moved while the
/// person was asked is not given the card.
pub(crate) async fn type_into_provider(s: &mut Session, field: &str, text: &str, site: &str, provider: Option<&str>) -> anyhow::Result<()> {
    type_checked(s, field, text, site, Some(provider)).await
}

/// Types `text` into `field` when the page is still on `site` over https. A field in a frame also needs the frame on
/// https, and on `site` too, or at the provider's origin when `provider` is given. Where both are is asked of the
/// browser just before typing.
async fn type_checked(s: &mut Session, field: &str, text: &str, site: &str, provider: Option<Option<&str>>) -> anyhow::Result<()> {
    s.call("Runtime.callFunctionOn", json!({ "objectId": field, "functionDeclaration": "function () { this.scrollIntoView({ block: 'center' }); this.focus(); if (typeof this.select === 'function') this.select(); }" })).await?;
    let (url, host) = here(s).await?;
    if !secure(&url) || !site_has(site, &host) {
        bail!("The page moved to {url} before anything was typed, so nothing was.");
    }
    frame_allows(s, field, site, provider).await?;
    // The text goes wherever the focus is when it comes, which the page's script can move: to the field checked, or
    // nowhere.
    if !holds_focus(s, field).await? {
        bail!("The page moved the focus away from the field, so nothing was typed.");
    }
    s.call("Input.insertText", json!({ "text": text })).await?;
    Ok(())
}

/// Refuses `field` when it is in a frame that is not on https, or not on `site` (at the provider's origin instead
/// when `provider` is given); a field of the tab's own document passes. Where the frame is is asked of the browser now.
pub(crate) async fn frame_allows(s: &mut Session, field: &str, site: &str, provider: Option<Option<&str>>) -> anyhow::Result<()> {
    if let Some(frame) = s.objects.get(field).cloned() {
        let at = crate::browser_frames::url_now(s, &frame).await;
        let parsed = url::Url::parse(&at).ok();
        let frame_host = parsed.as_ref().and_then(|u| u.host_str().map(str::to_ascii_lowercase)).unwrap_or_default();
        let origin = parsed.map(|u| u.origin().ascii_serialization()).unwrap_or_default();
        let fits = match provider {
            None => site_has(site, &frame_host),
            Some(shown) => shown == Some(origin.as_str()),
        };
        if !secure(&at) || !fits {
            let at = if at.is_empty() { "nowhere".to_owned() } else { at };
            bail!("The field's frame is at {at}, not a page this may be typed into over https, so nothing was typed.");
        }
    }
    Ok(())
}

/// Whether `field` has the focus in its document and, for a field in a frame, the tab's page has it in a frame.
async fn holds_focus(s: &mut Session, field: &str) -> anyhow::Result<bool> {
    let r = s.call("Runtime.callFunctionOn", json!({ "objectId": field, "functionDeclaration": "function () { return this.getRootNode().activeElement === this; }", "returnByValue": true })).await?;
    if r.pointer("/result/value").and_then(Value::as_bool) != Some(true) {
        return Ok(false);
    }
    if !s.objects.contains_key(field) {
        return Ok(true);
    }
    let top = s.eval("(() => { const a = document.activeElement; return a ? a.localName : ''; })()").await?;
    Ok(matches!(top.as_str(), "iframe" | "frame"))
}

async fn press_enter(s: &mut Session) -> anyhow::Result<()> {
    let key = |kind: &str| json!({ "type": kind, "key": "Enter", "code": "Enter", "windowsVirtualKeyCode": 13, "nativeVirtualKeyCode": 13, "text": "\r", "unmodifiedText": "\r" });
    s.call("Input.dispatchKeyEvent", key("keyDown")).await?;
    s.call("Input.dispatchKeyEvent", json!({ "type": "keyUp", "key": "Enter", "code": "Enter", "windowsVirtualKeyCode": 13, "nativeVirtualKeyCode": 13 })).await?;
    Ok(())
}

/// Presses Enter when asked, and gives what was done and the page afterwards.
/// Answers the browser's own sign-in box (HTTP Basic or Digest) of the page at `url`, which has no field to type
/// into: the page is asked for again with the username and password in its address, which the browser takes out and
/// gives the site as the box would, and keeps for the site while it runs. Only the page's own address is asked for,
/// on the login's own site (see [`sign_in`]), over https or on the person's own machine (see `call`).
async fn http_sign_in(s: &mut Session, login: &Opened, url: &str) -> anyhow::Result<String> {
    // Looked at again here: the page may have moved since the step began, while the person answered a card.
    if !secure(url) {
        bail!("The page is not on https, so nothing is typed into it from the vault.");
    }
    let mut with = url::Url::parse(url)?;
    if with.set_username(&login.view.username).is_err() || with.set_password(Some(&login.password)).is_err() {
        bail!("The page's address cannot carry a sign-in.");
    }
    s.hide_value(login.password.clone(), PASSWORD_HIDDEN);
    s.http_sign_in = None;
    s.quiet().await?;
    s.call("Page.navigate", json!({ "url": with.as_str() })).await?;
    let loaded = s.settle(REACT).await?;
    let still = s.step_asks_http_sign_in();
    let read = page(s, loaded).await?;
    let who = &login.view.username;
    if still {
        bail!("The site's HTTP sign-in did not take the username {who} and its password; the login in the vault may be out of date.\n\n{read}");
    }
    Ok(format!("The username {who} and its password were given to the site's HTTP sign-in.\n\n{read}"))
}

pub(crate) async fn finish(s: &mut Session, submit: bool, done: String) -> anyhow::Result<String> {
    s.quiet().await?;
    if submit {
        press_enter(s).await?;
    }
    let loaded = s.settle(REACT).await?;
    let pressed = if submit { " Enter was pressed." } else { "" };
    Ok(format!("{done}{pressed}\n\n{}", page(s, loaded).await?))
}

async fn sign_in(s: &mut Session, login: &Opened, user_n: Option<u64>, pass_n: Option<u64>, submit: bool) -> anyhow::Result<String> {
    let site = login.view.site.as_str();
    let (url, host) = here_or_asked(s).await?;
    if !site_has(site, &host) {
        bail!("The page moved to {host}, which is not {site}; nothing was typed.");
    }
    if user_n.is_none() && pass_n.is_none() && s.http_sign_in.as_deref() == Some(url.as_str()) {
        return http_sign_in(s, login, &url).await;
    }
    let pass = match pass_n {
        Some(n) => Some(numbered(s, n).await?),
        None => found(s, &password_field()).await?,
    };
    let user = match (user_n, &pass) {
        (Some(n), _) => Some(numbered(s, n).await?),
        (None, Some(pass)) => username_before(s, pass).await?,
        (None, None) => found(s, &username_first()).await?,
    };
    // A sign-in that asks for the username first may stand beside a sign-up, whose password is no reason to stop.
    if pass.is_none() && user.is_none() && asks_new_password(s).await? {
        bail!(ASKS_NEW);
    }
    s.hide_value(login.password.clone(), PASSWORD_HIDDEN);
    let who = &login.view.username;
    if let Some(pass) = pass {
        check_field(s, &pass, Kind::Password, site).await?;
        if let Some(user) = &user {
            check_field(s, user, Kind::Username, site).await?;
            type_into(s, user, who, site).await?;
        }
        type_into(s, &pass, &login.password, site).await?;
        let typed = if user.is_some() { format!("The username {who} and its password were typed.") } else { format!("The password of {who} was typed.") };
        return finish(s, submit, typed).await;
    }
    // A sign-in that asks for the username first shows the password field after it is sent.
    let user = user.context("No sign-in field was found on the page; give username_n and password_n.")?;
    check_field(s, &user, Kind::Username, site).await?;
    type_into(s, &user, who, site).await?;
    if !submit {
        let now = page(s, true).await?;
        return Ok(format!("The username {who} was typed; no password field is on the page, and Enter was not pressed. Send the username, then call browser_login again for the password.\n\n{now}"));
    }
    s.quiet().await?;
    press_enter(s).await?;
    s.settle(REACT).await?;
    let end = Instant::now() + LATER_PASSWORD;
    let pass = loop {
        if let Some(p) = found(s, &password_field()).await? {
            break Some(p);
        }
        if Instant::now() >= end {
            break None;
        }
        s.pump(Duration::from_millis(250)).await?;
    };
    let Some(pass) = pass else {
        let asks_new = asks_new_password(s).await?;
        let now = page(s, true).await?;
        if asks_new {
            return Ok(format!("The username {who} was typed and Enter pressed. {ASKS_NEW}\n\n{now}"));
        }
        return Ok(format!("The username {who} was typed and Enter pressed, but no password field came. If the page asks for it later, call browser_login again.\n\n{now}"));
    };
    check_field(s, &pass, Kind::Password, site).await?;
    type_into(s, &pass, &login.password, site).await?;
    finish(s, submit, format!("The username {who} was sent, then its password typed.")).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn login(username: &str, note: Option<&str>) -> VaultLogin {
        VaultLogin { id: username.into(), site: "example.com".into(), username: username.into(), note: note.map(Into::into), ..Default::default() }
    }

    #[test]
    fn a_login_is_chosen_by_its_account_or_as_the_only_one() {
        let one = [login("ada@example.com", None)];
        assert_eq!(choose(&one, None, "browser_login").unwrap().unwrap().username, "ada@example.com");
        assert_eq!(choose(&one, Some("ADA@example.com"), "browser_login").unwrap().unwrap().username, "ada@example.com");
        assert!(choose(&one, Some("bob"), "browser_login").unwrap().is_none());
        assert!(choose(&[], None, "browser_login").unwrap().is_none());
        let two = [login("ada", Some("work")), login("bob", None)];
        let why = choose(&two, None, "browser_code").unwrap_err().to_string();
        assert!(why.contains("browser_code again") && why.contains("- ada (example.com; when to use: work)") && why.contains("- bob (example.com)"), "{why}");
    }

    #[test]
    fn stars_a_page_shows_for_its_password_are_no_password() {
        assert!(only_a_mask("********") && only_a_mask("••••••"));
        assert!(!only_a_mask("") && !only_a_mask("p*ssw*rd") && !only_a_mask("***a"));
    }

    #[test]
    fn only_https_or_the_persons_own_machine_is_signed_in_on() {
        assert!(secure("https://example.com/login"));
        assert!(secure("http://127.0.0.1:8080/") && secure("http://localhost/"));
        assert!(!secure("http://example.com/login") && !secure("about:blank") && !secure("file:///etc/passwd"));
    }
}
