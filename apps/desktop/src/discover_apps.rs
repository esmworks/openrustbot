//! Keşfet › Bağlantılar: the services the person can connect, found by name or by the kind of work they are for,
//! the connections made, and each one's sign-in, tools and the bots that may use it. A service of the catalog is
//! connected by its name; any other MCP server by its address ("Özel sunucu").

use protocol::{CatalogConnection, Connection, ConnectionAuth, ConnectionStatus, Connections};
use rune::tok::type_;
use rune::{Color, El, TextEdit, TextStyle, Tx, col, el, icon, row, spacer, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::discover::{back, found, grid, heading, reading, search, section};
use crate::panels::{self, Loaded};
use crate::text::{plural, t};
use crate::{Host, shell};

/// The catalog's tabs: a few broad groups, each holding several kinds of work, so the row of tabs fits.
const GROUPS: [(&str, &[&str]); 5] = [
    ("work", &["projects", "docs", "meetings", "automation"]),
    ("customers", &["messaging", "sales", "support", "marketing"]),
    ("software", &["dev", "monitoring", "web"]),
    ("creative", &["design", "media"]),
    ("business", &["finance", "hr", "analytics"]),
];

/// Every kind of work, in the order "Tümü" lists them.
const CATEGORIES: [&str; 16] =
    ["projects", "docs", "messaging", "meetings", "design", "dev", "monitoring", "analytics", "sales", "support", "marketing", "finance", "hr", "automation", "web", "media"];

const COLUMNS: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum View {
    #[default]
    Browse,
    /// A catalog service, by its id: what it is and how it connects.
    Service(String),
    /// Any other MCP server, by its address.
    Custom,
    /// The page that adds another account to a catalog service, by the service's id.
    AddAccount(String),
    /// One connection, by its id.
    Manage(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Filter {
    #[default]
    All,
    Connected,
    Group(&'static str),
}

#[derive(Default)]
pub struct Apps {
    pub view: View,
    pub filter: Filter,
    pub find: TextEdit,
    pub name: TextEdit,
    pub url: TextEdit,
    pub auth: ConnectionAuth,
    pub token: TextEdit,
    /// The header a catalog service wants with its token.
    pub wanted_header: TextEdit,
    /// What else a catalog service's sign-in takes, in the order it names them; a secret one is kept in the second,
    /// which hides what is typed.
    pub wanted_fields: [TextEdit; protocol::CATALOG_FIELDS_MAX],
    pub wanted_secrets: [TextEdit; protocol::CATALOG_FIELDS_MAX],
    pub client_id: TextEdit,
    pub client_secret: TextEdit,
    /// Whether the fields for the person's own OAuth app are open; few servers need them, so they start folded.
    pub own_app: bool,
    /// The app a further account of a service signs in through.
    pub app: crate::discover_client::AppChoice,
    /// The account whose fields for another OAuth app are open.
    pub app_change: Option<String>,
    /// The groups of tools shown open, by the connection and whether the group is the one that only reads. A
    /// service can offer dozens of tools; folded, the page shows their kinds and how many are on.
    pub tools_open: Vec<(String, bool)>,
    pub header_name: TextEdit,
    pub header_value: TextEdit,
    /// The request headers written so far for a server added by its address.
    pub headers: Vec<(String, String)>,
    /// The certificate of the company authority that signed the server's, as its file's name and its text; for a
    /// server inside a company that no public authority vouches for.
    pub ca: Option<(String, String)>,
    /// The form was filled by a link from outside the app, which the form says.
    pub from_link: bool,
}

pub(crate) fn category_name(id: &str) -> &'static str {
    match id {
        "projects" => t!("discover_category_projects"),
        "docs" => t!("discover_category_docs"),
        "messaging" => t!("discover_category_messaging"),
        "meetings" => t!("discover_category_meetings"),
        "design" => t!("discover_category_design"),
        "dev" => t!("discover_category_dev"),
        "monitoring" => t!("discover_category_monitoring"),
        "analytics" => t!("discover_category_analytics"),
        "sales" => t!("discover_category_sales"),
        "support" => t!("discover_category_support"),
        "marketing" => t!("discover_category_marketing"),
        "finance" => t!("discover_category_finance"),
        "hr" => t!("discover_category_hr"),
        "automation" => t!("discover_category_automation"),
        "web" => t!("discover_category_web"),
        _ => t!("discover_category_media"),
    }
}

fn group_name(id: &str) -> &'static str {
    match id {
        "work" => t!("discover_group_work"),
        "customers" => t!("discover_group_customers"),
        "software" => t!("discover_group_software"),
        "creative" => t!("discover_group_creative"),
        _ => t!("discover_group_business"),
    }
}

pub(crate) fn status_name(c: &Connection) -> &'static str {
    match c.status {
        ConnectionStatus::Connected => t!("discover_status_connected"),
        ConnectionStatus::Error => t!("discover_status_error"),
        _ => t!("discover_status_signed_out"),
    }
}

/// The address a service is kept under, so accounts of one service at one address are one service.
pub(crate) fn address_key(url: &str) -> String {
    url.trim().trim_end_matches('/').to_lowercase()
}

/// One service as the list shows it: a catalog service with all its accounts, or one other server.
struct Service<'a> {
    key: String,
    entry: Option<&'a CatalogConnection>,
    name: String,
    accounts: Vec<&'a Connection>,
}

