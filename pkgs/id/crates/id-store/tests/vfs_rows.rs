//! The `vfs_locations` projection (#18488, first slice; design H2
//! #14178 §2 and §3).
//!
//! Oracle: **example + property**. A scope walk shaped like the
//! design's §6 paper check (three snapshots, then delete, delete and
//! stale tombstones) is folded into the real `LocationIndex`, and
//! every row is checked column by column against values written out
//! here by hand. Binding rejections each leave the rows exactly as
//! the same view without the object would. The path-prefix range is
//! checked against `str::starts_with` for generated strings that use
//! `%`, `_`, mixed case and code points at the edges of the range.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use proptest::prelude::*;
use serde_json::{Value as Json, json};

use id_core::canonical_cbor::Value;
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::location_ref::TypedLocator;
use id_core::vfs_location;

use id_store::location_index::{
    AccessClass, LocationAssertion, LocationIndex, LocationState, LocationTombstoneV1,
    TOMBSTONE_DOMAIN, TombstoneBodyV1, TombstoneKind,
};
use id_store::sidecar_snapshot::{SidecarBodyV1, SidecarEnvelopeV1, SnapshotId, encode_view};
use id_store::vfs_rows::{
    BindingProblem, PresentationTable, ReadScope, VfsRow, core_record, in_prefix_range,
    prefix_successor, project_rows, projection_digest,
};

const PROFILE: HashProfile = HashProfile::RawBlake3_256;
const NAMESPACE: &str = "atlas";
const TENANT: &str = "tenant:atlas-home";
const SIGNER: &str = "atlas-ingest";
const NONE: [&VfsRow; 0] = [];

const LAPTOP_PHOTOS: &str = "laptop/atlas-01/home/user/photos/geordi.png";
const LAPTOP_OTHER: &str = "laptop/atlas-01/home/user/photos/other.png";
const LAPTOP_INCOMING: &str = "laptop/atlas-02/home/user/incoming/geordi.png";
const LAPTOP_MOVED: &str = "laptop/atlas-02/home/user/photos/incoming/geordi.png";
const R2_UPLOAD: &str = "r2/acct/bucket/uploads/2026/geordi.png";
const R2_TAR: &str = "r2/acct/bucket/archives/2026-11.tar";
const DRIVE: &str = "drive/acct/file-9/https://drive.example/9";

fn key() -> SigningKey {
    SigningKey::from_bytes(&[7u8; 32])
}

fn text(value: &str) -> Value {
    Value::Text(value.to_owned())
}

fn geordi() -> ContentId {
    ContentId::of_bytes(PROFILE, b"geordi.png").unwrap()
}

fn other() -> ContentId {
    ContentId::of_bytes(PROFILE, b"other.png").unwrap()
}

/// The content id text form, written out independently of the
/// module.
fn content_text(id: &ContentId) -> String {
    format!(
        "content/{}.{}",
        id.profile().token(),
        hex::encode(id.digest())
    )
}

/// One assertion as the test intends it.
#[derive(Debug, Clone)]
struct A {
    content: ContentId,
    locator: &'static str,
    class: &'static str,
    observed_at: u64,
}

const fn a(content: ContentId, locator: &'static str, class: &'static str, observed_at: u64) -> A {
    A {
        content,
        locator,
        class,
        observed_at,
    }
}

fn assertion_value(a: &A) -> Value {
    let mut entries: Vec<(&str, Value)> = vec![
        ("access_class", text(a.class)),
        (
            "content_id",
            Value::Map(vec![
                (text("digest"), Value::Bytes(a.content.digest().to_vec())),
                (text("profile"), text(a.content.profile().token())),
            ]),
        ),
        ("locator", text(a.locator)),
        ("namespace", text(NAMESPACE)),
        ("observed_at", Value::UInt(a.observed_at)),
        ("signer", text(SIGNER)),
        ("tenant_scope", text(TENANT)),
    ];
    entries.sort_by(|x, y| x.0.len().cmp(&y.0.len()).then_with(|| x.0.cmp(y.0)));
    Value::Map(entries.into_iter().map(|(k, v)| (text(k), v)).collect())
}

/// The H1 core fields of an assertion, written out by hand.
fn core_fields(a: &A) -> serde_json::Map<String, Json> {
    let Json::Object(fields) = json!({
        "access_class": a.class,
        "content_id": content_text(&a.content),
        "locator": a.locator,
        "namespace": NAMESPACE,
        "observed_at": a.observed_at,
        "signer": SIGNER,
        "tenant_scope": TENANT,
    }) else {
        unreachable!()
    };
    fields
}

