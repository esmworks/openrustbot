//! The settings over the whole window: on the left the sections in a few short groups with a search over them, on
//! the right the section picked. A long single page made each part hard to find; a list of named sections lets the
//! person go straight to one and keeps each page short.

use crate::text::{plural, t};
use crate::panels::{self, Screen};
use crate::ui::{Ask, YesFor};
use crate::{Host, shell};
use rune::tok::type_;
use rune::{Color, El, ScrollSpec, TextEdit, TextStyle, Tx, col, el, icon, row, spacer, text, text_input};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

mod archived;
mod choose;
pub(crate) mod memory_page;
pub(crate) mod note_rows;
mod read;
mod sections;

pub(crate) use choose::{choose, label_at};
pub(crate) use read::read;
pub use sections::{Tab, tab_named};
pub(crate) use sections::SECTIONS;
use sections::matches;

const NAV_W: f32 = 256.0;
const PAGE_W: f32 = 768.0;

pub fn window(s: &Host, p: &Pal, leading: f32) -> El {
    row().key("settings").w_full().h_full().fill(p.bg_base).child(nav(s, p, leading)).child(page(s, p, leading))
}

fn nav(s: &Host, p: &Pal, leading: f32) -> El {
    let f = &s.settings;
    let back = row()
        .key("settings-close")
        .role("button")
        .label(t!("settings_back"))
        .h(36.0)
        .pl(8.0)
        .pr(12.0)
        .gap(4.0)
        .radius(10.0)
        .center_y()
        .hover(p.layer2)
        .child(icon(&shell::CHEVRON_LEFT, 20.0).mirror_in_rtl().color(p.text))
        .child(text(t!("settings_title")).font(TextStyle::new(16.0, 600.0)).color(p.text))
        .on_press(|s: &mut Host| s.screen = Screen::Chat);
    let search = el()
        .key("settings-find")
        .w_full()
        .h(32.0)
        .px(14.0)
        .radius(16.0)
        .center_y()
        .fill(p.layer2)
        .border(1.0, p.border_muted)
        .child(
            text_input(&f.find, type_::BODY)
                .key("settings-find-input")
                .label(t!("settings_find"))
                .single_line()
                .grow(1.0)
                .color(p.text)
                .placeholder(t!("settings_find"), p.faint)
                .on_edit(|s: &mut Host| &mut s.settings.find)
                .on_submit(|s: &mut Host, _| {
                    let find = s.settings.find.text.clone();
                    if let Some(first) = SECTIONS.iter().find(|x| matches(x, &find)) {
                        s.open_tab(first.tab);
                    }
                }),
        );
    let top = col()
        .key("settings-top")
        .w_full()
        .px(12.0)
        .gap(4.0)
        // Room for the window buttons when they are drawn over the content.
        .child(el().key("settings-drag").w_full().h(drag_h(leading)).window_drag())
        .child(row().key("settings-title").pb(12.0).child(back))
        .child(el().key("settings-find-place").w_full().pb(8.0).child(search));
    let find = f.find.text.as_str();
    let mut list = col().key("settings-sections").w_full().px(12.0).pb(12.0).gap(4.0);
    let mut last_group = "";
    for x in SECTIONS.iter().filter(|x| matches(x, find) && (x.tab != Tab::Problems || s.owns_server()) && (x.tab != Tab::Features || s.manages())) {
        if !x.group.is_empty() && x.group != last_group {
            list = list.child(
                el().key(format!("settings-group-{}", x.group))
                    .px(12.0)
                    .pt(16.0)
                    .pb(4.0)
                    .child(text(x.group).font(TextStyle::new(12.0, 500.0)).color(p.muted)),
            );
        }
        last_group = x.group;
        let on = f.tab == x.tab;
        let tab = x.tab;
        list = list.child(
            row()
                .key(format!("settings-tab-{}", x.name))
                .role("button")
                .label(x.name)
                .w_full()
                .px(12.0)
                .py(8.0)
                .gap(12.0)
                .radius(12.0)
                .center_y()
                .fill(if on { shell::chosen(p) } else { Color::TRANSPARENT })
                .hover(if on { shell::chosen(p) } else { shell::pointed(p) })
                .child(icon(x.icon, 16.0).color(p.text))
                .child(text(x.name).font(TextStyle::new(14.0, if on { 500.0 } else { 400.0 })).color(p.text))
                .on_press(move |s: &mut Host| s.open_tab(tab)),
        );
    }
    if !SECTIONS.iter().any(|x| matches(&x, find)) {
        list = list.child(el().key("settings-none").px(12.0).pt(8.0).child(text(t!("settings_no_match")).color(p.muted)));
    }
    col()
        .key("settings-nav")
        .w(s.side_w(NAV_W, shell::SETTINGS_NAV_MIN, shell::SETTINGS_PAGE_MIN))
        .h_full()
        .fill(p.bg_deep)
        .border_sides([0.0, 1.0, 0.0, 0.0], p.border_muted)
        .child(top)
        .child(
            col().key("settings-nav-scroll").w_full().grow(1.0).scroll(ScrollSpec { stick_bottom: false }).child(list),
        )
}

