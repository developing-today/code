//! Defensive offline-replay verification tests for `id_store::vfs_rows` (Refs #10255).
//!
//! Exercises all nine `BindingProblem` fail-closed rejections without mutating
//! index or derived presentations, snapshot-ID pinning against cross-snapshot
//! presentation hijacking, `PresentationTable` persistence round-trip and
//! latest-assertion-wins replay, incremental `project_row` vs. full
//! `project_rows` equivalence and 20-column JSON encoding, permutation-invariant
//! `projection_digest` with single-column tamper sensitivity, `prefix_successor`
//! and `in_prefix_range` Unicode surrogate/rollover boundaries, and `ReadScope`
//! pre-limit fail-closed isolation and deterministic ordering.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use serde_json::{Value as Json, json};

use id_core::canonical_cbor::Value;
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::location_ref::TypedLocator;
use id_core::vfs_location;

use id_store::location_index::{AccessClass, LocationIndex, LocationState};
use id_store::sidecar_snapshot::{SidecarBodyV1, SidecarEnvelopeV1, SnapshotId, encode_view};
use id_store::vfs_rows::{
    BindingProblem, Presentation, PresentationTable, ReadScope, VFS_METADATA_VIEW_KEY, VfsRow,
    in_prefix_range, prefix_successor, project_row, project_rows, projection_digest,
};

const PROFILE: HashProfile = HashProfile::RawBlake3_256;
const NAMESPACE: &str = "atlas";
const TENANT: &str = "tenant:r178-offline-replay";
const SIGNER: &str = "atlas-r178-signer";
const LOC_A: &str = "laptop/host-a/home/user/docs/alpha.txt";
const LOC_B: &str = "laptop/host-b/home/user/docs/beta.txt";

fn signing_key() -> SigningKey {
    SigningKey::from_bytes(&[17u8; 32])
}

fn cbor_text(value: &str) -> Value {
    Value::Text(value.to_owned())
}

fn content_id(seed: &[u8]) -> ContentId {
    ContentId::of_bytes(PROFILE, seed).expect("valid ContentId")
}

fn content_text(id: &ContentId) -> String {
    format!(
        "content/{}.{}",
        id.profile().token(),
        hex::encode(id.digest())
    )
}

#[derive(Clone)]
struct Spec {
    content: ContentId,
    locator: &'static str,
    class: &'static str,
    observed_at: u64,
}

fn assertion_cbor(spec: &Spec) -> Value {
    let mut entries: Vec<(&str, Value)> = vec![
        ("access_class", cbor_text(spec.class)),
        (
            "content_id",
            Value::Map(vec![
                (
                    cbor_text("digest"),
                    Value::Bytes(spec.content.digest().to_vec()),
                ),
                (
                    cbor_text("profile"),
                    cbor_text(spec.content.profile().token()),
                ),
            ]),
        ),
        ("locator", cbor_text(spec.locator)),
        ("namespace", cbor_text(NAMESPACE)),
        ("observed_at", Value::UInt(spec.observed_at)),
        ("signer", cbor_text(SIGNER)),
        ("tenant_scope", cbor_text(TENANT)),
    ];
    entries.sort_by(|x, y| x.0.len().cmp(&y.0.len()).then_with(|| x.0.cmp(y.0)));
    Value::Map(
        entries
            .into_iter()
            .map(|(k, v)| (cbor_text(k), v))
            .collect(),
    )
}

fn h1_record(spec: &Spec, extras: &Json) -> Json {
    let Json::Object(mut fields) = json!({
        "access_class": spec.class,
        "content_id": content_text(&spec.content),
        "locator": spec.locator,
        "namespace": NAMESPACE,
        "observed_at": spec.observed_at,
        "signer": SIGNER,
        "tenant_scope": TENANT,
    }) else {
        unreachable!()
    };
    if let Json::Object(map) = extras {
        for (k, v) in map {
            fields.insert(k.clone(), v.clone());
        }
    }
    json!({"schema_version": 1, "fields": fields, "extras": {}})
}

fn canonical_bytes(record: &Json) -> Value {
    Value::Bytes(vfs_location::canonical_json(record).into_bytes())
}

