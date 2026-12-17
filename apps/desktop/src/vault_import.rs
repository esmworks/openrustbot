//! Settings › Kasa's import of sign-ins from a passwords file (CSV) a browser or a password manager exported. The
//! file is read here and sent to the server, which says what would come in and what not; nothing is kept until the
//! person presses Add. The file's text lives only in this panel and is dropped when it closes.

use crate::panels::Loaded;
use crate::settings::card;
use crate::text::t;
use crate::Host;
use protocol::{VaultImportReason, VaultImportResult};
use rune::tok::type_;
use rune::{El, TextStyle, Tx, col, el, row, spacer, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

/// How many lines of each list the panel shows; the counts say how many there are.
const SHOWN: usize = 50;

#[derive(Default)]
pub struct Import {
    /// The chosen file's name and text, once read.
    pub file: Option<(String, String)>,
    pub preview: Option<VaultImportResult>,
    pub working: bool,
}

fn why(r: VaultImportReason) -> &'static str {
    match r {
        VaultImportReason::NotLogin => t!("logins_import_why_not_login"),
        VaultImportReason::NoPassword => t!("logins_import_why_no_password"),
        VaultImportReason::NoUsername => t!("logins_import_why_no_username"),
        VaultImportReason::NoSite => t!("logins_import_why_no_site"),
        VaultImportReason::NotHttps => t!("logins_import_why_not_https"),
        VaultImportReason::Duplicate => t!("logins_import_why_duplicate"),
        VaultImportReason::Exists => t!("logins_import_why_exists"),
        VaultImportReason::TooLong | VaultImportReason::Unknown => t!("logins_import_why_too_long"),
    }
}

fn line(p: &Pal, key: String, words: String, muted: bool) -> El {
    el().key(key).w_full().child(text(words).font(type_::LABEL).color(if muted { p.muted } else { p.text }).truncate())
}

pub fn view(s: &Host, p: &Pal) -> Option<El> {
    let f = s.settings.connect.logins.import.as_ref()?;
    let choose = button(p, "import-choose", t!("logins_import_choose"), Variant::Neutral, None, !f.working).on_press(|s: &mut Host, tx: &mut Tx| s.pick_vault_import(tx));
    let mut body = col()
        .key("import")
        .w_full()
        .px(16.0)
        .py(16.0)
        .gap(8.0)
        .child(text(t!("logins_import_title").to_owned()).font(TextStyle::new(14.0, 500.0)).color(p.text))
        .child(text(t!("logins_import_hint").to_owned()).font(type_::LABEL).color(p.muted).wrap())
        .child(row().key("import-file").w_full().gap(8.0).center_y().child(choose).children(f.file.as_ref().map(|(name, _)| text(name.clone()).color(p.muted).truncate())));
    let mut count = 0;
    if let Some(r) = &f.preview {
        count = r.add.len();
        body = body.child(text(t!("logins_import_will_add", count = r.add.len())).color(p.text));
        let mut adds = col().key("import-adds").w_full().gap(2.0);
        for a in r.add.iter().take(SHOWN) {
            let mut words = format!("{} · {}", a.site, a.username);
            if a.has_totp {
                words.push_str(&format!(" · {}", t!("logins_has_totp")));
            }
            adds = adds.child(line(p, format!("import-add-{}", a.line), words, false));
        }
        body = body.child(adds);
        if r.totp_dropped > 0 {
            body = body.child(text(t!("logins_import_totp_dropped", count = r.totp_dropped)).font(type_::LABEL).color(p.muted).wrap());
        }
        if !r.skipped.is_empty() {
            let mut skipped = col().key("import-skipped").w_full().gap(2.0).child(text(t!("logins_import_skipped", count = r.skipped.len())).color(p.text));
            for k in r.skipped.iter().take(SHOWN) {
                let site = if k.site.is_empty() { "-" } else { &k.site };
                let words = format!("{} · {site} · {}", t!("logins_import_line", line = k.line), why(k.reason));
                skipped = skipped.child(line(p, format!("import-skip-{}", k.line), words, true));
            }
            body = body.child(skipped);
        }
    }
    body = body.child(
        row()
            .key("import-actions")
            .w_full()
            .gap(8.0)
            .child(spacer())
            .child(button(p, "import-cancel", t!("connect_cancel"), Variant::Ghost, None, true).on_press(|s: &mut Host| s.settings.connect.logins.import = None))
            .child(button(p, "import-apply", &t!("logins_import_add", count = count), Variant::Submit, None, count > 0 && !f.working).on_press(Host::apply_vault_import)),
    );
    Some(card(p, "login-import", None, None, vec![body]))
}

impl Host {
    fn pick_vault_import(&mut self, tx: &mut Tx) {
        let options = rune::FileDialogOptions::new().filter("CSV", &["csv"]);
        tx.open_file(options, |s: &mut Host, picked: rune::FileDialogResult, tx: &mut Tx| {
            if let Ok(Some(path)) = picked {
                s.read_vault_import(path);
            }
            s.rebuild();
            tx.instant();
        });
    }

    pub(crate) fn read_vault_import(&mut self, path: std::path::PathBuf) {
        let Some(f) = self.settings.connect.logins.import.as_mut() else { return };
        f.working = true;
        f.preview = None;
        let api = self.api.clone();
        self.job(async move {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let read = async {
                let csv = tokio::fs::read_to_string(&path).await.map_err(|e| anyhow::anyhow!(t!("logins_import_read_failed", why = e)))?;
                let preview = api.import_vault_logins(&protocol::VaultImport { csv: csv.clone(), apply: false }).await?;
                anyhow::Ok((csv, preview))
            };
            Ok(match read.await {
                Ok((csv, preview)) => Loaded::VaultImportPreview(name, csv, preview),
                Err(e) => Loaded::VaultImportFailed(format!("{e:#}")),
            })
        });
    }

    fn apply_vault_import(&mut self) {
        let Some(f) = self.settings.connect.logins.import.as_mut() else { return };
        let Some((_, csv)) = f.file.clone() else { return };
        f.working = true;
        let api = self.api.clone();
        self.job(async move {
            let kept = async {
                let done = api.import_vault_logins(&protocol::VaultImport { csv, apply: true }).await?;
                anyhow::Ok(Loaded::VaultImported(done, api.vault_logins().await?))
            };
            Ok(kept.await.unwrap_or_else(|e| Loaded::VaultImportFailed(format!("{e:#}"))))
        });
    }

    pub(crate) fn vault_import_preview(&mut self, name: String, csv: String, preview: VaultImportResult) {
        let Some(f) = self.settings.connect.logins.import.as_mut() else { return };
        f.file = Some((name, csv));
        f.preview = Some(preview);
        f.working = false;
    }

    /// What went wrong shows over the page, and the panel can be used again.
    pub(crate) fn vault_import_failed(&mut self, why: String) {
        if let Some(f) = self.settings.connect.logins.import.as_mut() {
            f.working = false;
        }
        self.said = Some(why);
    }

    pub(crate) fn vault_imported(&mut self, done: VaultImportResult, list: protocol::VaultLogins) {
        let f = &mut self.settings.connect.logins;
        f.list = Some(list);
        f.import = None;
        self.said = Some(t!("logins_import_saved", count = done.saved));
    }
}
