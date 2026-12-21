//! The tools of a computer with the desktop: the bot looks at the screen and uses the mouse and keyboard, as a person
//! would, and leaves long commands running in the background. Every step waits while the owner has control; a step
//! that touches the screen and had to wait is not carried out, since the place it was aimed at was chosen on a screen
//! that may be gone, and the bot is shown the screen as it is now instead.

use super::*;
use crate::mcp::{Caller, Tool};
use protocol::computer::{SCREEN_HEIGHT, SCREEN_WIDTH};
use serde_json::{Value, json};

/// The screen is given this long to redraw after a step before the bot looks at it.
const SETTLE: Duration = Duration::from_millis(600);
/// The longest a command left in the background keeps the computer awake.
const BACKGROUND_MAX: Duration = Duration::from_secs(2 * 60 * 60);
/// The largest picture of the screen taken.
const SHOT_MAX: usize = 20 << 20;
/// Screens in a row with nothing new before the bot is stopped using the screen in this chat.
pub const STUCK_AFTER: u32 = 40;

const MODIFIERS: [&str; 4] = ["shift", "ctrl", "alt", "super"];

pub fn tools() -> Vec<Tool> {
    let x = json!({ "type": "integer", "minimum": 0, "maximum": SCREEN_WIDTH - 1, "description": "Pixels from the screen's left edge." });
    let y = json!({ "type": "integer", "minimum": 0, "maximum": SCREEN_HEIGHT - 1, "description": "Pixels from the screen's top edge." });
    let modifiers = json!({ "type": "array", "items": { "enum": MODIFIERS }, "maxItems": 4, "description": "Keys held during the action: shift, ctrl, alt, super; e.g. [\"shift\"] to extend a selection." });
    vec![
        Tool {
            name: "computer_screenshot",
            description: "Look at your computer's screen: a Linux desktop of your own with a browser (Google Chrome, which is also \
                          what your browser_* tools drive), a terminal and a file manager. Returns a picture of \
                          the whole screen. The person can watch this screen and take it over; while they have it, your steps on \
                          the computer wait.",
            input_schema: json!({ "type": "object", "properties": {} }),
        },
        Tool {
            name: "computer_click",
            description: "Click on your computer's screen at x, y (pixels, from the last screenshot). Returns the screen afterwards.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "x": x, "y": y,
                    "button": { "enum": ["left", "right", "middle"], "description": "left" },
                    "count": { "type": "integer", "minimum": 1, "maximum": 3, "description": "2 for a double click (1)." },
                    "modifiers": modifiers
                },
                "required": ["x", "y"]
            }),
        },
        Tool {
            name: "computer_type",
            description: "Type text on your computer's keyboard into whatever has the focus. Returns the screen afterwards.",
            input_schema: json!({ "type": "object", "properties": { "text": { "type": "string", "maxLength": 5000 } }, "required": ["text"] }),
        },
        Tool {
            name: "computer_key",
            description: "Press keys on your computer's keyboard: xdotool key names joined by +, several separated by spaces \
                          (Return, ctrl+s, alt+Tab, ctrl+l BackSpace). Returns the screen afterwards.",
            input_schema: json!({ "type": "object", "properties": { "keys": { "type": "string", "maxLength": 100 } }, "required": ["keys"] }),
        },
        Tool {
            name: "computer_scroll",
            description: "Scroll the mouse wheel over x, y on your computer's screen. Returns the screen afterwards.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "x": x, "y": y,
                    "direction": { "enum": ["up", "down", "left", "right"] },
                    "amount": { "type": "integer", "minimum": 1, "maximum": 30, "description": "Notches of the wheel (3)." }
                },
                "required": ["x", "y", "direction"]
            }),
        },
        Tool {
            name: "computer_drag",
            description: "Press the left button at one place on your computer's screen, move to another and let go. Returns the \
                          screen afterwards.",
            input_schema: json!({
                "type": "object",
                "properties": { "from_x": x, "from_y": y, "to_x": x, "to_y": y, "modifiers": modifiers },
                "required": ["from_x", "from_y", "to_x", "to_y"]
            }),
        },
        Tool {
            name: "computer_job",
            description: "How a command that computer_run left in the background is doing: running or its exit code, and the end \
                          of its output. Waits up to wait_s seconds for it to end.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "id": { "type": "string" },
                    "wait_s": { "type": "integer", "minimum": 0, "maximum": 60, "description": "Seconds to wait for it to end (0)." }
                },
                "required": ["id"]
            }),
        },
    ]
}

