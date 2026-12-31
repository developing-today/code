//! Property-based audit invariants for `id_store::vfs_rebuild` (#18488, #14178, #4405).
//!
//! Producer telemetry:
//! - Model: Gemini (session runtime exposes only the generic name `Gemini`)
//! - Timestamp: 2026-12-29T22:31:56Z (2026-12-29T16:31:56-0600 America/Chicago)
//! - Selection seed: `Gemini|2026-12-29T22:31:56Z|2026-12-29T16:31:56-0600`
//! - Target module: `pkgs/id/crates/id-store/src/vfs_rebuild.rs`
//!
//! Covers complementary invariants not exercised by unit or earlier proptest suites:
//! 1. `BucketObjects::list` contract invariance under shuffled, duplicated, non-prefix,
//!    and invalid-epoch noise keys.
//! 2. Pinned `at: Some(latest)` equivalence with `at: None` and `Rebuilt::head()` across
//!    all `TypedLocator` kinds (`r2`, `laptop`, `drive`) and `AccessClass` tokens
//!    (`public`, `scope`, `stored_unverified`), including `Delete` and `Stale` tombstones.
//! 3. `RebuildError::RecordIdMismatch` (validly encoded swapped record) and
//!    `RebuildError::RecordOrderMismatch` (re-signed shifted epoch/record order).
//! 4. `RebuildError::CursorMismatch` and `RebuildError::ProjectionMismatch` on tampered
//!    re-signed head manifests.
//! 5. `RebuildError::UndecodableRecord` (invalid CBOR bytes) and
//!    `RebuildError::MissingRecord` across snapshot and tombstone records.
//! 6. `RebuildError` `Display`, `std::error::Error`, `Clone`, `PartialEq`, `Eq`, and
//!    `Debug` invariants across error variants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;
use std::error::Error;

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
const NAMESPACE: &str = "atlas-vfs-rebuild-audit";
const TENANT: &str = "tenant:vfs-rebuild-audit";
const SIGNER: &str = "vfs-rebuild-audit-signer";

fn signing_key() -> SigningKey {
    SigningKey::from_bytes(&[29u8; 32])
}

fn text_val(value: &str) -> Value {
    Value::Text(value.to_owned())
}

#[derive(Debug, Clone)]
struct AuditItem {
    content: ContentId,
    locator: String,
    access_class: String,
    observed_at: u64,
}

impl AuditItem {
    fn new(seed: u8, kind_idx: u8, class_idx: u8, suffix: u16, observed_at: u64) -> Self {
        let content = ContentId::of_bytes(PROFILE, &[seed; 16]).unwrap();
        let locator = match kind_idx % 3 {
            0 => format!("r2/audit/acct-bucket/obj-{suffix:04x}"),
            1 => format!("laptop/dev-audit/file-{suffix:04x}"),
            _ => format!("drive/audit/item-{suffix:04x}/https://example.invalid/item-{suffix:04x}"),
        };
        let access_class = match class_idx % 3 {
            0 => "public".to_owned(),
            1 => "scope".to_owned(),
            _ => "stored_unverified".to_owned(),
        };
        Self {
            content,
            locator,
            access_class,
            observed_at,
        }
    }

    fn assertion(&self) -> Value {
        let mut entries: Vec<(&str, Value)> = vec![
            ("access_class", text_val(&self.access_class)),
            (
                "content_id",
                Value::Map(vec![
                    (
                        text_val("digest"),
                        Value::Bytes(self.content.digest().to_vec()),
                    ),
                    (
                        text_val("profile"),
                        text_val(self.content.profile().token()),
                    ),
                ]),
            ),
            ("locator", text_val(&self.locator)),
            ("namespace", text_val(NAMESPACE)),
            ("observed_at", Value::UInt(self.observed_at)),
            ("signer", text_val(SIGNER)),
            ("tenant_scope", text_val(TENANT)),
        ];
        entries.sort_by(|left, right| {
            left.0
                .len()
                .cmp(&right.0.len())
                .then_with(|| left.0.cmp(right.0))
        });
        Value::Map(entries.into_iter().map(|(k, v)| (text_val(k), v)).collect())
    }
}

