//! Cross-time comparison over the query archive (design
//! `doc/2026-12-02T22-57-34Z_design_atlas_query_as_data_9099`
//! section 4.3; slice G6, #18612).
//!
//! A *series* is every execution of the same query under the same
//! parameters, keyed by `(query_text_hash, parameters_hash)`
//! (design section 2). The report walks one series in time order
//! and, for each consecutive pair whose `served_set_hash` differs,
//! emits the change: the rank diff over the served lists (entered,
//! left, moved) and which `versions` fields changed between the
//! two answers (corpus watermark, embedder, search build, worker,
//! schema registry digest) — so a reader can say *why* an answer
//! changed, not only *that* it changed.
//!
//! The report is derived from the archive only: it reads archived
//! answers (design section 4.1 — the trace-record head plus the
//! served list) and counts nothing itself (#6027 invariant 5: no
//! second counting path). It is a pure function of its input:
//! executions are sorted by `(ts, query_id)` and every emitted
//! list is in rank order, so rerunning the report on the same
//! archive gives byte-identical output.
//!
//! Input shape per archived answer (section 4.1): either the
//! archive object `{head, served}` or a bare head with the fields
//! inline. The head carries `query_id`, `ts`, `query_text_hash`,
//! `parameters_hash`, `served_set_hash` and the section 6.3
//! `versions` short form; where a head predates the envelope
//! field, the short form is rebuilt from its `provenance` block
//! exactly as `Provenance::versions_short_form` builds it. Each
//! served entry carries `rank` (array order when absent) and
//! `chunk_id`.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value as Json, json};

use crate::trace::canonical_json;

/// The `versions` fields a change can be attributed to, in the
/// order the report lists them (design sections 4.3 and 6.3).
pub const VERSION_FIELDS: [&str; 5] = [
    "search_build",
    "worker",
    "embedder",
    "corpus_watermark",
    "registry_digest",
];

/// One archived answer, reduced to what the comparison reads.
#[derive(Debug, Clone, PartialEq)]
pub struct ArchivedAnswer {
    pub query_id: String,
    pub ts: String,
    pub query_text_hash: String,
    pub parameters_hash: String,
    pub served_set_hash: String,
    /// The section 6.3 short form; absent fields read as null.
    pub versions: Map<String, Json>,
    /// `(rank, chunk_id)` in rank order.
    pub served: Vec<(i64, i64)>,
}

fn str_field(obj: &Map<String, Json>, key: &str) -> Option<String> {
    obj.get(key).and_then(Json::as_str).map(str::to_string)
}

fn non_empty_clean_str(obj: &Map<String, Json>, key: &str) -> Option<String> {
    let value = str_field(obj, key)?;
    if value.is_empty() || value != value.trim() || value.chars().any(char::is_control) {
        return None;
    }
    Some(value)
}

/// The section 6.3 short form rebuilt from a `provenance` block,
/// mirroring `Provenance::versions_short_form`: `worker` appears
/// only when a Worker version is known; the rest are the tool
/// versions, with the corpus `version` read as the watermark and
/// the store-schemas `hash` as the registry digest.
fn versions_from_provenance(provenance: &Map<String, Json>) -> Map<String, Json> {
    let tool = |name: &str| provenance.get(name).and_then(Json::as_object);
    let version = |name: &str| {
        tool(name)
            .and_then(|t| str_field(t, "version"))
            .map_or(Json::Null, Json::String)
    };
    let mut out = Map::new();
    out.insert("search_build".into(), version("search_build"));
    if let Some(w) = tool("worker").and_then(|t| str_field(t, "version")) {
        out.insert("worker".into(), Json::String(w));
    }
    out.insert("embedder".into(), version("embedder"));
    out.insert("corpus_watermark".into(), version("corpus"));
    out.insert(
        "registry_digest".into(),
        tool("store_schemas")
            .and_then(|t| str_field(t, "hash"))
            .map_or(Json::Null, Json::String),
    );
    out
}