/// The strip at the top of both columns that drags the window; taller where the window buttons are drawn over it,
/// the same on both sides so the page's title lines up with the list's.
fn drag_h(leading: f32) -> f32 {
    if leading > 0.0 { 48.0 } else { 12.0 }
}

fn page(s: &Host, p: &Pal, leading: f32) -> El {
    let f = &s.settings;
    let name = SECTIONS.iter().find(|x| x.tab == f.tab).map_or("", |x| x.name);
    let mut body = col()
        .key(format!("settings-page-{name}"))
        .w_full()
        .max_w(PAGE_W)
        .px(32.0)
        .pt(8.0)
        .pb(48.0)
        .gap(32.0);
    // A subscription's page opens inside Providers, so its heading is the subscription's with the way back above it.
    let managing = f.accounts.managing.as_deref().filter(|_| f.tab == Tab::Providers);
    let heading = el().key("settings-heading").child(text(managing.map_or_else(|| name.to_owned(), |kind| crate::subscriptions::name_of(s, kind))).font(TextStyle::new(24.0, 600.0)).color(p.text));
    body = if managing.is_some() {
        body.child(col().key("settings-heading-back").gap(8.0).child(crate::discover::back(p, "settings-back-providers", name, |s| s.leave_accounts())).child(heading))
    } else {
        body.child(heading)
    };
    if let Some(said) = &s.said {
        body = body.child(
            el().key("said")
                .w_full()
                .px(12.0)
                .py(8.0)
                .radius(10.0)
                .fill(p.layer2)
                .child(text(said.clone()).color(p.muted).wrap_anywhere().w_full()),
        );
    }
    let sections = match f.tab {
        Tab::Profile => profile(s, p),
        Tab::General => crate::general::view(s, p),
        Tab::Look => crate::look::view(s, p),
        Tab::Notch => crate::notch::view(s, p),
        Tab::BotDock => crate::bot_dock::page::view(s, p),
        // The subscriptions are how bots reach their models too, so they sit with the providers, under the model
        // choices that use them; each one's added accounts are on a page of its own, opened from its row.
        Tab::Providers if managing.is_some() => crate::accounts::manage_page(s, p, managing.unwrap_or_default()),
        Tab::Providers => crate::defaults::cards(s, p)
            .into_iter()
            .chain(crate::bot_models::cards(s, p))
            .chain(crate::subscriptions::section(s, p))
            .chain(providers(s, p))
            .collect(),
        Tab::Services => crate::ai_services::view(s, p),
        Tab::Memory => memory_page::view(s, p),
        Tab::Connections => crate::connect::connections(s, p),
        Tab::Vault => crate::vault_access::bots(s, p).into_iter().chain(crate::vault_logins::view(s, p)).chain(crate::vault_managers::view(s, p)).chain(crate::vault_contacts::view(s, p)).chain(crate::vault_payment::view(s, p)).chain(crate::vault_keys::view(s, p)).chain(crate::vault_apis::view(s, p)).chain(crate::vault_access::server(s, p)).chain(crate::vault_access::uses(s, p)).chain(crate::vault_seal::view(s, p)).collect(),
        Tab::Notices => crate::notices::section(s, p),
        Tab::WhatsApp => crate::whatsapp::section(s, p),
        Tab::Routines => routines(s, p),
        Tab::Groups => groups(s, p),
        Tab::People => people(s, p),
        Tab::Usage => crate::usage::section(s, p),
        Tab::Problems => crate::problems::section(s, p),
        Tab::Connection => connection(s, p),
        Tab::Import => crate::leafbot_import::view(s, p).into_iter().chain(crate::assistant_import::transfer::view(s, p)).chain(std::iter::once(crate::assistant_import::card_of(s, p))).collect(),
        Tab::Features => crate::features::view(s, p),
        Tab::About => about(s, p),
        Tab::ThisMac => crate::this_mac::settings(s, p),
    };
    col()
        .key("settings-main")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .child(el().key("settings-main-drag").w_full().h(drag_h(leading)).window_drag())
        .child(
            col().key("settings-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec { stick_bottom: false })
                .child(col().key("settings-center").w_full().items_center().child(body.children(sections))),
        )
}

/// A part of a section: its title and a hint over a bordered box of rows, a line between each.
pub(crate) fn card(p: &Pal, key: &str, title: Option<&str>, hint: Option<String>, rows: Vec<El>) -> El {
    let mut out = col().key(key.to_owned()).w_full().gap(6.0);
    if let Some(t) = title {
        out = out.child(text(t.to_owned()).font(TextStyle::new(14.0, 500.0)).color(p.text));
    }
    if let Some(h) = hint {
        out = out.child(text(h).font(type_::LABEL).color(p.muted).wrap());
    }
    let mut boxed = col().key("box").w_full().radius(16.0).fill(p.layer1).border(1.0, p.border);
    for (i, r) in rows.into_iter().enumerate() {
        if i > 0 {
            boxed = boxed.child(el().key(format!("rule-{i}")).w_full().h(1.0).fill(p.border_muted));
        }
        boxed = boxed.child(r);
    }
    out.child(boxed)
}

/// A row of a card: what it is with a hint under it, and on the right what changes it.
pub(crate) fn item(p: &Pal, key: &str, lead: Option<El>, label: impl Into<String>, hint: Option<String>, controls: Vec<El>) -> El {
    let mut words = col().key("words").grow(1.0).min_w(0.0).gap(2.0).child(text(label.into()).color(p.text).wrap());
    if let Some(h) = hint {
        words = words.child(text(h).font(type_::LABEL).color(p.muted).wrap());
    }
    let head = row().key("item-head").grow(1.0).flex_basis(shell::ITEM_WORDS).min_w(0.0).gap(12.0).center_y().children(lead).child(words);
    row()
        .key(key.to_owned())
        .w_full()
        .min_h(56.0)
        .px(16.0)
        .py(12.0)
        .gap(12.0)
        .center_y().flex_wrap()
        .child(head)
        .children(controls)
}

/// A card's only row when it has nothing to list.
pub(crate) fn empty(p: &Pal, key: &str, words: &str) -> El {
    el().key(key.to_owned()).w_full().px(16.0).py(16.0).child(text(words.to_owned()).color(p.muted).wrap())
}

/// A value shown on the right of a row.
pub(crate) fn value(p: &Pal, words: impl Into<String>) -> El {
    text(words.into()).color(p.muted).truncate().max_w(320.0)
}

/// A small word beside a name, such as "siz".
pub(crate) fn tag(p: &Pal, key: &str, words: &str) -> El {
    el().key(key.to_owned())
        .px(8.0)
        .py(2.0)
        .radius(8.0)
        .fill(p.layer3)
        .child(text(words.to_owned()).font(type_::LABEL).color(p.muted))
}

fn initials(name: &str) -> String {
    name.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect::<String>().to_uppercase()
}

/// A one-line field inside a row, sent with Enter or the button beside it.
pub(crate) fn inline_field(
    p: &Pal,
    key: &str,
    placeholder: &str,
    value: &TextEdit,
    get: fn(&mut Host) -> &mut TextEdit,
    submit: fn(&mut Host),
) -> El {
    el().key(format!("{key}-box"))
        .grow(1.0)
        .min_w(0.0)
        .px(12.0)
        .py(8.0)
        .radius(10.0)
        .fill(p.layer2)
        .border(1.0, p.border_muted)
        .child(
            text_input(value, type_::BODY)
                .key(format!("{key}-input"))
                .label(placeholder.to_owned())
                .single_line()
                .grow(1.0)
                .color(p.text)
                .placeholder(placeholder, p.faint)
                .on_edit(get)
                .on_submit(move |s: &mut Host, _| submit(s)),
        )
}

fn role_words(role: &protocol::account::Role) -> &'static str {
    match role {
        protocol::account::Role::Owner => t!("settings_role_owner"),
        protocol::account::Role::Admin => t!("settings_role_admin"),
        _ => t!("settings_role_member"),
    }
}

