//! Spec-derived test table for `id::holders` (Refs #20793, #20785).

use std::time::{Duration, Instant};

use id::holders::{
    HOLDER_ANNOUNCEMENT_CAP, HeldRanges, HolderAnnouncement, ProviderTable, announce,
    is_public_world,
};
use iroh_base::{EndpointId, SecretKey};
use iroh_blobs::Hash;

fn endpoint(seed: u8) -> EndpointId {
    SecretKey::from_bytes(&[seed; 32]).public()
}

fn blob_hash(idx: u32) -> Hash {
    let mut bytes = [0_u8; 32];
    bytes[..4].copy_from_slice(&idx.to_be_bytes());
    Hash::from(bytes)
}

#[test]
fn holders_public_world_classification_table() {
    let cases: &[(&str, bool)] = &[
        ("public", true),
        ("public:", true),
        ("public:lobby", true),
        ("public:nested:room", true),
        ("", false),
        ("private", false),
        ("private:lobby", false),
        ("public_lobby", false),
        ("PUBLIC", false),
        ("PUBLIC:lobby", false),
        ("world:public:lobby", false),
    ];

    for &(world, expected) in cases {
        assert_eq!(is_public_world(world), expected, "world={world:?}");
    }
}

#[test]
fn holders_announcement_cap_and_serde_table() -> Result<(), String> {
    assert_eq!(HOLDER_ANNOUNCEMENT_CAP, 256);
    let node = endpoint(7);

    let cap_cases: &[(usize, usize, bool)] = &[
        (0, 0, false),
        (1, 1, false),
        (HOLDER_ANNOUNCEMENT_CAP, HOLDER_ANNOUNCEMENT_CAP, false),
        (HOLDER_ANNOUNCEMENT_CAP + 1, HOLDER_ANNOUNCEMENT_CAP, true),
        (HOLDER_ANNOUNCEMENT_CAP + 19, HOLDER_ANNOUNCEMENT_CAP, true),
    ];

    for &(input_len, expected_len, expected_truncated) in cap_cases {
        let hashes: Vec<Hash> = (0..input_len as u32).map(blob_hash).collect();
        let ann = HolderAnnouncement::new(node, Some("public:w".to_owned()), hashes.clone(), 123);
        assert_eq!(ann.hashes.len(), expected_len, "new len={input_len}");
        assert_eq!(ann.truncated, expected_truncated, "new trunc={input_len}");
        assert!(ann.ranges.is_empty());
        assert_eq!(ann.timestamp_secs, 123);

        let pairs: Vec<(Hash, HeldRanges)> = hashes
            .into_iter()
            .map(|h| (h, HeldRanges::Complete))
            .collect();
        let ann_r = HolderAnnouncement::new_with_ranges(node, None, pairs, 456);
        assert_eq!(ann_r.hashes.len(), expected_len, "ranges len={input_len}");
        assert_eq!(
            ann_r.ranges.len(),
            expected_len,
            "ranges pair len={input_len}"
        );
        assert_eq!(
            ann_r.truncated, expected_truncated,
            "ranges trunc={input_len}"
        );
        for (h, (rh, _)) in ann_r.hashes.iter().zip(ann_r.ranges.iter()) {
            assert_eq!(h, rh);
        }
    }

    let ann = announce(node, Some("public".to_owned()), vec![blob_hash(1)]);
    assert_eq!(ann.node_id, node);
    assert_eq!(ann.world.as_deref(), Some("public"));
    assert_eq!(ann.hashes, vec![blob_hash(1)]);
    assert!(!ann.truncated);

    // Verify JSON roundtrip, #[serde(default)] for ranges, and deny_unknown_fields.
    let mut val = serde_json::to_value(&ann)
        .map_err(|error| format!("serialize HolderAnnouncement: {error}"))?;
    assert_eq!(
        serde_json::from_value::<HolderAnnouncement>(val.clone())
            .map_err(|error| format!("roundtrip HolderAnnouncement: {error}"))?,
        ann
    );
    let mut without_ranges = val.clone();
    without_ranges
        .as_object_mut()
        .ok_or_else(|| "serialized HolderAnnouncement was not a JSON object".to_owned())?
        .remove("ranges");
    let decoded_default: HolderAnnouncement =
        serde_json::from_value(without_ranges)
            .map_err(|error| format!("ranges defaults to empty: {error}"))?;
    assert!(decoded_default.ranges.is_empty());

    val.as_object_mut()
        .ok_or_else(|| "serialized HolderAnnouncement was not a JSON object".to_owned())?
        .insert("extra_field".to_owned(), serde_json::json!(true));
    assert!(serde_json::from_value::<HolderAnnouncement>(val).is_err());
    Ok(())
}

