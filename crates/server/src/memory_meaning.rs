//! Finding notes by what they mean, when the person turned that on: each note's text is turned into a vector by an
//! embeddings model of the person's own provider (OpenAI's `POST /embeddings`, which the other providers copy), and a
//! search finds the notes whose vector points the same way as the question's, besides those that share a word with it.
//!
//! The text of the notes goes to that provider, so it is a setting of the person (`memory_settings`), off until chosen,
//! and it uses the person's key. A vector is kept with a hash of the model and the text it was made from, so a note
//! that was changed, or a new model, is made again and an old vector is never compared with a new one.
//!
//! Nothing here may stop a note from being written or found: vectors are made after a write, by the memory worker,
//! and when the model cannot be reached search is the keyword search alone.

use crate::App;
use crate::notes::{self, COLUMNS, note_from};
use protocol::Note;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::Row;
use std::collections::HashMap;
use std::time::Duration;

/// Texts asked for in one request.
const BATCH: usize = 16;
const TIMEOUT: Duration = Duration::from_secs(30);
/// How long a search waits for the question's vector before it uses the shared words alone: a provider that is slow or
/// down must not hold up the bot's turn.
const QUESTION_TIMEOUT: Duration = Duration::from_secs(8);
/// How alike a note and a question must be, by cosine, for the note to be found without a shared word.
const MIN_COSINE: f32 = 0.45;
/// What a shared word adds, so a note that has both ranks above one that has either.
const KEYWORD_BONUS: f32 = 0.25;
/// Keyword hits taken into the mix.
const KEYWORD_POOL: i64 = 50;
/// Notes made ready before a search, so a search never waits for the whole backlog.
const BEFORE_SEARCH: usize = 32;
/// Notes made ready for one person in one pass of the worker.
const PER_PASS: usize = 200;

