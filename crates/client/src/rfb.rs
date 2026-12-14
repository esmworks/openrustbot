//! The viewer's side of RFB, the VNC protocol, as a bot's computer speaks it through the server: the handshake with no
//! password (the server lets only the bot's owner reach the screen), one 32-bit pixel format, and the Raw, CopyRect
//! and ZRLE encodings with desktop resizes, and the mouse pointer's picture for a viewer that draws the pointer itself.
//! It takes bytes and gives bytes to send back, so it is the same whatever carries it and is tested without a server.

use anyhow::{Context, bail};

const ZRLE: i32 = 16;
const COPY_RECT: i32 = 1;
const RAW: i32 = 0;
const DESKTOP_SIZE: i32 = -223;
/// The pointer's picture, sent apart from the screen: the computer then leaves the pointer out of the screen, and the
/// viewer shows it where the person's own mouse is, with no trip to the computer and back between them.
const CURSOR: i32 = -239;
/// The largest pointer side taken; X pointers are 64 pixels at most in practice.
const MAX_POINTER_SIDE: u32 = 256;
/// The largest screen side taken. The bytes come from a computer the bot runs, so a size is checked before the frame
/// is made: 65535 by 65535 would ask for 17 GB.
const MAX_SIDE: u32 = 8192;
/// The longest update taken, all its rectangles together: one raw rectangle the size of the largest screen fits, and
/// a computer that sends many cannot make the viewer hold more than this while it waits for the rest.
const MAX_UPDATE: usize = (MAX_SIDE as usize) * (MAX_SIDE as usize) * 4;
/// What an update that is shorter than it measured says; its length was checked, so this is only a guard.
const SHORT_UPDATE: &str = "an update of the screen ended early";

fn check_size(width: u32, height: u32) -> anyhow::Result<()> {
    if width > MAX_SIDE || height > MAX_SIDE {
        bail!("the screen is said to be {width}x{height}, larger than a screen can be");
    }
    Ok(())
}

/// The screen as the viewer knows it, in RGBA bytes, row after row.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Frame {
    fn resize(&mut self, width: u32, height: u32) {
        self.width = width;
        self.height = height;
        self.rgba = vec![0; width as usize * height as usize * 4];
        for px in self.rgba.chunks_exact_mut(4) {
            if let [_, _, _, alpha] = px {
                *alpha = 255;
            }
        }
    }

    fn put(&mut self, x: u32, y: u32, rgb: [u8; 3]) {
        if x < self.width && y < self.height {
            let at = (y as usize * self.width as usize + x as usize) * 4;
            if let Some(dst) = self.rgba.get_mut(at..at + 3) {
                dst.copy_from_slice(&rgb);
            }
        }
    }

    fn fill(&mut self, x: u32, y: u32, w: u32, h: u32, rgb: [u8; 3]) {
        for row in y..y + h {
            for col in x..x + w {
                self.put(col, row, rgb);
            }
        }
    }

    fn copy(&mut self, from_x: u32, from_y: u32, x: u32, y: u32, w: u32, h: u32) {
        if from_x + w > self.width || from_y + h > self.height || x + w > self.width || y + h > self.height {
            return;
        }
        let stride = self.width as usize * 4;
        let rows: Option<Vec<Vec<u8>>> = (0..h as usize)
            .map(|r| {
                let at = (from_y as usize + r) * stride + from_x as usize * 4;
                self.rgba.get(at..at + w as usize * 4).map(<[u8]>::to_vec)
            })
            .collect();
        let Some(rows) = rows else { return };
        for (r, row) in rows.iter().enumerate() {
            let at = (y as usize + r) * stride + x as usize * 4;
            if let Some(dst) = self.rgba.get_mut(at..at + row.len()) {
                dst.copy_from_slice(row);
            }
        }
    }
}

/// The computer's mouse pointer as a picture, in RGBA bytes, with the point that clicks (the hot spot) from its
/// top-left. An empty one means the computer hides the pointer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct PointerShape {
    pub width: u32,
    pub height: u32,
    pub hot: (u32, u32),
    pub rgba: Vec<u8>,
}

