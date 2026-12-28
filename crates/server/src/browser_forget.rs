//! Forgets what one site keeps in a bot's browser, for a site that is stuck on a broken sign-in or is to start over as
//! someone new, with every other site's sign-in kept. Its cookies go (those its address is sent, so also the ones of
//! the whole domain, and those of the hosts under it), and what its pages store: under the address, under its name with
//! and without `www.`, and under each host below it that had cookies, as a sign-in may be kept there. The cookies are
//! shared by the bots on the profile (`browser_sync`), which takes them being gone as a sign-out and passes it on.

use crate::App;
use crate::browser::Session;
use anyhow::bail;
use serde_json::{Value, json};

/// What pages store, besides cookies, which are taken by their names.
const STORED: &str = "local_storage,indexeddb,websql,service_workers,cache_storage,file_systems,shared_storage,storage_buckets";

pub(crate) async fn forget(app: &App, bot: &str, s: &mut Session, address: &str) -> anyhow::Result<()> {
    let url = reqwest::Url::parse(address)?;
    let (Some(host), true) = (url.host_str().map(str::to_owned), matches!(url.scheme(), "http" | "https")) else {
        bail!("Only a web page has a site to forget.");
    };
    // What other bots on the profile signed in to since comes in first, to be forgotten too: deleted here unseen, it
    // would only come back with the next one.
    crate::browser_sync::sync(app, bot, s).await?;
    let origin = url.origin().ascii_serialization();
    let open = s.eval("location.origin").await.ok();
    if open.as_deref() == Some(origin.as_str()) {
        // What the tab alone keeps is out of reach of the browser's own clearing.
        let _ = s.eval("(() => { try { sessionStorage.clear() } catch {} return '' })()").await;
    }
    let got = s.call("Storage.getCookies", json!({})).await?;
    let mut hosts = names(&host);
    for c in got.get("cookies").and_then(Value::as_array).into_iter().flatten() {
        let Some(domain) = c.get("domain").and_then(Value::as_str).filter(|d| of_site(&host, d)) else { continue };
        let at = domain.trim_start_matches('.');
        // A domain above the host is other sites' too: only its cookies the host is sent go.
        if under(at, site(&host)) && !hosts.iter().any(|h| h == at) {
            hosts.push(at.to_owned());
        }
        let mut which = json!({ "name": c.get("name"), "domain": c.get("domain"), "path": c.get("path") });
        if let (Some(o), Some(partition)) = (which.as_object_mut(), c.get("partitionKey").filter(|p| !p.is_null())) {
            o.insert("partitionKey".into(), partition.clone());
        }
        s.call("Network.deleteCookies", which).await?;
    }
    let port = url.port().map(|p| format!(":{p}")).unwrap_or_default();
    for host in &hosts {
        s.call("Storage.clearDataForOrigin", json!({ "origin": format!("{}://{host}{port}", url.scheme()), "storageTypes": STORED })).await?;
    }
    // At once rather than when the person gives the browser back, and before the page is read again, which may set new
    // cookies of its own.
    crate::browser_sync::sync(app, bot, s).await?;
    if open.as_deref() == Some(origin.as_str()) {
        s.call("Page.reload", json!({})).await?;
    }
    Ok(())
}

/// Whether a cookie of `domain` belongs to the site at `host`: one the host is sent, or one of a host under it. `www.`
/// names the same site as the name without it.
fn of_site(host: &str, domain: &str) -> bool {
    let site = site(host);
    let whole = domain.starts_with('.');
    let domain = domain.trim_start_matches('.');
    domain == host || domain == site || under(domain, site) || (whole && under(site, domain))
}

fn site(host: &str) -> &str {
    host.strip_prefix("www.").unwrap_or(host)
}

/// Whether the host `a` is below `b`.
fn under(a: &str, b: &str) -> bool {
    a.strip_suffix(b).is_some_and(|rest| rest.ends_with('.'))
}

/// The names a site goes by: `host`, and the same with or without `www.`, which an address in digits has not.
fn names(host: &str) -> Vec<String> {
    let mut out = vec![host.to_owned()];
    if host.contains('.') && host.parse::<std::net::Ipv4Addr>().is_err() {
        out.push(host.strip_prefix("www.").map_or_else(|| format!("www.{host}"), str::to_owned));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{names, of_site};

    #[test]
    fn what_pages_store_goes_with_and_without_www() {
        assert_eq!(names("www.shop.com"), ["www.shop.com", "shop.com"]);
        assert_eq!(names("shop.com"), ["shop.com", "www.shop.com"]);
        assert_eq!(names("127.0.0.1"), ["127.0.0.1"]);
        assert_eq!(names("localhost"), ["localhost"]);
    }

    #[test]
    fn a_sites_cookies_are_those_its_address_is_sent_and_those_under_it() {
        for (host, domain) in [("shop.com", "shop.com"), ("shop.com", ".shop.com"), ("www.shop.com", "shop.com"), ("shop.com", "www.shop.com"), ("shop.com", "pay.shop.com"), ("mail.shop.com", ".shop.com")] {
            assert!(of_site(host, domain), "{host} {domain}");
        }
        for (host, domain) in [("shop.com", "myshop.com"), ("shop.com", "shop.com.tr"), ("mail.shop.com", "shop.com"), ("mail.shop.com", "docs.shop.com"), ("127.0.0.1", "0.0.1.example")] {
            assert!(!of_site(host, domain), "{host} {domain}");
        }
    }
}