/// What a vector was made from.
pub fn key(model: &str, text: &str) -> String {
    let mut h = Sha256::new();
    h.update(model.as_bytes());
    h.update(b"\n");
    h.update(text.as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// The vector scaled to length 1, so the cosine of two is their dot product; `None` for one that has no direction.
fn normalized(v: Vec<f32>) -> Option<Vec<f32>> {
    let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    (norm.is_finite() && norm > 0.0).then(|| v.into_iter().map(|x| x / norm).collect())
}

fn to_blob(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn from_blob(b: &[u8]) -> Vec<f32> {
    b.chunks_exact(4).filter_map(|c| c.try_into().ok().map(f32::from_le_bytes)).collect()
}

/// How alike two vectors of length 1 are; 0 when they are of different sizes, as from different models.
fn cosine(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() { 0.0 } else { a.iter().zip(b).map(|(x, y)| x * y).sum() }
}

/// The vectors of `texts`, in order, from `model` (`provider/model`) with `person`'s key for the provider.
pub async fn embed(app: &App, person: &str, model: &str, texts: &[String]) -> anyhow::Result<Vec<Vec<f32>>> {
    embed_within(app, person, model, texts, TIMEOUT).await
}

/// [`embed`], each request given at most `timeout`.
async fn embed_within(app: &App, person: &str, model: &str, texts: &[String], timeout: Duration) -> anyhow::Result<Vec<Vec<f32>>> {
    let (provider_id, id) = crate::memory_settings::embeddings_model(model).ok_or_else(|| anyhow::anyhow!("{model} is not an embeddings model"))?;
    let (sealed, base_url) = app.hub.provider_key(person, provider_id).await?.ok_or_else(|| anyhow::anyhow!("no key for {provider_id}"))?;
    let api_key = app.secrets.open(&sealed, &crate::secrets::provider_bound(person, provider_id)).ok_or_else(|| anyhow::anyhow!("the key for {provider_id} cannot be read"))?;
    let given = engine::codezal::Provider { id: provider_id.into(), api_key, base_url };
    let (_, base, headers) = engine::codezal::endpoint(&given);
    let mut out = Vec::with_capacity(texts.len());
    for chunk in texts.chunks(BATCH) {
        let mut request = app.http.post(format!("{base}/embeddings")).timeout(timeout).json(&json!({ "model": id, "input": chunk }));
        for (k, v) in &headers {
            request = request.header(k, v);
        }
        let response = request.send().await.map_err(|e| anyhow::anyhow!("cannot reach {provider_id}: {}", e.without_url()))?;
        let status = response.status();
        let v: Value = response.json().await.unwrap_or(Value::Null);
        if !status.is_success() {
            let why = v.pointer("/error/message").and_then(Value::as_str).unwrap_or("no reason given");
            anyhow::bail!("{provider_id} answered {status}: {why}");
        }
        out.extend(read_vectors(&v, chunk.len())?);
    }
    Ok(out)
}

/// The vectors of an answer, put in the order of the texts by their `index`; one per text, each with a direction.
fn read_vectors(v: &Value, want: usize) -> anyhow::Result<Vec<Vec<f32>>> {
    let data = v.get("data").and_then(Value::as_array).ok_or_else(|| anyhow::anyhow!("the answer has no data"))?;
    anyhow::ensure!(data.len() == want, "asked for {want} vectors, got {}", data.len());
    let mut slots: Vec<Option<Vec<f32>>> = vec![None; want];
    for (position, item) in data.iter().enumerate() {
        let index = item.get("index").and_then(Value::as_u64).map_or(position, |i| i as usize);
        let numbers = item.get("embedding").and_then(Value::as_array).ok_or_else(|| anyhow::anyhow!("a vector is missing"))?;
        let vector: Vec<f32> = numbers.iter().filter_map(|n| n.as_f64().map(|f| f as f32)).collect();
        anyhow::ensure!(vector.len() == numbers.len(), "a vector holds something that is not a number");
        let vector = normalized(vector).ok_or_else(|| anyhow::anyhow!("a vector has no direction"))?;
        let slot = slots.get_mut(index).ok_or_else(|| anyhow::anyhow!("a vector has the index {index}"))?;
        anyhow::ensure!(slot.replace(vector).is_none(), "two vectors have the index {index}");
    }
    slots.into_iter().map(|s| s.ok_or_else(|| anyhow::anyhow!("a vector is missing"))).collect()
}

/// Makes the vectors up to `max` of `person`'s notes lack (the newest first), in the notes of `bot` and the person's
/// own, or in all of them without `bot`. Returns how many were made. Without a model chosen, none.
pub async fn index_missing(app: &App, person: &str, bot: Option<&str>, max: usize) -> anyhow::Result<usize> {
    let model = crate::memory_settings::read(app, person).await?.embeddings;
    if model.is_empty() {
        return Ok(0);
    }
    let rows = sqlx::query(
        "SELECT id, text, embedding_key FROM notes WHERE owner = ? AND (? IS NULL OR bot = ? OR bot IS NULL)
           AND (expires_at IS NULL OR expires_at > ?) ORDER BY updated_at DESC, id",
    )
    .bind(person)
    .bind(bot)
    .bind(bot)
    .bind(crate::now_ms())
    .fetch_all(&app.hub.read)
    .await?;
    let missing: Vec<(String, String, String)> = rows
        .iter()
        .filter_map(|r| {
            let text: String = r.get("text");
            let wanted = key(&model, &text);
            (r.get::<Option<String>, _>("embedding_key").as_deref() != Some(wanted.as_str())).then(|| (r.get("id"), text, wanted))
        })
        .take(max)
        .collect();
    if missing.is_empty() {
        return Ok(0);
    }
    let texts: Vec<String> = missing.iter().map(|(_, t, _)| t.clone()).collect();
    // The write connection is taken only after the call: it is the one every write of the server waits for.
    let vectors = embed(app, person, &model, &texts).await?;
    let mut w = app.hub.writer().await;
    let mut tx = sqlx::Connection::begin(&mut *w).await?;
    for ((id, text, wanted), vector) in missing.iter().zip(&vectors) {
        // Only while the text is still the one that was read: a note changed during the call gets its own vector later.
        sqlx::query("UPDATE notes SET embedding = ?, embedding_key = ? WHERE id = ? AND text = ?").bind(to_blob(vector)).bind(wanted).bind(id).bind(text).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(missing.len())
}

/// Makes the vectors missing for everyone who chose a model; the worker's pass.
pub async fn index_everyone(app: &App) {
    let people: Vec<String> = match sqlx::query_scalar("SELECT id FROM people WHERE memory_embeddings <> ''").fetch_all(&app.hub.read).await {
        Ok(p) => p,
        Err(e) => return tracing::warn!("cannot list who searches notes by meaning: {e:#}"),
    };
    for person in people {
        if let Err(e) = index_missing(app, &person, None, PER_PASS).await {
            tracing::warn!("cannot make the vectors of a person's notes: {e:#}");
        }
    }
}

/// The notes `person` sees with `bot` that match `query`, best first, at most `limit`; they are marked as used, in
/// `chat`.
/// With a model chosen, a note that shares a word with the question or has a near enough meaning is found; without
/// one, or when the model cannot be reached, only those that share a word.
pub async fn search(app: &App, person: &str, bot: &str, chat: &str, query: &str, limit: i64) -> anyhow::Result<Vec<Note>> {
    let found = match by_meaning(app, person, bot, query, limit).await {
        Ok(Some(found)) => found,
        Ok(None) => notes::search(&app.hub.read, person, bot, query, limit).await?,
        Err(e) => {
            tracing::warn!("search by meaning failed, using words alone: {e:#}");
            notes::search(&app.hub.read, person, bot, query, limit).await?
        }
    };
    let ids: Vec<&str> = found.iter().map(|n| n.id.as_str()).collect();
    if let Err(e) = notes::mark_used(&app.hub, &ids, Some(chat)).await {
        tracing::warn!("cannot mark notes as used: {e:#}");
    }
    Ok(found)
}

/// The hybrid result; `None` when the person has not chosen a model.
async fn by_meaning(app: &App, person: &str, bot: &str, query: &str, limit: i64) -> anyhow::Result<Option<Vec<Note>>> {
    let model = crate::memory_settings::read(app, person).await?.embeddings;
    if model.is_empty() {
        return Ok(None);
    }
    let keyword = notes::search(&app.hub.read, person, bot, query, KEYWORD_POOL).await?;
    // The question first, and briefly: when the provider does not answer, the search is the shared words at once,
    // and the notes' vectors are not waited for.
    let asked = embed_within(app, person, &model, &[query.to_owned()], QUESTION_TIMEOUT).await?;
    let question = asked.first().ok_or_else(|| anyhow::anyhow!("no vector for the question"))?;
    match tokio::time::timeout(QUESTION_TIMEOUT * 2, index_missing(app, person, Some(bot), BEFORE_SEARCH)).await {
        Ok(Ok(_)) => {}
        Ok(Err(e)) => tracing::warn!("cannot make the vectors before a search: {e:#}"),
        Err(_) => tracing::warn!("the vectors before a search took too long; the worker makes them"),
    }
    let rows = sqlx::query(&format!(
        "SELECT {COLUMNS}, embedding, embedding_key FROM notes WHERE owner = ? AND (bot = ? OR bot IS NULL)
           AND embedding IS NOT NULL AND (expires_at IS NULL OR expires_at > ?)"
    ))
    .bind(person)
    .bind(bot)
    .bind(crate::now_ms())
    .fetch_all(&app.hub.read)
    .await?;
    // Only vectors made from the note as it is now, by the model chosen now.
    let mut meaning: HashMap<String, (Note, f32)> = HashMap::new();
    for r in &rows {
        let note = note_from(r);
        if r.get::<Option<String>, _>("embedding_key").as_deref() != Some(key(&model, &note.text).as_str()) {
            continue;
        }
        let vector = from_blob(&r.get::<Vec<u8>, _>("embedding"));
        let alike = cosine(question, &vector);
        meaning.insert(note.id.clone(), (note, alike));
    }
    let mut scored: HashMap<String, (Note, f32)> = HashMap::new();
    for (id, (note, alike)) in &meaning {
        if *alike >= MIN_COSINE {
            scored.insert(id.clone(), (note.clone(), *alike));
        }
    }
    for note in keyword {
        let alike = meaning.get(&note.id).map_or(0.0, |(_, a)| *a);
        scored.insert(note.id.clone(), (note, alike + KEYWORD_BONUS));
    }
    let mut ranked: Vec<(Note, f32)> = scored.into_values().collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then(b.0.updated_at.cmp(&a.0.updated_at)).then(a.0.id.cmp(&b.0.id)));
    ranked.truncate(usize::try_from(limit).unwrap_or(0));
    Ok(Some(ranked.into_iter().map(|(n, _)| n).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vectors_survive_the_database_and_point_the_same_way() {
        let v = normalized(vec![3.0, 4.0]).unwrap();
        assert!((v.iter().map(|x| x * x).sum::<f32>() - 1.0).abs() < 1e-6);
        assert_eq!(from_blob(&to_blob(&v)), v);
        assert!((cosine(&v, &v) - 1.0).abs() < 1e-6);
        // A vector of another size, from another model, is not alike at all.
        assert_eq!(cosine(&v, &[1.0]), 0.0);
        assert!(normalized(vec![0.0, 0.0]).is_none());
    }

    #[test]
    fn the_key_changes_with_the_model_and_the_text() {
        assert_ne!(key("openai/a", "x"), key("openai/b", "x"));
        assert_ne!(key("openai/a", "x"), key("openai/a", "y"));
        assert_eq!(key("openai/a", "x"), key("openai/a", "x"));
    }

    #[test]
    fn an_answer_is_put_in_order_and_checked() {
        let ok = json!({"data": [{"index": 1, "embedding": [0.0, 2.0]}, {"index": 0, "embedding": [3.0, 0.0]}]});
        let got = read_vectors(&ok, 2).unwrap();
        assert_eq!(got, vec![vec![1.0, 0.0], vec![0.0, 1.0]]);
        assert!(read_vectors(&ok, 3).is_err(), "too few vectors");
        assert!(read_vectors(&json!({"data": [{"embedding": [0.0]}]}), 1).is_err(), "no direction");
        assert!(read_vectors(&json!({"data": [{"index": 0, "embedding": [1.0]}, {"index": 0, "embedding": [1.0]}]}), 2).is_err());
    }
}