fn build_envelope(
    generation: u64,
    prev: Option<SnapshotId>,
    assertions: &[Spec],
    metadata: Option<Value>,
) -> SidecarEnvelopeV1 {
    let mut view = BTreeMap::new();
    view.insert(
        "locations".to_owned(),
        Value::Array(assertions.iter().map(assertion_cbor).collect()),
    );
    if let Some(meta) = metadata {
        view.insert(VFS_METADATA_VIEW_KEY.to_owned(), meta);
    }
    let payload = encode_view(&view).expect("encode_view");
    let body = SidecarBodyV1::for_payload(
        content_id(b"root-doc"),
        NAMESPACE.to_owned(),
        TENANT.to_owned(),
        generation,
        prev,
        1_700_000_000_000 + generation,
        "id.sidecar/v1".to_owned(),
        SIGNER.to_owned(),
        signing_key().verifying_key().to_bytes(),
        PROFILE,
        &payload,
    )
    .expect("SidecarBodyV1");
    SidecarEnvelopeV1::sign(body, payload, &signing_key()).expect("sign envelope")
}

fn make_row(
    namespace: &str,
    tenant_scope: &str,
    content_id_text: &str,
    locator: &str,
    display_path: Option<&str>,
    filename: Option<&str>,
    host: &str,
    access_class: AccessClass,
    state: LocationState,
) -> VfsRow {
    VfsRow {
        namespace: namespace.to_owned(),
        tenant_scope: tenant_scope.to_owned(),
        content_id: content_id_text.to_owned(),
        locator: locator.to_owned(),
        locator_type: "laptop".to_owned(),
        display_path: display_path.map(str::to_owned),
        filename: filename.map(str::to_owned),
        host: host.to_owned(),
        produced_by: None,
        archive_member: None,
        observed_at: 1_700_000_000_000,
        access_class,
        state,
        occurrence_ref: None,
        source_version_ref: None,
        signer: SIGNER.to_owned(),
        metadata_artifact_id: None,
        sidecar_ref: "content/raw-blake3-256.00".to_owned(),
        asserted_generation: 0,
        tombstone_ref: None,
    }
}