/// What the viewer learned from the bytes it was given.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The handshake is done; the screen has this size.
    Ready { width: u32, height: u32, name: String },
    /// The screen changed size; the frame was cleared.
    Resized { width: u32, height: u32 },
    /// A whole update was drawn into the frame.
    Drawn,
    Bell,
    /// The computer's clipboard changed.
    Clipboard(String),
    /// The pointer's picture changed; it comes only while [`encodings`] asked for it.
    Pointer(PointerShape),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Stage {
    Version,
    Security,
    SecurityResult,
    ServerInit,
    Normal,
}

/// One connection's viewer state.
pub struct Viewer {
    stage: Stage,
    buf: Vec<u8>,
    pub frame: Frame,
    zlib: flate2::Decompress,
}

impl Default for Viewer {
    fn default() -> Self {
        Viewer { stage: Stage::Version, buf: vec![], frame: Frame::default(), zlib: flate2::Decompress::new(true) }
    }
}

impl Viewer {
    /// Whether the handshake is done, so input may be sent.
    pub fn ready(&self) -> bool {
        self.stage == Stage::Normal
    }

    /// Takes bytes from the screen; gives what happened, and the bytes to send back, in that order.
    pub fn push(&mut self, data: &[u8]) -> anyhow::Result<(Vec<Event>, Vec<u8>)> {
        self.buf.extend_from_slice(data);
        let (mut events, mut out) = (vec![], vec![]);
        loop {
            let used = match self.stage {
                Stage::Version => self.version(&mut out)?,
                Stage::Security => self.security(&mut out)?,
                Stage::SecurityResult => self.security_result(&mut out)?,
                Stage::ServerInit => self.server_init(&mut events, &mut out)?,
                Stage::Normal => self.message(&mut events, &mut out)?,
            };
            match used {
                Some(n) => {
                    self.buf.drain(..n);
                }
                None => break,
            }
        }
        Ok((events, out))
    }

    fn version(&mut self, out: &mut Vec<u8>) -> anyhow::Result<Option<usize>> {
        if self.buf.len() < 12 {
            return Ok(None);
        }
        if !self.buf.starts_with(b"RFB 003.") {
            bail!("the screen does not speak RFB");
        }
        out.extend_from_slice(b"RFB 003.008\n");
        self.stage = Stage::Security;
        Ok(Some(12))
    }

    fn security(&mut self, out: &mut Vec<u8>) -> anyhow::Result<Option<usize>> {
        let Some(&n) = self.buf.first() else { return Ok(None) };
        if n == 0 {
            let reason = self.reason(1)?.context("the screen refused")?;
            bail!("the screen refused: {reason}");
        }
        if self.buf.len() < 1 + n as usize {
            return Ok(None);
        }
        if !self.buf.get(1..=n as usize).context("the screen's security list ended early")?.contains(&1) {
            bail!("the screen wants a password, which this viewer does not have");
        }
        out.push(1);
        self.stage = Stage::SecurityResult;
        Ok(Some(1 + n as usize))
    }

    fn security_result(&mut self, out: &mut Vec<u8>) -> anyhow::Result<Option<usize>> {
        if self.buf.len() < 4 {
            return Ok(None);
        }
        if !self.buf.starts_with(&[0, 0, 0, 0]) {
            let reason = self.reason(4)?.unwrap_or_default();
            bail!("the screen refused: {reason}");
        }
        // Shared: the person's other windows, and the bot's own view, stay connected.
        out.push(1);
        self.stage = Stage::ServerInit;
        Ok(Some(4))
    }

    /// A length-prefixed reason at `at`, once all of it is there.
    fn reason(&self, at: usize) -> anyhow::Result<Option<String>> {
        if self.buf.len() < at + 4 {
            return Ok(None);
        }
        let n = u32_at(&self.buf, at)? as usize;
        let Some(text) = self.buf.get(at + 4..at + 4 + n) else { return Ok(None) };
        Ok(Some(String::from_utf8_lossy(text).into_owned()))
    }

