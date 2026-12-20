//! Files a page gives to download in the browser the server runs. A file that only comes after a sign-in or a press
//! (an export button, a statement, an invoice) cannot be had by its address alone, so the browser keeps it, and the
//! server puts it in the chat as a file of the bot's and in the bot's folder, where the bot reads it.
//!
//! The browser writes each download under its own id into a folder of the bot's, never under the name the site
//! gives, so a site cannot choose where a file lands or overwrite another. A download larger than a chat file may be
//! is stopped as soon as its size shows, and only a few run at once, so a page cannot fill the server's disk. The
//! browser's events are read only while a step runs, so a download that has not told its size by the end of the step
//! it began in is stopped then: nothing would stop it growing while the bot does something else.
//!
//! On the bot's computer Chrome keeps downloads in the computer's Downloads folder instead, as it does for a person.

use crate::App;
use crate::mcp::Caller;
use anyhow::Context;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How long a step waits for a download it began to end before the page is given back; one still going is put in
/// the chat after a later step.
const WAIT: Duration = Duration::from_secs(20);
/// Downloads going at once at most.
const AT_ONCE: usize = 5;

/// The downloads of one browser.
pub(crate) struct Downloads {
    dir: PathBuf,
    /// Begun and not ended, by the browser's id for each.
    going: HashMap<String, Going>,
    /// Begun since the last step ended: the step waits for these, not for one a step before it left going.
    fresh: Vec<String>,
    /// Those to stop, by id: too large, or one too many.
    stop: Vec<String>,
    /// Those stopped here, so their end is not told as the page's.
    stopped: Vec<String>,
    /// Ended in a file: where the browser wrote it, and its name.
    done: Vec<(PathBuf, String)>,
    /// What is told of downloads that ended in no file.
    said: Vec<String>,
}

impl Downloads {
    /// Downloads into `dir`, which is emptied: what a browser before left there half done is of no use.
    pub(crate) async fn new(dir: PathBuf) -> anyhow::Result<Downloads> {
        let _ = tokio::fs::remove_dir_all(&dir).await;
        tokio::fs::create_dir_all(&dir).await?;
        Ok(Downloads { dir, going: HashMap::new(), fresh: vec![], stop: vec![], stopped: vec![], done: vec![], said: vec![] })
    }

    /// What the browser is told so it keeps downloads here and tells of them.
    pub(crate) fn behavior(&self) -> Value {
        json!({ "behavior": "allowAndName", "downloadPath": self.dir, "eventsEnabled": true })
    }

