//! A person's payment cards in the vault. A bot never reads a number: it names the fields of a checkout page and the
//! server types the card into them, on a site the person agreed to, while they read the chat.

use crate::secrets::debug_without_secrets;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The card's network, told from its number.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum CardBrand {
    Visa,
    Mastercard,
    Amex,
    Troy,
    Discover,
    #[serde(other)]
    #[default]
    Other,
}

/// Why a site turned a card down, as the bot reported it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum CardProblemReason {
    Declined,
    Expired,
    Details,
    #[serde(other)]
    #[default]
    Other,
}

/// A site's refusal of the card: where (the page's own site, never the bot's word) and when.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct CardProblem {
    pub reason: CardProblemReason,
    pub site: String,
    pub at: i64,
}

/// `GET /api/vault/cards`: a card as its owner sees it. The number shows only by its last four digits; the security
/// code never shows.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct PaymentCard {
    pub id: String,
    /// What the person calls it; may be empty.
    pub label: String,
    pub brand: CardBrand,
    pub last4: String,
    pub exp_month: u32,
    pub exp_year: u32,
    pub has_cvc: bool,
    /// The name printed on it, when kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// The sites it may be filled on without asking again.
    #[serde(default)]
    pub sites: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<CardProblem>,
    pub created_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_used_at: Option<i64>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct PaymentCardList {
    pub cards: Vec<PaymentCard>,
}

/// `POST /api/vault/cards`: a new card, or with `id` a change to one kept. A kept card's number does not change (a
/// new card is a new record); a security code left out keeps the one kept, and `remove_cvc` drops it; a name on the
/// card left out keeps the one kept, and an empty one drops it.
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct NewPaymentCard {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default)]
    pub label: String,
    /// Needed for a new card; spaces and dashes are left out.
    #[serde(default)]
    pub number: String,
    pub exp_month: u32,
    /// Four digits, or two for this century.
    pub exp_year: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cvc: Option<String>,
    #[serde(default)]
    pub remove_cvc: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forget_sites: Vec<String>,
    /// The person read the warning a site's refusal left, and it goes.
    #[serde(default)]
    pub clear_problem: bool,
}

debug_without_secrets!(NewPaymentCard {
    id, label, exp_month, exp_year, remove_cvc, holder, note, forget_sites, clear_problem;
    number, cvc
});
