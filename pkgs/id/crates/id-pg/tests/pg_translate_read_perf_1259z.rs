//! Query translator refusal precedence, keyset ordering tie-breakers,
//! per-collection read-mode gating, and PostgREST Content-Range boundary
//! tests for `id-pg` (Refs #5805, Refs #13760, Refs #13763).

use std::error::Error;

use id_pg::{
    CollectionAllowlist, ColumnDecl, Consistency, ContentRange, CountPref, Direction, Method,
    ModeChoices, OrderKey, Pagination, Query, ReadError, ReadMode, Target, Translator,
    effective_ordering,
};

fn events_collection(max_limit: Option<u32>) -> CollectionAllowlist {
    CollectionAllowlist {
        schema: "public".to_owned(),
        relation: "events".to_owned(),
        columns: vec![
            ColumnDecl {
                name: "id".to_owned(),
                filterable: true,
                orderable: true,
            },
            ColumnDecl {
                name: "occurred_at".to_owned(),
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
fn translator_enforces_allowlist_and_deterministic_refusal_precedence() -> Result<(), Box<dyn Error>>
{
    let translator = Translator::try_new(vec![events_collection(Some(50))])
        .map_err(|msg| format!("valid allowlist failed: {msg}"))?;

    // Unlisted relation collapses to not_available.
    let unlisted = Query::read("secret_table").with_limit(10);
    let unlisted_err = translator.translate(&unlisted);
    assert!(unlisted_err.is_err());

    // Valid read with ordering and within cap translates to a GET request.
    let valid = Query::read("events")
        .with_order("occurred_at", Direction::Desc)
        .with_limit(25);
    assert!(valid.is_read_only());
    let req = translator.translate(&valid)?;
    assert_eq!(req.method, "GET");
    assert_eq!(req.path, "/events");
    assert_eq!(req.accept_profile, "public");

    // Exceeding the collection max_limit is refused rather than clamped.
    let over_cap = Query::read("events").with_limit(51);
    assert!(translator.translate(&over_cap).is_err());

    // Non-GET method and non-collection targets are refused before allowlist lookup.
    let mut write_query = Query::read("secret_table");
    write_query.method = Method::Post;
    assert!(!write_query.is_read_only());
    assert!(translator.translate(&write_query).is_err());

    let mut rpc_query = Query::read("events");
    rpc_query.target = Target::Rpc("fn_bypass".to_owned());
    assert!(!rpc_query.target.is_collection());
    assert!(translator.translate(&rpc_query).is_err());

    let mut count_query = Query::read("events");
    count_query.count = CountPref::Exact;
    assert!(count_query.count.is_requested());
    assert!(translator.translate(&count_query).is_err());

    let mut offset_query = Query::read("events");
    offset_query.pagination = Pagination::Offset { offset: 10 };
    assert!(!offset_query.pagination.is_keyset());
    assert!(translator.translate(&offset_query).is_err());
    Ok(())
}

#[test]
fn effective_ordering_appends_missing_unique_key_without_duplicating_present_key() {
    let col = events_collection(Some(100));

    let without_pk = effective_ordering(
        &col,
        &[OrderKey {
            column: "occurred_at".to_owned(),
            direction: Direction::Desc,
        }],
    );
    assert_eq!(without_pk.len(), 2);
    assert_eq!(without_pk[0].column, "occurred_at");
    assert_eq!(without_pk[1].column, "id");

    let with_pk = effective_ordering(
        &col,
        &[OrderKey {
            column: "id".to_owned(),
            direction: Direction::Asc,
        }],
    );
    assert_eq!(with_pk.len(), 1);
    assert_eq!(with_pk[0].column, "id");
}

#[test]
fn mode_choices_fail_closed_and_content_range_validates_page_boundaries() {
    let mut modes = ModeChoices::new();
    assert!(matches!(
        modes.mode_for("events"),
        Err(ReadError::ModeNotChosen)
    ));

    modes.choose("events", ReadMode::Live);
    assert_eq!(modes.mode_for("events").ok(), Some(ReadMode::Live));
    assert_eq!(ReadMode::Live.name(), "live");
    assert_eq!(ReadMode::Materialized.name(), "materialized");
    assert_eq!(Consistency::PerRequest.name(), "per_request");

    // Empty ranges must describe zero rows and report completion.
    let empty = ContentRange::parse("*/0");
    assert_eq!(empty, Some(ContentRange::Empty { total: Some(0) }));
    if let Some(range) = empty {
        assert_eq!(range.says_complete(), Some(true));
        assert!(range.describes(0));
        assert!(!range.describes(1));
    }

    // Valid row range with known total reports completion and exact span match.
    let page = ContentRange::parse("items 0-24/25");
    assert_eq!(
        page,
        Some(ContentRange::Rows {
            first: 0,
            last: 24,
            total: Some(25),
        })
    );
    if let Some(range) = page {
        assert_eq!(range.says_complete(), Some(true));
        assert!(range.describes(25));
        assert!(!range.describes(24));
    }

    // Unknown total returns None for says_complete, while inverted range fails to parse.
    let open = ContentRange::parse("0-9/*");
    if let Some(range) = open {
        assert_eq!(range.says_complete(), None);
        assert!(range.describes(10));
    }
    assert!(ContentRange::parse("10-5/20").is_none());
}
