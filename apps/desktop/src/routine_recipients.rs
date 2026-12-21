//! Under a saved routine's settings: the WhatsApp numbers its runs may write to without a card. A routine that sends a
//! report by itself has nobody to press Send while it runs, so each message would wait as a draft; the person names
//! here the direct numbers it may write to on its own. The server keeps the list apart from the routine's settings and
//! no bot changes it, so it is read with the person's WhatsApp accounts and saved by the page's Save after the routine,
//! and leaving the page with it changed is asked about as any other change.

use protocol::{WHATSAPP_RECIPIENTS_MAX, WhatsAppRecipients, WhatsAppStatus};
use rune::{El, TextEdit, Tx, el, icon, row, spacer};
use rune_kit::{Select, SelectAppearance};
use session_view::palette::Pal;

use crate::botpage::labelled;
use crate::panels::Loaded;
use crate::routine_settings::{boxed, card, card_head, small_button};
use crate::text::t;
use crate::{Host, shell, ui};

/// The list as being written.
#[derive(Default)]
pub struct Draft {
    /// The routine the list was read for, and the list as the server keeps it; none until it is read.
    kept: Option<(String, WhatsAppRecipients)>,
    /// The account the numbers are written to from; empty until one is chosen.
    link: String,
    numbers: Vec<TextEdit>,
    open: bool,
    /// A save is on its way: a list read before it lands is not taken over the one written.
    saving: bool,
    /// What an edit of a row that is gone writes into, so a late keystroke has somewhere to go.
    spare: TextEdit,
}

/// A routine's list as the server gave it, and why it was asked for.
pub struct Read {
    routine: String,
    answer: Answer,
}

enum Answer {
    /// Read with the accounts, as the page opened or was saved.
    Read(WhatsAppRecipients),
    /// The list as the save kept it.
    Saved(WhatsAppRecipients),
    /// The save was refused, with the server's words.
    Failed(String),
}

impl Read {
    /// The list of the saved routine `routine`, read along with the accounts; none for a routine not saved yet, or
    /// when it could not be read.
    pub async fn of(api: &client::Api, routine: Option<String>) -> Option<Read> {
        let routine = routine?;
        let list = api.routine_whatsapp_recipients(&routine).await.ok()?;
        Some(Read { routine, answer: Answer::Read(list) })
    }
}

/// A number's digits, as the server keeps it, so `+90 555 …` and `90555…` are one number.
fn digits(n: &str) -> String {
    n.chars().filter(char::is_ascii_digit).collect()
}

impl Draft {
    fn of(routine: String, list: WhatsAppRecipients) -> Draft {
        Draft { link: list.link.clone(), numbers: list.numbers.iter().map(|n| TextEdit::new(&format!("+{n}"))).collect(), kept: Some((routine, list)), ..Default::default() }
    }

    /// The numbers written, each as given and not empty.
    fn given(&self) -> Vec<String> {
        self.numbers.iter().map(|n| n.text.trim().to_owned()).filter(|n| !n.is_empty()).collect()
    }

    /// Whether the list written is not the one kept: other numbers, or the same ones from another account.
    pub fn changed(&self) -> bool {
        let Some((_, kept)) = &self.kept else { return false };
        let now: Vec<String> = self.given().iter().map(|n| digits(n)).collect();
        let was: Vec<String> = kept.numbers.iter().map(|n| digits(n)).collect();
        now != was || (!now.is_empty() && self.link != kept.link)
    }

    /// The list to save, or why it cannot be; the server checks each number.
    fn written(&self) -> Result<WhatsAppRecipients, String> {
        let numbers = self.given();
        if numbers.is_empty() {
            return Ok(WhatsAppRecipients::default());
        }
        if self.link.is_empty() {
            return Err(t!("routine_triggers_whatsapp_pick_first").into());
        }
        Ok(WhatsAppRecipients { link: self.link.clone(), numbers })
    }
}