#[test]
fn offline_replay_all_nine_binding_problems_fail_closed_with_distinct_tokens() {
    let all_problems = [
        BindingProblem::NotAnArray,
        BindingProblem::NotBytes,
        BindingProblem::NotJson,
        BindingProblem::NotCanonical,
        BindingProblem::NotProjectable,
        BindingProblem::NoAssertion,
        BindingProblem::Ambiguous,
        BindingProblem::CoreMismatch,
        BindingProblem::DuplicateObject,
    ];
    let tokens: BTreeSet<&str> = all_problems.iter().map(|p| p.token()).collect();
    assert_eq!(tokens.len(), all_problems.len());

    let spec_a = Spec {
        content: content_id(b"alpha"),
        locator: LOC_A,
        class: "public",
        observed_at: 1_700_000_000_010,
    };
    let spec_b = Spec {
        content: content_id(b"beta"),
        locator: LOC_B,
        class: "public",
        observed_at: 1_700_000_000_020,
    };

    // 1. NotAnArray: vfs_metadata is an integer instead of an array.
    let mut table = PresentationTable::new();
    let env_not_array = build_envelope(0, None, &[spec_a.clone()], Some(Value::UInt(42)));
    let rep = table
        .apply_snapshot(&env_not_array)
        .expect("apply NotAnArray");
    assert_eq!(rep.len(), 1);
    assert_eq!(rep[0].index, None);
    assert_eq!(rep[0].problem, BindingProblem::NotAnArray);

    // 2. Mixed malformed array covering NotBytes, NotJson, NotCanonical, NotProjectable,
    // NoAssertion, CoreMismatch, and DuplicateObject (2 objects for spec_a).
    let valid_a = h1_record(&spec_a, &json!({"produced_by": "p1"}));
    let valid_a2 = h1_record(&spec_a, &json!({"produced_by": "p2"}));
    let non_canonical_bytes =
        Value::Bytes(format!("  {}  ", vfs_location::canonical_json(&valid_a)).into_bytes());
    let not_projectable = json!({"schema_version": 999, "fields": {}, "extras": {}});
    let absent_spec = Spec {
        content: content_id(b"absent"),
        locator: LOC_B,
        class: "public",
        observed_at: 1_700_000_000_030,
    };
    let mut mismatch_spec = spec_a.clone();
    mismatch_spec.observed_at += 999;

    let mixed = Value::Array(vec![
        cbor_text("not-bytes"),
        Value::Bytes(b"not valid json".to_vec()),
        non_canonical_bytes,
        canonical_bytes(&not_projectable),
        canonical_bytes(&h1_record(&absent_spec, &json!({}))),
        canonical_bytes(&h1_record(&mismatch_spec, &json!({}))),
        canonical_bytes(&valid_a),
        canonical_bytes(&valid_a2),
    ]);

    let mut index = LocationIndex::new(NAMESPACE, TENANT).expect("index");
    let mut table2 = PresentationTable::new();
    let env_mixed = build_envelope(0, None, &[spec_a.clone()], Some(mixed));
    index
        .apply_snapshot(&env_mixed, &ProfileDispatch::default())
        .expect("index apply");
    let reports = table2.apply_snapshot(&env_mixed).expect("table apply");
    let problems: Vec<(Option<usize>, BindingProblem)> =
        reports.iter().map(|r| (r.index, r.problem)).collect();
    assert_eq!(
        problems,
        vec![
            (Some(0), BindingProblem::NotBytes),
            (Some(1), BindingProblem::NotJson),
            (Some(2), BindingProblem::NotCanonical),
            (Some(3), BindingProblem::NotProjectable),
            (Some(4), BindingProblem::NoAssertion),
            (Some(5), BindingProblem::CoreMismatch),
            (Some(6), BindingProblem::DuplicateObject),
            (Some(7), BindingProblem::DuplicateObject),
        ]
    );
    // Because both objects for spec_a were disqualified, row falls back to derived presentation.
    let rows = project_rows(&index, &table2);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].metadata_artifact_id, None);
    assert_eq!(rows[0].produced_by, None);

    // 3. Ambiguous: two assertions with identical identity in one view + one object naming it.
    let mut view = BTreeMap::new();
    view.insert(
        "locations".to_owned(),
        Value::Array(vec![assertion_cbor(&spec_b), assertion_cbor(&spec_b)]),
    );
    view.insert(
        VFS_METADATA_VIEW_KEY.to_owned(),
        Value::Array(vec![canonical_bytes(&h1_record(
            &spec_b,
            &json!({"produced_by": "amb"}),
        ))]),
    );
    let snap_id = SnapshotId::from_content_id(content_id(b"amb-snap"));
    let mut table3 = PresentationTable::new();
    let amb_reports = table3
        .apply_view(snap_id, &view)
        .expect("apply_view ambiguous");
    assert_eq!(amb_reports.len(), 1);
    assert_eq!(amb_reports[0].problem, BindingProblem::Ambiguous);
}

#[test]
fn offline_replay_snapshot_id_pinning_blocks_cross_snapshot_presentation_hijack() {
    let spec = Spec {
        content: content_id(b"pinned-doc"),
        locator: LOC_A,
        class: "public",
        observed_at: 1_700_000_000_100,
    };
    let env = build_envelope(0, None, &[spec.clone()], None);
    let mut index = LocationIndex::new(NAMESPACE, TENANT).expect("index");
    index
        .apply_snapshot(&env, &ProfileDispatch::default())
        .expect("apply_snapshot");

    // Inject a presentation claiming to belong to a DIFFERENT snapshot_id.
    let rogue_snap = SnapshotId::from_content_id(content_id(b"rogue-snapshot"));
    let mut table = PresentationTable::new();
    table.restore(
        content_text(&spec.content),
        spec.locator.to_owned(),
        Presentation {
            snapshot_id: rogue_snap,
            display_path: Some("/hijacked/path".to_owned()),
            filename: Some("hijacked.exe".to_owned()),
            host: "evil-host".to_owned(),
            produced_by: Some("rogue-producer".to_owned()),
            archive_member: None,
            metadata_artifact_id: Some("sha256:deadbeef".to_owned()),
        },
    );

    let rows = project_rows(&index, &table);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].metadata_artifact_id, None);
    assert_eq!(rows[0].produced_by, None);
    assert_ne!(rows[0].host, "evil-host");
    assert_ne!(rows[0].display_path.as_deref(), Some("/hijacked/path"));
}