fn services_of(list: &Connections) -> Vec<Service<'_>> {
    let mut out: Vec<Service<'_>> = Vec::new();
    for c in &list.connections {
        let entry = c.catalog.as_deref().and_then(|id| list.catalog.iter().find(|e| e.id == id));
        let key = match entry {
            Some(e) => format!("{} {}", e.id, address_key(&c.url)),
            None => c.id.clone(),
        };
        match out.iter_mut().find(|s| s.key == key) {
            Some(s) => s.accounts.push(c),
            None => out.push(Service { key, entry, name: entry.map_or_else(|| c.name.clone(), |e| e.name.clone()), accounts: vec![c] }),
        }
    }
    out
}

/// A service's logo, or its first letter on a plain tile when the app has none.
pub(crate) fn logo(p: &Pal, id: Option<&str>, name: &str, size: f32) -> El {
    let radius = size * 0.25;
    match id.and_then(crate::logos::logo) {
        Some(px) => el().w(size).h(size).radius(radius).fill(Color::WHITE).border(1.0, p.border_muted).clip_rounded(radius).child(el().w_full().h_full().pixels(&px)),
        None => el()
            .w(size)
            .h(size)
            .radius(radius)
            .border(1.0, p.border_muted)
            .fill(p.layer1)
            .center()
            .child(text(name.trim().chars().next().map(|c| c.to_uppercase().collect::<String>()).unwrap_or_else(|| "?".into())).font(TextStyle::new(size * 0.38, 600.0)).color(p.muted)),
    }
}

/// A small status dot with its words.
pub(crate) fn status_line(p: &Pal, words: String, ok: bool) -> El {
    row()
        .key("status")
        .gap(6.0)
        .center_y()
        .child(el().w(7.0).h(7.0).radius(3.5).fill(if ok { p.success } else { p.warning }))
        .child(text(words).font(type_::LABEL).color(if ok { p.success } else { p.warning }).truncate())
}

/// A tile of the list: the logo, the name and what is under it, and its button.
fn tile(p: &Pal, key: String, logo_id: Option<&str>, name: &str, under: El, action: El) -> El {
    row()
        .key(key)
        .w_full()
        .py(10.0)
        .gap(14.0)
        .center_y()
        .child(logo(p, logo_id, name, 44.0))
        .child(
            col()
                .key("tile-words")
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(name.to_owned()).font(TextStyle::new(15.0, 500.0)).color(p.text).truncate())
                .child(under),
        )
        .child(action)
}

fn entry_tile(p: &Pal, e: &CatalogConnection) -> El {
    let id = e.id.clone();
    tile(
        p,
        format!("app-{}", e.id),
        Some(&e.id),
        &e.name,
        text(category_name(&e.category)).font(type_::LABEL).color(p.muted).truncate(),
        button(p, &format!("app-connect-{}", e.id), t!("discover_connect"), Variant::Neutral, None, true).on_press(move |s: &mut Host| s.open_service(&id)),
    )
}

fn service_tile(p: &Pal, sv: &Service<'_>) -> El {
    // A service is made of its accounts; one without any draws nothing.
    let Some(first) = sv.accounts.first() else { return el() };
    let ok = sv.accounts.iter().all(|a| a.status == ConnectionStatus::Connected);
    let under = if sv.accounts.len() > 1 { plural!("discover_account_count", sv.accounts.len()) } else { status_name(first).to_owned() };
    // A catalog service opens its page, which lists its accounts and adds another; a server added by its address
    // is one account and opens its own page.
    let open = sv.entry.map_or_else(|| View::Manage(first.id.clone()), |e| View::Service(e.id.clone()));
    tile(
        p,
        format!("yours-{}", sv.key),
        sv.entry.map(|e| e.id.as_str()),
        &sv.name,
        status_line(p, under, ok),
        button(p, &format!("app-manage-{}", sv.key), t!("discover_manage"), Variant::Neutral, None, true).on_press(move |s: &mut Host| {
            s.discover.apps.view = open.clone();
        }),
    )
}

pub fn view(s: &Host, p: &Pal) -> Vec<El> {
    let Some(list) = &s.settings.connect.list else {
        return vec![heading(p, t!("discover_apps_title"), t!("discover_apps_sub"), vec![]), reading(p)];
    };
    match s.discover.apps.view.clone() {
        View::Browse => browse(s, p, list),
        View::Service(id) => match list.catalog.iter().find(|e| e.id == id) {
            Some(e) => crate::discover_service::service(s, p, list, e),
            None => gone(p),
        },
        View::AddAccount(id) => match list.catalog.iter().find(|e| e.id == id) {
            Some(e) => crate::discover_service::add_account(s, p, list, e),
            None => gone(p),
        },
        View::Custom => custom(s, p),
        View::Manage(id) => match list.connections.iter().find(|c| c.id == id) {
            Some(c) => manage(s, p, list, c),
            None => gone(p),
        },
    }
}

