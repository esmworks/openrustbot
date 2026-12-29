//! Signing a connection in with a code: the window that shows it, the way to the page it is entered on, and how it went.
//! The server asks the service whether it was entered; the window asks the server while it is open, and closing it
//! gives the sign-in up.

use crate::panels::Loaded;
use crate::text::t;
use crate::ui::Ask;
use crate::{Host, Incoming};
use protocol::{ByCode, CodeSignIn, CodeState};
use rune::tok::type_;
use rune::{TextStyle, Tx, col, el, row, spacer, text};
use rune_kit::Dialog;
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

/// How often the open window asks how the sign-in stands.
const EVERY: std::time::Duration = std::time::Duration::from_secs(2);

/// The window's connection and its sign-in as last read.
pub(crate) struct CodeBox {
    id: String,
    name: String,
    now: CodeSignIn,
}

/// The page the code is entered on, without what every address starts with.
fn shown(url: &str) -> &str {
    url.trim_start_matches("https://").trim_end_matches('/')
}

pub(crate) fn dialog(p: &Pal, b: &CodeBox) -> Dialog {
    let close = |s: &mut Host| s.close_code();
    let footer = row().key("code-actions").w_full().gap(8.0).child(spacer()).child(button(p, "code-cancel", t!("ui_cancel"), Variant::Ghost, None, true).on_press(close));
    let mut body = col().key("code-body").w_full().px(16.0).pb(16.0).gap(16.0);
    let footer = match (&b.now.code, &b.now.url) {
        (Some(code), Some(url)) if b.now.state == CodeState::Waiting => {
            body = body.child(text(t!("connect_code_words", url = shown(url))).color(p.muted).wrap()).child(
                el().key("code-box")
                    .w_full()
                    .py(18.0)
                    .radius(12.0)
                    .fill(p.layer2)
                    .center()
                    .child(text(code.clone()).font(TextStyle::new(28.0, 650.0).mono()).color(p.text).selectable(true)),
            );
            if let Some(at) = b.now.expires_at.map(rune::LocalTime::at) {
                body = body.child(text(t!("connect_code_until", time = format!("{:02}:{:02}", at.hour, at.minute))).font(type_::LABEL).color(p.muted).wrap());
            }
            let (code, url) = (code.clone(), url.clone());
            footer.child(button(p, "code-open", t!("connect_code_open"), Variant::Submit, None, true).on_press(move |s: &mut Host, tx: &mut Tx| {
                tx.copy(code.clone());
                if let Err(e) = crate::connect::open_in_browser(&url) {
                    s.say(format!("{e:#}"), None);
                }
            }))
        }
        _ => {
            let why = b.now.error.clone().unwrap_or_else(|| t!("connect_code_gone").to_owned());
            body = body.child(text(why).color(p.text).wrap());
            let (id, name) = (b.id.clone(), b.name.clone());
            footer.child(button(p, "code-again", t!("connect_code_again"), Variant::Submit, None, true).on_press(move |s: &mut Host| s.sign_in_by_code(id.clone(), name.clone())))
        }
    };
    Dialog::new("code-dialog", t!("connect_code_title", name = b.name)).open(true).fit().width(420.0).close_button(false).on_close(close).child(body.child(footer))
}

impl Host {
    /// Whether the connection signs in only with a code, as its app was given without a secret, and its name.
    pub(crate) fn only_by_code(&self, id: &str) -> Option<String> {
        let c = self.settings.connect.list.as_ref()?.connections.iter().find(|c| c.id == id)?;
        (c.by_code == ByCode::Only).then(|| c.name.clone())
    }

    pub(crate) fn sign_in_by_code(&mut self, id: String, name: String) {
        let api = self.api.clone();
        self.spawn(async move {
            Some(match api.begin_code_sign_in(&id).await {
                Ok(now) => Incoming::CodeBegun(id, name, now),
                Err(e) => Incoming::CodeBegun(id, name, CodeSignIn { state: CodeState::Failed, error: Some(format!("{e:#}")), ..Default::default() }),
            })
        });
    }

    pub(crate) fn code_begun(&mut self, id: String, name: String, now: CodeSignIn) {
        let waits = now.state == CodeState::Waiting;
        self.asking = Some(Ask::Code(CodeBox { id: id.clone(), name, now }));
        if waits {
            self.ask_code(id);
        }
    }

    fn ask_code(&self, id: String) {
        let api = self.api.clone();
        self.spawn(async move {
            tokio::time::sleep(EVERY).await;
            // A server that does not answer just now is asked again.
            Some(Incoming::CodeSignIn(id.clone(), api.code_sign_in(&id).await.ok()))
        });
    }

    /// How the sign-in stands, read for the open window; one that was closed meanwhile asks no more.
    pub(crate) fn code_read(&mut self, id: String, read: Option<CodeSignIn>) {
        let Some(Ask::Code(b)) = self.asking.as_mut().filter(|a| matches!(a, Ask::Code(b) if b.id == id)) else { return };
        if b.now.state != CodeState::Waiting {
            return;
        }
        if let Some(now) = read {
            b.now = now;
        }
        match b.now.state {
            CodeState::Waiting => self.ask_code(id),
            CodeState::Done => {
                let name = b.name.clone();
                self.asking = None;
                self.say(t!("connect_code_done", name = name), None);
                self.load_connections();
            }
            _ => {}
        }
    }

    fn close_code(&mut self) {
        let Some(Ask::Code(b)) = self.asking.take() else { return };
        if b.now.state == CodeState::Waiting {
            let api = self.api.clone();
            self.job(async move {
                api.end_code_sign_in(&b.id).await?;
                Ok(Loaded::Connections(api.connections().await?))
            });
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_page_is_named_by_its_address_alone() {
        assert_eq!(super::shown("https://github.com/login/device"), "github.com/login/device");
        assert_eq!(super::shown("http://127.0.0.1:1/enter"), "http://127.0.0.1:1/enter");
    }
}
