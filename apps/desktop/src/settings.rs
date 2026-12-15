//! The settings over the whole window: on the left the sections in a few short groups with a search over them, on
//! the right the section picked. A long single page made each part hard to find; a list of named sections lets the
//! person go straight to one and keeps each page short.

use crate::text::{plural, t};
use crate::panels::{self, Screen, Tab};
use crate::ui::{self, Ask, YesFor};
use crate::{Host, shell};
use rune::tok::type_;
use rune::{Color, El, Icon, ScrollSpec, TextEdit, TextStyle, Tx, col, el, icon, row, spacer, text, text_input};
use rune_kit::{Select, SelectAppearance};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

const NAV_W: f32 = 256.0;
const PAGE_W: f32 = 768.0;

/// A section: what it is, its name, the group it sits in, its icon and other words that find it.
pub(crate) struct Section {
    pub(crate) tab: Tab,
    pub(crate) name: &'static str,
    group: &'static str,
    icon: &'static Icon,
    words: &'static str,
}

/// The sections in the order Settings lists them, named in the language now shown. A value of its own rather than a
/// `const` array, because a text is looked up when it is drawn.
pub(crate) struct Sections;

pub(crate) const SECTIONS: Sections = Sections;

impl Sections {
    pub(crate) fn iter(&self) -> std::vec::IntoIter<Section> {
        let ai = t!("settings_group_ai");
        let bots = t!("settings_group_bots");
        let people = t!("settings_group_people");
        let server = t!("settings_group_server");
        vec![
            Section { tab: Tab::Profile, name: t!("settings_section_profile"), group: "", icon: &shell::USER_ROUND, words: t!("settings_words_profile") },
            Section { tab: Tab::General, name: t!("settings_section_general"), group: "", icon: &shell::SLIDERS, words: t!("settings_words_general") },
            Section { tab: Tab::Providers, name: t!("settings_section_providers"), group: ai, icon: &shell::CPU, words: t!("settings_words_providers") },
            Section { tab: Tab::Services, name: t!("settings_section_services"), group: ai, icon: &crate::voice::AUDIO_LINES, words: t!("settings_words_services") },
            Section { tab: Tab::Memory, name: t!("settings_section_memory"), group: ai, icon: &shell::BRAIN, words: t!("settings_words_memory") },
            Section { tab: Tab::Connections, name: t!("settings_section_connections"), group: ai, icon: &shell::PLUG, words: t!("settings_words_connections") },
            Section { tab: Tab::Vault, name: t!("settings_section_vault"), group: ai, icon: &shell::KEY_ROUND, words: t!("settings_words_vault") },
            Section { tab: Tab::Routines, name: t!("settings_section_routines"), group: bots, icon: &shell::CLOCK, words: t!("settings_words_routines") },
            Section { tab: Tab::Groups, name: t!("settings_section_groups"), group: bots, icon: &shell::FOLDER, words: t!("settings_words_groups") },
            Section { tab: Tab::WhatsApp, name: t!("whatsapp_title"), group: bots, icon: &shell::MESSAGE_CIRCLE, words: t!("whatsapp_words") },
            Section { tab: Tab::ThisMac, name: t!("this_mac_section"), group: bots, icon: &shell::MONITOR, words: t!("this_mac_words") },
            Section { tab: Tab::People, name: t!("settings_section_people"), group: people, icon: &shell::USERS, words: t!("settings_words_people") },
            Section { tab: Tab::Notices, name: t!("settings_section_notices"), group: people, icon: &shell::BELL, words: t!("settings_words_notices") },
            Section { tab: Tab::Usage, name: t!("settings_section_usage"), group: server, icon: &shell::CHART, words: t!("settings_words_usage") },
            Section { tab: Tab::Connection, name: t!("settings_section_connection"), group: server, icon: &shell::LINK, words: t!("settings_words_connection") },
            Section { tab: Tab::Import, name: t!("settings_section_import"), group: server, icon: &shell::FOLDER, words: t!("settings_words_import") },
            Section { tab: Tab::About, name: t!("settings_section_about"), group: server, icon: &shell::INFO, words: t!("settings_words_about") },
        ]
        .into_iter()
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.iter().len()
    }
}