#[test]
fn holders_provider_table_scoping_replacement_and_staleness() {
    let table = ProviderTable::new();
    assert!(table.is_empty());
    assert_eq!(table.len(), 0);
    assert_eq!(table.hash_count(None), 0);

    let n1 = endpoint(1);
    let n2 = endpoint(2);
    let h1 = blob_hash(10);
    let h2 = blob_hash(20);
    let h3 = blob_hash(30);

    let now = Instant::now();
    let older = now.checked_sub(Duration::from_secs(120)).unwrap_or(now);

    table.record(
        Some("public:a".to_owned()),
        h1,
        n1,
        HeldRanges::Complete,
        older,
    );
    table.record(
        Some("public:a".to_owned()),
        h1,
        n2,
        HeldRanges::Ranges(vec![(0, 64)]),
        now,
    );
    table.record(
        Some("public:b".to_owned()),
        h1,
        n1,
        HeldRanges::Unknown,
        now,
    );

    assert_eq!(table.len(), 3);
    assert_eq!(table.hash_count(Some("public:a")), 1);
    assert_eq!(table.hash_count(Some("public:b")), 1);
    assert_eq!(table.hash_count(Some("public:c")), 0);

    // Freshest holder is ordered first when timestamps differ.
    let list_a = table.holders(Some("public:a"), &h1);
    assert_eq!(list_a.len(), 2);
    if now > older {
        assert_eq!(list_a[0].endpoint, n2);
        assert_eq!(list_a[1].endpoint, n1);
    }

    // Complete announcement replaces n1's previous holdings in public:a only.
    let complete_ann = HolderAnnouncement::new_with_ranges(
        n1,
        Some("public:a".to_owned()),
        vec![(h2, HeldRanges::Complete)],
        100,
    );
    table.apply_announcement(&complete_ann, now);
    assert_eq!(table.holders(Some("public:a"), &h1).len(), 1);
    assert_eq!(table.holders(Some("public:a"), &h2).len(), 1);
    assert_eq!(
        table.holders(Some("public:a"), &h2)[0].ranges,
        HeldRanges::Complete
    );
    assert_eq!(table.holders(Some("public:b"), &h1).len(), 1);

    // Truncated announcement adds without deleting n1's existing holdings in public:a.
    let mut trunc_ann = HolderAnnouncement::new(n1, Some("public:a".to_owned()), vec![h3], 101);
    trunc_ann.truncated = true;
    table.apply_announcement(&trunc_ann, now);
    assert_eq!(table.holders(Some("public:a"), &h2).len(), 1);
    assert_eq!(table.holders(Some("public:a"), &h3).len(), 1);
    assert_eq!(
        table.holders(Some("public:a"), &h3)[0].ranges,
        HeldRanges::Unknown
    );

    // Staleness pruning removes only entries older than max_age.
    if let Some(stale_ts) = Instant::now().checked_sub(Duration::from_secs(300)) {
        table.record(None, h1, n2, HeldRanges::Complete, stale_ts);
        let removed = table.remove_stale(Duration::from_secs(60));
        assert_eq!(removed, 1);
        assert!(table.holders(None, &h1).is_empty());
    }
}