/// Whether the tool answers with a picture of the screen.
pub fn shows_screen(name: &str) -> bool {
    matches!(name, "computer_screenshot" | "computer_click" | "computer_type" | "computer_key" | "computer_scroll" | "computer_drag")
}

/// Whether the bot's computer is made from the server's desktop image (an image the owner chose has no screen).
pub fn desktop_wanted(bot: &protocol::Bot) -> bool {
    bot.computer_image.as_deref().is_none_or(|i| i.trim().is_empty() || i == image::TAG.as_str())
}

fn coord(args: &Value, key: &str, max: u32) -> anyhow::Result<u32> {
    let v = args[key].as_u64().with_context(|| format!("{key} is needed"))?;
    if v >= max as u64 {
        bail!("{key} must be below {max}: the screen is {SCREEN_WIDTH}x{SCREEN_HEIGHT} pixels.");
    }
    Ok(v as u32)
}

fn modifiers(args: &Value) -> anyhow::Result<Vec<&'static str>> {
    let mut keys = vec![];
    for m in args["modifiers"].as_array().into_iter().flatten() {
        let name = m.as_str().unwrap_or("");
        let key = MODIFIERS.iter().find(|k| **k == name).with_context(|| format!("{name:?} is not a modifier; use shift, ctrl, alt or super."))?;
        if !keys.contains(key) {
            keys.push(*key);
        }
    }
    Ok(keys)
}

/// Holds the modifiers down around `steps`: each key pressed first and let go after.
fn held(mods: &[&str], steps: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = mods.iter().flat_map(|k| ["keydown".to_owned(), (*k).to_owned()]).collect();
    out.extend(steps);
    out.extend(mods.iter().flat_map(|k| ["keyup".to_owned(), (*k).to_owned()]));
    out
}

/// The xdotool arguments (chained commands) for a step; none for only looking. Passed to docker as a list, never
/// through a shell.
pub(crate) fn xdotool(name: &str, args: &Value) -> anyhow::Result<Option<Vec<String>>> {
    let s = |v: u32| v.to_string();
    Ok(Some(match name {
        "computer_screenshot" => return Ok(None),
        "computer_click" => {
            let (x, y) = (coord(args, "x", SCREEN_WIDTH)?, coord(args, "y", SCREEN_HEIGHT)?);
            let button = match args["button"].as_str().unwrap_or("left") {
                "left" => "1",
                "middle" => "2",
                "right" => "3",
                other => bail!("{other:?} is not a mouse button; use left, right or middle."),
            };
            let count = args["count"].as_u64().unwrap_or(1).clamp(1, 3) as u32;
            held(&modifiers(args)?, vec!["mousemove".into(), s(x), s(y), "click".into(), "--repeat".into(), s(count), button.into()])
        }
        "computer_type" => {
            let text = args["text"].as_str().context("text is needed")?;
            if text.is_empty() || text.chars().count() > 5000 || text.contains('\0') {
                bail!("text must be 1 to 5000 characters, with no NUL.");
            }
            vec!["type".into(), "--delay".into(), "12".into(), "--".into(), text.into()]
        }
        "computer_key" => {
            let keys = args["keys"].as_str().context("keys is needed")?.trim();
            if keys.is_empty() || keys.len() > 100 || !keys.chars().all(|c| c.is_ascii_alphanumeric() || "_+ -".contains(c)) {
                bail!("keys are xdotool key names joined by +, like Return, ctrl+s or alt+Tab.");
            }
            let mut out = vec!["key".to_owned(), "--".to_owned()];
            out.extend(keys.split_whitespace().map(str::to_owned));
            out
        }
        "computer_scroll" => {
            let (x, y) = (coord(args, "x", SCREEN_WIDTH)?, coord(args, "y", SCREEN_HEIGHT)?);
            let button = match args["direction"].as_str().unwrap_or("") {
                "up" => "4",
                "down" => "5",
                "left" => "6",
                "right" => "7",
                other => bail!("{other:?} is not a direction; use up, down, left or right."),
            };
            let amount = args["amount"].as_u64().unwrap_or(3).clamp(1, 30) as u32;
            vec!["mousemove".into(), s(x), s(y), "click".into(), "--repeat".into(), s(amount), button.into()]
        }
        "computer_drag" => {
            let (fx, fy) = (coord(args, "from_x", SCREEN_WIDTH)?, coord(args, "from_y", SCREEN_HEIGHT)?);
            let (tx, ty) = (coord(args, "to_x", SCREEN_WIDTH)?, coord(args, "to_y", SCREEN_HEIGHT)?);
            held(
                &modifiers(args)?,
                vec!["mousemove".into(), s(fx), s(fy), "mousedown".into(), "1".into(), "mousemove".into(), s(tx), s(ty), "mouseup".into(), "1".into()],
            )
        }
        other => bail!("unknown tool {other}"),
    }))
}