fn profile(s: &Host, p: &Pal) -> Vec<El> {
    let Some(me) = &s.me else { return vec![panels::faint(p, t!("settings_connecting"))] };
    let role = s.people.iter().find(|x| x.id == me.id).map_or("", |x| role_words(&x.role));
    let mine = s.store.bots().iter().filter(|b| b.owner.as_deref().is_none_or(|o| o == me.id)).count();
    crate::profile_page::view(s, p, role, plural!("settings_bots_count", mine))
}

/// The model providers codezal bots use: those with a key, then those that can be given one.
pub(crate) fn providers(s: &Host, p: &Pal) -> Vec<El> {
    let Some(list) = &s.settings.providers else { return vec![panels::faint(p, t!("settings_loading"))] };
    let (on, off): (Vec<&protocol::Provider>, Vec<&protocol::Provider>) = list.iter().partition(|x| x.set);
    let mut rows: Vec<El> = on.iter().map(|x| provider(s, p, x)).collect();
    if rows.is_empty() {
        rows.push(empty(p, "providers-none", t!("settings_providers_none")));
    }
    let mut out = vec![card(
        p,
        "providers-on",
        Some(t!("settings_providers_on")),
        Some(t!("settings_providers_hint").into()),
        rows,
    )];
    if !off.is_empty() {
        out.push(card(
            p,
            "providers-off",
            Some(t!("settings_providers_off")),
            None,
            off.iter().map(|x| provider(s, p, x)).collect(),
        ));
    }
    out
}