#[test]
fn offline_replay_presentation_table_persistence_roundtrip_and_latest_wins() {
    let spec = Spec {
        content: content_id(b"evolving"),
        locator: LOC_A,
        class: "scope",
        observed_at: 1_700_000_000_200,
    };
    let obj0 = h1_record(&spec, &json!({"produced_by": "ingester-v1"}));
    let env0 = build_envelope(
        0,
        None,
        &[spec.clone()],
        Some(Value::Array(vec![canonical_bytes(&obj0)])),
    );
    let snap0 = env0.snapshot_id().expect("snap0");

    let mut index = LocationIndex::new(NAMESPACE, TENANT).expect("index");
    let mut table = PresentationTable::new();
    index
        .apply_snapshot(&env0, &ProfileDispatch::default())
        .expect("index 0");
    let rep0 = table.apply_snapshot(&env0).expect("table 0");
    assert!(rep0.is_empty());
    assert_eq!(table.len(), 1);
    assert!(!table.is_empty());

    // Round-trip PresentationTable via entries() -> restore().
    let mut restored = PresentationTable::new();
    for ((cid, loc), pres) in table.entries() {
        restored.restore(cid.clone(), loc.clone(), pres.clone());
    }
    assert_eq!(restored, table);
    assert_eq!(
        projection_digest(&project_rows(&index, &restored)),
        projection_digest(&project_rows(&index, &table))
    );

    // Snapshot 1 re-asserts the same location WITHOUT vfs_metadata: latest assertion wins
    // and replaces produced_by with None.
    let spec1 = Spec {
        observed_at: 1_700_000_000_300,
        ..spec
    };
    let env1 = build_envelope(1, Some(snap0), &[spec1], None);
    index
        .apply_snapshot(&env1, &ProfileDispatch::default())
        .expect("index 1");
    table.apply_snapshot(&env1).expect("table 1");

    let rows = project_rows(&index, &table);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].produced_by, None);
    assert_eq!(rows[0].metadata_artifact_id, None);
    assert_eq!(rows[0].asserted_generation, 1);
}

#[test]
fn offline_replay_incremental_project_row_matches_full_project_rows_and_twenty_column_json() {
    let spec_a = Spec {
        content: content_id(b"inc-a"),
        locator: LOC_A,
        class: "public",
        observed_at: 1_700_000_000_400,
    };
    let spec_b = Spec {
        content: content_id(b"inc-b"),
        locator: LOC_B,
        class: "scope",
        observed_at: 1_700_000_000_401,
    };
    let env = build_envelope(0, None, &[spec_a.clone(), spec_b.clone()], None);
    let mut index = LocationIndex::new(NAMESPACE, TENANT).expect("index");
    let mut table = PresentationTable::new();
    index
        .apply_snapshot(&env, &ProfileDispatch::default())
        .expect("index");
    table.apply_snapshot(&env).expect("table");

    let all_rows = project_rows(&index, &table);
    assert_eq!(all_rows.len(), 2);

    let loc_a = TypedLocator::parse_tagged(LOC_A).expect("parse LOC_A");
    let loc_b = TypedLocator::parse_tagged(LOC_B).expect("parse LOC_B");
    let row_a = project_row(&index, &table, &spec_a.content, &loc_a).expect("row_a");
    let row_b = project_row(&index, &table, &spec_b.content, &loc_b).expect("row_b");
    assert!(all_rows.contains(&row_a));
    assert!(all_rows.contains(&row_b));
    assert!(project_row(&index, &table, &content_id(b"missing"), &loc_a).is_none());

    // Verify all 20 §3 columns are present in VfsRow::to_json() with null for absent optionals.
    let obj = row_a.to_json();
    let map = obj.as_object().expect("row JSON object");
    assert_eq!(map.len(), 20);
    assert_eq!(map.get("tombstone_ref"), Some(&Json::Null));
    assert_eq!(map.get("metadata_artifact_id"), Some(&Json::Null));
}

