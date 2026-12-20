//! Keeps the sign-ins of the bots on one browser profile in step (see `browser_profiles`). Each bot has a browser of its
//! own; what they share is the profile's jar of cookies, kept on the server. A browser is brought into step before and
//! after each of the bot's steps, and when the person hands its computer back: what changed in it since it was last
//! seen goes into the jar (a cookie set, changed or gone), then what the jar holds that the browser does not goes into
//! the browser. So a sign-in on one bot's computer reaches the others at their next step, a sign-out does too, and a
//! browser that was away cannot put old cookies back over newer ones. A cookie signed out of is remembered for a while
//! (until it would have run out, a month at most), so a browser that was closed with it, or not seen since the server
//! started, has it taken away instead of bringing it back.
//!
//! Only cookies are shared: a site that keeps its sign-in in the page's own storage keeps it per bot. The jar is a
//! secret of the person's: it is written only to the server's data folder, readable by the server alone, and never
//! logged nor sent to an app.

use crate::App;
use crate::browser::Session;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::Mutex;

/// One profile's cookies, by [`key`], as [`normal`] writes them.
type Cookies = BTreeMap<String, Value>;

/// How long a cookie signed out of is remembered at most, in seconds.
const GONE_FOR: f64 = 30.0 * 24.0 * 3600.0;

/// A jar as it is kept: its cookies, and those signed out of, by key, with the value they had and until when they are
/// remembered.
#[derive(Serialize, Deserialize, Default, Debug, PartialEq)]
struct Stored {
    cookies: Cookies,
    #[serde(default)]
    gone: BTreeMap<String, (String, i64)>,
}

#[derive(Default)]
struct Jar {
    loaded: bool,
    stored: Stored,
    /// What each bot's browser held when it was last brought into step, by bot, with the session it was seen in. A
    /// browser not seen in its session yet (started again, or since the server started) only adds what the jar does
    /// not hold: what it lacks may be what it lost, not what was signed out of.
    seen: HashMap<String, (u64, Cookies)>,
    /// Its profile was deleted: a step that took the jar before is not to write it back.
    forgotten: bool,
}

/// The jars of the profiles in use, loaded when first needed.
#[derive(Default)]
pub struct Jars {
    jars: Mutex<HashMap<String, Arc<Mutex<Jar>>>>,
}

impl Jars {
    async fn jar(&self, name: &str) -> Arc<Mutex<Jar>> {
        self.jars.lock().await.entry(name.to_owned()).or_default().clone()
    }

    /// Forgets jar `name`, kept at `path`. A step bringing a browser into step with it holds its lock: the file goes
    /// once that step is done, and a step that took the jar but has not begun finds it forgotten.
    async fn forget(&self, name: &str, path: Option<PathBuf>) {
        let jar = self.jars.lock().await.remove(name);
        let mut held = match &jar {
            Some(jar) => Some(jar.lock().await),
            None => None,
        };
        if let Some(jar) = held.as_mut() {
            jar.forgotten = true;
        }
        if let Some(path) = path {
            let _ = std::fs::remove_file(path);
        }
        drop(held);
    }
}

/// Where jar `name` is kept; none for a name that is no jar's.
fn file(app: &App, name: &str) -> Option<PathBuf> {
    let fits = !name.is_empty() && name.len() <= 80 && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    fits.then(|| app.config.data_dir.join("cookie-jars").join(format!("{name}.json")))
}

fn load(app: &App, name: &str) -> Stored {
    file(app, name).and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save(app: &App, name: &str, stored: &Stored) -> anyhow::Result<()> {
    let Some(path) = file(app, name) else { return Ok(()) };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    {
        use std::io::Write;
        let mut open = std::fs::OpenOptions::new();
        open.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            open.mode(0o600);
        }
        let mut f = open.open(&tmp)?;
        f.write_all(&serde_json::to_vec(stored)?)?;
    }
    std::fs::rename(&tmp, &path)?;
    Ok(())
}

