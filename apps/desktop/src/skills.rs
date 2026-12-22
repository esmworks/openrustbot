//! The panel's "Beceriler": the skills in the bot's folder, a box that lists them, adds one and removes one, and
//! the panel's "Bot" facts with where the bot sits in the list.

use protocol::{Bot, Skill, SkillSuggestion};
use rune::tok::type_;
use rune::{El, ScrollSpec, TextEdit, TextStyle, Tx, col, el, icon, row, spacer, text};
use rune_kit::{Dialog, Select, SelectAppearance};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::botpage::{input, labelled};
use crate::panels::Loaded;
use crate::text::{plural, t};
use crate::ui::{self, Ask, YesFor};
use crate::{Host, shell};

/// A skill being written in the box.
#[derive(Default)]
pub struct SkillForm {
    pub name: TextEdit,
    pub description: TextEdit,
    pub body: TextEdit,
}

/// A proposal being changed before it is accepted.
#[derive(Default)]
pub struct SuggestionForm {
    pub id: String,
    pub form: SkillForm,
}

/// The server takes lowercase letters and digits joined by hyphens.
pub(crate) fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && !name.starts_with('-')
        && !name.ends_with('-')
        && !name.contains("--")
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

impl Host {
    pub(crate) fn load_skills(&self, bot: String) {
        let api = self.api.clone();
        self.act(async move { Ok(Loaded::Skills(bot.clone(), api.skills(&bot).await?)) });
    }

    pub(crate) fn skills_loaded(&mut self, bot: String, list: Vec<Skill>) {
        self.discover.have.insert(bot.clone(), list.iter().map(|x| x.name.clone()).collect());
        self.discover.own.insert(bot.clone(), list.clone());
        self.read_open_skill_from(&bot);
        if self.open_bot_id() == Some(bot.as_str()) {
            self.panel_skills = Some((bot, list));
        }
    }

    pub(crate) fn panel_skills_of(&self, bot: &str) -> Option<&[Skill]> {
        self.panel_skills.as_ref().filter(|(b, _)| b == bot).map(|(_, l)| l.as_slice())
    }

    fn save_skill(&mut self) {
        let Some(bot) = self.open_bot_id().map(str::to_owned) else { return };
        let Some(f) = &self.skill_form else { return };
        let (name, description, body) =
            (f.name.text.trim().to_owned(), f.description.text.trim().to_owned(), f.body.text.trim().to_owned());
        if !valid_name(&name) || description.is_empty() || body.is_empty() {
            return;
        }
        self.skill_form = None;
        let api = self.api.clone();
        self.act(async move {
            api.put_skill(&bot, &name, &description, &body).await?;
            Ok(Loaded::Skills(bot.clone(), api.skills(&bot).await?))
        });
    }

    /// Reads the proposals again. Quietly: a server without them has nothing to say.
    pub(crate) fn load_suggestions(&self) {
        let api = self.api.clone();
        self.job(async move {
            Ok(match api.skill_suggestions().await {
                Ok(list) => Loaded::Suggestions(list),
                Err(_) => Loaded::Done,
            })
        });
    }

    /// Accepts a proposal as the bot wrote it, or as the person changed it. The server checks it again; a name the bot
    /// has by now comes back as the note at the bottom, and the proposal stays, with the person's changes still in
    /// the form; the form goes when the proposal leaves the list.
    fn accept_suggestion(&mut self, found: &SkillSuggestion, edited: Option<protocol::AcceptSkillSuggestion>) {
        let (api, id, bot) = (self.api.clone(), found.id.clone(), found.bot.clone());
        let edit = edited.unwrap_or_default();
        self.act(async move {
            api.accept_skill_suggestion(&id, &edit).await?;
            Ok(Loaded::Skills(bot.clone(), api.skills(&bot).await?))
        });
    }

    fn dismiss_suggestion(&mut self, id: String) {
        self.suggestions.retain(|s| s.id != id);
        if self.suggestion_form.as_ref().is_some_and(|f| f.id == id) {
            self.suggestion_form = None;
        }
        let api = self.api.clone();
        self.act(async move {
            api.dismiss_skill_suggestion(&id).await?;
            Ok(Loaded::Done)
        });
    }