    fn server_init(&mut self, events: &mut Vec<Event>, out: &mut Vec<u8>) -> anyhow::Result<Option<usize>> {
        if self.buf.len() < 24 {
            return Ok(None);
        }
        let name_len = u32_at(&self.buf, 20)? as usize;
        if name_len > 1 << 16 {
            bail!("the screen's name is too long");
        }
        let Some(name) = self.buf.get(24..24 + name_len) else { return Ok(None) };
        let name = String::from_utf8_lossy(name).into_owned();
        let (width, height) = (u16_at(&self.buf, 0)? as u32, u16_at(&self.buf, 2)? as u32);
        check_size(width, height)?;
        self.frame.resize(width, height);
        out.extend_from_slice(&set_pixel_format());
        out.extend_from_slice(&encodings(false));
        out.extend_from_slice(&update_request(false, 0, 0, width as u16, height as u16));
        events.push(Event::Ready { width, height, name });
        self.stage = Stage::Normal;
        Ok(Some(24 + name_len))
    }

    fn message(&mut self, events: &mut Vec<Event>, out: &mut Vec<u8>) -> anyhow::Result<Option<usize>> {
        let Some(&kind) = self.buf.first() else { return Ok(None) };
        match kind {
            0 => self.update(events, out),
            1 => {
                if self.buf.len() < 6 {
                    return Ok(None);
                }
                let n = 6 + 6 * u16_at(&self.buf, 4)? as usize;
                Ok((self.buf.len() >= n).then_some(n))
            }
            2 => {
                events.push(Event::Bell);
                Ok(Some(1))
            }
            3 => {
                if self.buf.len() < 8 {
                    return Ok(None);
                }
                let n = u32_at(&self.buf, 4)? as usize;
                if n > 1 << 20 {
                    bail!("the clipboard sent is too large");
                }
                let Some(text) = self.buf.get(8..8 + n) else { return Ok(None) };
                // Latin-1, as RFB has it.
                events.push(Event::Clipboard(text.iter().map(|&b| b as char).collect()));
                Ok(Some(8 + n))
            }
            150 => Ok(Some(1)),
            248 => {
                let Some(&len) = self.buf.get(8) else { return Ok(None) };
                let n = 9 + len as usize;
                Ok((self.buf.len() >= n).then_some(n))
            }
            other => bail!("the screen sent message type {other}, which this viewer does not know"),
        }
    }

    /// A framebuffer update, drawn once all of it is there.
    fn update(&mut self, events: &mut Vec<Event>, out: &mut Vec<u8>) -> anyhow::Result<Option<usize>> {
        let Some(total) = self.update_length()? else { return Ok(None) };
        let rects = u16_at(&self.buf, 2)?;
        let mut at = 4;
        let data = std::mem::take(&mut self.buf);
        // An update with only the pointer's picture leaves the screen as it was, so the screen is not told again.
        let mut drew = false;
        let result = (|| {
            for _ in 0..rects {
                let (x, y, w, h) = (u16_at(&data, at)? as u32, u16_at(&data, at + 2)? as u32, u16_at(&data, at + 4)? as u32, u16_at(&data, at + 6)? as u32);
                let encoding = i32_at(&data, at + 8)?;
                at += 12;
                drew |= encoding != CURSOR;
                match encoding {
                    RAW => {
                        let n = w as usize * h as usize * 4;
                        for (i, px) in data.get(at..at + n).context(SHORT_UPDATE)?.chunks_exact(4).enumerate() {
                            let i = i as u32;
                            if let [b, g, r, _] = px {
                                self.frame.put(x + i % w, y + i / w, [*r, *g, *b]);
                            }
                        }
                        at += n;
                    }
                    COPY_RECT => {
                        self.frame.copy(u16_at(&data, at)? as u32, u16_at(&data, at + 2)? as u32, x, y, w, h);
                        at += 4;
                    }
                    ZRLE => {
                        let n = u32_at(&data, at)? as usize;
                        self.zrle(data.get(at + 4..at + 4 + n).context(SHORT_UPDATE)?, x, y, w, h)?;
                        at += 4 + n;
                    }
                    DESKTOP_SIZE => {
                        check_size(w, h)?;
                        self.frame.resize(w, h);
                        events.push(Event::Resized { width: w, height: h });
                    }
                    CURSOR => {
                        let (pixels, mask) = pointer_lengths(w as usize, h as usize);
                        events.push(Event::Pointer(pointer_shape(data.get(at..at + pixels + mask).context(SHORT_UPDATE)?, (x, y), w, h)));
                        at += pixels + mask;
                    }
                    other => bail!("the screen used encoding {other}, which was not asked for"),
                }
            }
            anyhow::Ok(())
        })();
        self.buf = data;
        result?;
        if drew {
            events.push(Event::Drawn);
        }
        out.extend_from_slice(&update_request(true, 0, 0, self.frame.width as u16, self.frame.height as u16));
        Ok(Some(total))
    }

