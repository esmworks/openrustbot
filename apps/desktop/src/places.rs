//! Where bots sit in the person's sidebar: pinned among the large faces at the top, or in a section (a team space, a
//! folder or "Özel"), in the person's own order. "Sabitle" and a dropped drag move a bot: on screen at once, then on the
//! server, which keeps the order per person so the phone and another computer show the same.

use crate::Host;
use crate::panels::Loaded;
use protocol::{Bot, BotPlace, ServerMsg, UpdateBot};

/// The section key of the person's own bots outside any folder.
pub const PRIVATE: &str = "private";

/// Where a bot can be put.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Spot {
    Pinned,
    /// A folder's id, or [`PRIVATE`].
    Section(String),
}

/// The payload of a bot being dragged: its id.
pub struct Dragged(pub String);

/// Where a drop would land: the line drawn there while a bot is dragged over it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DropAt {
    pub spot: Spot,
    /// The bot it would go before; none for last.
    pub before: Option<String>,
    /// Over the section's empty part rather than a bot: the section is shaded instead of a line drawn.
    pub whole: bool,
}

impl Host {
    pub(crate) fn is_pinned(&self, bot: &str) -> bool {
        self.store.place(bot).is_some_and(|p| p.pinned)
    }

    /// Whether it is the person's assistant, which stays among the pinned and in no section.
    pub(crate) fn is_assistant(&self, bot: &str) -> bool {
        self.store.bots().iter().any(|b| b.id == bot && b.assistant)
    }

    /// `bots` in the person's order; bots never placed follow the placed ones, in the order they were made.
    pub(crate) fn in_order<'a>(&self, mut bots: Vec<&'a Bot>) -> Vec<&'a Bot> {
        bots.sort_by_key(|b| self.store.place(&b.id).map_or(i64::MAX, |p| p.position));
        bots
    }

    /// The bots in `spot`, in order, `except` left out: what a drop there renumbers.
    fn members(&self, spot: &Spot, except: &str) -> Vec<String> {
        let bots = self.store.bots().iter().filter(|b| b.archived != Some(true) && b.id != except).filter(|b| match spot {
            Spot::Pinned => self.is_pinned(&b.id),
            Spot::Section(key) => !self.is_pinned(&b.id) && self.section_of(b) == *key,
        });
        self.in_order(bots.collect()).into_iter().map(|b| b.id.clone()).collect()
    }

    /// Whether `bot` may go to `spot`. Anyone pins a bot they see and orders the bots of a section they see; moving
    /// one to another section follows who may place it there.
    pub(crate) fn may_put(&self, bot: &str, spot: &Spot) -> bool {
        let Some(b) = self.store.bots().iter().find(|b| b.id == bot) else { return false };
        match spot {
            Spot::Pinned => true,
            Spot::Section(key) => self.may_move_to(b, key),
        }
    }

    /// Whether the list may be dragged now: not while it is narrowed, where an order could not be shown whole.
    pub(crate) fn drag_on(&self) -> bool {
        !self.only_unread && self.bot_search.as_ref().is_none_or(|e| e.text.trim().is_empty())
    }

    /// Puts `bot` in `spot`, before `before` or last. A section that is not its own moves it into that folder; into or
    /// out of a team space it is asked about first, since that opens the bot to people or closes it to them.
    pub(crate) fn put_bot(&mut self, bot: String, spot: Spot, before: Option<String>) {
        self.menu = None;
        self.drop_at = None;
        if !self.may_put(&bot, &spot) {
            return;
        }
        let Some(b) = self.store.bots().iter().find(|b| b.id == bot).cloned() else { return };
        // Dropped on itself: it stays where it is.
        if before.as_deref() == Some(bot.as_str()) {
            return;
        }
        if let Spot::Section(key) = &spot {
            let to = (key != PRIVATE).then(|| key.clone());
            if *key != self.section_of(&b) {
                if self.space_of(&b).is_some() || to.as_deref().is_some_and(|t| self.store.groups().iter().any(|g| g.id == t && g.kind.is_some())) {
                    return self.ask_move(bot, to);
                }
                self.store.apply(ServerMsg::Bot { rev: 0, bot: Bot { group: to.clone(), ..b.clone() } });
                let api = self.api.clone();
                let (id, change) = (bot.clone(), UpdateBot { group: Some(to.unwrap_or_default()), ..Default::default() });
                self.act(async move { Ok(Loaded::Bot(api.update_bot(&id, &change).await?)) });
            }
        }
        let mut order = self.members(&spot, &bot);
        let at = before.as_ref().and_then(|x| order.iter().position(|o| o == x)).unwrap_or(order.len());
        order.insert(at, bot);
        let pinned = spot == Spot::Pinned;
        let places: Vec<BotPlace> = order
            .into_iter()
            .enumerate()
            .map(|(i, id)| BotPlace { bot: id, pinned, position: i as i64 })
            .filter(|p| self.store.place(&p.bot) != Some(p))
            .collect();
        if places.is_empty() {
            return;
        }
        self.store.put_places(places.clone());
        let api = self.api.clone();
        self.act(async move { Ok(Loaded::Places(api.set_places(places).await?)) });
    }

    /// "Sabitle": last among the pinned. "Sabitlemeyi kaldır": back to its section, last there; a shared bot goes back
    /// to the shared ones.
    pub(crate) fn toggle_pin(&mut self, bot: String) {
        if self.is_pinned(&bot) {
            let Some(b) = self.store.bots().iter().find(|b| b.id == bot).cloned() else { return };
            let key = self.section_of(&b);
            if key != "shared" {
                self.put_bot(bot, Spot::Section(key), None);
            } else {
                self.menu = None;
                let place = BotPlace { bot, pinned: false, position: 0 };
                self.store.put_places(vec![place.clone()]);
                let api = self.api.clone();
                self.act(async move { Ok(Loaded::Places(api.set_places(vec![place]).await?)) });
            }
        } else {
            self.put_bot(bot, Spot::Pinned, None);
        }
    }
}