    fn change_suggestion(&mut self, found: &SkillSuggestion) {
        let edit = |t: &str| TextEdit::new(t);
        self.suggestion_form = Some(SuggestionForm {
            id: found.id.clone(),
            form: SkillForm { name: edit(&found.name), description: edit(&found.description), body: edit(&found.body) },
        });
    }

    fn save_suggestion(&mut self) {
        let Some(f) = &self.suggestion_form else { return };
        let (name, description, body) =
            (f.form.name.text.trim().to_owned(), f.form.description.text.trim().to_owned(), f.form.body.text.trim().to_owned());
        if !valid_name(&name) || description.is_empty() || body.is_empty() {
            return;
        }
        let Some(found) = self.suggestions.iter().find(|s| s.id == f.id).cloned() else { return };
        let edited = protocol::AcceptSkillSuggestion { name: Some(name), description: Some(description), body: Some(body) };
        self.accept_suggestion(&found, Some(edited));
    }

    /// The bots a skill can be added to: the person's others that they may change, not archived.
    fn other_bots(&self, from: &str) -> Vec<(String, String)> {
        self.store
            .bots()
            .iter()
            .filter(|b| b.id != from && b.archived != Some(true) && self.can_change(b))
            .map(|b| (b.id.clone(), b.name.clone()))
            .collect()
    }

    /// Copies a skill of `from` into `to`, unless `to` has one of that name already: the person's own skill there is
    /// not written over.
    fn copy_skill(&self, from: String, name: String, to: String, to_name: String) {
        let api = self.api.clone();
        self.act(async move {
            if api.skills(&to).await?.iter().any(|s| s.name == name) {
                return Ok(Loaded::Said(t!("skills_copy_exists", name = name, bot = to_name)));
            }
            let skill = api.skill(&from, &name).await?;
            api.put_skill(&to, &skill.name, &skill.description, &skill.body).await?;
            Ok(Loaded::Said(t!("skills_copied", name = name, bot = to_name)))
        });
    }

    /// Deletes several skills of a bot, one after another; the list is read again even when one fails.
    pub(crate) fn delete_skills(&self, bot: String, names: Vec<String>) {
        let api = self.api.clone();
        self.act(async move {
            let mut failed = None;
            for name in &names {
                if let Err(e) = api.delete_skill(&bot, name).await {
                    failed.get_or_insert(e);
                }
            }
            let list = api.skills(&bot).await?;
            match failed {
                Some(e) => Err(e),
                None => Ok(Loaded::Skills(bot.clone(), list)),
            }
        });
    }

    /// A new routine that does what a skill of the bot teaches, at a time the person then picks: what the bot learned
    /// to do once is done again without being asked.
    fn routine_from_skill(&mut self, bot: &str, skill: &str) {
        self.skills_open = false;
        self.open_routine(None, bot);
        let name: String = skill.split('-').collect::<Vec<_>>().join(" ");
        let mut chars = name.chars();
        let name: String = chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default();
        self.routine_page.name = rune::TextEdit::new(&name);
        self.routine_page.prompt = rune::TextEdit::new(&t!("skills_routine_prompt", skill = skill));
    }

    pub(crate) fn delete_skill(&self, bot: String, name: String) {
        let api = self.api.clone();
        self.act(async move {
            api.delete_skill(&bot, &name).await?;
            Ok(Loaded::Skills(bot.clone(), api.skills(&bot).await?))
        });
    }
}