struct AuditHarness {
    bucket: BTreeMap<String, Vec<u8>>,
    layout: Layout,
    index: LocationIndex,
    table: PresentationTable,
    next_generation: u64,
    head: Option<SnapshotId>,
    next_sequence: u64,
    pending: Vec<ManifestRecord>,
    previous: Option<PreviousManifest>,
    sealed: Vec<(
        EpochKey,
        ManifestBody,
        Vec<VfsRow>,
        ProjectionSummary,
        ManifestCursor,
    )>,
}

impl AuditHarness {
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

    fn snapshot(&mut self, items: &[AuditItem]) -> (ManifestRecord, Vec<u8>) {
        let mut view = BTreeMap::new();
        view.insert(
            "locations".to_owned(),
            Value::Array(items.iter().map(AuditItem::assertion).collect()),
        );
        let payload = encode_view(&view).unwrap();
        let key = signing_key();
        let body = SidecarBodyV1::for_payload(
            ContentId::of_bytes(PROFILE, b"vfs-rebuild-audit-subject").unwrap(),
            NAMESPACE.to_owned(),
            TENANT.to_owned(),
            self.next_generation,
            self.head,
            1_760_000_000_000 + self.next_generation,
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
        let bytes = envelope.canonical_bytes().unwrap();
        self.bucket.insert(record.key.clone(), bytes.clone());
        self.head = Some(envelope.snapshot_id().unwrap());
        self.next_generation += 1;
        self.pending.push(record.clone());
        (record, bytes)
    }

    fn tombstone(&mut self, target: &AuditItem, kind: TombstoneKind) -> (ManifestRecord, Vec<u8>) {
        let sequence = self.next_sequence;
        self.next_sequence += 1;
        let key = signing_key();
        let body = TombstoneBodyV1 {
            basis_generation: self.next_generation - 1,
            content_id: target.content,
            domain_context: TOMBSTONE_DOMAIN.to_owned(),
            kind,
            locator: TypedLocator::parse_tagged(&target.locator).unwrap(),
            namespace_id: NAMESPACE.to_owned(),
            observed_at: 1_860_000_000_000 + sequence,
            sequence,
            signer_id: SIGNER.to_owned(),
            key: key.verifying_key().to_bytes(),
            suite: "ed25519".to_owned(),
            tenant_scope: TENANT.to_owned(),
        };
        let tomb = LocationTombstoneV1::sign(body, &key).unwrap();
        self.index.apply_tombstone(&tomb).unwrap();
        let record = ManifestRecord::for_tombstone(&self.layout, &tomb).unwrap();
        let bytes = tomb.canonical_bytes().unwrap();
        self.bucket.insert(record.key.clone(), bytes.clone());
        self.pending.push(record.clone());
        (record, bytes)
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
        self.sealed.push((epoch, body, rows, summary, cursor));
        epoch
    }
}

/// Custom `BucketObjects` wrapper that reverses `list()` output, duplicates keys,
/// and injects unrelated or malformed keys to test `manifest_epochs` resilience.
struct NoisyBucket {
    inner: BTreeMap<String, Vec<u8>>,
    duplicates: usize,
    extra_keys: Vec<String>,
}

impl BucketObjects for NoisyBucket {
    fn list(&self, prefix: &str) -> Vec<String> {
        let mut keys = self.inner.list(prefix);
        keys.reverse();
        let mut out = Vec::new();
        for _ in 0..=self.duplicates {
            out.extend(keys.iter().cloned());
        }
        out.extend(self.extra_keys.iter().cloned());
        out
    }

