//! Where the services this server calls by itself are, besides their tool servers. Kept with the connections so that a
//! test can point one server at fakes while others run beside it.

use crate::connections::Connections;
use std::sync::{PoisonError, RwLock};

/// Where Gmail is.
#[derive(Clone, Debug)]
pub struct GmailAddresses {
    pub mcp: String,
    pub authorize: String,
    pub token: String,
    pub revoke: String,
    pub api: String,
}

/// Where a Microsoft account signs in, of any organisation or a personal one, and where its mail and calendar are.
#[derive(Clone, Debug)]
pub struct MicrosoftAddresses {
    pub authorize: String,
    pub token: String,
    pub api: String,
}

pub(crate) struct Addresses {
    gmail: RwLock<GmailAddresses>,
    calendar_api: RwLock<String>,
    microsoft: RwLock<MicrosoftAddresses>,
    kolaybi_api: RwLock<String>,
    github_api: RwLock<String>,
    /// `{server}` stands for the company's server code, as each has a host of its own.
    dia_api: RwLock<String>,
}

impl Default for Addresses {
    fn default() -> Self {
        Addresses {
            gmail: RwLock::new(GmailAddresses {
                mcp: "https://gmailmcp.googleapis.com/mcp/v1".into(),
                authorize: "https://accounts.google.com/o/oauth2/v2/auth".into(),
                token: "https://oauth2.googleapis.com/token".into(),
                revoke: "https://oauth2.googleapis.com/revoke".into(),
                api: "https://gmail.googleapis.com/gmail/v1/users/me".into(),
            }),
            calendar_api: RwLock::new("https://www.googleapis.com/calendar/v3".into()),
            microsoft: RwLock::new(MicrosoftAddresses {
                authorize: "https://login.microsoftonline.com/common/oauth2/v2.0/authorize".into(),
                token: "https://login.microsoftonline.com/common/oauth2/v2.0/token".into(),
                api: "https://graph.microsoft.com/v1.0/me".into(),
            }),
            github_api: RwLock::new("https://api.github.com".into()),
            kolaybi_api: RwLock::new("https://ofis-api.kolaybi.com/kolaybi/v1".into()),
            dia_api: RwLock::new("https://{server}.ws.dia.com.tr/api/v3".into()),
        }
    }
}

impl Connections {
    /// For tests: Gmail's addresses.
    pub fn set_gmail(&self, addresses: GmailAddresses) {
        *self.addresses.gmail.write().unwrap_or_else(PoisonError::into_inner) = addresses;
    }

    pub fn gmail(&self) -> GmailAddresses {
        self.addresses.gmail.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// For tests: where Google Calendar's API is.
    pub fn set_calendar_api(&self, api: &str) {
        *self.addresses.calendar_api.write().unwrap_or_else(PoisonError::into_inner) = api.trim_end_matches('/').to_owned();
    }

    pub fn calendar_api(&self) -> String {
        self.addresses.calendar_api.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// For tests: a Microsoft account's addresses.
    pub fn set_microsoft(&self, addresses: MicrosoftAddresses) {
        *self.addresses.microsoft.write().unwrap_or_else(PoisonError::into_inner) = addresses;
    }

    pub fn microsoft(&self) -> MicrosoftAddresses {
        self.addresses.microsoft.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// For tests: where KolayBi's API is.
    pub fn set_kolaybi_api(&self, api: &str) {
        *self.addresses.kolaybi_api.write().unwrap_or_else(PoisonError::into_inner) = api.trim_end_matches('/').to_owned();
    }

    /// For tests: where GitHub's API is.
    pub fn set_github_api(&self, api: &str) {
        *self.addresses.github_api.write().unwrap_or_else(PoisonError::into_inner) = api.trim_end_matches('/').to_owned();
    }

    pub fn github_api(&self) -> String {
        self.addresses.github_api.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn kolaybi_api(&self) -> String {
        self.addresses.kolaybi_api.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// For tests: where DİA's web service is, with `{server}` where the server code goes.
    pub fn set_dia_api(&self, api: &str) {
        *self.addresses.dia_api.write().unwrap_or_else(PoisonError::into_inner) = api.trim_end_matches('/').to_owned();
    }

    /// The web service of the company whose server code is `server`.
    pub fn dia_api(&self, server: &str) -> String {
        self.addresses.dia_api.read().unwrap_or_else(PoisonError::into_inner).replace("{server}", server)
    }
}