/// One provider's row, and under it its key form while that is being written.
fn provider(s: &Host, p: &Pal, pr: &protocol::Provider) -> El {
    let f = &s.settings;
    let letter = pr.name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
    let mark = el()
        .key("mark")
        .w(36.0)
        .h(36.0)
        .radius(10.0)
        .fill(p.layer3)
        .center()
        .child(text(letter).font(TextStyle::new(15.0, 600.0)).color(p.text));
    let detail = match (pr.set, &pr.base_url) {
        (true, Some(url)) => t!("settings_provider_url", url = url),
        (true, None) => t!("settings_provider_saved").into(),
        _ => t!("settings_provider_not").into(),
    };
    let set = pr.id.clone();
    let mut controls = vec![
        button(
            p,
            &format!("provider-set-{}", pr.id),
            if pr.set { t!("settings_provider_change") } else { t!("settings_provider_add_key") },
            Variant::Neutral,
            None,
            true,
        )
        .on_press(move |s: &mut Host| {
            s.settings.provider = Some(set.clone());
            s.settings.key = TextEdit::new("").secure();
            s.settings.base_url = TextEdit::new("");
        }),
    ];
    if pr.set {
        let (id, name) = (pr.id.clone(), pr.name.clone());
        controls.push(
            button(p, &format!("provider-del-{}", pr.id), t!("settings_remove"), Variant::GhostMuted, None, true).on_press(
                move |s: &mut Host| {
                    s.asking = Some(Ask::Yes {
                        title: t!("settings_provider_remove_title").into(),
                        words: t!("settings_provider_remove_words", name = name),
                        yes: t!("settings_remove"),
                        then: YesFor::DeleteProvider(id.clone()),
                    });
                },
            ),
        );
    }
    let head = item(p, &format!("provider-{}", pr.id), Some(mark), pr.name.clone(), Some(detail), controls);
    if f.provider.as_deref() != Some(pr.id.as_str()) {
        return head;
    }
    let mut form = col().key("provider-form").w_full().px(16.0).pb(16.0).gap(8.0);
    if pr.id == "custom" {
        form = form.child(panels::field(p, "provider-url", t!("settings_provider_url_label"), &f.base_url, false, |s| {
            &mut s.settings.base_url
        }));
    }
    form = form.child(panels::field(p, "provider-key", t!("settings_provider_key"), &f.key, false, |s| &mut s.settings.key)).child(
        row()
            .key("provider-actions")
            .w_full()
            .gap(8.0)
            .child(spacer())
            .child(
                button(p, "provider-cancel", t!("settings_cancel"), Variant::Ghost, None, true)
                    .on_press(|s: &mut Host| s.settings.provider = None),
            )
            .child(
                button(p, "provider-save", t!("settings_save"), Variant::Submit, None, true)
                    .on_press(|s: &mut Host| s.save_provider()),
            ),
    );
    col().key(format!("provider-open-{}", pr.id)).w_full().child(head).child(form)
}