fn gone(p: &Pal) -> Vec<El> {
    vec![back(p, "apps-back", t!("discover_back_to_apps"), Host::browse_apps), panels::faint(p, t!("discover_apps_gone"))]
}

fn browse(s: &Host, p: &Pal, list: &Connections) -> Vec<El> {
    let a = &s.discover.apps;
    let services = services_of(list);
    let count = list.connections.iter().filter(|c| c.status == ConnectionStatus::Connected).count();
    let end = vec![text(plural!("discover_apps_connected_count", count)).font(type_::LABEL).color(p.muted)];
    let mut out = vec![heading(p, t!("discover_apps_title"), t!("discover_apps_sub"), end)];
    out.push(
        row()
            .key("apps-tools")
            .w_full()
            .gap(10.0)
            .center_y()
            .child(search(p, "apps-find", &a.find, t!("discover_apps_search"), |s| &mut s.discover.apps.find))
            .child(button(p, "apps-custom", t!("discover_apps_custom"), Variant::Neutral, None, true).on_press(|s: &mut Host| s.open_custom())),
    );
    let chip = |key: &str, label: &str, f: Filter| {
        panels::choice(p, key, label, a.filter == f).on_press(move |s: &mut Host| s.discover.apps.filter = f)
    };
    let mut chips = row().key("apps-filters").w_full().gap(8.0).flex_wrap().child(chip("apps-filter-all", t!("discover_filter_all"), Filter::All)).child(chip(
        "apps-filter-connected",
        t!("discover_filter_connected"),
        Filter::Connected,
    ));
    for (g, _) in GROUPS {
        chips = chips.child(chip(&format!("apps-filter-{g}"), group_name(g), Filter::Group(g)));
    }
    out.push(chips);

    let find = a.find.text.trim();
    if !find.is_empty() {
        let (mine, hits) = searched(list, &services, a.filter, find);
        if hits.is_empty() && mine.is_empty() {
            out.push(panels::faint(p, t!("discover_apps_no_match")));
        } else {
            let n = hits.len() + mine.len();
            let cells = mine.into_iter().map(|sv| service_tile(p, sv)).chain(hits.into_iter().map(|e| entry_tile(p, e))).collect();
            out.push(section(p, "apps-results", t!("discover_apps_results"), Some(n), grid("apps-results-grid", COLUMNS, 16.0, cells)));
        }
        return out;
    }

    let yours: Vec<El> = services.iter().map(|sv| service_tile(p, sv)).collect();
    let connected = |e: &CatalogConnection| list.connections.iter().any(|c| c.catalog.as_deref() == Some(e.id.as_str()));
    match a.filter {
        Filter::Connected => {
            if yours.is_empty() {
                out.push(panels::faint(p, t!("discover_apps_none_connected")));
            } else {
                out.push(section(p, "apps-yours", t!("discover_apps_yours"), None, grid("apps-yours-grid", COLUMNS, 16.0, yours)));
            }
        }
        Filter::All => {
            if !yours.is_empty() {
                out.push(section(p, "apps-yours", t!("discover_apps_yours"), None, grid("apps-yours-grid", COLUMNS, 16.0, yours)));
            }
            let featured: Vec<El> = list.catalog.iter().filter(|e| e.featured && !connected(e)).map(|e| entry_tile(p, e)).collect();
            if !featured.is_empty() {
                out.push(section(p, "apps-featured", t!("discover_apps_featured"), None, grid("apps-featured-grid", COLUMNS, 16.0, featured)));
            }
            for cat in CATEGORIES {
                out.extend(category(p, list, cat));
            }
        }
        Filter::Group(g) => {
            for (_, cats) in GROUPS.iter().filter(|(k, _)| *k == g) {
                for cat in *cats {
                    out.extend(category(p, list, cat));
                }
            }
        }
    }
    out
}

/// Whether a service of this kind of work belongs under the chosen tab; one with no kind (an MCP server added by its
/// address) belongs to no group.
fn in_filter(filter: Filter, category: Option<&str>) -> bool {
    match filter {
        Filter::All | Filter::Connected => true,
        Filter::Group(g) => category.is_some_and(|c| GROUPS.iter().any(|(k, cats)| *k == g && cats.contains(&c))),
    }
}

