//! Property-based audit tests for `id_store::vfs_manifest`.
//!
//! Validates `EpochKey` fold-order / text round-trips and strict parse
//! rejection, `path_segment` RFC 3986 percent-encoding injectivity and
//! `Layout` key invariants, `ManifestCursor::epoch` dominance,
//! `ManifestBody::sign` + `Manifest::read` canonical JSON and Ed25519
//! verification / tamper rejection, `ManifestBody::check_order` invariants,
//! and `verify_chain` genesis, scope, and linkage checks.

use ed25519_dalek::SigningKey;
use id_store::vfs_manifest::{
    EpochKey, Layout, Manifest, ManifestBody, ManifestCursor, ManifestError, ManifestRecord,
    PreviousManifest, RECORDS_DIR, RecordKind, SNAPSHOTS_DIR, path_segment, verify_chain,
};
use id_store::vfs_rows::ProjectionSummary;
use proptest::prelude::*;

fn map_manifest_err(err: ManifestError) -> TestCaseError {
    TestCaseError::fail(format!("unexpected ManifestError: {err:?}"))
}

fn epoch_key_strategy() -> impl Strategy<Value = EpochKey> {
    prop_oneof![
        any::<u64>().prop_map(EpochKey::snapshot),
        (any::<u64>(), any::<u64>()).prop_map(|(basis, seq)| EpochKey::tombstone(basis, seq)),
    ]
}

fn build_record(order: EpochKey, idx: usize) -> ManifestRecord {
    let kind = if order.rank == 0 {
        RecordKind::Snapshot
    } else {
        RecordKind::Tombstone
    };
    ManifestRecord {
        id: format!("id-{idx}-{}", order.to_text()),
        key: format!("vfs-records/ns/t/{idx}.cbor"),
        kind,
        order,
    }
}

