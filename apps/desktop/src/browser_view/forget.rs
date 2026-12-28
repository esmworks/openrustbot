//! Forgetting one site in the bot's browser: its button in the bar, and the question before it, which names the site and
//! says who else is signed out.

use protocol::computer::BrowserAsk;
use rune::{El, Icon, el, icon};
use session_view::palette::Pal;

use super::Watched;
use crate::Host;
use crate::text::t;
use crate::ui::{Ask, YesFor};

static ERASER: Icon = Icon {
    name: "lb-browser-forget",
    view: 24.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 21H8a2 2 0 0 1-1.42-.587l-3.994-3.999a2 2 0 0 1 0-2.828l10-10a2 2 0 0 1 2.829 0l5.999 6a2 2 0 0 1 0 2.828L12.834 21"/><path d="m5.082 11.09 8.828 8.828"/></g>"#,
};

/// The address of the page shown and its site's name, when it is a web page.
fn site(w: &Watched) -> Option<(String, String)> {
    let view = w.view.as_ref()?;
    let url = &view.tabs.iter().find(|t| t.id == view.shown)?.url;
    let (scheme, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit('@').next()?;
    (matches!(scheme, "http" | "https") && !host.is_empty()).then(|| (format!("{scheme}://{authority}/"), host.strip_prefix("www.").unwrap_or(host).to_owned()))
}

/// The button; none on a server that knows nothing of it.
pub(super) fn button(p: &Pal, w: &Watched, held: bool) -> Option<El> {
    if !w.view.as_ref().is_some_and(|v| v.forgets) {
        return None;
    }
    let site = site(w).filter(|_| held);
    let b = el()
        .key("forget-site")
        .role("button")
        .label(t!("browser_forget"))
        .w(32.0)
        .h(32.0)
        .ml(4.0)
        .radius(6.0)
        .center()
        .child(icon(&ERASER, 16.0).color(if site.is_some() { p.text } else { p.muted.alpha(0.4) }));
    Some(match site {
        Some((address, name)) => b.hover(rune::Color::WHITE.alpha(0.12)).on_press(move |s: &mut Host| {
            s.asking = Some(Ask::Yes {
                title: t!("browser_forget_title", site = name),
                words: t!("browser_forget_words", site = name),
                yes: t!("browser_forget_yes"),
                then: YesFor::ForgetSite(address.clone()),
            });
        }),
        None => b,
    })
}

impl Host {
    pub(crate) fn forget_site(&self, address: String) {
        self.browser_ask(BrowserAsk::Forget { address });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::computer::{BrowserTab, BrowserView};

    #[test]
    fn the_site_asked_about_is_the_one_of_the_page_shown() {
        let at = |url: &str| {
            let tab = |id: &str, url: &str| BrowserTab { id: id.into(), title: String::new(), url: url.into() };
            let view = BrowserView { shown: "b".into(), tabs: vec![tab("a", "https://other.com/"), tab("b", url)], ..Default::default() };
            site(&Watched { view: Some(view), ..Default::default() })
        };
        assert_eq!(at("https://www.shop.com/cart?x=1"), Some(("https://www.shop.com/".into(), "shop.com".into())));
        assert_eq!(at("http://localhost:3000"), Some(("http://localhost:3000/".into(), "localhost:3000".into())));
        assert_eq!(at("about:blank"), None);
        assert_eq!(at("file:///etc/hosts"), None);
    }
}
