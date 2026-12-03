//! Query-embed store — `atlas-query-embed/v1` (issue #18608,
//! G2 of the #9099 design, doc
//! `2026-12-02T22-57-34Z_design_atlas_query_as_data_9099/note.md`
//! section 3).
//!
//! The vector branch of a search already computes the query
//! vector with the `query:` prompt. This store persists that
//! vector once per distinct query, keyed by
//! `(query_text_hash, query_embedding_model)`, as one JSONL
//! record per day in the trace sink's directory
//! (`atlas-query-embeds-YYYY-MM-DD.jsonl`), behind the same
//! fail-closed sink discipline as the trace (#6027 invariant
//! 2): a store write failure is a search failure, never a
//! silently unrecorded success.
//!
//! Repeat queries reuse the `embed_id`: the id is a
//! deterministic digest of the key, and a process-wide registry
//! seeded by one scan of the store directory suppresses
//! duplicate lines for keys already on disk.
//!
//! Retention gate (design section 3.3): a vector can be partly
//! inverted, so it is not a safe stand-in for withheld text.
//! When the surface's retention class does not allow the query
//! text (`retain_query_text = false`), **no vector is stored
//! either**; the trace record keeps `query_embed.stored =
//! false` and the series key still works through
//! `query_text_hash`. FTS-only searches compute no vector and
//! write nothing here — the asynchronous path (design section
//! 3.2, G8) fills those in later as a separate record.

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use base64::Engine;
use serde_json::{Value as Json, json};

use crate::disclosure::DisclosureContext;
use crate::error::{Error, Result};
use crate::filters::Sensitivity;
use crate::trace::{JsonlTraceSink, canonical_json, query_text_hash, sha256_hex};

pub const QUERY_EMBED_SCHEMA: &str = "atlas-query-embed/v1";

/// Classification of a query embed (design section 3.3): the
/// classification of the query text under section D. The floor
/// is `personal`, because a query is something a person typed;
/// a query run under `local-owner` is classified at its
/// ceiling. Operationally: the disclosure context's ceiling,
/// raised to the `personal` floor.
pub fn query_embed_classification(context: DisclosureContext) -> Sensitivity {
    context.ceiling().max(Sensitivity::Personal)
}

/// The `embed_id` for one `(query_text_hash, model)` key: a
/// deterministic digest of the key, so the same key names the
/// same embed in every process and repeat queries reuse the id
/// by construction.
pub fn embed_id_for(query_text_hash: &str, model: &str) -> String {
    let digest = sha256_hex(canonical_json(&json!([query_text_hash, model])).as_bytes());
    format!("qe-{}", &digest[..32])
}

/// One synchronous-path write request (design section 3.1): the
/// query vector the vector branch computed for one executed
/// search.
#[derive(Debug, Clone)]
pub struct QueryEmbedInput<'a> {
    /// The raw query text (hashed for the key; never stored).
    pub query: &'a str,
    /// The model the query was embedded with
    /// (`query_embedding_model` on the trace head).
    pub model: &'a str,
    /// The computed query vector.
    pub vector: &'a [f32],
    /// The `query_id` of the first execution that produced this
    /// embed, as far as this write knows.
    pub first_query_id: &'a str,
    /// RFC3339 start time of the search; its date part names
    /// the daily file, as for the trace sink.
    pub ts: &'a str,
    /// The disclosure context the search ran under (section
    /// 3.3 classification).
    pub context: DisclosureContext,
    /// Whether the surface's retention class permits storing
    /// the raw query text (the section 3.3 gate).
    pub retain_query_text: bool,
}

/// What one [`QueryEmbedStore::record`] call decided, in the
/// shape the trace record's `query_embed` key carries (design
/// section 2).
#[derive(Debug, Clone, PartialEq)]
pub struct QueryEmbedOutcome {
    /// The reused or newly minted embed id; `None` when the
    /// retention gate withheld the vector.
    pub embed_id: Option<String>,
    pub model: String,
    pub dims: usize,
    pub stored: bool,
}

