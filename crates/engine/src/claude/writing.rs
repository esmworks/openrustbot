//! The file a Claude bot is writing, while it writes it. A long file takes the model a minute or more, and the chat showed
//! only that a step ran: whether it wrote the right thing was seen once all of it was done. The CLI streams a call's input
//! as the model gives it, a piece of JSON at a time that is no whole JSON until the end, so the path and the text are read
//! out of it letter by letter.

use crate::Event;
use serde_json::Value;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// How often what is written is told: often enough to follow, without a message for every few letters.
const EVERY: Duration = Duration::from_millis(200);
/// The last lines told, and the most letters of each.
const LINES: usize = 12;
const WIDTH: usize = 200;
/// The most of a path or a name that is kept.
const SHORT: usize = 4096;

/// The step of the main conversation whose input comes now, when it writes a file.
#[derive(Default)]
pub(super) struct Writing(Option<Step>);

struct Step {
    id: String,
    input: Input,
    /// When it was last told, and whether more was written since.
    told: Option<Instant>,
    more: bool,
}

impl Writing {
    /// Reads one event of the stream; gives how far the file is when that is to be told.
    pub(super) fn heard(&mut self, e: &Value) -> Option<Event> {
        match e["type"].as_str()? {
            "content_block_start" => {
                let block = &e["content_block"];
                let writes = block["type"] == "tool_use" && matches!(block["name"].as_str(), Some("Write" | "Edit" | "MultiEdit" | "NotebookEdit"));
                self.0 = writes.then(|| Step { id: block["id"].as_str().unwrap_or_default().to_owned(), input: Input::default(), told: None, more: false });
                None
            }
            "content_block_delta" => {
                let step = self.0.as_mut()?;
                let piece = e.pointer("/delta/partial_json").and_then(Value::as_str)?;
                piece.chars().for_each(|c| step.input.take(c));
                step.more = true;
                if step.told.is_some_and(|t| t.elapsed() < EVERY) { None } else { step.tell() }
            }
            // The last words, which may have come right after what was told.
            "content_block_stop" => self.0.take().filter(|s| s.more)?.tell(),
            _ => None,
        }
    }
}

impl Step {
    fn tell(&mut self) -> Option<Event> {
        let (path, text) = (&self.input.path, &self.input.text);
        if path.is_empty() || text.count == 0 {
            return None;
        }
        self.told = Some(Instant::now());
        self.more = false;
        Some(Event::Writing { id: self.id.clone(), path: path.clone(), lines: text.count, text: Vec::from_iter(text.last.iter().map(String::as_str)).join("\n") })
    }
}

/// What a text in the input is.
#[derive(Clone, Copy, Default, PartialEq)]
enum Kind {
    /// The name of what follows it.
    #[default]
    Name,
    Path,
    /// What is written into the file.
    Text,
    /// Anything else, as the words an edit replaces.
    Other,
}

/// Where in an escaped letter (`\n`, `\u00e7`) the reading is.
#[derive(Default)]
enum Escape {
    #[default]
    None,
    Begun,
    /// The number read so far, and how many of its four digits are to come.
    Number(u32, u8),
}

/// A call's input, read as it comes.
#[derive(Default)]
struct Input {
    path: String,
    text: Written,
    /// Inside quotes, in a text of this kind.
    quoted: Option<Kind>,
    /// The next text is a value: a colon came before it.
    value: bool,
    name: String,
    escape: Escape,
    /// The first half of a letter JSON writes as two numbers, as an emoji.
    half: Option<u32>,
    /// The path as far as it came; it counts once it is whole, as half of one names another file.
    path_so_far: String,
}

impl Input {
    fn take(&mut self, c: char) {
        let Some(kind) = self.quoted else {
            match c {
                '"' => self.open(),
                ':' => self.value = true,
                ',' | '{' | '[' => self.value = false,
                _ => {}
            }
            return;
        };
        match (&mut self.escape, c) {
            (Escape::None, '\\') => self.escape = Escape::Begun,
            (Escape::None, '"') => {
                self.quoted = None;
                self.value = false;
                if kind == Kind::Path {
                    self.path = std::mem::take(&mut self.path_so_far);
                }
            }
            (Escape::None, c) => self.put(kind, c),
            (Escape::Begun, 'u') => self.escape = Escape::Number(0, 4),
            (Escape::Begun, c) => {
                self.escape = Escape::None;
                match c {
                    'n' => self.put(kind, '\n'),
                    't' => self.put(kind, '\t'),
                    'r' | 'b' | 'f' => {}
                    c => self.put(kind, c),
                }
            }
            (Escape::Number(so_far, left), c) => {
                let number = *so_far * 16 + c.to_digit(16).unwrap_or(0);
                if *left > 1 {
                    self.escape = Escape::Number(number, *left - 1);
                    return;
                }
                self.escape = Escape::None;
                let whole = match (self.half.take(), number) {
                    (_, 0xD800..=0xDBFF) => {
                        self.half = Some(number);
                        return;
                    }
                    (Some(first), 0xDC00..=0xDFFF) => 0x10000 + ((first - 0xD800) << 10) + (number - 0xDC00),
                    _ => number,
                };
                self.put(kind, char::from_u32(whole).unwrap_or(char::REPLACEMENT_CHARACTER));
            }
        }
    }

