//! Settings › Import's card for another bot app's export. The file goes to the server as soon as it is picked, and the
//! server says what it would bring; only then can the person start the import. Only the server's owner imports.

use crate::Host;
use crate::panels::{self, Loaded};
use crate::settings::{card, item};
use crate::shell;
use crate::text::t;
use protocol::{LeafbotImport, LeafbotImportState, TransferPreview};
use rune::{El, Tx, col, row, spacer, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;
use std::path::PathBuf;
use std::time::Duration;

/// How often a running import is asked about.
const POLL: Duration = Duration::from_secs(1);

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Work {
    #[default]
    None,
    /// The file is on its way, or being read.
    Reading,
    Importing,
}

#[derive(Default)]
pub struct Import {
    file: Option<PathBuf>,
    work: Work,
    /// What the file would bring, until its import starts.
    preview: Option<TransferPreview>,
    /// Bring the bots' folders too.
    files: bool,
    /// The server's last import of this kind.
    shown: Option<LeafbotImport>,
    /// Why sending, reading or starting failed.
    error: Option<String>,
}

pub enum News {
    Read(Result<TransferPreview, String>),
    Import(Result<LeafbotImport, String>),
}

pub fn view(s: &Host, p: &Pal) -> Vec<El> {
    if !s.owns_server() {
        return vec![];
    }
    let f = &s.settings.transfer;
    let idle = f.work == Work::None;
    let name = f.file.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
    let pick = button(p, "transfer-pick", t!("transfer_pick"), Variant::Neutral, None, idle).on_press(|s: &mut Host, tx: &mut Tx| s.pick_transfer(tx));
    let mut rows = vec![item(p, "transfer-file", None, name.unwrap_or_else(|| t!("transfer_no_file").into()), None, vec![pick])];
    match f.work {
        Work::None => {}
        Work::Reading => rows.push(panels::faint(p, t!("transfer_reading"))),
        Work::Importing => rows.push(panels::faint(p, t!("transfer_working"))),
    }
    if let Some(e) = &f.error {
        rows.push(col().key("transfer-error").w_full().px(16.0).py(8.0).child(text(e.clone()).w_full().color(p.danger).wrap()));
    }
    let mut out = vec![card(p, "transfer", Some(t!("transfer_title")), Some(t!("transfer_hint").into()), rows)];
    if let Some(found) = &f.preview {
        let mut rows = vec![said(p, &found.lines)];
        if found.files > 0 {
            let on = shell::switch(p, "transfer-files", f.files).on_press(|s: &mut Host| s.settings.transfer.files ^= true);
            rows.push(item(p, "transfer-with-files", None, t!("transfer_files"), Some(t!("transfer_files_hint").into()), vec![on]));
        }
        let start = button(p, "transfer-start", t!("transfer_start"), Variant::Submit, None, idle).on_press(Host::start_transfer);
        rows.push(row().key("transfer-actions").w_full().px(16.0).py(12.0).gap(8.0).child(spacer()).child(start));
        out.push(card(p, "transfer-preview", Some(t!("transfer_preview")), None, rows));
    }
    match &f.shown {
        Some(shown) if shown.state == LeafbotImportState::Done => out.push(card(p, "transfer-report", Some(t!("transfer_report")), None, vec![said(p, &shown.lines)])),
        Some(shown) if shown.state == LeafbotImportState::Failed && f.error.is_none() => {
            let why = shown.error.clone().unwrap_or_default();
            out.push(card(p, "transfer-report", Some(t!("transfer_failed")), None, vec![col().key("transfer-why").w_full().px(16.0).py(8.0).child(text(why).w_full().color(p.danger).wrap())]));
        }
        _ => {}
    }
    out
}

/// The server's lines, one under the other.
fn said(p: &Pal, lines: &[String]) -> El {
    let line = |(i, l): (usize, &String)| text(l.clone()).key(format!("line-{i}")).w_full().color(p.text).wrap();
    col().key("lines").w_full().px(16.0).py(12.0).gap(8.0).children(lines.iter().enumerate().map(line))
}

/// Asks until the import is no longer running.
async fn ended(api: client::Api) -> News {
    loop {
        match api.transfer_import().await {
            Ok(shown) if shown.state == LeafbotImportState::Running => tokio::time::sleep(POLL).await,
            shown => return News::Import(shown.map_err(|e| format!("{e:#}"))),
        }
    }
}

impl Host {
    /// What the server's last import did; one still running is followed to its end.
    pub(crate) fn load_transfer_import(&mut self) {
        if self.settings.transfer.work != Work::None || !self.owns_server() {
            return;
        }
        let api = self.api.clone();
        // An older server has no such import, which is nothing to tell a person who only opened the page.
        self.job(async move { Ok(Loaded::TransferImport(News::Import(Ok(api.transfer_import().await.unwrap_or_default())))) });
    }

    fn pick_transfer(&mut self, tx: &mut Tx) {
        let options = rune::FileDialogOptions::new().filter(t!("transfer_file_kind"), &["zip"]);
        tx.open_file(options, |s: &mut Host, picked: rune::FileDialogResult, tx: &mut Tx| {
            match picked {
                Ok(Some(path)) => s.read_transfer(path),
                Ok(None) => {}
                Err(e) => s.settings.transfer.error = Some(t!("transfer_pick_failed", why = e)),
            }
            s.rebuild();
            tx.instant();
        });
    }

    /// Whether the picked file is still on its way or being read.
    pub(crate) fn reads_transfer(&self) -> bool {
        self.settings.transfer.work == Work::Reading
    }

    pub(crate) fn read_transfer(&mut self, path: PathBuf) {
        self.settings.transfer = Import { file: Some(path.clone()), work: Work::Reading, ..Default::default() };
        let api = self.api.clone();
        self.job(async move { Ok(Loaded::TransferImport(News::Read(api.upload_transfer(&path).await.map_err(|e| format!("{e:#}"))))) });
    }

    fn start_transfer(&mut self) {
        let f = &mut self.settings.transfer;
        let Some(found) = f.preview.take() else { return };
        f.work = Work::Importing;
        f.error = None;
        f.shown = None;
        let start = protocol::StartTransferImport { upload: found.upload, files: f.files };
        let api = self.api.clone();
        self.job(async move {
            Ok(Loaded::TransferImport(match api.start_transfer_import(&start).await {
                Ok(()) => ended(api).await,
                Err(e) => News::Import(Err(format!("{e:#}"))),
            }))
        });
    }

    pub(crate) fn transfer_news(&mut self, news: News) {
        let f = &mut self.settings.transfer;
        match news {
            News::Read(read) => {
                f.work = Work::None;
                match read {
                    Ok(found) => f.preview = Some(found),
                    Err(why) => f.error = Some(why),
                }
            }
            News::Import(Ok(shown)) if shown.state == LeafbotImportState::Running => {
                // Started earlier, from here or another app: followed to its end.
                f.work = Work::Importing;
                let api = self.api.clone();
                self.job(async move { Ok(Loaded::TransferImport(ended(api).await)) });
            }
            // The answer to a look at the last import, come while a file picked since is being read.
            News::Import(_) if f.work == Work::Reading => {}
            News::Import(shown) => {
                f.work = Work::None;
                match shown {
                    Ok(shown) => f.shown = Some(shown),
                    Err(why) => f.error = Some(why),
                }
            }
        }
    }
}