impl Host {
    /// The routine's list as read or saved. A list read while the person has changed theirs on the page, or while a
    /// save is on its way, leaves what is written.
    pub(crate) fn routine_recipients_loaded(&mut self, read: Option<Read>, links: &[WhatsAppStatus]) {
        let on_page = self.routine_page.saved.as_ref().map(|r| r.id.clone());
        let d = &mut self.routine_page.set.recipients;
        if let Some(Read { routine, answer }) = read.filter(|r| on_page.as_deref() == Some(r.routine.as_str())) {
            let same = d.kept.as_ref().is_some_and(|(r, _)| *r == routine);
            match answer {
                Answer::Saved(list) => *d = Draft::of(routine, list),
                Answer::Read(list) if !same || !(d.saving || d.changed()) => *d = Draft::of(routine, list),
                Answer::Read(_) => {}
                Answer::Failed(why) => {
                    d.saving = false;
                    self.said = Some(t!("panels_failed", error = why));
                }
            }
        }
        // With one account there is nothing to choose.
        let d = &mut self.routine_page.set.recipients;
        if d.link.is_empty()
            && let [only] = links
        {
            d.link = only.id.clone();
        }
    }

    /// The routine was saved: the page is made again from it, keeping the list as written, which is saved next when
    /// it changed.
    pub(crate) fn routine_saved_with_recipients(&mut self, r: protocol::Routine) {
        let kept = std::mem::take(&mut self.routine_page.set.recipients);
        self.routine_saved(r);
        self.routine_page.set.recipients = kept;
        let d = &self.routine_page.set.recipients;
        let Some((routine, _)) = d.kept.as_ref().filter(|_| d.changed()) else { return };
        let list = match d.written() {
            Ok(list) => list,
            Err(why) => {
                self.said = Some(why);
                return;
            }
        };
        let (api, routine) = (self.api.clone(), routine.clone());
        self.routine_page.set.recipients.saving = true;
        self.job(async move {
            let answer = match api.set_routine_whatsapp_recipients(&routine, &list).await {
                Ok(kept) => Answer::Saved(kept),
                Err(e) => Answer::Failed(format!("{e:#}")),
            };
            let links = api.whatsapp().await.map(|l| l.links).unwrap_or_default();
            Ok(Loaded::RoutineWhatsApp(links, Some(Read { routine, answer })))
        });
    }
}

/// A number's field, by its place; a row that is gone writes into the spare.
fn number_edit(i: usize) -> impl for<'a> Fn(&'a mut Host) -> &'a mut TextEdit + 'static {
    move |s: &mut Host| {
        let d = &mut s.routine_page.set.recipients;
        match d.numbers.get_mut(i) {
            Some(n) => n,
            None => &mut d.spare,
        }
    }
}

/// The card: the account, a number on each line and a line to add one. Shown for a saved routine once its list is
/// read, when the person has a WhatsApp account or the list names numbers.
pub fn section(s: &Host, p: &Pal, popups: &mut Vec<El>) -> Option<El> {
    let f = &s.routine_page;
    let d = &f.set.recipients;
    let (routine, _) = d.kept.as_ref()?;
    if f.saved.as_ref().is_none_or(|r| r.id != *routine) {
        return None;
    }
    let links = f.set.triggers.whatsapp_links.as_deref().unwrap_or_default();
    if links.is_empty() && d.numbers.is_empty() {
        return None;
    }
    let mut c = card("set-wa-to", p).child(card_head(p, t!("routine_recipients"), &t!("routine_recipients_hint", max = WHATSAPP_RECIPIENTS_MAX.to_string())));
    if links.len() > 1 || (!d.link.is_empty() && !links.iter().any(|l| l.id == d.link)) {
        c = c.child(account(d, links, p, popups));
    }
    for i in 0..d.numbers.len() {
        let Some(n) = d.numbers.get(i) else { continue };
        c = c.child(
            row()
                .key(format!("set-wa-to-{i}"))
                .w_full()
                .gap(8.0)
                .center_y()
                .child(el().key("number").grow(1.0).min_w(0.0).child(boxed(p, format!("set-wa-to-{i}-number"), t!("routine_recipients_number"), "+90 532 123 45 67", n, number_edit(i))))
                .child(
                    el().key(format!("set-wa-to-{i}-drop"))
                        .role("button")
                        .label(t!("routine_recipients_drop"))
                        .w(28.0)
                        .h(28.0)
                        .radius(8.0)
                        .center()
                        .hover(shell::soft(p))
                        .child(icon(&shell::X, 14.0).color(p.muted))
                        .on_press(move |s: &mut Host| {
                            let numbers = &mut s.routine_page.set.recipients.numbers;
                            if i < numbers.len() {
                                numbers.remove(i);
                            }
                        }),
                ),
        );
    }
    let full = d.numbers.len() >= WHATSAPP_RECIPIENTS_MAX;
    let add = small_button(p, "set-wa-to-add", t!("routine_recipients_add"), &shell::PLUS, !full).on_press(|s: &mut Host| {
        let numbers = &mut s.routine_page.set.recipients.numbers;
        if numbers.len() < WHATSAPP_RECIPIENTS_MAX {
            numbers.push(TextEdit::default());
        }
    });
    Some(c.child(row().key("set-wa-to-buttons").w_full().child(add).child(spacer())))
}

