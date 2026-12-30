//! Property-based invariants for `id_store::vfs_rebuild`
//! (audit batch `095712`, 2026-12-28T09:57:12Z).
//!
//! Covers:
//! - `BucketObjects` `BTreeMap` prefix listing and lookup semantics.
//! - Empty-bucket and unsealed-epoch `RebuildError::NoManifest` behavior.
//! - Misplaced scope/epoch manifest detection (`RebuildError::MisplacedManifest`).
//! - Missing record, undecodable record, and missing predecessor manifest detection.
//! - Multi-epoch snapshot + tombstone rebuild equivalence against incremental folding.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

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
use id_store::vfs_rebuild::{BucketObjects, RebuildError, rebuild};
use id_store::vfs_rows::{
    PresentationTable, ProjectionSummary, VfsRow, project_rows, projection_digest,
};
use proptest::prelude::*;

const PROFILE: HashProfile = HashProfile::RawBlake3_256;
const NAMESPACE: &str = "atlas-095712";
const TENANT: &str = "tenant:095712-home";
const SIGNER: &str = "audit-095712-ingest";

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed.max(1); 32])
}

fn text(v: &str) -> Value {
    Value::Text(v.to_owned())
}

#[derive(Debug, Clone)]
struct LocatedItem {
    content: ContentId,
    locator: String,
    observed_at: u64,
}

impl LocatedItem {
    fn new(seed: u8, name: &str, observed_at: u64) -> Self {
        let content = ContentId::of_bytes(PROFILE, &[seed; 24]).unwrap();
        let locator = format!("laptop/audit-095712/docs/{name}");
        Self {
            content,
            locator,
            observed_at,
        }
    }

