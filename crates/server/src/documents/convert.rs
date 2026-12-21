//! `file_convert`: a file in the bot's folders turned into another format by LibreOffice on the server (a Word file
//! into a PDF, a spreadsheet into CSV, a deck into a PDF, an old .doc into .docx), and shown in the chat as the bot's
//! file. Offered where LibreOffice is installed, as it is in the server image.
//!
//! The file may be anyone's, sent in a chat, and a document can point at other files and addresses for LibreOffice to
//! fetch into what it draws. So LibreOffice runs inside walls (`engine::walls`) that keep it out of the server's data
//! folder but for a folder of its own holding a copy of the file, with a fresh profile that sends its connections to
//! a proxy refusing them, runs no macros, and updates no links. Where the walls cannot be put up it does not run.

use crate::App;
use crate::mcp::{Caller, Tool};
use anyhow::{Context, bail};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

pub const NAME: &str = "file_convert";

/// The largest file converted, and how long a conversion may take.
const MAX_IN: u64 = 50 << 20;
const TAKES: Duration = Duration::from_secs(120);

/// The formats a file may be turned into: LibreOffice's filter name for each where it needs one, and its type.
const TO: &[(&str, &str, &str)] = &[
    ("pdf", "pdf", "application/pdf"),
    ("docx", "docx:MS Word 2007 XML", "application/vnd.openxmlformats-officedocument.wordprocessingml.document"),
    ("xlsx", "xlsx:Calc MS Excel 2007 XML", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
    ("pptx", "pptx:Impress MS PowerPoint 2007 XML", "application/vnd.openxmlformats-officedocument.presentationml.presentation"),
    ("odt", "odt", "application/vnd.oasis.opendocument.text"),
    ("ods", "ods", "application/vnd.oasis.opendocument.spreadsheet"),
    ("odp", "odp", "application/vnd.oasis.opendocument.presentation"),
    ("html", "html", "text/html"),
    ("csv", "csv:Text - txt - csv (StarCalc):44,34,76,1", "text/csv"),
    ("txt", "txt:Text (encoded):UTF8", "text/plain"),
];

/// LibreOffice's program, when it is installed.
fn program() -> Option<&'static PathBuf> {
    static FOUND: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOUND.get_or_init(|| ["soffice", "libreoffice"].iter().find_map(|p| engine::walls::program(Path::new(p)))).as_ref()
}

pub fn offered() -> bool {
    engine::walls::SUPPORTED && program().is_some()
}

pub fn tool() -> Tool {
    Tool {
        name: NAME,
        description: "Turn a file in your folders into another format with LibreOffice and show it to the person in the \
                      chat; a copy is kept in your folder. It reads Word, Excel, PowerPoint, OpenDocument, RTF, CSV, \
                      text and HTML files, old .doc, .xls and .ppt ones too: make a PDF of a Word file or a deck, a \
                      Word file of an old .doc, an Excel file of a CSV, a CSV of a spreadsheet's first sheet. To make a \
                      new document from your own words, use document_create or spreadsheet_create.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "The file's path in your folders, such as one the person sent." },
                "to": { "type": "string", "enum": TO.iter().map(|(t, _, _)| *t).collect::<Vec<_>>() }
            },
            "required": ["path", "to"]
        }),
    }
}

/// One conversion at a time on the server: each starts LibreOffice.
static ONE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);

pub async fn call(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let written = args.get("path").and_then(Value::as_str).map(str::trim).filter(|p| !p.is_empty()).context("path is needed")?;
    let to = args.get("to").and_then(Value::as_str).map(str::trim).unwrap_or_default();
    let &(ext, filter, mime) = TO.iter().find(|(t, _, _)| *t == to).with_context(|| format!("to is one of {}, not {to:?}.", TO.iter().map(|(t, _, _)| *t).collect::<Vec<_>>().join(", ")))?;
    let soffice = program().context("LibreOffice is not installed on this server.")?;
    let (real, file) = crate::project_dir::agent_open(app, caller, written).await?;
    let (data, more) = crate::project_dir::read_up_to(file, MAX_IN).await?;
    if more {
        bail!("{written} is larger than {} MB.", MAX_IN >> 20);
    }
    let name = real.file_name().map(|n| n.to_string_lossy().into_owned()).context("The path names no file.")?;
    let stem = Path::new(&name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
    if real.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(ext)) {
        bail!("{written} is a .{ext} file already.");
    }

    let _turn = tokio::time::timeout(Duration::from_secs(120), ONE.acquire()).await.context("Another file is being converted; try again in a minute.")??;
    let work = Work::new(app).await?;
    // The copy keeps a plain name of the same kind: LibreOffice reads the kind from it.
    let input = work.0.join("in").join(format!("file.{}", real.extension().and_then(|e| e.to_str()).unwrap_or("bin")));
    tokio::fs::create_dir_all(work.0.join("in")).await?;
    tokio::fs::create_dir_all(work.0.join("out")).await?;
    tokio::fs::write(&input, &data).await?;
    let (proxy, refusing) = crate::apps::preview::refuser().await?;
    tokio::fs::create_dir_all(work.0.join("profile/user")).await?;
    tokio::fs::write(work.0.join("profile/user/registrymodifications.xcu"), settings(proxy)).await?;
    let converted = run(app, soffice, &work.0, &input, filter).await;
    refusing.abort();
    converted?;
    let out = work.0.join("out").join(format!("file.{ext}"));
    let bytes = tokio::fs::read(&out).await.with_context(|| format!("LibreOffice made no .{ext} file of {written}; it may not read this kind of file, or not into {ext}."))?;
    let (shown, path) = crate::made_files::hand_over(app, caller, &format!("{stem}.{ext}"), mime, bytes.into()).await?;
    Ok(crate::made_files::handed(&format!("the {ext} file of {written} with LibreOffice"), shown, &path))
}