/// The account the numbers are written to from; one that is no longer linked is shown by its id.
fn account(d: &Draft, links: &[WhatsAppStatus], p: &Pal, popups: &mut Vec<El>) -> El {
    let mut names: Vec<String> = links.iter().map(crate::whatsapp::account_words).collect();
    let current = links.iter().find(|l| l.id == d.link).map_or_else(|| d.link.clone(), crate::whatsapp::account_words);
    if !d.link.is_empty() && !names.contains(&current) {
        names.push(current.clone());
    }
    let select = Select::new("set-wa-to-account", &names)
        .label(t!("routine_triggers_whatsapp_label"))
        .current(Some(&current).filter(|c| !c.is_empty()).map(String::as_str))
        .appearance(SelectAppearance::Field)
        .width(320.0)
        .menu_width(320.0)
        .open(d.open)
        .on_toggle(|s: &mut Host| s.routine_page.set.recipients.open = !s.routine_page.set.recipients.open)
        .on_close(|s: &mut Host| s.routine_page.set.recipients.open = false)
        .on_choose(|s: &mut Host, chosen: &str, _: &mut Tx| {
            let links = s.routine_page.set.triggers.whatsapp_links.clone().unwrap_or_default();
            let d = &mut s.routine_page.set.recipients;
            if let Some(l) = links.iter().find(|l| crate::whatsapp::account_words(l) == chosen) {
                d.link = l.id.clone();
            }
            d.open = false;
        });
    labelled(p, "set-wa-to-account-field", t!("routine_triggers_whatsapp_label"), None).child(select.build(&ui::kit(p), popups))
}

#[cfg(test)]
mod tests {
    use super::{Draft, WhatsAppRecipients};

    fn kept(link: &str, numbers: &[&str]) -> Draft {
        Draft::of("r1".into(), WhatsAppRecipients { link: link.into(), numbers: numbers.iter().map(|n| (*n).to_owned()).collect() })
    }

    #[test]
    fn a_list_as_read_is_not_a_change_and_is_shown_with_its_plus() {
        let d = kept("l1", &["905551112233"]);
        assert_eq!(d.numbers.first().map(|n| n.text.as_str()), Some("+905551112233"));
        assert!(!d.changed());
    }

    #[test]
    fn the_same_number_written_another_way_is_no_change_and_an_empty_line_is_left_out() {
        let mut d = kept("l1", &["905551112233"]);
        d.numbers = vec![rune::TextEdit::new("+90 555 111 22 33"), rune::TextEdit::new("  ")];
        assert!(!d.changed());
        d.numbers.push(rune::TextEdit::new("+44 20 7946 0000"));
        assert!(d.changed());
        assert_eq!(d.written().unwrap().numbers, vec!["+90 555 111 22 33".to_owned(), "+44 20 7946 0000".to_owned()]);
    }

    #[test]
    fn numbers_need_an_account_and_none_take_every_number_off() {
        let mut d = kept("", &[]);
        d.numbers = vec![rune::TextEdit::new("+905551112233")];
        assert!(d.written().is_err());
        d.link = "l1".into();
        assert_eq!(d.written().unwrap().link, "l1");
        let mut d = kept("l1", &["905551112233"]);
        d.numbers.clear();
        assert!(d.changed());
        assert_eq!(d.written().unwrap(), WhatsAppRecipients::default());
    }
}