/// What a search finds under the chosen tab: the person's services first, each once with its accounts, so a
/// service already connected is managed rather than offered again; then the catalog's services not yet connected,
/// unless the tab is the connected one.
fn searched<'a, 's>(list: &'a Connections, services: &'s [Service<'a>], filter: Filter, find: &str) -> (Vec<&'s Service<'a>>, Vec<&'a CatalogConnection>) {
    let mine: Vec<&Service<'a>> = services
        .iter()
        .filter(|sv| in_filter(filter, sv.entry.map(|e| e.category.as_str())))
        .filter(|sv| match sv.entry {
            Some(e) => found(find, &[&sv.name, category_name(&e.category), &e.description]),
            None => found(find, &[&sv.name]),
        })
        .collect();
    let connected = |e: &CatalogConnection| list.connections.iter().any(|c| c.catalog.as_deref() == Some(e.id.as_str()));
    let hits = if filter == Filter::Connected {
        Vec::new()
    } else {
        list.catalog
            .iter()
            .filter(|e| !connected(e) && in_filter(filter, Some(&e.category)))
            .filter(|e| found(find, &[&e.name, category_name(&e.category), &e.description]))
            .collect()
    };
    (mine, hits)
}

fn category(p: &Pal, list: &Connections, cat: &str) -> Option<El> {
    let cells: Vec<El> = list.catalog.iter().filter(|e| e.category == cat).map(|e| entry_tile(p, e)).collect();
    (!cells.is_empty()).then(|| section(p, &format!("apps-cat-{cat}"), category_name(cat), None, grid(&format!("apps-cat-{cat}-grid"), COLUMNS, 16.0, cells)))
}

pub(crate) fn block(p: &Pal, key: &str, title: &str, body: Vec<El>) -> El {
    col()
        .key(key.to_owned())
        .w_full()
        .px(20.0)
        .py(18.0)
        .gap(10.0)
        .radius(16.0)
        .border(1.0, p.border_muted)
        .child(text(title.to_owned()).font(TextStyle::new(14.0, 600.0)).color(p.text))
        .children(body)
}

/// The row that opens the fields for the person's own OAuth app: most servers let the app register itself, so the
/// fields stay folded until asked for.
fn own_app_toggle(p: &Pal, open: bool) -> El {
    row()
        .key("custom-own-app")
        .role("button")
        .label(t!("discover_own_app"))
        .w_full()
        .py(4.0)
        .gap(12.0)
        .center_y()
        .child(
            col()
                .key("custom-own-app-words")
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(t!("discover_own_app")).font(TextStyle::new(14.0, 500.0)).color(p.text))
                .child(text(t!("discover_own_app_hint")).font(type_::LABEL).color(p.muted).wrap()),
        )
        .child(icon(&shell::CHEVRON_DOWN, 16.0).color(p.muted).rotate(if open { std::f32::consts::PI } else { 0.0 }))
        .on_press(|s: &mut Host| s.discover.apps.own_app = !s.discover.apps.own_app)
}