fn build_valid_body(
    namespace: &str,
    tenant_scope: &str,
    base_gen: u64,
    tombstone_count: usize,
    previous: Option<PreviousManifest>,
) -> ManifestBody {
    let snap_epoch = EpochKey::snapshot(base_gen);
    let mut records = Vec::with_capacity(1 + tombstone_count);
    records.push(build_record(snap_epoch, 0));
    let mut last_epoch = snap_epoch;
    let mut last_tombstone_basis = None;
    let mut last_tombstone_sequence = None;
    for step in 1..=tombstone_count {
        let seq = u64::try_from(step).unwrap_or(1);
        let tomb_epoch = EpochKey::tombstone(base_gen, seq);
        records.push(build_record(tomb_epoch, step));
        last_epoch = tomb_epoch;
        last_tombstone_basis = Some(base_gen);
        last_tombstone_sequence = Some(seq);
    }

    ManifestBody {
        cursor: ManifestCursor {
            head_generation: base_gen,
            head_snapshot_id: format!("snap-{base_gen}"),
            last_tombstone_basis,
            last_tombstone_sequence,
        },
        epoch: last_epoch,
        namespace: namespace.to_owned(),
        tenant_scope: tenant_scope.to_owned(),
        offline: None,
        previous,
        projection: ProjectionSummary {
            rows: records.len(),
            digest: format!("sha256:{}", "a".repeat(64)),
        },
        records,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn epoch_key_text_roundtrip_order_preservation_and_invalid_parse(
        a in epoch_key_strategy(),
        b in epoch_key_strategy(),
        nonzero_seq in 1u64..=u64::MAX,
        bad_rank in 2u8..=9u8,
    ) {
        let ta = a.to_text();
        let tb = b.to_text();
        prop_assert_eq!(ta.len(), 43);
        prop_assert_eq!(tb.len(), 43);
        prop_assert_eq!(EpochKey::parse(&ta).map_err(map_manifest_err)?, a);
        prop_assert_eq!(EpochKey::parse(&tb).map_err(map_manifest_err)?, b);
        prop_assert_eq!(a.cmp(&b), ta.cmp(&tb));

        // Snapshot with nonzero sequence is rejected.
        let bad_snap = format!("{:020}.0.{:020}", a.generation, nonzero_seq);
        prop_assert!(matches!(
            EpochKey::parse(&bad_snap),
            Err(ManifestError::Field { field: "epoch", .. })
        ), "expected Field");

        // Rank outside 0..=1 is rejected.
        let bad_rank_str = format!("{:020}.{bad_rank}.{:020}", a.generation, 0u64);
        prop_assert!(matches!(
            EpochKey::parse(&bad_rank_str),
            Err(ManifestError::Field { field: "epoch", .. })
        ), "expected Field");

        // Overflowing 20-digit decimal (> u64::MAX) is rejected.
        let overflow_str = "99999999999999999999.0.00000000000000000000";
        prop_assert!(matches!(
            EpochKey::parse(overflow_str),
            Err(ManifestError::Field { field: "epoch", .. })
        ), "expected Field");

        // Short width or extra segment is rejected.
        prop_assert!(EpochKey::parse("0.0.0").is_err());
        let ta_key = format!("{}.0", "ta");
        prop_assert!(EpochKey::parse(&ta_key).is_err());
    }

    #[test]
    fn path_segment_rfc3986_encoding_and_layout_key_invariants(
        ns in "[a-zA-Z0-9/_~.% -]{0,24}",
        tenant in "[a-zA-Z0-9/_~.% -]{0,24}",
        other in "[a-zA-Z0-9/_~.% -]{0,24}",
        epoch in epoch_key_strategy(),
    ) {
        let enc_ns = path_segment(&ns);
        let enc_other = path_segment(&other);

        // Encoded segment contains only unreserved ASCII or uppercase %XX escapes.
        let bytes = enc_ns.as_bytes();
        let mut idx = 0;
        while idx < bytes.len() {
            let b = bytes[idx];
            if b == b'%' {
                prop_assert!(idx + 2 < bytes.len());
                prop_assert!(matches!(bytes[idx + 1], b'0'..=b'9' | b'A'..=b'F'), "byte is an uppercase hex digit");
                prop_assert!(matches!(bytes[idx + 2], b'0'..=b'9' | b'A'..=b'F'), "byte is an uppercase hex digit");
                idx += 3;
            } else {
                prop_assert!(b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~'));
                idx += 1;
            }
        }

        // Injectivity: distinct inputs produce distinct encoded segments.
        prop_assert_eq!(ns == other, enc_ns == enc_other);

        let layout = Layout::new(&ns, &tenant);
        let m_prefix = layout.manifests_prefix();
        let m_key = layout.manifest_key(epoch);
        let s_obj_key = layout.snapshot_object_key(epoch);
        prop_assert!(m_prefix.starts_with(SNAPSHOTS_DIR));
        prop_assert!(m_key.starts_with(&m_prefix));
        prop_assert!(m_key.ends_with(&format!("/{}/manifest.json", epoch.to_text())), "manifest key ends with the epoch manifest path");
        prop_assert!(s_obj_key.starts_with(&m_prefix));
        prop_assert!(s_obj_key.ends_with(&format!("vfs_locations-{}.parquet", epoch.to_text())), "snapshot object key ends with the epoch parquet name");
        prop_assert!(layout.snapshots_prefix().starts_with(RECORDS_DIR));
        prop_assert!(layout.tombstones_prefix().starts_with(RECORDS_DIR));
    }

    #[test]
    fn manifest_cursor_epoch_takes_max_of_head_and_tombstone(
        head_gen in any::<u64>(),
        tomb in prop::option::of((any::<u64>(), any::<u64>())),
    ) {
        let (last_tombstone_basis, last_tombstone_sequence) = match tomb {
            Some((b, s)) => (Some(b), Some(s)),
            None => (None, None),
        };
        let cursor = ManifestCursor {
            head_generation: head_gen,
            head_snapshot_id: "snap-id".to_owned(),
            last_tombstone_basis,
            last_tombstone_sequence,
        };
        let head = EpochKey::snapshot(head_gen);
        let expected = match tomb {
            Some((b, s)) => head.max(EpochKey::tombstone(b, s)),
            None => head,
        };
        prop_assert_eq!(cursor.epoch(), expected);
    }

    #[test]
    fn manifest_sign_read_roundtrip_and_tamper_noncanonical_rejection(
        ns in "[a-z][a-z0-9-]{0,12}",
        tenant in "[a-z][a-z0-9-]{0,12}",
        signer_name in "[a-z][a-z0-9-]{0,12}",
        seed in any::<[u8; 32]>(),
        base_gen in 1u64..=1_000,
        tombstone_count in 0usize..=3,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let body = build_valid_body(&ns, &tenant, base_gen, tombstone_count, None);
        body.check_order().map_err(map_manifest_err)?;

        let bytes = body.sign(&signer_name, &key);
        prop_assert_eq!(body.sign(&signer_name, &key), bytes.clone());

        let parsed = Manifest::read(&bytes).map_err(map_manifest_err)?;
        prop_assert_eq!(&parsed.body, &body);
        prop_assert_eq!(&parsed.signer, &signer_name);
        prop_assert_eq!(parsed.key, key.verifying_key().to_bytes());
        prop_assert!(parsed.id.starts_with("sha256:"));
        prop_assert_eq!(parsed.id.len(), 71);

        // Non-canonical JSON (trailing space) is rejected.
        let mut with_space = bytes.clone();
        with_space.push(b' ');
        prop_assert_eq!(Manifest::read(&with_space), Err(ManifestError::NotCanonical));

        // Non-JSON bytes are rejected.
        prop_assert_eq!(Manifest::read(b"not-json{"), Err(ManifestError::NotJson));

        // Signing with an empty signer label fails read-back validation.
        let empty_signer_bytes = body.sign("", &key);
        prop_assert!(matches!(
            Manifest::read(&empty_signer_bytes),
            Err(ManifestError::Field {
                field: "signature.signer",
                ..
            })
        ), "expected Field");

        // Flipping one hex character in the Ed25519 signature fails signature verification.
        let text = String::from_utf8(bytes)
            .map_err(|err| TestCaseError::fail(format!("manifest bytes not utf8: {err}")))?;
        let needle = "\"value\":\"";
        let start = text
            .find(needle)
            .ok_or_else(|| TestCaseError::fail("missing signature value field"))?
            + needle.len();
        let mut tampered = text.into_bytes();
        tampered[start] = if tampered[start] == b'0' { b'1' } else { b'0' };
        prop_assert_eq!(Manifest::read(&tampered), Err(ManifestError::BadSignature));
    }

    #[test]
    fn manifest_body_check_order_rejects_empty_unsorted_and_mismatched_epochs(
        base_gen in 2u64..=1_000,
    ) {
        // Empty records rejected.
        let mut empty_body = build_valid_body("docs", "t1", base_gen, 0, None);
        empty_body.records.clear();
        prop_assert!(matches!(empty_body.check_order(), Err(ManifestError::Order(_))), "expected Order");

        // Duplicate/unsorted records rejected.
        let mut dup_body = build_valid_body("docs", "t1", base_gen, 1, None);
        dup_body.records[0].order = dup_body.records[1].order;
        prop_assert!(matches!(dup_body.check_order(), Err(ManifestError::Order(_))), "expected Order");

        // Last record epoch mismatch rejected.
        let mut bad_last = build_valid_body("docs", "t1", base_gen, 0, None);
        bad_last.epoch = EpochKey::snapshot(base_gen + 1);
        prop_assert!(matches!(bad_last.check_order(), Err(ManifestError::Order(_))), "expected Order");

        // Cursor epoch mismatch rejected.
        let mut bad_cursor = build_valid_body("docs", "t1", base_gen, 0, None);
        bad_cursor.cursor.head_generation = base_gen - 1;
        prop_assert!(matches!(bad_cursor.check_order(), Err(ManifestError::Order(_))), "expected Order");

        // First record not strictly after previous.epoch rejected.
        let bad_prev = build_valid_body(
            "docs",
            "t1",
            base_gen,
            0,
            Some(PreviousManifest {
                epoch: EpochKey::snapshot(base_gen),
                manifest_id: format!("sha256:{}", "b".repeat(64)),
            }),
        );
        prop_assert!(matches!(bad_prev.check_order(), Err(ManifestError::Order(_))), "expected Order");
    }

    #[test]
    fn verify_chain_accepts_valid_multi_manifest_chains_and_rejects_breaks(
        chain_len in 2usize..=5,
        seed in any::<[u8; 32]>(),
        tomb_per_step in 0usize..=2,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let mut chain = Vec::with_capacity(chain_len);
        let mut prev: Option<PreviousManifest> = None;

        for idx in 0..chain_len {
            let generation = u64::try_from(idx + 1).unwrap_or(1);
            let body = build_valid_body("docs", "tenant-1", generation, tomb_per_step, prev.clone());
            let bytes = body.sign("node-1", &key);
            let manifest = Manifest::read(&bytes).map_err(map_manifest_err)?;
            prev = Some(PreviousManifest {
                epoch: manifest.body.epoch,
                manifest_id: manifest.id.clone(),
            });
            chain.push(manifest);
        }

        // Valid genesis-first chain passes.
        verify_chain(&chain).map_err(map_manifest_err)?;

        // Empty chain rejected at position 0.
        prop_assert!(matches!(
            verify_chain(&[]),
            Err(ManifestError::Chain { position: 0, .. })
        ), "expected Chain");

        // Non-genesis first manifest rejected at position 0.
        prop_assert!(matches!(
            verify_chain(&chain[1..]),
            Err(ManifestError::Chain { position: 0, .. })
        ), "expected Chain");

        // Scope change at index 1 rejected at position 1.
        let mut bad_scope = chain.clone();
        bad_scope[1].body.namespace = "other-ns".to_owned();
        prop_assert!(matches!(
            verify_chain(&bad_scope),
            Err(ManifestError::Chain { position: 1, .. })
        ), "expected Chain");

        // Missing previous on index 1 rejected at position 1.
        let mut missing_prev = chain.clone();
        missing_prev[1].body.previous = None;
        prop_assert!(matches!(
            verify_chain(&missing_prev),
            Err(ManifestError::Chain { position: 1, .. })
        ), "expected Chain");

        // Wrong previous.manifest_id on index 1 rejected at position 1.
        let mut bad_prev_id = chain.clone();
        if let Some(p) = &mut bad_prev_id[1].body.previous {
            p.manifest_id = format!("sha256:{}", "f".repeat(64));
        }
        prop_assert!(matches!(
            verify_chain(&bad_prev_id),
            Err(ManifestError::Chain { position: 1, .. })
        ), "expected Chain");
    }
}
