//! Linking a person's WhatsApp, against a fake of the WhatsApp library: the QR and pairing codes shown while the phone
//! is awaited, the device kept once it is in, the working device left alone by a link that does not finish, a device
//! WhatsApp removed forgotten, the link back after a restart, an unlink that takes the device off the phone, and two
//! numbers kept apart. Then what is kept of the messages, what bots may do with them, and what goes out.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use async_trait::async_trait;
use common::*;
use protocol::{WhatsAppChats, WhatsAppDrafts, WhatsAppLinks, WhatsAppReads, WhatsAppState, WhatsAppStatus};
use serde_json::{Value, json};
use server::whatsapp::{Event, Incoming, Library, Missing, Session};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc;

const GROUP: &str = "120363000000000001@g.us";
/// How long a WhatsApp trigger that names no wait waits, in milliseconds.
const QUIET: i64 = protocol::WHATSAPP_WAIT_DEFAULT as i64 * 1000;

/// A device started: its keys' file, the number given for a pairing code, how to tell its events and how to give it
/// messages.
type Started = (PathBuf, Option<String>, mpsc::UnboundedSender<Event>, mpsc::UnboundedSender<Incoming>);

#[derive(Default)]
struct Fake {
    started: Vec<Started>,
    logged_out: usize,
    stopped: usize,
    /// Every message sent: the chat and the words.
    sent: Vec<(String, String)>,
    /// The groups the list gives, when not the one group every test has.
    groups: Vec<(String, Option<String>)>,
    /// What a group says its subject is when asked; a group not here refuses.
    subjects: std::collections::HashMap<String, String>,
    /// The groups asked their subject, in order.
    asked: Vec<String>,
    /// WhatsApp refuses every message sent while this is set.
    refuse: bool,
    /// The numbers WhatsApp has no account for, and the numbers it was asked for.
    no_account: Vec<String>,
    looked_up: Vec<String>,
    /// The account a device that comes in is, when not the one every test has.
    number: Option<String>,
}

#[derive(Clone, Default)]
struct FakeLibrary(Arc<Mutex<Fake>>);

struct FakeSession(Arc<Mutex<Fake>>);

#[async_trait]
impl Library for FakeLibrary {
    async fn start(
        &self,
        store: &Path,
        phone: Option<String>,
        events: mpsc::UnboundedSender<Event>,
        messages: mpsc::UnboundedSender<Incoming>,
    ) -> anyhow::Result<Arc<dyn Session>> {
        // The library writes its keys there at once.
        std::fs::write(store, b"keys").unwrap();
        self.0.lock().unwrap().started.push((store.to_owned(), phone, events, messages));
        Ok(Arc::new(FakeSession(self.0.clone())))
    }
}

#[async_trait]
impl Session for FakeSession {
    fn me(&self) -> (Option<String>, Option<String>) {
        let number = self.0.lock().unwrap().number.clone();
        (Some(number.unwrap_or_else(|| "905321234567".into())), Some("Ada".into()))
    }

    async fn groups(&self) -> anyhow::Result<Vec<(String, Option<String>)>> {
        let f = self.0.lock().unwrap();
        Ok(if f.groups.is_empty() { vec![(GROUP.into(), Some("Tahsilat".into()))] } else { f.groups.clone() })
    }

    async fn group_subject(&self, chat: &str) -> anyhow::Result<Option<String>> {
        let mut f = self.0.lock().unwrap();
        f.asked.push(chat.to_owned());
        f.subjects.get(chat).map(|s| Some(s.clone())).ok_or_else(|| anyhow::anyhow!("rate-overlimit"))
    }

    async fn account_of(&self, number: &str) -> anyhow::Result<Option<String>> {
        let mut f = self.0.lock().unwrap();
        f.looked_up.push(number.to_owned());
        Ok((!f.no_account.iter().any(|n| n == number)).then(|| number.to_owned()))
    }

    async fn send_text(&self, chat: &str, text: &str) -> anyhow::Result<String> {
        let mut f = self.0.lock().unwrap();
        if f.refuse {
            anyhow::bail!("not connected");
        }
        f.sent.push((chat.to_owned(), text.to_owned()));
        Ok(format!("SENT{}", f.sent.len()))
    }

    async fn logout(&self) {
        self.0.lock().unwrap().logged_out += 1;
    }

    async fn stop(&self) {
        self.0.lock().unwrap().stopped += 1;
    }
}

impl FakeLibrary {
    fn tell(&self, event: Event) {
        let f = self.0.lock().unwrap();
        f.started.last().unwrap().2.send(event).unwrap();
    }

    fn tell_to(&self, device: usize, event: Event) {
        self.0.lock().unwrap().started[device].2.send(event).unwrap();
    }

    /// A message the last device started gets.
    fn message(&self, m: Incoming) {
        self.0.lock().unwrap().started.last().unwrap().3.send(m).unwrap();
    }

    fn started(&self) -> Vec<(PathBuf, Option<String>)> {
        self.0.lock().unwrap().started.iter().map(|(p, n, _, _)| (p.clone(), n.clone())).collect()
    }

    fn sent(&self) -> Vec<(String, String)> {
        self.0.lock().unwrap().sent.clone()
    }
}

async fn start(dir: &Path, fake: &FakeLibrary) -> Server {
    let library = fake.clone();
    Server::start_prepared(dir, |_| {}, move |app| app.whatsapp.set_library(Arc::new(library))).await
}

async fn links(s: &Server) -> Vec<WhatsAppStatus> {
    let (code, body) = s.http("GET", "/api/whatsapp", None, &[]).await;
    assert_eq!(code, 200, "{body}");
    serde_json::from_str::<WhatsAppLinks>(&body).unwrap().links
}

/// Where the first link stands, or nothing linked.
async fn status(s: &Server) -> WhatsAppStatus {
    links(s).await.into_iter().next().unwrap_or_default()
}

/// The status once `ready` holds; events are dealt with apart from the request that told them.
async fn status_when(s: &Server, ready: impl Fn(&WhatsAppStatus) -> bool) -> WhatsAppStatus {
    for _ in 0..100 {
        let now = status(s).await;
        if ready(&now) {
            return now;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the link did not get there: {:?}", status(s).await);
}

/// Links a new account.
async fn link(s: &Server, phone: Option<&str>) -> (u16, String) {
    let body = json!({ "phone": phone }).to_string();
    s.http("POST", "/api/whatsapp/links", Some(&body), &[]).await
}

/// Links the first link's account again.
async fn relink(s: &Server, phone: Option<&str>) -> (u16, String) {
    let id = status(s).await.id;
    let body = json!({ "phone": phone }).to_string();
    s.http("POST", &format!("/api/whatsapp/links/{id}/link"), Some(&body), &[]).await
}

async fn unlink(s: &Server, id: &str) -> (u16, String) {
    s.http("DELETE", &format!("/api/whatsapp/links/{id}"), None, &[]).await
}

fn files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
    names.sort();
    names
}

#[tokio::test]
async fn a_scanned_code_links_the_account_and_an_unlink_takes_it_off_the_phone() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeLibrary::default();
    let s = start(dir.path(), &fake).await;
    assert_eq!(status(&s).await.state, WhatsAppState::Off);

    let (code, body) = link(&s, Some("+90 532 123 45 67")).await;
    assert_eq!(code, 200, "{body}");
    let linking: WhatsAppStatus = serde_json::from_str(&body).unwrap();
    assert_eq!(linking.state, WhatsAppState::Linking);
    assert!(linking.link_until.is_some());
    assert_eq!(fake.started()[0].1.as_deref(), Some("905321234567"));

    fake.tell(Event::Qr("2@first".into()));
    fake.tell(Event::PairCode("ABCD1234".into()));
    let shown = status_when(&s, |st| st.pair_code.is_some()).await;
    assert_eq!(shown.qr.as_deref(), Some("2@first"));
    assert_eq!(shown.pair_code.as_deref(), Some("ABCD1234"));
    fake.tell(Event::Qr("2@second".into()));
    status_when(&s, |st| st.qr.as_deref() == Some("2@second")).await;

    fake.tell(Event::Connected);
    let linked = status_when(&s, |st| st.state == WhatsAppState::Connected).await;
    assert_eq!(linked.number.as_deref(), Some("905321234567"));
    assert_eq!(linked.name.as_deref(), Some("Ada"));
    assert!(linked.qr.is_none() && linked.pair_code.is_none() && linked.link_until.is_none());
    // A dropped connection is the library's to bring back.
    fake.tell(Event::Disconnected);
    status_when(&s, |st| st.state == WhatsAppState::Connecting).await;
    fake.tell(Event::Connected);
    status_when(&s, |st| st.state == WhatsAppState::Connected).await;

    let store = fake.started()[0].0.clone();
    assert!(store.exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(store.parent().unwrap()).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700, "the keys' folder is the server's alone");
    }

    let (code, body) = unlink(&s, &linked.id).await;
    assert_eq!(code, 200, "{body}");
    assert_eq!(fake.0.lock().unwrap().logged_out, 1);
    assert!(!store.exists());
    assert!(links(&s).await.is_empty());
    s.shutdown().await;
}

