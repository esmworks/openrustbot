//! Settings › Profil: the person's name and picture, and what they tell their bots about themselves. The bots read it
//! in the person's own chats with them; a server too old to keep it shows the name alone, as before.

use crate::Host;
use crate::panels::{self, Loaded};
use crate::settings::{card, item};
use crate::text::t;
use base64::Engine as _;
use protocol::{EditProfile, MyProfile, Profile, ProfileFocus};
use rune::{El, Pixels, TextEdit, TextStyle, Tx, col, el, row, spacer, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

/// The kinds of work a person may want help with, as the server keeps them.
const HELP: [&str; 7] = ["research", "writing", "documents", "web", "planning", "code", "learning"];
/// The side of the square a chosen picture is made into before it is sent: sharp on the page, small on the wire.
const PHOTO_SIDE: u32 = 256;
/// The side of the picture on the page.
const SHOWN: f32 = 56.0;

#[derive(Default)]
pub struct Form {
    /// What the server keeps; none until it answers.
    pub mine: Option<MyProfile>,
    /// The server is older and keeps no profile.
    pub unsupported: bool,
    pub name: TextEdit,
    pub address: TextEdit,
    pub occupation: TextEdit,
    pub about: TextEdit,
    pub focus: Option<ProfileFocus>,
    pub help: Vec<String>,
    pub photo: Option<Pixels>,
    pub busy: bool,
    pub saved: bool,
    pub error: Option<String>,
}

impl Form {
    fn fill(&mut self, mine: MyProfile) {
        self.name = TextEdit::new(&mine.name);
        self.address = TextEdit::new(&mine.profile.address_as);
        self.occupation = TextEdit::new(&mine.profile.occupation);
        self.about = TextEdit::new(&mine.profile.about);
        self.focus = mine.profile.focus;
        self.help = mine.profile.help_with.clone();
        if !mine.has_photo {
            self.photo = None;
        }
        self.mine = Some(mine);
        self.unsupported = false;
    }

    fn edit(&self) -> EditProfile {
        EditProfile {
            name: self.name.text.trim().to_owned(),
            profile: Profile {
                address_as: self.address.text.trim().to_owned(),
                occupation: self.occupation.text.trim().to_owned(),
                focus: self.focus,
                help_with: HELP.iter().filter(|h| self.help.iter().any(|g| g == *h)).map(|h| (*h).to_owned()).collect(),
                about: self.about.text.trim().to_owned(),
            },
        }
    }

    /// Whether what is written differs from what the server keeps.
    fn changed(&self) -> bool {
        self.mine.as_ref().is_some_and(|m| {
            let e = self.edit();
            e.name != m.name || e.profile != m.profile
        })
    }
}

fn initials(name: &str) -> String {
    name.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect::<String>().to_uppercase()
}

fn focus_words(f: Option<ProfileFocus>) -> &'static str {
    match f {
        Some(ProfileFocus::Work) => t!("settings_profile_focus_work"),
        Some(ProfileFocus::Personal) => t!("settings_profile_focus_personal"),
        Some(ProfileFocus::Both) => t!("settings_profile_focus_both"),
        Some(ProfileFocus::Unknown) | None => t!("settings_profile_focus_unset"),
    }
}

fn help_words(h: &str) -> &'static str {
    match h {
        "research" => t!("settings_profile_help_research"),
        "writing" => t!("settings_profile_help_writing"),
        "documents" => t!("settings_profile_help_documents"),
        "web" => t!("settings_profile_help_web"),
        "planning" => t!("settings_profile_help_planning"),
        "code" => t!("settings_profile_help_code"),
        _ => t!("settings_profile_help_learning"),
    }
}

fn picture(p: &Pal, f: &Form, name: &str) -> El {
    let frame = el().key("profile-picture").w(SHOWN).h(SHOWN).radius(SHOWN / 2.0).clip_rounded(SHOWN / 2.0).fill(p.layer3).center();
    match &f.photo {
        Some(px) => frame.child(el().w(SHOWN).h(SHOWN).pixels(px)),
        None => frame.child(text(initials(name)).font(TextStyle::new(20.0, 600.0)).color(p.text)),
    }
}