/// Parse one archived answer (design section 4.1). Returns `None`
/// when the value lacks the head fields a comparison cannot do
/// without (`query_id`, the series key, `served_set_hash`); such a
/// value is not an archived answer.
pub fn parse_archived_answer(value: &Json) -> Option<ArchivedAnswer> {
    let obj = value.as_object()?;
    let head = obj.get("head").and_then(Json::as_object).unwrap_or(obj);
    let served_field = obj.get("served").or_else(|| head.get("served"));
    let mut served: Vec<(i64, i64)> = Vec::new();
    if let Some(raw) = served_field {
        if !raw.is_null() {
            let entries = raw.as_array()?;
            let mut seen_chunks = BTreeSet::new();
            for (i, entry) in entries.iter().enumerate() {
                let entry = entry.as_object()?;
                let chunk_id = entry.get("chunk_id").and_then(Json::as_i64)?;
                if !seen_chunks.insert(chunk_id) {
                    return None;
                }
                let rank = match entry.get("rank") {
                    Some(v) if !v.is_null() => {
                        let r = v.as_i64()?;
                        if r < 1 {
                            return None;
                        }
                        r
                    }
                    _ => i64::try_from(i).ok()?.checked_add(1)?,
                };
                served.push((rank, chunk_id));
            }
        }
    }
    served.sort_by_key(|(rank, _)| *rank);
    let versions = head
        .get("versions")
        .and_then(Json::as_object)
        .cloned()
        .or_else(|| {
            head.get("provenance")
                .and_then(Json::as_object)
                .map(|p| versions_from_provenance(p))
        })
        .unwrap_or_default();
    Some(ArchivedAnswer {
        query_id: non_empty_clean_str(head, "query_id")?,
        ts: str_field(head, "ts").unwrap_or_default(),
        query_text_hash: non_empty_clean_str(head, "query_text_hash")?,
        parameters_hash: non_empty_clean_str(head, "parameters_hash")?,
        served_set_hash: non_empty_clean_str(head, "served_set_hash")?,
        versions,
        served,
    })
}

/// The rank diff between two served lists: chunks that entered,
/// chunks that left, and chunks present in both at a new rank.
/// Each list is in rank order (entered/moved by new rank, left by
/// old rank), so the diff is deterministic.
fn rank_diff(before: &[(i64, i64)], after: &[(i64, i64)]) -> Json {
    let before_ranks: BTreeMap<i64, i64> = before.iter().map(|(rank, id)| (*id, *rank)).collect();
    let after_ranks: BTreeMap<i64, i64> = after.iter().map(|(rank, id)| (*id, *rank)).collect();
    let entered: Vec<Json> = after
        .iter()
        .filter(|(_, id)| !before_ranks.contains_key(id))
        .map(|(rank, id)| json!({"chunk_id": id, "rank": rank}))
        .collect();
    let left: Vec<Json> = before
        .iter()
        .filter(|(_, id)| !after_ranks.contains_key(id))
        .map(|(rank, id)| json!({"chunk_id": id, "rank": rank}))
        .collect();
    let moved: Vec<Json> = after
        .iter()
        .filter(|(rank, id)| before_ranks.get(id).is_some_and(|old| old != rank))
        .map(|(rank, id)| json!({"chunk_id": id, "from_rank": before_ranks[id], "to_rank": rank}))
        .collect();
    json!({"entered": entered, "left": left, "moved": moved})
}

/// Which `versions` fields changed between two answers, in
/// `VERSION_FIELDS` order, each with its before/after values
/// (null where a field is absent on one side).
fn versions_diff(before: &Map<String, Json>, after: &Map<String, Json>) -> Vec<Json> {
    VERSION_FIELDS
        .iter()
        .filter_map(|field| {
            let from = before.get(*field).cloned().unwrap_or(Json::Null);
            let to = after.get(*field).cloned().unwrap_or(Json::Null);
            (from != to).then(|| json!({"field": field, "from": from, "to": to}))
        })
        .collect()
}

fn execution_ref(answer: &ArchivedAnswer) -> Json {
    json!({
        "query_id": answer.query_id,
        "ts": answer.ts,
        "served_set_hash": answer.served_set_hash,
    })
}

/// The section 4.3 report for one series: every `served_set_hash`
/// change in time order, each with its rank diff and the
/// `versions` fields that changed alongside it. Executions whose
/// served set and versions are both unchanged from the previous
/// execution are not changes and appear only in the count.
pub fn series_report(
    answers: &[ArchivedAnswer],
    query_text_hash: &str,
    parameters_hash: &str,
) -> Json {
    let mut series: Vec<&ArchivedAnswer> = answers
        .iter()
        .filter(|a| a.query_text_hash == query_text_hash && a.parameters_hash == parameters_hash)
        .collect();
    series.sort_by(|a, b| a.ts.cmp(&b.ts).then(a.query_id.cmp(&b.query_id)));
    let mut changes: Vec<Json> = Vec::new();
    for pair in series.windows(2) {
        let (before, after) = (pair[0], pair[1]);
        if before.served_set_hash == after.served_set_hash {
            continue;
        }
        changes.push(json!({
            "from": execution_ref(before),
            "to": execution_ref(after),
            "rank_diff": rank_diff(&before.served, &after.served),
            "versions_changed": versions_diff(&before.versions, &after.versions),
        }));
    }
    json!({
        "series_key": {
            "query_text_hash": query_text_hash,
            "parameters_hash": parameters_hash,
        },
        "executions": series.len(),
        "changes": changes,
    })
}