/// The section of that name, for opening one from the command line.
pub fn tab_named(name: &str) -> Option<Tab> {
    let name = name.to_lowercase();
    // A whole name first: "Bağlantı" is also the start of "Bağlantılar", which comes before it.
    let exact = SECTIONS.iter().find(|x| x.name.to_lowercase() == name);
    exact.or_else(|| SECTIONS.iter().find(|x| x.name.to_lowercase().starts_with(&name))).map(|x| x.tab)
}

/// Whether a section's name or its words hold every word typed, case and Turkish dots aside.
fn matches(section: &Section, find: &str) -> bool {
    // `İ` is folded before lowering, which would turn it into an `i` with a combining dot.
    let fold = |s: &str| s.replace(['İ', 'I'], "i").to_lowercase().replace('ı', "i");
    let hay = fold(&format!("{} {}", section.name, section.words));
    fold(find).split_whitespace().all(|w| hay.contains(w))
}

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
        .child(icon(&shell::CHEVRON_LEFT, 20.0).color(p.text))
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
    for x in SECTIONS.iter().filter(|x| matches(x, find)) {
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
                .fill(if on { p.layer3 } else { Color::TRANSPARENT })
                .hover(if on { p.layer3 } else { p.layer2 })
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
        .w(NAV_W)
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
    // Claude's page opens inside Providers, so its heading is Claude's with the way back above it.
    let claude = f.tab == Tab::Providers && f.accounts.managing;
    let heading = el().key("settings-heading").child(text(if claude { t!("accounts_page_title") } else { name }).font(TextStyle::new(24.0, 600.0)).color(p.text));
    body = if claude {
        body.child(col().key("settings-heading-back").gap(8.0).child(crate::discover::back(p, "settings-back-providers", name, |s| s.leave_claude())).child(heading))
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
                .child(text(said.clone()).color(p.muted).wrap()),
        );
    }
    let sections = match f.tab {
        Tab::Profile => profile(s, p),
        Tab::General => crate::general::view(s, p),
        // The subscriptions are how bots reach their models too, so they sit with the providers, under the model
        // choices that use them; Claude's added accounts are on its own page, opened from its row.
        Tab::Providers if f.accounts.managing => crate::accounts::manage_page(s, p),
        Tab::Providers => crate::defaults::cards(s, p)
            .into_iter()
            .chain(crate::subscriptions::section(s, p))
            .chain(providers(s, p))
            .collect(),
        Tab::Services => crate::ai_services::view(s, p),
        Tab::Memory => memory(s, p),
        Tab::Connections => crate::connect::connections(s, p),
        Tab::Vault => crate::vault_logins::view(s, p).into_iter().chain(crate::vault_managers::view(s, p)).chain(crate::vault_contacts::view(s, p)).chain(crate::vault_payment::view(s, p)).chain(crate::vault_keys::view(s, p)).chain(crate::vault_apis::view(s, p)).chain(crate::vault_seal::view(s, p)).collect(),
        Tab::Notices => crate::notices::section(s, p),
        Tab::WhatsApp => crate::whatsapp::section(s, p),
        Tab::Routines => routines(s, p),
        Tab::Groups => groups(s, p),
        Tab::People => people(s, p),
        Tab::Usage => crate::usage::section(s, p),
        Tab::Connection => connection(s, p),
        Tab::Import => crate::leafbot_import::view(s, p).into_iter().chain(std::iter::once(crate::assistant_import::card_of(s, p))).collect(),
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
    row()
        .key(key.to_owned())
        .w_full()
        .min_h(56.0)
        .px(16.0)
        .py(12.0)
        .gap(12.0)
        .center_y()
        .children(lead)
        .child(words)
        .children(controls)
}

/// A card's only row when it has nothing to list.
pub(crate) fn empty(p: &Pal, key: &str, words: &str) -> El {
    el().key(key.to_owned()).w_full().px(16.0).py(16.0).child(text(words.to_owned()).color(p.muted).wrap())
}

