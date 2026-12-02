//! Rebuilding `vfs_locations` from the bucket alone (#18488, third
//! slice; design H2 #14178 §5, §6 and §8).
//!
//! Oracles:
//! - **Golden.** The §6 walk is built from the H1 vector records in
//!   `test-vectors/vfs-location-v1.json`: three snapshots carrying
//!   those records and their objects, then delete, delete and stale
//!   tombstones, sealed as M0 and M1. Rebuilding at M0 must answer
//!   the vectors' `initial` step and rebuilding at M1 their
//!   `delete-and-stale` step, query for query and state for state.
//! - **Property.** For random fold streams sealed at random points,
//!   rebuilding at every sealed epoch gives the same rows, digest and
//!   cursor as the incremental fold had at that epoch.
//! - **Adversarial.** Each §8 tampering is rejected with the step
//!   that caught it, or, for a disagreeing `vfs_metadata` object,
//!   ignored so the rows equal the same walk without that object.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use proptest::prelude::*;
use serde_json::Value as Json;

use id_core::canonical_cbor::Value;
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::location_ref::TypedLocator;
use id_core::vfs_location;

use id_store::location_index::{
    AccessClass, LocationIndex, LocationTombstoneV1, TOMBSTONE_DOMAIN, TombstoneBodyV1,
    TombstoneKind,
};
use id_store::sidecar_snapshot::{SidecarBodyV1, SidecarEnvelopeV1, encode_view};
use id_store::vfs_manifest::{
    EpochKey, Layout, Manifest, ManifestBody, ManifestCursor, ManifestError, ManifestRecord,
    PreviousManifest,
};
use id_store::vfs_rebuild::{RebuildError, Rebuilt, rebuild};
use id_store::vfs_rows::{
    PresentationTable, ProjectionSummary, ReadScope, VfsRow, project_rows, projection_digest,
};

const VECTORS: &str = include_str!("../../../test-vectors/vfs-location-v1.json");
const PROFILE: HashProfile = HashProfile::RawBlake3_256;
const NAMESPACE: &str = "atlas";
const TENANT: &str = "tenant:atlas-home";
const SIGNER: &str = "atlas-ingest";

fn key() -> SigningKey {
    SigningKey::from_bytes(&[7u8; 32])
}

fn other_key() -> SigningKey {
    SigningKey::from_bytes(&[9u8; 32])
}

fn text(value: &str) -> Value {
    Value::Text(value.to_owned())
}

/// `content/<profile>.<hex>` back to a content id.
fn parse_content(id: &str) -> ContentId {
    let (profile, digest) = id
        .strip_prefix("content/")
        .unwrap()
        .split_once('.')
        .unwrap();
    let digest: [u8; 32] = hex::decode(digest).unwrap().try_into().unwrap();
    ContentId::new(HashProfile::from_token(profile).unwrap(), digest)
}

/// One location assertion with the H1 object (if any) that carries
/// its presentation.
#[derive(Debug, Clone)]
struct Located {
    content: ContentId,
    locator: String,
    class: String,
    observed_at: u64,
    object: Option<Json>,
}

impl Located {
    fn assertion(&self) -> Value {
        let mut entries: Vec<(&str, Value)> = vec![
            ("access_class", text(&self.class)),
            (
                "content_id",
                Value::Map(vec![
                    (text("digest"), Value::Bytes(self.content.digest().to_vec())),
                    (text("profile"), text(self.content.profile().token())),
                ]),
            ),
            ("locator", text(&self.locator)),
            ("namespace", text(NAMESPACE)),
            ("observed_at", Value::UInt(self.observed_at)),
            ("signer", text(SIGNER)),
            ("tenant_scope", text(TENANT)),
        ];
        entries.sort_by(|x, y| x.0.len().cmp(&y.0.len()).then_with(|| x.0.cmp(y.0)));
        Value::Map(entries.into_iter().map(|(k, v)| (text(k), v)).collect())
    }
}

