//! The language each person's devices speak. A request names its device's language (`Accept-Language`); the person's
//! language, for what the server says to them outside a request (card buttons, bots, routines), is that of the device
//! they used last. A phone is sent its notices in its own language (`push`).
//!
//! Each device's language is written down only when it changes, which is seldom: kept for the person alone, a phone
//! in Turkish and a browser in English changed it with nearly every request. The write happens off the request,
//! since it waits on the database's one writer, and one write per device runs at a time, writing that device's
//! latest language. As the server stops, every device seen is written down with when it was seen, so the person's
//! language after a restart is still that of the device they used last.

use crate::App;
use crate::access::Caller;
use i18n::Locale;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

/// Each person's language and each device's, as the server starts.
pub(crate) async fn load(hub: &crate::hub::Hub) -> anyhow::Result<(HashMap<String, Locale>, Devices)> {
    // What a server that did not yet tell devices apart kept for each person; a device's row, below, is newer.
    let older: Vec<(String, String)> = sqlx::query_as("SELECT person, locale FROM person_locales").fetch_all(&hub.read).await?;
    let mut people: HashMap<String, Locale> = older.into_iter().filter_map(|(person, tag)| Some((person, Locale::from_tag(&tag)?))).collect();
    // A device whose session ended says nothing now; the access key has no session. Oldest first, so the device
    // seen last names the person's language.
    let rows: Vec<(String, String, String, i64)> = sqlx::query_as(
        "SELECT l.device, l.person, l.locale, MAX(l.seen_at, COALESCE(s.last_seen_at, 0)) AS seen
         FROM device_locales l LEFT JOIN device_sessions s ON s.id = l.device
         WHERE s.ended_at IS NULL ORDER BY seen",
    )
    .fetch_all(&hub.read)
    .await?;
    let mut devices = HashMap::new();
    for (device, person, tag, seen) in rows {
        let Some(locale) = Locale::from_tag(&tag) else { continue };
        people.insert(person.clone(), locale);
        devices.insert(device, Device { person, locale, seen });
    }
    Ok((people, Devices::new(devices)))
}

/// The device a caller asks from: its device session, or the access key, which stands for one device of its person.
fn device_of(caller: &Caller) -> String {
    caller.session.clone().unwrap_or_else(|| format!("key:{}", caller.person.id))
}

/// A request from one of the person's devices named its language (`Accept-Language`). Returns at once; a changed
/// language is written down in the background.
pub(crate) fn heard(app: &Arc<App>, caller: &Caller, header: &str) {
    let locale = Locale::from_accept_language(header);
    // The device used last speaks for the person.
    app.locales.lock().unwrap_or_else(PoisonError::into_inner).insert(caller.person.id.clone(), locale);
    let device = device_of(caller);
    if app.device_locales.heard(&device, &caller.person.id, locale, crate::now_ms()) {
        tokio::spawn(keep(app.clone(), device));
    }
}

/// The language a device session last asked in, when it asked since it was kept.
pub(crate) fn of_device(app: &App, session: &str) -> Option<Locale> {
    app.device_locales.locale(session)
}

#[derive(Clone)]
struct Device {
    person: String,
    locale: Locale,
    seen: i64,
}

/// Each device's language: as asked, as written down, and whose write is under way.
#[derive(Default)]
pub(crate) struct Devices(Mutex<State>);

#[derive(Default)]
struct State {
    asked: HashMap<String, Device>,
    saved: HashMap<String, Locale>,
    writing: HashSet<String>,
}

