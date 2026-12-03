//! Async query embeds for FTS-only searches (issue #18614,
//! query-as-data design section 3.2).
//!
//! The synchronous path (section 3.1, [`crate::query_embed`])
//! persists the query vector a search's vector branch computed.
//! An FTS-only search computes no vector, so its trace record
//! carries no embed and the query stays unanswerable by the
//! vector branch in later hybrid searches. This sweep is the
//! asynchronous half: it scans the trace sink's records for
//! FTS-only executions with no stored embed, groups them by
//! (query text hash, model), and embeds each distinct query
//! once through the same store the synchronous path writes —
//! so both paths share one dedupe registry, one file shape,
//! and one retention gate.
//!
//! The section 3.3 retention gate applies unchanged: a group
//! whose executions never retained the query text cannot be
//! embedded (there is no text to embed, and inventing one is
//! not an option), so it is counted and left alone. A record
//! that already carries a `query_embed` key — stored or
//! withheld — is never a candidate: the synchronous path's
//! decision stands.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::Value as Json;

use crate::disclosure::DisclosureContext;
use crate::embed::QueryEmbedder;
use crate::error::{Error, Result};
use crate::query_embed::{QueryEmbedInput, QueryEmbedStore};
use crate::trace_ingest::{record_included, trace_file_day};

/// What one sweep did, in the counts an operator (or a test)
/// checks: how much of the sink was scanned, how many distinct
/// FTS-only queries were found, and what happened to each.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SweepReport {
    /// Trace records read from the sink's daily files.
    pub records_scanned: usize,
    /// Distinct (query text hash, model) groups among the
    /// FTS-only records with no stored embed.
    pub candidate_groups: usize,
    /// Groups whose vector the store accepted (newly written
    /// or already known — the store dedupes either way).
    pub embedded: usize,
    /// Groups the store's retention gate withheld.
    pub withheld: usize,
    /// Groups skipped because no execution retained the query
    /// text (section 3.3: nothing to embed).
    pub skipped_no_text: usize,
    /// Groups skipped because the representative record's
    /// disclosure context does not parse — the stored vector
    /// could not be classified, so nothing is written.
    pub skipped_unclassified: usize,
}

/// One candidate group: the earliest text-carrying execution
/// represents the group (its query id becomes the stored
/// record's `first_query_id`, its ts names the daily file).
struct Group {
    model: String,
    query_id: String,
    ts: String,
    query_text: Option<String>,
    context: Option<DisclosureContext>,
}

/// The trace files the sweep reads: the sink's per-day files,
/// in name order, hot tier only (cold-tier traces left the
/// source set when retention moved them — the same rule
/// [`crate::trace_ingest::ingest_traces`] applies).
fn trace_files(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let rd = match std::fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(files),
        Err(e) => {
            return Err(Error::backend(format!(
                "query-embed sweep: cannot list {}: {e}",
                dir.display()
            )));
        }
    };
    for ent in rd.flatten() {
        let name = ent.file_name().to_string_lossy().into_owned();
        if trace_file_day(&name).is_some() {
            files.push(ent.path());
        }
    }
    files.sort();
    Ok(files)
}