/// Forgets jar `name`: a profile deleted.
pub async fn forget(app: &App, name: &str) {
    app.jars.forget(name, file(app, name)).await;
}

/// What tells two cookies apart: a browser keeps one per name, domain, path and partition.
fn key(c: &Value) -> String {
    let partition = c.get("partitionKey").map(Value::to_string).unwrap_or_default();
    format!("{}\u{1}{}\u{1}{}\u{1}{partition}", c.get("name").and_then(Value::as_str).unwrap_or(""), c.get("domain").and_then(Value::as_str).unwrap_or(""), c.get("path").and_then(Value::as_str).unwrap_or(""))
}

/// A cookie as the browser gives it, cut to what makes it the same cookie in another browser; none for one that has
/// run out (or is not one). The expiry is kept to the second, which is what browsers round it to.
fn normal(c: &Value, now: f64) -> Option<(String, Value)> {
    let name = c.get("name")?.as_str()?;
    let domain = c.get("domain")?.as_str()?;
    let path = c.get("path")?.as_str()?;
    let mut out = Map::new();
    out.insert("name".into(), json!(name));
    out.insert("value".into(), json!(c.get("value")?.as_str()?));
    out.insert("domain".into(), json!(domain));
    out.insert("path".into(), json!(path));
    let expires = c.get("expires").and_then(Value::as_f64).filter(|e| *e > 0.0 && c.get("session") != Some(&Value::Bool(true)));
    if let Some(e) = expires {
        if e <= now {
            return None;
        }
        out.insert("expires".into(), json!(e.floor() as i64));
    }
    out.insert("httpOnly".into(), json!(c.get("httpOnly").and_then(Value::as_bool).unwrap_or(false)));
    out.insert("secure".into(), json!(c.get("secure").and_then(Value::as_bool).unwrap_or(false)));
    if let Some(same) = c.get("sameSite").and_then(Value::as_str) {
        out.insert("sameSite".into(), json!(same));
    }
    if let Some(partition) = c.get("partitionKey").filter(|p| !p.is_null()) {
        out.insert("partitionKey".into(), partition.clone());
    }
    let c = Value::Object(out);
    Some((key(&c), c))
}

/// How a cookie is given to a browser: one for a whole domain names it (`.example.com`), one for its host alone
/// (`example.com`, as `__Host-` cookies are) is given by its address, or the browser would make it a domain's.
fn param(c: &Value) -> Value {
    let mut p = c.clone();
    let domain = c.get("domain").and_then(Value::as_str).unwrap_or("").to_owned();
    if let Some(o) = p.as_object_mut()
        && !domain.starts_with('.')
    {
        o.remove("domain");
        let scheme = if c.get("secure").and_then(Value::as_bool) == Some(true) { "https" } else { "http" };
        o.insert("url".into(), json!(format!("{scheme}://{domain}{}", c.get("path").and_then(Value::as_str).unwrap_or("/"))));
    }
    p
}

/// What the browser holds now, as [`normal`] writes it.
async fn held(s: &mut Session, now: f64) -> anyhow::Result<Cookies> {
    let got = s.call("Storage.getCookies", json!({})).await?;
    Ok(got.get("cookies").and_then(Value::as_array).map(|all| all.iter().filter_map(|c| normal(c, now)).collect()).unwrap_or_default())
}

fn value(c: &Value) -> &str {
    c.get("value").and_then(Value::as_str).unwrap_or("")
}

fn expires(c: &Value) -> Option<f64> {
    c.get("expires").and_then(Value::as_f64)
}

