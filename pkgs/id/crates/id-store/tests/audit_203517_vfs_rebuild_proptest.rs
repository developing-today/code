//! Property-based invariants for `id_store::vfs_rebuild` (audit 2026-12-24T20:35:17Z).
//!
//! Validates:
//! - Multi-epoch bucket rebuild matches incremental `LocationIndex` + `PresentationTable`
//!   row projection, digest, and cursor at every sealed epoch (both latest and pinned `at`).
//! - Unrelated objects stored under `layout.manifests_prefix()` are ignored cleanly.
//! - Adversarial tampering (missing record, corrupted record bytes, missing manifest,
//!   unsealed pinned epoch, empty bucket, and misplaced scope/epoch manifest) fails with
//!   the exact corresponding `RebuildError`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::Value;
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::location_ref::TypedLocator;
use id_store::location_index::{
    LocationIndex, LocationTombstoneV1, TOMBSTONE_DOMAIN, TombstoneBodyV1, TombstoneKind,
};
use id_store::sidecar_snapshot::{SidecarBodyV1, SidecarEnvelopeV1, SnapshotId, encode_view};
use id_store::vfs_manifest::{
    EpochKey, Layout, Manifest, ManifestBody, ManifestCursor, ManifestRecord, PreviousManifest,
};
use id_store::vfs_rebuild::{RebuildError, rebuild};
use id_store::vfs_rows::{
    PresentationTable, ProjectionSummary, VfsRow, project_rows, projection_digest,
};
use proptest::prelude::*;

const PROFILE: HashProfile = HashProfile::RawBlake3_256;
const NAMESPACE: &str = "atlas-audit";
const TENANT: &str = "tenant:audit-home";
const SIGNER: &str = "audit-ingest";

fn signing_key() -> SigningKey {
    SigningKey::from_bytes(&[17u8; 32])
}

fn text(v: &str) -> Value {
    Value::Text(v.to_owned())
}

#[derive(Debug, Clone)]
struct SimpleLocated {
    content: ContentId,
    locator: String,
    observed_at: u64,
}

impl SimpleLocated {
    fn new(seed: u8, path_suffix: &str, observed_at: u64) -> Self {
        let content = ContentId::of_bytes(PROFILE, &[seed; 16]).unwrap();
        // Locators are `TypedLocator`s in canonical tagged form
        // (location_ref.rs `parse_tagged`): the only kinds are
        // `r2`, `laptop`, and `drive` — there is no `local:` scheme.
        let locator = format!("laptop/dev-audit/docs/{path_suffix}");
        Self {
            content,
            locator,
            observed_at,
        }
    }

