//! Asynchronous query-embed fill-in — G8 (issue #18614,
//! design `2026-12-02T22-57-34Z_design_atlas_query_as_data_9099/note.md`
//! section 3.2).
//!
//! FTS-only searches compute no query vector, so their trace
//! records carry `query_embed: null` and the G2 store
//! ([`crate::query_embed`]) has no record for them. This pass
//! is the asynchronous path the design names: it scans the
//! trace sink's daily files, finds the FTS-only queries, embeds
//! each distinct one with the same model and `query:` prompt
//! the vector branch would have used (via
//! [`crate::embed::ModelQueryEmbedder`], which applies the
//! prompt per model), and writes the same
//! `atlas-query-embed/v1` record with `first_query_id` set to
//! the first FTS-only execution of that query. The fill is a
//! separate store record, never an edit to the trace (design
//! section 2), and ingestion never waits for it: this pass runs
//! after the fact, from the sweep side.
//!
//! Retention gate (design section 3.3): the trace only carries
//! `query_text` when the surface's retention class allowed
//! keeping it, so a candidate whose record has no text cannot
//! be embedded — there is nothing lawful to embed — and is
//! counted as withheld, never reconstructed from the hash. A
//! record whose `query_embed.stored` is `false` is NOT a
//! candidate either: the vector branch ran for that search and
//! the gate refused the vector; the async path does not
//! second-guess that refusal.
//!
//! Per-model embed failures are reported in the pass report,
//! not fatal: one unavailable model does not stall the fill
//! for the others, and the unfilled key stays absent from the
//! store, so the next pass retries it. A store write failure
//! IS fatal to the pass (the store is fail-closed, design
//! section 3.1); keys already written stay written and dedupe
//! makes the retry cheap.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use serde_json::Value as Json;

use crate::disclosure::DisclosureContext;
use crate::embed::ModelQueryEmbedder;
use crate::error::Result;
use crate::query_embed::{QueryEmbedInput, QueryEmbedStore};
use crate::trace::query_text_hash;

/// What one fill-in pass found and did.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct QueryEmbedSweepReport {
    /// Trace records read across all daily files.
    pub trace_records_scanned: usize,
    /// Distinct `(query_text_hash, model)` keys an FTS-only
    /// search left unfilled and this pass could act on (text
    /// retained, context parseable, hash consistent).
    pub candidates: usize,
    /// Candidates this pass embedded and wrote to the store.
    pub embedded: usize,
    /// Candidates the store already carried (an earlier pass
    /// or the synchronous path got there first).
    pub already_stored: usize,
    /// Distinct FTS-only keys whose text the retention class
    /// did not keep (`query_text` absent): no vector may be
    /// stored for them (design section 3.3).
    pub withheld_by_retention: usize,
    /// Records the retention gate refused on the synchronous
    /// path (`query_embed.stored = false`): counted for
    /// visibility, never filled.
    pub gated_records_skipped: usize,
    /// Candidates whose embed call failed (e.g. the model is
    /// not available to this process). The key stays unfilled;
    /// a later pass retries it.
    pub embed_failures: usize,
    /// The first embed failure's message, when any.
    pub first_embed_failure: Option<String>,
}

/// One distinct FTS-only query awaiting its embed: the first
/// execution's facts, which the store record carries.
struct Candidate {
    query_text: String,
    first_query_id: String,
    ts: String,
    context: DisclosureContext,
    trunc: usize,
}