fn custom(s: &Host, p: &Pal) -> Vec<El> {
    let a = &s.discover.apps;
    let choice = |key: &str, label: &str, auth: ConnectionAuth| {
        panels::choice(p, key, label, a.auth == auth).on_press(move |s: &mut Host| s.discover.apps.auth = auth)
    };
    let mut form = vec![
        panels::field(p, "custom-url", t!("discover_custom_url"), &a.url, false, |s| &mut s.discover.apps.url),
        text(t!("discover_custom_url_hint")).font(type_::LABEL).color(p.muted).wrap(),
        panels::field(p, "custom-name", t!("discover_custom_name"), &a.name, false, |s| &mut s.discover.apps.name),
        text(t!("discover_custom_auth")).font(type_::LABEL).color(p.muted),
        row()
            .key("custom-auth")
            .gap(8.0)
            .flex_wrap()
            .child(choice("custom-auth-none", t!("discover_auth_none"), ConnectionAuth::None))
            .child(choice("custom-auth-token", t!("discover_auth_token"), ConnectionAuth::Token))
            .child(choice("custom-auth-oauth", t!("discover_auth_oauth"), ConnectionAuth::Oauth)),
    ];
    if a.from_link {
        form.insert(0, text(t!("discover_from_link")).font(type_::LABEL).color(p.text).wrap());
    }
    match a.auth {
        ConnectionAuth::Token => {
            form.push(panels::field(p, "custom-token", t!("discover_token"), &a.token, false, |s| &mut s.discover.apps.token));
            form.push(text(t!("discover_token_hint")).font(type_::LABEL).color(p.muted).wrap());
        }
        ConnectionAuth::Oauth => {
            form.push(own_app_toggle(p, a.own_app));
            if a.own_app {
                form.push(panels::field(p, "custom-client-id", t!("discover_client_id_optional"), &a.client_id, false, |s| &mut s.discover.apps.client_id));
                form.push(panels::field(p, "custom-client-secret", t!("discover_client_secret_optional"), &a.client_secret, false, |s| &mut s.discover.apps.client_secret));
            }
        }
        _ => {}
    }
    let mut headers = vec![text(t!("discover_headers_hint")).font(type_::LABEL).color(p.muted).wrap()];
    for (i, (name, _)) in a.headers.iter().enumerate() {
        headers.push(
            row()
                .key(format!("header-{i}"))
                .w_full()
                .gap(8.0)
                .center_y()
                .child(text(name.clone()).color(p.text).grow(1.0).min_w(0.0).truncate())
                .child(text(t!("discover_header_saved")).font(type_::LABEL).color(p.faint))
                .child(button(p, &format!("header-remove-{i}"), t!("discover_remove"), Variant::GhostMuted, None, true).on_press(move |s: &mut Host| {
                    if i < s.discover.apps.headers.len() {
                        s.discover.apps.headers.remove(i);
                    }
                })),
        );
    }
    headers.push(
        row()
            .key("header-new")
            .w_full()
            .gap(8.0)
            .child(el().key("header-new-name").w(0.0).grow(1.0).child(panels::field(p, "header-name", t!("discover_header_name"), &a.header_name, false, |s| &mut s.discover.apps.header_name)))
            .child(el().key("header-new-value").w(0.0).grow(1.0).child(panels::field(p, "header-value", t!("discover_header_value"), &a.header_value, false, |s| &mut s.discover.apps.header_value))),
    );
    headers.push(row().key("header-add-row").child(button(p, "header-add", t!("discover_header_add"), Variant::Neutral, None, true).on_press(|s: &mut Host| s.add_header())));
    let mut ca = vec![text(t!("discover_ca_hint")).font(type_::LABEL).color(p.muted).wrap()];
    ca.push(match &a.ca {
        Some((name, _)) => row()
            .key("ca-chosen")
            .w_full()
            .gap(8.0)
            .center_y()
            .child(text(name.clone()).color(p.text).grow(1.0).min_w(0.0).truncate())
            .child(button(p, "ca-remove", t!("discover_remove"), Variant::GhostMuted, None, true).on_press(|s: &mut Host| s.discover.apps.ca = None)),
        None => row().key("ca-pick-row").child(button(p, "ca-pick", t!("discover_ca_pick"), Variant::Neutral, None, true).on_press(|s: &mut Host, tx: &mut Tx| s.pick_authority(tx))),
    });
    let busy = s.discover.busy.is_some();
    vec![
        back(p, "apps-back", t!("discover_back_to_apps"), Host::browse_apps),
        heading(p, t!("discover_custom_title"), t!("discover_custom_sub"), vec![]),
        block(p, "custom-server", t!("discover_custom_server"), form),
        block(p, "custom-headers", t!("discover_headers"), headers),
        block(p, "custom-ca", t!("discover_ca"), ca),
        row()
            .key("custom-actions")
            .w_full()
            .gap(8.0)
            .child(spacer())
            .child(button(p, "custom-cancel", t!("discover_cancel"), Variant::Ghost, None, true).on_press(Host::browse_apps))
            .child(button(p, "custom-add", if busy { t!("discover_connecting") } else { t!("discover_connect") }, Variant::Submit, None, !busy).on_press(|s: &mut Host| s.connect_custom())),
    ]
}

fn manage(s: &Host, p: &Pal, list: &Connections, c: &Connection) -> Vec<El> {
    let entry = c.catalog.as_deref().and_then(|id| list.catalog.iter().find(|e| e.id == id));
    let ok = c.status == ConnectionStatus::Connected;
    let mut actions = row().key("manage-actions").gap(8.0).center_y();
    if c.auth == ConnectionAuth::Oauth {
        let id = c.id.clone();
        actions = actions.child(
            button(p, "manage-sign-in", t!("discover_sign_in"), if ok { Variant::Neutral } else { Variant::Submit }, None, true).on_press(move |s: &mut Host| {
                s.connection_sign_in(id.clone());
            }),
        );
        if c.by_code == protocol::ByCode::Offered {
            let (id, name) = (c.id.clone(), c.name.clone());
            actions = actions.child(button(p, "manage-sign-in-code", t!("connect_code_offer"), Variant::Neutral, None, true).on_press(move |s: &mut Host| s.sign_in_by_code(id.clone(), name.clone())));
        }
    }
    let (id, name) = (c.id.clone(), c.name.clone());
    actions = actions.child(button(p, "manage-rename", t!("ui_rename"), Variant::Neutral, None, true).on_press(move |s: &mut Host, tx: &mut Tx| s.ask_rename_connection(id.clone(), &name, tx)));
    let (id, name) = (c.id.clone(), c.name.clone());
    actions = actions.child(button(p, "manage-remove", t!("discover_remove"), Variant::GhostMuted, None, true).on_press(move |s: &mut Host| s.ask_remove_connection(id.clone(), &name)));
    // An account of a catalog service goes back to the service's page, which lists its accounts.
    let up = match entry {
        Some(e) => {
            let service = e.id.clone();
            back(p, "apps-back", &e.name, move |s: &mut Host| s.discover.apps.view = View::Service(service.clone()))
        }
        None => back(p, "apps-back", t!("discover_back_to_apps"), Host::browse_apps),
    };
    let mut out = vec![
        up,
        row()
            .key("manage-head")
            .w_full()
            .gap(16.0)
            .center_y()
            .child(logo(p, entry.map(|e| e.id.as_str()), &c.name, 64.0))
            .child(
                col()
                    .key("manage-words")
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(4.0)
                    .child(text(c.name.clone()).font(TextStyle::new(24.0, 600.0)).color(p.text).truncate())
                    .child(status_line(p, status_name(c).to_owned(), ok)),
            )
            .child(actions),
    ];
    if let Some(e) = c.error.as_deref().filter(|_| !ok) {
        out.push(text(e.to_owned()).color(p.warning).wrap());
    }
    out.extend(crate::discover_client::manage(s, p, list, entry, c));
    out.push(bots_block(s, p, c));
    out.push(tools_block(s, p, c));
    out
}