impl QueryEmbedOutcome {
    /// The trace record's `query_embed` value (design section
    /// 2): `{embed_id, model, dims, stored}`.
    pub fn trace_ref(&self) -> Json {
        json!({
            "embed_id": self.embed_id,
            "model": self.model,
            "dims": self.dims,
            "stored": self.stored,
        })
    }
}

/// Keys already present in one store directory, scanned once
/// per process and then kept current by this process's writes.
/// Cross-process writers can still race a duplicate line for
/// one key; the duplicate carries the same deterministic
/// `embed_id` and vector, so readers keyed by `embed_id` are
/// unaffected.
static KNOWN_KEYS: OnceLock<Mutex<HashMap<PathBuf, HashSet<(String, String)>>>> = OnceLock::new();

fn known_keys() -> &'static Mutex<HashMap<PathBuf, HashSet<(String, String)>>> {
    KNOWN_KEYS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Scan a store directory's daily files for the keys they
/// already carry. A missing directory is an empty store; an
/// unreadable or malformed line is skipped — the worst case
/// is a duplicate line for a deterministic id, never a lost
/// write (the write path itself fails closed).
fn scan_known_keys(dir: &std::path::Path) -> HashSet<(String, String)> {
    let mut known = HashSet::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return known;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !(name.starts_with("atlas-query-embeds-") && name.ends_with(".jsonl")) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(entry.path()) else {
            continue;
        };
        for line in text.lines() {
            let Ok(rec) = serde_json::from_str::<Json>(line) else {
                continue;
            };
            if let (Some(hash), Some(model)) = (
                rec.get("query_text_hash").and_then(Json::as_str),
                rec.get("model").and_then(Json::as_str),
            ) {
                known.insert((hash.to_string(), model.to_string()));
            }
        }
    }
    known
}

/// The query-embed store: daily JSONL files in the trace
/// sink's directory. Cheap to construct — the directory scan
/// happens once per process, on the first gated write.
#[derive(Debug, Clone)]
pub struct QueryEmbedStore {
    dir: PathBuf,
}

impl QueryEmbedStore {
    pub fn new(dir: PathBuf) -> QueryEmbedStore {
        QueryEmbedStore { dir }
    }

    /// The trace sink's directory — the store lives beside the
    /// traces it completes (design section 3.1).
    pub fn default_dir() -> PathBuf {
        JsonlTraceSink::default_dir()
    }

    pub fn dir(&self) -> &std::path::Path {
        &self.dir
    }

    /// Whether the store already carries an embed for one
    /// `(query_text_hash, model)` key — the same registry
    /// [`QueryEmbedStore::record`] dedupes through, seeded by
    /// the same one-time directory scan. The asynchronous
    /// fill-in ([`crate::query_embed_sweep`]) asks this before
    /// paying for an embed call.
    pub fn has_embed(&self, query_text_hash: &str, model: &str) -> bool {
        let mut registry = known_keys()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let known = registry
            .entry(self.dir.clone())
            .or_insert_with(|| scan_known_keys(&self.dir));
        known.contains(&(query_text_hash.to_string(), model.to_string()))
    }