    fn assertion(&self) -> Value {
        let mut entries: Vec<(&str, Value)> = vec![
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
        entries.sort_by(|a, b| a.0.len().cmp(&b.0.len()).then_with(|| a.0.cmp(b.0)));
        Value::Map(entries.into_iter().map(|(k, v)| (text(k), v)).collect())
    }
}

struct BucketHarness {
    key: SigningKey,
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

impl BucketHarness {
    fn new(key_seed: u8) -> Self {
        Self {
            key: signing_key(key_seed),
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

    fn snapshot(&mut self, items: &[LocatedItem]) -> ManifestRecord {
        let mut view = BTreeMap::new();
        view.insert(
            "locations".to_owned(),
            Value::Array(items.iter().map(LocatedItem::assertion).collect()),
        );
        let payload = encode_view(&view).unwrap();
        let body = SidecarBodyV1::for_payload(
            ContentId::of_bytes(PROFILE, b"audit-095712-subject").unwrap(),
            NAMESPACE.to_owned(),
            TENANT.to_owned(),
            self.next_generation,
            self.head,
            1_760_000_000_000 + self.next_generation,
            "id.sidecar/v1".to_owned(),
            SIGNER.to_owned(),
            self.key.verifying_key().to_bytes(),
            PROFILE,
            &payload,
        )
        .unwrap();
        let envelope = SidecarEnvelopeV1::sign(body, payload, &self.key).unwrap();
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

    fn tombstone(&mut self, target: &LocatedItem) -> ManifestRecord {
        let sequence = self.next_sequence;
        self.next_sequence += 1;
        let body = TombstoneBodyV1 {
            basis_generation: self.next_generation - 1,
            content_id: target.content,
            domain_context: TOMBSTONE_DOMAIN.to_owned(),
            kind: TombstoneKind::Delete,
            locator: TypedLocator::parse_tagged(&target.locator).unwrap(),
            namespace_id: NAMESPACE.to_owned(),
            observed_at: 1_860_000_000_000 + sequence,
            sequence,
            signer_id: SIGNER.to_owned(),
            key: self.key.verifying_key().to_bytes(),
            suite: "ed25519".to_owned(),
            tenant_scope: TENANT.to_owned(),
        };
        let tomb = LocationTombstoneV1::sign(body, &self.key).unwrap();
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
        let bytes = body.sign(SIGNER, &self.key);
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

    #[test]
    fn btree_bucket_objects_list_returns_exact_prefix_matches(
        prefix in "[a-z]{1,6}/",
        matching in proptest::collection::vec("[a-z0-9_-]{1,10}", 1..8),
        other_prefix in "[0-9]{1,4}/",
        non_matching in proptest::collection::vec("[a-z0-9_-]{1,10}", 0..6),
    ) {
        let mut bucket = BTreeMap::new();
        for suffix in &matching {
            let key = format!("{prefix}{suffix}");
            bucket.insert(key.clone(), key.as_bytes().to_vec());
        }
        for suffix in &non_matching {
            let key = format!("{other_prefix}{suffix}");
            bucket.insert(key.clone(), b"other".to_vec());
        }

        let listed = BucketObjects::list(&bucket, &prefix);
        for key in &listed {
            prop_assert!(key.starts_with(&prefix));
            prop_assert_eq!(BucketObjects::get(&bucket, key), Some(key.as_bytes().to_vec()));
        }
        let expected_count = bucket.keys().filter(|k| k.starts_with(&prefix)).count();
        prop_assert_eq!(listed.len(), expected_count);
    }

    #[test]
    fn empty_bucket_and_unsealed_epoch_return_no_manifest(
        pinned_gen in 0u64..1000u64,
        key_seed in 1u8..250u8,
    ) {
        let dispatch = ProfileDispatch::default();
        let empty: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        prop_assert_eq!(
            rebuild(&empty, NAMESPACE, TENANT, None, &dispatch).unwrap_err(),
            RebuildError::NoManifest
        );
        prop_assert_eq!(
            rebuild(&empty, NAMESPACE, TENANT, Some(EpochKey::snapshot(pinned_gen)), &dispatch)
                .unwrap_err(),
            RebuildError::NoManifest
        );

        let mut h = BucketHarness::new(key_seed);
        let item = LocatedItem::new(key_seed, "doc.md", 1_760_000_000_010);
        h.snapshot(std::slice::from_ref(&item));
        let _sealed = h.seal();
        let unsealed = EpochKey::snapshot(pinned_gen.saturating_add(10));
        prop_assert_eq!(
            rebuild(&h.bucket, NAMESPACE, TENANT, Some(unsealed), &dispatch).unwrap_err(),
            RebuildError::NoManifest
        );
    }

    #[test]
    fn misplaced_manifest_missing_record_and_corrupt_record_fail_with_specific_errors(
        key_seed in 1u8..200u8,
        item_seed in 1u8..200u8,
    ) {
        let dispatch = ProfileDispatch::default();
        let mut h = BucketHarness::new(key_seed);
        let first = LocatedItem::new(item_seed, "alpha.txt", 1_760_000_000_001);
        let rec0 = h.snapshot(std::slice::from_ref(&first));
        let epoch0 = h.seal();

        let second = LocatedItem::new(item_seed.wrapping_add(1), "beta.txt", 1_760_000_000_002);
        let _rec1 = h.snapshot(&[first.clone(), second]);
        let _tomb = h.tombstone(&first);
        let epoch1 = h.seal();

        // Sanity: clean rebuild at both epochs succeeds and matches incremental fold.
        for (epoch, rows, proj, cursor) in &h.sealed {
            let ok = rebuild(&h.bucket, NAMESPACE, TENANT, Some(*epoch), &dispatch).unwrap();
            prop_assert_eq!(ok.head().unwrap().body.epoch, *epoch);
            prop_assert_eq!(&ok.rows, rows);
            prop_assert_eq!(&ok.projection, proj);
            prop_assert_eq!(&ok.cursor, cursor);
        }

        // 1. Missing record -> MissingRecord.
        let mut missing_rec = h.bucket.clone();
        missing_rec.remove(&rec0.key);
        prop_assert_eq!(
            rebuild(&missing_rec, NAMESPACE, TENANT, Some(epoch1), &dispatch).unwrap_err(),
            RebuildError::MissingRecord { key: rec0.key.clone() }
        );

        // 2. Undecodable record bytes -> UndecodableRecord.
        let mut corrupt_rec = h.bucket.clone();
        corrupt_rec.insert(rec0.key.clone(), b"not-valid-cbor-envelope".to_vec());
        prop_assert_eq!(
            rebuild(&corrupt_rec, NAMESPACE, TENANT, Some(epoch1), &dispatch).unwrap_err(),
            RebuildError::UndecodableRecord { key: rec0.key.clone() }
        );

        // 3. Missing predecessor manifest -> MissingManifest { epoch: epoch0 }.
        let mut missing_prev = h.bucket.clone();
        missing_prev.remove(&h.layout.manifest_key(epoch0));
        prop_assert_eq!(
            rebuild(&missing_prev, NAMESPACE, TENANT, Some(epoch1), &dispatch).unwrap_err(),
            RebuildError::MissingManifest { epoch: epoch0 }
        );

        // 4. Misplaced manifest under a different scope -> MisplacedManifest.
        let other_layout = Layout::new("other-ns", TENANT);
        let mut misplaced = BTreeMap::new();
        let manifest_bytes = h.bucket.get(&h.layout.manifest_key(epoch0)).unwrap().clone();
        let wrong_key = other_layout.manifest_key(epoch0);
        misplaced.insert(wrong_key.clone(), manifest_bytes);
        prop_assert_eq!(
            rebuild(&misplaced, "other-ns", TENANT, Some(epoch0), &dispatch).unwrap_err(),
            RebuildError::MisplacedManifest { key: wrong_key }
        );
    }
}