fn bots_block(s: &Host, p: &Pal, c: &Connection) -> El {
    let (id, all) = (c.id.clone(), c.all_bots);
    let pick = row()
        .key("bots-pick")
        .gap(8.0)
        .child(panels::choice(p, "bots-all", t!("discover_all_bots"), all).on_press({
            let id = id.clone();
            move |s: &mut Host| s.set_connection_bots(id.clone(), true, Vec::new())
        }))
        .child(panels::choice(p, "bots-some", t!("discover_some_bots"), !all).on_press({
            let id = id.clone();
            move |s: &mut Host| {
                // Leaving "every bot" keeps every bot that has it now, so nothing is taken away by the press alone.
                let bots = crate::discover::own_bots(s).iter().map(|b| b.id.clone()).collect();
                s.set_connection_bots(id.clone(), false, bots)
            }
        }));
    let mut body = vec![text(if all { t!("discover_all_bots_hint") } else { t!("discover_some_bots_hint") }).font(type_::LABEL).color(p.muted).wrap(), pick];
    if !all {
        let mut chips = row().key("bots-chips").w_full().gap(6.0).flex_wrap();
        let bots = crate::discover::own_bots(s);
        if bots.is_empty() {
            chips = chips.child(panels::faint(p, t!("discover_no_bots")));
        }
        for b in bots {
            let on = c.bots.contains(&b.id);
            let (cid, bid, now) = (c.id.clone(), b.id.clone(), c.bots.clone());
            chips = chips.child(
                row()
                    .key(format!("bot-chip-{}", b.id))
                    .role("button")
                    .label(b.name.clone())
                    .h(32.0)
                    .pl(4.0)
                    .pr(10.0)
                    .gap(6.0)
                    .radius(8.0)
                    .center_y()
                    .fill(if on { p.row_active } else { Color::TRANSPARENT })
                    .border(1.0, if on { p.border } else { p.border_muted })
                    .hover(shell::soft(p))
                    .child(shell::avatar(b, 24.0))
                    .child(text(b.name.clone()).font(type_::LABEL).color(if on { p.text } else { p.muted }))
                    .on_press(move |s: &mut Host| {
                        let mut bots: Vec<String> = now.iter().filter(|x| **x != bid).cloned().collect();
                        if !on {
                            bots.push(bid.clone());
                        }
                        s.set_connection_bots(cid.clone(), false, bots);
                    }),
            );
        }
        body.push(chips);
    }
    block(p, "manage-bots", t!("discover_bots_using"), body)
}

fn tool_row(p: &Pal, c: &Connection, tool: &protocol::ConnectionTool) -> El {
    let (cid, name, on) = (c.id.clone(), tool.name.clone(), tool.enabled);
    let mut words = tool.description.clone().unwrap_or_default();
    if tool.here {
        words = t!("connect_tool_here", description = words);
    }
    row()
        .key(format!("tool-{}", tool.name))
        .w_full()
        .gap(12.0)
        .py(4.0)
        .pl(26.0)
        .center_y()
        .child(
            col()
                .key("tool-words")
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(tool.title.clone().unwrap_or_else(|| tool.name.clone())).color(if on { p.text } else { p.muted }).truncate())
                .children((!words.is_empty()).then(|| text(words).font(type_::LABEL).color(p.faint).max_lines(2).wrap())),
        )
        .child(
            button(p, &format!("tool-switch-{}", tool.name), if on { t!("discover_on") } else { t!("discover_off") }, if on { Variant::Neutral } else { Variant::GhostMuted }, None, true)
                .on_press(move |s: &mut Host| s.switch_tool(cid.clone(), name.clone(), !on)),
        )
}