    /// Persist the query vector for one executed search, or
    /// record the retention gate's refusal. Fail-closed: any
    /// sink failure is `Err`, which the caller treats as a
    /// failed search (design section 3.1, #6027 invariant 2).
    pub fn record(&self, input: &QueryEmbedInput<'_>) -> Result<QueryEmbedOutcome> {
        let dims = input.vector.len();
        // Section 3.3 retention gate: no vector is stored when
        // the surface may not keep the query text.
        if !input.retain_query_text {
            return Ok(QueryEmbedOutcome {
                embed_id: None,
                model: input.model.to_string(),
                dims,
                stored: false,
            });
        }
        let hash = query_text_hash(input.query);
        let key = (hash.clone(), input.model.to_string());
        let embed_id = embed_id_for(&hash, input.model);
        {
            let mut registry = known_keys()
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let known = registry
                .entry(self.dir.clone())
                .or_insert_with(|| scan_known_keys(&self.dir));
            if known.contains(&key) {
                return Ok(QueryEmbedOutcome {
                    embed_id: Some(embed_id),
                    model: input.model.to_string(),
                    dims,
                    stored: true,
                });
            }
            // Reserve the key before writing, so a failed write
            // does not leave the registry claiming a line that
            // is not on disk if the caller retries in-process:
            // the reservation is rolled back on error below.
            known.insert(key.clone());
        }
        let record = json!({
            "schema": QUERY_EMBED_SCHEMA,
            "embed_id": embed_id,
            "query_text_hash": hash,
            "model": input.model,
            "dims": dims,
            "vector": base64::engine::general_purpose::STANDARD.encode(
                input
                    .vector
                    .iter()
                    .flat_map(|f| f.to_le_bytes())
                    .collect::<Vec<u8>>(),
            ),
            "first_query_id": input.first_query_id,
            "classification": query_embed_classification(input.context).name(),
            "ts": input.ts,
        });
        if let Err(e) = self.append(&record, input.ts) {
            let mut registry = known_keys()
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(known) = registry.get_mut(&self.dir) {
                known.remove(&key);
            }
            return Err(e);
        }
        Ok(QueryEmbedOutcome {
            embed_id: Some(embed_id),
            model: input.model.to_string(),
            dims,
            stored: true,
        })
    }