    /// The whole length of the update at the front, once its every rectangle can be measured.
    fn update_length(&self) -> anyhow::Result<Option<usize>> {
        let b = &self.buf;
        if b.len() < 4 {
            return Ok(None);
        }
        let mut at = 4;
        for _ in 0..u16_at(b, 2)? {
            if b.len() < at + 12 {
                return Ok(None);
            }
            let (w, h) = (u16_at(b, at + 4)? as usize, u16_at(b, at + 6)? as usize);
            check_size(w as u32, h as u32)?;
            let encoding = i32_at(b, at + 8)?;
            at += 12;
            at += match encoding {
                RAW => w * h * 4,
                COPY_RECT => 4,
                DESKTOP_SIZE => 0,
                CURSOR => {
                    if w as u32 > MAX_POINTER_SIDE || h as u32 > MAX_POINTER_SIDE {
                        bail!("the pointer is said to be {w}x{h}, larger than a pointer can be");
                    }
                    let (pixels, mask) = pointer_lengths(w, h);
                    pixels + mask
                }
                ZRLE => {
                    if b.len() < at + 4 {
                        return Ok(None);
                    }
                    let n = u32_at(b, at)? as usize;
                    if n > 64 << 20 {
                        bail!("a picture of the screen is too large");
                    }
                    4 + n
                }
                other => bail!("the screen used encoding {other}, which was not asked for"),
            };
            if at > MAX_UPDATE + 4 + 12 * usize::from(u16_at(b, 2)?) {
                bail!("an update of the screen is too large");
            }
            if b.len() < at {
                return Ok(None);
            }
        }
        Ok(Some(at))
    }

    /// ZRLE: one zlib stream for the whole connection; 64x64 tiles, each raw, solid, packed with a palette, or
    /// run-length coded. Pixels are three bytes (blue, green, red) in this pixel format.
    fn zrle(&mut self, compressed: &[u8], x: u32, y: u32, w: u32, h: u32) -> anyhow::Result<()> {
        // Unpacked, a rectangle is never larger than its raw pixels plus a byte a tile; more is a stream gone wrong.
        let most = w as usize * h as usize * 4 + (1 << 20);
        let mut plain = Vec::with_capacity((compressed.len() * 4 + 1024).min(most));
        let mut input = compressed;
        loop {
            if plain.len() > most {
                bail!("a picture of the screen unpacked to more than it can hold");
            }
            if plain.capacity() - plain.len() < 64 * 1024 {
                plain.reserve(256 * 1024);
            }
            let (before, made) = (self.zlib.total_in(), plain.len());
            self.zlib.decompress_vec(input, &mut plain, flate2::FlushDecompress::Sync).context("a picture of the screen could not be unpacked")?;
            let used = (self.zlib.total_in() - before) as usize;
            if used == 0 && plain.len() == made && !input.is_empty() {
                bail!("a picture of the screen could not be unpacked");
            }
            input = input.get(used..).context("a picture of the screen could not be unpacked")?;
            if input.is_empty() && plain.capacity() > plain.len() {
                break;
            }
        }
        let mut r = Reader { b: &plain, at: 0 };
        for ty in (y..y + h).step_by(64) {
            for tx in (x..x + w).step_by(64) {
                let (tw, th) = ((x + w - tx).min(64), (y + h - ty).min(64));
                self.tile(&mut r, tx, ty, tw, th)?;
            }
        }
        Ok(())
    }