/// A value shown on the right of a row.
fn value(p: &Pal, words: impl Into<String>) -> El {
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

/// A list of choices in a field, open while `key` is the open one; picking one closes it and runs `pick`.
/// The option written at `at`; none shows as nothing chosen.
pub(crate) fn label_at<'a>(options: &[&'a str], at: usize) -> &'a str {
    options.get(at).copied().unwrap_or_default()
}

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

fn icon_press(p: &Pal, key: &str, what: &'static Icon, label: &str) -> El {
    el().key(key.to_owned())
        .role("button")
        .label(label.to_owned())
        .w(32.0)
        .h(32.0)
        .radius(16.0)
        .center()
        .hover(p.layer3)
        .child(icon(what, 16.0).color(p.muted))
}

/// The notes every bot reads about the person, then where each bot's own notes are.
fn memory(s: &Host, p: &Pal) -> Vec<El> {
    let f = &s.settings;
    let mut rows = Vec::new();
    let mut hint = t!("settings_memory_hint").to_owned();
    match &f.notes {
        None => rows.push(empty(p, "notes-wait", t!("settings_loading"))),
        Some(n) => {
            hint = t!("settings_memory_budget", used = n.essential_bytes, budget = n.essential_budget);
            for note in &n.notes {
                let (id, id2, pinned) = (note.id.clone(), note.id.clone(), note.essential);
                let mut by = (if note.origin == "bot" { t!("settings_note_by_bot") } else { t!("settings_note_by_you") }).to_owned();
                // The server still lists a note that has run out, which it no longer gives or finds.
                if note.expires_at.is_some_and(|t| t <= crate::now_ms()) {
                    by = format!("{by} · {}", t!("settings_note_ended"));
                }
                let pin_label = if pinned { t!("settings_unpin") } else { t!("settings_pin") };
                let mut pin = icon_press(p, &format!("pin-{}", note.id), &shell::PIN, pin_label)
                    .on_press(move |s: &mut Host| s.note_essential(None, id.clone(), !pinned));
                if pinned {
                    pin = pin.fill(p.layer3);
                }
                rows.push(item(
                    p,
                    &format!("note-{}", note.id),
                    None,
                    note.text.clone(),
                    Some(by),
                    vec![
                        pin,
                        icon_press(p, &format!("forget-{}", note.id), &shell::TRASH, t!("settings_delete"))
                            .on_press(move |s: &mut Host| s.forget_note(None, id2.clone())),
                    ],
                ));
            }
            if n.notes.is_empty() {
                rows.push(empty(p, "notes-none", t!("settings_notes_none")));
            }
        }
    }
    rows.push(
        row()
            .key("note-new")
            .w_full()
            .px(16.0)
            .py(12.0)
            .gap(8.0)
            .center_y()
            .child(inline_field(
                p,
                "note-field",
                t!("settings_note_placeholder"),
                &f.note,
                |s| &mut s.settings.note,
                |s| s.add_note(None),
            ))
            .child(
                button(p, "note-add", t!("settings_add"), Variant::Neutral, None, true).on_press(|s: &mut Host| s.add_note(None)),
            ),
    );
    let mut out = vec![card(p, "notes-you", Some(t!("settings_notes_you")), Some(hint), rows)];
    out.extend(crate::memory_settings::cards(s, p));
    out.extend(crate::memory_flags::card(s, p));
    out.extend(crate::note_history::card(s, p));
    let bots: Vec<&protocol::Bot> = s.store.bots().iter().filter(|b| b.archived != Some(true)).collect();
    if !bots.is_empty() {
        let rows = bots
            .into_iter()
            .map(|b| {
                let id = b.id.clone();
                item(
                    p,
                    &format!("bot-notes-{}", b.id),
                    Some(el().key("face").w(28.0).h(28.0).child(shell::avatar(b, 28.0))),
                    b.name.clone(),
                    None,
                    vec![icon(&shell::CHEVRON_RIGHT, 16.0).color(p.muted)],
                )
                .role("button")
                .label(t!("settings_bot_notes_label", name = b.name))
                .hover(p.layer2)
                .on_press(move |s: &mut Host| s.open_bot(&id))
            })
            .collect();
        out.push(card(
            p,
            "notes-bots",
            Some(t!("settings_notes_bots")),
            Some(t!("settings_notes_bots_hint").into()),
            rows,
        ));
    }
    out
}