/// A row of choices, each showing whether it is chosen.
fn chips(key: &str, all: Vec<El>) -> El {
    row().key(key.to_owned()).w_full().gap(6.0).flex_wrap().children(all)
}

pub fn view(s: &Host, p: &Pal, role: &str, bots: String) -> Vec<El> {
    let Some(me) = &s.me else { return vec![panels::faint(p, t!("settings_connecting"))] };
    let f = &s.settings.profile;
    let mut you = vec![];
    let mut photo_controls = vec![picture(p, f, &me.name)];
    if f.mine.is_some() {
        let pick = if f.photo.is_some() { t!("settings_profile_photo_change") } else { t!("settings_profile_photo_choose") };
        photo_controls.push(button(p, "profile-photo-pick", pick, Variant::Neutral, None, !f.busy).on_press(|s: &mut Host, tx: &mut Tx| s.pick_profile_photo(tx)));
        if f.photo.is_some() {
            photo_controls.push(button(p, "profile-photo-remove", t!("settings_profile_photo_remove"), Variant::Ghost, None, !f.busy).on_press(|s: &mut Host| s.save_profile_photo(None)));
        }
    }
    you.push(item(p, "profile-photo", None, t!("settings_profile_photo"), Some(t!("settings_profile_photo_hint").into()), photo_controls));
    let Some(mine) = &f.mine else {
        // An older server: the name as the account knows it, and no form.
        you.push(item(p, "profile-name", None, t!("settings_profile_name"), None, vec![text(me.name.clone()).color(p.muted).truncate().max_w(320.0)]));
        you.push(item(p, "profile-role", None, t!("settings_profile_role"), None, vec![text(role.to_owned()).color(p.muted)]));
        you.push(item(p, "profile-bots", None, t!("settings_profile_bots"), None, vec![text(bots).color(p.muted)]));
        if f.unsupported {
            you.push(el().key("profile-old-server").w_full().px(16.0).py(12.0).child(panels::faint(p, t!("settings_profile_old_server"))));
        }
        return vec![card(p, "profile-you", Some(t!("settings_profile_you")), None, you)];
    };
    let fields = |rows: Vec<El>| col().key("profile-fields").w_full().px(16.0).py(12.0).gap(10.0).children(rows);
    you.push(fields(vec![panels::field(p, "profile-name", t!("settings_profile_name"), &f.name, false, |s| &mut s.settings.profile.name)]));
    if let Some(email) = mine.email.as_deref().filter(|e| !e.is_empty()) {
        you.push(item(p, "profile-email", None, t!("settings_profile_email"), None, vec![text(email.to_owned()).color(p.muted).truncate().max_w(320.0)]));
    }
    you.push(item(p, "profile-role", None, t!("settings_profile_role"), None, vec![text(role.to_owned()).color(p.muted)]));
    you.push(item(p, "profile-bots", None, t!("settings_profile_bots"), None, vec![text(bots).color(p.muted)]));

    let focus = chips(
        "profile-focus-choices",
        [Some(ProfileFocus::Work), Some(ProfileFocus::Personal), Some(ProfileFocus::Both), None]
            .into_iter()
            .map(|c| panels::choice(p, &format!("profile-focus-{}", focus_words(c)), focus_words(c), f.focus == c).on_press(move |s: &mut Host| {
                s.settings.profile.focus = c;
                s.settings.profile.saved = false;
            }))
            .collect(),
    );
    let help = chips(
        "profile-help-choices",
        HELP.iter()
            .map(|h| {
                let on = f.help.iter().any(|g| g == h);
                panels::choice(p, &format!("profile-help-{h}"), help_words(h), on).on_press(move |s: &mut Host| {
                    let list = &mut s.settings.profile.help;
                    if on { list.retain(|g| g != h) } else { list.push((*h).to_owned()) }
                    s.settings.profile.saved = false;
                })
            })
            .collect(),
    );
    let label = |words: &str| text(words.to_owned()).font(rune::tok::type_::LABEL).color(p.muted);
    let using = fields(vec![
        panels::field(p, "profile-address", t!("settings_profile_address"), &f.address, false, |s| &mut s.settings.profile.address),
        panels::faint(p, t!("settings_profile_address_hint")),
        panels::field(p, "profile-occupation", t!("settings_profile_occupation"), &f.occupation, false, |s| &mut s.settings.profile.occupation),
        label(t!("settings_profile_focus")),
        focus,
        label(t!("settings_profile_help")),
        help,
    ]);
    let about = fields(vec![panels::field(p, "profile-about", t!("settings_profile_about"), &f.about, true, |s| &mut s.settings.profile.about)]);

    let mut end = row().key("profile-actions").w_full().px(16.0).py(8.0).gap(8.0).center_y();
    if let Some(e) = &f.error {
        end = end.child(text(e.clone()).color(p.danger).wrap().shrink());
    } else if f.saved {
        end = end.child(text(t!("settings_profile_saved").to_owned()).color(p.muted));
    }
    let ready = f.changed() && !f.busy && !f.name.text.trim().is_empty();
    end = end.child(spacer()).child(button(p, "profile-save", t!("settings_profile_save"), Variant::Submit, None, ready).on_press(Host::save_profile));

    vec![
        card(p, "profile-you", Some(t!("settings_profile_you")), None, you),
        card(p, "profile-use", Some(t!("settings_profile_use")), None, vec![using]),
        card(p, "profile-about", Some(t!("settings_profile_about_title")), Some(t!("settings_profile_about_hint").into()), vec![about]),
        end,
    ]
}