/// Every routine of the person's bots: its bot, its schedule and its switch; the row opens it.
fn routines(s: &Host, p: &Pal) -> Vec<El> {
    // An archived bot's routines do not run (the server skips them) and come back with it.
    let archived = |r: &&protocol::Routine| s.store.bots().iter().any(|b| b.id == r.bot && b.archived == Some(true));
    let mut list: Vec<&protocol::Routine> = s.store.routines().iter().filter(|r| !r.follows_work && !archived(r)).collect();
    let troubled = list.iter().filter(|r| s.routine_trouble(&r.id) > 0).count();
    let only = s.settings.routines_needing_look && troubled > 0;
    if only {
        list.retain(|r| s.routine_trouble(&r.id) > 0);
    }
    list.sort_by_key(|r| (!r.enabled, r.next_run_at.unwrap_or(i64::MAX)));
    if list.is_empty() {
        return vec![card(
            p,
            "routines",
            None,
            None,
            vec![empty(p, "routines-none", t!("settings_routines_none"))],
        )];
    }
    let rows: Vec<El> = list
        .into_iter()
        .map(|r| {
            let bot = s.store.bots().iter().find(|b| b.id == r.bot);
            let who = bot.map_or("?", |b| b.name.as_str());
            let (toggle, page, bot_id) = (r.id.clone(), r.id.clone(), r.bot.clone());
            let mut face = el().key("routine-face").w(28.0).h(28.0);
            if let Some(b) = bot {
                face = face.child(shell::avatar(b, 28.0));
            }
            let trouble = s.routine_trouble(&r.id);
            if trouble > 0 {
                face = face.child(
                    el().key("routine-trouble")
                        .label(if trouble == 2 { t!("settings_routine_failing") } else { t!("settings_routine_look") })
                        .pin(Some(-2.0), None, None, Some(-2.0))
                        .w(10.0)
                        .h(10.0)
                        .radius(5.0)
                        .fill(if trouble == 2 { p.danger } else { p.warning })
                        .border(2.0, p.layer1),
                );
            }
            item(
                p,
                &format!("routine-{}", r.id),
                Some(face),
                r.name.clone(),
                Some(format!("{who} · {}", panels::schedule_words(&r.schedule))),
                vec![
                    shell::switch(p, &format!("routine-on-{}", r.id), r.enabled)
                        .on_press(move |s: &mut Host| s.routine(toggle.clone(), "toggle")),
                ],
            )
            .role("button")
            .label(t!("settings_routine_open", name = r.name))
            .hover(p.layer2)
            .on_press(move |s: &mut Host| s.open_routine(Some(&page), &bot_id))
        })
        .collect();
    let mut out: Vec<El> = crate::routine_findings::all(s, p).into_iter().collect();
    let any_on = s.store.routines().iter().any(|r| r.enabled && !r.follows_work);
    // With none on, the routines "Pause all" switched off can be put back, however long ago; an archived bot's are not
    // shown here, so they do not count.
    let held = !any_on && s.store.routines().iter().filter(|r| !archived(r)).any(|r| s.settings.routines_held.contains(&r.id));
    if troubled > 0 || any_on || held {
        let chip = |key: &str, words: String, on: bool, to: bool| {
            button(p, key, &words, if on { Variant::Neutral } else { Variant::Ghost }, None, true).on_press(move |s: &mut Host| s.settings.routines_needing_look = to)
        };
        let mut bar = row().key("routines-filter").w_full().gap(6.0).center_y();
        if troubled > 0 {
            bar = bar
                .child(chip("routines-all", t!("settings_routines_all").into(), !only, false))
                .child(chip("routines-look", plural!("settings_routines_needing_look", troubled), only, true));
        }
        if any_on {
            // Every routine off at once, before a trip or while a service is down; the note's Undo puts them back.
            bar = bar.child(spacer()).child(
                button(p, "routines-pause-all", t!("settings_routines_pause_all"), Variant::Ghost, None, true).on_press(|s: &mut Host| s.pause_all_routines()),
            );
        } else if held {
            bar = bar.child(spacer()).child(
                button(p, "routines-resume-paused", t!("settings_routines_resume_paused"), Variant::Ghost, None, true)
                    .on_press(|s: &mut Host| s.resume_routines(vec![])),
            );
        }
        out.push(bar);
    }
    out.push(card(p, "routines", None, None, rows));
    out.extend(crate::routine_days::view(s, p));
    out.push(routine_feed(s, p));
    out
}

/// The address a calendar app subscribes to, to show the coming runs among the person's own events.
fn routine_feed(s: &Host, p: &Pal) -> El {
    let small = crate::routine_settings::small_button;
    let mut buttons = row().key("routine-feed-buttons").w_full().gap(8.0);
    match s.settings.routine_feed.as_ref().and_then(|f| f.path.as_deref()) {
        None => {
            buttons = buttons.child(small(p, "routine-feed-new", t!("settings_routine_feed_new"), &shell::CALENDAR, true).on_press(|s: &mut Host| s.routine_feed(true)));
        }
        Some(path) => {
            let url = format!("{}{path}", s.api.endpoint().base);
            buttons = buttons
                .child(small(p, "routine-feed-copy", t!("settings_routine_feed_copy"), &shell::COPY, true).on_press(move |_: &mut Host, tx: &mut Tx| tx.copy(url.clone())))
                .child(spacer())
                .child(small(p, "routine-feed-renew", t!("settings_routine_feed_renew"), &shell::HISTORY, true).on_press(|s: &mut Host| s.routine_feed(true)))
                .child(small(p, "routine-feed-drop", t!("settings_routine_feed_drop"), &shell::TRASH, true).on_press(|s: &mut Host| s.routine_feed(false)));
        }
    }
    card(p, "routine-feed", Some(t!("settings_routine_feed")), Some(t!("settings_routine_feed_hint").into()), vec![buttons.child(spacer())])
}

