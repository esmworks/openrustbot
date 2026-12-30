//! Trying a bot's web address before its service calls it. The person writes what a call would say, or begins with an
//! example made from the address's own filter; the filter is asked first, as for a real call, and what it lets through
//! is rehearsed: the routine runs with these words in its trial chat, and each step that would change something is only
//! written down. So a filter that turns every call away, or instructions that miss what the call says, show here rather
//! than in the first real call. Nothing is kept as a call of the address: its history holds what services sent.

use crate::App;
use crate::api::{Body, Failure, body, own_bot};
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use i18n::{Key, Text};
use protocol::{ErrorCode, Person, TriedBotWebhook, TryBotWebhook};
use serde_json::{Map, Value, json};
use std::sync::Arc;

type AppState = Arc<App>;

pub(crate) fn routes() -> axum::Router<AppState> {
    axum::Router::new().route("/api/bots/{bot}/webhooks/{webhook}/try", axum::routing::get(example).post(tried))
}

async fn example(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path((bot, id)): Path<(String, String)>) -> Result<Json<TryBotWebhook>, Failure> {
    let bot = own_bot(&app, &me, &bot).await?;
    let w = crate::bot_webhooks::one(&app, &bot.id, &id).await?;
    Ok(Json(example_of(w.filter.as_deref().unwrap_or_default())))
}

async fn tried(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path((bot, id)): Path<(String, String)>,
    b: Body<TryBotWebhook>,
) -> Result<Json<TriedBotWebhook>, Failure> {
    let call = body(b)?;
    let bot = own_bot(&app, &me, &bot).await?;
    let w = crate::bot_webhooks::one(&app, &bot.id, &id).await?;
    let routine = crate::bot_webhooks::target(&app, &me, &bot.id, &w.routine).await?;
    // As long as a real call may be, so what is tried here is what would come.
    let max = crate::routines::GIVEN_MAX;
    if call.body.len() > max * 4 {
        return Err(Failure(StatusCode::PAYLOAD_TOO_LARGE, ErrorCode::BadRequest, Text::with(Key::HookTooLong, [("max", max.to_string())])));
    }
    let event = call.event.as_deref().map(str::trim).filter(|e| !e.is_empty());
    if !crate::hook_calls::passes_as(w.filter.as_deref(), event, call.body.as_bytes()) {
        return Ok(Json(TriedBotWebhook { passes: false, trial: None }));
    }
    // Posted in the chat as it came, with no bot reading it: there is nothing to rehearse.
    if routine.settings.hook_post {
        return Ok(Json(TriedBotWebhook { passes: true, trial: None }));
    }
    let trial = crate::routine_trials::rehearse_with(&app, &me.id, &routine, &crate::routines::given_cut(&call.body)).await?;
    Ok(Json(TriedBotWebhook { passes: true, trial: Some(trial) }))
}

/// A call that `filter` lets through. The kind of event stands apart, as the services that name one name it in a header.
fn example_of(filter: &str) -> TryBotWebhook {
    let mut event = None;
    let mut call = json!({ "id": "example-1", "title": "Example", "message": "This is an example, not a real event." });
    for (field, value) in crate::routine_filter::example(filter) {
        match field.as_str() {
            "event" => event = Some(value),
            // Not a field: all of a call that is not JSON.
            "body" => return TryBotWebhook { body: value, event },
            _ => put(&mut call, &field, value),
        }
    }
    TryBotWebhook { body: serde_json::to_string_pretty(&call).unwrap_or_default(), event }
}

/// Writes `value` at `field`, whose dots lead into objects.
fn put(call: &mut Value, field: &str, value: String) {
    let mut at = call;
    for part in field.split('.') {
        if !at.is_object() {
            *at = Value::Object(Map::new());
        }
        let Some(inside) = at.as_object_mut() else { return };
        at = inside.entry(part).or_insert(Value::Null);
    }
    // `true` and `7` as a service writes them, not as text.
    *at = serde_json::from_str(&value).ok().filter(|v: &Value| v.is_boolean() || v.is_number()).unwrap_or(Value::String(value));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lets(filter: &str) -> bool {
        let call = example_of(filter);
        crate::hook_calls::passes_as(Some(filter), call.event.as_deref(), call.body.as_bytes())
    }

    #[test]
    fn the_example_of_every_ready_filter_passes_it() {
        for app in protocol::HOOK_APPS {
            for event in app.events {
                assert!(lets(event.filter), "{} {}: {}", app.app, event.id, example_of(event.filter).body);
            }
        }
    }

    #[test]
    fn an_example_is_built_from_each_kind_of_condition() {
        for filter in ["", "total>100", "total<10\ntotal!=3", "total>=1,5", "title~=urgent\ntitle~=order", "customer.email", "pull.merged=true\npull.number=7", "body~=down"] {
            assert!(lets(filter), "{filter}: {}", example_of(filter).body);
        }
        let call = example_of("event=push\npull.merged=true");
        assert_eq!(call.event.as_deref(), Some("push"));
        let body: Value = serde_json::from_str(&call.body).unwrap();
        assert_eq!(body["pull"]["merged"], true);
        assert!(body.get("event").is_none());
    }
}