async fn run(app: &App, soffice: &Path, work: &Path, input: &Path, filter: &str) -> anyhow::Result<()> {
    let walls = engine::walls::Walls { hidden: vec![std::path::absolute(&app.config.data_dir)?], open: vec![work.to_path_buf()], readable: vec![] };
    let mut command = engine::walls::command(soffice, &walls).context("LibreOffice cannot be kept from the server's data here, so it is not run")?;
    let mut profile = std::ffi::OsString::from("-env:UserInstallation=");
    profile.push(url::Url::from_directory_path(work.join("profile")).map_err(|()| anyhow::anyhow!("the profile has no address"))?.as_str());
    command
        .arg(profile)
        .args(["--headless", "--invisible", "--nologo", "--nodefault", "--norestore", "--nolockcheck", "--convert-to", filter, "--outdir"])
        .arg(work.join("out"))
        .arg(input)
        .current_dir(work)
        // Nothing of the server's own environment, which may hold its secrets: a document could have it read.
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_else(|| "/usr/bin:/bin".into()))
        .env("LANG", "C.UTF-8")
        .env("HOME", work)
        .env("TMPDIR", work)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    engine::platform::own_group(command.kill_on_drop(true));
    let child = command.spawn().context("LibreOffice did not start")?;
    let pid = child.id();
    match tokio::time::timeout(TAKES, child.wait_with_output()).await {
        Ok(out) => {
            let out = out?;
            if !out.status.success() {
                // LibreOffice tells why a file could not be read on its output, and other troubles on its errors.
                let said: String = [&out.stderr, &out.stdout].iter().map(|b| String::from_utf8_lossy(b)).collect::<Vec<_>>().join("\n").trim().chars().take(400).collect();
                bail!("LibreOffice could not convert the file ({}): {said}", out.status);
            }
            Ok(())
        }
        Err(_) => {
            if let Some(pid) = pid {
                engine::platform::kill_group(pid);
            }
            bail!("LibreOffice did not finish in {} seconds.", TAKES.as_secs())
        }
    }
}

/// A conversion's own folder in the server's data, removed with it.
struct Work(PathBuf);

impl Work {
    async fn new(app: &App) -> anyhow::Result<Work> {
        let dir = std::path::absolute(app.config.data_dir.join("tmp").join(format!("convert-{}", crate::new_id())))?;
        tokio::fs::create_dir_all(&dir).await?;
        Ok(Work(dir))
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The profile's settings: every connection through a proxy at `proxy` that refuses it, no macros, and links in a
/// document never updated (Writer and Calc count "never" differently).
fn settings(proxy: u16) -> String {
    let item = |path: &str, name: &str, value: &str| format!(r#"<item oor:path="{path}"><prop oor:name="{name}" oor:op="fuse"><value>{value}</value></prop></item>"#);
    let inet = "/org.openoffice.Inet/Settings";
    let scripting = "/org.openoffice.Office.Common/Security/Scripting";
    let mut items = vec![item(inet, "ooInetProxyType", "1"), item(inet, "ooInetNoProxy", "")];
    for kind in ["HTTP", "HTTPS", "FTP"] {
        items.push(item(inet, &format!("ooInet{kind}ProxyName"), "127.0.0.1"));
        items.push(item(inet, &format!("ooInet{kind}ProxyPort"), &proxy.to_string()));
    }
    items.extend([
        item(scripting, "MacroSecurityLevel", "3"),
        item(scripting, "DisableMacrosExecution", "true"),
        item(scripting, "BlockUntrustedRefererLinks", "true"),
        item("/org.openoffice.Office.Writer/Content/Update", "Link", "0"),
        item("/org.openoffice.Office.Calc/Content/Update", "Link", "1"),
    ]);
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><oor:items xmlns:oor="http://openoffice.org/2001/registry" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">{}</oor:items>"#,
        items.concat()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_profile_refuses_connections_macros_and_links() {
        let s = settings(4321);
        assert!(s.contains(r#"<prop oor:name="ooInetHTTPSProxyPort" oor:op="fuse"><value>4321</value></prop>"#));
        assert!(s.contains(r#"<prop oor:name="DisableMacrosExecution" oor:op="fuse"><value>true</value></prop>"#));
        assert!(s.contains(r#"oor:path="/org.openoffice.Office.Writer/Content/Update"><prop oor:name="Link" oor:op="fuse"><value>0</value>"#));
    }
}