    fn get(&self, key: &str) -> Option<Vec<u8>> {
        self.inner.get(key).cloned()
    }
}

fn arb_item() -> impl Strategy<Value = AuditItem> {
    (
        any::<u8>(),
        0u8..3u8,
        0u8..3u8,
        any::<u16>(),
        1_700_000_000_000u64..1_800_000_000_000u64,
    )
        .prop_map(|(seed, kind_idx, class_idx, suffix, observed_at)| {
            AuditItem::new(seed, kind_idx, class_idx, suffix, observed_at)
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_bucket_objects_list_order_duplicates_and_noise_invariance(
        epochs in prop::collection::vec(prop::collection::vec(arb_item(), 1..=3), 1..=3),
        duplicates in 0usize..=3usize,
    ) {
        let mut harness = AuditHarness::new();
        for items in &epochs {
            harness.snapshot(items);
            harness.seal();
        }
        let prefix = harness.layout.manifests_prefix();
        let noisy = NoisyBucket {
            inner: harness.bucket.clone(),
            duplicates,
            extra_keys: vec![
                "unrelated/prefix/manifest.json".to_owned(),
                format!("{prefix}not-an-epoch/manifest.json"),
                format!("{prefix}00000000000000000000-00000000000000000000/export.parquet"),
                format!("{prefix}00000000000000000000-00000000000000000000/nested/manifest.json"),
            ],
        };
        let dispatch = ProfileDispatch::default();

        let clean_latest = rebuild(&harness.bucket, NAMESPACE, TENANT, None, &dispatch).unwrap();
        let noisy_latest = rebuild(&noisy, NAMESPACE, TENANT, None, &dispatch).unwrap();
        prop_assert_eq!(&noisy_latest.rows, &clean_latest.rows);
        prop_assert_eq!(&noisy_latest.projection, &clean_latest.projection);
        prop_assert_eq!(&noisy_latest.cursor, &clean_latest.cursor);
        prop_assert_eq!(noisy_latest.chain.len(), clean_latest.chain.len());
        prop_assert_eq!(
            noisy_latest.head().map(|m| m.body.epoch),
            clean_latest.head().map(|m| m.body.epoch),
        );

        for (epoch, _, expected_rows, expected_summary, expected_cursor) in &harness.sealed {
            let pinned = rebuild(&noisy, NAMESPACE, TENANT, Some(*epoch), &dispatch).unwrap();
            prop_assert_eq!(&pinned.rows, expected_rows);
            prop_assert_eq!(&pinned.projection, expected_summary);
            prop_assert_eq!(&pinned.cursor, expected_cursor);
            prop_assert_eq!(pinned.head().map(|m| m.body.epoch), Some(*epoch));
        }
    }

    #[test]
    fn prop_pinned_epoch_matches_latest_and_head_accessor(
        first_batch in prop::collection::vec(arb_item(), 1..=3),
        second_batch in prop::collection::vec(arb_item(), 1..=2),
        use_stale in any::<bool>(),
    ) {
        let mut harness = AuditHarness::new();
        harness.snapshot(&first_batch);
        let first_epoch = harness.seal();

        let kind = if use_stale {
            TombstoneKind::Stale
        } else {
            TombstoneKind::Delete
        };
        harness.tombstone(&first_batch[0], kind);
        harness.snapshot(&second_batch);
        let latest_epoch = harness.seal();

        let dispatch = ProfileDispatch::default();
        let via_none = rebuild(&harness.bucket, NAMESPACE, TENANT, None, &dispatch).unwrap();
        let via_pinned =
            rebuild(&harness.bucket, NAMESPACE, TENANT, Some(latest_epoch), &dispatch).unwrap();

        prop_assert_eq!(&via_none.rows, &via_pinned.rows);
        prop_assert_eq!(&via_none.projection, &via_pinned.projection);
        prop_assert_eq!(&via_none.cursor, &via_pinned.cursor);
        prop_assert_eq!(via_none.chain.len(), 2);
        prop_assert_eq!(via_none.head().map(|m| m.body.epoch), Some(latest_epoch));
        prop_assert_eq!(via_pinned.head().map(|m| m.body.epoch), Some(latest_epoch));

        let at_first =
            rebuild(&harness.bucket, NAMESPACE, TENANT, Some(first_epoch), &dispatch).unwrap();
        prop_assert_eq!(at_first.chain.len(), 1);
        prop_assert_eq!(at_first.head().map(|m| m.body.epoch), Some(first_epoch));
    }

    #[test]
    fn prop_record_id_and_order_mismatch_rejected(
        first in arb_item(),
        second in arb_item(),
        shift in 1u64..=100u64,
    ) {
        let dispatch = ProfileDispatch::default();

        // Case A: swap snapshot bytes with another validly-encoded snapshot -> RecordIdMismatch.
        let mut swap_harness = AuditHarness::new();
        let (rec_zero, _) = swap_harness.snapshot(&[first.clone()]);
        let (_, bytes_one) = swap_harness.snapshot(&[second]);
        swap_harness.seal();
        swap_harness.bucket.insert(rec_zero.key.clone(), bytes_one);
        let err = rebuild(&swap_harness.bucket, NAMESPACE, TENANT, None, &dispatch).unwrap_err();
        prop_assert_eq!(err, RebuildError::RecordIdMismatch { key: rec_zero.key });

        // Case B: shift ManifestRecord::order & body.epoch in a freshly signed manifest -> RecordOrderMismatch.
        let mut order_harness = AuditHarness::new();
        let (rec, _) = order_harness.snapshot(&[first]);
        let orig_epoch = order_harness.seal();
        let (_, mut body, _, _, _) = order_harness.sealed.pop().unwrap();
        let shifted_epoch = EpochKey::snapshot(shift);
        body.epoch = shifted_epoch;
        body.records[0].order = shifted_epoch;
        body.cursor.head_generation = shift;
        let resigned = body.sign(SIGNER, &signing_key());
        order_harness.bucket.remove(&order_harness.layout.manifest_key(orig_epoch));
        order_harness
            .bucket
            .insert(order_harness.layout.manifest_key(shifted_epoch), resigned);
        let err = rebuild(&order_harness.bucket, NAMESPACE, TENANT, None, &dispatch).unwrap_err();
        prop_assert_eq!(err, RebuildError::RecordOrderMismatch { key: rec.key });
    }

    #[test]
    fn prop_cursor_and_projection_mismatch_rejected(
        item in arb_item(),
        cursor_tag in "[a-z0-9]{1,8}",
        row_delta in 1usize..=50usize,
    ) {
        let dispatch = ProfileDispatch::default();

        // Case A: tampered head_snapshot_id on re-signed head manifest (keeping cursor.epoch() == body.epoch) -> CursorMismatch.
        let mut cursor_harness = AuditHarness::new();
        cursor_harness.snapshot(&[item.clone()]);
        let epoch = cursor_harness.seal();
        let (_, mut cursor_body, _, _, _) = cursor_harness.sealed.pop().unwrap();
        cursor_body.cursor.head_snapshot_id =
            format!("{}-tampered-{cursor_tag}", cursor_body.cursor.head_snapshot_id);
        cursor_harness.bucket.insert(
            cursor_harness.layout.manifest_key(epoch),
            cursor_body.sign(SIGNER, &signing_key()),
        );
        let err = rebuild(&cursor_harness.bucket, NAMESPACE, TENANT, None, &dispatch).unwrap_err();
        prop_assert_eq!(err, RebuildError::CursorMismatch);

        // Case B: tampered projection row count on re-signed head manifest -> ProjectionMismatch.
        let mut proj_harness = AuditHarness::new();
        proj_harness.snapshot(&[item]);
        let proj_epoch = proj_harness.seal();
        let (_, mut proj_body, _, true_summary, _) = proj_harness.sealed.pop().unwrap();
        let tampered_summary = ProjectionSummary {
            rows: true_summary.rows.saturating_add(row_delta),
            digest: true_summary.digest.clone(),
        };
        proj_body.projection = tampered_summary.clone();
        proj_harness.bucket.insert(
            proj_harness.layout.manifest_key(proj_epoch),
            proj_body.sign(SIGNER, &signing_key()),
        );
        let err = rebuild(&proj_harness.bucket, NAMESPACE, TENANT, None, &dispatch).unwrap_err();
        prop_assert_eq!(
            err,
            RebuildError::ProjectionMismatch {
                expected: tampered_summary,
                actual: true_summary,
            }
        );
    }

    #[test]
    fn prop_undecodable_and_missing_record_rejected(
        item in arb_item(),
        garbage_tail in prop::collection::vec(any::<u8>(), 0..=24),
        target_tombstone in any::<bool>(),
    ) {
        let dispatch = ProfileDispatch::default();
        let mut harness = AuditHarness::new();
        let (snap_rec, _) = harness.snapshot(&[item.clone()]);
        let (tomb_rec, _) = harness.tombstone(&item, TombstoneKind::Delete);
        harness.seal();

        let target_key = if target_tombstone {
            tomb_rec.key
        } else {
            snap_rec.key
        };

        // Invalid CBOR initial byte 0x1c guarantees decode failure.
        let mut bad_bytes = vec![0x1cu8];
        bad_bytes.extend(garbage_tail);
        let mut corrupt_bucket = harness.bucket.clone();
        corrupt_bucket.insert(target_key.clone(), bad_bytes);
        let err = rebuild(&corrupt_bucket, NAMESPACE, TENANT, None, &dispatch).unwrap_err();
        prop_assert_eq!(err, RebuildError::UndecodableRecord { key: target_key.clone() });

        let mut missing_bucket = harness.bucket;
        missing_bucket.remove(&target_key);
        let err = rebuild(&missing_bucket, NAMESPACE, TENANT, None, &dispatch).unwrap_err();
        prop_assert_eq!(err, RebuildError::MissingRecord { key: target_key });
    }

    #[test]
    fn prop_rebuild_error_display_and_std_error_invariants(
        key in "[a-z0-9/_-]{1,32}",
        epoch_gen in any::<u64>(),
        expected_rows in 0usize..1000usize,
        actual_rows in 0usize..1000usize,
    ) {
        let epoch = EpochKey::snapshot(epoch_gen);
        let expected = ProjectionSummary {
            rows: expected_rows,
            digest: "sha256:expected".to_owned(),
        };
        let actual = ProjectionSummary {
            rows: actual_rows,
            digest: "sha256:actual".to_owned(),
        };
        let cases: Vec<(RebuildError, String)> = vec![
            (RebuildError::NoManifest, "no manifest".to_owned()),
            (RebuildError::MissingManifest { epoch }, epoch.to_text()),
            (RebuildError::MisplacedManifest { key: key.clone() }, key.clone()),
            (RebuildError::MissingRecord { key: key.clone() }, key.clone()),
            (RebuildError::UndecodableRecord { key: key.clone() }, key.clone()),
            (RebuildError::RecordIdMismatch { key: key.clone() }, key.clone()),
            (RebuildError::RecordOrderMismatch { key: key.clone() }, key.clone()),
            (RebuildError::CursorMismatch, "cursor".to_owned()),
            (
                RebuildError::ProjectionMismatch { expected, actual },
                "sha256:actual".to_owned(),
            ),
        ];

        for (err, needle) in cases {
            let rendered = err.to_string();
            prop_assert!(!rendered.is_empty());
            prop_assert!(rendered.contains(&needle));
            prop_assert!(err.source().is_none());
            let cloned = err.clone();
            prop_assert_eq!(&cloned, &err);
            let err_debug = format!("{:?}", err);
            prop_assert!(!err_debug.is_empty());
        }
    }
}