    fn tile(&mut self, r: &mut Reader, x: u32, y: u32, w: u32, h: u32) -> anyhow::Result<()> {
        let sub = r.byte()?;
        match sub {
            0 => {
                for row in 0..h {
                    for col in 0..w {
                        let px = r.pixel()?;
                        self.frame.put(x + col, y + row, px);
                    }
                }
            }
            1 => {
                let px = r.pixel()?;
                self.frame.fill(x, y, w, h, px);
            }
            2..=16 => {
                let palette: Vec<[u8; 3]> = (0..sub).map(|_| r.pixel()).collect::<anyhow::Result<_>>()?;
                let bits = match sub {
                    2 => 1,
                    3..=4 => 2,
                    _ => 4,
                };
                for row in 0..h {
                    let (mut byte, mut left) = (0u8, 0);
                    for col in 0..w {
                        if left == 0 {
                            byte = r.byte()?;
                            left = 8;
                        }
                        left -= bits;
                        let i = ((byte >> left) & ((1 << bits) - 1)) as usize;
                        self.frame.put(x + col, y + row, *palette.get(i).context("a bad palette index")?);
                    }
                }
            }
            128 | 130..=255 => {
                let palette: Vec<[u8; 3]> = if sub == 128 { vec![] } else { (0..sub - 128).map(|_| r.pixel()).collect::<anyhow::Result<_>>()? };
                let total = (w * h) as usize;
                let mut done = 0;
                while done < total {
                    let (px, run) = if sub == 128 {
                        (r.pixel()?, r.run()?)
                    } else {
                        let i = r.byte()?;
                        let px = *palette.get((i & 0x7f) as usize).context("a bad palette index")?;
                        (px, if i & 0x80 != 0 { r.run()? } else { 1 })
                    };
                    for k in done..(done + run).min(total) {
                        self.frame.put(x + k as u32 % w, y + k as u32 / w, px);
                    }
                    done += run;
                }
            }
            other => bail!("a tile of the screen used subencoding {other}"),
        }
        Ok(())
    }
}

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn byte(&mut self) -> anyhow::Result<u8> {
        let v = *self.b.get(self.at).context("a picture of the screen ended early")?;
        self.at += 1;
        Ok(v)
    }

    fn pixel(&mut self) -> anyhow::Result<[u8; 3]> {
        let (b, g, r) = (self.byte()?, self.byte()?, self.byte()?);
        Ok([r, g, b])
    }

    fn run(&mut self) -> anyhow::Result<usize> {
        let mut n = 1;
        loop {
            let b = self.byte()?;
            n += b as usize;
            if b != 255 {
                return Ok(n);
            }
        }
    }
}

/// The bytes of a pointer's picture: its pixels, four bytes each, then a mask of one bit a pixel, each row whole bytes.
fn pointer_lengths(w: usize, h: usize) -> (usize, usize) {
    (w * h * 4, w.div_ceil(8) * h)
}

/// A pointer's picture from its pixels (blue, green, red, pad in this pixel format) and mask (set where it is drawn).
fn pointer_shape(data: &[u8], hot: (u32, u32), w: u32, h: u32) -> PointerShape {
    let (pixels, _) = pointer_lengths(w as usize, h as usize);
    let (colours, mask) = data.split_at(pixels);
    let row_bytes = (w as usize).div_ceil(8);
    let mut rgba = Vec::with_capacity(pixels);
    for (i, px) in colours.chunks_exact(4).enumerate() {
        let (col, row) = (i % w as usize, i / w as usize);
        let shown = mask.get(row * row_bytes + col / 8).is_some_and(|m| m & (0x80 >> (col % 8)) != 0);
        if let [b, g, r, _] = px {
            rgba.extend_from_slice(&[*r, *g, *b, if shown { 255 } else { 0 }]);
        }
    }
    PointerShape { width: w, height: h, hot, rgba }
}

fn u16_at(b: &[u8], at: usize) -> anyhow::Result<u16> {
    let bytes = b.get(at..at + 2).and_then(|s| <[u8; 2]>::try_from(s).ok());
    Ok(u16::from_be_bytes(bytes.context("a message of the screen ended early")?))
}