/// Every routine of the person's bots: its bot, its schedule and its switch; the row opens it.
fn routines(s: &Host, p: &Pal) -> Vec<El> {
    // An archived bot's routines do not run (the server skips them) and come back with it.
    let archived = |r: &&protocol::Routine| s.store.bots().iter().any(|b| b.id == r.bot && b.archived == Some(true));
    let mut list: Vec<&protocol::Routine> = s.store.routines().iter().filter(|r| !archived(r)).collect();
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
    let any_on = s.store.routines().iter().any(|r| r.enabled);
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
                .child(small(p, "routine-feed-copy", t!("settings_routine_feed_copy"), &shell::COPY, true).on_press_tx(move |_: &mut Host, tx: &mut Tx| tx.copy(url.clone())))
                .child(spacer())
                .child(small(p, "routine-feed-renew", t!("settings_routine_feed_renew"), &shell::HISTORY, true).on_press(|s: &mut Host| s.routine_feed(true)))
                .child(small(p, "routine-feed-drop", t!("settings_routine_feed_drop"), &shell::TRASH, true).on_press(|s: &mut Host| s.routine_feed(false)));
        }
    }
    card(p, "routine-feed", Some(t!("settings_routine_feed")), Some(t!("settings_routine_feed_hint").into()), vec![buttons.child(spacer())])
}