/// One kind of tool, folded to a line with how many there are and how many are on; pressed, it lists them.
fn tool_group(s: &Host, p: &Pal, c: &Connection, reads: bool) -> Vec<El> {
    let tools: Vec<&protocol::ConnectionTool> = c.tools.iter().filter(|t| t.reads == reads).collect();
    if tools.is_empty() {
        return Vec::new();
    }
    let key = (c.id.clone(), reads);
    let open = s.discover.apps.tools_open.contains(&key);
    let on = tools.iter().filter(|t| t.enabled).count();
    let label = if reads { t!("discover_tools_reads") } else { t!("discover_tools_writes") };
    let head = row()
        .key(if reads { "tools-reads" } else { "tools-writes" })
        .role("button")
        .label(label.to_owned())
        .w_full()
        .py(10.0)
        .px(12.0)
        .gap(10.0)
        .radius(10.0)
        .center_y()
        .border(1.0, p.border_muted)
        .hover(shell::soft(p))
        .child(icon(&shell::CHEVRON_DOWN, 14.0).color(p.muted).rotate(if open { 0.0 } else { -std::f32::consts::FRAC_PI_2 }))
        .child(text(label.to_owned()).font(TextStyle::new(14.0, 500.0)).color(p.text))
        .child(spacer())
        .child(text(t!("discover_tools_group_on", on = on, all = tools.len())).font(type_::LABEL).color(p.muted))
        .on_press(move |s: &mut Host| {
            let list = &mut s.discover.apps.tools_open;
            match list.iter().position(|k| *k == key) {
                Some(i) => {
                    list.remove(i);
                }
                None => list.push(key.clone()),
            }
        });
    let mut out = vec![head];
    if open {
        out.extend(tools.into_iter().map(|t| tool_row(p, c, t)));
    }
    out
}

fn tools_block(s: &Host, p: &Pal, c: &Connection) -> El {
    let mut body = Vec::new();
    if c.tools.is_empty() {
        body.push(panels::faint(p, if c.status == ConnectionStatus::Connected { t!("discover_no_tools") } else { t!("discover_tools_after_sign_in") }));
    }
    body.extend(tool_group(s, p, c, true));
    body.extend(tool_group(s, p, c, false));
    // The list as the server gave it last; a change on the server's side is read again on asking.
    let id = c.id.clone();
    body.push(row().key("tools-refresh-row").child(button(p, "manage-refresh", t!("discover_refresh"), Variant::Neutral, None, true).on_press(move |s: &mut Host| s.refresh_connection(id.clone()))));
    let on = c.tools.iter().filter(|x| x.enabled).count();
    block(p, "manage-tools", &t!("discover_tools", on = on, all = c.tools.len()), body)
}

pub(crate) fn opt(t: &TextEdit) -> Option<String> {
    Some(t.text.trim().to_owned()).filter(|v| !v.is_empty())
}

impl Host {
    fn browse_apps(&mut self) {
        self.discover.apps.view = View::Browse;
    }

    pub(crate) fn clear_app_form(&mut self) {
        let a = &mut self.discover.apps;
        for t in [&mut a.name, &mut a.url, &mut a.client_id, &mut a.wanted_header, &mut a.header_name, &mut a.header_value] {
            *t = TextEdit::new("");
        }
        a.wanted_fields = Default::default();
        a.wanted_secrets = std::array::from_fn(|_| TextEdit::new("").secure());
        a.token = TextEdit::new("").secure();
        a.client_secret = TextEdit::new("").secure();
        a.header_value = TextEdit::new("").secure();
        a.headers.clear();
        a.ca = None;
        a.own_app = false;
        a.app = Default::default();
        a.app_change = None;
        a.from_link = false;
    }

    pub(crate) fn open_custom(&mut self) {
        self.clear_app_form();
        self.discover.apps.auth = ConnectionAuth::None;
        self.discover.apps.view = View::Custom;
    }

    fn add_header(&mut self) {
        let a = &mut self.discover.apps;
        let (name, value) = (a.header_name.text.trim().to_owned(), a.header_value.text.clone());
        if name.is_empty() || value.is_empty() {
            return;
        }
        a.headers.retain(|(n, _)| !n.eq_ignore_ascii_case(&name));
        a.headers.push((name, value));
        a.header_name = TextEdit::new("");
        a.header_value = TextEdit::new("").secure();
    }

    /// Asks for the file of the company authority's certificate and keeps its text when it is one.
    fn pick_authority(&mut self, tx: &mut Tx) {
        let options = rune::FileDialogOptions::new().filter(t!("discover_ca_kind"), &["pem", "crt", "cer"]);
        tx.open_file(options, |s: &mut Host, picked: rune::FileDialogResult, tx: &mut Tx| {
            if let Ok(Some(path)) = picked {
                match std::fs::read_to_string(&path) {
                    Ok(pem) if pem.contains("-----BEGIN CERTIFICATE-----") && pem.len() <= 64 * 1024 => {
                        let name = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                        s.discover.apps.ca = Some((name, pem));
                    }
                    _ => s.say(t!("discover_ca_not_pem"), None),
                }
            }
            s.rebuild();
            tx.instant();
        });
    }