/// "Beceriler" in the panel: its count and names; a press opens the box.
pub(crate) fn section(s: &Host, p: &Pal, bot: &Bot) -> Vec<El> {
    let list = s.panel_skills_of(&bot.id);
    let none = list.is_some_and(<[Skill]>::is_empty);
    let action = if none { t!("skills_new") } else { t!("skills_manage") };
    let head = row()
        .key("skills-head")
        .w_full()
        .center_y()
        .child(text(t!("skills_title")).font(TextStyle::new(14.0, 600.0)).color(p.text))
        .child(spacer())
        .child(
            row()
                .key("skills-manage")
                .role("button")
                .label(action)
                .h(32.0)
                .px(10.0)
                .gap(6.0)
                .radius(16.0)
                .center_y()
                .hover(p.layer2)
                .children(none.then(|| icon(&shell::PLUS, 16.0).color(p.text)))
                .child(text(action).font(TextStyle::new(14.0, 500.0)).color(p.text))
                .on_press(move |s: &mut Host, tx: &mut Tx| {
                    s.skills_open = true;
                    if none {
                        s.skill_form = Some(SkillForm::default());
                        tx.focus("skill-name-input", false);
                    }
                }),
        );
    let body = match list {
        None => text(t!("skills_reading")).font(TextStyle::new(14.0, 400.0)).color(p.muted),
        Some([]) => card(p, "skills-none").child(
            text(t!("skills_none_hint"))
                .font(TextStyle::new(14.0, 400.0))
                .color(p.muted)
                .wrap(),
        ),
        Some(list) => {
            let names = list.iter().map(|x| x.name.as_str()).collect::<Vec<_>>().join(", ");
            card(p, "skills-summary")
                .role("button")
                .label(t!("skills_open"))
                .hover(p.layer2)
                .child(
                    row()
                        .key("skills-line")
                        .w_full()
                        .gap(10.0)
                        .center_y()
                        .child(icon(&shell::SPARKLES, 16.0).color(p.muted))
                        .child(
                            col()
                                .key("skills-words")
                                .grow(1.0)
                                .min_w(0.0)
                                .child(
                                    text(plural!("skills_count", list.len()))
                                        .font(TextStyle::new(14.0, 500.0))
                                        .color(p.text),
                                )
                                .child(text(names).font(TextStyle::new(13.0, 400.0)).color(p.muted).truncate()),
                        ),
                )
                .on_press(|s: &mut Host| s.skills_open = true)
        }
    };
    let mut out = vec![el().key("skills-gap").h(8.0), head, body];
    let waiting = s.suggestions.iter().filter(|x| x.bot == bot.id).count();
    if waiting > 0 {
        out.push(
            card(p, "skills-proposed")
                .role("button")
                .label(t!("skills_open_proposed"))
                .hover(p.layer2)
                .child(
                    row()
                        .key("skills-proposed-line")
                        .w_full()
                        .gap(10.0)
                        .center_y()
                        .child(icon(&shell::SPARKLES, 16.0).color(p.text))
                        .child(
                            text(plural!("skills_waiting", waiting))
                                .font(TextStyle::new(14.0, 500.0))
                                .color(p.text)
                                .grow(1.0)
                                .wrap(),
                        ),
                )
                .on_press(|s: &mut Host| s.skills_open = true),
        );
    }
    out
}

fn card(p: &Pal, key: &str) -> El {
    col().key(key.to_owned()).w_full().px(16.0).py(12.0).radius(16.0).fill(shell::soft(p))
}

