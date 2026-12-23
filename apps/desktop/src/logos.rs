//! The logos of the services in the connection catalog, each a 96-pixel PNG kept in the app and decoded the first
//! time it is drawn. A service with no logo here shows its first letter instead.

use std::cell::RefCell;
use std::collections::HashMap;

use rune::Pixels;

/// The logo of the catalog service `id`, decoded once; none when the app has no logo for it.
pub fn logo(id: &str) -> Option<Pixels> {
    thread_local! {
        static DECODED: RefCell<HashMap<&'static str, Option<Pixels>>> = RefCell::new(HashMap::new());
    }
    let (key, bytes) = FILES.iter().find(|(k, _)| *k == id)?;
    DECODED.with(|d| d.borrow_mut().entry(key).or_insert_with(|| decode(bytes)).clone())
}

/// Straight-alpha RGBA8 from a PNG of any colour type.
pub(crate) fn decode(bytes: &[u8]) -> Option<Pixels> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut buf).ok()?;
    let data = buf.get(..frame.buffer_size())?;
    let rgba: Vec<u8> = match frame.color_type {
        png::ColorType::Rgba => data.to_vec(),
        png::ColorType::Rgb => data.chunks_exact(3).filter_map(|c| match *c {
            [r, g, b] => Some([r, g, b, 255]),
            _ => None,
        }).flatten().collect(),
        png::ColorType::GrayscaleAlpha => data.chunks_exact(2).filter_map(|c| match *c {
            [g, a] => Some([g, g, g, a]),
            _ => None,
        }).flatten().collect(),
        png::ColorType::Grayscale => data.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return None,
    };
    Some(Pixels::from_rgba(frame.width, frame.height, rgba))
}