/// The person's folders, a new one, and the bots they archived.
fn groups(s: &Host, p: &Pal) -> Vec<El> {
    let mut rows = vec![
        row()
            .key("group-new")
            .w_full()
            .px(16.0)
            .py(12.0)
            .gap(8.0)
            .center_y()
            .child(inline_field(
                p,
                "group-name",
                t!("settings_group_name"),
                &s.settings.group_name,
                |s| &mut s.settings.group_name,
                |s| s.add_group(),
            ))
            .child(
                button(p, "group-add", t!("settings_group_add"), Variant::Neutral, None, true)
                    .on_press(|s: &mut Host| s.add_group()),
            ),
    ];
    let folders: Vec<&protocol::Group> = s.store.groups().iter().filter(|g| g.kind.is_none()).collect();
    for g in folders.iter().copied() {
        let n = s
            .store
            .bots()
            .iter()
            .filter(|b| b.archived != Some(true) && b.group.as_deref() == Some(g.id.as_str()))
            .count();
        let (id, name) = (g.id.clone(), g.name.clone());
        rows.push(item(
            p,
            &format!("group-{}", g.id),
            Some(icon(&shell::FOLDER, 16.0).color(p.muted)),
            g.name.clone(),
            Some(plural!("settings_bots_count", n)),
            vec![button(p, &format!("group-del-{}", g.id), t!("settings_delete"), Variant::GhostMuted, None, true).on_press(
                move |s: &mut Host| {
                    s.asking = Some(Ask::Yes {
                        title: t!("settings_group_delete_title").into(),
                        words: t!("settings_group_delete_words", name = name),
                        yes: t!("settings_delete"),
                        then: YesFor::DeleteGroup(id.clone()),
                    });
                },
            )],
        ));
    }
    if folders.is_empty() {
        rows.push(empty(p, "groups-none", t!("settings_groups_none")));
    }
    vec![
        crate::spaces::settings_card(s, p),
        card(
            p,
            "groups",
            Some(t!("settings_groups_title")),
            Some(t!("settings_groups_hint").into()),
            rows,
        ),
        archived::card_of(s, p),
    ]
}

/// Everyone on the server, with their role.
fn people(s: &Host, p: &Pal) -> Vec<El> {
    let me = s.me.as_ref().map(|m| m.id.as_str());
    let rows = s
        .people
        .iter()
        .flat_map(|x| {
            let tile = el()
                .key("person-tile")
                .w(36.0)
                .h(36.0)
                .radius(10.0)
                .fill(p.layer3)
                .center()
                .child(text(initials(&x.name)).font(TextStyle::new(13.0, 600.0)).color(p.text));
            let mut controls = Vec::new();
            if Some(x.id.as_str()) == me {
                controls.push(tag(p, "you", t!("settings_you_tag")));
            }
            controls.extend(crate::person_invite::control(s, p, x));
            controls.extend(crate::person_invite::member(s, p, x));
            controls.extend(crate::person_invite::role(s, p, x));
            controls.extend(crate::person_invite::remove(s, p, x));
            // Someone brought from a backup signs in with no account until they accept an invite.
            let words = match x.linked {
                _ if x.guest => crate::sharing::guest_words(x).unwrap_or_default().to_owned(),
                Some(false) if x.role != protocol::account::Role::Owner => t!("settings_people_no_account", role = role_words(&x.role)),
                _ => role_words(&x.role).to_owned(),
            };
            [Some(item(p, &format!("person-{}", x.id), Some(tile), x.name.clone(), Some(words), controls)), crate::person_invite::form(s, p, x)]
                .into_iter()
                .flatten()
        })
        .collect();
    let mut out = vec![
        card(p, "people", None, Some(t!("settings_people_hint").into()), rows),
        panels::faint(
            p,
            t!("settings_people_invite"),
        ),
    ];
    out.extend(access_changes(s, p));
    out
}

/// Who changed who may do what, newest first: for the server's managers, who alone are given it.
fn access_changes(s: &Host, p: &Pal) -> Option<El> {
    let page = s.settings.access_changes.as_ref()?;
    let mut rows: Vec<El> = page
        .changes
        .iter()
        .map(|c| {
            let what = access_words(&c.action);
            let label = match &c.name {
                Some(name) => format!("{what}: {name}"),
                None => what.to_owned(),
            };
            let who = c.actor_name.clone().unwrap_or_else(|| t!("settings_access_server").to_owned());
            let mut hint = format!("{who} · {}", crate::routine::when_words(c.at));
            if !c.fields.is_empty() {
                hint.push_str(&format!(" · {}", c.fields.join(", ")));
            }
            item(p, &format!("access-{}", c.id), None, label, Some(hint), vec![])
        })
        .collect();
    if rows.is_empty() {
        rows.push(empty(p, "access-none", t!("settings_access_none")));
    }
    if let Some(last) = page.changes.last().filter(|_| page.more) {
        let before = last.id;
        rows.push(crate::routine_settings::small_button(p, "access-older", t!("settings_access_older"), &shell::HISTORY, true).on_press(move |s: &mut Host| s.load_access_changes(Some(before))));
    }
    Some(card(p, "access-log", Some(t!("settings_access_title")), Some(t!("settings_access_hint").into()), rows))
}