fn u32_at(b: &[u8], at: usize) -> anyhow::Result<u32> {
    let bytes = b.get(at..at + 4).and_then(|s| <[u8; 4]>::try_from(s).ok());
    Ok(u32::from_be_bytes(bytes.context("a message of the screen ended early")?))
}

fn i32_at(b: &[u8], at: usize) -> anyhow::Result<i32> {
    Ok(u32_at(b, at)? as i32)
}

/// 32 bits a pixel, 24 of colour, little-endian, red at bit 16, green at 8, blue at 0.
fn set_pixel_format() -> [u8; 20] {
    [0, 0, 0, 0, 32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 16, 8, 0, 0, 0, 0]
}

/// The encodings asked of the computer: with `local_pointer`, the pointer's picture comes apart ([`Event::Pointer`])
/// and is left out of the screen, for a viewer whose own mouse drives the computer's; without it the pointer is drawn
/// into the screen, where a viewer that only watches sees it move. Sent again at any time, it changes which.
pub fn encodings(local_pointer: bool) -> Vec<u8> {
    let list: &[i32] = if local_pointer { &[ZRLE, COPY_RECT, RAW, DESKTOP_SIZE, CURSOR] } else { &[ZRLE, COPY_RECT, RAW, DESKTOP_SIZE] };
    set_encodings(list)
}

fn set_encodings(list: &[i32]) -> Vec<u8> {
    let mut out = vec![2, 0];
    out.extend_from_slice(&(list.len() as u16).to_be_bytes());
    for e in list {
        out.extend_from_slice(&e.to_be_bytes());
    }
    out
}

fn update_request(incremental: bool, x: u16, y: u16, w: u16, h: u16) -> Vec<u8> {
    let mut out = vec![3, incremental as u8];
    for v in [x, y, w, h] {
        out.extend_from_slice(&v.to_be_bytes());
    }
    out
}

/// A request for the next picture of the screen, once the last is drawn.
pub fn next_picture() -> Vec<u8> {
    vec![3, 1, 0, 0, 0, 0, 0, 0, 0, 0]
}

/// The mouse at x, y with these buttons down: bit 0 left, 1 middle, 2 right, 3 and 4 the wheel up and down, 5 and 6
/// the wheel left and right.
pub fn pointer(buttons: u8, x: u16, y: u16) -> Vec<u8> {
    let mut out = vec![5, buttons];
    out.extend_from_slice(&x.to_be_bytes());
    out.extend_from_slice(&y.to_be_bytes());
    out
}

/// A key pressed or let go, by its X keysym.
pub fn key(down: bool, keysym: u32) -> Vec<u8> {
    let mut out = vec![4, down as u8, 0, 0];
    out.extend_from_slice(&keysym.to_be_bytes());
    out
}