/// Takes into the jar what a browser that held `before` when last seen in its session, and `now` now, changed; true
/// when the jar changed. A browser seen before gives what it set or changed, and what it dropped is dropped from the
/// jar too, unless another bot has since set it anew (another value; the same one sent again with a later expiry is
/// the same sign-in), and remembered as signed out of. A browser not seen in its
/// session only adds what the jar lacks and was not signed out of: what it is missing may be what it lost, and what it
/// holds that was signed out of is what it was closed with.
fn take(jar: &mut Stored, before: Option<&Cookies>, now: &Cookies, at: f64) -> bool {
    let mut changed = false;
    match before {
        Some(before) => {
            for (k, v) in now.iter().filter(|(k, v)| before.get(*k) != Some(*v)) {
                jar.cookies.insert(k.clone(), v.clone());
                jar.gone.remove(k);
                changed = true;
            }
            for (k, was) in before.iter().filter(|(k, _)| !now.contains_key(*k)) {
                if jar.cookies.get(k).is_some_and(|held| value(held) == value(was)) {
                    jar.cookies.remove(k);
                    let until = expires(was).unwrap_or(f64::MAX).min(at + GONE_FOR);
                    jar.gone.insert(k.clone(), (value(was).to_owned(), until as i64));
                    changed = true;
                }
            }
        }
        None => {
            for (k, v) in now {
                if jar.cookies.contains_key(k) || jar.gone.get(k).is_some_and(|(was, _)| was == value(v)) {
                    continue;
                }
                jar.cookies.insert(k.clone(), v.clone());
                jar.gone.remove(k);
                changed = true;
            }
        }
    }
    let count = (jar.cookies.len(), jar.gone.len());
    jar.cookies.retain(|_, c| expires(c).is_none_or(|e| e > at));
    jar.gone.retain(|_, (_, until)| *until as f64 > at);
    changed || count != (jar.cookies.len(), jar.gone.len())
}

/// Brings the browser of `bot` into step with its profile's other bots; nothing for a bot on a profile of its own.
pub async fn sync(app: &App, bot: &str, s: &mut Session) -> anyhow::Result<()> {
    let Some(name) = crate::browser_profiles::place_of(app, bot).await.jar else { return Ok(()) };
    let jar = app.jars.jar(&name).await;
    let mut jar = jar.lock().await;
    if jar.forgotten {
        return Ok(());
    }
    if !jar.loaded {
        jar.stored = load(app, &name);
        jar.loaded = true;
    }
    let now = crate::now_ms() as f64 / 1000.0;
    let mut held = held(s, now).await?;
    let before = jar.seen.get(bot).filter(|(id, _)| *id == s.id).map(|(_, c)| c.clone());
    let changed = take(&mut jar.stored, before.as_ref(), &held, now);

    // The browser takes what the jar holds that it does not, and lets go of what the jar no longer holds.
    let give: Vec<Value> = jar.stored.cookies.iter().filter(|(k, v)| held.get(*k) != Some(*v)).map(|(_, v)| param(v)).collect();
    let drop: Vec<Value> = held.iter().filter(|(k, _)| !jar.stored.cookies.contains_key(*k)).map(|(_, c)| c.clone()).collect();
    if !give.is_empty() && s.call("Storage.setCookies", json!({ "cookies": give })).await.is_err() {
        // One the browser refuses would leave out the rest; given one by one, only it is left out.
        for c in &give {
            let _ = s.call("Storage.setCookies", json!({ "cookies": [c] })).await;
        }
    }
    for c in &drop {
        let mut which = json!({ "name": c.get("name"), "domain": c.get("domain"), "path": c.get("path") });
        if let (Some(o), Some(partition)) = (which.as_object_mut(), c.get("partitionKey")) {
            o.insert("partitionKey".into(), partition.clone());
        }
        let _ = s.call("Network.deleteCookies", which).await;
    }
    // What the browser is taken to hold next time is what it holds, not what it was given: a cookie it refused is no
    // sign-out of it, and one it would not let go of no sign-in.
    if !give.is_empty() || !drop.is_empty() {
        held = self::held(s, now).await?;
    }
    jar.seen.insert(bot.to_owned(), (s.id, held));
    if changed {
        save(app, &name, &jar.stored)?;
    }
    Ok(())
}

