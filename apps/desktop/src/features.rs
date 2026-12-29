//! Settings › Features: what this server can do beyond its usual work, each off until those who look after it turn it
//! on, in a few groups by what it touches. A feature gets its row here together with what it turns on; one that a
//! server does not know stays off when pressed.

use crate::settings::{card, empty, item};
use crate::text::t;
use crate::{Host, shell};
use protocol::{EditFeatures, EditServerSettings, Features};
use rune::{El, row};
use session_view::palette::Pal;

/// One feature as its row shows it.
struct Feature {
    key: &'static str,
    name: &'static str,
    hint: &'static str,
    on: fn(&Features) -> bool,
    turn: fn(bool) -> EditFeatures,
}

/// The groups, each with its features.
fn groups() -> Vec<(&'static str, &'static str, Vec<Feature>)> {
    vec![
        (
            "learning",
            t!("features_learning"),
            vec![Feature {
                key: "skill-proposals",
                name: t!("features_skill_proposals"),
                hint: t!("features_skill_proposals_hint"),
                on: |f| f.proactive_skill_proposals,
                turn: |on| EditFeatures { proactive_skill_proposals: Some(on), ..Default::default() },
            }],
        ),
        (
            "managing",
            t!("features_managing"),
            vec![Feature {
                key: "bot-admin",
                name: t!("features_bot_admin"),
                hint: t!("features_bot_admin_hint"),
                on: |f| f.bot_admin,
                turn: |on| EditFeatures { bot_admin: Some(on), ..Default::default() },
            }],
        ),
    ]
}

pub(crate) fn view(s: &Host, p: &Pal) -> Vec<El> {
    let Some(settings) = &s.settings.server else {
        return vec![card(p, "features-wait", None, None, vec![empty(p, "features-loading", t!("settings_loading"))])];
    };
    groups()
        .into_iter()
        .enumerate()
        .map(|(i, (key, title, features))| {
            let rows = features.into_iter().map(|f| feature(p, &settings.features, f)).collect();
            card(p, &format!("features-{key}"), Some(title), (i == 0).then(|| t!("features_hint").into()), rows)
        })
        .collect()
}

fn feature(p: &Pal, now: &Features, f: Feature) -> El {
    let (on, turn) = ((f.on)(now), f.turn);
    let toggle = row()
        .key(format!("feature-{}-toggle", f.key))
        .role("switch")
        .label(f.name.to_owned())
        .child(shell::switch(p, &format!("feature-{}-switch", f.key), on))
        .on_press(move |s: &mut Host| s.save_server_settings(EditServerSettings { features: Some(turn(!on)), ..Default::default() }));
    item(p, &format!("feature-{}", f.key), None, f.name, Some(f.hint.into()), vec![toggle])
}