/// The H1 vector record `name` as an assertion carrying its object.
fn vector(name: &str) -> Located {
    let vectors: Json = serde_json::from_str(VECTORS).unwrap();
    let object = vectors["records"][name]["object"].clone();
    let fields = &object["fields"];
    Located {
        content: parse_content(fields["content_id"].as_str().unwrap()),
        locator: fields["locator"].as_str().unwrap().to_owned(),
        class: fields["access_class"].as_str().unwrap().to_owned(),
        observed_at: fields["observed_at"].as_u64().unwrap(),
        object: Some(object),
    }
}

/// One scope being folded and sealed into a bucket, keeping the
/// incremental projection beside it.
struct Scope {
    bucket: BTreeMap<String, Vec<u8>>,
    layout: Layout,
    index: LocationIndex,
    table: PresentationTable,
    next_generation: u64,
    head: Option<id_store::sidecar_snapshot::SnapshotId>,
    next_sequence: u64,
    pending: Vec<ManifestRecord>,
    previous: Option<PreviousManifest>,
    /// What the incremental fold had at each sealed epoch.
    sealed: Vec<(EpochKey, Vec<VfsRow>, ProjectionSummary)>,
}

impl Scope {
    fn new() -> Self {
        Self {
            bucket: BTreeMap::new(),
            layout: Layout::new(NAMESPACE, TENANT),
            index: LocationIndex::new(NAMESPACE, TENANT).unwrap(),
            table: PresentationTable::new(),
            next_generation: 0,
            head: None,
            next_sequence: 0,
            pending: Vec::new(),
            previous: None,
            sealed: Vec::new(),
        }
    }