/// Reports for every series in an archive, keyed by the canonical
/// series key. Series are emitted in sorted key order, so the
/// whole-archive report is deterministic too.
pub fn archive_report(answers: &[ArchivedAnswer]) -> Json {
    let mut keys: Vec<(String, String)> = answers
        .iter()
        .map(|a| (a.query_text_hash.clone(), a.parameters_hash.clone()))
        .collect();
    keys.sort();
    keys.dedup();
    let reports: Vec<Json> = keys
        .iter()
        .map(|(q, p)| series_report(answers, q, p))
        .collect();
    json!({"series": reports})
}

/// Parse a whole archive (archived answers as JSON values) and
/// build the every-series report. Values that are not archived
/// answers are skipped, never fatal: the archive files are
/// append-only and may carry records from other classes.
pub fn report_from_archive(values: &[Json]) -> Json {
    let answers: Vec<ArchivedAnswer> = values.iter().filter_map(parse_archived_answer).collect();
    archive_report(&answers)
}

/// The report as canonical JSON text (sorted keys, no
/// whitespace): the byte-stable form two runs are compared by.
pub fn report_text(values: &[Json]) -> String {
    canonical_json(&report_from_archive(values))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One archived answer in the section 4.1 shape.
    fn answer(query_id: &str, ts: &str, served: &[i64], versions: Json) -> Json {
        let served_json: Vec<Json> = served
            .iter()
            .enumerate()
            .map(|(i, id)| json!({"rank": i + 1, "chunk_id": id}))
            .collect();
        // The fixture's served_set_hash stands in for the real
        // section 2 hash: distinct served lists get distinct
        // values, identical lists the same value.
        let hash = crate::trace::sha256_hex(format!("{served:?}").as_bytes());
        json!({
            "head": {
                "query_id": query_id,
                "ts": ts,
                "query_text_hash": "qth",
                "parameters_hash": "ph",
                "served_set_hash": hash,
                "versions": versions,
            },
            "served": served_json,
        })
    }

    fn base_versions() -> Json {
        json!({
            "search_build": "0.1.0+aaa",
            "embedder": "bge-small@r1",
            "corpus_watermark": "wm-1",
            "registry_digest": "rd-1",
        })
    }

    /// The acceptance fixture: one series, three executions. The
    /// second execution's answer changes because the corpus moved;
    /// the third's because the embedder moved. Oracle: each change
    /// is attributed to exactly the `versions` field that changed,
    /// and the rank diff names the entered, left and moved chunks.
    #[test]
    fn fixture_series_attributes_corpus_and_embedder_changes() {
        let corpus_versions = json!({
            "search_build": "0.1.0+aaa",
            "embedder": "bge-small@r1",
            "corpus_watermark": "wm-2",
            "registry_digest": "rd-1",
        });
        let embedder_versions = json!({
            "search_build": "0.1.0+aaa",
            "embedder": "bge-small@r2",
            "corpus_watermark": "wm-2",
            "registry_digest": "rd-1",
        });
        let archive = vec![
            answer("q1", "2026-12-01T00:00:00Z", &[10, 20, 30], base_versions()),
            answer("q2", "2026-12-02T00:00:00Z", &[10, 40, 20], corpus_versions),
            answer(
                "q3",
                "2026-12-03T00:00:00Z",
                &[50, 10, 40],
                embedder_versions,
            ),
        ];
        let report = report_from_archive(&archive);
        let series = &report["series"][0];
        assert_eq!(series["executions"], 3);
        let changes = series["changes"].as_array().unwrap();
        assert_eq!(changes.len(), 2, "one change per served-set change");

        let first = &changes[0];
        assert_eq!(first["from"]["query_id"], "q1");
        assert_eq!(first["to"]["query_id"], "q2");
        assert_eq!(
            first["versions_changed"],
            json!([{"field": "corpus_watermark", "from": "wm-1", "to": "wm-2"}]),
            "the corpus change is attributed to corpus_watermark only"
        );
        assert_eq!(
            first["rank_diff"]["entered"],
            json!([{"chunk_id": 40, "rank": 2}])
        );
        assert_eq!(
            first["rank_diff"]["left"],
            json!([{"chunk_id": 30, "rank": 3}])
        );
        assert_eq!(
            first["rank_diff"]["moved"],
            json!([{"chunk_id": 20, "from_rank": 2, "to_rank": 3}])
        );

        let second = &changes[1];
        assert_eq!(
            second["versions_changed"],
            json!([{"field": "embedder", "from": "bge-small@r1", "to": "bge-small@r2"}]),
            "the embedder change is attributed to embedder only"
        );
        assert_eq!(
            second["rank_diff"]["entered"],
            json!([{"chunk_id": 50, "rank": 1}])
        );
        assert_eq!(
            second["rank_diff"]["left"],
            json!([{"chunk_id": 20, "rank": 3}])
        );
    }

    /// Oracle: the report is a pure function of the archive —
    /// rerunning it, and rerunning it on the same archive in a
    /// different input order, gives byte-identical text.
    #[test]
    fn report_is_deterministic_and_order_independent() {
        let archive = vec![
            answer("q2", "2026-12-02T00:00:00Z", &[10, 40], base_versions()),
            answer("q1", "2026-12-01T00:00:00Z", &[10, 20], base_versions()),
            answer("q3", "2026-12-03T00:00:00Z", &[10, 40], base_versions()),
        ];
        let first = report_text(&archive);
        assert_eq!(first, report_text(&archive), "rerun differs");
        let mut shuffled = archive.clone();
        shuffled.reverse();
        assert_eq!(first, report_text(&shuffled), "input order leaked");
    }

    /// Oracle: identical consecutive answers are not changes, and
    /// executions from another series never leak into a report.
    #[test]
    fn unchanged_executions_and_other_series_are_not_changes() {
        let mut other = answer("x1", "2026-12-01T12:00:00Z", &[99], base_versions());
        other["head"]["query_text_hash"] = json!("other");
        let archive = vec![
            answer("q1", "2026-12-01T00:00:00Z", &[10, 20], base_versions()),
            answer("q2", "2026-12-02T00:00:00Z", &[10, 20], base_versions()),
            other,
        ];
        let report = report_from_archive(&archive);
        let series = report["series"].as_array().unwrap();
        assert_eq!(series.len(), 2);
        let mine = series
            .iter()
            .find(|s| s["series_key"]["query_text_hash"] == "qth")
            .unwrap();
        assert_eq!(mine["executions"], 2);
        assert_eq!(mine["changes"].as_array().unwrap().len(), 0);
    }

    /// Oracle: a head without the envelope `versions` field still
    /// attributes changes, rebuilt from its `provenance` block.
    #[test]
    fn versions_fall_back_to_provenance() {
        let provenance = |watermark: &str| {
            json!({
                "search_build": {"version": "0.1.0+aaa", "hash": null, "source": "build"},
                "embedder": {"version": "bge-small@r1", "hash": null, "source": "model"},
                "corpus": {"version": watermark, "hash": null, "source": "manifest"},
                "store_schemas": {"version": null, "hash": "rd-1", "source": "registry"},
            })
        };
        let bare = |query_id: &str, ts: &str, served: &[i64], watermark: &str| {
            let served_json: Vec<Json> = served
                .iter()
                .enumerate()
                .map(|(i, id)| json!({"rank": i + 1, "chunk_id": id}))
                .collect();
            json!({
                "query_id": query_id,
                "ts": ts,
                "query_text_hash": "qth",
                "parameters_hash": "ph",
                "served_set_hash": crate::trace::sha256_hex(
                    format!("{served:?}").as_bytes()),
                "provenance": provenance(watermark),
                "served": served_json,
            })
        };
        let archive = vec![
            bare("q1", "2026-12-01T00:00:00Z", &[10, 20], "wm-1"),
            bare("q2", "2026-12-02T00:00:00Z", &[10, 30], "wm-2"),
        ];
        let report = report_from_archive(&archive);
        let changes = report["series"][0]["changes"].as_array().unwrap();
        assert_eq!(changes.len(), 1);
        assert_eq!(
            changes[0]["versions_changed"],
            json!([{"field": "corpus_watermark", "from": "wm-1", "to": "wm-2"}])
        );
    }

    #[test]
    fn malformed_or_duplicate_chunk_archive_records_are_rejected() {
        let mut blank_qid = answer("", "2026-12-01T00:00:00Z", &[10], base_versions());
        assert!(parse_archived_answer(&blank_qid).is_none());
        blank_qid["head"]["query_id"] = json!(" q1");
        assert!(parse_archived_answer(&blank_qid).is_none());
        blank_qid["head"]["query_id"] = json!("q1\n");
        assert!(parse_archived_answer(&blank_qid).is_none());

        let mut bad_served_type = answer("q1", "2026-12-01T00:00:00Z", &[10], base_versions());
        bad_served_type["served"] = json!("corrupt");
        assert!(parse_archived_answer(&bad_served_type).is_none());

        let mut bad_rank = answer("q1", "2026-12-01T00:00:00Z", &[10], base_versions());
        bad_rank["served"] = json!([{"rank": 0, "chunk_id": 10}]);
        assert!(parse_archived_answer(&bad_rank).is_none());
        bad_rank["served"] = json!([{"rank": "bad", "chunk_id": 10}]);
        assert!(parse_archived_answer(&bad_rank).is_none());

        let mut dup_chunk = answer("q1", "2026-12-01T00:00:00Z", &[10, 20], base_versions());
        dup_chunk["served"] = json!([
            {"rank": 1, "chunk_id": 10},
            {"rank": 2, "chunk_id": 10},
        ]);
        assert!(parse_archived_answer(&dup_chunk).is_none());
    }
}