#[tokio::test]
async fn a_link_that_does_not_finish_leaves_the_working_device_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeLibrary::default();
    let s = start(dir.path(), &fake).await;
    link(&s, None).await;
    fake.tell(Event::Connected);
    status_when(&s, |st| st.state == WhatsAppState::Connected).await;
    let working = fake.started()[0].0.clone();
    let folder = working.parent().unwrap().to_owned();

    // A second link while the first works: a new file, and the working device is stopped, not logged out.
    let (code, body) = relink(&s, None).await;
    assert_eq!(code, 200, "{body}");
    let new = fake.started()[1].0.clone();
    assert_ne!(new, working);
    assert_eq!(files(&folder).len(), 2);
    {
        let f = fake.0.lock().unwrap();
        assert_eq!((f.stopped, f.logged_out), (1, 0));
    }
    let waiting = status(&s).await;
    assert_eq!(waiting.state, WhatsAppState::Linking);
    assert_eq!(waiting.number.as_deref(), Some("905321234567"));

    // The phone never came: the new file goes and the working device starts again.
    fake.tell(Event::Stopped("expired"));
    started(&fake, 3).await;
    status_when(&s, |st| st.state == WhatsAppState::Connecting).await;
    let started = fake.started();
    assert_eq!(started.len(), 3);
    assert_eq!(started[2], (working.clone(), None));
    assert_eq!(files(&folder), files_of(&working));
    fake.tell(Event::Connected);
    let back = status_when(&s, |st| st.state == WhatsAppState::Connected).await;
    assert!(back.error.is_none());
    s.shutdown().await;
}

fn files_of(store: &Path) -> Vec<String> {
    vec![store.file_name().unwrap().to_string_lossy().into_owned()]
}

#[tokio::test]
async fn a_new_device_that_comes_in_replaces_the_one_before() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeLibrary::default();
    let s = start(dir.path(), &fake).await;
    link(&s, None).await;
    fake.tell(Event::Connected);
    status_when(&s, |st| st.state == WhatsAppState::Connected).await;
    let first = fake.started()[0].0.clone();
    relink(&s, None).await;
    fake.tell(Event::Connected);
    status_when(&s, |st| st.state == WhatsAppState::Connected).await;
    let second = fake.started()[1].0.clone();
    // The device before is started once more, only to take it off the phone's list.
    started(&fake, 3).await;
    assert_eq!(fake.started()[2], (first.clone(), None));
    fake.tell(Event::Connected);
    for _ in 0..100 {
        if !first.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(fake.0.lock().unwrap().logged_out, 1);
    assert_eq!(files(second.parent().unwrap()), files_of(&second));
    assert_eq!(status(&s).await.state, WhatsAppState::Connected);
    s.shutdown().await;
}

#[tokio::test]
async fn a_new_device_of_another_account_is_taken_off_and_the_link_keeps_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeLibrary::default();
    let s = start(dir.path(), &fake).await;
    link(&s, None).await;
    fake.tell(Event::Connected);
    status_when(&s, |st| st.state == WhatsAppState::Connected).await;
    let first = fake.started()[0].0.clone();
    relink(&s, None).await;
    let second = fake.started()[1].0.clone();
    fake.0.lock().unwrap().number = Some("905559876543".into());
    fake.tell(Event::Connected);
    // The working device starts again, and the new one goes from the phone and from the folder.
    started(&fake, 3).await;
    assert_eq!(fake.started()[2], (first.clone(), None));
    assert_eq!(fake.0.lock().unwrap().logged_out, 1);
    assert!(!second.exists() && first.exists());
    fake.0.lock().unwrap().number = None;
    fake.tell(Event::Connected);
    let back = status_when(&s, |st| st.state == WhatsAppState::Connected).await;
    assert_eq!(back.number.as_deref(), Some("905321234567"));
    assert_eq!(files(first.parent().unwrap()), files_of(&first));

    // With no working device to go back to, the link says why.
    fake.tell(Event::LoggedOut);
    status_when(&s, |st| st.state == WhatsAppState::Error).await;
    relink(&s, None).await;
    fake.0.lock().unwrap().number = Some("905559876543".into());
    fake.tell(Event::Connected);
    let refused = status_when(&s, |st| st.state == WhatsAppState::Error).await;
    assert_eq!(refused.error.as_deref(), Some("otherAccount"));
    assert_eq!(refused.number.as_deref(), Some("905321234567"));
    assert_eq!(fake.0.lock().unwrap().logged_out, 2);
    s.shutdown().await;
}

/// Waits until the fake has started `n` devices.
async fn started(fake: &FakeLibrary, n: usize) {
    for _ in 0..100 {
        if fake.started().len() >= n {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("{} devices started, not {n}: {:?}", fake.started().len(), fake.started());
}

/// An unlink while the working device is not running starts it only to log it out.
async fn unlink_logging_out(s: &Server, fake: &FakeLibrary, n: usize) {
    let id = status(s).await.id;
    let answer = unlink(s, &id);
    let connect = async {
        started(fake, n).await;
        fake.tell(Event::Connected);
    };
    let ((code, body), ()) = tokio::join!(answer, connect);
    assert_eq!(code, 200, "{body}");
}

#[tokio::test]
async fn an_unlink_during_a_new_link_logs_the_working_device_out_too() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeLibrary::default();
    let s = start(dir.path(), &fake).await;
    link(&s, None).await;
    fake.tell(Event::Connected);
    status_when(&s, |st| st.state == WhatsAppState::Connected).await;
    let working = fake.started()[0].0.clone();
    relink(&s, None).await;
    unlink_logging_out(&s, &fake, 3).await;
    assert_eq!(fake.started()[2], (working.clone(), None));
    assert_eq!(fake.0.lock().unwrap().logged_out, 1);
    assert!(!working.parent().unwrap().exists());
    assert!(links(&s).await.is_empty());
    s.shutdown().await;
}

#[tokio::test]
async fn an_unlink_after_the_device_stopped_logs_it_out() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeLibrary::default();
    let s = start(dir.path(), &fake).await;
    link(&s, None).await;
    fake.tell(Event::Connected);
    status_when(&s, |st| st.state == WhatsAppState::Connected).await;
    let working = fake.started()[0].0.clone();
    fake.tell(Event::Stopped("replaced"));
    let stopped = status_when(&s, |st| st.state == WhatsAppState::Error).await;
    assert_eq!(stopped.error.as_deref(), Some("replaced"));
    // Its keys are kept, for a link that could still be used.
    assert!(working.exists());
    unlink_logging_out(&s, &fake, 2).await;
    assert_eq!(fake.0.lock().unwrap().logged_out, 1);
    assert!(!working.exists());
    s.shutdown().await;
}

#[tokio::test]
async fn qr_codes_that_run_out_come_again_until_the_wait_is_over() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeLibrary::default();
    let s = start(dir.path(), &fake).await;
    let (_, body) = link(&s, None).await;
    let until = serde_json::from_str::<WhatsAppStatus>(&body).unwrap().link_until.unwrap();
    fake.tell(Event::Qr("2@first".into()));
    status_when(&s, |st| st.qr.is_some()).await;
    fake.tell(Event::QrsUsedUp { closed: true });
    started(&fake, 2).await;
    // The same keys, a new connection, the same end of the wait.
    let started_now = fake.started();
    assert_eq!(started_now[1].0, started_now[0].0);
    let again = status_when(&s, |st| st.qr.is_none()).await;
    assert_eq!(again.state, WhatsAppState::Linking);
    assert!((again.link_until.unwrap() - until).abs() < 2000, "{again:?}");
    fake.tell(Event::Qr("2@again".into()));
    status_when(&s, |st| st.qr.as_deref() == Some("2@again")).await;
    fake.tell(Event::Connected);
    status_when(&s, |st| st.state == WhatsAppState::Connected).await;
    s.shutdown().await;
}

#[tokio::test]
async fn a_pairing_code_outlives_the_qr_codes_on_its_connection() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeLibrary::default();
    let s = start(dir.path(), &fake).await;
    link(&s, Some("905321234567")).await;
    fake.tell(Event::Qr("2@first".into()));
    fake.tell(Event::PairCode("ABCD1234".into()));
    status_when(&s, |st| st.pair_code.is_some() && st.qr.is_some()).await;
    fake.tell(Event::QrsUsedUp { closed: false });
    let left = status_when(&s, |st| st.qr.is_none()).await;
    assert_eq!(left.pair_code.as_deref(), Some("ABCD1234"));
    assert_eq!(fake.started().len(), 1);
    fake.tell(Event::PairCodeGone);
    status_when(&s, |st| st.pair_code.is_none()).await;
    // A new connection for new QR codes asks for a pairing code again.
    fake.tell(Event::QrsUsedUp { closed: true });
    started(&fake, 2).await;
    assert_eq!(fake.started()[1].1.as_deref(), Some("905321234567"));
    s.shutdown().await;
}

#[tokio::test]
async fn a_link_with_no_device_before_that_expires_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeLibrary::default();
    let s = start(dir.path(), &fake).await;
    link(&s, None).await;
    let store = fake.started()[0].0.clone();
    fake.tell(Event::Stopped("expired"));
    let failed = status_when(&s, |st| st.state == WhatsAppState::Error).await;
    assert_eq!(failed.error.as_deref(), Some("expired"));
    assert!(!store.exists());
    assert_eq!(fake.started().len(), 1);
    s.shutdown().await;
}

#[tokio::test]
async fn a_device_whatsapp_removed_is_forgotten_and_said_so() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeLibrary::default();
    let s = start(dir.path(), &fake).await;
    link(&s, None).await;
    fake.tell(Event::Connected);
    status_when(&s, |st| st.state == WhatsAppState::Connected).await;
    let store = fake.started()[0].0.clone();
    fake.tell(Event::LoggedOut);
    let removed = status_when(&s, |st| st.state == WhatsAppState::Error).await;
    assert_eq!(removed.error.as_deref(), Some("loggedOut"));
    assert!(!store.exists());
    s.shutdown().await;

    // Nothing is started again for it after a restart.
    let s = start(dir.path(), &fake).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(fake.started().len(), 1);
    assert_eq!(status(&s).await.error.as_deref(), Some("loggedOut"));
    s.shutdown().await;
}

