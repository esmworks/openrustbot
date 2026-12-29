//! `Debug` for the types that carry a secret (a password, a token, a key, a card number): `{:?}` of one of them, in
//! a log line or an error, shows its other fields and only whether each secret is there, never the secret itself.

use std::fmt;

/// A secret field as `Debug` shows it: `""` when it is empty, `<hidden>` otherwise; `None` stays `None`.
pub(crate) struct Hidden<'a, T>(pub(crate) &'a T);

impl fmt::Debug for Hidden<'_, String> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.is_empty() { f.write_str("\"\"") } else { f.write_str("<hidden>") }
    }
}

impl fmt::Debug for Hidden<'_, Option<String>> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            None => f.write_str("None"),
            Some(secret) => f.debug_tuple("Some").field(&Hidden(secret)).finish(),
        }
    }
}

impl fmt::Debug for Hidden<'_, Vec<String>> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "<{} hidden>", self.0.len())
    }
}

/// Writes `Debug` for a struct whose fields after the `;` are secrets. Every field is named, so a field added to the
/// struct later stops the build until it is put on one side or the other, rather than being printed unseen.
macro_rules! debug_without_secrets {
    ($ty:ident { $($shown:ident),* ; $($secret:ident),+ }) => {
        impl ::std::fmt::Debug for $ty {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                let $ty { $($shown,)* $($secret,)+ } = self;
                f.debug_struct(stringify!($ty))
                    $(.field(stringify!($shown), $shown))*
                    $(.field(stringify!($secret), &$crate::secrets::Hidden($secret)))+
                    .finish()
            }
        }
    };
}

pub(crate) use debug_without_secrets;

#[cfg(test)]
mod tests {
    use crate::{NewVaultLogin, PushRegister};

    #[test]
    fn debug_shows_whether_a_secret_is_there_but_not_the_secret() {
        let login = NewVaultLogin {
            site: "example.com".into(),
            username: "ada".into(),
            password: Some("correct horse".into()),
            totp: None,
            ..Default::default()
        };
        let shown = format!("{login:?}");
        assert!(shown.contains("example.com") && shown.contains("ada"), "{shown}");
        assert!(!shown.contains("correct horse"), "{shown}");
        assert!(shown.contains("password: Some(<hidden>)") && shown.contains("totp: None"), "{shown}");

        let register = PushRegister { token: "abc123".into(), ..Default::default() };
        let shown = format!("{register:?}");
        assert!(!shown.contains("abc123"), "{shown}");
        assert!(shown.contains("token: <hidden>") && shown.contains("seal_key: \"\""), "{shown}");
    }
}