    fn assertion(&self) -> Value {
        let mut entries: Vec<(&str, Value)> = vec![
            // Access classes are exactly `public`, `scope`, and
            // `stored_unverified` (location_index.rs `AccessClass::from_token`).
            ("access_class", text("scope")),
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

struct Harness {
    bucket: BTreeMap<String, Vec<u8>>,
    layout: Layout,
    index: LocationIndex,
    table: PresentationTable,
    next_generation: u64,
    head: Option<SnapshotId>,
    next_sequence: u64,
    pending: Vec<ManifestRecord>,
    previous: Option<PreviousManifest>,
    sealed: Vec<(EpochKey, Vec<VfsRow>, ProjectionSummary, ManifestCursor)>,
}

impl Harness {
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

    fn snapshot(&mut self, items: &[SimpleLocated]) -> ManifestRecord {
        let mut view = BTreeMap::new();
        view.insert(
            "locations".to_owned(),
            Value::Array(items.iter().map(SimpleLocated::assertion).collect()),
        );
        let payload = encode_view(&view).unwrap();
        let key = signing_key();
        let body = SidecarBodyV1::for_payload(
            ContentId::of_bytes(PROFILE, b"audit-subject").unwrap(),
            NAMESPACE.to_owned(),
            TENANT.to_owned(),
            self.next_generation,
            self.head,
            1_750_000_000_000 + self.next_generation,
            "id.sidecar/v1".to_owned(),
            SIGNER.to_owned(),
            key.verifying_key().to_bytes(),
            PROFILE,
            &payload,
        )
        .unwrap();
        let envelope = SidecarEnvelopeV1::sign(body, payload, &key).unwrap();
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

    fn tombstone(&mut self, target: &SimpleLocated) -> ManifestRecord {
        let sequence = self.next_sequence;
        self.next_sequence += 1;
        let key = signing_key();
        let body = TombstoneBodyV1 {
            basis_generation: self.next_generation - 1,
            content_id: target.content,
            domain_context: TOMBSTONE_DOMAIN.to_owned(),
            kind: TombstoneKind::Delete,
            locator: TypedLocator::parse_tagged(&target.locator).unwrap(),
            namespace_id: NAMESPACE.to_owned(),
            observed_at: 1_850_000_000_000 + sequence,
            sequence,
            signer_id: SIGNER.to_owned(),
            key: key.verifying_key().to_bytes(),
            suite: "ed25519".to_owned(),
            tenant_scope: TENANT.to_owned(),
        };
        let tomb = LocationTombstoneV1::sign(body, &key).unwrap();
        self.index.apply_tombstone(&tomb).unwrap();
        let record = ManifestRecord::for_tombstone(&self.layout, &tomb).unwrap();
        self.bucket
            .insert(record.key.clone(), tomb.canonical_bytes().unwrap());
        self.pending.push(record.clone());
        record
    }

    fn seal(&mut self) -> EpochKey {
        let epoch = self.pending.last().unwrap().order;
        let rows = project_rows(&self.index, &self.table);
        let summary = projection_digest(&rows);
        let cursor = ManifestCursor::from_cursor(&self.index.cursor()).unwrap();
        let body = ManifestBody {
            cursor: cursor.clone(),
            epoch,
            namespace: NAMESPACE.to_owned(),
            tenant_scope: TENANT.to_owned(),
            offline: None,
            previous: self.previous.clone(),
            projection: summary.clone(),
            records: std::mem::take(&mut self.pending),
        };
        let bytes = body.sign(SIGNER, &signing_key());
        let manifest = Manifest::read(&bytes).unwrap();
        self.bucket.insert(self.layout.manifest_key(epoch), bytes);
        self.previous = Some(PreviousManifest {
            epoch,
            manifest_id: manifest.id,
        });
        self.sealed.push((epoch, rows, summary, cursor));
        epoch
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Rebuilding at every sealed epoch (and at `None` for head) reproduces the exact
    /// incremental rows, projection digest, and cursor, even when unrelated objects sit
    /// under the manifests prefix.
    #[test]
    fn multi_epoch_rebuild_matches_incremental_fold_and_ignores_noise_objects(
        item_seeds in proptest::collection::vec(1u8..=200u8, 2..5),
        noise_suffix in "[a-z0-9_-]{1,12}",
    ) {
        let mut h = Harness::new();
        let first = SimpleLocated::new(item_seeds[0], "file-0.txt", 1_750_000_000_001);
        h.snapshot(std::slice::from_ref(&first));
        let _e0 = h.seal();

        let mut active = vec![first.clone()];
        for (idx, seed) in item_seeds.iter().enumerate().skip(1) {
            let item = SimpleLocated::new(*seed, &format!("file-{idx}.txt"), 1_750_000_000_001 + idx as u64);
            active.push(item);
            h.snapshot(&active);
            if idx == 1 {
                h.tombstone(&first);
            }
            h.seal();
        }

        // Insert unrelated non-manifest objects under manifests_prefix().
        let prefix = h.layout.manifests_prefix();
        h.bucket.insert(format!("{prefix}{noise_suffix}/export.parquet"), b"PAR1".to_vec());
        h.bucket.insert(format!("{prefix}not-an-epoch/manifest.json"), b"{}".to_vec());

        let dispatch = ProfileDispatch::default();
        for (epoch, expected_rows, expected_proj, expected_cursor) in &h.sealed {
            let rebuilt = rebuild(&h.bucket, NAMESPACE, TENANT, Some(*epoch), &dispatch).unwrap();
            prop_assert_eq!(rebuilt.head().unwrap().body.epoch, *epoch);
            prop_assert_eq!(&rebuilt.rows, expected_rows);
            prop_assert_eq!(&rebuilt.projection, expected_proj);
            prop_assert_eq!(&rebuilt.cursor, expected_cursor);
        }

        let (last_epoch, last_rows, last_proj, last_cursor) = h.sealed.last().unwrap();
        let head_rebuilt = rebuild(&h.bucket, NAMESPACE, TENANT, None, &dispatch).unwrap();
        prop_assert_eq!(head_rebuilt.head().unwrap().body.epoch, *last_epoch);
        prop_assert_eq!(&head_rebuilt.rows, last_rows);
        prop_assert_eq!(&head_rebuilt.projection, last_proj);
        prop_assert_eq!(&head_rebuilt.cursor, last_cursor);
    }

    /// Empty buckets, unsealed pinned epochs, missing records, corrupted records,
    /// missing chain manifests, and misplaced manifests are rejected with exact errors.
    #[test]
    fn adversarial_tampering_returns_expected_rebuild_errors(
        seed_a in 1u8..=100u8,
        seed_b in 101u8..=200u8,
    ) {
        let dispatch = ProfileDispatch::default();

        // Empty bucket -> NoManifest.
        let empty: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        prop_assert_eq!(
            rebuild(&empty, NAMESPACE, TENANT, None, &dispatch).unwrap_err(),
            RebuildError::NoManifest
        );

        let mut h = Harness::new();
        let a = SimpleLocated::new(seed_a, "a.txt", 1_750_000_000_010);
        let rec_a = h.snapshot(std::slice::from_ref(&a));
        let e0 = h.seal();

        let b = SimpleLocated::new(seed_b, "b.txt", 1_750_000_000_020);
        h.snapshot(&[a, b]);
        let _e1 = h.seal();

        // Unsealed pinned epoch -> NoManifest.
        prop_assert_eq!(
            rebuild(&h.bucket, NAMESPACE, TENANT, Some(EpochKey::snapshot(999)), &dispatch)
                .unwrap_err(),
            RebuildError::NoManifest
        );

        // Missing record -> MissingRecord.
        let mut missing_rec = h.bucket.clone();
        missing_rec.remove(&rec_a.key);
        prop_assert_eq!(
            rebuild(&missing_rec, NAMESPACE, TENANT, None, &dispatch).unwrap_err(),
            RebuildError::MissingRecord { key: rec_a.key.clone() }
        );

        // Corrupted record bytes -> UndecodableRecord.
        let mut corrupt_rec = h.bucket.clone();
        corrupt_rec.insert(rec_a.key.clone(), vec![0xff, 0x00, 0xfe]);
        prop_assert_eq!(
            rebuild(&corrupt_rec, NAMESPACE, TENANT, None, &dispatch).unwrap_err(),
            RebuildError::UndecodableRecord { key: rec_a.key }
        );

        // Missing earlier manifest in chain -> MissingManifest.
        let mut missing_m0 = h.bucket.clone();
        missing_m0.remove(&h.layout.manifest_key(e0));
        prop_assert_eq!(
            rebuild(&missing_m0, NAMESPACE, TENANT, None, &dispatch).unwrap_err(),
            RebuildError::MissingManifest { epoch: e0 }
        );

        // Misplaced manifest (wrong namespace in body) -> MisplacedManifest.
        let mut misplaced = h.bucket.clone();
        let m0_key = h.layout.manifest_key(e0);
        let mut body = Manifest::read(&misplaced[&m0_key]).unwrap().body;
        body.namespace = "other-namespace".to_owned();
        misplaced.insert(m0_key.clone(), body.sign(SIGNER, &signing_key()));
        prop_assert_eq!(
            rebuild(&misplaced, NAMESPACE, TENANT, Some(e0), &dispatch).unwrap_err(),
            RebuildError::MisplacedManifest { key: m0_key }
        );
    }
}
