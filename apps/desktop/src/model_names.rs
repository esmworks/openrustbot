//! How a model's name is shown. An agent may name its models with their provider, and an account's connection with the
//! account too (`OpenCode Go / DeepSeek V4.1 Flash`), which is more than a field holds: the field says the model's own
//! name, and its list, the search and the pointer resting on it give the whole one.

use rune_kit::Select;

/// What stands between a model's provider and its own name.
const BETWEEN: &str = " / ";

/// A model's own name, without the provider and the account before it.
pub(crate) fn own(name: &str) -> &str {
    name.rsplit_once(BETWEEN).map(|(_, own)| own.trim()).filter(|own| !own.is_empty()).unwrap_or(name)
}

/// What a field shows for `name`, picked out of `all`: its own name, or the whole one where another provider in the
/// list has a model of that name.
pub(crate) fn short<'a, S: AsRef<str>>(name: &'a str, all: &[S]) -> &'a str {
    let mine = own(name);
    if all.iter().map(AsRef::as_ref).any(|other| other != name && own(other) == mine) { name } else { mine }
}

/// The width a list takes by itself for its longest option, and what a letter and the rest of a row take, for one that
/// needs more. A window narrower than that still holds the list in.
const BY_ITSELF: f32 = 368.0;
const LETTER_W: f32 = 7.5;
const ROW_REST: f32 = 48.0;
const WIDEST: f32 = 640.0;

/// The least width of the list under a field `field` wide. The list grows by itself to its longest option, up to
/// [`BY_ITSELF`]; names longer than that ask for their room here.
fn list_width<S: AsRef<str>>(field: f32, all: &[S]) -> f32 {
    let letters = all.iter().map(|n| n.as_ref().chars().count()).max().unwrap_or(0);
    #[allow(clippy::cast_precision_loss)]
    let asked = letters as f32 * LETTER_W + ROW_REST;
    if asked > BY_ITSELF { asked.min(WIDEST).max(field) } else { field }
}

/// `select`, a field `field` wide over the models `all`, with `now` the one picked: the field gives the model's own
/// name, and the whole one when the pointer rests on it; the list is as wide as its names.
pub(crate) fn fitted<S: AsRef<str>>(select: Select, field: f32, all: &[S], now: Option<&str>) -> Select {
    let select = select.menu_min_width(list_width(field, all));
    match now {
        Some(now) => select.current_label(Some(short(now, all))).help(now),
        None => select,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Cx, El, Env, Runtime, col};
    use rune_kit::{Kit, SelectAppearance};

    const LONG: &str = "OpenCode Go / DeepSeek V4.1 Flash 1214";

    #[test]
    fn a_field_says_the_model_and_leaves_its_provider_and_account_out() {
        assert_eq!(own(LONG), "DeepSeek V4.1 Flash 1214");
        assert_eq!(own("sam / OpenCode Go / DeepSeek V4.1 Flash 1214"), "DeepSeek V4.1 Flash 1214");
        // An id, a name with a slash of its own and one that ends at the slash are whole names already.
        for whole in ["opencode-go/deepseek-v4.1-flash", "GPT-5.5", "Fast/Slow", "OpenCode Go / ", ""] {
            assert_eq!(own(whole), whole);
        }
    }

    #[test]
    fn two_providers_with_the_same_model_are_told_apart_in_the_field() {
        let all = [LONG, "OpenRouter / DeepSeek V4.1 Flash 1214", "OpenCode Go / Kimi K3"];
        assert_eq!(short(all[0], &all), all[0]);
        assert_eq!(short(all[2], &all), "Kimi K3");
        assert_eq!(short(LONG, &[LONG]), "DeepSeek V4.1 Flash 1214");
    }

    #[test]
    fn a_list_asks_for_more_room_only_for_names_it_would_cut() {
        assert!((list_width(190.0, &["Opus", LONG]) - 190.0).abs() < 0.1);
        let longest = "x".repeat(60);
        assert!(list_width(190.0, &[longest.as_str()]) > BY_ITSELF);
        assert!(list_width(190.0, &["x".repeat(400)]) <= WIDEST);
    }

    /// Laid out for real, as a letter's width is only guessed at above: each name is as wide in the list as in one with
    /// room to spare.
    #[test]
    fn an_open_list_shows_the_whole_of_its_longest_name() {
        struct Shown {
            names: Vec<String>,
            roomy: bool,
        }
        fn view(s: &Shown, _: &mut Cx<Shown>) -> El {
            let (kit, mut layer) = (Kit::neutral(true), vec![]);
            let select = Select::new("pick", &s.names).appearance(SelectAppearance::Field).width(190.0).open(true);
            let select = if s.roomy { select.menu_width(1100.0) } else { fitted(select, 190.0, &s.names, Some(&s.names[0])) };
            let field = select.build(&kit, &mut layer);
            col().w_full().h_full().child(field).children(layer)
        }
        let widest = |name: &str, roomy: bool| {
            let shown = Shown { names: vec![name.to_owned()], roomy };
            let mut rt = Runtime::new(shown, view, (1200.0, 600.0), Env::new(true, 1.0));
            rt.frame(0.0);
            rt.frame(1.0);
            let all = rt.elements();
            all.iter().filter(|e| e.key.as_deref() == Some("label")).map(|e| e.target[2]).fold(0.0, f32::max)
        };
        for name in ["Opus", LONG, "sam.taylor / OpenCode Go / DeepSeek V4.1 Flash 1214 Reasoning Preview"] {
            let (here, whole) = (widest(name, false), widest(name, true));
            assert!(whole > 0.0 && (here - whole).abs() < 0.6, "{name}: {here} of {whole}");
        }
    }
}