/// A picture file made into a small square PNG, as a data URL.
fn photo_url(bytes: &[u8]) -> anyhow::Result<String> {
    let img = image::load_from_memory(bytes)?.resize_to_fill(PHOTO_SIDE, PHOTO_SIDE, image::imageops::FilterType::Triangle);
    let mut png = std::io::Cursor::new(vec![]);
    img.write_to(&mut png, image::ImageFormat::Png)?;
    Ok(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png.into_inner())))
}

/// The picture of a data URL, square, to draw.
fn photo_pixels(url: &str) -> Option<Pixels> {
    let data = url.split_once(";base64,")?.1;
    let bytes = base64::engine::general_purpose::STANDARD.decode(data).ok()?;
    let side = PHOTO_SIDE / 2;
    let img = image::load_from_memory(&bytes).ok()?.resize_to_fill(side, side, image::imageops::FilterType::Triangle).to_rgba8();
    Some(Pixels::from_rgba(img.width(), img.height(), img.into_raw()))
}

impl Host {
    pub(crate) fn load_profile(&self) {
        let api = self.api.clone();
        self.job(async move { Ok(Loaded::Profile(api.profile().await?)) });
    }

    /// The profile as the server keeps it; the picture is asked for again, as it may be another server's by now.
    pub(crate) fn profile_loaded(&mut self, mine: Option<MyProfile>) {
        let f = &mut self.settings.profile;
        f.busy = false;
        f.photo = None;
        f.saved = false;
        f.error = None;
        let Some(mine) = mine else {
            f.mine = None;
            f.unsupported = true;
            return;
        };
        let photo = mine.has_photo;
        self.took_profile(mine);
        if photo {
            let api = self.api.clone();
            self.job(async move { Ok(Loaded::ProfilePhoto(api.profile_photo().await?)) });
        }
    }

    /// The server said the profile changed: read it again, quietly, so the name and picture here follow.
    pub(crate) fn profile_changed_elsewhere(&self) {
        let api = self.api.clone();
        self.job(async move { Ok(Loaded::ProfileElsewhere(api.profile().await?)) });
    }

    /// A profile changed on another device, as now kept. A form being saved or edited here is left as it is, as
    /// what the person writes wins over what came; a change from this device's own save is already shown.
    pub(crate) fn profile_elsewhere(&mut self, mine: Option<MyProfile>) {
        let Some(mine) = mine else { return };
        let f = &self.settings.profile;
        if f.busy || f.changed() {
            return;
        }
        let photo = mine.has_photo;
        if f.mine.as_ref() != Some(&mine) {
            self.took_profile(mine);
        }
        // The picture may have changed alone.
        if photo {
            let api = self.api.clone();
            self.job(async move { Ok(Loaded::ProfilePhoto(api.profile_photo().await?)) });
        }
    }