/// Run one fill-in pass over a trace directory: scan its
/// `atlas-traces-*.jsonl` files in name order (day order),
/// embed every distinct FTS-only query the store does not
/// already carry, and write each embed through `store`.
///
/// `trace_dir` and the store's directory are the same
/// directory in production (the store lives beside the traces,
/// design section 3.1); they are separate parameters so tests
/// and replays can read one sink and write another.
pub fn fill_fts_only_query_embeds(
    trace_dir: &Path,
    store: &QueryEmbedStore,
    embedder: &dyn ModelQueryEmbedder,
) -> Result<QueryEmbedSweepReport> {
    let mut report = QueryEmbedSweepReport::default();
    // Distinct candidates keyed by (query_text_hash, model);
    // BTreeMap so the embed order is deterministic.
    let mut candidates: BTreeMap<(String, String), Candidate> = BTreeMap::new();
    let mut withheld: HashSet<(String, String)> = HashSet::new();

    let mut files: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(trace_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with("atlas-traces-") && name.ends_with(".jsonl") {
                files.push(entry.path());
            }
        }
    }
    files.sort();
    for path in files {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        for line in text.lines() {
            let Ok(rec) = serde_json::from_str::<Json>(line) else {
                continue;
            };
            report.trace_records_scanned += 1;
            match rec.get("query_embed") {
                // The vector branch ran and the retention gate
                // refused the vector: never filled (see the
                // module doc).
                Some(obj) if obj.is_object() => {
                    if obj.get("stored").and_then(Json::as_bool) == Some(false) {
                        report.gated_records_skipped += 1;
                    }
                    continue;
                }
                // The vector branch ran and stored (or a
                // record shape this pass does not judge):
                // nothing to fill.
                Some(obj) if !obj.is_null() => continue,
                _ => {}
            }
            // FTS-only record (`query_embed` null or absent).
            let (Some(hash), Some(model), Some(query_id), Some(ts)) = (
                rec.get("query_text_hash").and_then(Json::as_str),
                rec.get("query_embedding_model").and_then(Json::as_str),
                rec.get("query_id").and_then(Json::as_str),
                rec.get("ts").and_then(Json::as_str),
            ) else {
                continue;
            };
            let key = (hash.to_string(), model.to_string());
            let Some(query_text) = rec.get("query_text").and_then(Json::as_str) else {
                // The retention class did not keep the text:
                // no vector may be stored for this query.
                withheld.insert(key);
                continue;
            };
            // The text on the record must be the text the hash
            // names; a mismatch is a corrupt record, and
            // embedding it would mint a vector under the wrong
            // key.
            if query_text_hash(query_text) != hash {
                continue;
            }
            let Some(context) = rec
                .get("disclosure_context")
                .and_then(Json::as_str)
                .and_then(DisclosureContext::from_name)
            else {
                // An unclassifiable query gets no embed: the
                // record's classification derives from the
                // context (design section 3.3), and guessing one
                // could under-classify it.
                continue;
            };
            let trunc = rec
                .get("parameters")
                .and_then(|p| p.get("trunc"))
                .and_then(Json::as_u64)
                .unwrap_or(0) as usize;
            candidates.entry(key).or_insert_with(|| Candidate {
                query_text: query_text.to_string(),
                first_query_id: query_id.to_string(),
                ts: ts.to_string(),
                context,
                trunc,
            });
        }
    }
    report.withheld_by_retention = withheld.len();
    report.candidates = candidates.len();

    for ((hash, model), candidate) in &candidates {
        if store.has_embed(hash, model) {
            report.already_stored += 1;
            continue;
        }
        let vector = match embedder.embed_query_for_model(model, &candidate.query_text, candidate.trunc)
        {
            Ok(v) => v,
            Err(e) => {
                report.embed_failures += 1;
                if report.first_embed_failure.is_none() {
                    report.first_embed_failure = Some(format!("{e}"));
                }
                continue;
            }
        };
        let outcome = store.record(&QueryEmbedInput {
            query: &candidate.query_text,
            model,
            vector: &vector,
            first_query_id: &candidate.first_query_id,
            ts: &candidate.ts,
            context: candidate.context,
            // The text is on the trace record, which the trace
            // only writes when the surface's retention class
            // kept it — presence IS the retention evidence.
            retain_query_text: true,
        })?;
        if outcome.stored {
            report.embedded += 1;
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::embed::finish_query_vector;
    use crate::error::Error;
    use crate::query_embed::embed_id_for;
    use serde_json::json;
    use std::path::PathBuf;
    use std::sync::Mutex;

    /// A per-model stub embedder: records every call, returns
    /// a fixed vector, and fails for models on its deny list.
    struct StubModelEmbedder {
        calls: Mutex<Vec<(String, String)>>,
        deny: HashSet<String>,
    }

    impl StubModelEmbedder {
        fn new(deny: &[&str]) -> StubModelEmbedder {
            StubModelEmbedder {
                calls: Mutex::new(Vec::new()),
                deny: deny.iter().map(|s| s.to_string()).collect(),
            }
        }
    }

    impl ModelQueryEmbedder for StubModelEmbedder {
        fn embed_query_for_model(
            &self,
            model: &str,
            text: &str,
            trunc: usize,
        ) -> Result<Vec<f32>> {
            self.calls
                .lock()
                .unwrap()
                .push((model.to_string(), text.to_string()));
            if self.deny.contains(model) {
                return Err(Error::Embed(format!("model {model} unavailable")));
            }
            finish_query_vector(vec![0.5, -0.25, 1.0], trunc)
        }
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "atlas-query-embed-sweep-test-{}-{tag}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// One trace record in the shape `build_trace_record`
    /// writes it.
    fn trace_record(
        query_id: &str,
        query: Option<&str>,
        model: &str,
        query_embed: Json,
    ) -> Json {
        json!({
            "schema": "atlas-trace/v1",
            "query_id": query_id,
            "ts": "2026-12-02T23:00:00Z",
            "query_text_hash": query.map_or_else(|| query_text_hash(""), |q| query_text_hash(q)),
            "query_text": query,
            "query_embedding_model": model,
            "query_embed": query_embed,
            "disclosure_context": "fleet-internal",
            "parameters": {"trunc": null},
        })
    }

    fn write_traces(dir: &Path, records: &[Json]) {
        let text = records
            .iter()
            .map(|r| serde_json::to_string(r).unwrap())
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::write(dir.join("atlas-traces-2026-12-02.jsonl"), format!("{text}\n")).unwrap();
    }

    fn read_store_records(dir: &Path) -> Vec<Json> {
        let path = dir.join("atlas-query-embeds-2026-12-02.jsonl");
        let Ok(text) = std::fs::read_to_string(path) else {
            return Vec::new();
        };
        text.lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    #[test]
    fn fts_only_query_gets_its_embed_after_one_sweep() {
        // Oracle: acceptance criterion 1 of #18614 — an
        // FTS-only query gets a query embed after one sweep,
        // with first_query_id set (design section 3.2).
        let dir = temp_dir("fills");
        write_traces(
            &dir,
            &[
                trace_record("q-first", Some("how do retries work"), "model-query-v1", Json::Null),
                // A repeat of the same query: same key, and the
                // FIRST execution stays the record's
                // first_query_id.
                trace_record("q-repeat", Some("how do retries work"), "model-query-v1", Json::Null),
                // A vector-branch search that already stored:
                // not this pass's business.
                trace_record(
                    "q-vector",
                    Some("vector query"),
                    "model-query-v1",
                    json!({"embed_id": "qe-x", "model": "model-query-v1", "dims": 3, "stored": true}),
                ),
            ],
        );
        let store = QueryEmbedStore::new(dir.clone());
        let embedder = StubModelEmbedder::new(&[]);
        let report = fill_fts_only_query_embeds(&dir, &store, &embedder).unwrap();
        assert_eq!(report.trace_records_scanned, 3);
        assert_eq!(report.candidates, 1);
        assert_eq!(report.embedded, 1);
        assert_eq!(report.embed_failures, 0);
        let records = read_store_records(&dir);
        assert_eq!(records.len(), 1);
        let rec = &records[0];
        assert_eq!(rec["first_query_id"], json!("q-first"));
        assert_eq!(
            rec["embed_id"],
            json!(embed_id_for(
                &query_text_hash("how do retries work"),
                "model-query-v1"
            ))
        );
        assert_eq!(rec["classification"], json!("local-only"));
        // One embed call, for the one distinct query.
        let calls = embedder.calls.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].1, "how do retries work");

        // A second sweep finds the key already stored and
        // embeds nothing again.
        let report2 = fill_fts_only_query_embeds(&dir, &store, &embedder).unwrap();
        assert_eq!(report2.embedded, 0);
        assert_eq!(report2.already_stored, 1);
        assert_eq!(read_store_records(&dir).len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn retention_gate_holds_for_text_the_surface_did_not_keep() {
        // Oracle: acceptance criterion 2 of #18614 — no vector
        // when the text may not be kept. The trace carries no
        // text for such a query, so the sweep has nothing
        // lawful to embed and must not invent one.
        let dir = temp_dir("gate");
        // query_text null, hash of the (unseen) query text.
        let mut rec = trace_record("q-secret", None, "model-query-v1", Json::Null);
        rec["query_text_hash"] = json!(query_text_hash("a query the surface may not keep"));
        write_traces(&dir, &[rec]);
        let store = QueryEmbedStore::new(dir.clone());
        let embedder = StubModelEmbedder::new(&[]);
        let report = fill_fts_only_query_embeds(&dir, &store, &embedder).unwrap();
        assert_eq!(report.withheld_by_retention, 1);
        assert_eq!(report.candidates, 0);
        assert_eq!(report.embedded, 0);
        assert!(embedder.calls.lock().unwrap().is_empty());
        assert!(read_store_records(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_gated_vector_record_is_never_filled() {
        // Oracle: design section 3.3 — when the vector branch
        // ran and the gate refused (`stored: false`), the
        // refusal stands; the async path is only for searches
        // that never computed a vector.
        let dir = temp_dir("gated");
        write_traces(
            &dir,
            &[trace_record(
                "q-gated",
                Some("retained text, refused vector"),
                "model-query-v1",
                json!({"embed_id": null, "model": "model-query-v1", "dims": 3, "stored": false}),
            )],
        );
        let store = QueryEmbedStore::new(dir.clone());
        let embedder = StubModelEmbedder::new(&[]);
        let report = fill_fts_only_query_embeds(&dir, &store, &embedder).unwrap();
        assert_eq!(report.gated_records_skipped, 1);
        assert_eq!(report.candidates, 0);
        assert_eq!(report.embedded, 0);
        assert!(read_store_records(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn distinct_models_embed_in_their_own_space() {
        // Oracle: design section 3.2 — the same model the
        // search would have used; the trace head names it per
        // record, so one query under two models is two embeds.
        let dir = temp_dir("models");
        write_traces(
            &dir,
            &[
                trace_record("q-a", Some("same text"), "model-a", Json::Null),
                trace_record("q-b", Some("same text"), "model-b", Json::Null),
            ],
        );
        let store = QueryEmbedStore::new(dir.clone());
        let embedder = StubModelEmbedder::new(&[]);
        let report = fill_fts_only_query_embeds(&dir, &store, &embedder).unwrap();
        assert_eq!(report.embedded, 2);
        let records = read_store_records(&dir);
        assert_eq!(records.len(), 2);
        let models: HashSet<&str> = records
            .iter()
            .map(|r| r["model"].as_str().unwrap())
            .collect();
        assert_eq!(models, HashSet::from(["model-a", "model-b"]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn one_models_failure_does_not_stall_the_others() {
        // Oracle: the pass is asynchronous and per-model — a
        // model this process cannot embed leaves its key
        // unfilled for the next pass and is reported, while
        // the other model's fill still lands.
        let dir = temp_dir("partial");
        write_traces(
            &dir,
            &[
                trace_record("q-ok", Some("fine query"), "model-a", Json::Null),
                trace_record("q-bad", Some("doomed query"), "model-b", Json::Null),
            ],
        );
        let store = QueryEmbedStore::new(dir.clone());
        let embedder = StubModelEmbedder::new(&["model-b"]);
        let report = fill_fts_only_query_embeds(&dir, &store, &embedder).unwrap();
        assert_eq!(report.embedded, 1);
        assert_eq!(report.embed_failures, 1);
        assert!(
            report
                .first_embed_failure
                .as_deref()
                .is_some_and(|m| m.contains("model-b")),
            "failure names the model: {:?}",
            report.first_embed_failure
        );
        let records = read_store_records(&dir);
        assert_eq!(records.len(), 1);
        assert_eq!(records[0]["model"], json!("model-a"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