/// An H1 object for `a` with `presentation` added to its fields, as
/// canonical JSON bytes.
fn object(a: &A, presentation: &Json) -> (Value, String) {
    let mut fields = core_fields(a);
    if let Json::Object(extra) = presentation {
        for (key, value) in extra {
            fields.insert(key.clone(), value.clone());
        }
    }
    let record = json!({"schema_version": 1, "fields": fields, "extras": {}});
    let bytes = vfs_location::canonical_json(&record).into_bytes();
    (Value::Bytes(bytes), vfs_location::artifact_id(&record))
}

/// One scope being folded: the index, the presentation table, and
/// the chain head.
struct Walk {
    index: LocationIndex,
    table: PresentationTable,
    head: Option<SnapshotId>,
    next_generation: u64,
    snapshots: Vec<SnapshotId>,
}

impl Walk {
    fn new() -> Self {
        Self {
            index: LocationIndex::new(NAMESPACE, TENANT).unwrap(),
            table: PresentationTable::new(),
            head: None,
            next_generation: 0,
            snapshots: Vec::new(),
        }
    }

    fn envelope(&self, assertions: &[A], metadata: Option<Value>) -> SidecarEnvelopeV1 {
        let mut view = BTreeMap::new();
        view.insert(
            "locations".to_owned(),
            Value::Array(assertions.iter().map(assertion_value).collect()),
        );
        if let Some(metadata) = metadata {
            view.insert("vfs_metadata".to_owned(), metadata);
        }
        let payload = encode_view(&view).unwrap();
        let body = SidecarBodyV1::for_payload(
            geordi(),
            NAMESPACE.to_owned(),
            TENANT.to_owned(),
            self.next_generation,
            self.head,
            1_700_000_000_000 + self.next_generation,
            "id.sidecar/v1".to_owned(),
            SIGNER.to_owned(),
            key().verifying_key().to_bytes(),
            PROFILE,
            &payload,
        )
        .unwrap();
        SidecarEnvelopeV1::sign(body, payload, &key()).unwrap()
    }

    /// Folds one snapshot into both the index and the table.
    fn snapshot(
        &mut self,
        assertions: &[A],
        metadata: Option<Value>,
    ) -> Vec<id_store::vfs_rows::BindingReport> {
        let envelope = self.envelope(assertions, metadata);
        self.index
            .apply_snapshot(&envelope, &ProfileDispatch::default())
            .unwrap();
        let reports = self.table.apply_snapshot(&envelope).unwrap();
        let id = envelope.snapshot_id().unwrap();
        self.head = Some(id);
        self.snapshots.push(id);
        self.next_generation += 1;
        reports
    }

    fn tombstone(
        &mut self,
        sequence: u64,
        kind: TombstoneKind,
        target: ContentId,
        locator: &str,
    ) -> String {
        let body = TombstoneBodyV1 {
            basis_generation: self.next_generation - 1,
            content_id: target,
            domain_context: TOMBSTONE_DOMAIN.to_owned(),
            kind,
            locator: TypedLocator::parse_tagged(locator).unwrap(),
            namespace_id: NAMESPACE.to_owned(),
            observed_at: 5_000 + sequence,
            sequence,
            signer_id: SIGNER.to_owned(),
            key: key().verifying_key().to_bytes(),
            suite: "ed25519".to_owned(),
            tenant_scope: TENANT.to_owned(),
        };
        let tombstone = LocationTombstoneV1::sign(body, &key()).unwrap();
        self.index.apply_tombstone(&tombstone).unwrap();
        tombstone.tombstone_id().unwrap().content_id().to_string()
    }

    fn rows(&self) -> Vec<VfsRow> {
        project_rows(&self.index, &self.table)
    }
}

fn row<'r>(rows: &'r [VfsRow], content: &ContentId, locator: &str) -> &'r VfsRow {
    let content = content_text(content);
    rows.iter()
        .find(|row| row.content_id == content && row.locator == locator)
        .unwrap_or_else(|| panic!("no row for {locator}"))
}

fn snapshot_text(id: &SnapshotId) -> String {
    id.content_id().to_string()
}