/// Run one sweep: scan `trace_dir` for FTS-only trace records
/// with no stored embed and persist each distinct query's
/// vector through `store`, embedding with `embedder` at
/// truncation `trunc` (the search path's query truncation, so
/// a swept vector is the vector the query would have gotten).
///
/// Fail-closed like the store it writes through: a sink read
/// failure is `Err`, never a partial silent pass. Individual
/// malformed lines are skipped (the sink is append-only and
/// shared with other writers; one bad line must not wedge the
/// sweep), mirroring the ingest discipline.
pub fn sweep_query_embeds(
    trace_dir: &Path,
    store: &QueryEmbedStore,
    embedder: &dyn QueryEmbedder,
    trunc: usize,
) -> Result<SweepReport> {
    let mut report = SweepReport::default();
    // BTreeMap: groups are visited in (hash, model) order, so
    // the sweep's writes are deterministic for a given sink.
    let mut groups: BTreeMap<(String, String), Group> = BTreeMap::new();
    for path in trace_files(trace_dir)? {
        let body = std::fs::read_to_string(&path).map_err(|e| {
            Error::backend(format!(
                "query-embed sweep: cannot read {}: {e}",
                path.display()
            ))
        })?;
        for line in body.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let Ok(rec) = serde_json::from_str::<Json>(line) else {
                continue;
            };
            if !record_included(&rec) {
                continue;
            }
            report.records_scanned += 1;
            if rec.get("parameters").and_then(|p| p.get("mode")).and_then(Json::as_str)
                != Some("fts")
            {
                continue;
            }
            // A record the synchronous path already decided —
            // stored or withheld — is not a candidate.
            if rec.get("query_embed").is_some() {
                continue;
            }
            let (Some(hash), Some(model)) = (
                rec.get("query_text_hash").and_then(Json::as_str),
                rec.get("query_embedding_model").and_then(Json::as_str),
            ) else {
                continue;
            };
            let query_id = rec
                .get("query_id")
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_string();
            let ts = rec
                .get("ts")
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_string();
            let entry = groups
                .entry((hash.to_string(), model.to_string()))
                .or_insert_with(|| Group {
                    model: model.to_string(),
                    query_id: query_id.clone(),
                    ts: ts.clone(),
                    query_text: None,
                    context: None,
                });
            // The representative is the earliest execution that
            // retained the query text; without one the group is
            // counted as skipped_no_text below.
            if let Some(text) = rec.get("query_text").and_then(Json::as_str) {
                let earlier = match &entry.query_text {
                    None => true,
                    Some(_) => (ts.as_str(), query_id.as_str()) < (entry.ts.as_str(), entry.query_id.as_str()),
                };
                if earlier {
                    entry.query_id = query_id;
                    entry.ts = ts;
                    entry.query_text = Some(text.to_string());
                    entry.context = rec
                        .get("disclosure_context")
                        .and_then(Json::as_str)
                        .and_then(DisclosureContext::from_name);
                }
            }
        }
    }
    report.candidate_groups = groups.len();
    for group in groups.values() {
        let Some(text) = &group.query_text else {
            report.skipped_no_text += 1;
            continue;
        };
        let Some(context) = group.context else {
            report.skipped_unclassified += 1;
            continue;
        };
        let vector = embedder.embed_query(text, trunc)?;
        let outcome = store.record(&QueryEmbedInput {
            query: text,
            model: &group.model,
            vector: &vector,
            first_query_id: &group.query_id,
            ts: &group.ts,
            context,
            // The representative retained the query text; that
            // retention is the section 3.3 evidence, and the
            // store re-applies the gate on it.
            retain_query_text: true,
        })?;
        if outcome.embed_id.is_some() {
            report.embedded += 1;
        } else {
            report.withheld += 1;
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::embed::FixedEmbedder;
    use serde_json::json;
    use std::path::PathBuf;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "atlas-query-embed-sweep-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_traces(dir: &Path, records: &[Json]) {
        let body = records
            .iter()
            .map(|r| r.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::write(dir.join("atlas-traces-2026-11-05.jsonl"), body + "\n").unwrap();
    }

    fn fts_record(query_id: &str, ts: &str, text: Option<&str>) -> Json {
        let mut rec = json!({
            "schema": "atlas-query-trace/v1",
            "query_id": query_id,
            "ts": ts,
            "query_text_hash": crate::trace::query_text_hash(text.unwrap_or("unretained")),
            "query_embedding_model": "model-query-v1",
            "disclosure_context": "fleet-internal",
            "parameters": {"mode": "fts"},
        });
        if let Some(text) = text {
            rec["query_text"] = json!(text);
        }
        rec
    }

    fn stored_records(dir: &Path) -> Vec<Json> {
        let mut out = Vec::new();
        let Ok(rd) = std::fs::read_dir(dir) else {
            return out;
        };
        for ent in rd.flatten() {
            let name = ent.file_name().to_string_lossy().into_owned();
            if name.starts_with("atlas-query-embeds-") {
                let body = std::fs::read_to_string(ent.path()).unwrap();
                out.extend(
                    body.lines()
                        .map(|l| serde_json::from_str::<Json>(l).unwrap()),
                );
            }
        }
        out
    }

    #[test]
    fn sweep_embeds_fts_only_queries_once_per_distinct_query() {
        let dir = temp_dir("embeds");
        write_traces(
            &dir,
            &[
                fts_record("q-2", "2026-11-05T10:00:02Z", Some("alpha query")),
                fts_record("q-1", "2026-11-05T10:00:01Z", Some("alpha query")),
                fts_record("q-3", "2026-11-05T10:00:03Z", Some("beta query")),
                // A semantic record already has its vector; a
                // decided record is not a candidate either.
                json!({
                    "schema": "atlas-query-trace/v1",
                    "query_id": "q-4",
                    "ts": "2026-11-05T10:00:04Z",
                    "query_text": "gamma query",
                    "query_text_hash": crate::trace::query_text_hash("gamma query"),
                    "query_embedding_model": "model-query-v1",
                    "disclosure_context": "fleet-internal",
                    "parameters": {"mode": "semantic"},
                }),
                json!({
                    "schema": "atlas-query-trace/v1",
                    "query_id": "q-5",
                    "ts": "2026-11-05T10:00:05Z",
                    "query_text": "delta query",
                    "query_text_hash": crate::trace::query_text_hash("delta query"),
                    "query_embedding_model": "model-query-v1",
                    "disclosure_context": "fleet-internal",
                    "parameters": {"mode": "fts"},
                    "query_embed": {"embed_id": null, "stored": false},
                }),
            ],
        );
        let store = QueryEmbedStore::new(dir.clone());
        let report = sweep_query_embeds(&dir, &store, &FixedEmbedder::new(4), 512).unwrap();
        assert_eq!(report.records_scanned, 5);
        assert_eq!(report.candidate_groups, 2, "report: {report:?}");
        assert_eq!(report.embedded, 2);
        let stored = stored_records(&dir);
        assert_eq!(stored.len(), 2, "stored: {stored:?}");
        let alpha = stored
            .iter()
            .find(|r| r["query_text_hash"] == json!(crate::trace::query_text_hash("alpha query")))
            .expect("alpha embed stored");
        // The earliest text-carrying execution represents the
        // group.
        assert_eq!(alpha["first_query_id"], json!("q-1"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn sweep_skips_groups_that_never_retained_the_query_text() {
        let dir = temp_dir("retention");
        write_traces(
            &dir,
            &[
                fts_record("q-1", "2026-11-05T10:00:01Z", None),
                fts_record("q-2", "2026-11-05T10:00:02Z", Some("kept query")),
            ],
        );
        let store = QueryEmbedStore::new(dir.clone());
        let report = sweep_query_embeds(&dir, &store, &FixedEmbedder::new(4), 512).unwrap();
        assert_eq!(report.candidate_groups, 2);
        assert_eq!(report.skipped_no_text, 1, "report: {report:?}");
        assert_eq!(report.embedded, 1);
        let stored = stored_records(&dir);
        assert_eq!(stored.len(), 1);
        assert_eq!(
            stored[0]["query_text_hash"],
            json!(crate::trace::query_text_hash("kept query"))
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn sweep_over_a_missing_directory_is_an_empty_pass() {
        let dir = temp_dir("missing").join("not-there");
        let store = QueryEmbedStore::new(dir.clone());
        let report = sweep_query_embeds(&dir, &store, &FixedEmbedder::new(4), 512).unwrap();
        assert_eq!(report, SweepReport::default());
    }
}