    fn envelope(&self, located: &[Located]) -> SidecarEnvelopeV1 {
        let mut view = BTreeMap::new();
        view.insert(
            "locations".to_owned(),
            Value::Array(located.iter().map(Located::assertion).collect()),
        );
        let objects: Vec<Value> = located
            .iter()
            .filter_map(|item| item.object.as_ref())
            .map(|object| Value::Bytes(vfs_location::canonical_json(object).into_bytes()))
            .collect();
        if !objects.is_empty() {
            view.insert("vfs_metadata".to_owned(), Value::Array(objects));
        }
        let payload = encode_view(&view).unwrap();
        let body = SidecarBodyV1::for_payload(
            ContentId::of_bytes(PROFILE, b"subject").unwrap(),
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

    /// Folds and stores one snapshot; returns its record entry.
    fn snapshot(&mut self, located: &[Located]) -> ManifestRecord {
        let envelope = self.envelope(located);
        self.index
            .apply_snapshot(&envelope, &ProfileDispatch::default())
            .unwrap();
        self.table.apply_snapshot(&envelope).unwrap();
        let record = ManifestRecord::for_snapshot(&self.layout, &envelope).unwrap();
        self.bucket
            .insert(record.key.clone(), envelope.canonical_bytes().unwrap());
        self.head = Some(envelope.snapshot_id().unwrap());
        self.next_generation += 1;
        self.pending.push(record.clone());
        record
    }

    /// Folds and stores one tombstone against the current head.
    fn tombstone(&mut self, kind: TombstoneKind, target: &Located) -> ManifestRecord {
        let sequence = self.next_sequence;
        self.next_sequence += 1;
        let body = TombstoneBodyV1 {
            basis_generation: self.next_generation - 1,
            content_id: target.content,
            domain_context: TOMBSTONE_DOMAIN.to_owned(),
            kind,
            locator: TypedLocator::parse_tagged(&target.locator).unwrap(),
            namespace_id: NAMESPACE.to_owned(),
            observed_at: 1_800_000_000_000 + sequence,
            sequence,
            signer_id: SIGNER.to_owned(),
            key: key().verifying_key().to_bytes(),
            suite: "ed25519".to_owned(),
            tenant_scope: TENANT.to_owned(),
        };
        let tombstone = LocationTombstoneV1::sign(body, &key()).unwrap();
        self.index.apply_tombstone(&tombstone).unwrap();
        let record = ManifestRecord::for_tombstone(&self.layout, &tombstone).unwrap();
        self.bucket
            .insert(record.key.clone(), tombstone.canonical_bytes().unwrap());
        self.pending.push(record.clone());
        record
    }

    fn rows(&self) -> Vec<VfsRow> {
        project_rows(&self.index, &self.table)
    }

    /// Seals the pending records as the next manifest, if any.
    fn seal(&mut self) -> Option<EpochKey> {
        let epoch = self.pending.last()?.order;
        let rows = self.rows();
        let summary = projection_digest(&rows);
        let body = ManifestBody {
            cursor: ManifestCursor::from_cursor(&self.index.cursor()).unwrap(),
            epoch,
            namespace: NAMESPACE.to_owned(),
            tenant_scope: TENANT.to_owned(),
            offline: None,
            previous: self.previous.clone(),
            projection: summary.clone(),
            records: std::mem::take(&mut self.pending),
        };
        let bytes = body.sign(SIGNER, &key());
        let manifest = Manifest::read(&bytes).unwrap();
        self.bucket.insert(self.layout.manifest_key(epoch), bytes);
        self.previous = Some(PreviousManifest {
            epoch,
            manifest_id: manifest.id,
        });
        self.sealed.push((epoch, rows, summary));
        Some(epoch)
    }

    fn rebuild(&self, at: Option<EpochKey>) -> Result<Rebuilt, RebuildError> {
        rebuild(
            &self.bucket,
            NAMESPACE,
            TENANT,
            at,
            &ProfileDispatch::default(),
        )
    }

    /// Reads the manifest at `epoch`, lets `change` edit its body,
    /// and stores it again signed by `signer`.
    fn resign(
        &mut self,
        epoch: EpochKey,
        signer: &SigningKey,
        change: impl FnOnce(&mut ManifestBody),
    ) {
        let key = self.layout.manifest_key(epoch);
        let mut body = Manifest::read(&self.bucket[&key]).unwrap().body;
        change(&mut body);
        self.bucket.insert(key, body.sign(SIGNER, signer));
    }
}

/// The §6 walk over the H1 vector records, sealed as M0 and M1.
struct Golden {
    scope: Scope,
    m0: EpochKey,
    m1: EpochKey,
    t1: ManifestRecord,
}

fn golden_with(s0: &[Located]) -> Golden {
    let mut scope = Scope::new();
    scope.snapshot(s0);
    let m0 = scope.seal().unwrap();

    let s1: Vec<Located> = [
        "laptop-photos",
        "r2-upload-renamed",
        "drive-shared",
        "laptop-incoming",
        "tar-member",
        "laptop-other",
    ]
    .into_iter()
    .map(vector)
    .collect();
    scope.snapshot(&s1);
    let mut s2 = s1;
    s2[3] = vector("laptop-incoming-moved");
    scope.snapshot(&s2);
    scope.tombstone(TombstoneKind::Delete, &vector("laptop-incoming"));
    let t1 = scope.tombstone(TombstoneKind::Delete, &vector("drive-shared"));
    scope.tombstone(TombstoneKind::Stale, &vector("tar-member"));
    let m1 = scope.seal().unwrap();
    Golden { scope, m0, m1, t1 }
}

fn genesis() -> Vec<Located> {
    [
        "laptop-photos",
        "r2-upload",
        "drive-shared",
        "laptop-incoming",
        "tar-member",
        "laptop-other",
    ]
    .into_iter()
    .map(vector)
    .collect()
}

fn golden() -> Golden {
    golden_with(&genesis())
}

/// Checks rebuilt rows against one step of the H1 vectors: every
/// query answers the step's record names (compared by locator), and
/// every row has the step's state.
fn assert_step(rows: &[VfsRow], step: &str) {
    let vectors: Json = serde_json::from_str(VECTORS).unwrap();
    let step = vectors["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|candidate| candidate["name"] == step)
        .unwrap();
    let expect = &step["expect"];
    let queries = &vectors["queries"];
    let names = |key: &str| -> Vec<String> {
        let mut out: Vec<String> = expect[key]
            .as_array()
            .unwrap()
            .iter()
            .map(|name| vector(name.as_str().unwrap()).locator)
            .collect();
        out.sort();
        out
    };
    let locators = |found: Vec<&VfsRow>| -> Vec<String> {
        let mut out: Vec<String> = found.into_iter().map(|row| row.locator.clone()).collect();
        out.sort();
        out
    };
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
    assert_eq!(
        locators(reader.by_content(rows, queries["content_id"].as_str().unwrap())),
        names("by_content_id")
    );
    assert_eq!(
        locators(reader.by_filename(rows, queries["filename"].as_str().unwrap())),
        names("by_filename")
    );
    assert_eq!(
        locators(reader.by_path_prefix(rows, queries["path_prefix"].as_str().unwrap(), 100)),
        names("by_path_prefix")
    );
    assert_eq!(
        locators(reader.by_host(rows, queries["host"].as_str().unwrap())),
        names("by_host")
    );
    let states = expect["states"].as_object().unwrap();
    assert_eq!(rows.len(), states.len());
    for (name, state) in states {
        let located = vector(name);
        let content = located.content.to_string();
        let row = rows
            .iter()
            .find(|row| row.locator == located.locator && row.content_id == content)
            .unwrap_or_else(|| panic!("no row for {name}"));
        assert_eq!(row.state.token(), state.as_str().unwrap(), "{name}");
    }
}

fn artifact_id(name: &str) -> String {
    let vectors: Json = serde_json::from_str(VECTORS).unwrap();
    vectors["records"][name]["artifact_id"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn golden_walk_rebuilds_the_h1_steps() {
    let golden = golden();
    let scope = &golden.scope;
    assert_eq!(
        golden.m0.to_text(),
        "00000000000000000000.0.00000000000000000000"
    );
    assert_eq!(
        golden.m1.to_text(),
        "00000000000000000002.1.00000000000000000002"
    );

    // The head is the greatest epoch: M1, walked back to M0.
    let head = scope.rebuild(None).unwrap();
    assert_eq!(head.chain.len(), 2);
    assert_eq!(head.chain[0].body.records.len(), 1);
    assert_eq!(head.chain[1].body.records.len(), 5);
    assert_eq!(head.cursor.head_generation, 2);
    assert_eq!(head.cursor.last_tombstone_basis, Some(2));
    assert_eq!(head.cursor.last_tombstone_sequence, Some(2));
    assert_eq!(head.binding_reports, []);
    assert_eq!(head.rows.len(), 7);
    assert_eq!(head.rows, scope.sealed[1].1);
    assert_eq!(head.projection, scope.sealed[1].2);
    assert_step(&head.rows, "delete-and-stale");
    let upload = head
        .rows
        .iter()
        .find(|row| row.locator == vector("r2-upload-renamed").locator)
        .unwrap();
    assert_eq!(
        upload.display_path.as_deref(),
        Some("/uploads/2026/geordi-portrait.png")
    );
    assert_eq!(
        upload.metadata_artifact_id.as_deref(),
        Some(artifact_id("r2-upload-renamed").as_str())
    );

    // Pinned to M0: the initial step, six rows.
    let first = scope.rebuild(Some(golden.m0)).unwrap();
    assert_eq!(first.chain.len(), 1);
    assert_eq!(first.rows, scope.sealed[0].1);
    assert_step(&first.rows, "initial");
    let upload = first
        .rows
        .iter()
        .find(|row| row.locator == vector("r2-upload").locator)
        .unwrap();
    assert_eq!(
        upload.metadata_artifact_id.as_deref(),
        Some(artifact_id("r2-upload").as_str())
    );

    // Pinned to an epoch that was never sealed.
    assert_eq!(
        scope.rebuild(Some(EpochKey::snapshot(1))).unwrap_err(),
        RebuildError::NoManifest
    );
}

#[test]
fn an_empty_bucket_has_no_manifest() {
    let scope = Scope::new();
    assert_eq!(scope.rebuild(None).unwrap_err(), RebuildError::NoManifest);
}

#[test]
fn other_objects_beside_the_manifests_are_skipped() {
    let mut golden = golden();
    let layout = Layout::new(NAMESPACE, TENANT);
    let export = format!(
        "{}{}/vfs_locations-{}.parquet",
        layout.manifests_prefix(),
        golden.m1.to_text(),
        golden.m1.to_text()
    );
    golden.scope.bucket.insert(export, b"PAR1".to_vec());
    let stray = format!("{}not-an-epoch/manifest.json", layout.manifests_prefix());
    golden.scope.bucket.insert(stray, b"{}".to_vec());
    assert_step(
        &golden.scope.rebuild(None).unwrap().rows,
        "delete-and-stale",
    );
}

// ---- adversarial (§8) -------------------------------------------

#[test]
fn a_dropped_tombstone_fails_the_projection_check() {
    let mut golden = golden();
    let t1 = golden.t1.clone();
    golden.scope.resign(golden.m1, &key(), |body| {
        body.records.retain(|record| record.id != t1.id);
    });
    // The cursor still ends at T2, but the Drive row is not deleted.
    assert!(matches!(
        golden.scope.rebuild(None).unwrap_err(),
        RebuildError::ProjectionMismatch { .. }
    ));
}

#[test]
fn a_dropped_snapshot_does_not_fold() {
    let mut golden = golden();
    golden.scope.resign(golden.m1, &key(), |body| {
        body.records.remove(0);
    });
    assert!(matches!(
        golden.scope.rebuild(None).unwrap_err(),
        RebuildError::Fold(_)
    ));
}

#[test]
fn reordered_records_are_rejected() {
    let mut golden = golden();
    golden.scope.resign(golden.m1, &key(), |body| {
        body.records.swap(0, 1);
    });
    assert!(matches!(
        golden.scope.rebuild(None).unwrap_err(),
        RebuildError::Manifest {
            error: ManifestError::Order(_),
            ..
        }
    ));

    // In order by the positions the manifest claims, but a position
    // is not the record's own.
    let mut golden = self::golden();
    golden.scope.resign(golden.m1, &key(), |body| {
        let (first, second) = (body.records[3].clone(), body.records[4].clone());
        body.records[3].id = second.id;
        body.records[3].key = second.key;
        body.records[4].id = first.id;
        body.records[4].key = first.key;
    });
    assert!(matches!(
        golden.scope.rebuild(None).unwrap_err(),
        RebuildError::RecordOrderMismatch { .. }
    ));
}

#[test]
fn a_swapped_previous_breaks_the_chain() {
    let mut golden = golden();
    golden.scope.resign(golden.m1, &key(), |body| {
        let previous = body.previous.as_mut().unwrap();
        previous.manifest_id = format!("sha256:{}", "00".repeat(32));
    });
    assert!(matches!(
        golden.scope.rebuild(None).unwrap_err(),
        RebuildError::Chain(ManifestError::Chain { .. })
    ));

    // A previous epoch with no manifest stored at it.
    let mut golden = self::golden();
    golden.scope.resign(golden.m1, &key(), |body| {
        body.previous.as_mut().unwrap().epoch = EpochKey::tombstone(0, 9);
        // Keep the body's own order valid: the first record folds
        // after the new previous epoch.
        body.records.remove(0);
        body.records.remove(0);
    });
    let error = golden.scope.rebuild(None).unwrap_err();
    assert_eq!(
        error,
        RebuildError::MissingManifest {
            epoch: EpochKey::tombstone(0, 9)
        }
    );
}

#[test]
fn a_forged_manifest_signature_is_rejected() {
    let mut golden = golden();
    let key_text = hex::encode(key().verifying_key().to_bytes());
    let manifest_key = golden.scope.layout.manifest_key(golden.m1);
    golden.scope.resign(golden.m1, &other_key(), |_body| {});
    let mut value: Json = serde_json::from_slice(&golden.scope.bucket[&manifest_key]).unwrap();
    value["signature"]["key"] = Json::from(key_text);
    golden.scope.bucket.insert(
        manifest_key,
        vfs_location::canonical_json(&value).into_bytes(),
    );
    assert!(matches!(
        golden.scope.rebuild(None).unwrap_err(),
        RebuildError::Manifest {
            error: ManifestError::BadSignature,
            ..
        }
    ));
}

#[test]
fn a_manifest_under_another_epoch_key_is_misplaced() {
    let mut golden = golden();
    let layout = Layout::new(NAMESPACE, TENANT);
    let m0 = golden.scope.bucket[&layout.manifest_key(golden.m0)].clone();
    golden
        .scope
        .bucket
        .insert(layout.manifest_key(EpochKey::snapshot(7)), m0);
    assert!(matches!(
        golden.scope.rebuild(None).unwrap_err(),
        RebuildError::MisplacedManifest { .. }
    ));
}

#[test]
fn record_bytes_must_match_their_id() {
    // Another record's bytes at a record's key.
    let mut golden = golden();
    let records =
        Manifest::read(&golden.scope.bucket[&golden.scope.layout.manifest_key(golden.m1)])
            .unwrap()
            .body
            .records;
    let other = golden.scope.bucket[&records[1].key].clone();
    golden.scope.bucket.insert(records[0].key.clone(), other);
    assert_eq!(
        golden.scope.rebuild(None).unwrap_err(),
        RebuildError::RecordIdMismatch {
            key: records[0].key.clone()
        }
    );

    // Bytes that are not a record at all, and a missing object.
    let mut golden = self::golden();
    golden
        .scope
        .bucket
        .insert(records[4].key.clone(), b"not cbor".to_vec());
    assert_eq!(
        golden.scope.rebuild(None).unwrap_err(),
        RebuildError::UndecodableRecord {
            key: records[4].key.clone()
        }
    );
    let mut golden = self::golden();
    golden.scope.bucket.remove(&records[2].key);
    assert_eq!(
        golden.scope.rebuild(None).unwrap_err(),
        RebuildError::MissingRecord {
            key: records[2].key.clone()
        }
    );
}

#[test]
fn a_disagreeing_metadata_object_is_ignored() {
    // laptop-photos carries an object whose core names another
    // observation time than its assertion.
    let mut s0 = genesis();
    let mut object = s0[0].object.clone().unwrap();
    object["fields"]["observed_at"] = Json::from(1u64);
    object["fields"]["display_path"] = Json::from("/elsewhere/geordi.png");
    s0[0].object = Some(object);
    let tampered = golden_with(&s0);
    let rebuilt = tampered.scope.rebuild(Some(tampered.m0)).unwrap();
    assert_eq!(rebuilt.binding_reports.len(), 1);

    // The rows are those of the same walk with no object for it,
    // apart from the snapshot id each row cites, since the object is
    // part of the snapshot's bytes.
    let mut plain = genesis();
    plain[0].object = None;
    let expected = golden_with(&plain)
        .scope
        .rebuild(Some(tampered.m0))
        .unwrap();
    let without_ref = |rows: &[VfsRow]| {
        rows.iter()
            .cloned()
            .map(|mut row| {
                row.sidecar_ref.clear();
                row
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(without_ref(&rebuilt.rows), without_ref(&expected.rows));
    assert_eq!(rebuilt.projection.rows, expected.projection.rows);
    assert_eq!(tampered.scope.rebuild(None).unwrap().rows.len(), 7);
}

// ---- property (§8) ----------------------------------------------

/// One step of a random fold stream.
#[derive(Debug, Clone)]
enum Step {
    /// A snapshot asserting these pool slots, with a class and time
    /// each, and whether each carries its object.
    Snapshot(Vec<(usize, usize, u64, bool)>),
    /// A tombstone on a pool slot.
    Tombstone(usize, bool),
    /// Seal the pending records.
    Seal,
}

const CLASSES: [&str; 3] = ["public", "scope", "stored_unverified"];

fn pool(slot: usize) -> (ContentId, String) {
    let locators = [
        "laptop/atlas-01/home/user/photos/geordi.png",
        "laptop/atlas-02/home/user/incoming/geordi.png",
        "r2/atlas/corpus/blobs/geordi",
        "r2/atlas/extracts/2026-11.tar",
        "drive/atlas/1A2bFixture/https://drive.google.com/file/d/1A2bFixture/view",
    ];
    let content = ContentId::of_bytes(
        PROFILE,
        if slot.is_multiple_of(2) {
            b"even"
        } else {
            b"odd"
        },
    )
    .unwrap();
    (content, locators[slot % locators.len()].to_owned())
}

fn located(slot: usize, class: usize, observed_at: u64, with_object: bool) -> Located {
    let (content, locator) = pool(slot);
    let class = CLASSES[class % CLASSES.len()].to_owned();
    let object = with_object.then(|| {
        serde_json::json!({
            "schema_version": 1,
            "fields": {
                "access_class": class,
                "content_id": content.to_string(),
                "locator": locator,
                "namespace": NAMESPACE,
                "observed_at": observed_at,
                "signer": SIGNER,
                "tenant_scope": TENANT,
                "produced_by": format!("writer-{slot}"),
            },
            "extras": {},
        })
    });
    Located {
        content,
        locator,
        class,
        observed_at,
        object,
    }
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        3 => prop::collection::vec((0usize..10, 0usize..3, 1u64..5_000, any::<bool>()), 0..5)
            .prop_map(Step::Snapshot),
        2 => (0usize..10, any::<bool>()).prop_map(|(slot, stale)| Step::Tombstone(slot, stale)),
        1 => Just(Step::Seal),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn rebuild_equals_the_incremental_fold_at_every_sealed_epoch(
        steps in prop::collection::vec(step(), 1..14)
    ) {
        let mut scope = Scope::new();
        for step in steps {
            match step {
                Step::Snapshot(slots) => {
                    // One assertion per location in a snapshot.
                    let mut seen = std::collections::BTreeSet::new();
                    let items: Vec<Located> = slots
                        .into_iter()
                        .filter(|(slot, ..)| seen.insert(*slot % 10))
                        .map(|(slot, class, at, object)| located(slot, class, at, object))
                        .collect();
                    scope.snapshot(&items);
                }
                Step::Tombstone(slot, stale) => {
                    if scope.next_generation > 0 {
                        let kind = if stale { TombstoneKind::Stale } else { TombstoneKind::Delete };
                        scope.tombstone(kind, &located(slot, 0, 0, false));
                    }
                }
                Step::Seal => {
                    scope.seal();
                }
            }
        }
        scope.seal();
        for (epoch, rows, summary) in &scope.sealed {
            let rebuilt = scope.rebuild(Some(*epoch)).unwrap();
            prop_assert_eq!(&rebuilt.rows, rows);
            prop_assert_eq!(&rebuilt.projection, summary);
            prop_assert_eq!(rebuilt.head().unwrap().body.epoch, *epoch);
        }
        if let Some((epoch, rows, _)) = scope.sealed.last() {
            let head = scope.rebuild(None).unwrap();
            prop_assert_eq!(head.head().unwrap().body.epoch, *epoch);
            prop_assert_eq!(&head.rows, rows);
        } else {
            prop_assert_eq!(scope.rebuild(None).unwrap_err(), RebuildError::NoManifest);
        }
    }
}