/// The box of the bot's skills: each with a delete, and a form for a new one.
pub(crate) fn dialog(s: &Host, p: &Pal) {
    if !s.skills_open {
        return;
    }
    let Some(bot) = s.open_bot_id().and_then(|id| s.store.bots().iter().find(|b| b.id == id)) else { return };
    let mut body = col().key("skills-body").w_full().px(20.0).pb(20.0).gap(12.0).child(
        text(t!("skills_dialog_hint"))
            .font(type_::LABEL)
            .color(p.muted)
            .wrap(),
    );
    for found in s.suggestions.iter().filter(|x| x.bot == bot.id) {
        body = body.child(suggestion(s, p, found));
    }
    match s.panel_skills_of(&bot.id) {
        None => body = body.child(text(t!("skills_reading")).color(p.muted)),
        Some([]) if s.skill_form.is_none() => body = body.child(text(t!("skills_none")).color(p.muted)),
        Some(list) => {
            for skill in list {
                let (bot_id, name) = (bot.id.clone(), skill.name.clone());
                let others = s.other_bots(&bot.id);
                let (copy_from, copy_name) = (bot.id.clone(), skill.name.clone());
                let copy_key = format!("skill-copy-{}", skill.name);
                let copy = (!others.is_empty()).then(|| {
                    el().key(copy_key.clone())
                        .role("button")
                        .label(t!("skills_copy"))
                        .help(t!("skills_copy").to_owned())
                        .w(32.0)
                        .h(32.0)
                        .radius(16.0)
                        .center()
                        .hover(shell::soft(p))
                        .child(icon(&shell::COPY, 16.0).color(p.muted))
                        .on_press(move |_: &mut Host, tx: &mut Tx| {
                            let mut menu = rune::PopupMenu::new();
                            for (id, name) in &others {
                                menu = menu.item(rune::PopupItem::new(id.clone(), name.clone()));
                            }
                            let (from, skill, names) = (copy_from.clone(), copy_name.clone(), others.clone());
                            tx.popup_menu(menu, copy_key.clone(), move |s: &mut Host, picked, _| {
                                if let Some((to, to_name)) = picked.and_then(|id| names.iter().find(|(b, _)| b == id)) {
                                    s.copy_skill(from, skill, to.clone(), to_name.clone());
                                }
                            });
                        })
                });
                body = body.child(
                    row()
                        .key(format!("skill-{}", skill.name))
                        .w_full()
                        .gap(12.0)
                        .items_start()
                        .child(
                            el().key("skill-mark")
                                .w(32.0)
                                .h(32.0)
                                .radius(10.0)
                                .fill(shell::soft(p))
                                .center()
                                .child(icon(&shell::SPARKLES, 16.0).color(p.text)),
                        )
                        .child(
                            col()
                                .key("skill-words")
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(2.0)
                                .child(text(skill.name.clone()).font(TextStyle::new(14.0, 500.0)).color(p.text))
                                .child(
                                    // A skill whose header cannot be read may not be found by the bot: said in its place.
                                    text(if skill.unreadable { t!("skills_unreadable").to_string() } else { skill.description.clone() })
                                        .font(TextStyle::new(13.0, 400.0))
                                        .color(if skill.unreadable { p.danger } else { p.muted })
                                        .wrap()
                                        .max_lines(2),
                                ),
                        )
                        .children(copy)
                        .child({
                            let (bot_id, name) = (bot.id.clone(), skill.name.clone());
                            el().key(format!("skill-routine-{}", skill.name))
                                .role("button")
                                .label(t!("skills_routine"))
                                .help(t!("skills_routine").to_owned())
                                .w(32.0)
                                .h(32.0)
                                .radius(16.0)
                                .center()
                                .hover(shell::soft(p))
                                .child(icon(&shell::CLOCK, 16.0).color(p.muted))
                                .on_press(move |s: &mut Host| s.routine_from_skill(&bot_id, &name))
                        })
                        .child(
                            el().key("skill-delete")
                                .role("button")
                                .label(t!("skills_delete"))
                                .w(32.0)
                                .h(32.0)
                                .radius(16.0)
                                .center()
                                .hover(shell::soft(p))
                                .child(icon(&shell::TRASH, 16.0).color(p.muted))
                                .on_press(move |s: &mut Host| {
                                    s.asking = Some(Ask::Yes {
                                        title: t!("skills_delete").into(),
                                        words: t!("skills_delete_words", name = name),
                                        yes: t!("skills_delete_yes"),
                                        then: YesFor::DeleteSkill(bot_id.clone(), name.clone()),
                                    });
                                }),
                        ),
                );
            }
        }
    }
    // A bot taught many skills it no longer needs is cleared in one step rather than one by one.
    let names: Vec<String> = s.panel_skills_of(&bot.id).unwrap_or_default().iter().map(|k| k.name.clone()).collect();
    let delete_all = (names.len() > 1).then(|| {
        let (bot_id, count) = (bot.id.clone(), names.len());
        button(p, "skills-delete-all", t!("skills_delete_all"), Variant::Neutral, None, true).on_press(move |s: &mut Host| {
            s.asking = Some(Ask::Yes {
                title: t!("skills_delete_all").into(),
                words: plural!("skills_delete_all_words", count),
                yes: t!("skills_delete_yes"),
                then: YesFor::DeleteSkills(bot_id.clone(), names.clone()),
            });
        })
    });
    body = match &s.skill_form {
        Some(f) => body.child(form(p, f)),
        None => body.child(row().key("skill-new-row").w_full().gap(8.0).child(spacer()).children(delete_all).child(
            button(p, "skill-new", t!("skills_new"), Variant::Neutral, None, true).on_press(
                |s: &mut Host, tx: &mut Tx| {
                    s.skill_form = Some(SkillForm::default());
                    tx.focus("skill-name-input", false);
                },
            ),
        )),
    };
    let dialog = Dialog::new("skills", t!("skills_dialog_title", name = bot.name))
        .open(true)
        .fit()
        .width(512.0)
        .on_close(|s: &mut Host| {
            s.skills_open = false;
            s.skill_form = None;
            s.suggestion_form = None;
        })
        .child(body);
    ui::mount(p, |k, layer| dialog.build(k, layer));
}