/// Brings a computer's browser into step once the person hands the computer back, so what they signed in to by hand
/// reaches the bot's other profile mates without waiting for its next step.
pub fn spawn_hand_back(app: Arc<App>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut changes = app.computers.changes();
        let mut stopping = app.stopping.subscribe();
        let mut held: std::collections::HashSet<String> = Default::default();
        loop {
            tokio::select! {
                changed = changes.changed() => if changed.is_err() { return },
                _ = stopping.wait_for(|s| *s) => return,
            }
            let now: std::collections::HashSet<String> = app.computers.controlled().into_iter().collect();
            let back: Vec<String> = held.difference(&now).cloned().collect();
            held = now;
            for bot in back {
                let app = app.clone();
                tokio::spawn(async move { after_hand_back(&app, &bot).await });
            }
        }
    })
}

async fn after_hand_back(app: &App, bot: &str) {
    if crate::browser_profiles::place_of(app, bot).await.jar.is_none()
        || !app.computers.is_running(bot)
        || !crate::computer::browser_link::on_desktop(app, bot).await
        || !crate::computer::browser_link::running(app, bot).await
    {
        return;
    }
    // A session brings the browser into step as it is made and once more as it is left.
    if let Err(e) = crate::browser::with_page_aside(app, bot, async |_| Ok(())).await {
        tracing::warn!(bot, "the browser's sign-ins could not be brought into step after the person's turn: {e:#}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cookie(name: &str, value: &str) -> (String, Value) {
        normal(&json!({ "name": name, "value": value, "domain": ".example.com", "path": "/", "expires": -1, "session": true }), 0.0).unwrap()
    }

    fn jar(of: &[(String, Value)]) -> Cookies {
        of.iter().cloned().collect()
    }

    fn stored(of: &[(String, Value)]) -> Stored {
        Stored { cookies: jar(of), gone: BTreeMap::new() }
    }

    #[test]
    fn a_browser_seen_before_gives_what_it_set_changed_or_dropped_and_nothing_more() {
        let (a, b, b2, c, d) = (cookie("a", "1"), cookie("b", "1"), cookie("b", "2"), cookie("c", "1"), cookie("d", "1"));
        // It signed in to b anew and signed out of c; a it holds as the jar does, and d, another bot's, it never had.
        let mut shared = stored(&[a.clone(), b.clone(), c.clone(), d.clone()]);
        let before = jar(&[a.clone(), b.clone(), c.clone()]);
        assert!(take(&mut shared, Some(&before), &jar(&[a.clone(), b2.clone()]), 1.0));
        assert_eq!(shared.cookies, jar(&[a, b2, d]));
        assert_eq!(shared.gone.get(&c.0).map(|(v, _)| v.as_str()), Some("1"));
    }

    #[test]
    fn a_cookie_the_browser_refused_is_no_sign_out_of_it() {
        // The jar gave it b, which it refused: it was seen holding a alone, and still does.
        let (a, b) = (cookie("a", "1"), cookie("b", "1"));
        let mut shared = stored(&[a.clone(), b.clone()]);
        assert!(!take(&mut shared, Some(&jar(std::slice::from_ref(&a))), &jar(std::slice::from_ref(&a)), 1.0));
        assert_eq!(shared.cookies, jar(&[a, b]));
    }

    #[test]
    fn a_cookie_another_bot_set_anew_stays_when_this_browser_drops_the_old_one() {
        let (s1, s2) = (cookie("sid", "1"), cookie("sid", "2"));
        let mut shared = stored(std::slice::from_ref(&s2));
        assert!(!take(&mut shared, Some(&jar(&[s1])), &jar(&[]), 1.0));
        assert_eq!(shared.cookies, jar(&[s2]));
    }

    #[test]
    fn a_sign_out_reaches_the_jar_though_another_browser_has_since_had_the_cookie_sent_again() {
        let sent = |expires: f64| normal(&json!({ "name": "sid", "value": "abc", "domain": ".example.com", "path": "/", "expires": expires }), 0.0).unwrap();
        let (first, again) = (sent(1000.0), sent(2000.0));
        // Another bot's browser was sent the same sign-in with a later expiry; this one signs out of it.
        let mut shared = stored(std::slice::from_ref(&again));
        assert!(take(&mut shared, Some(&jar(std::slice::from_ref(&first))), &jar(&[]), 1.0));
        assert!(shared.cookies.is_empty(), "{:?}", shared.cookies);
        assert!(shared.gone.contains_key(&first.0));
    }

    #[tokio::test]
    async fn a_jar_forgotten_while_a_step_holds_it_is_not_written_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("p-x.json");
        std::fs::write(&path, "{}").unwrap();
        let jars = Jars::default();
        let taken = jars.jar("p-x").await;
        jars.forget("p-x", Some(path.clone())).await;
        assert!(taken.lock().await.forgotten, "a step that took the jar before finds it forgotten");
        assert!(!path.exists());
        assert!(!jars.jar("p-x").await.lock().await.forgotten, "a jar of that name made later is a new one");
    }

    #[test]
    fn a_browser_not_seen_before_only_adds_what_the_jar_lacks_and_was_not_signed_out_of() {
        let (a_old, a_new, z, sid, sid_anew) = (cookie("a", "old"), cookie("a", "new"), cookie("z", "1"), cookie("sid", "ann"), cookie("sid", "bob"));
        // Another bot signed out of sid.
        let mut shared = stored(&[a_new.clone(), sid.clone()]);
        take(&mut shared, Some(&jar(&[a_new.clone(), sid.clone()])), &jar(std::slice::from_ref(&a_new)), 1.0);
        // A browser closed with sid, and the old a, brings back neither.
        assert!(take(&mut shared, None, &jar(&[a_old, z.clone(), sid.clone()]), 2.0));
        assert_eq!(shared.cookies, jar(&[a_new.clone(), z.clone()]));
        // One signed in anew with another value is a sign-in.
        assert!(take(&mut shared, None, &jar(std::slice::from_ref(&sid_anew)), 3.0));
        assert_eq!(shared.cookies, jar(&[a_new, sid_anew, z]));
        assert!(shared.gone.is_empty());
    }

    #[test]
    fn a_sign_out_is_remembered_a_month_at_most() {
        let sid = cookie("sid", "ann");
        let mut shared = stored(std::slice::from_ref(&sid));
        take(&mut shared, Some(&jar(std::slice::from_ref(&sid))), &jar(&[]), 0.0);
        assert!(take(&mut shared, None, &jar(&[]), GONE_FOR + 1.0));
        assert!(shared.gone.is_empty());
    }

    #[test]
    fn a_cookie_is_the_same_in_another_browser_whatever_it_carries_besides() {
        let raw = json!({ "name": "sid", "value": "v", "domain": "example.com", "path": "/", "expires": 2000000000.75, "size": 4,
            "httpOnly": true, "secure": true, "session": false, "priority": "Medium", "sourceScheme": "Secure", "sourcePort": 443 });
        let (k, c) = normal(&raw, 0.0).unwrap();
        let again = json!({ "name": "sid", "value": "v", "domain": "example.com", "path": "/", "expires": 2000000000.25, "size": 4,
            "httpOnly": true, "secure": true, "session": false, "priority": "Low", "sourceScheme": "NonSecure", "sourcePort": -1 });
        assert_eq!(normal(&again, 0.0), Some((k, c.clone())));
        // A host's own cookie goes back by its address, so it stays the host's.
        assert_eq!(param(&c).get("url"), Some(&json!("https://example.com/")));
        assert!(param(&c).get("domain").is_none());
        // One run out is not taken.
        assert!(normal(&raw, 2_000_000_001.0).is_none());
    }
}