/// The six assertions of the walk's first snapshot, at one
/// observation time.
fn genesis(at: u64) -> Vec<A> {
    vec![
        a(geordi(), LAPTOP_PHOTOS, "scope", at),
        a(geordi(), LAPTOP_INCOMING, "scope", at),
        a(geordi(), R2_UPLOAD, "public", at),
        a(geordi(), R2_TAR, "scope", at),
        a(geordi(), DRIVE, "stored_unverified", at),
        a(other(), LAPTOP_OTHER, "scope", at),
    ]
}

fn tar_object(assertion: &A) -> (Value, String) {
    object(
        assertion,
        &json!({"archive_member": {"path": "photos/geordi.png", "offset": 512, "length": 2048}}),
    )
}

#[test]
fn scope_walk_projects_every_column() {
    let mut walk = Walk::new();

    // S0: the six locations; the tar location carries its member.
    let s0 = genesis(1_000);
    let (tar0, tar0_id) = tar_object(&s0[3]);
    assert_eq!(walk.snapshot(&s0, Some(Value::Array(vec![tar0]))), []);
    let rows = walk.rows();
    assert_eq!(rows.len(), 6);
    let drive = row(&rows, &geordi(), DRIVE);
    assert_eq!(drive.state, LocationState::Unverified);
    assert_eq!(drive.display_path, None);
    assert_eq!(drive.filename, None);
    assert_eq!(drive.host, "drive:acct");
    assert_eq!(drive.locator_type, "drive");
    let tar = row(&rows, &geordi(), R2_TAR);
    assert_eq!(
        tar.display_path.as_deref(),
        Some("/archives/2026-11.tar!/photos/geordi.png")
    );
    assert_eq!(tar.filename.as_deref(), Some("geordi.png"));
    assert_eq!(
        tar.archive_member.as_deref(),
        Some(r#"{"length":2048,"offset":512,"path":"photos/geordi.png"}"#)
    );
    assert_eq!(tar.metadata_artifact_id.as_deref(), Some(tar0_id.as_str()));
    let summary_s0 = projection_digest(&rows);

    // S1: all six again; the r2 upload is renamed by its object.
    let s1 = genesis(2_000);
    let (tar1, tar1_id) = tar_object(&s1[3]);
    let (rename, rename_id) = object(
        &s1[2],
        &json!({"display_path": "/uploads/2026/geordi-portrait.png", "produced_by": "atlas-uploader"}),
    );
    assert_eq!(
        walk.snapshot(&s1, Some(Value::Array(vec![rename, tar1]))),
        []
    );

    // S2: incoming replaced by its moved location; S2 carries no
    // object for the r2 upload, so its presentation is derived again.
    let mut s2 = genesis(3_000);
    s2[1] = a(geordi(), LAPTOP_MOVED, "scope", 3_000);
    let (tar2, tar2_id) = tar_object(&s2[3]);
    assert_eq!(walk.snapshot(&s2, Some(Value::Array(vec![tar2]))), []);

    let rows = walk.rows();
    assert_eq!(rows.len(), 7);
    let s1_text = snapshot_text(&walk.snapshots[1]);
    let s2_text = snapshot_text(&walk.snapshots[2]);
    let incoming = row(&rows, &geordi(), LAPTOP_INCOMING);
    assert_eq!(incoming.state, LocationState::Fresh);
    assert_eq!(incoming.sidecar_ref, s1_text);
    assert_eq!(incoming.asserted_generation, 1);
    let upload = row(&rows, &geordi(), R2_UPLOAD);
    assert_eq!(upload.sidecar_ref, s2_text);
    assert_eq!(
        upload.display_path.as_deref(),
        Some("/uploads/2026/geordi.png")
    );
    assert_eq!(upload.metadata_artifact_id, None);
    assert_eq!(upload.produced_by, None);
    assert_ne!(rename_id, tar1_id);
    assert_eq!(
        row(&rows, &geordi(), R2_TAR)
            .metadata_artifact_id
            .as_deref(),
        Some(tar2_id.as_str())
    );

    // T0, T1, T2: delete incoming, delete drive, stale tar.
    let t0 = walk.tombstone(0, TombstoneKind::Delete, geordi(), LAPTOP_INCOMING);
    walk.tombstone(1, TombstoneKind::Delete, geordi(), DRIVE);
    walk.tombstone(2, TombstoneKind::Stale, geordi(), R2_TAR);

    let rows = walk.rows();
    assert_eq!(rows.len(), 7, "deleted rows stay in the projection");
    let incoming = row(&rows, &geordi(), LAPTOP_INCOMING);
    assert_eq!(incoming.state, LocationState::Deleted);
    assert_eq!(incoming.tombstone_ref.as_deref(), Some(t0.as_str()));
    assert_eq!(incoming.observed_at, 5_000);
    assert_eq!(
        incoming.display_path.as_deref(),
        Some("/home/user/incoming/geordi.png"),
        "tombstones never change presentation"
    );
    assert_eq!(row(&rows, &geordi(), DRIVE).state, LocationState::Deleted);
    let tar = row(&rows, &geordi(), R2_TAR);
    assert_eq!(tar.state, LocationState::Stale);
    assert_eq!(tar.metadata_artifact_id.as_deref(), Some(tar2_id.as_str()));

    let moved = row(&rows, &geordi(), LAPTOP_MOVED);
    let expected = json!({
        "namespace": NAMESPACE,
        "tenant_scope": TENANT,
        "content_id": content_text(&geordi()),
        "locator": LAPTOP_MOVED,
        "locator_type": "laptop",
        "display_path": "/home/user/photos/incoming/geordi.png",
        "filename": "geordi.png",
        "host": "atlas-02",
        "produced_by": null,
        "archive_member": null,
        "observed_at": 3_000,
        "access_class": "scope",
        "state": "fresh",
        "occurrence_ref": null,
        "source_version_ref": null,
        "signer": SIGNER,
        "metadata_artifact_id": null,
        "sidecar_ref": s2_text,
        "asserted_generation": 2,
        "tombstone_ref": null,
    });
    assert_eq!(moved.to_json(), expected);

    // Rows come sorted by primary key, and the digest moved with the
    // fold.
    let mut sorted = rows.clone();
    sorted.sort_by(|x, y| x.primary_key().cmp(&y.primary_key()));
    assert_eq!(rows, sorted);
    assert_ne!(projection_digest(&rows), summary_s0);

    // The §6 lookups, as a caller who sees every class.
    let all = [
        AccessClass::Public,
        AccessClass::Scope,
        AccessClass::StoredUnverified,
    ];
    let reader = ReadScope {
        namespace: NAMESPACE,
        tenant_scope: TENANT,
        visible: &all,
    };
    let locators = |found: Vec<&VfsRow>| -> Vec<String> {
        found.into_iter().map(|row| row.locator.clone()).collect()
    };
    assert_eq!(
        locators(reader.by_content(&rows, &content_text(&geordi()))),
        sorted_strings(&[LAPTOP_MOVED, LAPTOP_PHOTOS, R2_TAR, R2_UPLOAD])
    );
    assert_eq!(
        locators(reader.by_filename(&rows, "geordi.png")),
        sorted_strings(&[LAPTOP_MOVED, LAPTOP_PHOTOS, R2_TAR, R2_UPLOAD])
    );
    assert_eq!(
        locators(reader.by_path_prefix(&rows, "/home/user/photos/", 10)),
        vec![
            LAPTOP_PHOTOS.to_owned(),
            LAPTOP_MOVED.to_owned(),
            LAPTOP_OTHER.to_owned()
        ]
    );
    assert_eq!(
        locators(reader.by_host(&rows, "atlas-01")),
        locators(sorted_rows(&rows, &[LAPTOP_OTHER, LAPTOP_PHOTOS]))
    );
    assert_eq!(
        reader.by_path_prefix(&rows, "/home/user/photos/", 1).len(),
        1
    );
}

fn sorted_strings(items: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = items.iter().map(|item| (*item).to_owned()).collect();
    out.sort();
    out
}

/// Rows with these locators, in primary-key order.
fn sorted_rows<'r>(rows: &'r [VfsRow], locators: &[&str]) -> Vec<&'r VfsRow> {
    rows.iter()
        .filter(|row| locators.contains(&row.locator.as_str()))
        .collect()
}