/// Runs a screen tool: the step, then a picture of the screen, with the words the bot reads beside it.
pub async fn call(app: &App, caller: &Caller, name: &str, args: &Value) -> anyhow::Result<(String, Vec<u8>)> {
    let bot = caller.bot.as_str();
    let step = xdotool(name, args)?;
    if app.computers.stuck(&caller.chat) {
        bail!("{}", stuck_words());
    }
    let mut waited = app.computers.wait_hand_back(app, bot).await?;
    if let Some(step) = step.as_ref().filter(|_| !waited) {
        let mods = modifiers(args).unwrap_or_default();
        let ran = app
            .computers
            .in_container_unless_taken(app, bot, |bin, container| {
                let mut all = vec!["exec".to_owned(), container.to_owned(), "xdotool".to_owned()];
                all.extend(step.iter().cloned());
                let refs: Vec<&str> = all.iter().map(String::as_str).collect();
                Run::new(bin, &refs, QUICK)
            })
            .await?;
        match ran {
            // The person took control after the first look and has handed it back since.
            None => waited = true,
            Some(out) if !out.ok() => {
                // A step that failed halfway may have left its modifier keys held down, which would change every
                // later one.
                if !mods.is_empty() {
                    let _ = app
                        .computers
                        .in_container(app, bot, |bin, container| {
                            let mut all = vec!["exec", container, "xdotool", "keyup"];
                            all.extend(mods.iter().copied());
                            Run::new(bin, &all, QUICK)
                        })
                        .await;
                }
                no_screen(app, bot)?;
                bail!("The step failed: {}", brief(&out.stderr.text()));
            }
            Some(_) => tokio::time::sleep(SETTLE).await,
        }
    }
    let mut said = vec![];
    if waited {
        said.push("The person had control of your computer and has handed it back; they may have closed or moved things.");
        if step.is_some() {
            said.push("Your step was not done, since it was aimed at the screen before; here is the screen as it is now.");
        }
    }
    let png = look(app, bot).await?;
    if app.computers.seen_screen(&caller.chat, &png) {
        bail!("{}", stuck_words());
    }
    let mut text = said.join(" ");
    if !text.is_empty() {
        text.push_str("\n\n");
    }
    text.push_str(&format!("The screen ({SCREEN_WIDTH}x{SCREEN_HEIGHT} pixels)."));
    Ok((text, png))
}

/// What a bot that keeps seeing the same screens is told: the server's own words.
fn stuck_words() -> String {
    format!(
        "You have looked at the screen {STUCK_AFTER} times in a row without anything new on it, so you are stopped using the \
         screen in this chat. Tell the person what blocks you and what you tried; commands still run."
    )
}

/// Fails with plain words when the computer turned out to have no screen.
fn no_screen(app: &App, bot: &str) -> anyhow::Result<()> {
    if app.computers.with_desk(bot, |d| d.desktop == Some(false)) {
        bail!("Your computer has no screen: it is made from an image of the owner's choosing, not the server's desktop.");
    }
    Ok(())
}

/// A picture of the whole screen, as PNG.
async fn look(app: &App, bot: &str) -> anyhow::Result<Vec<u8>> {
    let out = app
        .computers
        .in_container(app, bot, |bin, container| {
            let mut run = Run::new(bin, &["exec", container, "orb-shot"], QUICK);
            run.out = Keep::Head(SHOT_MAX);
            run
        })
        .await?;
    if !out.ok() {
        no_screen(app, bot)?;
        bail!("The screen could not be pictured: {}", brief(&out.stderr.text()));
    }
    if !out.stdout.bytes.starts_with(b"\x89PNG") {
        bail!("The screen could not be pictured.");
    }
    Ok(out.stdout.bytes)
}