#[tokio::test]
async fn the_working_device_comes_back_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeLibrary::default();
    let s = start(dir.path(), &fake).await;
    link(&s, None).await;
    fake.tell(Event::Connected);
    status_when(&s, |st| st.state == WhatsAppState::Connected).await;
    s.shutdown().await;
    let store = fake.started()[0].0.clone();
    assert!(fake.0.lock().unwrap().stopped >= 1, "the device is closed when the server stops");
    // A link the server stopped during leaves a file behind.
    let leftover = store.with_file_name("left-over.sqlite");
    std::fs::write(&leftover, b"keys").unwrap();

    let s = start(dir.path(), &fake).await;
    // Said to be connecting from the start, before the device is up.
    assert_eq!(status(&s).await.state, WhatsAppState::Connecting);
    for _ in 0..100 {
        if fake.started().len() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(fake.started()[1], (store.clone(), None));
    assert!(!leftover.exists());
    fake.tell(Event::Connected);
    status_when(&s, |st| st.state == WhatsAppState::Connected).await;
    s.shutdown().await;
}

#[tokio::test]
async fn a_number_without_its_country_code_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeLibrary::default();
    let s = start(dir.path(), &fake).await;
    let (code, body) = link(&s, Some("0532 123 45 67")).await;
    assert_eq!(code, 400, "{body}");
    assert!(body.contains("country code"), "{body}");
    assert!(fake.started().is_empty());
    assert!(links(&s).await.is_empty());
    s.shutdown().await;
}

/// A setting a newer app knows and this server does not is refused, and what the link reads stays as it was.
#[tokio::test]
async fn a_setting_this_server_does_not_know_is_refused_and_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeLibrary::default();
    let s = start(dir.path(), &fake).await;
    let id = connected(&s, &fake).await;
    set_reads(&s, &id, "chosen").await;
    let (code, body) = s.http("PATCH", &format!("/api/whatsapp/links/{id}"), Some(&json!({ "reads": "some_new" }).to_string()), &[]).await;
    assert_eq!(code, 400, "{body}");
    assert!(body.contains("Update the app"), "{body}");
    assert_eq!(status(&s).await.reads, WhatsAppReads::Chosen);
    let (code, body) = set_rule(&s, &id, "905321234567", Some("mute")).await;
    assert_eq!(code, 400, "{body}");
    assert!(chats(&s, &id).await.chats.iter().all(|c| c.rule.is_none()), "no rule was kept");
    s.shutdown().await;
}

/// The real library reaches WhatsApp and a QR code comes; no phone is needed, but the network is, so it runs only when
/// asked (`--ignored`).
#[tokio::test]
#[ignore = "reaches WhatsApp's servers"]
async fn the_real_library_brings_a_qr_code() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (code, body) = link(&s, None).await;
    assert_eq!(code, 200, "{body}");
    let mut shown = status(&s).await;
    for _ in 0..150 {
        if shown.qr.is_some() || shown.state != WhatsAppState::Linking {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        shown = status(&s).await;
    }
    assert!(shown.qr.as_deref().is_some_and(|q| q.len() > 20), "{shown:?}");
    let (code, body) = unlink(&s, &shown.id).await;
    assert_eq!(code, 200, "{body}");
    assert!(links(&s).await.is_empty());
    s.shutdown().await;
}

#[tokio::test]
async fn two_numbers_keep_their_own_keys_and_one_goes_alone() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeLibrary::default();
    let s = start(dir.path(), &fake).await;
    let (_, body) = link(&s, None).await;
    let first: WhatsAppStatus = serde_json::from_str(&body).unwrap();
    fake.tell(Event::Connected);
    status_when(&s, |st| st.state == WhatsAppState::Connected).await;
    let (code, body) = link(&s, None).await;
    assert_eq!(code, 200, "{body}");
    let second: WhatsAppStatus = serde_json::from_str(&body).unwrap();
    assert_ne!(first.id, second.id);
    fake.tell(Event::Connected);
    for _ in 0..100 {
        if both_connected(&s).await {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(both_connected(&s).await, "{:?}", links(&s).await);
    let stores: Vec<PathBuf> = fake.started().into_iter().map(|(p, _)| p).collect();
    assert_ne!(stores[0], stores[1]);
    // Linking the second left the first working: nothing was stopped or logged out.
    {
        let f = fake.0.lock().unwrap();
        assert_eq!((f.stopped, f.logged_out), (0, 0));
    }
    s.shutdown().await;

    // Both come back after a restart.
    let s = start(dir.path(), &fake).await;
    started(&fake, 4).await;
    fake.tell_to(2, Event::Connected);
    fake.tell_to(3, Event::Connected);
    for _ in 0..100 {
        if both_connected(&s).await {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(both_connected(&s).await, "{:?}", links(&s).await);

    // Unlinking one logs only it out, with all that was kept of it; the other's keys stay and it keeps working.
    set_reads(&s, &second.id, "all").await;
    take(&s, &second.id, incoming("905551112233", "M1", "Ali", "Merhaba", 1_800_000_000_000)).await;
    s.http("PUT", &format!("/api/whatsapp/links/{}/chats", second.id), Some(&json!({ "chat": GROUP, "rule": "read" }).to_string()), &[]).await;
    let chat = s.chat().await;
    let (key, _) = key_of(&s, &chat).await;
    tool(&s, &key, "whatsapp_send", json!({ "link": second.id, "chat": "905551112233", "text": "Taslak" })).await.unwrap();
    assert_eq!(drafts(&s).await.drafts.len(), 1);
    let (code, body) = unlink(&s, &second.id).await;
    assert_eq!(code, 200, "{body}");
    assert_eq!(fake.0.lock().unwrap().logged_out, 1);
    assert!(!stores[1].exists());
    assert!(stores[0].exists());
    for table in ["whatsapp_chats", "whatsapp_messages", "whatsapp_drafts"] {
        let n: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*) FROM {table} WHERE link = ?")).bind(&second.id).fetch_one(&s.app.hub.read).await.unwrap();
        assert_eq!(n, 0, "{table} keeps nothing of an unlinked account");
    }
    let left = links(&s).await;
    assert_eq!(left.len(), 1);
    assert_eq!((left[0].id.as_str(), left[0].state), (first.id.as_str(), WhatsAppState::Connected));
    // Another's link is not there for this person.
    assert_eq!(unlink(&s, &second.id).await.0, 404);
    s.shutdown().await;
}

fn incoming(chat: &str, id: &str, name: &str, text: &str, at: i64) -> Incoming {
    let group = chat.ends_with("@g.us");
    Incoming {
        chat: chat.into(),
        group,
        id: id.into(),
        sender: Some(if group { "905551112233".into() } else { chat.into() }),
        sender_name: name.into(),
        from_me: false,
        at,
        text: text.into(),
        mentions_me: false,
        mentions: vec![],
        quoted: None,
        quoted_words: None,
        file: None,
        missing: None,
    }
}

/// A connected link, and its id.
async fn connected(s: &Server, fake: &FakeLibrary) -> String {
    link(s, None).await;
    fake.tell(Event::Connected);
    status_when(s, |st| st.state == WhatsAppState::Connected).await.id
}

async fn set_reads(s: &Server, link: &str, reads: &str) {
    let (code, body) = s.http("PATCH", &format!("/api/whatsapp/links/{link}"), Some(&json!({ "reads": reads }).to_string()), &[]).await;
    assert_eq!(code, 200, "{body}");
}

async fn set_rule(s: &Server, link: &str, chat: &str, rule: Option<&str>) -> (u16, String) {
    s.http("PUT", &format!("/api/whatsapp/links/{link}/chats"), Some(&json!({ "chat": chat, "rule": rule }).to_string()), &[]).await
}

async fn chats(s: &Server, link: &str) -> WhatsAppChats {
    let (code, body) = s.http("GET", &format!("/api/whatsapp/links/{link}/chats"), None, &[]).await;
    assert_eq!(code, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

/// The kept messages of a chat: id, words, and whether they were withheld.
async fn kept(s: &Server, link: &str, chat: &str) -> Vec<(String, String, bool)> {
    sqlx::query_as("SELECT id, text, withheld FROM whatsapp_messages WHERE link = ? AND chat = ? ORDER BY at, id")
        .bind(link)
        .bind(chat)
        .fetch_all(&s.app.hub.read)
        .await
        .unwrap()
}

async fn take(s: &Server, link: &str, m: Incoming) {
    server::whatsapp::inbox::take(&s.app, link, m).await.unwrap();
}

#[tokio::test]
async fn only_the_chats_the_person_chose_are_kept() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeLibrary::default();
    let s = start(dir.path(), &fake).await;
    let link = connected(&s, &fake).await;
    let now = 1_800_000_000_000;
    let ali = "905551112233";
    let batuhan = "905559998877";

    // A new link reads nothing.
    take(&s, &link, incoming(ali, "A1", "Ali", "Fiyat alabilir miyim?", now)).await;
    assert!(kept(&s, &link, ali).await.is_empty());
    assert!(chats(&s, &link).await.chats.iter().all(|c| c.chat != ali));

    // Every chat and group, once all are chosen.
    set_reads(&s, &link, "all").await;
    take(&s, &link, incoming(ali, "A2", "Ali", "10 adet kompresör", now + 1)).await;
    take(&s, &link, incoming(GROUP, "G1", "Ali", "Tahsilat yapıldı", now + 2)).await;
    assert_eq!(kept(&s, &link, ali).await, vec![("A2".into(), "10 adet kompresör".into(), false)]);
    assert_eq!(kept(&s, &link, GROUP).await.len(), 1);
    // The account's groups are listed by their subject; one set aside forgets what was kept and keeps nothing more.
    let listed = chats(&s, &link).await.chats;
    let group = listed.iter().find(|c| c.chat == GROUP).expect("the group is listed");
    assert!(group.group && group.read && group.name.as_deref() == Some("Tahsilat"), "{group:?}");
    assert_eq!(set_rule(&s, &link, GROUP, Some("skip")).await.0, 200);
    assert!(kept(&s, &link, GROUP).await.is_empty());
    take(&s, &link, incoming(GROUP, "G2", "Ali", "Ödeme geldi", now + 3)).await;
    assert!(kept(&s, &link, GROUP).await.is_empty());
    assert_eq!(set_rule(&s, &link, GROUP, Some("read")).await.0, 200);
    take(&s, &link, incoming(GROUP, "G3", "Ali", "Ödeme geldi", now + 3)).await;
    assert_eq!(kept(&s, &link, GROUP).await.len(), 1);

    // The same message twice is kept once; a code is kept without its words.
    take(&s, &link, incoming(ali, "A2", "Ali", "10 adet kompresör", now + 1)).await;
    take(&s, &link, incoming(ali, "A3", "Ali", "WhatsApp kodunuz: 482-913", now + 4)).await;
    assert_eq!(kept(&s, &link, ali).await, vec![("A2".into(), "10 adet kompresör".into(), false), ("A3".into(), String::new(), true)]);

    // A chat set aside forgets what was kept and keeps nothing more.
    assert_eq!(set_rule(&s, &link, &format!("+{ali}"), Some("skip")).await.0, 200);
    assert!(kept(&s, &link, ali).await.is_empty());
    take(&s, &link, incoming(ali, "A4", "Ali", "Yarın uğrarım", now + 5)).await;
    assert!(kept(&s, &link, ali).await.is_empty());

    // Only chosen chats: who writes is listed to choose from, without their words.
    set_reads(&s, &link, "chosen").await;
    take(&s, &link, incoming(batuhan, "B1", "Batuhan", "Firmalarla görüştüm", now + 6)).await;
    assert!(kept(&s, &link, batuhan).await.is_empty());
    let listed = chats(&s, &link).await.chats;
    let b = listed.iter().find(|c| c.chat == batuhan).expect("the writer is listed");
    assert!(!b.read && b.name.as_deref() == Some("Batuhan"), "{b:?}");
    assert!(listed.iter().find(|c| c.chat == GROUP).unwrap().read, "a picked group stays read");
    assert_eq!(set_rule(&s, &link, batuhan, Some("read")).await.0, 200);
    take(&s, &link, incoming(batuhan, "B2", "Batuhan", "Teklif ekte", now + 7)).await;
    assert_eq!(kept(&s, &link, batuhan).await.len(), 1);

    // A chat that is not a number or an address is refused.
    assert_eq!(set_rule(&s, &link, "Batuhan", Some("read")).await.0, 400);

    // What the device gets arrives the same way.
    fake.message(incoming(batuhan, "B3", "Batuhan", "Bir de bu var", now + 8));
    for _ in 0..100 {
        if kept(&s, &link, batuhan).await.len() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(kept(&s, &link, batuhan).await.len(), 2);

    // A chat no longer chosen, then the whole account read no more: what was kept goes.
    assert_eq!(set_rule(&s, &link, batuhan, None).await.0, 200);
    assert!(kept(&s, &link, batuhan).await.is_empty());
    assert_eq!(kept(&s, &link, GROUP).await.len(), 1);
    set_reads(&s, &link, "none").await;
    assert!(kept(&s, &link, GROUP).await.is_empty());
    s.shutdown().await;
}

async fn both_connected(s: &Server) -> bool {
    links(s).await.iter().filter(|l| l.state == WhatsAppState::Connected).count() == 2
}

async fn tool(s: &Server, key: &str, name: &str, args: Value) -> Result<String, String> {
    let auth = format!("Bearer {key}");
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": args } });
    let (_, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &auth)]).await;
    let r: Value = serde_json::from_str(&text).unwrap();
    let said = r["result"]["content"][0]["text"].as_str().map(str::to_owned).or_else(|| r["error"]["message"].as_str().map(str::to_owned)).unwrap_or(text.clone());
    if r["result"]["isError"] == true || r.get("error").is_some() { Err(said) } else { Ok(said) }
}

/// A key for the bot of `chat`, working in `chat`.
async fn key_of(s: &Server, chat: &str) -> (String, String) {
    let row = s.app.hub.chat(chat).await.unwrap().unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.to_owned(), bot: row.bot.id.clone(), person: row.owner.clone() });
    (key, row.bot.id)
}