#[test]
fn derived_presentation_is_the_core_only_h1_projection() {
    let mut walk = Walk::new();
    let assertions = genesis(1_000);
    walk.snapshot(&assertions, None);
    let rows = walk.rows();
    for test in &assertions {
        let assertion = LocationAssertion::from_value(&assertion_value(test)).unwrap();
        let record = core_record(&assertion);
        assert_eq!(record["fields"], Json::Object(core_fields(test)));
        let view = vfs_location::project(&record).view.unwrap();
        let found = row(&rows, &test.content, test.locator);
        assert_eq!(found.display_path, view.display_path);
        assert_eq!(found.filename, view.filename);
        assert_eq!(Some(found.host.clone()), view.host);
        assert_eq!(found.metadata_artifact_id, None);
    }
}

#[test]
fn bad_objects_are_reported_and_change_no_row() {
    let assertions = vec![
        a(geordi(), LAPTOP_PHOTOS, "scope", 1_000),
        a(geordi(), R2_UPLOAD, "public", 1_000),
        a(other(), LAPTOP_OTHER, "scope", 1_000),
        a(other(), LAPTOP_OTHER, "scope", 1_000),
    ];
    let mut plain = Walk::new();
    plain.snapshot(&assertions, None);
    let expected = plain.rows();

    let rename = json!({"display_path": "/elsewhere.png"});
    let mut later = assertions[0].clone();
    later.observed_at = 1_001;
    let (mismatch, _) = object(&later, &rename);
    let (orphan, _) = object(&a(geordi(), LAPTOP_MOVED, "scope", 1_000), &rename);
    let (ambiguous, _) = object(&assertions[2], &rename);
    let (twin_a, _) = object(&assertions[1], &rename);
    let (twin_b, _) = object(&assertions[1], &json!({"produced_by": "someone"}));
    let (Value::Bytes(canonical), _) = object(&assertions[0], &rename) else {
        unreachable!()
    };
    let mut spaced = b" ".to_vec();
    spaced.extend_from_slice(&canonical);
    let unprojectable = json!({"schema_version": 2, "fields": {}, "extras": {}});

    let metadata = Value::Array(vec![
        mismatch,
        orphan,
        ambiguous,
        twin_a,
        twin_b,
        Value::Bytes(spaced),
        text("not bytes"),
        Value::Bytes(b"[1, 2".to_vec()),
        Value::Bytes(vfs_location::canonical_json(&unprojectable).into_bytes()),
    ]);
    let mut walk = Walk::new();
    let reports = walk.snapshot(&assertions, Some(metadata));
    let problems: Vec<(Option<usize>, BindingProblem)> = reports
        .iter()
        .map(|report| (report.index, report.problem))
        .collect();
    assert_eq!(
        problems,
        vec![
            (Some(0), BindingProblem::CoreMismatch),
            (Some(1), BindingProblem::NoAssertion),
            (Some(2), BindingProblem::Ambiguous),
            (Some(3), BindingProblem::DuplicateObject),
            (Some(4), BindingProblem::DuplicateObject),
            (Some(5), BindingProblem::NotCanonical),
            (Some(6), BindingProblem::NotBytes),
            (Some(7), BindingProblem::NotJson),
            (Some(8), BindingProblem::NotProjectable),
        ]
    );
    assert_eq!(strip_refs(walk.rows()), strip_refs(expected));

    let mut walk = Walk::new();
    let reports = walk.snapshot(&assertions, Some(text("not an array")));
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].problem, BindingProblem::NotAnArray);
    assert_eq!(reports[0].index, None);
}

