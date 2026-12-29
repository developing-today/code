//! PostgREST Content-Range parsing, grantee error collapse, keyset cursor
//! translation, and SnapshotStore initialization contract tests for `id-pg`
//! (Refs #5805, Refs #13760).

use id_pg::{
    Audience, CollectionAllowlist, ColumnDecl, Consistency, ContentRange, Direction, ErrorCode,
    ModeChoices, OrderKey, Pagination, Query, ReadMode, RefusalCode, SnapshotStore, Translator,
    Value, classify_response,
};

fn telemetry_allowlist(max_limit: Option<u32>) -> CollectionAllowlist {
    CollectionAllowlist {
        schema: "public".to_owned(),
        relation: "telemetry_events".to_owned(),
        columns: vec![
            ColumnDecl {
                name: "id".to_owned(),
                filterable: true,
                orderable: true,
            },
            ColumnDecl {
                name: "created_at".to_owned(),
                filterable: true,
                orderable: true,
            },
            ColumnDecl {
                name: "payload".to_owned(),
                filterable: false,
                orderable: false,
            },
        ],
        unique_key: vec!["id".to_owned()],
        max_limit,
    }
}

#[test]
fn content_range_parsing_completion_and_row_count_matching() -> Result<(), String> {
    let complete = ContentRange::parse("0-9/10")
        .ok_or_else(|| "expected valid ContentRange for 0-9/10".to_owned())?;
    if complete.says_complete() != Some(true) || !complete.describes(10) || complete.describes(9) {
        return Err(format!(
            "unexpected complete ContentRange behavior: {complete:?}"
        ));
    }

    let partial = ContentRange::parse("0-9/25")
        .ok_or_else(|| "expected valid ContentRange for 0-9/25".to_owned())?;
    if partial.says_complete() != Some(false) || !partial.describes(10) {
        return Err(format!(
            "unexpected partial ContentRange behavior: {partial:?}"
        ));
    }

    let empty = ContentRange::parse("*/0")
        .ok_or_else(|| "expected valid ContentRange for */0".to_owned())?;
    if empty.says_complete() != Some(true) || !empty.describes(0) || empty.describes(1) {
        return Err(format!("unexpected empty ContentRange behavior: {empty:?}"));
    }

    // On current main the parser strips an optional unit prefix
    // (read.rs ContentRange::parse), so the full HTTP form parses like the
    // bare range.
    let with_unit = ContentRange::parse("bytes 0-9/10")
        .ok_or_else(|| "expected valid ContentRange for bytes 0-9/10".to_owned())?;
    if with_unit.says_complete() != Some(true) || !with_unit.describes(10) {
        return Err(format!(
            "unexpected unit-prefixed ContentRange behavior: {with_unit:?}"
        ));
    }

    for malformed in ["", "10-5/20", "abc/def"] {
        if ContentRange::parse(malformed).is_some() {
            return Err(format!("expected None for malformed header {malformed:?}"));
        }
    }
    Ok(())
}

#[test]
fn response_classification_and_grantee_error_collapse() -> Result<(), String> {
    if classify_response(200, true).is_err() {
        return Err("expected 200 JSON response to classify as Ok".to_owned());
    }

    let auth_failure = match classify_response(403, true) {
        Err(f) => f,
        Ok(()) => return Err("expected 403 to produce Failure".to_owned()),
    };
    let grantee_err = auth_failure.to_error(Audience::Grantee);
    if grantee_err.code() != ErrorCode::NotAvailable || grantee_err.has_detail() {
        return Err(format!(
            "grantee 403 error should collapse to detail-free NotAvailable, got {grantee_err:?}"
        ));
    }

    let rate_limit = match classify_response(429, true) {
        Err(f) => f,
        Ok(()) => return Err("expected 429 to produce Failure".to_owned()),
    };
    if !rate_limit.is_network_or_load() {
        return Err("expected 429 to be classified as network_or_load".to_owned());
    }
    let owner_rate = rate_limit.to_error(Audience::Owner);
    if !owner_rate.code().is_retryable() {
        return Err(format!(
            "expected 429 ErrorCode to be retryable: {owner_rate:?}"
        ));
    }
    Ok(())
}

#[test]
fn keyset_translation_limit_cap_and_snapshot_store_invariants() -> Result<(), String> {
    let allowlist = telemetry_allowlist(Some(100));
    allowlist
        .validate()
        .map_err(|err| format!("allowlist validation failed: {err}"))?;
    let translator = Translator::new(vec![allowlist]);

    let mut query = Query::read("telemetry_events");
    query.order = vec![OrderKey {
        column: "created_at".to_owned(),
        direction: Direction::Desc,
    }];
    query.pagination = Pagination::Keyset {
        cursor: vec![
            Value::Text("2026-12-27T13:00:00Z".to_owned()),
            Value::Int(42),
        ],
    };
    query.limit = Some(50);

    let req = translator
        .translate(&query)
        .map_err(|err| format!("valid keyset query refused: {err:?}"))?;
    if req.accept_profile != "public" {
        return Err(format!("unexpected accept_profile: {}", req.accept_profile));
    }

    let mut over_cap = Query::read("telemetry_events");
    over_cap.limit = Some(101);
    match translator.translate(&over_cap) {
        Err(refusal) if refusal.code == RefusalCode::LimitExceeded => {}
        other => return Err(format!("expected LimitExceeded refusal, got {other:?}")),
    }

    let mut choices = ModeChoices::new();
    choices.choose("telemetry_events", ReadMode::Materialized);
    if choices.mode_for("telemetry_events").ok() != Some(ReadMode::Materialized) {
        return Err("expected Materialized mode for telemetry_events".to_owned());
    }
    if Consistency::PerRequest.name() != "per_request" {
        return Err("unexpected Consistency::PerRequest name".to_owned());
    }

    let store: SnapshotStore<Vec<Value>> = SnapshotStore::new("telemetry_events");
    if store.relation() != "telemetry_events" || store.current().is_some() {
        return Err("fresh SnapshotStore must start empty for its relation".to_owned());
    }
    Ok(())
}