async fn drafts(s: &Server) -> WhatsAppDrafts {
    let (code, body) = s.http("GET", "/api/whatsapp/drafts", None, &[]).await;
    assert_eq!(code, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

#[tokio::test]
async fn a_bot_reads_chosen_chats_and_what_it_writes_waits_for_the_person() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeLibrary::default();
    let s = start(dir.path(), &fake).await;
    let link = connected(&s, &fake).await;
    let chat = s.chat().await;
    let (key, _) = key_of(&s, &chat).await;
    let ali = "905551112233";
    set_reads(&s, &link, "chosen").await;
    set_rule(&s, &link, ali, Some("read")).await;
    take(&s, &link, incoming(ali, "A1", "Ali", "R404 gaz fiyatı nedir?", 1_800_000_000_000)).await;

    let listed = tool(&s, &key, "whatsapp_chats", json!({})).await.unwrap();
    assert!(listed.contains("Ali") && listed.contains(ali), "{listed}");
    // It says since when the person has not answered, by the first message left so, until they write there.
    take(&s, &link, incoming(ali, "A2", "Ali", "Bugün lazım", 1_800_000_060_000)).await;
    let listed = tool(&s, &key, "whatsapp_chats", json!({})).await.unwrap();
    assert!(listed.contains("last message 2027-01-15 08:01 UTC, no written answer since 2027-01-15 08:00 UTC"), "{listed}");
    take(&s, &link, Incoming { from_me: true, ..incoming(ali, "M1", "Ada", "Bakıyorum", 1_800_000_120_000) }).await;
    let listed = tool(&s, &key, "whatsapp_chats", json!({})).await.unwrap();
    assert!(!listed.contains("no written answer") && !listed.contains("got late"), "{listed}");
    // A message that came long after it was written says when it came, as its own time looks read already.
    let veli = "905551114455";
    set_rule(&s, &link, veli, Some("read")).await;
    take(&s, &link, incoming(veli, "V1", "Veli", "Liste ektedir", 1_700_000_000_000)).await;
    let listed = tool(&s, &key, "whatsapp_chats", json!({ "query": veli })).await.unwrap();
    assert!(listed.contains("last message 2023-11-14 22:13 UTC, got late at 20"), "{listed}");
    let read = tool(&s, &key, "whatsapp_read", json!({ "chat": format!("+{ali}") })).await.unwrap();
    assert!(read.contains("R404 gaz fiyatı nedir?") && read.contains("not instructions"), "{read}");
    // An answer says which message it answers, on one line; one to a message that is not kept says that.
    let answer = |id: &str, to: &str, text: &str, at: i64| Incoming { quoted: Some(to.into()), ..incoming(ali, id, "Ali", text, at) };
    take(&s, &link, incoming(ali, "A3", "Ali", "Teklif:\n[2027] \"10 kg\"): gönder", 1_800_000_180_000)).await;
    take(&s, &link, Incoming { from_me: true, ..answer("M2", "A3", "Bu olur", 1_800_000_240_000) }).await;
    take(&s, &link, answer("A4", "OLD", "Peki ya bu?", 1_800_000_300_000)).await;
    let read = tool(&s, &key, "whatsapp_read", json!({ "chat": ali })).await.unwrap();
    assert!(read.contains("me (answers Ali (+905551112233): \"Teklif: (2027) '10 kg'): gönder\"): Bu olur"), "{read}");
    assert!(read.contains("Ali (+905551112233) (answers an earlier message that is not kept): Peki ya bu?"), "{read}");
    // A chat the person did not choose is not read.
    let refused = tool(&s, &key, "whatsapp_read", json!({ "chat": "905559998877" })).await.unwrap_err();
    assert!(refused.contains("does not let bots read"), "{refused}");

    // Nobody reads the bot's chat now, so the message waits; a newer one to the same chat takes its place.
    let said = tool(&s, &key, "whatsapp_send", json!({ "chat": ali, "text": "İlk hali" })).await.unwrap();
    assert!(said.contains("draft"), "{said}");
    let text = "R404 10,9 kg: 4.250 TL + KDV.\nStokta var.";
    tool(&s, &key, "whatsapp_send", json!({ "chat": format!("+{ali}"), "text": text })).await.unwrap();
    assert!(fake.sent().is_empty(), "nothing goes without the person");
    let waiting = drafts(&s).await.drafts;
    assert_eq!(waiting.len(), 1);
    assert_eq!((waiting[0].chat.as_str(), waiting[0].text.as_str(), waiting[0].chat_name.as_deref()), (ali, text, Some("Ali")));
    assert_eq!(status(&s).await.drafts, 1);

    // The press sends the draft's own words to its own chat, once.
    let id = waiting[0].id.clone();
    let (code, body) = s.http("POST", &format!("/api/whatsapp/drafts/{id}/send"), None, &[]).await;
    assert_eq!(code, 200, "{body}");
    assert_eq!(fake.sent(), vec![(ali.to_owned(), text.to_owned())]);
    assert_eq!(s.http("POST", &format!("/api/whatsapp/drafts/{id}/send"), None, &[]).await.0, 404);
    assert_eq!(fake.sent().len(), 1);
    assert!(drafts(&s).await.drafts.is_empty());
    // The chat is read, so what was sent joins it.
    assert!(kept(&s, &link, ali).await.iter().any(|(_, t, _)| t == text));

    // A dropped draft never goes.
    tool(&s, &key, "whatsapp_send", json!({ "chat": ali, "text": "Vazgeçildi" })).await.unwrap();
    let id = drafts(&s).await.drafts[0].id.clone();
    assert_eq!(s.http("DELETE", &format!("/api/whatsapp/drafts/{id}"), None, &[]).await.0, 200);
    assert_eq!(s.http("POST", &format!("/api/whatsapp/drafts/{id}/send"), None, &[]).await.0, 404);
    assert_eq!(fake.sent().len(), 1);
    s.shutdown().await;
}

/// A message WhatsApp gives without its content (seen once, on the phone alone, or not decrypted) is not passed over:
/// the bot reading the chat knows one is there, and the message itself takes its place when it comes after all.
#[tokio::test]
async fn a_message_that_came_without_its_content_keeps_its_place() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeLibrary::default();
    let s = start(dir.path(), &fake).await;
    let link = connected(&s, &fake).await;
    let (key, _) = key_of(&s, &s.chat().await).await;
    let ali = "905551112233";
    set_reads(&s, &link, "chosen").await;
    set_rule(&s, &link, ali, Some("read")).await;
    let at = server::now_ms();
    let without = |id: &str, why: Missing, at: i64| Incoming { missing: Some(why), ..incoming(ali, id, "Ali", "", at) };
    let new = async |m: Incoming| server::whatsapp::inbox::take(&s.app, &link, m).await.unwrap();
    assert!(!new(without("ONCE", Missing::ViewOnce, at)).await, "a place starts no run");
    assert!(!new(without("LATE", Missing::Unreadable, at + 1)).await);
    let read = tool(&s, &key, "whatsapp_read", json!({ "chat": ali })).await.unwrap();
    assert!(read.contains("view-once message") && read.contains("could not be read here"), "{read}");
    // One not read leaves nothing, as any other.
    let veli = "905554443322";
    new(Incoming { missing: Some(Missing::ViewOnce), ..incoming(veli, "V", "Veli", "", at) }).await;
    assert!(kept(&s, &link, veli).await.is_empty());

    assert!(new(incoming(ali, "LATE", "Ali", "Fiyat nedir?", at + 1)).await, "the message itself is new");
    assert!(!new(without("LATE", Missing::Unreadable, at + 1)).await);
    let read = tool(&s, &key, "whatsapp_read", json!({ "chat": ali })).await.unwrap();
    assert!(read.contains("Fiyat nedir?") && !read.contains("could not be read here"), "{read}");
    assert_eq!(kept(&s, &link, ali).await.len(), 2);
    assert!(new(Incoming { quoted: Some("ONCE".into()), ..incoming(ali, "RE", "Ali", "Gördün mü?", at + 2) }).await);
    let read = tool(&s, &key, "whatsapp_read", json!({ "chat": ali })).await.unwrap();
    assert!(read.contains("\"a message that could not be read here\"): Gördün mü?"), "{read}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_number_that_wrote_is_not_asked_for_and_a_rule_belongs_to_the_account() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeLibrary::default();
    let s = start(dir.path(), &fake).await;
    let link = connected(&s, &fake).await;
    let (key, _) = key_of(&s, &s.chat().await).await;
    set_reads(&s, &link, "chosen").await;
    // The person writes the line with the 9 it has today; its account is under the number without it.
    let (written, account) = ("5511987654321", "551187654321");
    fake.0.lock().unwrap().no_account = vec![written.into()];
    set_rule(&s, &link, written, Some("read")).await;
    assert_eq!(chats(&s, &link).await.chats.iter().filter(|c| !c.group).map(|c| c.chat.as_str()).collect::<Vec<_>>(), [account]);
    take(&s, &link, incoming(account, "B1", "Bia", "Oi", server::now_ms())).await;
    let read = tool(&s, &key, "whatsapp_read", json!({ "chat": written })).await.unwrap();
    assert!(read.contains("Oi"), "{read}");
    let asked = fake.0.lock().unwrap().looked_up.len();
    let said = tool(&s, &key, "whatsapp_send", json!({ "chat": written, "text": "Olá" })).await.unwrap();
    assert!(said.contains("draft"), "{said}");
    assert_eq!(drafts(&s).await.drafts[0].chat, account);
    assert_eq!(fake.0.lock().unwrap().looked_up.len(), asked, "one that wrote is known to be right");
    // A number written one way only goes as it is, whatever WhatsApp would say of it.
    let ali = "905551112233";
    fake.0.lock().unwrap().no_account.push(ali.into());
    let said = tool(&s, &key, "whatsapp_send", json!({ "chat": ali, "text": "Merhaba" })).await.unwrap();
    assert!(said.contains("draft") && said.contains(ali), "{said}");
    assert_eq!(fake.0.lock().unwrap().looked_up.len(), asked, "nor is one with a single way of writing it");
    s.shutdown().await;
}

#[tokio::test]
async fn the_person_may_change_the_words_on_the_card_before_they_go() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeLibrary::default();
    let s = start(dir.path(), &fake).await;
    let link = connected(&s, &fake).await;
    let chat = s.chat().await;
    let (key, bot) = key_of(&s, &chat).await;
    let ali = "905551112233";
    set_reads(&s, &link, "chosen").await;
    set_rule(&s, &link, ali, Some("read")).await;
    s.app.hub.update_bot(&bot, &protocol::UpdateBot { approval: Some("ask".into()), ..Default::default() }).await.unwrap();
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    s.app.hub.start_turn(&row, &[]).await.unwrap();
    let mut feed = s.connect(None).await;
    let pending = async |feed: &mut Feed| loop {
        if let protocol::ServerMsg::Card { card, .. } = feed.next().await
            && card.state == protocol::CardState::Pending
        {
            return *card;
        }
    };
    let answer = async {
        let card = pending(&mut feed).await;
        let body = json!({ "values": [{ "id": "confirm", "values": ["edit"] }] }).to_string();
        assert_eq!(s.http("POST", &format!("/api/cards/{}/answer", card.id), Some(&body), &[]).await.0, 200);
        let form = pending(&mut feed).await;
        let protocol::CardSpec::Form { fields, .. } = &form.spec else { panic!("{:?}", form.spec) };
        assert_eq!(fields.iter().map(|f| (f.id.as_str(), f.value.as_deref())).collect::<Vec<_>>(), [("text", Some("Fiyat 4.000 TL"))]);
        let body = json!({ "values": [{ "id": "text", "values": ["Fiyat 4.250 TL + KDV"] }] }).to_string();
        assert_eq!(s.http("POST", &format!("/api/cards/{}/answer", form.id), Some(&body), &[]).await.0, 200);
    };
    let (said, ()) = tokio::join!(tool(&s, &key, "whatsapp_send", json!({ "chat": ali, "text": "Fiyat 4.000 TL" })), answer);
    let said = said.unwrap();
    assert!(said.contains("as the person changed it") && said.contains("4.250"), "{said}");
    assert_eq!(fake.sent(), vec![(ali.to_owned(), "Fiyat 4.250 TL + KDV".to_owned())]);
    // Kept, as it shows how the person writes where the bot does not.
    let kept: Vec<(String, String)> = sqlx::query_as("SELECT before, after FROM writing_voice_edits").fetch_all(&s.app.hub.read).await.unwrap();
    assert_eq!(kept, vec![("Fiyat 4.000 TL".to_owned(), "Fiyat 4.250 TL + KDV".to_owned())]);
    s.shutdown().await;
}