    fn connect_custom(&mut self) {
        self.add_header();
        let a = &self.discover.apps;
        let new = protocol::NewConnection {
            url: opt(&a.url),
            name: opt(&a.name),
            auth: a.auth,
            token: opt(&a.token).filter(|_| a.auth == ConnectionAuth::Token),
            headers: a.headers.iter().map(|(name, value)| protocol::RequestHeader { name: name.clone(), value: value.clone() }).collect(),
            client_id: opt(&a.client_id).filter(|_| a.auth == ConnectionAuth::Oauth && a.own_app),
            client_secret: opt(&a.client_secret).filter(|_| a.auth == ConnectionAuth::Oauth && a.own_app),
            ca_certificate: a.ca.as_ref().map(|(_, pem)| pem.clone()),
            ..Default::default()
        };
        if new.url.is_none() {
            self.say(t!("discover_needs_url"), None);
            return;
        }
        self.connect("custom".into(), new);
    }

    /// Makes the connection and, for one that signs in in the browser, opens its sign-in; its page then shows.
    pub(crate) fn connect(&mut self, busy: String, new: protocol::NewConnection) {
        if self.discover.busy.is_some() {
            return;
        }
        self.discover.busy = Some(busy);
        let api = self.api.clone();
        self.job(async move {
            let made = match api.new_connection(&new).await {
                Ok(made) => made,
                Err(e) => return Ok(Loaded::DiscoverFailed(t!("discover_connect_failed", error = format!("{e:#}")))),
            };
            let mut words = None;
            // One that signs in with a code shows it once its page opens.
            if made.auth == ConnectionAuth::Oauth && made.by_code != protocol::ByCode::Only {
                match api.connection_sign_in(&made.id).await {
                    // Every way out ends in AppConnected or DiscoverFailed, which free the page's buttons again.
                    Ok(url) => match crate::connect::open_in_browser(&url.url) {
                        Ok(()) => words = Some(t!("discover_waiting_sign_in").to_owned()),
                        Err(e) => words = Some(t!("discover_connect_failed", error = format!("{e:#}"))),
                    },
                    Err(e) => words = Some(t!("discover_connect_failed", error = format!("{e:#}"))),
                }
            }
            match api.connections().await {
                Ok(list) => Ok(Loaded::AppConnected(list, made.id, words)),
                Err(e) => Ok(Loaded::DiscoverFailed(t!("discover_connect_failed", error = format!("{e:#}")))),
            }
        });
    }

    pub(crate) fn app_connected(&mut self, list: Connections, id: String, words: Option<String>) {
        self.discover.busy = None;
        self.settings.connect.list = Some(list);
        self.clear_app_form();
        self.discover.apps.view = View::Manage(id.clone());
        if let Some(name) = self.only_by_code(&id) {
            self.sign_in_by_code(id, name);
        }
        if let Some(w) = words {
            self.say(w, None);
        }
    }

    fn set_connection_bots(&self, id: String, all: bool, bots: Vec<String>) {
        let api = self.api.clone();
        self.job(async move {
            let change = protocol::EditConnection { all_bots: Some(all), bots: Some(bots), ..Default::default() };
            api.edit_connection(&id, &change).await?;
            Ok(Loaded::Connections(api.connections().await?))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, name: &str, category: &str) -> CatalogConnection {
        CatalogConnection { id: id.into(), name: name.into(), category: category.into(), ..Default::default() }
    }

    fn account(id: &str, catalog: Option<&str>, name: &str) -> Connection {
        Connection { id: id.into(), name: name.into(), catalog: catalog.map(Into::into), status: ConnectionStatus::Connected, ..Default::default() }
    }

    fn names(list: &Connections, filter: Filter, find: &str) -> (Vec<String>, Vec<String>) {
        let services = services_of(list);
        let (mine, hits) = searched(list, &services, filter, find);
        (mine.iter().map(|sv| sv.name.clone()).collect(), hits.iter().map(|e| e.name.clone()).collect())
    }

    #[test]
    fn a_search_manages_what_is_connected_and_keeps_to_the_chosen_tab() {
        let list = Connections {
            catalog: vec![entry("gdrive", "Google Drive", "docs"), entry("gdocs", "Google Docs", "docs"), entry("gmail", "Gmail", "messaging")],
            connections: vec![account("c1", Some("gdrive"), "Google Drive"), account("c2", None, "Google Proxy")],
            ..Default::default()
        };
        let (mine, hits) = names(&list, Filter::All, "goog");
        assert_eq!(mine, ["Google Drive", "Google Proxy"]);
        assert_eq!(hits, ["Google Docs"], "a connected service is not offered again");

        let (mine, hits) = names(&list, Filter::Connected, "goog");
        assert_eq!(mine, ["Google Drive", "Google Proxy"]);
        assert!(hits.is_empty(), "the connected tab offers nothing new");

        let (mine, hits) = names(&list, Filter::Group("work"), "goog");
        assert_eq!(mine, ["Google Drive"], "a server added by its address belongs to no group");
        assert_eq!(hits, ["Google Docs"]);
        let (mine, hits) = names(&list, Filter::Group("customers"), "goog");
        assert!(mine.is_empty() && hits.is_empty());
    }
}
