//! #8479 no-write inventory + destination verifier (#12406) — oracle tests.
//!
//! Oracles named per the testing doctrine:
//! * `build_report` is compared against hand-computed mappings over a
//!   tiny planted set (pure function, no I/O);
//! * the transport path is checked against a local SQLite fixture whose
//!   rows are written by hand, so the expected mapping is the fixture;
//! * the resume oracle is the run id: identical inputs must reproduce it,
//!   and a changed destination must change it.

use std::path::{Path, PathBuf};

use atlas_core::error::Result;
use atlas_core::filters::Sensitivity;
use atlas_core::remediation::{
    DestinationChunk, InventoryReport, MappingStatus, POST_PURGE_FORMAT, PostPurgeObservation,
    PurgeDryRunPlan, PurgeProgress, PurgeSafeguards, SourceChunk, build_purge_dry_run_plan,
    build_report, inventory, read_destination, read_progress, read_run, read_source,
    validate_purge_dry_run_plan, validate_resume, verify_post_purge,
    with_revalidated_purge_candidates, write_progress, write_run,
};
use atlas_core::shards::LocalShardTransport;
use atlas_core::turso::PipelineTransport;
use atlas_core::types::{DEFAULT_VEC_TABLE, Row, Stmt, Value};
use proptest::prelude::*;
use sha2::{Digest, Sha256};