const FILES: &[(&str, &[u8])] = &[
    ("15five", include_bytes!("../../../assets/connections/15five.png")),
    ("airtable", include_bytes!("../../../assets/connections/airtable.png")),
    ("airwallex", include_bytes!("../../../assets/connections/airwallex.png")),
    ("algolia", include_bytes!("../../../assets/connections/algolia.png")),
    ("amplitude", include_bytes!("../../../assets/connections/amplitude.png")),
    ("apify", include_bytes!("../../../assets/connections/apify.png")),
    ("apollo-io", include_bytes!("../../../assets/connections/apollo-io.png")),
    ("asana", include_bytes!("../../../assets/connections/asana.png")),
    ("atlassian", include_bytes!("../../../assets/connections/atlassian.png")),
    ("attio", include_bytes!("../../../assets/connections/attio.png")),
    ("aws-knowledge", include_bytes!("../../../assets/connections/aws-knowledge.png")),
    ("axiom", include_bytes!("../../../assets/connections/axiom.png")),
    ("basecamp", include_bytes!("../../../assets/connections/basecamp.png")),
    ("beehiiv", include_bytes!("../../../assets/connections/beehiiv.png")),
    ("box", include_bytes!("../../../assets/connections/box.png")),
    ("bright-data", include_bytes!("../../../assets/connections/bright-data.png")),
    ("buffer", include_bytes!("../../../assets/connections/buffer.png")),
    ("buildkite", include_bytes!("../../../assets/connections/buildkite.png")),
    ("cal-com", include_bytes!("../../../assets/connections/cal-com.png")),
    ("calendly", include_bytes!("../../../assets/connections/calendly.png")),
    ("canva", include_bytes!("../../../assets/connections/canva.png")),
    ("circleci", include_bytes!("../../../assets/connections/circleci.png")),
    ("clerk", include_bytes!("../../../assets/connections/clerk.png")),
    ("clickhouse", include_bytes!("../../../assets/connections/clickhouse.png")),
    ("clickup", include_bytes!("../../../assets/connections/clickup.png")),
    ("close", include_bytes!("../../../assets/connections/close.png")),
    ("cloudflare", include_bytes!("../../../assets/connections/cloudflare.png")),
    ("cloudflare-docs", include_bytes!("../../../assets/connections/cloudflare-docs.png")),
    ("cloudflare-observability", include_bytes!("../../../assets/connections/cloudflare-observability.png")),
    ("cloudflare-radar", include_bytes!("../../../assets/connections/cloudflare-radar.png")),
    ("coda", include_bytes!("../../../assets/connections/coda.png")),
    ("contentful", include_bytes!("../../../assets/connections/contentful.png")),
    ("context7", include_bytes!("../../../assets/connections/context7.png")),
    ("customer-io", include_bytes!("../../../assets/connections/customer-io.png")),
    ("daloopa", include_bytes!("../../../assets/connections/daloopa.png")),
    ("datadog", include_bytes!("../../../assets/connections/datadog.png")),
    ("deepwiki", include_bytes!("../../../assets/connections/deepwiki.png")),
    ("devcycle", include_bytes!("../../../assets/connections/devcycle.png")),
    ("dialpad", include_bytes!("../../../assets/connections/dialpad.png")),
    ("digitalocean", include_bytes!("../../../assets/connections/digitalocean.png")),
    ("discord", include_bytes!("../../../assets/connections/discord.png")),
    ("dropbox", include_bytes!("../../../assets/connections/dropbox.png")),
    ("egnyte", include_bytes!("../../../assets/connections/egnyte.png")),
    ("elevenlabs", include_bytes!("../../../assets/connections/elevenlabs.png")),
    ("evernote", include_bytes!("../../../assets/connections/evernote.png")),
    ("exa", include_bytes!("../../../assets/connections/exa.png")),
    ("excalidraw", include_bytes!("../../../assets/connections/excalidraw.png")),
    ("factset", include_bytes!("../../../assets/connections/factset.png")),
    ("fathom", include_bytes!("../../../assets/connections/fathom.png")),
    ("fireflies", include_bytes!("../../../assets/connections/fireflies.png")),
    ("framer", include_bytes!("../../../assets/connections/framer.png")),
    ("front", include_bytes!("../../../assets/connections/front.png")),
    ("gamma", include_bytes!("../../../assets/connections/gamma.png")),
    ("gitbook", include_bytes!("../../../assets/connections/gitbook.png")),
    ("github", include_bytes!("../../../assets/connections/github.png")),
    ("gitlab", include_bytes!("../../../assets/connections/gitlab.png")),
    ("gmail", include_bytes!("../../../assets/connections/gmail.png")),
    ("gong", include_bytes!("../../../assets/connections/gong.png")),
    ("google-calendar", include_bytes!("../../../assets/connections/google-calendar.png")),
    ("google-chat", include_bytes!("../../../assets/connections/google-chat.png")),
    ("google-contacts", include_bytes!("../../../assets/connections/google-contacts.png")),
    ("google-docs", include_bytes!("../../../assets/connections/google-docs.png")),
    ("google-drive", include_bytes!("../../../assets/connections/google-drive.png")),
    ("google-sheets", include_bytes!("../../../assets/connections/google-sheets.png")),
    ("google-slides", include_bytes!("../../../assets/connections/google-slides.png")),
    ("grafana", include_bytes!("../../../assets/connections/grafana.png")),
    ("granola", include_bytes!("../../../assets/connections/granola.png")),
    ("greenhouse", include_bytes!("../../../assets/connections/greenhouse.png")),
    ("guru", include_bytes!("../../../assets/connections/guru.png")),
    ("help-scout", include_bytes!("../../../assets/connections/help-scout.png")),
    ("heroku", include_bytes!("../../../assets/connections/heroku.png")),
    ("hex", include_bytes!("../../../assets/connections/hex.png")),
    ("honeycomb", include_bytes!("../../../assets/connections/honeycomb.png")),
    ("hubspot", include_bytes!("../../../assets/connections/hubspot.png")),
    ("hugging-face", include_bytes!("../../../assets/connections/hugging-face.png")),
    ("hunter", include_bytes!("../../../assets/connections/hunter.png")),
    ("ifttt", include_bytes!("../../../assets/connections/ifttt.png")),
    ("incident-io", include_bytes!("../../../assets/connections/incident-io.png")),
    ("instantdb", include_bytes!("../../../assets/connections/instantdb.png")),
    ("instantly", include_bytes!("../../../assets/connections/instantly.png")),
    ("intercom", include_bytes!("../../../assets/connections/intercom.png")),
    ("invideo", include_bytes!("../../../assets/connections/invideo.png")),
    ("jam", include_bytes!("../../../assets/connections/jam.png")),
    ("jotform", include_bytes!("../../../assets/connections/jotform.png")),
    ("kiwi-com", include_bytes!("../../../assets/connections/kiwi-com.png")),
    ("klaviyo", include_bytes!("../../../assets/connections/klaviyo.png")),
    ("kolaybi", include_bytes!("../../../assets/connections/kolaybi.png")),
    ("kolaybi-api", include_bytes!("../../../assets/connections/kolaybi-api.png")),
    ("krisp", include_bytes!("../../../assets/connections/krisp.png")),
    ("linear", include_bytes!("../../../assets/connections/linear.png")),
    ("lucid", include_bytes!("../../../assets/connections/lucid.png")),
    ("make", include_bytes!("../../../assets/connections/make.png")),
    ("mapbox", include_bytes!("../../../assets/connections/mapbox.png")),
    ("mercury", include_bytes!("../../../assets/connections/mercury.png")),
    ("microsoft-learn", include_bytes!("../../../assets/connections/microsoft-learn.png")),
    ("mintlify", include_bytes!("../../../assets/connections/mintlify.png")),
    ("miro", include_bytes!("../../../assets/connections/miro.png")),
    ("mixpanel", include_bytes!("../../../assets/connections/mixpanel.png")),
    ("monday-com", include_bytes!("../../../assets/connections/monday-com.png")),
    ("morningstar", include_bytes!("../../../assets/connections/morningstar.png")),
    ("mural", include_bytes!("../../../assets/connections/mural.png")),
    ("mux", include_bytes!("../../../assets/connections/mux.png")),
    ("neon", include_bytes!("../../../assets/connections/neon.png")),
    ("netlify", include_bytes!("../../../assets/connections/netlify.png")),
    ("new-relic", include_bytes!("../../../assets/connections/new-relic.png")),
    ("notion", include_bytes!("../../../assets/connections/notion.png")),
    ("otter-ai", include_bytes!("../../../assets/connections/otter-ai.png")),
    ("paddle", include_bytes!("../../../assets/connections/paddle.png")),
    ("pagerduty", include_bytes!("../../../assets/connections/pagerduty.png")),
    ("pandadoc", include_bytes!("../../../assets/connections/pandadoc.png")),
    ("paypal", include_bytes!("../../../assets/connections/paypal.png")),
    ("pendo", include_bytes!("../../../assets/connections/pendo.png")),
    ("pitchbook", include_bytes!("../../../assets/connections/pitchbook.png")),
    ("plaid", include_bytes!("../../../assets/connections/plaid.png")),
    ("posthog", include_bytes!("../../../assets/connections/posthog.png")),
    ("postman", include_bytes!("../../../assets/connections/postman.png")),
    ("prisma-postgres", include_bytes!("../../../assets/connections/prisma-postgres.png")),
    ("productboard", include_bytes!("../../../assets/connections/productboard.png")),
    ("railway", include_bytes!("../../../assets/connections/railway.png")),
    ("raindrop-io", include_bytes!("../../../assets/connections/raindrop-io.png")),
    ("ramp", include_bytes!("../../../assets/connections/ramp.png")),
    ("readwise", include_bytes!("../../../assets/connections/readwise.png")),
    ("remote", include_bytes!("../../../assets/connections/remote.png")),
    ("render", include_bytes!("../../../assets/connections/render.png")),
    ("replicate", include_bytes!("../../../assets/connections/replicate.png")),
    ("resend", include_bytes!("../../../assets/connections/resend.png")),
    ("retool", include_bytes!("../../../assets/connections/retool.png")),
    ("rootly", include_bytes!("../../../assets/connections/rootly.png")),
    ("sanity", include_bytes!("../../../assets/connections/sanity.png")),
    ("semgrep", include_bytes!("../../../assets/connections/semgrep.png")),
    ("semrush", include_bytes!("../../../assets/connections/semrush.png")),
    ("sentry", include_bytes!("../../../assets/connections/sentry.png")),
    ("shortcut", include_bytes!("../../../assets/connections/shortcut.png")),
    ("similarweb", include_bytes!("../../../assets/connections/similarweb.png")),
    ("slack", include_bytes!("../../../assets/connections/slack.png")),
    ("square", include_bytes!("../../../assets/connections/square.png")),
    ("statsig", include_bytes!("../../../assets/connections/statsig.png")),
    ("stripe", include_bytes!("../../../assets/connections/stripe.png")),
    ("supabase", include_bytes!("../../../assets/connections/supabase.png")),
    ("tally", include_bytes!("../../../assets/connections/tally.png")),
    ("tavily", include_bytes!("../../../assets/connections/tavily.png")),
    ("thoughtspot", include_bytes!("../../../assets/connections/thoughtspot.png")),
    ("tl-dv", include_bytes!("../../../assets/connections/tl-dv.png")),
    ("todoist", include_bytes!("../../../assets/connections/todoist.png")),
    ("typeform", include_bytes!("../../../assets/connections/typeform.png")),
    ("upstash", include_bytes!("../../../assets/connections/upstash.png")),
    ("vanta", include_bytes!("../../../assets/connections/vanta.png")),
    ("vercel", include_bytes!("../../../assets/connections/vercel.png")),
    ("vimeo", include_bytes!("../../../assets/connections/vimeo.png")),
    ("webflow", include_bytes!("../../../assets/connections/webflow.png")),
    ("whimsical", include_bytes!("../../../assets/connections/whimsical.png")),
    ("wix", include_bytes!("../../../assets/connections/wix.png")),
    ("wordpress-com", include_bytes!("../../../assets/connections/wordpress-com.png")),
    ("workable", include_bytes!("../../../assets/connections/workable.png")),
    ("workos", include_bytes!("../../../assets/connections/workos.png")),
    ("x", include_bytes!("../../../assets/connections/x.png")),
    ("xero", include_bytes!("../../../assets/connections/xero.png")),
    ("zapier", include_bytes!("../../../assets/connections/zapier.png")),
    ("zoominfo", include_bytes!("../../../assets/connections/zoominfo.png")),
];

#[cfg(test)]
mod tests {
    /// Every logo kept in the app decodes.
    #[test]
    fn every_logo_decodes() {
        for (id, bytes) in super::FILES {
            assert!(super::decode(bytes).is_some(), "{id}");
        }
    }
}
