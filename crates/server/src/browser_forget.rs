//! Forgets what one site keeps in a bot's browser, for a site that is stuck on a broken sign-in or is to start over as
//! someone new, with every other site's sign-in kept. Its cookies go (those its address is sent, so also the ones of
//! the whole domain, and those of the hosts under it), and what its pages store under the address. The cookies are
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
    let origin = url.origin().ascii_serialization();
    let open = s.eval("location.origin").await.ok();
    if open.as_deref() == Some(origin.as_str()) {
        // What the tab alone keeps is out of reach of the browser's own clearing.
        let _ = s.eval("(() => { try { sessionStorage.clear() } catch {} return '' })()").await;
    }
    s.call("Storage.clearDataForOrigin", json!({ "origin": origin, "storageTypes": STORED })).await?;
    let got = s.call("Storage.getCookies", json!({})).await?;
    for c in got.get("cookies").and_then(Value::as_array).into_iter().flatten() {
        if !c.get("domain").and_then(Value::as_str).is_some_and(|d| of_site(&host, d)) {
            continue;
        }
        let mut which = json!({ "name": c.get("name"), "domain": c.get("domain"), "path": c.get("path") });
        if let (Some(o), Some(partition)) = (which.as_object_mut(), c.get("partitionKey").filter(|p| !p.is_null())) {
            o.insert("partitionKey".into(), partition.clone());
        }
        s.call("Network.deleteCookies", which).await?;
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
    let site = host.strip_prefix("www.").unwrap_or(host);
    let whole = domain.starts_with('.');
    let domain = domain.trim_start_matches('.');
    let under = |a: &str, b: &str| a.strip_suffix(b).is_some_and(|rest| rest.ends_with('.'));
    domain == host || domain == site || under(domain, site) || (whole && under(site, domain))
}

#[cfg(test)]
mod tests {
    use super::of_site;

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