fn access_words(action: &str) -> &'static str {
    match action {
        "bot.access" => t!("settings_access_bot_access"),
        "bot.sharing" => t!("settings_access_bot_sharing"),
        "bot.deleted" => t!("settings_access_bot_deleted"),
        "person.role" => t!("settings_access_person_role"),
        "person.removed" => t!("settings_access_person_removed"),
        "person.invited" => t!("settings_access_person_invited"),
        "invite.revoked" => t!("settings_access_invite_revoked"),
        "person.limits" => t!("settings_access_person_limits"),
        "skill.shared" => t!("settings_access_skill_shared"),
        "skill.changed" => t!("settings_access_skill_changed"),
        "skill.unshared" => t!("settings_access_skill_unshared"),
        "settings.changed" => t!("settings_access_settings"),
        "connection.added" => t!("settings_access_connection_added"),
        "connection.deleted" => t!("settings_access_connection_deleted"),
        "mail.recipients" => t!("settings_access_mail"),
        "bot.delegation" => t!("settings_access_bot_delegation"),
        "bot.checks" => t!("settings_access_bot_checks"),
        "bot.taskWorktrees" => t!("settings_access_bot_own_branch"),
        "bot.cases" => t!("settings_access_bot_cases"),
        "bot.github" => t!("settings_access_bot_github"),
        "bot.lessons" => t!("settings_access_bot_lessons"),
        "group.brief" => t!("settings_access_group_brief"),
        "ask_key.created" => t!("settings_access_ask_key_created"),
        "ask_key.deleted" => t!("settings_access_ask_key_deleted"),
        "group.routing" => t!("settings_access_group_routing"),
        "bot.fallbacks" => t!("settings_access_bot_fallbacks"),
        "bot.admin" => t!("settings_access_bot_admin"),
        "bot.restored" => t!("settings_access_bot_restored"),
        "bot.suggestion" => t!("settings_access_bot_suggestion"),
        "bot.admin_ended" => t!("settings_access_bot_admin_ended"),
        "template.used" => t!("settings_access_team"),
        "bot.linked" => t!("linked_access_on"),
        "bot.unlinked" => t!("linked_access_off"),
        "doctor.repaired" => t!("settings_access_doctor"),
        "webhook.created" => t!("settings_access_webhook_created"),
        "webhook.changed" => t!("settings_access_webhook_changed"),
        "webhook.deleted" => t!("settings_access_webhook_deleted"),
        "device.paired" => t!("factor_log_paired"),
        "device.key" => t!("factor_log_key"),
        "device.refused" => t!("factor_log_refused"),
        "access_key.changed" => t!("factor_log_access_key"),
        "second_factor.on" => t!("factor_log_on"),
        "second_factor.off" => t!("factor_log_off"),
        "second_factor.recovery_used" => t!("factor_log_recovery"),
        "second_factor.new_recovery" => t!("factor_log_new_recovery"),
        "second_factor.wrong_codes" => t!("factor_log_wrong"),
        "vault.limited" => t!("settings_access_vault_limited"),
        "vault.unlimited" => t!("settings_access_vault_unlimited"),
        "vault.granted" => t!("settings_access_vault_granted"),
        "vault.revoked" => t!("settings_access_vault_revoked"),
        "routine.created" => t!("settings_access_routine_created"),
        "routine.changed" => t!("settings_access_routine_changed"),
        "routine.paused" => t!("settings_access_routine_paused"),
        "routine.resumed" => t!("settings_access_routine_resumed"),
        "routine.deleted" => t!("settings_access_routine_deleted"),
        _ => t!("settings_access_other"),
    }
}