fn valid_job(id: &str) -> bool {
    (1..=40).contains(&id.len()) && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// A name for a job no other has.
pub(super) fn job_id() -> String {
    crate::new_id().chars().filter(char::is_ascii_alphanumeric).take(12).collect()
}

/// The end of a job's error output, which `orb-job` does not tell: a command that outran its time keeps it in a file
/// of its own.
const JOB_ERRORS: &str = r#"tail -c 4000 "/root/.orb-jobs/$1.err" 2>/dev/null"#;

/// Starts a command in the background on the desktop.
pub async fn start_job(app: &App, bot: &str, command: &str) -> anyhow::Result<String> {
    let id = job_id();
    let out = app.computers.in_container(app, bot, |bin, container| Run::new(bin, &["exec", container, "orb-job", "start", &id, command], QUICK)).await?;
    if !out.ok() {
        no_screen(app, bot)?;
        bail!("The command could not be started: {}", brief(&out.stderr.text()));
    }
    app.computers.keep_awake(bot, &id, BACKGROUND_MAX);
    Ok(format!("Started in the background as job {id}. Check it with computer_job; its output is in /root/.orb-jobs/{id}.log."))
}

/// How a background command is doing, waiting up to `wait_s` for it to end.
pub async fn job_status(app: &App, bot: &str, args: &Value) -> anyhow::Result<String> {
    let id = args["id"].as_str().context("id is needed")?;
    if !valid_job(id) {
        bail!("{id:?} is not a job id.");
    }
    let end = Instant::now() + Duration::from_secs(args["wait_s"].as_u64().unwrap_or(0).min(60));
    loop {
        let out = app.computers.in_container(app, bot, |bin, container| Run::new(bin, &["exec", container, "orb-job", "status", id], QUICK)).await?;
        if out.code == Some(3) {
            bail!("There is no job {id}.");
        }
        if !out.ok() {
            no_screen(app, bot)?;
            bail!("The job could not be read: {}", brief(&out.stderr.text()));
        }
        let text = out.stdout.text();
        let (first, rest) = text.split_once('\n').unwrap_or((text.as_str(), ""));
        let running = first.starts_with("running");
        if !running || Instant::now() >= end {
            if !running {
                app.computers.keep_awake(bot, id, Duration::ZERO);
            }
            let head = match first.split_once(' ') {
                Some(("running", secs)) => format!("Still running, for {secs} seconds."),
                Some(("exit", code)) => format!("exit code: {code}"),
                _ => first.to_owned(),
            };
            let rest = rest.trim_end();
            let errors = app.computers.in_container(app, bot, |bin, container| Run::new(bin, &["exec", container, "sh", "-c", JOB_ERRORS, "sh", id], QUICK)).await?.stdout.text();
            let errors = if errors.trim().is_empty() { String::new() } else { format!("\nerror output (its end):\n{}", errors.trim_end()) };
            return Ok(format!("{head}\noutput (its end):\n{}{errors}", if rest.is_empty() { "(empty)" } else { rest }));
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

// ---- Going round in circles ---------------------------------------------------------------------------------------

/// The size a screen is shrunk to before two are compared: a word typed still shows, a clock's minute does not.
const PRINT_W: usize = 160;
const PRINT_H: usize = 90;
/// How far a cell's grey must move to count as changed, and how many must change for a screen to count as new.
const CELL_CHANGE: i16 = 32;
const CELLS_NEW: usize = 5;
/// The screens remembered: going back and forth between a few of them is no progress either.
const REMEMBERED: usize = 8;
/// A chat whose bot has not looked for this long starts counting afresh.
const FORGET: Duration = Duration::from_secs(15 * 60);

/// The screens one chat's bot has looked at lately.
#[derive(Default)]
pub struct ScreenWatch {
    seen: Vec<Vec<u8>>,
    same: u32,
    last: Option<Instant>,
}

impl ScreenWatch {
    /// Takes one screen the bot was shown; true when it is now stopped.
    fn see(&mut self, print: Vec<u8>) -> bool {
        if self.last.is_some_and(|t| t.elapsed() >= FORGET) {
            *self = ScreenWatch::default();
        }
        self.last = Some(Instant::now());
        if self.seen.iter().any(|s| near(s, &print)) {
            self.same += 1;
        } else {
            self.same = 0;
            self.seen.push(print);
            if self.seen.len() > REMEMBERED {
                self.seen.remove(0);
            }
        }
        self.same >= STUCK_AFTER
    }

    fn stuck(&self) -> bool {
        self.same >= STUCK_AFTER && self.last.is_some_and(|t| t.elapsed() < FORGET)
    }
}

impl Computers {
    pub(super) fn stuck(&self, chat: &str) -> bool {
        self.watches.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(chat).is_some_and(ScreenWatch::stuck)
    }

    /// Notes a screen a chat's bot was shown; true when the bot is now stopped using the screen. A picture that
    /// cannot be read is not counted.
    pub(super) fn seen_screen(&self, chat: &str, png: &[u8]) -> bool {
        let Some(print) = fingerprint(png) else { return false };
        let mut watches = self.watches.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        // Chats whose bot has not looked for a while start afresh anyway; keeping them would only grow the map.
        watches.retain(|c, w| c == chat || w.last.is_some_and(|t| t.elapsed() < FORGET));
        watches.entry(chat.to_owned()).or_default().see(print)
    }
}

fn near(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).filter(|(x, y)| (**x as i16 - **y as i16).abs() > CELL_CHANGE).count() < CELLS_NEW
}

/// The screen shrunk to `PRINT_W`x`PRINT_H` greys, each the average of the pixels it covers.
fn fingerprint(png: &[u8]) -> Option<Vec<u8>> {
    let mut decoder = ::png::Decoder::new(std::io::Cursor::new(png));
    decoder.set_transformations(::png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let channels = info.color_type.samples();
    let (w, h) = (info.width as usize, info.height as usize);
    if w < PRINT_W || h < PRINT_H {
        return None;
    }
    let mut sums = vec![0u32; PRINT_W * PRINT_H];
    let mut counts = vec![0u32; PRINT_W * PRINT_H];
    for y in 0..h {
        let row = buf.get(y * info.line_size..)?;
        let cy = y * PRINT_H / h;
        for x in 0..w {
            let p = row.get(x * channels..)?;
            let grey = match p {
                [r, g, b, ..] if channels >= 3 => (*r as u32 * 3 + *g as u32 * 6 + *b as u32) / 10,
                [v, ..] if channels < 3 => *v as u32,
                _ => return None,
            };
            let cell = cy * PRINT_W + x * PRINT_W / w;
            *sums.get_mut(cell)? += grey;
            *counts.get_mut(cell)? += 1;
        }
    }
    Some(sums.iter().zip(&counts).map(|(s, c)| (s / (*c).max(1)) as u8).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_become_xdotool_commands_with_modifiers_held_around_them() {
        let click = xdotool("computer_click", &json!({ "x": 10, "y": 20, "button": "right", "count": 2, "modifiers": ["shift", "shift", "ctrl"] })).unwrap().unwrap();
        assert_eq!(click.join(" "), "keydown shift keydown ctrl mousemove 10 20 click --repeat 2 3 keyup shift keyup ctrl");
        let scroll = xdotool("computer_scroll", &json!({ "x": 1, "y": 2, "direction": "down" })).unwrap().unwrap();
        assert_eq!(scroll.join(" "), "mousemove 1 2 click --repeat 3 5");
        let key = xdotool("computer_key", &json!({ "keys": " ctrl+l  BackSpace " })).unwrap().unwrap();
        assert_eq!(key, ["key", "--", "ctrl+l", "BackSpace"]);
        assert_eq!(xdotool("computer_type", &json!({ "text": "-x" })).unwrap().unwrap(), ["type", "--delay", "12", "--", "-x"]);
        assert!(xdotool("computer_screenshot", &json!({})).unwrap().is_none());
    }

    #[test]
    fn steps_off_the_screen_or_with_odd_keys_are_refused() {
        assert!(xdotool("computer_click", &json!({ "x": SCREEN_WIDTH, "y": 0 })).is_err());
        assert!(xdotool("computer_click", &json!({ "x": 0, "y": 0, "modifiers": ["meta"] })).is_err());
        assert!(xdotool("computer_key", &json!({ "keys": "ctrl+s; rm -rf" })).is_err());
        assert!(xdotool("computer_type", &json!({ "text": "" })).is_err());
        assert!(!valid_job("../x") && valid_job("abc123"));
    }

    fn png_of(w: u32, h: u32, grey: impl Fn(u32, u32) -> u8) -> Vec<u8> {
        let mut out = vec![];
        let mut enc = ::png::Encoder::new(&mut out, w, h);
        enc.set_color(::png::ColorType::Grayscale);
        let mut writer = enc.write_header().unwrap();
        let data: Vec<u8> = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| grey(x, y)).collect();
        writer.write_image_data(&data).unwrap();
        drop(writer);
        out
    }

    #[test]
    fn a_bot_seeing_nothing_new_is_stopped_and_new_screens_reset_the_count() {
        let blank = fingerprint(&png_of(320, 180, |_, _| 0)).unwrap();
        let other = fingerprint(&png_of(320, 180, |x, _| if x < 160 { 255 } else { 0 })).unwrap();
        let mut watch = ScreenWatch::default();
        assert!(!watch.see(blank.clone()));
        for _ in 1..STUCK_AFTER {
            assert!(!watch.see(blank.clone()));
        }
        assert!(!watch.see(other.clone()), "a new screen starts the count again");
        for _ in 0..STUCK_AFTER - 1 {
            assert!(!watch.see(blank.clone()));
        }
        assert!(watch.see(other));
        assert!(watch.stuck());
    }
}
