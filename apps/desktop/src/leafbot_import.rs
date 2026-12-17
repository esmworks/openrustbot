//! Settings › Import: brings a backup of the earlier Leaf Bot app to the server. The file is sent as it is read from
//! disk, the password goes only with the request that starts the import, and the report comes back in the app's
//! language. Only the server's owner imports.

use crate::Host;
use crate::panels::{self, Loaded};
use crate::settings::{card, empty, item};
use crate::text::t;
use protocol::LeafbotImportState;
use rune::{El, TextEdit, Tx, col, row, spacer, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;
use std::path::PathBuf;
use std::time::Duration;

/// How often a running import is asked about.
const POLL: Duration = Duration::from_secs(1);

#[derive(Default)]
pub struct Import {
    pub file: Option<PathBuf>,
    pub password: TextEdit,
    /// Sending the file, or waiting for the import to end.
    pub working: bool,
    /// The server's last import.
    pub shown: Option<protocol::LeafbotImport>,
    /// Why sending or starting failed.
    pub error: Option<String>,
}

fn is_owner(s: &Host) -> bool {
    s.me.as_ref().is_some_and(|me| s.people.iter().any(|x| x.id == me.id && x.role == protocol::account::Role::Owner))
}

pub fn view(s: &Host, p: &Pal) -> Vec<El> {
    if !is_owner(s) {
        return vec![card(p, "import", Some(t!("import_title")), None, vec![empty(p, "import-owner-only", t!("import_owner_only"))])];
    }
    let f = &s.settings.import;
    let file = f.file.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
    let ready = f.file.is_some() && !f.password.text.is_empty() && !f.working;
    let mut rows = vec![
        item(
            p,
            "import-file",
            None,
            file.unwrap_or_else(|| t!("import_no_file").into()),
            None,
            vec![button(p, "import-pick", t!("import_pick"), Variant::Neutral, None, !f.working).on_press(|s: &mut Host, tx: &mut Tx| s.pick_leafbot_backup(tx))],
        ),
        col()
            .key("import-form")
            .w_full()
            .px(16.0)
            .py(12.0)
            .gap(8.0)
            .child(panels::field(p, "import-password", t!("import_password"), &f.password, false, |s| &mut s.settings.import.password))
            .child(
                row()
                    .key("import-actions")
                    .w_full()
                    .gap(8.0)
                    .child(spacer())
                    .child(button(p, "import-start", t!("import_start"), Variant::Submit, None, ready).on_press(Host::start_leafbot_import)),
            ),
    ];
    if f.working {
        rows.push(panels::faint(p, t!("import_working")));
    }
    if let Some(e) = &f.error {
        rows.push(row().key("import-error").w_full().px(16.0).py(8.0).child(text(e.clone()).color(p.danger).wrap()));
    }
    let mut out = vec![card(p, "import", Some(t!("import_title")), Some(t!("import_hint").into()), rows)];
    match &f.shown {
        Some(shown) if shown.state == LeafbotImportState::Done => {
            let lines = shown.lines.iter().enumerate().map(|(i, l)| row().key(format!("import-line-{i}")).w_full().px(16.0).py(4.0).child(text(l.clone()).color(p.text).wrap())).collect();
            out.push(card(p, "import-report", Some(t!("import_report")), None, lines));
        }
        Some(shown) if shown.state == LeafbotImportState::Failed && f.error.is_none() => {
            let why = shown.error.clone().unwrap_or_default();
            out.push(card(p, "import-report", Some(t!("import_failed")), None, vec![row().key("import-why").w_full().px(16.0).py(8.0).child(text(why).color(p.danger).wrap())]));
        }
        _ => {}
    }
    out
}

/// Asks until the import is no longer running.
async fn ended(api: client::Api) -> anyhow::Result<protocol::LeafbotImport> {
    loop {
        let shown = api.leafbot_import().await?;
        if shown.state != LeafbotImportState::Running {
            return Ok(shown);
        }
        tokio::time::sleep(POLL).await;
    }
}

impl Host {
    /// What the server's last import did; one still running is followed to its end.
    pub(crate) fn load_leafbot_import(&mut self) {
        let f = &mut self.settings.import;
        if !f.password.is_secure() {
            f.password = TextEdit::new("").secure();
        }
        if f.working {
            return;
        }
        let api = self.api.clone();
        self.job(async move { Ok(Loaded::LeafbotImport(api.leafbot_import().await?)) });
    }

    fn pick_leafbot_backup(&mut self, tx: &mut Tx) {
        let options = rune::FileDialogOptions::new().filter(t!("import_file_kind"), &["ybk"]);
        tx.open_file(options, |s: &mut Host, picked: rune::FileDialogResult, tx: &mut Tx| {
            match picked {
                Ok(Some(path)) => s.settings.import.file = Some(path),
                Ok(None) => {}
                Err(e) => s.settings.import.error = Some(t!("import_pick_failed", why = e).into()),
            }
            s.rebuild();
            tx.instant();
        });
    }

    fn start_leafbot_import(&mut self) {
        let f = &mut self.settings.import;
        let Some(file) = f.file.clone() else { return };
        let password = f.password.text.clone();
        f.password = TextEdit::new("").secure();
        f.working = true;
        f.error = None;
        f.shown = None;
        let api = self.api.clone();
        self.job(async move {
            let run = async {
                let upload = api.upload_leafbot_backup(&file).await?.upload;
                api.start_leafbot_import(&protocol::StartLeafbotImport { upload, password }).await?;
                ended(api).await
            };
            Ok(match run.await {
                Ok(shown) => Loaded::LeafbotImport(shown),
                Err(e) => Loaded::LeafbotImportFailed(format!("{e:#}")),
            })
        });
    }

    pub(crate) fn leafbot_import_loaded(&mut self, shown: protocol::LeafbotImport) {
        let running = shown.state == LeafbotImportState::Running;
        let f = &mut self.settings.import;
        f.shown = Some(shown);
        if running && !f.working {
            // Started earlier, from here or another app: followed to its end.
            f.working = true;
            let api = self.api.clone();
            self.job(async move {
                Ok(match ended(api).await {
                    Ok(shown) => Loaded::LeafbotImport(shown),
                    Err(e) => Loaded::LeafbotImportFailed(format!("{e:#}")),
                })
            });
        } else if !running {
            f.working = false;
        }
    }

    pub(crate) fn leafbot_import_failed(&mut self, why: String) {
        let f = &mut self.settings.import;
        f.working = false;
        f.error = Some(why);
    }
}