    /// Takes in one of the browser's events; others are left.
    pub(crate) fn note(&mut self, event: &Value) {
        let p = |k: &str| event.pointer(&format!("/params/{k}"));
        let Some(id) = p("guid").and_then(Value::as_str).filter(|g| own_id(g)).map(str::to_owned) else { return };
        match event["method"].as_str() {
            Some("Browser.downloadWillBegin") => {
                let name = clean(p("suggestedFilename").and_then(Value::as_str).unwrap_or_default());
                if self.going.len() >= AT_ONCE {
                    self.said.push(format!("The page began downloading {name:?} while {AT_ONCE} downloads were going, so it was stopped."));
                    self.stop.push(id.clone());
                }
                self.fresh.push(id.clone());
                self.going.insert(id, Going { name, sized: false });
            }
            Some("Browser.downloadProgress") => {
                let name = self.going.get(&id).map_or_else(|| "a file".to_owned(), |g| g.name.clone());
                match p("state").and_then(Value::as_str) {
                    Some("inProgress") => {
                        let total = p("totalBytes").and_then(Value::as_f64).unwrap_or(0.0);
                        if total > 0.0
                            && let Some(g) = self.going.get_mut(&id)
                        {
                            g.sized = true;
                        }
                        let size = [p("totalBytes"), p("receivedBytes")].iter().filter_map(|v| v.and_then(Value::as_f64)).fold(0.0, f64::max);
                        if size > crate::files::MAX_BYTES as f64 && !self.stop.contains(&id) && !self.stopped.contains(&id) {
                            self.said.push(format!("The file {name:?} is larger than {} MB, so its download was stopped.", crate::files::MAX_BYTES >> 20));
                            self.stop.push(id);
                        }
                    }
                    Some("completed") => {
                        self.going.remove(&id);
                        // The browser says where it wrote the file; only a file in this folder, under its own id, is taken.
                        let path = self.dir.join(&id);
                        if !self.stopped.contains(&id) {
                            self.done.push((path, name));
                        }
                    }
                    Some("canceled") => {
                        self.going.remove(&id);
                        if !self.stopped.contains(&id) && !self.stop.contains(&id) {
                            self.said.push(format!("The download of {name:?} was cancelled."));
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

/// A download going: the name the page gave, and whether the browser has told its whole size, which bounds it.
struct Going {
    name: String,
    sized: bool,
}

/// Whether `id` is an id the browser gives a download, so a file of that name stays in the folder.
fn own_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

/// The name the page gave, as a file's name: its last part, without control characters, not too long.
fn clean(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let kept: String = last.chars().filter(|c| !c.is_control()).collect::<String>().trim().chars().take(120).collect();
    if kept.is_empty() || kept == "." || kept == ".." { "download".to_owned() } else { kept }
}

/// Stops what is to be stopped, and waits a while for the downloads this step began to end, reading the browser's
/// events as it answers. One still going whose size the browser has not told is stopped then; one whose size is told
/// goes on, and is put in the chat after a later step.
pub(crate) async fn settle(s: &mut crate::browser::Session) {
    let end = Instant::now() + WAIT;
    loop {
        stop_marked(s).await;
        let waiting = s.downloads.as_ref().is_some_and(|d| d.fresh.iter().any(|id| d.going.contains_key(id)));
        if !waiting || Instant::now() >= end || s.call("Browser.getVersion", json!({})).await.is_err() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    if let Some(d) = s.downloads.as_mut() {
        d.unsized_stopped();
        d.fresh.clear();
    }
    stop_marked(s).await;
}

/// Cancels the downloads marked to stop and takes away what they wrote.
async fn stop_marked(s: &mut crate::browser::Session) {
    let stop: Vec<String> = s.downloads.as_mut().map(|d| std::mem::take(&mut d.stop)).unwrap_or_default();
    for id in stop {
        let _ = s.call("Browser.cancelDownload", json!({ "guid": id })).await;
        if let Some(d) = s.downloads.as_mut() {
            d.going.remove(&id);
            d.stopped.push(id.clone());
            let _ = tokio::fs::remove_file(d.dir.join(&id)).await;
        }
    }
}

impl Downloads {
    /// Marks to stop each download still going whose size the browser has not told, and says so.
    fn unsized_stopped(&mut self) {
        let unbounded: Vec<(String, String)> = self.going.iter().filter(|(id, g)| !g.sized && !self.stop.contains(id)).map(|(id, g)| (id.clone(), g.name.clone())).collect();
        for (id, name) in unbounded {
            self.said.push(format!(
                "The page's download of {name:?} did not tell its size and had not ended after {} seconds, so it was stopped; get the file by its address with web_fetch if you can.",
                WAIT.as_secs()
            ));
            self.stop.push(id);
        }
    }
}

/// The downloads that ended since last asked, and what is told of the others.
pub(crate) fn take(d: &mut Downloads) -> (Vec<(PathBuf, String)>, Vec<String>) {
    (std::mem::take(&mut d.done), std::mem::take(&mut d.said))
}

/// Puts the files the bot's browser downloaded in the chat and in the bot's folder, and says so; empty when there
/// were none.
pub(crate) async fn keep(app: &App, caller: &Caller) -> String {
    let (done, mut said) = app.browsers.downloads(&caller.bot).await;
    for (path, name) in done {
        match hand_over(app, caller, &path, &name).await {
            Ok(line) => said.push(line),
            Err(e) => said.push(format!("The page downloaded {name:?}, but it could not be kept: {e:#}")),
        }
        let _ = tokio::fs::remove_file(&path).await;
    }
    said.join("\n")
}

async fn hand_over(app: &App, caller: &Caller, path: &Path, name: &str) -> anyhow::Result<String> {
    let bytes = tokio::fs::read(path).await.context("the browser left no file")?;
    let info = match crate::files::save(app, &caller.person, name, None, axum::body::Body::from(bytes)).await {
        Ok(i) => i,
        Err(crate::files::Refused::TooLarge) => anyhow::bail!("it is larger than {} MB", crate::files::MAX_BYTES >> 20),
        Err(crate::files::Refused::BadName) => anyhow::bail!("its name cannot be used"),
        Err(crate::files::Refused::Empty) => anyhow::bail!("it is empty"),
        Err(crate::files::Refused::DayFull) => anyhow::bail!("the person's files reached the {} GB kept in one day", crate::files::DAY_BYTES >> 30),
        Err(crate::files::Refused::Other(e)) => return Err(e),
    };
    let (_, bot) = app.hub.bot(&caller.bot).await?.context("this bot is gone")?;
    app.hub.add_bot_file(&caller.chat, &bot, &info).await?;
    let mut line = format!("The page downloaded {name:?}; it is shown in the chat as the file {} ({} bytes).", info.name, info.size);
    if let (Some(chat), Some((_, stored))) = (app.hub.chat(&caller.chat).await?, crate::files::get(app, &caller.person, &info.id).await?) {
        line.push_str(&crate::files::hand_to_agent(app, &chat, &caller.person, &[(info, stored)]).await?);
    }
    Ok(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(method: &str, params: Value) -> Value {
        json!({ "method": method, "params": params })
    }

    #[tokio::test]
    async fn a_download_ends_in_its_own_file_and_one_too_large_is_stopped() {
        let dir = std::env::temp_dir().join(format!("downloads-test-{}", std::process::id()));
        let mut d = Downloads::new(dir.clone()).await.unwrap();
        d.note(&ev("Browser.downloadWillBegin", json!({ "guid": "ab-1", "suggestedFilename": "../../etc/report.csv" })));
        d.note(&ev("Browser.downloadProgress", json!({ "guid": "ab-1", "state": "completed", "filePath": "/etc/passwd" })));
        assert_eq!(d.done, vec![(dir.join("ab-1"), "report.csv".to_owned())], "the file under its id, named by its last part");

        d.note(&ev("Browser.downloadWillBegin", json!({ "guid": "ab-2", "suggestedFilename": "big.zip" })));
        d.note(&ev("Browser.downloadProgress", json!({ "guid": "ab-2", "state": "inProgress", "totalBytes": 30.0 * 1024.0 * 1024.0 })));
        assert_eq!(d.stop, vec!["ab-2".to_owned()]);
        assert!(d.said[0].contains("big.zip"));

        // An id the browser would not give names no file.
        d.note(&ev("Browser.downloadWillBegin", json!({ "guid": "../x", "suggestedFilename": "x" })));
        assert!(!d.going.contains_key("../x"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn a_download_that_never_told_its_size_is_stopped_when_its_step_ends() {
        let dir = std::env::temp_dir().join(format!("downloads-unsized-{}", std::process::id()));
        let mut d = Downloads::new(dir.clone()).await.unwrap();
        d.note(&ev("Browser.downloadWillBegin", json!({ "guid": "cd-1", "suggestedFilename": "stream.bin" })));
        d.note(&ev("Browser.downloadProgress", json!({ "guid": "cd-1", "state": "inProgress", "totalBytes": 0.0, "receivedBytes": 1024.0 })));
        d.note(&ev("Browser.downloadWillBegin", json!({ "guid": "cd-2", "suggestedFilename": "report.pdf" })));
        d.note(&ev("Browser.downloadProgress", json!({ "guid": "cd-2", "state": "inProgress", "totalBytes": 4096.0, "receivedBytes": 1024.0 })));
        // Both are this step's to wait for.
        assert_eq!(d.fresh, vec!["cd-1".to_owned(), "cd-2".to_owned()]);
        // The one without a size is stopped; the one whose size bounds it goes on.
        d.unsized_stopped();
        assert_eq!(d.stop, vec!["cd-1".to_owned()]);
        assert!(d.said.iter().any(|s| s.contains("stream.bin") && s.contains("did not tell its size")), "{:?}", d.said);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_name_keeps_only_its_last_part() {
        assert_eq!(clean("a/b\\c.pdf"), "c.pdf");
        assert_eq!(clean(".."), "download");
        assert_eq!(clean(""), "download");
    }
}