/// A skill the bot proposed: all of its text, and the answers. Nothing is in the bot's folder until it is accepted.
fn suggestion(s: &Host, p: &Pal, found: &SkillSuggestion) -> El {
    let key = |what: &str| format!("proposal-{what}-{}", found.id);
    let mut c = col()
        .key(key("card"))
        .w_full()
        .px(16.0)
        .py(14.0)
        .gap(10.0)
        .radius(16.0)
        .border(1.0, p.border_muted)
        .child(text(if found.updates { t!("skills_proposed_update") } else { t!("skills_proposed_by_bot") }).font(type_::LABEL).color(p.muted));
    match s.suggestion_form.as_ref().filter(|f| f.id == found.id) {
        Some(edit) => c = c.child(proposal_form(p, found, edit)),
        None => {
            let (accept, change, dismiss) = (found.clone(), found.clone(), found.id.clone());
            c = c
                .child(text(found.name.clone()).font(TextStyle::new(14.0, 600.0)).color(p.text).wrap())
                .child(text(found.description.clone()).font(TextStyle::new(13.0, 400.0)).color(p.muted).wrap())
                // The whole text, which scrolls in its box when it is long.
                .child(
                    col()
                        .key(key("body-box"))
                        .w_full()
                        .h(180.0)
                        .px(12.0)
                        .py(9.0)
                        .radius(12.0)
                        .fill(p.layer1)
                        .border(1.0, p.border)
                        .scroll(ScrollSpec { stick_bottom: false })
                        .child(text(found.body.clone()).font(TextStyle::new(13.0, 400.0)).color(p.text).wrap()),
                )
                .child(
                    row()
                        .key(key("actions"))
                        .w_full()
                        .gap(8.0)
                        .child(spacer())
                        .child(
                            button(p, &key("dismiss"), t!("skills_dismiss"), Variant::Ghost, None, true)
                                .on_press(move |s: &mut Host| s.dismiss_suggestion(dismiss.clone())),
                        )
                        .child(
                            button(p, &key("edit"), t!("skills_edit"), Variant::Neutral, None, true)
                                .on_press(move |s: &mut Host, tx: &mut Tx| {
                                    s.change_suggestion(&change);
                                    tx.focus("proposal-name-input", false);
                                }),
                        )
                        .child(
                            button(p, &key("accept"), t!("skills_accept"), Variant::Submit, None, true)
                                .on_press(move |s: &mut Host| s.accept_suggestion(&accept, None)),
                        ),
                );
        }
    }
    c
}

fn proposal_fields(s: &mut Host) -> &mut SkillForm {
    &mut s.suggestion_form.get_or_insert_with(Default::default).form
}

/// The proposal's fields, to change before it is accepted.
fn proposal_form(p: &Pal, found: &SkillSuggestion, edit: &SuggestionForm) -> El {
    let f = &edit.form;
    let name = f.name.text.trim();
    let ready = valid_name(name) && !f.description.text.trim().is_empty() && !f.body.text.trim().is_empty();
    let hint = (!name.is_empty() && !valid_name(name)).then_some(t!("skills_name_hint"));
    let id = found.id.clone();
    col()
        .key("proposal-form")
        .w_full()
        .gap(12.0)
        .child(labelled(p, "proposal-name", t!("skills_name"), hint).child(input(p, "proposal-name", t!("skills_name"), t!("skills_name_placeholder"), &f.name, false, |s| &mut proposal_fields(s).name)))
        .child(labelled(p, "proposal-description", t!("skills_when"), None).child(input(
            p,
            "proposal-description",
            t!("skills_when"),
            t!("skills_when_placeholder"),
            &f.description,
            false,
            |s| &mut proposal_fields(s).description,
        )))
        .child(labelled(p, "proposal-body", t!("skills_how"), None).child(input(
            p,
            "proposal-body",
            t!("skills_how"),
            t!("skills_how_placeholder"),
            &f.body,
            true,
            |s| &mut proposal_fields(s).body,
        )))
        .child(
            row()
                .key("proposal-form-actions")
                .w_full()
                .gap(8.0)
                .child(spacer())
                .child(button(p, "proposal-cancel", t!("skills_cancel"), Variant::Ghost, None, true).on_press(|s: &mut Host| s.suggestion_form = None))
                .child(
                    button(p, &format!("proposal-save-{id}"), t!("skills_save_add"), Variant::Submit, None, ready)
                        .on_press(|s: &mut Host| s.save_suggestion()),
                ),
        )
}

