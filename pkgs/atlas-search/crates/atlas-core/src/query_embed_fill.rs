//! G8: the asynchronous query-embed fill (issue #18614, design
//! `2026-12-02T22-57-34Z_design_atlas_query_as_data_9099` section
//! 3.2).
//!
//! FTS-only searches compute no query vector and write nothing
//! to the query-embed store: their trace record carries
//! `query_embed: null`. This pass is the section 3.2 async
//! path — it walks the trace sink's daily files, finds those
//! records, embeds each distinct query text with the same
//! model and `query:` prompt as the vector branch (through
//! [`crate::embed::QueryEmbedder`], whose implementations own
//! the prompt), and writes the same `atlas-query-embed/v1`
//! record the synchronous path writes, with `first_query_id`
//! set to the FTS-only search's own query id. The trace record
//! itself is never edited; the fill is a separate store record,
//! exactly as the design requires.
//!
//! The section 3.3 retention gate holds here by construction:
//! a trace record whose surface may not keep the query text
//! carries `query_text: null`, and this pass never embeds what
//! it cannot read — there is no hash-only path to a vector.
//! Records the vector branch already decided (a non-null
//! `query_embed`, stored or gate-refused) are not candidates.
//!
//! Ingest never waits for this pass: it runs sweep-side, after
//! the fact, and one record's failure is reported in the
//! [`FillReport`] rather than failing the pass, so a single
//! poison record cannot block every later fill.

use std::collections::BTreeSet;
use std::path::Path;

use serde_json::Value as Json;

use crate::disclosure::DisclosureContext;
use crate::embed::QueryEmbedder;
use crate::error::Result;
use crate::query_embed::{QueryEmbedInput, QueryEmbedStore};
use crate::trace::query_text_hash;

/// What one fill pass did, in sweep-report shape: counts per
/// disposition plus the per-record failures.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FillReport {
    /// Trace records read across the sink's daily files.
    pub scanned: usize,
    /// Distinct (query text, model) keys this pass wrote to
    /// the store.
    pub filled: usize,
    /// Candidate records whose key the store already carried
    /// (an earlier pass or the synchronous path) — no new line
    /// written.
    pub already_stored: usize,
    /// Later records in the same pass repeating a key the pass
    /// had already handled.
    pub duplicates: usize,
    /// Candidate records with no retained query text — the
    /// section 3.3 retention gate; no vector is computed or
    /// stored for them.
    pub skipped_no_text: usize,
    /// Candidate records missing a field the fill needs
    /// (model, query id, timestamp) or carrying an unknown
    /// disclosure context name.
    pub skipped_malformed: usize,
    /// Per-record failures (embed or store errors), as
    /// `query_id: error` strings. The pass continues past
    /// them.
    pub errors: Vec<String>,
}

/// Whether a trace record is an FTS-only candidate for the
/// fill: the vector branch never ran for it, so the trace
/// carries no query-embed outcome at all (`query_embed`
/// null or absent). A non-null outcome — stored, or the
/// retention gate's `stored: false` — is the synchronous
/// path's decision and is final.
fn is_candidate(record: &Json) -> bool {
    record.get("query_embed").is_none_or(Json::is_null)
}