#[test]
fn offline_replay_projection_digest_is_permutation_invariant_and_tamper_sensitive() {
    let r1 = make_row(
        NAMESPACE,
        TENANT,
        "content/raw-blake3-256.01",
        LOC_A,
        Some("/docs/alpha.txt"),
        Some("alpha.txt"),
        "host-a",
        AccessClass::Public,
        LocationState::Fresh,
    );
    let r2 = make_row(
        NAMESPACE,
        TENANT,
        "content/raw-blake3-256.02",
        LOC_B,
        Some("/docs/beta.txt"),
        Some("beta.txt"),
        "host-b",
        AccessClass::Scope,
        LocationState::Stale,
    );

    let sum_ab = projection_digest(&[r1.clone(), r2.clone()]);
    let sum_ba = projection_digest(&[r2.clone(), r1.clone()]);
    assert_eq!(sum_ab, sum_ba);
    assert_eq!(sum_ab.rows, 2);
    assert!(sum_ab.digest.starts_with("sha256:"));
    assert_eq!(sum_ab.digest.len(), "sha256:".len() + 64);

    // Mutating a single column changes the digest.
    let mut tampered = r2;
    tampered.observed_at += 1;
    let sum_tampered = projection_digest(&[r1, tampered]);
    assert_ne!(sum_ab.digest, sum_tampered.digest);
}

#[test]
fn offline_replay_prefix_successor_and_in_prefix_range_unicode_and_sql_wildcard_boundaries() {
    assert_eq!(prefix_successor(""), None);
    assert!(in_prefix_range("", ""));
    assert!(in_prefix_range("/any/path", ""));

    // Surrogate block skip: U+D7FF -> U+E000.
    assert_eq!(prefix_successor("\u{D7FF}"), Some("\u{E000}".to_owned()));
    assert!(in_prefix_range("\u{D7FF}tail", "\u{D7FF}"));
    assert!(!in_prefix_range("\u{E000}tail", "\u{D7FF}"));

    // U+10FFFF rollover and all-max exhaustion.
    assert_eq!(prefix_successor("a\u{10FFFF}"), Some("b".to_owned()));
    assert_eq!(prefix_successor("\u{10FFFF}\u{10FFFF}"), None);
    assert!(in_prefix_range("a\u{10FFFF}z", "a\u{10FFFF}"));
    assert!(!in_prefix_range("b", "a\u{10FFFF}"));

    // Byte-exact comparison: SQL wildcards % and _ are literal, and case is exact.
    for (path, prefix) in [
        ("/a%b/file", "/a%"),
        ("/aXb/file", "/a%"),
        ("/a_b/file", "/a_"),
        ("/aXb/file", "/a_"),
        ("/Docs/file", "/docs/"),
        ("/docs/file", "/docs/"),
    ] {
        assert_eq!(
            in_prefix_range(path, prefix),
            path.starts_with(prefix),
            "path={path:?} prefix={prefix:?}"
        );
    }
}