fn form(p: &Pal, f: &SkillForm) -> El {
    let name = f.name.text.trim();
    let ready = valid_name(name) && !f.description.text.trim().is_empty() && !f.body.text.trim().is_empty();
    let hint = (!name.is_empty() && !valid_name(name)).then_some(t!("skills_name_hint"));
    col()
        .key("skill-form")
        .w_full()
        .gap(12.0)
        .pt(8.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], p.border_muted)
        .child(labelled(p, "skill-name", t!("skills_name"), hint).child(input(
            p,
            "skill-name",
            t!("skills_name"),
            t!("skills_name_placeholder"),
            &f.name,
            false,
            |s| &mut s.skill_form.get_or_insert_with(Default::default).name,
        )))
        .child(labelled(p, "skill-description", t!("skills_when"), None).child(input(
            p,
            "skill-description",
            t!("skills_when"),
            t!("skills_when_placeholder"),
            &f.description,
            false,
            |s| &mut s.skill_form.get_or_insert_with(Default::default).description,
        )))
        .child(labelled(p, "skill-body", t!("skills_how"), None).child(input(
            p,
            "skill-body",
            t!("skills_how"),
            t!("skills_how_placeholder"),
            &f.body,
            true,
            |s| &mut s.skill_form.get_or_insert_with(Default::default).body,
        )))
        .child(
            row()
                .key("skill-form-actions")
                .w_full()
                .gap(8.0)
                .child(spacer())
                .child(
                    button(p, "skill-cancel", t!("skills_cancel"), Variant::Ghost, None, true)
                        .on_press(|s: &mut Host| s.skill_form = None),
                )
                .child(
                    button(p, "skill-save", t!("skills_save"), Variant::Submit, None, ready)
                        .on_press(|s: &mut Host| s.save_skill()),
                ),
        )
}

/// "Bot": where the bot sits in the list, for a bot of the person's own; the assistant's place is not theirs to choose.
pub(crate) fn facts(s: &Host, p: &Pal, bot: &Bot) -> Vec<El> {
    let me = s.me.as_ref().map(|m| m.id.as_str());
    if bot.assistant || !bot.owner.as_deref().is_none_or(|o| Some(o) == me) {
        return Vec::new();
    }
    let groups = s.store.groups();
    let mut options = vec![t!("skills_private").to_owned()];
    options.extend(groups.iter().map(|g| g.name.clone()));
    let current =
        bot.group.as_deref().and_then(|g| groups.iter().find(|x| x.id == g)).map_or(t!("skills_private"), |g| g.name.as_str());
    let id = bot.id.clone();
    let select = Select::new("panel-place", &options)
        .label(t!("skills_place"))
        .current(Some(current))
        .appearance(SelectAppearance::Field)
        .width(180.0)
        .menu_width(200.0)
        .open(s.place_open)
        .on_toggle(|s: &mut Host| s.place_open = !s.place_open)
        .on_close(|s: &mut Host| s.place_open = false)
        .on_choose(move |s: &mut Host, chosen: &str, _: &mut Tx| {
            s.place_open = false;
            let to = s.store.groups().iter().find(|g| g.name == chosen).map(|g| g.id.clone());
            s.move_to(id.clone(), to);
        });
    let mut trigger = None;
    ui::mount(p, |k, layer| trigger = Some(select.build(k, layer)));
    vec![
        el().key("facts-gap").h(8.0),
        text(t!("skills_bot")).font(TextStyle::new(14.0, 600.0)).color(p.text),
        row()
            .key("fact-place")
            .w_full()
            .h(44.0)
            .gap(10.0)
            .center_y()
            .child(icon(&shell::MAP_PIN, 16.0).color(p.muted))
            .child(text(t!("skills_place")).font(TextStyle::new(14.0, 400.0)).color(p.text).grow(1.0))
            .children(trigger),
    ]
}

#[cfg(test)]
mod tests {
    use super::valid_name;

    #[test]
    fn a_skill_name_is_lowercase_words_joined_by_single_hyphens() {
        assert!(valid_name("haftalik-rapor2"));
        for bad in ["", "Rapor", "rapor--x", "-rapor", "rapor-", "rapor x", "çay"] {
            assert!(!valid_name(bad), "{bad}");
        }
    }
}