/// Run one fill pass over the trace sink directory `trace_dir`
/// (the same directory the query-embed store lives in),
/// writing fills to `store` through `embedder`. `trunc` is
/// the Matryoshka truncation the vector branch applies for
/// the surface (0 = full dimensions).
pub fn fill_fts_only_embeds(
    trace_dir: &Path,
    store: &QueryEmbedStore,
    embedder: &dyn QueryEmbedder,
    trunc: usize,
) -> Result<FillReport> {
    let mut report = FillReport::default();
    let mut handled: BTreeSet<(String, String)> = BTreeSet::new();
    let Ok(entries) = std::fs::read_dir(trace_dir) else {
        // No trace directory yet: no searches, nothing to fill.
        return Ok(report);
    };
    let mut files: Vec<std::path::PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .map(|name| {
                    let name = name.to_string_lossy();
                    name.starts_with("atlas-traces-") && name.ends_with(".jsonl")
                })
                .unwrap_or(false)
        })
        .collect();
    files.sort();
    for path in files {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        for line in text.lines() {
            let Ok(record) = serde_json::from_str::<Json>(line) else {
                continue;
            };
            report.scanned += 1;
            if !is_candidate(&record) {
                continue;
            }
            let Some(text) = record.get("query_text").and_then(Json::as_str) else {
                // Section 3.3: the text may not be kept, so no
                // vector may be stored either.
                report.skipped_no_text += 1;
                continue;
            };
            let (Some(model), Some(query_id), Some(ts)) = (
                record.get("query_embedding_model").and_then(Json::as_str),
                record.get("query_id").and_then(Json::as_str),
                record.get("ts").and_then(Json::as_str),
            ) else {
                report.skipped_malformed += 1;
                continue;
            };
            let context = record
                .get("disclosure_context")
                .and_then(Json::as_str)
                .and_then(DisclosureContext::from_name);
            let Some(context) = context else {
                report.skipped_malformed += 1;
                continue;
            };
            let key = (query_text_hash(text), model.to_string());
            if !handled.insert(key.clone()) {
                report.duplicates += 1;
                continue;
            }
            if store.already_stored(&key.0, &key.1) {
                report.already_stored += 1;
                continue;
            }
            let outcome = embedder
                .embed_query(text, trunc)
                .and_then(|vector| {
                    store.record(&QueryEmbedInput {
                        query: text,
                        model,
                        vector: &vector,
                        first_query_id: query_id,
                        ts,
                        context,
                        // The text is present in the trace, so
                        // this record's surface retained it;
                        // the gate's refusals carry no text
                        // and were skipped above.
                        retain_query_text: true,
                    })
                });
            match outcome {
                Ok(outcome) if outcome.stored => report.filled += 1,
                Ok(_) => report.skipped_no_text += 1,
                Err(e) => report.errors.push(format!("{query_id}: {e}")),
            }
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::embed::FixedEmbedder;
    use crate::query_embed::QUERY_EMBED_SCHEMA;
    use serde_json::json;
    use std::path::PathBuf;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "atlas-query-embed-fill-test-{}-{tag}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_traces(dir: &Path, records: &[Json]) {
        let mut text = String::new();
        for record in records {
            text.push_str(&serde_json::to_string(record).unwrap());
            text.push('\n');
        }
        std::fs::write(dir.join("atlas-traces-2026-12-02.jsonl"), text).unwrap();
    }

    fn fts_record(query_id: &str, query: Option<&str>) -> Json {
        json!({
            "query_id": query_id,
            "ts": "2026-12-02T23:00:00Z",
            "query_text": query,
            "query_text_hash": query.map(query_text_hash),
            "query_embedding_model": "model-query-v1",
            "disclosure_context": "fleet-internal",
            "query_embed": null,
        })
    }

    fn store_records(dir: &Path) -> Vec<Json> {
        let path = dir.join("atlas-query-embeds-2026-12-02.jsonl");
        let Ok(text) = std::fs::read_to_string(path) else {
            return Vec::new();
        };
        text.lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }

    fn embedder() -> FixedEmbedder {
        FixedEmbedder {
            raw: vec![3.0, 4.0],
        }
    }

    #[test]
    fn fts_only_query_gets_an_embed_after_one_pass() {
        let dir = temp_dir("fills");
        write_traces(&dir, &[fts_record("q-1", Some("how do we back up"))]);
        let store = QueryEmbedStore::new(dir.clone());
        let report = fill_fts_only_embeds(&dir, &store, &embedder(), 0).unwrap();
        assert_eq!(report.filled, 1);
        assert_eq!(report.errors, Vec::<String>::new());
        let records = store_records(&dir);
        assert_eq!(records.len(), 1);
        assert_eq!(records[0]["schema"], json!(QUERY_EMBED_SCHEMA));
        assert_eq!(records[0]["first_query_id"], json!("q-1"));
        assert_eq!(records[0]["model"], json!("model-query-v1"));
        assert_eq!(records[0]["dims"], json!(2));
        // The fill is a separate store record: the trace file
        // is never edited.
        let traces = std::fs::read_to_string(dir.join("atlas-traces-2026-12-02.jsonl")).unwrap();
        assert!(traces.contains("\"query_embed\":null"));
    }

    #[test]
    fn retention_gate_holds_when_text_was_not_kept() {
        let dir = temp_dir("gate");
        write_traces(&dir, &[fts_record("q-2", None)]);
        let store = QueryEmbedStore::new(dir.clone());
        let report = fill_fts_only_embeds(&dir, &store, &embedder(), 0).unwrap();
        assert_eq!(report.filled, 0);
        assert_eq!(report.skipped_no_text, 1);
        assert!(store_records(&dir).is_empty());
    }

    #[test]
    fn second_pass_fills_nothing_and_repeats_count_as_duplicates() {
        let dir = temp_dir("twice");
        write_traces(
            &dir,
            &[
                fts_record("q-3", Some("same question")),
                fts_record("q-4", Some("same question")),
            ],
        );
        let store = QueryEmbedStore::new(dir.clone());
        let first = fill_fts_only_embeds(&dir, &store, &embedder(), 0).unwrap();
        assert_eq!(first.filled, 1);
        assert_eq!(first.duplicates, 1);
        let second = fill_fts_only_embeds(&dir, &store, &embedder(), 0).unwrap();
        assert_eq!(second.filled, 0);
        assert_eq!(second.already_stored, 1);
        assert_eq!(store_records(&dir).len(), 1);
    }

    #[test]
    fn synchronous_outcomes_are_not_candidates() {
        let dir = temp_dir("sync");
        let mut stored = fts_record("q-5", Some("vector query"));
        stored["query_embed"] = json!({
            "embed_id": "qe-x", "model": "model-query-v1", "dims": 2, "stored": true,
        });
        let mut refused = fts_record("q-6", Some("gated query"));
        refused["query_embed"] = json!({
            "embed_id": null, "model": "model-query-v1", "dims": 2, "stored": false,
        });
        write_traces(&dir, &[stored, refused]);
        let store = QueryEmbedStore::new(dir.clone());
        let report = fill_fts_only_embeds(&dir, &store, &embedder(), 0).unwrap();
        assert_eq!(report.scanned, 2);
        assert_eq!(report.filled, 0);
        assert!(store_records(&dir).is_empty());
    }
}