/// Text put on the computer's clipboard (Latin-1, as RFB has it; other characters become `?`).
pub fn clipboard(text: &str) -> Vec<u8> {
    let bytes: Vec<u8> = text.chars().map(|c| if (c as u32) < 256 { c as u8 } else { b'?' }).collect();
    let mut out = vec![6, 0, 0, 0];
    out.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
    out.extend_from_slice(&bytes);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready(width: u16, height: u16) -> Viewer {
        let mut v = Viewer::default();
        let (_, out) = v.push(b"RFB 003.008\n").unwrap();
        assert_eq!(out, b"RFB 003.008\n");
        let (_, out) = v.push(&[2, 2, 1]).unwrap();
        assert_eq!(out, [1], "no password is chosen");
        let (_, out) = v.push(&[0, 0, 0, 0]).unwrap();
        assert_eq!(out, [1], "shared");
        let mut init = vec![];
        init.extend_from_slice(&width.to_be_bytes());
        init.extend_from_slice(&height.to_be_bytes());
        init.extend_from_slice(&[32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 16, 8, 0, 0, 0, 0]);
        init.extend_from_slice(&[0, 0, 0, 4]);
        init.extend_from_slice(b"desk");
        // Split mid-way: the viewer waits for the rest.
        assert!(v.push(&init[..10]).unwrap().0.is_empty());
        let (events, out) = v.push(&init[10..]).unwrap();
        assert_eq!(events, [Event::Ready { width: width as u32, height: height as u32, name: "desk".into() }]);
        assert_eq!(out[0], 0, "the pixel format is set first");
        assert_eq!(&out[out.len() - 10..], &update_request(false, 0, 0, width, height)[..]);
        v
    }

    fn rect(x: u16, y: u16, w: u16, h: u16, encoding: i32) -> Vec<u8> {
        let mut out = vec![];
        for n in [x, y, w, h] {
            out.extend_from_slice(&n.to_be_bytes());
        }
        out.extend_from_slice(&encoding.to_be_bytes());
        out
    }

    fn rgb_at(v: &Viewer, x: u32, y: u32) -> [u8; 3] {
        let at = ((y * v.frame.width + x) * 4) as usize;
        [v.frame.rgba[at], v.frame.rgba[at + 1], v.frame.rgba[at + 2]]
    }

    #[test]
    fn a_screen_said_to_be_huge_is_refused_before_its_frame_is_made() {
        let mut v = ready(4, 2);
        let mut msg = vec![0, 0, 0, 1];
        msg.extend(rect(0, 0, 65535, 65535, DESKTOP_SIZE));
        assert!(v.push(&msg).is_err());
        let mut v = ready(4, 2);
        let mut msg = vec![0, 0, 0, 1];
        msg.extend(rect(0, 0, 60000, 60000, RAW));
        assert!(v.push(&msg).is_err(), "nor is a rectangle waited for that no screen could hold");
    }

    #[test]
    fn raw_and_copied_rectangles_are_drawn_and_the_next_update_asked_for() {
        let mut v = ready(4, 2);
        let mut msg = vec![0, 0, 0, 2];
        msg.extend(rect(0, 0, 2, 1, RAW));
        msg.extend_from_slice(&[0, 0, 255, 0, 0, 255, 0, 0]); // red, then green (blue, green, red, pad)
        msg.extend(rect(2, 1, 2, 1, COPY_RECT));
        msg.extend_from_slice(&[0, 0, 0, 0]);
        let (events, out) = v.push(&msg[..7]).unwrap();
        assert!(events.is_empty() && out.is_empty());
        let (events, out) = v.push(&msg[7..]).unwrap();
        assert_eq!(events, [Event::Drawn]);
        assert_eq!(out, update_request(true, 0, 0, 4, 2));
        assert_eq!(rgb_at(&v, 0, 0), [255, 0, 0]);
        assert_eq!(rgb_at(&v, 1, 0), [0, 255, 0]);
        assert_eq!(rgb_at(&v, 3, 1), [0, 255, 0], "copied from (0, 0)");
    }

    #[test]
    fn zrle_tiles_share_one_zlib_stream() {
        let mut v = ready(70, 2);
        let mut z = flate2::Compress::new(flate2::Compression::default(), true);
        let mut pack = |plain: &[u8]| {
            let mut out = Vec::with_capacity(plain.len() + 64);
            z.compress_vec(plain, &mut out, flate2::FlushCompress::Sync).unwrap();
            out
        };
        // Two tiles across: a solid blue one 64 wide, then a 6-wide run-length one, red for 4 then white.
        let mut plain = vec![1, 255, 0, 0];
        plain.extend_from_slice(&[130, 0, 0, 255, 255, 255, 255, 0x80, 3, 0x81, 7]);
        let first = pack(&plain);
        let mut msg = vec![0, 0, 0, 1];
        msg.extend(rect(0, 0, 70, 2, ZRLE));
        msg.extend_from_slice(&(first.len() as u32).to_be_bytes());
        msg.extend_from_slice(&first);
        let (events, _) = v.push(&msg).unwrap();
        assert_eq!(events, [Event::Drawn]);
        assert_eq!(rgb_at(&v, 10, 1), [0, 0, 255]);
        assert_eq!(rgb_at(&v, 64, 0), [255, 0, 0]);
        assert_eq!(rgb_at(&v, 67, 0), [255, 0, 0]);
        assert_eq!(rgb_at(&v, 68, 0), [255, 255, 255]);
        assert_eq!(rgb_at(&v, 69, 1), [255, 255, 255]);
        // The stream goes on in the next update: a solid green 2x2 with a packed palette.
        let second = pack(&[2, 0, 255, 0, 255, 255, 255, 0b0100_0000, 0b0000_0000]);
        let mut msg = vec![0, 0, 0, 1];
        msg.extend(rect(0, 0, 2, 2, ZRLE));
        msg.extend_from_slice(&(second.len() as u32).to_be_bytes());
        msg.extend_from_slice(&second);
        v.push(&msg).unwrap();
        assert_eq!(rgb_at(&v, 0, 0), [0, 255, 0]);
        assert_eq!(rgb_at(&v, 1, 0), [255, 255, 255]);
        assert_eq!(rgb_at(&v, 0, 1), [0, 255, 0]);
    }

    #[test]
    fn a_resize_clears_the_frame_and_other_messages_are_passed_over() {
        let mut v = ready(2, 2);
        let mut msg = vec![2]; // bell
        msg.extend_from_slice(&[3, 0, 0, 0, 0, 0, 0, 2, b'h', b'i']);
        msg.extend_from_slice(&[0, 0, 0, 1]);
        msg.extend(rect(0, 0, 8, 6, DESKTOP_SIZE));
        let (events, out) = v.push(&msg).unwrap();
        assert_eq!(events, [Event::Bell, Event::Clipboard("hi".into()), Event::Resized { width: 8, height: 6 }, Event::Drawn]);
        assert_eq!(v.frame.rgba.len(), 8 * 6 * 4);
        assert_eq!(out, update_request(true, 0, 0, 8, 6));
        assert!(v.push(&[99]).is_err());
    }

    #[test]
    fn the_pointers_picture_comes_apart_and_does_not_redraw_the_screen() {
        let mut v = ready(4, 2);
        assert_eq!(&encodings(true)[..4], &[2, 0, 0, 5]);
        assert_eq!(&encodings(true)[20..], &CURSOR.to_be_bytes());
        // A 9x2 pointer, hot spot at (1, 0): every pixel red, the mask showing the first and the ninth of the top row
        // and none of the bottom one, each mask row two bytes.
        let mut msg = vec![0, 0, 0, 1];
        msg.extend(rect(1, 0, 9, 2, CURSOR));
        for _ in 0..18 {
            msg.extend_from_slice(&[0, 0, 255, 0]);
        }
        msg.extend_from_slice(&[0b1000_0000, 0b1000_0000, 0, 0]);
        let (events, out) = v.push(&msg[..20]).unwrap();
        assert!(events.is_empty() && out.is_empty(), "the viewer waits for the whole picture");
        let (events, out) = v.push(&msg[20..]).unwrap();
        let [Event::Pointer(shape)] = &events[..] else { panic!("{events:?}") };
        assert_eq!((shape.width, shape.height, shape.hot), (9, 2, (1, 0)));
        assert_eq!(&shape.rgba[..4], &[255, 0, 0, 255]);
        assert_eq!(shape.rgba[4 + 3], 0, "the second pixel is masked out");
        assert_eq!(&shape.rgba[8 * 4..9 * 4], &[255, 0, 0, 255]);
        assert!(shape.rgba[9 * 4..].chunks_exact(4).all(|px| px[3] == 0));
        assert_eq!(out, update_request(true, 0, 0, 4, 2), "the next update is still asked for");
        let mut msg = vec![0, 0, 0, 1];
        msg.extend(rect(0, 0, 300, 300, CURSOR));
        assert!(v.push(&msg).is_err(), "a pointer no screen shows is refused before it is waited for");
    }

    #[test]
    fn a_screen_that_wants_a_password_is_refused() {
        let mut v = Viewer::default();
        v.push(b"RFB 003.008\n").unwrap();
        assert!(v.push(&[1, 2]).is_err());
        assert_eq!(pointer(1, 300, 2), [5, 1, 1, 44, 0, 2]);
        assert_eq!(key(true, 0xff0d), [4, 1, 0, 0, 0, 0, 0xff, 0x0d]);
    }
}