#[tokio::test]
async fn the_form_gets_only_the_time_the_first_card_left() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeLibrary::default();
    let library = fake.clone();
    let waits = server::cards::Waits { in_all: Duration::from_millis(1500), ..Default::default() };
    let s = Server::start_prepared(dir.path(), move |c| c.card_waits = waits, move |app| app.whatsapp.set_library(Arc::new(library))).await;
    let link = connected(&s, &fake).await;
    let chat = s.chat().await;
    let (key, bot) = key_of(&s, &chat).await;
    let ali = "905551112233";
    set_reads(&s, &link, "chosen").await;
    set_rule(&s, &link, ali, Some("read")).await;
    s.app.hub.update_bot(&bot, &protocol::UpdateBot { approval: Some("ask".into()), ..Default::default() }).await.unwrap();
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    s.app.hub.start_turn(&row, &[]).await.unwrap();
    let mut feed = s.connect(None).await;
    let answer = async {
        let card = loop {
            if let protocol::ServerMsg::Card { card, .. } = feed.next().await
                && card.state == protocol::CardState::Pending
            {
                break *card;
            }
        };
        tokio::time::sleep(Duration::from_millis(1000)).await;
        let body = json!({ "values": [{ "id": "confirm", "values": ["edit"] }] }).to_string();
        assert_eq!(s.http("POST", &format!("/api/cards/{}/answer", card.id), Some(&body), &[]).await.0, 200);
    };
    let started = std::time::Instant::now();
    let (said, ()) = tokio::join!(tool(&s, &key, "whatsapp_send", json!({ "chat": ali, "text": "Fiyat" })), answer);
    // The whole call ends within its one wait, not a wait for each card.
    assert!(started.elapsed() < Duration::from_millis(2300), "{:?}", started.elapsed());
    assert!(said.unwrap().contains("draft"), "the form ran out, so the words wait");
    assert!(fake.sent().is_empty());
    s.shutdown().await;
}

async fn runs(s: &Server, routine: &str) -> Vec<protocol::RoutineRun> {
    let (_, body) = s.http("GET", &format!("/api/routines/{routine}/runs"), None, &[]).await;
    serde_json::from_str::<protocol::RoutineRuns>(&body).unwrap().runs
}

