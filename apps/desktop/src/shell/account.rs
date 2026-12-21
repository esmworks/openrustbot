//! The person at the foot of the left column and their account menu.

use super::*;

/// Who is signed in and their role here, at the foot of the list; it opens a menu with the servers, the profile
/// and the settings. Before a server has answered it still shows, under that server's name, so a server that
/// never answers can be left from its menu.
pub(super) fn person(s: &Host, p: &Pal) -> El {
    let (name, initials, under) = match &s.me {
        Some(me) => {
            let initials: String =
                me.name.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect::<String>().to_uppercase();
            let role = s.people.iter().find(|x| x.id == me.id).map(|x| match x.role {
                protocol::account::Role::Owner => t!("shell_role_owner"),
                protocol::account::Role::Admin => t!("shell_role_admin"),
                _ => t!("shell_role_member"),
            });
            // Until the server answers, the line under the name says so instead of the role; after that it
            // names the server too, this computer's included, so the line reads the same on every server.
            let under = match (s.connected, role) {
                (false, _) => Some(t!("shell_connecting").to_owned()),
                (true, Some(role)) => Some(t!("shell_role_server", role = role, server = s.server_name(&s.open))),
                (true, None) => Some(s.server_name(&s.open)),
            };
            (me.name.clone(), initials, under)
        }
        None => (s.server_name(&s.open), "…".to_owned(), Some(t!("shell_connecting").to_owned())),
    };
    let face = initials_face(s, p, initials);
    el().key("person-box").w_full().px(8.0).pb(8.0).pt(2.0).child(
        row()
            .key("person")
            .role("button")
            .label(t!("shell_account"))
            .w_full()
            .px(6.0)
            .py(6.0)
            .gap(10.0)
            .radius(16.0)
            .center_y()
            .fill(if s.account_menu { soft(p) } else { Color::TRANSPARENT })
            .hover(soft(p))
            .child(face)
            .child(
                col()
                    .key("who")
                    .grow(1.0)
                    .min_w(0.0)
                    .child(text(name).font(style(14.0, 500.0)).color(p.text).truncate())
                    .children(under.map(|r| text(r).font(style(13.0, 400.0)).color(p.muted).truncate())),
            )
            .child(icon(&CHEVRONS_UP_DOWN, 16.0).color(p.muted))
            .on_press(toggle_account_menu),
    )
}

/// The person in the folded list: their initials alone, their name in the tooltip; it opens the same menu.
pub(super) fn rail_person(s: &Host, p: &Pal) -> El {
    let (name, initials) = match &s.me {
        Some(me) => (me.name.clone(), me.name.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect::<String>().to_uppercase()),
        None => (s.server_name(&s.open), "…".to_owned()),
    };
    el().key("person")
        .role("button")
        .label(t!("shell_account"))
        .help(name)
        .w(48.0)
        .h(48.0)
        .radius(16.0)
        .center()
        .fill(if s.account_menu { soft(p) } else { Color::TRANSPARENT })
        .hover(soft(p))
        .child(initials_face(s, p, initials))
        .on_press(toggle_account_menu)
}

fn toggle_account_menu(s: &mut Host) {
    s.account_menu = !s.account_menu;
    if s.account_menu {
        s.check_here();
    }
}

/// The person's initials in a circle, with a dot for whether the server answers.
fn initials_face(s: &Host, p: &Pal, initials: String) -> El {
    el().key("initials")
        .w(36.0)
        .h(36.0)
        .radius(18.0)
        .fill(p.layer3)
        .center()
        .child(text(initials).font(style(14.0, 600.0)).color(p.text))
        .child(
            el().key("presence")
                .pin(None, None, Some(-2.0), Some(-2.0))
                .w(10.0)
                .h(10.0)
                .radius(5.0)
                .fill(if s.connected { hex("#10b981") } else { hex("#f59e0b") })
                .border(2.0, p.bg_deep),
        )
}

