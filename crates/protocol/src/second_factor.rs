//! What a person needs beside a key: the codes of an authenticator app, asked where a new device gets in, and the change
//! of the server's access key.

use crate::DeviceToken;
use crate::secrets::debug_without_secrets;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `GET /api/second-factor`: whether the caller has an authenticator app set up.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SecondFactor {
    pub on: bool,
    #[serde(default)]
    pub since: Option<i64>,
    /// Recovery codes not used yet.
    #[serde(default)]
    pub recovery_left: u32,
    /// Whether the caller came with the server's access key, which stops opening the server once this is on.
    #[serde(default)]
    pub with_access_key: bool,
    /// Whether the caller may change the access key: the owner, of a server that keeps the key itself.
    #[serde(default)]
    pub changes_access_key: bool,
}

/// `POST /api/second-factor`: a new secret for the authenticator app. Nothing asks for its codes until one of them is
/// sent back with [`ConfirmSecondFactor`].
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SecondFactorSetup {
    /// The secret in base32, to type by hand.
    pub secret: String,
    /// The same as an `otpauth://` link, for a QR code.
    pub link: String,
}

debug_without_secrets!(SecondFactorSetup { ; secret, link });

/// `POST /api/second-factor/confirm`: a code of the new secret, which turns it on.
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ConfirmSecondFactor {
    pub code: String,
    /// The asking device's name, for the session it gets when it came with the access key.
    pub device: String,
}

debug_without_secrets!(ConfirmSecondFactor { device; code });

/// The answer to [`ConfirmSecondFactor`].
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SecondFactorOn {
    pub recovery: RecoveryCodes,
    /// A session of the device's own, when it came with the access key: it uses this from now on.
    #[serde(default)]
    pub session: Option<DeviceToken>,
}

/// Codes that each stand for one code of the authenticator app, once. Shown when they are made and never again.
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryCodes {
    pub codes: Vec<String>,
}

debug_without_secrets!(RecoveryCodes { ; codes });

/// A code of the authenticator app or a recovery code, where one is asked: `POST /api/pair`, `POST
/// /api/second-factor/off`, `POST /api/second-factor/recovery` and `POST /api/access-key/change`. None where the server
/// asks for none.
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct WithCode {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

debug_without_secrets!(WithCode { ; code });

/// `POST /api/sessions/key`: trades the server's access key, and a code where the owner's authenticator app is asked for,
/// for a device session.
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct KeyDevice {
    pub key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    pub device: String,
}

debug_without_secrets!(KeyDevice { device; key, code });

/// The server's access key after `POST /api/access-key/change`. The old one opens nothing from then on; paired devices
/// go on.
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AccessKey {
    pub key: String,
}

debug_without_secrets!(AccessKey { ; key });
