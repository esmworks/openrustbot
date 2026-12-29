//! The own OAuth app a connection signs in through, for a service that takes only apps registered with it (Google's
//! among them). One app serves every account of a provider by default; a person whose accounts belong to different
//! organisations may need one app per organisation, so a further account can name another app, or the app of a
//! chosen account, and an account's app can be changed after it was made.

use crate::App;
use crate::api::Failure;
use crate::connection_catalog::{entry, family};
use crate::connections::{Row, mine, not_found, of_person, refuse, save_secrets, set_status};
use crate::oauth;
use i18n::Key;
use protocol::{ConnectionAuth, ConnectionStatus, NewConnection, Person};

/// A client id and, when the app has one, its secret.
pub(crate) type OwnClient = (String, Option<String>);

/// Whether `a` and `b` are accounts of one service, or services of one provider, and so may sign in through one app.
fn same_provider(a: Option<&str>, b: Option<&str>) -> bool {
    a.is_some() && (a == b || family(a).is_some() && family(a) == family(b))
}

fn trimmed(s: Option<&String>) -> Option<String> {
    s.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}

/// The app a new connection to `catalog` signs in through: the one given, the one of the account named, or, for a
/// service that needs one, the first the person gave the service or its provider.
pub(crate) async fn for_new(app: &App, me: &Person, catalog: Option<&str>, new: &NewConnection) -> Result<Option<OwnClient>, Failure> {
    if let Some(id) = trimmed(new.client_id.as_ref()) {
        return Ok(Some((id, trimmed(new.client_secret.as_ref()))));
    }
    if let Some(other) = new.same_app_as.as_deref() {
        let row = mine(app, me, other).await?;
        if !same_provider(catalog, row.catalog.as_deref()) || row.secrets.own_client.is_none() {
            return Err(not_found());
        }
        return Ok(row.secrets.own_client);
    }
    let needs = catalog.and_then(entry).is_some_and(|e| e.client.is_some());
    if !needs {
        return Ok(None);
    }
    Ok(lent(app, &me.id, catalog).await?)
}

/// The own app a person already gave for the same catalog service, or for a service of the same provider.
async fn lent(app: &App, owner: &str, catalog: Option<&str>) -> anyhow::Result<Option<OwnClient>> {
    Ok(of_person(app, owner).await?.into_iter().filter(|r| same_provider(catalog, r.catalog.as_deref())).find_map(|r| r.secrets.own_client))
}

/// Puts another app in place of `row`'s. The tokens of the old app are given back and the connection waits for a
/// new sign-in. A secret left out keeps the one kept while the client id stays the same.
pub(crate) async fn change(app: &App, row: &Row, client_id: &str, client_secret: Option<&String>) -> Result<(), Failure> {
    if row.auth != ConnectionAuth::Oauth {
        return Err(refuse(Key::ConnectionNotOauth));
    }
    let id = client_id.trim();
    if id.is_empty() {
        return Err(refuse(Key::ConnectionNeedsClient));
    }
    let mut secrets = row.secrets.clone();
    let kept = secrets.own_client.as_ref().filter(|(was, _)| was == id).and_then(|(_, s)| s.clone());
    let secret = trimmed(client_secret).or(kept);
    if secrets.own_client.as_ref() == Some(&(id.to_owned(), secret.clone())) {
        return Ok(());
    }
    if let Some(state) = &secrets.oauth {
        oauth::revoke(&crate::connections::client_of(app, row), state).await;
    }
    crate::connections::sign_in_code::give_up(app, &row.id);
    secrets.own_client = Some((id.to_owned(), secret));
    secrets.oauth = None;
    secrets.redirect = None;
    save_secrets(app, row, &secrets).await?;
    set_status(app, &row.id, ConnectionStatus::SignedOut, None).await?;
    app.connections.forget_session(&row.id);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accounts_of_one_provider_share_an_app_and_others_do_not() {
        assert!(same_provider(Some("gmail"), Some("gmail")));
        assert!(same_provider(Some("gmail"), Some("google-drive")), "Google's services sign in through one app");
        assert!(!same_provider(Some("gmail"), Some("github")));
        assert!(!same_provider(None, None), "a server added by its address lends nothing");
    }
}