fn content_hash(label: &str) -> String {
    Sha256::digest(label.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn s(id: i64, hash: &str) -> SourceChunk {
    SourceChunk {
        id,
        content_hash: content_hash(hash),
        vector_fingerprint: Some(content_hash(&format!("vector:{hash}"))),
    }
}

fn d(id: i64, hash: &str, has_vector: bool) -> DestinationChunk {
    DestinationChunk {
        id,
        content_hash: content_hash(hash),
        vector_fingerprint: has_vector.then(|| content_hash(&format!("vector:{hash}"))),
    }
}

#[test]
fn mapping_verifies_matching_content_and_reports_each_failure_kind() {
    let src = vec![s(1, "a"), s(2, "b"), s(3, "c"), s(4, "d")];
    // 1: exact match with vector -> verified.
    // 2: content present but no vector row -> missing_vector.
    // 3: same id, different hash -> hash_mismatch.
    // 4: absent entirely -> missing_destination.
    let dst = vec![
        d(1, "a", true),
        d(2, "b", false),
        d(3, "zzz", true),
        d(9, "extra", true),
    ];
    let r = build_report("monolith", "secret", Sensitivity::Sensitive, &src, &dst)
        .expect("valid fixture hashes");

    assert_eq!(r.counts.source, 4);
    assert_eq!(r.counts.destination, 4);
    assert_eq!(r.counts.verified, 1);
    assert_eq!(r.counts.missing_vector, 1);
    assert_eq!(r.counts.hash_mismatch, 1);
    assert_eq!(r.counts.missing_destination, 1);
    assert_eq!(r.unverified_source_ids, vec![2, 3, 4]);
    assert_eq!(r.destination_only_ids, vec![9]);
    assert!(!r.destination_complete());

    let statuses: Vec<MappingStatus> = r.mappings.iter().map(|m| m.status).collect();
    assert_eq!(
        statuses,
        vec![
            MappingStatus::Verified,
            MappingStatus::MissingVector,
            MappingStatus::HashMismatch,
            MappingStatus::MissingDestination,
        ]
    );
}

#[test]
fn complete_mapping_is_the_only_state_that_permits_a_visibility_switch() {
    let src = vec![s(1, "a"), s(2, "b")];
    let dst = vec![d(1, "a", true), d(2, "b", true)];
    let r = build_report("monolith", "secret", Sensitivity::Sensitive, &src, &dst)
        .expect("valid fixture hashes");
    assert!(r.destination_complete());
    assert!(r.unverified_source_ids.is_empty());

    // A destination that is a superset is still complete for the source set.
    let dst_extra = vec![d(1, "a", true), d(2, "b", true), d(3, "other", true)];
    let r2 = build_report(
        "monolith",
        "secret",
        Sensitivity::Sensitive,
        &src,
        &dst_extra,
    )
    .expect("valid fixture hashes");
    assert!(r2.destination_complete());
    assert_eq!(r2.destination_only_ids, vec![3]);
}

proptest::proptest! {
    #[test]
    fn purge_dry_run_plan_exists_exactly_when_every_source_copy_is_verified(
        destination_has_vector in proptest::collection::vec(proptest::bool::ANY, 0..24)
    ) {
        let src: Vec<_> = destination_has_vector
            .iter()
            .enumerate()
            .map(|(index, _)| s(index as i64 + 1, &format!("source-{index}")))
            .collect();
        let dst: Vec<_> = destination_has_vector
            .iter()
            .enumerate()
            .map(|(index, has_vector)| d(index as i64 + 1, &format!("source-{index}"), *has_vector))
            .collect();
        let report = build_report(
            "monolith",
            "secret",
            Sensitivity::Sensitive,
            &src,
            &dst,
        ).expect("generated hashes are valid");

        let plan = build_purge_dry_run_plan(&report);
        let all_verified = destination_has_vector.iter().all(|has_vector| *has_vector);
        prop_assert_eq!(plan.is_ok(), all_verified);
        if let Ok(plan) = plan {
            prop_assert_eq!(plan.candidate_source_ids, (1..=destination_has_vector.len() as i64).collect::<Vec<_>>());
            prop_assert_eq!(plan.inventory_run_id, report.run_id);
            prop_assert_eq!(plan.destination_fingerprint, report.destination_fingerprint);
        }
    }
}

#[test]
fn dry_run_plan_rejects_inconsistent_or_non_secret_inventory_reports() {
    let src = vec![s(1, "a")];
    let dst = vec![d(1, "a", true)];
    let mut inconsistent = build_report("monolith", "secret", Sensitivity::Sensitive, &src, &dst)
        .expect("valid fixture hashes");
    inconsistent.mappings[0].status = MappingStatus::MissingDestination;
    assert!(build_purge_dry_run_plan(&inconsistent).is_err());

    let personal = build_report(
        "monolith",
        "personal-tier",
        Sensitivity::Internal,
        &src,
        &dst,
    )
    .expect("valid fixture hashes");
    assert!(build_purge_dry_run_plan(&personal).is_err());
}

#[test]
fn purge_candidates_require_a_fresh_inventory_identical_to_the_dry_run() {
    // Oracle: a plan is reusable only when rebuilding it from the fresh
    // source/destination inventory yields the exact same plan and candidate ids.
    let source = vec![s(1, "a"), s(2, "b")];
    let destination = vec![d(1, "a", true), d(2, "b", true)];
    let report = build_report(
        "monolith",
        "secret",
        Sensitivity::Sensitive,
        &source,
        &destination,
    )
    .expect("valid fixture hashes");
    let plan = build_purge_dry_run_plan(&report).expect("complete dry-run plan");

    assert_eq!(
        validate_purge_dry_run_plan(&plan, &report).expect("unchanged inventory"),
        vec![1, 2]
    );

    let changed_source = build_report(
        "monolith",
        "secret",
        Sensitivity::Sensitive,
        &[s(1, "changed"), s(2, "b")],
        &destination,
    )
    .expect("valid changed source fixture");
    assert!(
        validate_purge_dry_run_plan(&plan, &changed_source).is_err(),
        "source drift must invalidate the candidate list"
    );

    let changed_destination = build_report(
        "monolith",
        "secret",
        Sensitivity::Sensitive,
        &source,
        &[d(1, "a", true), d(2, "b", true), d(3, "extra", true)],
    )
    .expect("valid changed destination fixture");
    assert!(
        validate_purge_dry_run_plan(&plan, &changed_destination).is_err(),
        "destination drift must invalidate the candidate list"
    );

    let mut changed_candidates = plan.clone();
    changed_candidates.candidate_source_ids.reverse();
    assert!(
        validate_purge_dry_run_plan(&changed_candidates, &report).is_err(),
        "candidate-list edits must invalidate the dry-run plan"
    );
}

#[test]
fn mutation_boundary_rechecks_all_safeguards_and_fresh_inventory_before_apply() {
    // Oracle: the hand-built source/destination fixture yields the exact
    // candidate ids; the apply callback is reachable only after all four
    // prerequisite checks and a fresh inventory identical to the plan.
    let source = vec![s(1, "a"), s(2, "b")];
    let destination = vec![d(1, "a", true), d(2, "b", true)];
    let report = build_report(
        "monolith",
        "secret",
        Sensitivity::Sensitive,
        &source,
        &destination,
    )
    .expect("valid fixture hashes");
    let plan = build_purge_dry_run_plan(&report).expect("complete dry-run plan");
    let safeguards = PurgeSafeguards::from_verified_issue_acceptance(&[5670, 12406, 14131, 14132])
        .expect("all safeguard acceptance evidence is verified");

    let mut applied = false;
    let result = with_revalidated_purge_candidates(
        &plan,
        safeguards,
        || Ok(report.clone()),
        |candidate_ids| {
            applied = true;
            Ok(candidate_ids.to_vec())
        },
    )
    .expect("verified boundary");
    assert!(applied);
    assert_eq!(result, vec![1, 2]);

    assert!(PurgeSafeguards::from_verified_issue_acceptance(&[5670, 12406, 14131]).is_err());

    let changed_destination = build_report(
        "monolith",
        "secret",
        Sensitivity::Sensitive,
        &source,
        &[d(1, "a", true), d(2, "b", true), d(3, "extra", true)],
    )
    .expect("valid changed fixture hashes");
    applied = false;
    assert!(
        with_revalidated_purge_candidates(
            &plan,
            safeguards,
            || Ok(changed_destination),
            |_| {
                applied = true;
                Ok(())
            },
        )
        .is_err()
    );
    assert!(!applied, "fresh destination drift must refuse before apply");
}

#[test]
fn run_id_is_stable_for_identical_inputs_and_changes_with_the_destination() {
    let src = vec![s(1, "a"), s(2, "b")];
    let dst = vec![d(1, "a", true), d(2, "b", true)];
    let a = build_report("monolith", "secret", Sensitivity::Sensitive, &src, &dst)
        .expect("valid fixture hashes");
    let b = build_report("monolith", "secret", Sensitivity::Sensitive, &src, &dst)
        .expect("valid fixture hashes");
    assert_eq!(a.run_id, b.run_id);

    let c = build_report("monolith", "secret-2", Sensitivity::Sensitive, &src, &dst)
        .expect("valid fixture hashes");
    assert_ne!(a.run_id, c.run_id);
}

#[test]
fn run_record_round_trips_and_refuses_a_foreign_format() {
    let r = build_report(
        "monolith",
        "secret",
        Sensitivity::Sensitive,
        &[s(1, "a")],
        &[d(1, "a", true)],
    )
    .expect("valid fixture hashes");
    let path = temp_path("run");
    write_run(&path, &r).expect("write");
    let back = read_run(&path).expect("read");
    assert_eq!(back, r);

    std::fs::write(&path, br#"{"format":"other/v9"}"#).expect("overwrite");
    assert!(read_run(&path).is_err(), "a foreign format must be refused");
    let _ = std::fs::remove_file(&path);
}

// ------------------------------------------------------- transport path ---

fn temp_path(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("atlas-remediation-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir.join("run.json")
}

fn create_db(path: &Path, rows: &[(i64, &str, Option<&str>, Option<&str>, bool)]) {
    let con = rusqlite::Connection::open(path).expect("create db");
    con.execute_batch(&format!(
        "CREATE TABLE chunks (id INTEGER PRIMARY KEY, message_id TEXT NOT NULL, \
           chunk_idx INTEGER, text TEXT NOT NULL, content_hash TEXT UNIQUE NOT NULL, \
           sensitivity TEXT);
         CREATE TABLE messages (id TEXT PRIMARY KEY, session_id TEXT NOT NULL, role TEXT, text TEXT);
         CREATE TABLE session_labels (session_id TEXT PRIMARY KEY, sensitivity TEXT);
         CREATE TABLE {DEFAULT_VEC_TABLE} (chunk_id INTEGER PRIMARY KEY, vec BLOB NOT NULL);"
    ))
    .expect("schema");
    for (id, hash, sens, session_sens, has_vec) in rows {
        let session_id = format!("s{id}");
        con.execute(
            "INSERT INTO chunks VALUES (?, ?, 0, ?, ?, ?)",
            rusqlite::params![id, format!("m{id}"), "REDACTED", content_hash(hash), sens],
        )
        .expect("chunk");
        con.execute(
            "INSERT INTO messages VALUES (?, ?, 'user', 'FIXTURE')",
            rusqlite::params![format!("m{id}"), session_id],
        )
        .expect("message");
        if let Some(sensitivity) = session_sens {
            con.execute(
                "INSERT INTO session_labels VALUES (?, ?)",
                rusqlite::params![session_id, sensitivity],
            )
            .expect("session label");
        }
        if *has_vec {
            con.execute(
                &format!("INSERT INTO {DEFAULT_VEC_TABLE} VALUES (?, ?)"),
                rusqlite::params![id, vec![0u8; 768 * 4]],
            )
            .expect("vec");
        }
    }
}

fn replace_vector(path: &Path, id: i64, vector: &[u8]) {
    let con = rusqlite::Connection::open(path).expect("open fixture");
    con.execute(
        &format!("UPDATE {DEFAULT_VEC_TABLE} SET vec = ?1 WHERE chunk_id = ?2"),
        rusqlite::params![vector, id],
    )
    .expect("replace vector fixture");
}

#[test]
fn transport_inventory_reads_only_labelled_source_rows_and_never_text() {
    let dir = temp_path("fixture");
    let src_path = dir.with_file_name("source.db");
    let dst_path = dir.with_file_name("dest.db");
    create_db(
        &src_path,
        &[
            (
                1,
                "h1",
                Some("secret-bearing"),
                Some("secret-bearing"),
                true,
            ),
            (
                2,
                "h2",
                Some("secret-bearing"),
                Some("secret-bearing"),
                true,
            ),
            (3, "h3", Some("personal"), Some("personal"), true),
            (4, "h4", None, Some("secret-bearing"), true),
            (5, "h5", Some("unrecognized"), Some("personal"), true),
            (6, "h6", None, None, true),
        ],
    );
    create_db(
        &dst_path,
        &[
            (
                1,
                "h1",
                Some("secret-bearing"),
                Some("secret-bearing"),
                true,
            ),
            (4, "h4", None, Some("secret-bearing"), true),
        ],
    );

    let src = LocalShardTransport::open(&src_path).expect("src");
    let dst = LocalShardTransport::open(&dst_path).expect("dst");
    let r = inventory(
        &src,
        &dst,
        "monolith",
        "atlas-core-secret-main-01",
        Sensitivity::Sensitive,
        DEFAULT_VEC_TABLE,
    )
    .expect("inventory");

    // The personal row is not part of the secret-bearing inventory.
    assert_eq!(r.counts.source, 5);
    assert_eq!(r.counts.verified, 2);
    assert_eq!(r.counts.missing_destination, 3);
    assert_eq!(r.unverified_source_ids, vec![2, 5, 6]);
    assert!(!r.destination_complete());
}

#[test]
fn destination_vector_must_match_source_vector_bytes() {
    let dir = temp_path("vector-mismatch");
    let source_path = dir.with_file_name("vector-source.db");
    let destination_path = dir.with_file_name("vector-destination.db");
    let row = [(
        1,
        "same-content",
        Some("secret-bearing"),
        Some("secret-bearing"),
        true,
    )];
    create_db(&source_path, &row);
    create_db(&destination_path, &row);
    replace_vector(&source_path, 1, &vec![1u8; 768 * 4]);
    replace_vector(&destination_path, 1, &vec![2u8; 768 * 4]);

    let source = LocalShardTransport::open(&source_path).expect("source");
    let destination = LocalShardTransport::open(&destination_path).expect("destination");
    let report = inventory(
        &source,
        &destination,
        "fixture://monolith",
        "fixture://secret",
        Sensitivity::Sensitive,
        DEFAULT_VEC_TABLE,
    )
    .expect("inventory");

    assert!(
        !report.destination_complete(),
        "vector presence alone does not verify the destination embedding"
    );
    assert_eq!(report.counts.vector_mismatch, 1);
    assert_eq!(report.mappings[0].status, MappingStatus::VectorMismatch);
    let _ = std::fs::remove_file(source_path);
    let _ = std::fs::remove_file(destination_path);
}

#[test]
fn absence_predicate_holds_only_at_zero_remaining_rows() {
    assert!(InventoryReport::absence_holds(0));
    assert!(!InventoryReport::absence_holds(1));
}

#[derive(Clone)]
struct StaticTransport {
    results: Vec<Vec<Row>>,
}

impl PipelineTransport for StaticTransport {
    fn pipeline(&self, _stmts: &[Stmt]) -> Result<Vec<Vec<Row>>> {
        Ok(self.results.clone())
    }
}

struct UnexpectedQuery;

impl PipelineTransport for UnexpectedQuery {
    fn pipeline(&self, _stmts: &[Stmt]) -> Result<Vec<Vec<Row>>> {
        panic!("invalid SQL identifier must be rejected before a query")
    }
}

#[test]
fn missing_or_malformed_statement_results_fail_closed() {
    let no_results = StaticTransport { results: vec![] };
    let missing_rows = StaticTransport {
        results: vec![vec![]],
    };
    let malformed_empty_sentinel = StaticTransport {
        results: vec![vec![Row::new(vec![("total".into(), Value::Integer(0))])]],
    };

    for transport in [&no_results, &missing_rows, &malformed_empty_sentinel] {
        assert!(read_source(transport, Sensitivity::Sensitive).is_err());
        assert!(read_destination(transport, DEFAULT_VEC_TABLE).is_err());
    }

    let valid_empty = StaticTransport {
        results: vec![vec![Row::new(vec![
            ("total".into(), Value::Integer(0)),
            ("id".into(), Value::Null),
            ("h".into(), Value::Null),
            ("vec".into(), Value::Null),
        ])]],
    };
    assert!(
        read_source(&valid_empty, Sensitivity::Sensitive)
            .expect("counted empty source")
            .is_empty()
    );
    assert!(
        read_destination(&valid_empty, DEFAULT_VEC_TABLE)
            .expect("counted empty destination")
            .is_empty()
    );
}

#[test]
fn invalid_content_hashes_are_rejected_without_echoing_the_value() {
    let invalid_hash = "not-a-valid-content-hash";
    let source_row = Row::new(vec![
        ("total".into(), Value::Integer(1)),
        ("id".into(), Value::Integer(7)),
        ("h".into(), Value::Text(invalid_hash.to_string())),
        ("vec".into(), Value::Null),
    ]);
    let source = StaticTransport {
        results: vec![vec![source_row]],
    };
    let source_error = read_source(&source, Sensitivity::Sensitive)
        .expect_err("invalid source hash must fail closed")
        .to_string();
    assert!(!source_error.contains(invalid_hash));

    let destination_row = Row::new(vec![
        ("total".into(), Value::Integer(1)),
        ("id".into(), Value::Integer(7)),
        ("h".into(), Value::Text(invalid_hash.to_string())),
        ("vec".into(), Value::Blob(vec![0u8; 768 * 4])),
    ]);
    let destination = StaticTransport {
        results: vec![vec![destination_row]],
    };
    let destination_error = read_destination(&destination, DEFAULT_VEC_TABLE)
        .expect_err("invalid destination hash must fail closed")
        .to_string();
    assert!(!destination_error.contains(invalid_hash));

    let direct_error = build_report(
        "monolith",
        "secret",
        Sensitivity::Sensitive,
        &[SourceChunk {
            id: 7,
            content_hash: invalid_hash.to_string(),
            vector_fingerprint: None,
        }],
        &[d(7, "valid-destination-hash", true)],
    )
    .expect_err("pure report builder must reject an untrusted hash")
    .to_string();
    assert!(!direct_error.contains(invalid_hash));
}

#[test]
fn vector_table_identifier_is_rejected_before_query() {
    let err = read_destination(
        &UnexpectedQuery,
        "chunks v ON v.id = c.id UNION SELECT id,text,1 FROM chunks --",
    )
    .expect_err("SQL input must be rejected before interpolation");
    assert!(err.to_string().contains("invalid vector table identifier"));
}

#[test]
fn resume_keeps_endpoint_and_source_identity_stable_but_rejects_destination_drift() {
    let source = [s(1, "source-hash")];
    let old = build_report(
        "turso://monolith/atlas",
        "turso://secret/atlas-core-secret-main-01",
        Sensitivity::Sensitive,
        &source,
        &[d(9, "source-hash", false)],
    )
    .expect("valid fixture hashes");
    let repaired = build_report(
        "turso://monolith/atlas",
        "turso://secret/atlas-core-secret-main-01",
        Sensitivity::Sensitive,
        &source,
        &[d(9, "source-hash", true)],
    )
    .expect("valid fixture hashes");
    assert_eq!(old.run_id, repaired.run_id);
    assert_ne!(
        old.destination_fingerprint,
        repaired.destination_fingerprint
    );
    assert!(validate_resume(&old, &repaired).is_err());

    let other_endpoint = build_report(
        "turso://other-monolith/atlas",
        "turso://secret/atlas-core-secret-main-01",
        Sensitivity::Sensitive,
        &source,
        &[d(9, "source-hash", false)],
    )
    .expect("valid fixture hashes");
    assert_ne!(old.run_id, other_endpoint.run_id);
    assert!(validate_resume(&old, &other_endpoint).is_err());
}

#[test]
fn write_run_refuses_to_replace_an_existing_file() {
    let path = temp_path("existing");
    let sentinel = b"local replica must not be truncated";
    std::fs::write(&path, sentinel).expect("create existing output");
    let report = build_report(
        "turso://monolith/atlas",
        "turso://secret/atlas-core-secret-main-01",
        Sensitivity::Sensitive,
        &[s(1, "hash")],
        &[d(1, "hash", true)],
    )
    .expect("valid fixture hashes");

    assert!(write_run(&path, &report).is_err());
    assert_eq!(std::fs::read(&path).expect("read unchanged file"), sentinel);
    let _ = std::fs::remove_file(path);
}

#[cfg(unix)]
#[test]
fn write_run_creates_private_report_files() {
    use std::os::unix::fs::PermissionsExt;

    let path = temp_path("private");
    let report = build_report(
        "turso://monolith/atlas",
        "turso://secret/atlas-core-secret-main-01",
        Sensitivity::Sensitive,
        &[s(1, "hash")],
        &[d(1, "hash", true)],
    )
    .expect("valid fixture hashes");

    write_run(&path, &report).expect("write private report");
    let mode = std::fs::metadata(&path)
        .expect("report metadata")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600);
    let _ = std::fs::remove_file(path);
}

#[test]
fn maps_by_content_hash_and_classifies_incomplete_secret_destinations() {
    // Oracle: only equal content and vector fingerprints are verified;
    // missing hashes, id-only matches, and absent vectors stay unresolved.
    let source = [
        s(1, "hash-a"),
        s(2, "hash-b"),
        s(3, "hash-c"),
        s(4, "hash-d"),
    ];
    let destination = [
        d(11, "hash-a", true),
        d(3, "different-hash", true),
        d(12, "hash-b", false),
    ];

    let report = build_report(
        "monolith",
        "atlas-core-secret-main-01",
        Sensitivity::Sensitive,
        &source,
        &destination,
    )
    .expect("valid fixture hashes");

    assert_eq!(report.counts.source, 4);
    assert_eq!(report.counts.destination, 3);
    assert_eq!(report.counts.verified, 1);
    assert_eq!(report.counts.hash_mismatch, 1);
    assert_eq!(report.counts.missing_vector, 1);
    assert_eq!(report.counts.missing_destination, 1);
    assert_eq!(
        report
            .mappings
            .iter()
            .map(|mapping| mapping.status)
            .collect::<Vec<_>>(),
        [
            MappingStatus::Verified,
            MappingStatus::MissingVector,
            MappingStatus::HashMismatch,
            MappingStatus::MissingDestination,
        ]
    );
}

// ------------------------------------------- purge progress + post-run ---
//
// Oracles named per the testing doctrine:
// * progress partitioning is an invariant over generated batch sizes
//   (property test): applying the emitted batches in order must touch every
//   candidate exactly once and never repeat one;
// * post-run verification is checked against the hand-built fixture, where
//   the expected accept/reject answer is known by construction.

fn seeded_report(count: usize) -> (InventoryReport, PurgeDryRunPlan) {
    let src: Vec<_> = (1..=count as i64)
        .map(|index| s(index, &format!("source-{index}")))
        .collect();
    let dst: Vec<_> = (1..=count as i64)
        .map(|index| d(index, &format!("source-{index}"), true))
        .collect();
    let report = build_report(
        "monolith",
        "atlas-core-secret-main-01",
        Sensitivity::Sensitive,
        &src,
        &dst,
    )
    .expect("valid fixture hashes");
    let plan = build_purge_dry_run_plan(&report).expect("complete dry-run plan");
    (report, plan)
}

fn full_progress(plan: &PurgeDryRunPlan) -> PurgeProgress {
    let mut progress = PurgeProgress::new(plan).expect("progress seeded from a valid plan");
    progress
        .record_applied(plan, &plan.candidate_source_ids)
        .expect("applying every candidate in one step is the exact next prefix");
    progress
}

#[test]
fn post_purge_record_accepts_a_clean_run() {
    let (report, plan) = seeded_report(3);
    let progress = full_progress(&plan);
    let observed = PostPurgeObservation {
        remaining_source_rows: 0,
        destination: vec![
            d(1, "source-1", true),
            d(2, "source-2", true),
            d(3, "source-3", true),
        ],
    };
    let record = verify_post_purge(&report, &progress, &observed).expect("clean purge verifies");
    assert_eq!(record.format, POST_PURGE_FORMAT);
    assert_eq!(record.inventory_run_id, report.run_id);
    assert_eq!(record.applied, 3);
    assert_eq!(record.remaining_source_rows, 0);
    assert!(record.destination_intact);
    assert_eq!(
        record.destination_fingerprint,
        report.destination_fingerprint
    );
}

#[test]
fn post_purge_record_rejects_residual_source_rows() {
    let (report, plan) = seeded_report(2);
    let progress = full_progress(&plan);
    let clean_destination = vec![d(1, "source-1", true), d(2, "source-2", true)];
    for residual in [1_u64, 5] {
        let observed = PostPurgeObservation {
            remaining_source_rows: residual,
            destination: clean_destination.clone(),
        };
        assert!(
            verify_post_purge(&report, &progress, &observed).is_err(),
            "any residual source row must fail the absence predicate"
        );
    }
}

#[test]
fn post_purge_record_rejects_a_destination_that_lost_a_copy() {
    let (report, plan) = seeded_report(3);
    let progress = full_progress(&plan);

    let lost_content = PostPurgeObservation {
        remaining_source_rows: 0,
        destination: vec![d(1, "source-1", true), d(3, "source-3", true)],
    };
    assert!(
        verify_post_purge(&report, &progress, &lost_content).is_err(),
        "a destination that no longer holds a verified copy must fail"
    );

    let lost_vector = PostPurgeObservation {
        remaining_source_rows: 0,
        destination: vec![
            d(1, "source-1", true),
            d(2, "source-2", false),
            d(3, "source-3", true),
        ],
    };
    assert!(
        verify_post_purge(&report, &progress, &lost_vector).is_err(),
        "a destination that lost a vector must fail referential integrity"
    );
}

#[test]
fn post_purge_record_rejects_incomplete_or_foreign_progress() {
    let (report, plan) = seeded_report(2);
    let observed = PostPurgeObservation {
        remaining_source_rows: 0,
        destination: vec![d(1, "source-1", true), d(2, "source-2", true)],
    };

    let mut partial = PurgeProgress::new(&plan).expect("progress");
    partial
        .record_applied(&plan, &[1])
        .expect("first candidate");
    assert!(
        verify_post_purge(&report, &partial, &observed).is_err(),
        "an incomplete purge run must not produce a post-run record"
    );

    let other = PurgeProgress::new(&plan).expect("progress");
    assert!(
        verify_post_purge(&report, &other, &observed).is_err(),
        "a run that applied nothing must not produce a post-run record"
    );
}

#[test]
fn record_applied_rejects_unknown_duplicate_and_out_of_order_ids() {
    let (_report, plan) = seeded_report(3);
    let mut progress = PurgeProgress::new(&plan).expect("progress");

    assert!(
        progress.record_applied(&plan, &[99]).is_err(),
        "a candidate id that is not in the plan must be refused"
    );
    assert!(
        progress.record_applied(&plan, &[1, 2, 2]).is_err(),
        "a repeated id within one batch must be refused"
    );
    assert!(
        progress.record_applied(&plan, &[2]).is_err(),
        "skipping the next candidate must be refused on resume"
    );
    assert!(
        progress.record_applied(&plan, &[]).is_err(),
        "an empty batch must be refused"
    );

    progress
        .record_applied(&plan, &[1, 2])
        .expect("exact prefix");
    assert!(
        progress.record_applied(&plan, &[1]).is_err(),
        "re-applying an already-applied id must be refused, not double counted"
    );
    assert_eq!(progress.next_batch(8), vec![3]);
    progress
        .record_applied(&plan, &[3])
        .expect("final candidate");
    assert!(progress.is_complete());
    assert!(progress.next_batch(8).is_empty());
}

#[test]
fn progress_round_trips_so_an_interrupted_run_can_resume() {
    let (_report, plan) = seeded_report(4);
    let mut progress = PurgeProgress::new(&plan).expect("progress");
    let path = temp_path("progress");
    write_progress(&path, &progress).expect("write initial progress");
    assert_eq!(
        read_progress(&path).expect("read initial progress"),
        progress
    );

    progress
        .record_applied(&plan, &[1, 2])
        .expect("first batch");
    write_progress(&path, &progress).expect("atomically replace progress");
    let resumed = read_progress(&path).expect("read updated progress");
    assert_eq!(resumed, progress);
    assert_eq!(resumed.next_batch(2), vec![3, 4]);

    let mut foreign = resumed.clone();
    foreign.format = "atlas-remediation-purge-progress/v0".to_string();
    let foreign_path = temp_path("foreign-progress");
    std::fs::write(
        &foreign_path,
        serde_json::to_vec(&foreign).expect("serialize foreign record"),
    )
    .expect("write foreign record");
    assert!(
        read_progress(&foreign_path).is_err(),
        "a foreign progress format must be refused"
    );
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(&foreign_path);
}

proptest::proptest! {
    #[test]
    fn emitted_batches_partition_the_candidate_set_exactly(
        count in 1usize..24,
        batch_size in 1usize..8,
    ) {
        let (_report, plan) = seeded_report(count);
        let mut progress = PurgeProgress::new(&plan).expect("progress");
        let mut applied = Vec::new();
        while !progress.is_complete() {
            let batch = progress.next_batch(batch_size);
            prop_assert!(!batch.is_empty(), "a live run always has a next batch");
            progress.record_applied(&plan, &batch).expect("the next batch is the exact prefix");
            applied.extend(batch);
        }
        prop_assert_eq!(applied, plan.candidate_source_ids.clone());
        prop_assert_eq!(progress.applied_source_ids.len(), count);
    }
}