impl Devices {
    /// Starts from the rows `load` read, which are written down already.
    fn new(devices: HashMap<String, Device>) -> Self {
        let saved = devices.iter().map(|(d, v)| (d.clone(), v.locale)).collect();
        Devices(Mutex::new(State { asked: devices, saved, writing: HashSet::new() }))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Notes what the device asked in, and whether a write for it has to start: its language is not the one written
    /// down, and no write of it runs (that one writes the latest language before it ends).
    fn heard(&self, device: &str, person: &str, locale: Locale, now: i64) -> bool {
        let mut s = self.lock();
        s.asked.insert(device.to_owned(), Device { person: person.to_owned(), locale, seen: now });
        if s.saved.get(device) == Some(&locale) || s.writing.contains(device) {
            return false;
        }
        s.writing.insert(device.to_owned())
    }

    fn locale(&self, device: &str) -> Option<Locale> {
        self.lock().asked.get(device).map(|d| d.locale)
    }

    /// What to write next for `device`, or none when the language written down is the latest, which ends the write.
    /// Asked under the lock `heard` takes, so a language asked for meanwhile is either seen here or starts a write of
    /// its own.
    fn next(&self, device: &str) -> Option<Device> {
        let mut s = self.lock();
        match s.asked.get(device) {
            Some(d) if s.saved.get(device) != Some(&d.locale) => Some(d.clone()),
            _ => {
                s.writing.remove(device);
                None
            }
        }
    }

    fn saved_as(&self, device: &str, locale: Locale) {
        self.lock().saved.insert(device.to_owned(), locale);
    }

    /// The write failed: the device's next request tries again.
    fn give_up(&self, device: &str) {
        self.lock().writing.remove(device);
    }

    fn all(&self) -> Vec<(String, Device)> {
        self.lock().asked.iter().map(|(d, v)| (d.clone(), v.clone())).collect()
    }
}

/// Writes `device`'s language until the one written down is the latest asked for.
async fn keep(app: Arc<App>, device: String) {
    loop {
        // The language is read while the writer is held, so `flush` and this write see one order.
        let mut w = app.hub.writer().await;
        let Some(d) = app.device_locales.next(&device) else { return };
        if let Err(e) = upsert(&mut w, &device, &d).await {
            drop(w);
            tracing::warn!("cannot keep a device's language: {e}");
            app.device_locales.give_up(&device);
            return;
        }
        drop(w);
        app.device_locales.saved_as(&device, d.locale);
    }
}

/// Writes down every device's language with when it was seen, as the server stops: a write still under way is not
/// lost, and after the restart the device used last still names the person's language.
pub(crate) async fn flush(app: &App) {
    let mut w = app.hub.writer().await;
    for (device, d) in app.device_locales.all() {
        match upsert(&mut w, &device, &d).await {
            Ok(()) => app.device_locales.saved_as(&device, d.locale),
            Err(e) => tracing::warn!("cannot keep a device's language: {e}"),
        }
    }
}

async fn upsert(conn: &mut sqlx::SqliteConnection, device: &str, d: &Device) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO device_locales (device, person, locale, seen_at) VALUES (?, ?, ?, ?)
         ON CONFLICT (device) DO UPDATE SET person = excluded.person, locale = excluded.locale, seen_at = MAX(seen_at, excluded.seen_at)",
    )
    .bind(device)
    .bind(&d.person)
    .bind(d.locale.tag())
    .bind(d.seen)
    .execute(conn)
    .await
    .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_asking_in_its_own_language_again_starts_no_write() {
        let devices = Devices::default();
        assert!(devices.heard("phone", "p1", Locale::Tr, 1), "a new device's language is written down");
        // Its write runs: a browser in English starts one of its own, the phone asking again starts none.
        assert!(devices.heard("browser", "p1", Locale::En, 2));
        assert!(!devices.heard("phone", "p1", Locale::Tr, 3));
        assert_eq!(devices.next("phone").map(|d| (d.locale, d.seen)), Some((Locale::Tr, 3)));
        devices.saved_as("phone", Locale::Tr);
        assert!(devices.next("phone").is_none(), "written down, the write ends");
        // Back and forth between the two devices: nothing more to write.
        assert!(!devices.heard("phone", "p1", Locale::Tr, 4));
        devices.saved_as("browser", Locale::En);
        assert!(devices.next("browser").is_none());
        assert!(!devices.heard("browser", "p1", Locale::En, 5));
        assert!(!devices.heard("phone", "p1", Locale::Tr, 6));
        // A device that changes its language is written down again.
        assert!(devices.heard("phone", "p1", Locale::Ar, 7));
        assert_eq!(devices.locale("phone"), Some(Locale::Ar));
    }
}