/// Rows without the snapshot references, which differ between two
/// walks whose views differ only in `vfs_metadata`.
fn strip_refs(rows: Vec<VfsRow>) -> Vec<VfsRow> {
    rows.into_iter()
        .map(|mut row| {
            row.sidecar_ref = String::new();
            row
        })
        .collect()
}

#[test]
fn tombstone_only_entries_have_no_row() {
    let mut walk = Walk::new();
    walk.snapshot(&[a(geordi(), LAPTOP_PHOTOS, "scope", 1_000)], None);
    walk.tombstone(0, TombstoneKind::Delete, other(), LAPTOP_OTHER);
    assert_eq!(walk.index.len(), 2);
    let rows = walk.rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].locator, LAPTOP_PHOTOS);
}

#[test]
fn presentation_from_an_unfolded_snapshot_is_never_used() {
    let mut walk = Walk::new();
    let assertions = [a(geordi(), R2_UPLOAD, "public", 1_000)];
    walk.snapshot(&assertions, None);
    // A view the index never folded tries to rename the location.
    let (rename, _) = object(&assertions[0], &json!({"display_path": "/stolen.png"}));
    let stray = walk.envelope(&assertions, Some(Value::Array(vec![rename])));
    walk.table.apply_snapshot(&stray).unwrap();
    let rows = walk.rows();
    assert_eq!(
        rows[0].display_path.as_deref(),
        Some("/uploads/2026/geordi.png")
    );
    assert_eq!(rows[0].metadata_artifact_id, None);
}