/// The person's folders, a new one, and the bots they archived.
fn groups(s: &Host, p: &Pal) -> Vec<El> {
    let me = s.me.as_ref().map(|m| m.id.as_str());
    let mine = |b: &&protocol::Bot| b.owner.as_deref().is_none_or(|o| Some(o) == me);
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
    // An archived bot is out of the list but keeps everything; here it comes back.
    let archived: Vec<&protocol::Bot> =
        s.store.bots().iter().filter(|b| b.archived == Some(true)).filter(mine).collect();
    let mut gone = Vec::new();
    for b in &archived {
        let id = b.id.clone();
        gone.push(item(
            p,
            &format!("archived-{}", b.id),
            Some(el().key("face").w(28.0).h(28.0).child(shell::avatar(b, 28.0))),
            b.name.clone(),
            None,
            vec![
                button(p, &format!("restore-{}", b.id), t!("settings_restore"), Variant::Neutral, None, true)
                    .on_press(move |s: &mut Host| s.restore_bot(id.clone())),
            ],
        ));
    }
    if gone.is_empty() {
        gone.push(empty(p, "archived-none", t!("settings_archived_none")));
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
        card(p, "archived", Some(t!("settings_archived_title")), None, gone),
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
            controls.extend(crate::person_invite::role(s, p, x));
            controls.extend(crate::person_invite::remove(s, p, x));
            // Someone brought from a backup signs in with no account until they accept an invite.
            let words = match x.linked {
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
        "person.role" => t!("settings_access_person_role"),
        "person.removed" => t!("settings_access_person_removed"),
        "person.invited" => t!("settings_access_person_invited"),
        "invite.revoked" => t!("settings_access_invite_revoked"),
        "person.limits" => t!("settings_access_person_limits"),
        "settings.changed" => t!("settings_access_settings"),
        "connection.added" => t!("settings_access_connection_added"),
        "connection.deleted" => t!("settings_access_connection_deleted"),
        "mail.recipients" => t!("settings_access_mail"),
        "routine.created" => t!("settings_access_routine_created"),
        "routine.changed" => t!("settings_access_routine_changed"),
        "routine.paused" => t!("settings_access_routine_paused"),
        "routine.resumed" => t!("settings_access_routine_resumed"),
        "routine.deleted" => t!("settings_access_routine_deleted"),
        _ => t!("settings_access_other"),
    }
}

/// The servers this app can open, with this computer's first; the open one is marked and the others open with a
/// press. Under them, the form that adds one.
fn server_list(s: &Host, p: &Pal) -> El {
    use crate::servers::Open;
    let f = &s.settings;
    let lead = |what: &'static Icon| {
        el().key("mark").w(36.0).h(36.0).radius(10.0).fill(p.layer3).center().child(icon(what, 18.0).color(p.text))
    };
    let control = |which: Open, key: String| {
        if which == s.open {
            tag(p, &key, t!("settings_server_open_tag"))
        } else if s.switching {
            value(p, "")
        } else {
            button(p, &key, t!("settings_server_open_button"), Variant::Neutral, None, true).on_press(move |s: &mut Host| s.open_server(which.clone()))
        }
    };
    // This computer's server is always on, while the window shows another server too.
    let away = s.open != Open::Here;
    let here = vec![control(Open::Here, "server-open-here".into())];
    let here_hint = if away && f.here_running == Some(false) { t!("settings_server_here_stopped_hint") } else { t!("settings_server_here_hint") };
    let mut rows = vec![item(p, "server-here", Some(lead(&shell::MONITOR)), t!("servers_this_computer"), Some(here_hint.into()), here)];
    if s.open == Open::Given {
        rows.push(item(
            p,
            "server-given",
            Some(lead(&shell::SERVER)),
            crate::servers::name_of(&s.endpoint.base),
            Some(t!("settings_server_given_hint").into()),
            vec![tag(p, "server-open-given", t!("settings_server_open_tag"))],
        ));
    }
    for r in &s.servers.remotes {
        let which = Open::Remote(r.id.clone());
        let mut controls = vec![control(which.clone(), format!("server-open-{}", r.id))];
        // The open one can be removed too: the window moves to this computer's server first.
        if which != s.open || !s.switching {
            let (id, name) = (r.id.clone(), r.name.clone());
            controls.push(
                button(p, &format!("server-forget-{}", r.id), t!("settings_remove"), Variant::GhostMuted, None, true).on_press(
                    move |s: &mut Host| {
                        s.asking = Some(Ask::Yes {
                            title: t!("settings_server_remove_title").into(),
                            words: t!("settings_server_remove_words", name = name),
                            yes: t!("settings_remove"),
                            then: YesFor::ForgetServer(id.clone()),
                        });
                    },
                ),
            );
        }
        rows.push(item(p, &format!("server-{}", r.id), Some(lead(&shell::SERVER)), r.name.clone(), Some(r.shown_address()), controls));
    }
    if f.server_form {
        let busy = f.server_busy;
        rows.push(
            col()
                .key("server-form")
                .w_full()
                .px(16.0)
                .pb(16.0)
                .pt(8.0)
                .gap(8.0)
                .child(panels::field(p, "server-address", t!("settings_server_address_field"), &f.server_address, false, |s| {
                    &mut s.settings.server_address
                }))
                .child(panels::field(p, "server-key", t!("settings_server_key_field"), &f.server_key, false, |s| {
                    &mut s.settings.server_key
                }))
                .child(
                    row()
                        .key("server-actions")
                        .w_full()
                        .gap(8.0)
                        .center_y()
                        .children(busy.then(|| panels::faint(p, t!("settings_server_asking"))))
                        .child(spacer())
                        .child(
                            button(p, "server-cancel", t!("settings_cancel"), Variant::Ghost, None, !busy)
                                .on_press(|s: &mut Host| s.settings.server_form = false),
                        )
                        .child(
                            button(p, "server-add", t!("settings_add"), Variant::Submit, None, !busy)
                                .on_press(|s: &mut Host| s.add_server()),
                        ),
                ),
        );
    } else {
        rows.push(
            row().key("server-more").w_full().px(16.0).py(12.0).child(
                button(p, "server-new", t!("settings_server_new"), Variant::Neutral, None, true)
                    .on_press(|s: &mut Host| s.open_server_form()),
            ),
        );
    }
    card(
        p,
        "servers",
        Some(t!("settings_servers_title")),
        Some(t!("settings_servers_hint").into()),
        rows,
    )
}