/// The person's menu above their row: the servers, then the profile and the settings.
pub fn account_menu(s: &Host, p: &Pal) -> Option<El> {
    if !s.account_menu {
        return None;
    }
    let item = |key: &str, what: &'static Icon, label: &str, keys: Option<&str>| {
        row()
            .key(key.to_owned())
            .role("button")
            .label(label.to_owned())
            .w_full()
            .h(36.0)
            .px(10.0)
            .gap(10.0)
            .radius(10.0)
            .center_y()
            .hover(p.layer3)
            .child(icon(what, 16.0).color(p.text))
            .child(text(label.to_owned()).font(style(14.0, 500.0)).color(p.text).grow(1.0))
            .children(keys.map(|k| text(k.to_owned()).font(style(13.0, 400.0)).color(p.muted)))
    };
    // The servers first, so moving to another one is two presses from anywhere, the open one ticked.
    use crate::servers::Open;
    let server = |which: Open, what: &'static Icon, label: String| {
        let open = which == s.open;
        let key = match &which {
            Open::Here => "account-server-here".to_owned(),
            Open::Remote(id) => format!("account-server-{id}"),
            Open::Given => "account-server-given".to_owned(),
        };
        let line = row()
            .key(key)
            .role("button")
            .label(label.clone())
            .w_full()
            .h(36.0)
            .px(10.0)
            .gap(10.0)
            .radius(10.0)
            .center_y()
            .hover(p.layer3)
            .child(icon(what, 16.0).color(p.text))
            .child(text(label).font(style(14.0, 500.0)).color(p.text).truncate().grow(1.0).min_w(0.0))
            .children(open.then(|| icon(&CHECK, 16.0).color(p.text)));
        if open { line.on_press(|s: &mut Host| s.account_menu = false) } else { line.on_press(move |s: &mut Host| s.open_server(which.clone())) }
    };
    let mut menu = col()
        .key("account-list")
        // The folded list is too narrow to hold it, so there it takes the list's first width.
        .w(if s.prefs.rail() { crate::prefs::SIDEBAR } else { s.prefs.sidebar } - 16.0)
        .padding(6.0)
        .gap(2.0)
        .radius(16.0)
        .fill(p.layer1)
        .border(1.0, p.border)
        .child(
            row()
                .key("account-servers-head")
                .w_full()
                .px(10.0)
                .pt(4.0)
                .pb(2.0)
                .child(text(if s.switching { t!("shell_server_opening") } else { t!("shell_servers") }).font(style(12.0, 500.0)).color(p.muted)),
        )
        // This computer's server only while it runs, or while the window is on it: a stopped one is started again from
        // Settings > Bağlantı, where its row stays.
        .children((s.open == Open::Here || s.settings.here_running == Some(true)).then(|| server(Open::Here, &MONITOR, t!("shell_this_computer").into())));
    if s.open == Open::Given {
        menu = menu.child(server(Open::Given, &SERVER, s.server_name(&Open::Given)));
    }
    for r in &s.servers.remotes {
        menu = menu.child(server(Open::Remote(r.id.clone()), &SERVER, r.name.clone()));
    }
    let menu = menu
        .child(item("account-server-add", &PLUS, t!("shell_server_add"), None).on_press(|s: &mut Host| {
            s.account_menu = false;
            s.open_settings();
            s.open_tab(panels::Tab::Connection);
            s.open_server_form();
        }))
        .child(el().key("account-rule").w_full().h(1.0).my(4.0).fill(p.border_muted))
        .child(item("account-profile", &USER_ROUND, t!("shell_profile"), None).on_press(|s: &mut Host| {
            s.account_menu = false;
            s.open_settings();
            s.open_tab(panels::Tab::Profile);
        }))
        .child(item("account-settings", &SETTINGS, t!("shell_settings"), Some("⌘,")).on_press(|s: &mut Host| {
            s.account_menu = false;
            s.open_settings();
        }))
        .on_press(|_: &mut Host| {});
    let scrim = el()
        .key("account-scrim")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .on_press(|s: &mut Host| s.account_menu = false);
    // Over the person's row in the list; beside the folded list, which it would cover.
    let (left, bottom) = if s.prefs.rail() { (crate::prefs::SIDEBAR_RAIL + 8.0, 8.0) } else { (8.0, 68.0) };
    Some(scrim.child(el().key("account-place").pin(Some(left), None, None, Some(bottom)).child(menu)))
}