#[test]
fn digest_is_order_free_and_covers_every_column() {
    let mut walk = Walk::new();
    walk.snapshot(&genesis(1_000), None);
    let rows = walk.rows();
    let summary = projection_digest(&rows);
    assert_eq!(summary.rows, 6);

    let mut reversed = rows.clone();
    reversed.reverse();
    assert_eq!(projection_digest(&reversed), summary);

    let array = Json::Array(rows.iter().map(VfsRow::to_json).collect());
    assert_eq!(summary.digest, vfs_location::artifact_id(&array));
    assert!(summary.digest.starts_with("sha256:"));

    let mut changed = rows;
    changed[0].produced_by = Some("x".to_owned());
    assert_ne!(projection_digest(&changed), summary);
}

#[test]
fn reads_are_scoped_and_class_filtered() {
    let mut walk = Walk::new();
    walk.snapshot(&genesis(1_000), None);
    let rows = walk.rows();

    let everything = [
        AccessClass::Public,
        AccessClass::Scope,
        AccessClass::StoredUnverified,
    ];
    let elsewhere = ReadScope {
        namespace: NAMESPACE,
        tenant_scope: "tenant:someone-else",
        visible: &everything,
    };
    assert_eq!(elsewhere.by_content(&rows, &content_text(&geordi())), NONE);
    assert_eq!(elsewhere.by_path_prefix(&rows, "", usize::MAX), NONE);
    assert_eq!(elsewhere.by_host(&rows, "drive:acct"), NONE);

    let verified = [AccessClass::Public, AccessClass::Scope];
    let reader = ReadScope {
        namespace: NAMESPACE,
        tenant_scope: TENANT,
        visible: &verified,
    };
    assert_eq!(reader.by_host(&rows, "drive:acct"), NONE);
    assert_eq!(reader.by_content(&rows, &content_text(&geordi())).len(), 4);

    let public = [AccessClass::Public];
    let stranger = ReadScope {
        namespace: NAMESPACE,
        tenant_scope: TENANT,
        visible: &public,
    };
    let seen = stranger.by_content(&rows, &content_text(&geordi()));
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].locator, R2_UPLOAD);
}

#[test]
fn prefix_successor_examples() {
    assert_eq!(prefix_successor("abc").as_deref(), Some("abd"));
    assert_eq!(prefix_successor("/a/").as_deref(), Some("/a0"));
    assert_eq!(prefix_successor("a\u{10FFFF}").as_deref(), Some("b"));
    assert_eq!(
        prefix_successor("a\u{10FFFF}\u{10FFFF}").as_deref(),
        Some("b")
    );
    assert_eq!(prefix_successor("\u{10FFFF}"), None);
    assert_eq!(prefix_successor(""), None);
    assert_eq!(prefix_successor("\u{D7FF}").as_deref(), Some("\u{E000}"));
    assert_eq!(prefix_successor("%_").as_deref(), Some("%`"));

    assert!(in_prefix_range("/Photos/a", "/Photos/"));
    assert!(!in_prefix_range("/photos/a", "/Photos/"));
    assert!(!in_prefix_range("/x%y", "/x_"));
    assert!(in_prefix_range("/a\u{10FFFF}\u{10FFFF}z", "/a\u{10FFFF}"));
    assert!(!in_prefix_range("/b", "/a\u{10FFFF}"));
}

fn edge_char() -> impl Strategy<Value = char> {
    prop_oneof![
        Just('a'),
        Just('A'),
        Just('b'),
        Just('/'),
        Just('%'),
        Just('_'),
        Just('`'),
        Just('\u{7F}'),
        Just('\u{80}'),
        Just('\u{D7FF}'),
        Just('\u{E000}'),
        Just('\u{FFFF}'),
        Just('\u{10000}'),
        Just('\u{10FFFE}'),
        Just('\u{10FFFF}'),
    ]
}

fn edge_string(max: usize) -> impl Strategy<Value = String> {
    prop::collection::vec(edge_char(), 0..max).prop_map(|chars| chars.into_iter().collect())
}

proptest! {
    #[test]
    fn prefix_range_is_exactly_starts_with(prefix in edge_string(4), path in edge_string(7)) {
        prop_assert_eq!(in_prefix_range(&path, &prefix), path.starts_with(&prefix));
        let extended = format!("{prefix}{path}");
        prop_assert!(in_prefix_range(&extended, &prefix));
    }
}