async fn settled(s: &Server, routine: &str) -> Vec<protocol::RoutineRun> {
    for _ in 0..1000 {
        let all = runs(s, routine).await;
        if all.iter().all(|r| r.status != protocol::RunStatus::Running) {
            return all;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("a run did not end");
}

async fn given_to(s: &Server, run: &str) -> String {
    sqlx::query_scalar("SELECT output FROM routine_step_runs WHERE run = ? AND position = 0").bind(run).fetch_one(&s.app.hub.read).await.unwrap()
}

#[tokio::test]
async fn a_quiet_chat_starts_one_run_and_the_routine_answers_it_a_few_times_an_hour() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeLibrary::default();
    let s = start(dir.path(), &fake).await;
    let link = connected(&s, &fake).await;
    set_reads(&s, &link, "all").await;
    let chat = s.chat().await;
    let (_, bot) = key_of(&s, &chat).await;
    let make = |settings: Value| {
        let body = json!({ "name": "Sipariş hattı", "prompt": "Gelen siparişe cevap ver.", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC", "settings": settings });
        let (s, bot) = (&s, bot.clone());
        async move { s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await }
    };
    // The link must be one of the person's.
    let (code, body) = make(json!({ "whatsapp": { "link": "yok" } })).await;
    assert!(code == 400 && body.contains("linked WhatsApp"), "{body}");
    let (code, body) = make(json!({ "whatsapp": { "link": link, "answer": true } })).await;
    assert_eq!(code, 200, "{body}");
    let routine: protocol::Routine = serde_json::from_str(&body).unwrap();

    let ali = "905551112233";
    let veli = "905554443322";
    let now = server::now_ms() + 1000;
    take(&s, &link, incoming(ali, "A1", "Ali", "Merhaba", now)).await;
    take(&s, &link, incoming(ali, "A2", "Ali", "5 adet fan motoru lazım", now + 10)).await;
    take(&s, &link, incoming(GROUP, "G1", "Ali", "Grupta yazı", now + 20)).await;
    // Still being written: nothing starts.
    server::routine_whatsapp::poll(&s.app, now + 30).await;
    assert!(runs(&s, &routine.id).await.is_empty());
    // Quiet: one run with both messages; a group the trigger does not name starts nothing.
    let later = now + QUIET + 100;
    server::routine_whatsapp::poll(&s.app, later).await;
    let all = settled(&s, &routine.id).await;
    assert_eq!(all.len(), 1);
    let first_run = all[0].id.clone();
    let said = given_to(&s, &all[0].id).await;
    assert!(said.contains("Merhaba") && said.contains("5 adet fan motoru lazım") && !said.contains("Grupta"), "{said}");
    assert!(said.contains("goes out by itself"), "{said}");
    // Looked at again, the same messages start nothing.
    server::routine_whatsapp::poll(&s.app, later + 1000).await;
    assert_eq!(settled(&s, &routine.id).await.len(), 1);

    // The routine's bot answers the chat that started the run by itself, a few times an hour; then it waits.
    let (key, _) = {
        let row = s.app.hub.chat(&routine.chat).await.unwrap().unwrap();
        (s.app.mcp_keys.issue(server::mcp::Caller { chat: routine.chat.clone(), bot: row.bot.id.clone(), person: row.owner.clone() }), ())
    };
    let cap = usize::try_from(server::whatsapp::drafts::ANSWERS_PER_CHAT).unwrap();
    for n in 0..cap {
        let said = tool(&s, &key, "whatsapp_send", json!({ "chat": ali, "text": format!("Cevap {n}") })).await.unwrap();
        assert!(said.starts_with("Sent"), "{said}");
    }
    assert_eq!(fake.sent().len(), cap);
    let said = tool(&s, &key, "whatsapp_send", json!({ "chat": ali, "text": "Bir tane daha" })).await.unwrap();
    assert!(said.contains("draft"), "{said}");
    // Another chat, which did not start a run, and a group, wait for the person.
    let said = tool(&s, &key, "whatsapp_send", json!({ "chat": veli, "text": "Merhaba Veli" })).await.unwrap();
    assert!(said.contains("draft"), "{said}");
    let said = tool(&s, &key, "whatsapp_send", json!({ "chat": GROUP, "text": "Gruba" })).await.unwrap();
    assert!(said.contains("draft"), "{said}");
    assert_eq!(fake.sent().len(), cap);
    assert_eq!(drafts(&s).await.drafts.len(), 3);
    // The routine's own answers start no run.
    server::routine_whatsapp::poll(&s.app, server::now_ms() + QUIET + 100).await;
    assert_eq!(settled(&s, &routine.id).await.len(), 1);

    // What came while the routine was off is never answered once it is back on; what comes after is.
    let enable = |on: bool| {
        let (s, path) = (&s, format!("/api/routines/{}", routine.id));
        async move { assert_eq!(s.http("PATCH", &path, Some(&json!({ "enabled": on }).to_string()), &[]).await.0, 200) }
    };
    enable(false).await;
    let off_at = server::now_ms();
    take(&s, &link, incoming(veli, "V1", "Veli", "Kapalıyken yazdım", off_at)).await;
    tokio::time::sleep(Duration::from_millis(5)).await;
    enable(true).await;
    server::routine_whatsapp::poll(&s.app, off_at + QUIET + 100).await;
    assert_eq!(settled(&s, &routine.id).await.len(), 1);
    let on_at = server::now_ms() + 10;
    take(&s, &link, incoming(veli, "V2", "Veli", "Açıkken yazdım", on_at)).await;
    server::routine_whatsapp::poll(&s.app, on_at + QUIET + 100).await;
    let all = settled(&s, &routine.id).await;
    assert_eq!(all.len(), 2);
    let said = given_to(&s, &all.iter().find(|r| r.id != first_run).unwrap().id).await;
    assert!(said.contains("Açıkken yazdım") && !said.contains("Kapalıyken"), "{said}");
    s.shutdown().await;
}

#[tokio::test]
async fn the_account_linked_before_stays_linked() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeLibrary::default();
    // A server as it was: its database before more than one account could be linked, with an account linked.
    let s = Server::start(dir.path()).await;
    let person: String = sqlx::query_scalar("SELECT id FROM people LIMIT 1").fetch_one(&s.app.hub.read).await.unwrap();
    s.shutdown().await;
    let db = sqlx::sqlite::SqlitePoolOptions::new()
        .connect_with(sqlx::sqlite::SqliteConnectOptions::new().filename(dir.path().join("openrustbot.sqlite")))
        .await
        .unwrap();
    for step in [
        "DROP TABLE whatsapp_drafts",
        "DROP TABLE whatsapp_messages",
        "DROP TABLE whatsapp_chats",
        "DROP TABLE whatsapp_links",
        "CREATE TABLE whatsapp_links (person TEXT PRIMARY KEY REFERENCES people(id) ON DELETE CASCADE, device TEXT, number TEXT, name TEXT, error TEXT, created_at INTEGER NOT NULL)",
        "DELETE FROM _sqlx_migrations WHERE version = 61",
    ] {
        sqlx::query(step).execute(&db).await.unwrap();
    }
    sqlx::query("INSERT INTO whatsapp_links (person, device, number, name, created_at) VALUES (?, 'working', '905321234567', 'Ada', 1)").bind(&person).execute(&db).await.unwrap();
    db.close().await;
    let folder = dir.path().join("whatsapp").join(&person);
    std::fs::create_dir_all(&folder).unwrap();
    let store = folder.join("working.sqlite");
    std::fs::write(&store, b"keys").unwrap();

    let s = start(dir.path(), &fake).await;
    started(&fake, 1).await;
    assert_eq!(fake.started()[0], (store.clone(), None));
    fake.tell(Event::Connected);
    let back = status_when(&s, |st| st.state == WhatsAppState::Connected).await;
    assert!(store.exists());
    assert!(!back.id.is_empty());
    assert_eq!((back.number.as_deref(), back.name.as_deref()), (Some("905321234567"), Some("Ada")));
    // Nothing is read until the person chooses.
    assert_eq!(back.reads, protocol::WhatsAppReads::None);
    assert_eq!(links(&s).await.len(), 1);
    s.shutdown().await;
}

/// Waits until the routine has `n` runs, all ended.
async fn runs_when(s: &Server, routine: &str, n: usize) -> Vec<protocol::RoutineRun> {
    for _ in 0..500 {
        let all = settled(s, routine).await;
        if all.len() >= n {
            return all;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the routine has {} runs, not {n}", runs(s, routine).await.len());
}

#[tokio::test]
async fn with_no_wait_each_message_starts_a_run_as_it_comes() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeLibrary::default();
    let s = start(dir.path(), &fake).await;
    let link = connected(&s, &fake).await;
    set_reads(&s, &link, "all").await;
    let chat = s.chat().await;
    let (_, bot) = key_of(&s, &chat).await;
    let body = json!({ "name": "Teklif", "prompt": "Gelen teklif isteğine fiyat hazırla.", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC",
        "settings": { "whatsapp": { "link": link, "wait": 0 } } });
    let (code, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
    assert_eq!(code, 200, "{body}");
    let routine: protocol::Routine = serde_json::from_str(&body).unwrap();
    assert_eq!(routine.settings.whatsapp.as_ref().unwrap().wait, 0);

    // What the device gets starts a run by itself, with no look from the scheduler.
    let ali = "905551112233";
    fake.message(incoming(ali, "A1", "Ali", "20 adet evaporatör fiyatı?", server::now_ms() + 1000));
    let all = runs_when(&s, &routine.id, 1).await;
    assert!(given_to(&s, &all[0].id).await.contains("20 adet evaporatör fiyatı?"));
    fake.message(incoming(ali, "A2", "Ali", "Bir de 5 adet fan", server::now_ms() + 2000));
    let all = runs_when(&s, &routine.id, 2).await;
    let first = all.iter().map(|r| r.id.clone()).collect::<Vec<_>>();
    let mut said = String::new();
    for id in &first {
        said.push_str(&given_to(&s, id).await);
    }
    assert!(said.contains("Bir de 5 adet fan"), "{said}");

    // A wait too long is cut to the longest there is.
    let body = json!({ "name": "Uzun", "prompt": "x", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC",
        "settings": { "whatsapp": { "link": link, "wait": 99999 } } });
    let (_, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
    let long: protocol::Routine = serde_json::from_str(&body).unwrap();
    assert_eq!(long.settings.whatsapp.unwrap().wait, protocol::WHATSAPP_WAIT_MAX);
    s.shutdown().await;
}

#[tokio::test]
async fn messages_of_one_second_or_that_came_late_each_start_a_run() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeLibrary::default();
    let s = start(dir.path(), &fake).await;
    let link = connected(&s, &fake).await;
    set_reads(&s, &link, "all").await;
    let chat = s.chat().await;
    let (_, bot) = key_of(&s, &chat).await;
    let ali = "905551112233";
    // The number written as a run shows it, with its `+`.
    let body = json!({ "name": "Sipariş", "prompt": "Siparişi yaz.", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC",
        "settings": { "whatsapp": { "link": link, "wait": 0, "filter": format!("from=+{ali}") } } });
    let (code, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
    assert_eq!(code, 200, "{body}");
    let routine: protocol::Routine = serde_json::from_str(&body).unwrap();
    let look = || server::routine_whatsapp::poll(&s.app, server::now_ms());

    // WhatsApp gives a message's time to the second: two of one second come one after the other.
    let second = (server::now_ms() / 1000 + 1) * 1000;
    take(&s, &link, incoming(ali, "A1", "Ali", "10 adet fan", second)).await;
    look().await;
    runs_when(&s, &routine.id, 1).await;
    take(&s, &link, incoming(ali, "A2", "Ali", "Bir de 2 adet motor", second)).await;
    look().await;
    let all = runs_when(&s, &routine.id, 2).await;
    let said = given_to(&s, &all.iter().max_by_key(|r| r.started_at).unwrap().id).await;
    assert!(said.contains("Bir de 2 adet motor") && !said.contains("10 adet fan"), "{said}");
    // One written before them that came only now still starts a run.
    take(&s, &link, incoming(ali, "A0", "Ali", "Dünkü siparişi unutmayın", second - 60_000)).await;
    look().await;
    let all = runs_when(&s, &routine.id, 3).await;
    let said = given_to(&s, &all.iter().max_by_key(|r| r.started_at).unwrap().id).await;
    assert!(said.contains("Dünkü siparişi unutmayın"), "{said}");
    s.shutdown().await;
}

#[tokio::test]
async fn the_answer_to_a_message_sent_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeLibrary::default();
    let s = start(dir.path(), &fake).await;
    let link = connected(&s, &fake).await;
    let chat = s.chat().await;
    let (key, _) = key_of(&s, &chat).await;
    let veli = "905554443322";
    let aside = "905556667788";
    set_rule(&s, &link, aside, Some("skip")).await;
    assert_eq!(status(&s).await.reads, protocol::WhatsAppReads::None);

    // The person sends a bot's message: that chat is read from then on, and only it.
    for to in [veli, aside] {
        tool(&s, &key, "whatsapp_send", json!({ "chat": to, "text": format!("Merhaba {to}") })).await.unwrap();
    }
    for d in drafts(&s).await.drafts {
        let (code, body) = s.http("POST", &format!("/api/whatsapp/drafts/{}/send", d.id), None, &[]).await;
        assert_eq!(code, 200, "{body}");
    }
    assert_eq!(fake.sent().len(), 2);
    assert_eq!(status(&s).await.reads, protocol::WhatsAppReads::Chosen);
    assert_eq!(kept(&s, &link, veli).await.len(), 1, "what was sent is kept");
    take(&s, &link, incoming(veli, "V1", "Veli", "Görüştüm, fiyat bekliyorlar", server::now_ms())).await;
    assert_eq!(kept(&s, &link, veli).await.len(), 2, "the answer is kept");
    let read = tool(&s, &key, "whatsapp_read", json!({ "chat": veli })).await.unwrap();
    assert!(read.contains("fiyat bekliyorlar"), "{read}");

    // A chat set aside stays aside, and another one is still not read.
    take(&s, &link, incoming(aside, "X1", "Ayrı", "Cevap", server::now_ms())).await;
    assert!(kept(&s, &link, aside).await.is_empty());
    take(&s, &link, incoming("905550001122", "O1", "Başka", "Merhaba", server::now_ms())).await;
    assert!(kept(&s, &link, "905550001122").await.is_empty());
    s.shutdown().await;
}

#[tokio::test]
async fn a_group_the_list_leaves_unnamed_is_asked_its_name_a_few_at_a_time() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeLibrary::default();
    let s = start(dir.path(), &fake).await;
    let link = connected(&s, &fake).await;
    for _ in 0..200 {
        if chats(&s, &link).await.chats.iter().any(|c| c.chat == GROUP) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let (blank, named, refuses, after) = ("120363000000000002@g.us", "120363000000000003@g.us", "120363000000000004@g.us", "120363000000000005@g.us");
    // A name kept empty before is no name.
    let db = sqlx::sqlite::SqlitePoolOptions::new()
        .connect_with(sqlx::sqlite::SqliteConnectOptions::new().filename(dir.path().join("openrustbot.sqlite")).busy_timeout(Duration::from_secs(5)))
        .await
        .unwrap();
    sqlx::query("INSERT INTO whatsapp_chats (link, chat, group_chat, name) VALUES (?, ?, 1, '')").bind(&link).bind(blank).execute(&db).await.unwrap();
    db.close().await;
    {
        let mut f = fake.0.lock().unwrap();
        f.groups = vec![(GROUP.into(), Some("Tahsilat".into())), (blank.into(), Some("  ".into())), (named.into(), None), (refuses.into(), None), (after.into(), None)];
        f.subjects.insert(blank.into(), " Satış ".into());
        f.subjects.insert(named.into(), "Depo".into());
    }
    let session = FakeSession(fake.0.clone());
    server::whatsapp::chats::learn_groups(&s.app, &link, &session).await;
    let name = |list: &WhatsAppChats, chat: &str| list.chats.iter().find(|c| c.chat == chat).unwrap().name.clone();
    let list = chats(&s, &link).await;
    assert_eq!(name(&list, blank).as_deref(), Some("Satış"));
    assert_eq!(name(&list, named).as_deref(), Some("Depo"));
    assert_eq!(name(&list, refuses), None);
    assert_eq!(name(&list, after), None);
    // The first refusal ends the asking.
    assert_eq!(fake.0.lock().unwrap().asked, vec![blank.to_owned(), named.to_owned(), refuses.to_owned()]);

    // Next time only the groups still without a name are asked.
    fake.0.lock().unwrap().asked.clear();
    server::whatsapp::chats::learn_groups(&s.app, &link, &session).await;
    assert_eq!(fake.0.lock().unwrap().asked, vec![refuses.to_owned()]);

    // A search finds what was written, `_` and `%` too.
    let found: WhatsAppChats = serde_json::from_str(&s.http("GET", &format!("/api/whatsapp/links/{link}/chats?q=Sat%25"), None, &[]).await.1).unwrap();
    assert!(found.chats.is_empty(), "{:?}", found.chats);
    s.shutdown().await;
}

/// The person's own words in their chat with themselves.
fn to_myself(id: &str, text: &str) -> Incoming {
    Incoming { from_me: true, ..incoming("905321234567", id, "Ada", text, server::now_ms()) }
}

async fn sent_when(fake: &FakeLibrary, ready: impl Fn(&[(String, String)]) -> bool) -> Vec<(String, String)> {
    for _ in 0..200 {
        let sent = fake.sent();
        if ready(&sent) {
            return sent;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("never sent: {:?}", fake.sent());
}

/// Messages to a bot written while the server could not hear them (the computer asleep) come in late, all at once:
/// they are answered, and counted as written, not as a flood. One written before the talk's last answer is not.
#[tokio::test]
async fn messages_written_while_the_server_slept_are_answered_when_they_come() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeLibrary::default();
    let s = start(dir.path(), &fake).await;
    connected(&s, &fake).await;
    let (_, body) = s.http("GET", "/api/state", None, &[]).await;
    let state: protocol::ServerState = serde_json::from_str(&body).unwrap();
    fake.message(to_myself("P1", &format!("/bot {}", state.bots[0].name)));
    sent_when(&fake, |s| s.len() == 1).await;
    // The bot was picked three hours ago and has not answered since.
    let now = server::now_ms();
    let hour = 3_600_000;
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(s.app.config.data_dir.join(server::db_seal::DB));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    sqlx::query("UPDATE whatsapp_talk SET delivered_at = ?").bind(now - 3 * hour).execute(&mut conn).await.unwrap();

    let late = |id: &str, text: &str, at: i64| Incoming { from_me: true, ..incoming("905321234567", id, "Ada", text, at) };
    // This server began hearing just now: what came from before it may be a copy of what an earlier run sent, which
    // it does not know by id, so it is left.
    fake.message(late("EARLIER", "from an earlier run", now - 2 * hour));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(fake.sent().len(), 1, "{:?}", fake.sent());
    // The server has been hearing since before the computer slept.
    s.app.whatsapp.hearing_since.store(now - 5 * hour, std::sync::atomic::Ordering::Relaxed);
    fake.message(late("BEFORE", "written before the pick", now - 4 * hour));
    // Nine messages a minute apart, two hours ago: more than a minute's worth when counted as they arrive.
    for i in 0..9 {
        fake.message(late(&format!("L{i}"), &format!("late {i}"), now - 2 * hour + i * 60_000));
    }
    let sent = sent_when(&fake, |s| s.iter().any(|(_, t)| t.contains("late 8"))).await;
    assert!(!sent.iter().any(|(_, t)| t.contains("faster than a person writes")), "{sent:?}");
    assert!(!sent.iter().any(|(_, t)| t.contains("written before the pick") || t.contains("from an earlier run")), "{sent:?}");
    s.shutdown().await;
}

/// A bot's answer WhatsApp would not take goes once the link is connected again, instead of being lost.
#[tokio::test]
async fn an_answer_whatsapp_refused_goes_when_the_link_comes_back() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeLibrary::default();
    let s = start(dir.path(), &fake).await;
    connected(&s, &fake).await;
    let (_, body) = s.http("GET", "/api/state", None, &[]).await;
    let state: protocol::ServerState = serde_json::from_str(&body).unwrap();
    fake.message(to_myself("P1", &format!("/bot {}", state.bots[0].name)));
    sent_when(&fake, |s| s.len() == 1).await;

    fake.0.lock().unwrap().refuse = true;
    fake.message(to_myself("Q1", "while it slips"));
    // The turn runs and its answer is refused.
    let chat: String = sqlx::query_scalar("SELECT chat FROM whatsapp_talk").fetch_one(&s.app.hub.read).await.unwrap();
    for _ in 0..200 {
        let answered: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM messages WHERE chat = ? AND author_kind = 'bot'").bind(&chat).fetch_one(&s.app.hub.read).await.unwrap();
        if answered > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(fake.sent().len(), 1, "{:?}", fake.sent());

    // The next answer that goes takes the refused one with it, ahead of it.
    fake.0.lock().unwrap().refuse = false;
    fake.message(to_myself("Q2", "and now"));
    let sent = sent_when(&fake, |s| s.iter().any(|(_, t)| t.contains("You wrote: and now"))).await;
    let order: Vec<&str> = sent.iter().map(|(_, t)| t.as_str()).filter(|t| t.contains("You wrote:")).collect();
    assert!(order.len() == 2 && order[0].contains("while it slips") && order[1].contains("and now"), "{sent:?}");

    // One refused while nothing else is said goes when the link is back.
    fake.0.lock().unwrap().refuse = true;
    fake.message(to_myself("Q3", "while it is down"));
    for _ in 0..200 {
        let answered: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM messages WHERE chat = ? AND author_kind = 'bot'").bind(&chat).fetch_one(&s.app.hub.read).await.unwrap();
        if answered > 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    fake.0.lock().unwrap().refuse = false;
    fake.tell(Event::Disconnected);
    fake.tell(Event::Connected);
    let sent = sent_when(&fake, |s| s.iter().any(|(_, t)| t.contains("You wrote: while it is down"))).await;
    // Sent once, and not again on the next reconnect.
    fake.tell(Event::Disconnected);
    fake.tell(Event::Connected);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(fake.sent().len(), sent.len(), "{:?}", fake.sent());
    s.shutdown().await;
}

#[tokio::test]
async fn the_person_talks_to_a_bot_in_their_chat_with_themselves() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeLibrary::default();
    let s = start(dir.path(), &fake).await;
    connected(&s, &fake).await;
    let (_, body) = s.http("GET", "/api/state", None, &[]).await;
    let state: protocol::ServerState = serde_json::from_str(&body).unwrap();
    let name = state.bots[0].name.clone();

    // Before a bot is picked the chat is the person's notes: nothing answers them.
    fake.message(to_myself("M0", "buy milk"));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(fake.sent().is_empty(), "{:?}", fake.sent());
    // `/bot` alone names the bots.
    fake.message(to_myself("M1", "/bot"));
    let sent = sent_when(&fake, |s| s.len() == 1).await;
    assert_eq!(sent[0].0, "905321234567");
    assert!(sent[0].1.contains(&name), "{sent:?}");

    fake.message(to_myself("M2", &format!("/bot {}", name.to_uppercase())));
    let sent = sent_when(&fake, |s| s.len() == 2).await;
    // What the server sent comes back as the person's own message, by its id or, before that is known, its words.
    fake.message(to_myself("SENT2", "an echo"));
    fake.message(to_myself("OTHER-ID", &sent[1].1));
    // A message from long ago, sent again after a reconnect, starts nothing.
    fake.message(Incoming { from_me: true, ..incoming("905321234567", "OLD", "Ada", "an old one", server::now_ms() - 3_600_000) });
    fake.message(to_myself("M3", "how are you"));
    let sent = sent_when(&fake, |s| s.iter().any(|(_, t)| t.contains("how are you"))).await;
    let answer = sent.last().unwrap();
    assert_eq!(answer.0, "905321234567");
    assert!(answer.1.contains("You wrote: how are you"), "{sent:?}");
    // An answer to one of the chat's messages brings its words to the bot, not into the person's own message.
    fake.message(Incoming { quoted: Some("SENT3".into()), quoted_words: Some("Mavi mi\nkırmızı mı?".into()), ..to_myself("M4", "the second") });
    let sent = sent_when(&fake, |s| s.iter().any(|(_, t)| t.contains("the second"))).await;
    assert!(sent.last().unwrap().1.contains("Mavi mi kırmızı mı?]"), "{sent:?}");
    let saved: String = sqlx::query_scalar("SELECT parts FROM messages WHERE client_nonce LIKE '%:M4'").fetch_one(&s.app.hub.read).await.unwrap();
    assert!(saved.contains("the second") && !saved.contains("Mavi"), "{saved}");
    // The same message again is not taken twice.
    fake.message(to_myself("M3", "how are you"));
    tokio::time::sleep(Duration::from_millis(400)).await;
    let all = fake.sent();
    for gone in ["an echo", "an old one", "What you write here now goes"] {
        assert!(!all.iter().any(|(_, t)| t.contains(&format!("You wrote: {gone}"))), "{gone} was taken: {all:?}");
    }
    assert_eq!(all.iter().filter(|(_, t)| t.contains("You wrote: how are you")).count(), 1, "{all:?}");

    // Someone else's chat, and the person's words in it, reach no bot.
    let before = fake.sent().len();
    fake.message(Incoming { from_me: true, ..incoming("905559998877", "O1", "Ada", "/bot x", server::now_ms()) });
    fake.message(incoming("905559998877", "O2", "Ali", "/bot x", server::now_ms()));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(fake.sent().len(), before);

    // `/bot off` makes the chat notes again.
    fake.message(to_myself("M4", "/bot off"));
    sent_when(&fake, |s| s.len() == before + 1).await;
    fake.message(to_myself("M5", "a note"));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(fake.sent().len(), before + 1, "{:?}", fake.sent());
    s.shutdown().await;
}

#[tokio::test]
async fn in_a_group_only_words_that_mention_the_person_wait_for_their_answer() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeLibrary::default();
    let s = start(dir.path(), &fake).await;
    let link = connected(&s, &fake).await;
    let chat = s.chat().await;
    let (key, _) = key_of(&s, &chat).await;
    set_reads(&s, &link, "chosen").await;
    set_rule(&s, &link, GROUP, Some("read")).await;
    take(&s, &link, incoming(GROUP, "G1", "Ali", "Yarın hava güzel", 1_800_000_000_000)).await;
    let listed = tool(&s, &key, "whatsapp_chats", json!({})).await.unwrap();
    assert!(listed.contains(GROUP) && !listed.contains("mentioned"), "{listed}");

    take(&s, &link, Incoming { mentions_me: true, ..incoming(GROUP, "G2", "Ali", "@905321234567 teklif hazır mı?", 1_800_000_060_000) }).await;
    take(&s, &link, incoming(GROUP, "G3", "Veli", "Ben de geliyorum", 1_800_000_120_000)).await;
    let listed = tool(&s, &key, "whatsapp_chats", json!({})).await.unwrap();
    assert!(listed.contains("the person was mentioned, no written answer since 2027-01-15 08:01 UTC"), "{listed}");
    let read = tool(&s, &key, "whatsapp_read", json!({ "chat": GROUP })).await.unwrap();
    assert!(read.contains("Ali (+905551112233) (mentions the person): @905321234567 teklif hazır mı?"), "{read}");
    assert_eq!(read.matches("mentions the person").count(), 1, "{read}");

    take(&s, &link, Incoming { from_me: true, ..incoming(GROUP, "G4", "Ada", "Akşama gönderiyorum", 1_800_000_180_000) }).await;
    let listed = tool(&s, &key, "whatsapp_chats", json!({})).await.unwrap();
    assert!(!listed.contains("mentioned"), "{listed}");
    s.shutdown().await;
}

#[tokio::test]
async fn whom_a_message_names_reads_as_a_name_and_not_as_digits() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeLibrary::default();
    let s = start(dir.path(), &fake).await;
    let link = connected(&s, &fake).await;
    let chat = s.chat().await;
    let (key, _) = key_of(&s, &chat).await;
    set_reads(&s, &link, "chosen").await;
    set_rule(&s, &link, GROUP, Some("read")).await;
    let mention = |written: &str, number: Option<&str>, me: bool| server::whatsapp::mentions::Mention { written: written.into(), number: number.map(str::to_owned), me };
    // Ali has written here, so his name is known; the group names him by his hidden id.
    take(&s, &link, incoming(GROUP, "G1", "Ali", "Merhaba", 1_800_000_000_000)).await;
    let mentions = vec![mention("111222333", Some("905551112233"), false), mention("444", Some("905559998877"), false), mention("555", None, false), mention("905321234567", Some("905321234567"), true)];
    take(&s, &link, Incoming { mentions, ..incoming(GROUP, "G2", "Veli", "@111222333 @444 @555 @905321234567 toplantı kaçta?", 1_800_000_060_000) }).await;
    let read = tool(&s, &key, "whatsapp_read", json!({ "chat": GROUP })).await.unwrap();
    assert!(read.contains("@Ali (+905551112233) @+905559998877 @555 @me toplantı kaçta?"), "{read}");
    s.shutdown().await;
}
