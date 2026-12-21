//! A list of choices in a field, as the rows of the settings have them.

use crate::{Host, ui};
use rune::{El, Tx, el};
use rune_kit::{Select, SelectAppearance};
use session_view::palette::Pal;

/// The option written at `at`; none shows as nothing chosen.
pub(crate) fn label_at<'a>(options: &[&'a str], at: usize) -> &'a str {
    options.get(at).copied().unwrap_or_default()
}

/// A list of choices in a field, open while `key` is the open one; picking one closes it and runs `pick`.
pub(crate) fn choose<O: AsRef<str>>(
    s: &Host,
    p: &Pal,
    key: &'static str,
    label: &str,
    options: &[O],
    current: &str,
    pick: impl Fn(&mut Host, &str) + Clone + 'static,
) -> El {
    let select = Select::new(key, options)
        .label(label)
        .current(Some(current))
        .appearance(SelectAppearance::Field)
        .width(220.0)
        .menu_width(220.0)
        .open(s.settings.select_open == Some(key))
        .on_toggle(move |s: &mut Host| {
            s.settings.select_open = if s.settings.select_open == Some(key) { None } else { Some(key) }
        })
        .on_close(|s: &mut Host| s.settings.select_open = None)
        .on_choose(move |s: &mut Host, chosen: &str, _: &mut Tx| {
            s.settings.select_open = None;
            pick(s, chosen);
        });
    let mut trigger = el();
    ui::mount(p, |k, layer| trigger = select.build(k, layer));
    trigger
}