/// The servers this app can open, the one open now, pairing another device and the devices signed in.
fn connection(s: &Host, p: &Pal) -> Vec<El> {
    let f = &s.settings;
    let arrival = crate::servers::linked::arrival(s, p);
    let servers = crate::servers::list::server_list(s, p);
    let server = card(
        p,
        "server",
        Some(t!("settings_open_server")),
        None,
        vec![
            item(p, "server-address", None, t!("settings_address"), None, vec![value(p, s.endpoint.base.clone())]),
            item(
                p,
                "server-state",
                None,
                t!("settings_state"),
                None,
                vec![value(p, if s.connected { t!("settings_state_connected") } else { t!("settings_connecting") })],
            ),
        ],
    );
    let pair = match &f.pair {
        None => item(
            p,
            "pair",
            None,
            t!("settings_qr"),
            Some(t!("settings_qr_hint").into()),
            vec![
                button(p, "pair-show", t!("settings_qr_show"), Variant::Neutral, None, true)
                    .on_press(|s: &mut Host| s.pair()),
            ],
        ),
        Some((link, width, dark)) => col()
            .key("pair-open")
            .w_full()
            .padding(16.0)
            .gap(10.0)
            .child(row().key("pair-qr").w_full().child(spacer()).child(crate::pairing::qr(*width, dark)).child(spacer()))
            .child(panels::faint(
                p,
                t!("settings_qr_scan"),
            ))
            .child(text(link.clone()).font(type_::LABEL).color(p.muted).wrap_anywhere())
            .child(row().key("pair-again").w_full().child(spacer()).child(
                button(p, "pair-new", t!("settings_qr_new"), Variant::Ghost, None, true).on_press(|s: &mut Host| s.pair()),
            )),
    };
    let pair = card(
        p,
        "pair",
        Some(t!("settings_pair_title")),
        Some(t!("settings_pair_hint").into()),
        vec![pair],
    );
    let now = crate::now_ms();
    let devices = match &f.sessions {
        None => vec![empty(p, "sessions-wait", t!("settings_loading"))],
        Some(list) if list.is_empty() => vec![empty(p, "sessions-none", t!("settings_sessions_none"))],
        Some(list) => list
            .iter()
            .map(|x| {
                let id = x.id.clone();
                let control = if x.current {
                    tag(p, "this", t!("settings_this_device"))
                } else {
                    button(p, &format!("session-end-{}", x.id), t!("settings_session_end"), Variant::GhostMuted, None, true)
                        .on_press(move |s: &mut Host| s.end_session(id.clone()))
                };
                item(
                    p,
                    &format!("session-{}", x.id),
                    None,
                    x.device.clone(),
                    Some(t!("settings_last_used", time = shell::short_time(x.last_seen_at, now))),
                    vec![control],
                )
            })
            .collect(),
    };
    let cards = vec![servers, crate::openrustbot::account_card(s, p), server, crate::home_exit::card_for(s, p), pair, card(p, "sessions", Some(t!("settings_sessions_title")), None, devices), crate::second_factor::card_of(s, p), crate::ask_keys::card_of(s, p)];
    // A bot on its way here comes first.
    [arrival, cards].concat()
}

fn about(s: &Host, p: &Pal) -> Vec<El> {
    // The icon in the colour picked for it, as the Dock shows it; sharp at twice the size it is drawn.
    let logo = crate::app_icon::picture(s.prefs.app_icon, 128).map(|px| el().key("about-icon").w(64.0).h(64.0).pixels(&px));
    vec![
        row().key("about-head").w_full().gap(16.0).center_y().children(logo).child(
            col()
                .key("about-words")
                .gap(2.0)
                .child(text("OpenRustBot").font(TextStyle::new(20.0, 600.0)).color(p.text))
                .child(text(t!("settings_version", version = env!("CARGO_PKG_VERSION"))).color(p.muted)),
        ),
        crate::updates::view(s, p),
        card(
            p,
            "license",
            Some(t!("settings_license")),
            None,
            vec![
                item(
                    p,
                    "license-own",
                    None,
                    "OpenRustBot",
                    Some(t!("settings_license_own").into()),
                    vec![],
                ),
                item(
                    p,
                    "license-others",
                    None,
                    t!("settings_third_party"),
                    Some(t!("settings_third_party_hint").into()),
                    vec![],
                ),
            ],
        ),
    ]
}

impl Host {
    /// Keeps this computer's choices for the next run; a failed save says the choice lasts until then.
    /// Shows the app in `picked` (a language's id), or in the computer's language for `None`, and asks the server's
    /// texts in it from now on. What was read in the last language (the catalog's words) is read again.
    pub(crate) fn set_language(&mut self, picked: Option<&'static str>) {
        self.prefs.language = picked;
        let id = crate::text::choose(picked);
        self.api = self.api.clone().with_language(id);
        self.at_computer_anew();
        self.discover.catalog = None;
        self.save_prefs();
        self.rebuild();
    }

    pub(crate) fn save_prefs(&mut self) {
        if let Err(e) = self.prefs.save() {
            self.said = Some(t!("settings_pref_unsaved", error = e));
        }
    }

    pub(crate) fn open_tab(&mut self, tab: Tab) {
        self.settings.tab = tab;
        self.settings.accounts.managing = None;
        self.said = None;
        match tab {
            Tab::Usage => self.load_usage(),
            Tab::Problems => self.load_problems(),
            Tab::Providers => {
                self.load_subscriptions_quietly();
                self.load_accounts();
                self.load_defaults();
                self.load_bot_models();
            }
            Tab::Connections => self.load_connections(),
            Tab::Vault => self.load_vault(),
            Tab::Notices => self.load_push(),
            Tab::WhatsApp => self.open_whatsapp_page(),
            Tab::Import => {
                self.load_leafbot_import();
                self.load_transfer_import();
            }
            Tab::Connection => {
                self.openrustbot_open();
                self.check_here();
            }
            _ => {}
        }
    }

    fn add_group(&mut self) {
        let name = self.settings.group_name.text.trim().to_owned();
        if name.is_empty() {
            self.said = Some(t!("settings_group_needs_name").into());
            return;
        }
        self.settings.group_name = TextEdit::new("");
        let api = self.api.clone();
        self.job(async move {
            api.new_group(&name).await?;
            Ok(panels::Loaded::Said(t!("settings_group_added", name = name)))
        });
    }
}