    /// Append one record to its daily file, mirroring the
    /// trace sink's discipline (create the directory, file per
    /// day from the record's own ts).
    fn append(&self, record: &Json, ts: &str) -> Result<()> {
        std::fs::create_dir_all(&self.dir).map_err(|e| {
            Error::backend(format!(
                "query-embed sink: cannot create {}: {e}",
                self.dir.display()
            ))
        })?;
        let day = ts.get(..10).unwrap_or("unknown");
        let path = self
            .dir
            .join(format!("atlas-query-embeds-{day}.jsonl"));
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(|e| {
                Error::backend(format!(
                    "query-embed sink: cannot open {}: {e}",
                    path.display()
                ))
            })?;
        let line = serde_json::to_string(record).map_err(|e| {
            Error::backend(format!("query-embed sink: cannot serialise record: {e}"))
        })?;
        f.write_all(line.as_bytes())
            .and_then(|()| f.write_all(b"\n"))
            .map_err(|e| {
                Error::backend(format!(
                    "query-embed sink: cannot write {}: {e}",
                    path.display()
                ))
            })?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input<'a>(
        query: &'a str,
        vector: &'a [f32],
        context: DisclosureContext,
        retain: bool,
    ) -> QueryEmbedInput<'a> {
        QueryEmbedInput {
            query,
            model: "model-query-v1",
            vector,
            first_query_id: "0192-query-id",
            ts: "2026-12-02T23:00:00Z",
            context,
            retain_query_text: retain,
        }
    }

    fn temp_store(tag: &str) -> (PathBuf, QueryEmbedStore) {
        let dir = std::env::temp_dir().join(format!(
            "atlas-query-embed-test-{}-{tag}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        (dir.clone(), QueryEmbedStore::new(dir))
    }

    fn read_records(dir: &std::path::Path) -> Vec<Json> {
        let path = dir.join("atlas-query-embeds-2026-12-02.jsonl");
        let text = std::fs::read_to_string(path).unwrap();
        text.lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    #[test]
    fn classification_floors_at_personal_and_local_owner_takes_its_ceiling() {
        // Oracle: design section 3.3 — floor `personal`;
        // `local-owner` classified at its ceiling
        // (`secret-bearing`).
        assert_eq!(
            query_embed_classification(DisclosureContext::PublicSurface),
            Sensitivity::Personal
        );
        assert_eq!(
            query_embed_classification(DisclosureContext::HostedPerUser),
            Sensitivity::Personal
        );
        assert_eq!(
            query_embed_classification(DisclosureContext::FleetInternal),
            Sensitivity::LocalOnly
        );
        assert_eq!(
            query_embed_classification(DisclosureContext::LocalOwner),
            Sensitivity::SecretBearing
        );
    }

    #[test]
    fn repeat_query_reuses_its_embed_id_and_writes_once() {
        // Oracle: acceptance criterion 1 of #18608 — a repeat
        // query reuses its embed_id.
        let (dir, store) = temp_store("repeat");
        let vector = vec![0.5f32, -0.25, 1.0];
        let first = store
            .record(&input(
                "how  do retries work",
                &vector,
                DisclosureContext::FleetInternal,
                true,
            ))
            .unwrap();
        let second = store
            .record(&input(
                "how do retries work",
                &vector,
                DisclosureContext::FleetInternal,
                true,
            ))
            .unwrap();
        assert!(first.stored && second.stored);
        assert_eq!(first.embed_id, second.embed_id);
        assert_eq!(
            first.embed_id.as_deref(),
            Some(embed_id_for(
                &query_text_hash("how do retries work"),
                "model-query-v1"
            )
            .as_str())
        );
        let records = read_records(&dir);
        assert_eq!(records.len(), 1, "one line per distinct key: {records:?}");
        let rec = &records[0];
        assert_eq!(rec["schema"], json!(QUERY_EMBED_SCHEMA));
        assert_eq!(rec["embed_id"], json!(first.embed_id));
        assert_eq!(rec["model"], json!("model-query-v1"));
        assert_eq!(rec["dims"], json!(3));
        assert_eq!(rec["first_query_id"], json!("0192-query-id"));
        assert_eq!(rec["classification"], json!("local-only"));
        // The vector round-trips as base64 f32 LE.
        let raw = base64::engine::general_purpose::STANDARD
            .decode(rec["vector"].as_str().unwrap())
            .unwrap();
        let decoded: Vec<f32> = raw
            .chunks_exact(4)
            .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect();
        assert_eq!(decoded, vector);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn retention_gate_writes_no_vector() {
        // Oracle: acceptance criterion 2 of #18608 — no vector
        // is written when text retention is off (design
        // section 3.3).
        let (dir, store) = temp_store("gate");
        let vector = vec![1.0f32, 2.0];
        let out = store
            .record(&input(
                "a query the surface may not keep",
                &vector,
                DisclosureContext::HostedPerUser,
                false,
            ))
            .unwrap();
        assert!(!out.stored);
        assert_eq!(out.embed_id, None);
        assert_eq!(out.trace_ref()["stored"], json!(false));
        assert!(
            !dir.join("atlas-query-embeds-2026-12-02.jsonl").exists(),
            "the gate must not create the daily file"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sink_failure_is_an_error() {
        // Oracle: acceptance criterion 3 of #18608 — a sink
        // failure fails the search, as for the trace. The
        // store's directory is a regular file, so creating the
        // daily file under it must fail.
        let file = std::env::temp_dir().join(format!(
            "atlas-query-embed-test-{}-notdir",
            std::process::id()
        ));
        std::fs::write(&file, b"not a directory").unwrap();
        let store = QueryEmbedStore::new(file.clone());
        let vector = vec![1.0f32];
        let err = store
            .record(&input(
                "doomed query",
                &vector,
                DisclosureContext::FleetInternal,
                true,
            ))
            .unwrap_err();
        assert!(
            format!("{err}").contains("query-embed sink"),
            "error names the sink: {err}"
        );
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn distinct_models_are_distinct_embeds() {
        // Oracle: design section 3.1 — the key is
        // (query_text_hash, query_embedding_model).
        let (dir, store) = temp_store("models");
        let vector = vec![0.0f32; 2];
        let mut a = input("same text", &vector, DisclosureContext::LocalOwner, true);
        a.model = "model-a";
        let mut b = input("same text", &vector, DisclosureContext::LocalOwner, true);
        b.model = "model-b";
        let oa = store.record(&a).unwrap();
        let ob = store.record(&b).unwrap();
        assert_ne!(oa.embed_id, ob.embed_id);
        assert_eq!(read_records(&dir).len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
