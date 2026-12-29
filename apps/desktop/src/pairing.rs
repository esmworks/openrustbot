//! Pairing another device with a QR code, and the devices that are signed in.

use client::code_needed;
use rune::{Color, El, col, el, row};

use crate::Host;
use crate::panels::Loaded;
use crate::second_factor::{For, News};
use crate::text::t;

impl Host {
    pub(crate) fn pair(&self) {
        self.pair_with(None);
    }

    /// Asks the server for a pairing code, with one of the person's authenticator app where it wants one.
    pub(crate) fn pair_with(&self, code: Option<String>) {
        let api = self.api.clone();
        self.job(async move {
            match api.pair_code(code.clone()).await {
                Ok(pair) => Ok(Loaded::Pair(pair)),
                Err(e) if code.is_some() || code_needed(&e) => Ok(Loaded::Factor(News::wants(For::Pair, code.is_some(), &e))),
                // A server only on this computer has no address a phone can reach.
                Err(e) => Ok(Loaded::Said(t!("panels_phone_unreachable", error = format!("{e:#}")))),
            }
        });
    }

    pub(crate) fn pair_ready(&mut self, code: &protocol::account::PairCode) {
        self.factor_done();
        let link = code.to_link();
        match drawn(&link) {
            Ok((width, dark)) => self.settings.pair = Some((link, width, dark)),
            Err(e) => self.said = Some(t!("panels_qr_failed", error = e)),
        }
    }

    pub(crate) fn load_sessions(&self) {
        let api = self.api.clone();
        self.job(async move { Ok(Loaded::Sessions(api.sessions().await?.sessions)) });
    }

    pub(crate) fn end_session(&self, id: String) {
        let api = self.api.clone();
        self.job(async move {
            api.end_session(&id).await?;
            Ok(Loaded::Sessions(api.sessions().await?.sessions))
        });
    }
}

/// The QR code of `words`: its side in modules and its dark modules, row by row.
pub(crate) fn drawn(words: &str) -> Result<(usize, Vec<bool>), qrcode::types::QrError> {
    let qr = qrcode::QrCode::new(words.as_bytes())?;
    Ok((qr.width(), qr.to_colors().into_iter().map(|c| c == qrcode::Color::Dark).collect()))
}

/// A QR code, a row at a time, each run of one colour one box.
pub(crate) fn qr(width: usize, dark: &[bool]) -> El {
    let m = 5.0;
    let mut grid = col().key("qr").padding(4.0 * m).fill(Color::WHITE);
    for y in 0..width {
        let mut r = row().key(format!("qr-{y}")).h(m);
        let mut x = 0;
        while x < width {
            // A cell the code does not reach is drawn light.
            let dark_at = |x: usize| dark.get(y * width + x).copied().unwrap_or(false);
            let (d, start) = (dark_at(x), x);
            while x < width && dark_at(x) == d {
                x += 1;
            }
            r = r.child(el().w((x - start) as f32 * m).h(m).fill(if d { Color::BLACK } else { Color::WHITE }));
        }
        grid = grid.child(r);
    }
    grid
}
