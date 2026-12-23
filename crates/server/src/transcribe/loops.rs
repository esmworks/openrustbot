//! A speech-to-text model that meets silence, music or noise can fall into writing the same words over and over, up to
//! pages of them. The bot would read that as something the person said many times, so a run of it is kept once.

/// The longest phrase looked for, in words.
const PHRASE: usize = 24;

/// How often a phrase of `words` has to come in a row to be the model's doing: people do say a word or two several
/// times over ("no no no"), and a whole sentence hardly ever.
fn too_often(words: usize) -> usize {
    match words {
        0..=2 => 8,
        3..=5 => 5,
        _ => 3,
    }
}

/// The text with every such run kept once. Numbers are left as they are: a digit said many times is a number.
pub(super) fn cut(text: &str) -> String {
    let words = words(text);
    let same: Vec<String> = words.iter().map(|(_, w)| bare(w)).collect();
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    let mut at = 0;
    while at < words.len() {
        let Some((len, end)) = run_at(&same, at) else {
            at += 1;
            continue;
        };
        let place = |i: usize| words.get(i).map_or(text.len(), |(start, _)| *start);
        out.push_str(text.get(copied..place(at + len)).unwrap_or_default());
        copied = place(end);
        at = end;
    }
    out.push_str(text.get(copied..).unwrap_or_default());
    out.trim_end().to_owned()
}

/// The run that starts at `at`: how many words its phrase has, and where the run ends. A run the recording's end cut
/// in the middle of the phrase ends with the text.
fn run_at(words: &[String], at: usize) -> Option<(usize, usize)> {
    let rest = words.get(at..)?;
    (1..=PHRASE.min(rest.len() / 2)).find_map(|len| {
        let phrase = rest.get(..len)?;
        let times = rest.chunks(len).take_while(|c| *c == phrase).count();
        if times < too_often(len) || phrase.iter().any(|w| w.chars().any(char::is_numeric)) || phrase.first().is_none_or(String::is_empty) {
            return None;
        }
        let end = times * len;
        let tail = rest.get(end..)?;
        let cut_off = tail.len() < len && phrase.starts_with(tail);
        Some((len, at + if cut_off { rest.len() } else { end }))
    })
}

/// Each word and where it starts. A script written without spaces between words gives each of its characters.
fn words(text: &str) -> Vec<(usize, &str)> {
    let mut found = vec![];
    let mut start = None;
    for (i, c) in text.char_indices() {
        let alone = unspaced(c);
        if (c.is_whitespace() || alone)
            && let Some(s) = start.take()
        {
            found.extend(text.get(s..i).map(|w| (s, w)));
        }
        if alone {
            found.extend(text.get(i..i + c.len_utf8()).map(|w| (i, w)));
        } else if !c.is_whitespace() && start.is_none() {
            start = Some(i);
        }
    }
    found.extend(start.and_then(|s| text.get(s..).map(|w| (s, w))));
    found
}

/// Chinese and Japanese characters and their punctuation, and Thai.
fn unspaced(c: char) -> bool {
    matches!(c, '\u{0E00}'..='\u{0E7F}' | '\u{3000}'..='\u{30FF}' | '\u{3400}'..='\u{9FFF}' | '\u{FF00}'..='\u{FF0F}' | '\u{FF1A}'..='\u{FF20}')
}

/// A word without its case and punctuation, which change from one round of a loop to the next.
fn bare(word: &str) -> String {
    word.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_a_model_wrote_over_and_over_are_kept_once() {
        let loops = format!("Buy milk. {}", "Thank you for watching. ".repeat(40));
        assert_eq!(cut(&loops), "Buy milk. Thank you for watching.");
        assert_eq!(cut(&format!("{}Thank you", "Thank you for watching, ".repeat(9))), "Thank you for watching,", "cut off in the middle");
        assert_eq!(cut(&format!("süt al {} sonra gel", "evet ".repeat(30).trim())), "süt al evet sonra gel");
        assert_eq!(cut(&format!("好的。{}", "谢谢大家。".repeat(12))), "好的。谢谢大家。");
        let sentence = "I will come to the office tomorrow at noon. ";
        assert_eq!(cut(&format!("{}Bye.", sentence.repeat(3))), format!("{sentence}Bye."));
    }

    #[test]
    fn what_a_person_says_a_few_times_over_stays() {
        for said in [
            "No no no, not that one.",
            "Very, very, very, very good",
            "I will come tomorrow. I will come tomorrow.",
            "0 0 0 0 0 0 0 0 0 0 1",
            "哈哈哈哈",
            "- - - - - - - - - -",
            "  two\n lines ",
            "",
        ] {
            assert_eq!(cut(said), said.trim_end());
        }
    }
}