    fn took_profile(&mut self, mine: MyProfile) {
        if let Some(me) = &mut self.me {
            me.name = mine.name.clone();
        }
        self.settings.profile.fill(mine);
    }

    pub(crate) fn profile_photo_loaded(&mut self, url: Option<String>) {
        let f = &mut self.settings.profile;
        f.busy = false;
        f.photo = url.as_deref().and_then(photo_pixels);
    }

    pub(crate) fn profile_failed(&mut self, why: String) {
        let f = &mut self.settings.profile;
        f.busy = false;
        f.saved = false;
        f.error = Some(why);
    }

    fn save_profile(&mut self) {
        let f = &mut self.settings.profile;
        if !f.changed() || f.busy {
            return;
        }
        let edit = f.edit();
        f.busy = true;
        f.error = None;
        let api = self.api.clone();
        self.job(async move {
            Ok(match api.edit_profile(&edit).await {
                Ok(mine) => Loaded::ProfileSaved(mine),
                Err(e) => Loaded::ProfileFailed(format!("{e:#}")),
            })
        });
    }

    pub(crate) fn profile_saved(&mut self, mine: MyProfile) {
        self.settings.profile.busy = false;
        self.took_profile(mine);
        self.settings.profile.saved = true;
    }

    fn pick_profile_photo(&mut self, tx: &mut Tx) {
        let options = rune::FileDialogOptions::new().filter(t!("settings_profile_photo_kind"), &["png", "jpg", "jpeg", "webp", "gif", "bmp"]);
        tx.open_file(options, |s: &mut Host, picked: rune::FileDialogResult, tx: &mut Tx| {
            match picked {
                Ok(Some(path)) => {
                    let api = s.api.clone();
                    s.settings.profile.busy = true;
                    s.settings.profile.error = None;
                    s.job(async move {
                        let made = tokio::task::spawn_blocking(move || std::fs::read(&path).map_err(anyhow::Error::from).and_then(|b| photo_url(&b))).await?;
                        let url = match made {
                            Ok(url) => url,
                            Err(_) => return Ok(Loaded::ProfileFailed(t!("settings_profile_photo_unreadable").into())),
                        };
                        Ok(match api.set_profile_photo(Some(url.clone())).await {
                            Ok(_) => Loaded::ProfilePhoto(Some(url)),
                            Err(e) => Loaded::ProfileFailed(format!("{e:#}")),
                        })
                    });
                }
                Ok(None) => {}
                Err(e) => s.settings.profile.error = Some(t!("settings_profile_photo_failed", why = e)),
            }
            s.rebuild();
            tx.instant();
        });
    }

    fn save_profile_photo(&mut self, url: Option<String>) {
        self.settings.profile.busy = true;
        let api = self.api.clone();
        self.job(async move {
            Ok(match api.set_profile_photo(url.clone()).await {
                Ok(_) => Loaded::ProfilePhoto(url),
                Err(e) => Loaded::ProfileFailed(format!("{e:#}")),
            })
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chosen_picture_becomes_a_small_square_that_draws() {
        let mut png = std::io::Cursor::new(vec![]);
        image::RgbaImage::from_pixel(600, 300, image::Rgba([200, 10, 10, 255])).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let url = photo_url(png.get_ref()).unwrap();
        assert!(url.starts_with("data:image/png;base64,"));
        let px = photo_pixels(&url).unwrap();
        assert_eq!(px.size(), (PHOTO_SIDE / 2, PHOTO_SIDE / 2));
        assert!(photo_url(b"not a picture").is_err());
    }

    #[test]
    fn the_form_knows_when_it_was_changed() {
        let mut f = Form::default();
        f.fill(MyProfile { name: "Erhan".into(), profile: Profile { address_as: "Erhan Bey".into(), ..Default::default() }, ..Default::default() });
        assert!(!f.changed());
        f.address = TextEdit::new("Erhan Bey ");
        assert!(!f.changed(), "spaces around do not count");
        f.help.push("code".into());
        assert!(f.changed());
    }
}