/// The servers this app can open, the one open now, pairing another device and the devices signed in.
fn connection(s: &Host, p: &Pal) -> Vec<El> {
    let f = &s.settings;
    let servers = server_list(s, p);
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
            .child(row().key("pair-qr").w_full().child(spacer()).child(panels::qr(*width, dark)).child(spacer()))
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
    vec![servers, crate::openrustbot::account_card(s, p), server, crate::home_exit::card_for(s, p), pair, card(p, "sessions", Some(t!("settings_sessions_title")), None, devices), crate::ask_keys::card_of(s, p)]
}

fn about(s: &Host, p: &Pal) -> Vec<El> {
    let logo = protocol::Bot {
        avatar: Some("object:sprout".into()),
        color: Some(shell::COLORS[0].into()),
        ..Default::default()
    };
    vec![
        row().key("about-head").w_full().gap(16.0).center_y().child(shell::avatar(&logo, 56.0)).child(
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

/// Where the look chosen here is kept between runs: the app's own data folder, also when it talks to another server.
fn theme_file() -> std::path::PathBuf {
    client::local::default_data_dir().join("desktop-theme")
}

/// The look chosen in the settings before, if any.
pub fn saved_theme() -> Option<String> {
    std::fs::read_to_string(theme_file()).ok().map(|t| t.trim().to_owned())
}

impl Host {
    pub(crate) fn set_theme(&mut self, dark: bool) {
        self.dark = dark;
        self.follow_system = false;
        self.save_theme(if dark { "dark" } else { "light" });
    }

    /// The look follows the computer's own light or dark setting from now on.
    pub(crate) fn follow_system_theme(&mut self) {
        self.follow_system = true;
        self.save_theme("system");
    }

    /// Keeps this computer's choices for the next run; a failed save says the choice lasts until then.
    /// Shows the app in `picked` (a language's id), or in the computer's language for `None`, and asks the server's
    /// texts in it from now on. What was read in the last language (the catalog's words) is read again.
    pub(crate) fn set_language(&mut self, picked: Option<&'static str>) {
        self.prefs.language = picked;
        let id = crate::text::choose(picked);
        self.api = self.api.clone().with_language(id);
        self.discover.catalog = None;
        self.save_prefs();
        self.rebuild();
    }

    pub(crate) fn save_prefs(&mut self) {
        if let Err(e) = self.prefs.save() {
            self.said = Some(t!("settings_pref_unsaved", error = e));
        }
    }

    fn save_theme(&mut self, theme: &str) {
        let file = theme_file();
        let saved = file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| std::fs::write(&file, theme));
        if let Err(e) = saved {
            self.said = Some(t!("settings_theme_unsaved", error = e));
        }
    }

    pub(crate) fn open_tab(&mut self, tab: Tab) {
        self.settings.tab = tab;
        self.settings.accounts.managing = false;
        self.said = None;
        match tab {
            Tab::Usage => self.load_usage(),
            Tab::Providers => {
                self.load_subscriptions_quietly();
                self.load_accounts();
                self.load_defaults();
            }
            Tab::Connections => self.load_connections(),
            Tab::Vault => self.load_vault(),
            Tab::Notices => self.load_push(),
            Tab::WhatsApp => self.open_whatsapp_page(),
            Tab::Import => self.load_leafbot_import(),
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

#[cfg(test)]
mod tests {
    use super::{SECTIONS, matches};

    #[test]
    fn the_search_finds_a_section_by_its_name_or_words_whatever_the_dots() {
        crate::text::for_tests();
        let found = |find: &str| SECTIONS.iter().filter(|x| matches(x, find)).map(|x| x.name).collect::<Vec<_>>();
        assert_eq!(found("KİŞİ"), ["Kişiler"]);
        assert_eq!(found("qr"), ["Bağlantı"]);
        assert_eq!(found("ISLEM"), Vec::<&str>::new());
        assert_eq!(found("").len(), SECTIONS.len());
    }
}