#[test]
fn offline_replay_read_scope_filters_before_limit_and_isolates_deleted_and_foreign_rows() {
    let scope = ReadScope {
        namespace: NAMESPACE,
        tenant_scope: TENANT,
        visible: &[AccessClass::Public],
    };

    // Three inaccessible/deleted rows that sort BEFORE the two readable rows!
    let rows = vec![
        make_row(
            "other-ns",
            TENANT,
            "c0",
            "l0",
            Some("/dir/00_foreign_ns"),
            Some("shared.txt"),
            "host-a",
            AccessClass::Public,
            LocationState::Fresh,
        ),
        make_row(
            NAMESPACE,
            "tenant:other",
            "c1",
            "l1",
            Some("/dir/01_foreign_tenant"),
            Some("shared.txt"),
            "host-a",
            AccessClass::Public,
            LocationState::Fresh,
        ),
        make_row(
            NAMESPACE,
            TENANT,
            "c2",
            "l2",
            Some("/dir/02_hidden_class"),
            Some("shared.txt"),
            "host-a",
            AccessClass::Scope,
            LocationState::Fresh,
        ),
        make_row(
            NAMESPACE,
            TENANT,
            "c3",
            "l3",
            Some("/dir/03_deleted"),
            Some("shared.txt"),
            "host-a",
            AccessClass::Public,
            LocationState::Deleted,
        ),
        make_row(
            NAMESPACE,
            TENANT,
            "c4",
            "l4",
            None,
            None,
            "host-a",
            AccessClass::Public,
            LocationState::Fresh,
        ),
        make_row(
            NAMESPACE,
            TENANT,
            "c5",
            "l5",
            Some("/dir/10_visible_a"),
            Some("shared.txt"),
            "host-a",
            AccessClass::Public,
            LocationState::Fresh,
        ),
        make_row(
            NAMESPACE,
            TENANT,
            "c6",
            "l6",
            Some("/dir/20_visible_b"),
            Some("shared.txt"),
            "host-a",
            AccessClass::Public,
            LocationState::Stale,
        ),
    ];

    // Pre-limit filtering: limit=2 must return BOTH visible rows, never consumed by hidden/deleted rows.
    let prefixed = scope.by_path_prefix(&rows, "/dir/", 2);
    let ids: Vec<&str> = prefixed.iter().map(|r| r.content_id.as_str()).collect();
    assert_eq!(ids, vec!["c5", "c6"]);

    // display_path == None is excluded even for empty prefix.
    let all_prefixed = scope.by_path_prefix(&rows, "", 10);
    assert_eq!(all_prefixed.len(), 2);

    // by_filename and by_host enforce the exact same ReadScope filter.
    let by_name: Vec<&str> = scope
        .by_filename(&rows, "shared.txt")
        .iter()
        .map(|r| r.content_id.as_str())
        .collect();
    assert_eq!(by_name, vec!["c5", "c6"]);

    let by_host: Vec<&str> = scope
        .by_host(&rows, "host-a")
        .iter()
        .map(|r| r.content_id.as_str())
        .collect();
    assert_eq!(by_host, vec!["c4", "c5", "c6"]);

    assert!(scope.by_content(&rows, "c3").is_empty());
    assert_eq!(scope.by_content(&rows, "c5").len(), 1);
}

#[test]
fn offline_replay_read_scope_sorting_tie_breakers_and_zero_limit() {
    let scope = ReadScope {
        namespace: NAMESPACE,
        tenant_scope: TENANT,
        visible: &[AccessClass::Public],
    };

    let rows = vec![
        make_row(
            NAMESPACE,
            TENANT,
            "cid-b",
            "loc-2",
            Some("/same/path"),
            Some("f"),
            "h",
            AccessClass::Public,
            LocationState::Fresh,
        ),
        make_row(
            NAMESPACE,
            TENANT,
            "cid-a",
            "loc-2",
            Some("/same/path"),
            Some("f"),
            "h",
            AccessClass::Public,
            LocationState::Fresh,
        ),
        make_row(
            NAMESPACE,
            TENANT,
            "cid-a",
            "loc-1",
            Some("/same/path"),
            Some("f"),
            "h",
            AccessClass::Public,
            LocationState::Fresh,
        ),
        make_row(
            NAMESPACE,
            TENANT,
            "cid-z",
            "loc-0",
            Some("/aaa/first"),
            Some("f"),
            "h",
            AccessClass::Public,
            LocationState::Fresh,
        ),
    ];

    assert!(scope.by_path_prefix(&rows, "/", 0).is_empty());

    // by_path_prefix orders by (display_path, content_id, locator).
    let path_order: Vec<(&str, &str)> = scope
        .by_path_prefix(&rows, "/", 10)
        .iter()
        .map(|r| (r.content_id.as_str(), r.locator.as_str()))
        .collect();
    assert_eq!(
        path_order,
        vec![
            ("cid-z", "loc-0"),
            ("cid-a", "loc-1"),
            ("cid-a", "loc-2"),
            ("cid-b", "loc-2"),
        ]
    );

    // by_filename orders by primary_key (namespace, tenant_scope, content_id, locator).
    let pk_order: Vec<(&str, &str)> = scope
        .by_filename(&rows, "f")
        .iter()
        .map(|r| (r.content_id.as_str(), r.locator.as_str()))
        .collect();
    assert_eq!(
        pk_order,
        vec![
            ("cid-a", "loc-1"),
            ("cid-a", "loc-2"),
            ("cid-b", "loc-2"),
            ("cid-z", "loc-0"),
        ]
    );
}