    fn open(&mut self) {
        let kind = match (self.value, self.name.as_str()) {
            (false, _) => Kind::Name,
            (true, "file_path" | "notebook_path") => Kind::Path,
            (true, "content" | "new_string" | "new_source") => Kind::Text,
            _ => Kind::Other,
        };
        match kind {
            Kind::Name => self.name.clear(),
            Kind::Path => self.path_so_far.clear(),
            // The next of several edits starts on a line of its own.
            Kind::Text => self.text.new_line = self.text.count > 0,
            Kind::Other => {}
        }
        self.quoted = Some(kind);
    }

    fn put(&mut self, kind: Kind, c: char) {
        match kind {
            Kind::Name if self.name.len() < SHORT => self.name.push(c),
            Kind::Path if self.path_so_far.len() < SHORT => self.path_so_far.push(c),
            Kind::Text => self.text.put(c),
            _ => {}
        }
    }
}

/// The text written so far: how many lines, and the last of them.
#[derive(Default)]
struct Written {
    count: u32,
    last: VecDeque<String>,
    /// The next letter begins a line. A text that ends with a line break has no empty line after it.
    new_line: bool,
}

impl Written {
    fn put(&mut self, c: char) {
        if self.new_line || self.last.is_empty() {
            self.new_line = false;
            self.count = self.count.saturating_add(1);
            if self.last.len() == LINES {
                self.last.pop_front();
            }
            self.last.push_back(String::new());
        }
        if c == '\n' {
            self.new_line = true;
        } else if let Some(line) = self.last.back_mut().filter(|l| l.len() < WIDTH) {
            line.push(c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// What is told of a call whose input comes in pieces of `size` letters, waiting `EVERY` out before none of them.
    fn told(name: &str, input: &Value, size: usize) -> Vec<(String, u32, String)> {
        let mut w = Writing::default();
        assert_eq!(w.heard(&json!({ "type": "content_block_start", "content_block": { "type": "tool_use", "id": "t1", "name": name, "input": {} } })), None);
        let letters: Vec<char> = input.to_string().chars().collect();
        let mut events: Vec<Event> = letters
            .chunks(size)
            .filter_map(|c| w.heard(&json!({ "type": "content_block_delta", "delta": { "type": "input_json_delta", "partial_json": c.iter().collect::<String>() } })))
            .collect();
        events.extend(w.heard(&json!({ "type": "content_block_stop" })));
        events
            .into_iter()
            .map(|e| match e {
                Event::Writing { id, path, lines, text } if id == "t1" => (path, lines, text),
                e => panic!("{e:?}"),
            })
            .collect()
    }

    #[test]
    fn a_file_is_told_with_its_last_lines_wherever_its_input_is_cut() {
        let text: String = (1..=20).map(|n| format!("line {n} \"ç\" \\ 🙂\n")).collect();
        let input = json!({ "file_path": "/w/a b.txt", "content": text });
        for size in [1, 7, 4000] {
            let told = told("Write", &input, size);
            let (path, lines, last) = told.last().unwrap();
            assert_eq!((path.as_str(), *lines), ("/w/a b.txt", 20), "in pieces of {size}");
            assert_eq!(last.lines().count(), LINES);
            assert!(last.starts_with("line 9 ") && last.ends_with("line 20 \"ç\" \\ 🙂"), "{last}");
        }
    }

    #[test]
    fn letters_written_as_numbers_are_read_too() {
        let mut input = Input::default();
        r#"{"file_path":"a","content":"\u00e7\ud83d\ude42\tx\r\ny"}"#.chars().for_each(|c| input.take(c));
        assert_eq!(input.text.last, ["ç🙂\tx", "y"]);
    }

    #[test]
    fn an_edit_tells_the_new_words_and_not_the_ones_they_replace() {
        let one = told("Edit", &json!({ "file_path": "a.rs", "old_string": "file_path", "new_string": "new" }), 3);
        assert_eq!(one.last(), Some(&("a.rs".to_owned(), 1, "new".to_owned())));
        let many = json!({ "file_path": "a.rs", "edits": [{ "old_string": "x", "new_string": "one" }, { "old_string": "y", "new_string": "two" }] });
        assert_eq!(told("MultiEdit", &many, 5).last(), Some(&("a.rs".to_owned(), 2, "one\ntwo".to_owned())));
    }

    #[test]
    fn it_is_told_now_and_then_and_only_for_a_step_that_writes_a_file() {
        let input = json!({ "file_path": "a.txt", "content": "word ".repeat(100) });
        assert_eq!(told("Write", &input, 1).len(), 2, "the first words at once, and the last when it ends");
        assert!(told("Bash", &json!({ "command": "ls", "content": "x" }), 4).is_empty());
    }
}
