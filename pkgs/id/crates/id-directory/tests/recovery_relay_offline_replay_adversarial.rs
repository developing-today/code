#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Defensive offline-replay verification and tamper-rejection tests for
//! `id_directory::recovery_relay` (Refs #2382, #4409).

use ed25519_dalek::SigningKey;
use id_core::hex::hex_encode;
use id_directory::keyset::{KeysetEntry, KeysetRecord, Log, fold};
use id_directory::recovery::{AnnexEntry, AnnexRecord};
use id_directory::recovery_flow::request;
use id_directory::recovery_relay::{RecoveryRelay, Relayed, RelayedRecord};
use tempfile::tempdir;

fn pub_hex(key: &SigningKey) -> String {
    hex_encode(&key.verifying_key().to_bytes())
}

fn signed_genesis(seed: u8) -> (SigningKey, KeysetRecord) {
    let admin = SigningKey::from_bytes(&[seed; 32]);
    let genesis = KeysetRecord::sign(
        &admin,
        1,
        "",
        KeysetEntry::Genesis {
            admin_key: pub_hex(&admin),
            device_key: pub_hex(&admin),
            label: "primary".to_owned(),
        },
        None,
    )
    .unwrap();
    (admin, genesis)
}

fn signed_recovery_request(
    genesis: &KeysetRecord,
    succ_admin_seed: u8,
    succ_device_seed: u8,
    created_at: u64,
) -> AnnexRecord {
    let succ_admin = SigningKey::from_bytes(&[succ_admin_seed; 32]);
    let succ_dev = SigningKey::from_bytes(&[succ_device_seed; 32]);
    let mut log = Log::default();
    log.insert(genesis.clone()).unwrap();
    let head = fold(&log, &genesis.hash).unwrap();
    request(
        &succ_admin,
        &pub_hex(&succ_dev),
        &head,
        created_at,
        "offline replay verification",
    )
    .unwrap()
}

fn flip_first_hex_nibble(hex: &str) -> String {
    let mut chars = hex.chars();
    let first = chars.next().expect("non-empty hex string");
    let flipped = if first == '0' { '1' } else { '0' };
    let mut out = String::with_capacity(hex.len());
    out.push(flipped);
    out.extend(chars);
    out
}

#[test]
fn relay_clamps_first_seen_to_created_at_floor_and_freezes_on_resubmission() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("relay-floor-freeze.jsonl");
    let (_, genesis) = signed_genesis(81);
    let req = signed_recovery_request(&genesis, 82, 83, 10_000);

    let mut relay = RecoveryRelay::open(&path).unwrap();

    // Relaying before created_at must clamp first_seen up to created_at (10_000).
    let first = relay
        .relay(RelayedRecord::Annex(req.clone()), 4_000)
        .unwrap();
    assert!(first.new);
    assert_eq!(first.first_seen, 10_000);

    // Re-relaying at an earlier or later timestamp must never move first_seen.
    let earlier_replay = relay
        .relay(RelayedRecord::Annex(req.clone()), 1_000)
        .unwrap();
    assert!(!earlier_replay.new);
    assert_eq!(earlier_replay.first_seen, 10_000);

    let later_replay = relay
        .relay(RelayedRecord::Annex(req.clone()), 99_999)
        .unwrap();
    assert!(!later_replay.new);
    assert_eq!(later_replay.first_seen, 10_000);

    // Reopening from disk preserves the exact frozen timestamp.
    let reopened = RecoveryRelay::open(&path).unwrap();
    assert_eq!(reopened.first_seen(&req.hash), Some(10_000));
}

#[test]
fn relay_refuses_tampered_annex_and_keyset_records_without_persisting() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("relay-refuse-tampered.jsonl");
    let (_, genesis) = signed_genesis(84);
    let req = signed_recovery_request(&genesis, 85, 86, 5_000);

    let mut relay = RecoveryRelay::open(&path).unwrap();

    // Tampered Annex signature.
    let mut bad_annex_sig = req.clone();
    bad_annex_sig.signature = flip_first_hex_nibble(&bad_annex_sig.signature);
    assert!(
        relay
            .relay(RelayedRecord::Annex(bad_annex_sig), 5_500)
            .is_err()
    );

    // Tampered Annex hash.
    let mut bad_annex_hash = req.clone();
    bad_annex_hash.hash = flip_first_hex_nibble(&bad_annex_hash.hash);
    assert!(
        relay
            .relay(RelayedRecord::Annex(bad_annex_hash), 5_500)
            .is_err()
    );

    // Tampered Keyset signature.
    let mut bad_keyset_sig = genesis.clone();
    bad_keyset_sig.signature = flip_first_hex_nibble(&bad_keyset_sig.signature);
    assert!(
        relay
            .relay(RelayedRecord::Keyset(bad_keyset_sig), 5_500)
            .is_err()
    );

    // Tampered Keyset hash.
    let mut bad_keyset_hash = genesis.clone();
    bad_keyset_hash.hash = flip_first_hex_nibble(&bad_keyset_hash.hash);
    assert!(
        relay
            .relay(RelayedRecord::Keyset(bad_keyset_hash), 5_500)
            .is_err()
    );

    // Nothing was persisted or indexed.
    assert_eq!(relay.first_seen(&req.hash), None);
    assert_eq!(relay.first_seen(&genesis.hash), None);
    let reopened = RecoveryRelay::open(&path).unwrap();
    assert_eq!(reopened.keyset_records().count(), 0);
}

#[test]
fn open_rejects_persisted_tampered_signature_or_hash_for_annex_and_keyset() {
    let dir = tempdir().unwrap();
    let (_, genesis) = signed_genesis(87);
    let req = signed_recovery_request(&genesis, 88, 89, 2_000);

    // 1. Tampered persisted Annex signature.
    let mut bad_annex = req.clone();
    bad_annex.signature = flip_first_hex_nibble(&bad_annex.signature);
    let p1 = dir.path().join("bad-annex-sig.jsonl");
    let line1 = serde_json::to_string(&Relayed {
        first_seen: 2_500,
        record: RelayedRecord::Annex(bad_annex),
    })
    .unwrap();
    std::fs::write(&p1, format!("{line1}\n")).unwrap();
    assert!(RecoveryRelay::open(&p1).is_err());

    // 2. Tampered persisted Keyset signature.
    let mut bad_keyset = genesis.clone();
    bad_keyset.signature = flip_first_hex_nibble(&bad_keyset.signature);
    let p2 = dir.path().join("bad-keyset-sig.jsonl");
    let line2 = serde_json::to_string(&Relayed {
        first_seen: 100,
        record: RelayedRecord::Keyset(bad_keyset),
    })
    .unwrap();
    std::fs::write(&p2, format!("{line2}\n")).unwrap();
    assert!(RecoveryRelay::open(&p2).is_err());

    // 3. Truncated / malformed JSONL tail.
    let p3 = dir.path().join("truncated.jsonl");
    let good_line = serde_json::to_string(&Relayed {
        first_seen: 100,
        record: RelayedRecord::Keyset(genesis),
    })
    .unwrap();
    std::fs::write(
        &p3,
        format!("{good_line}\n{{\"first_seen\":200,\"record\":\n"),
    )
    .unwrap();
    assert!(RecoveryRelay::open(&p3).is_err());
}

#[test]
fn open_rejects_backdated_request_and_conflicting_duplicate_but_deduplicates_exact_duplicate() {
    let dir = tempdir().unwrap();
    let (_, genesis) = signed_genesis(90);
    let req = signed_recovery_request(&genesis, 91, 92, 8_000);
    let req_hash = req.hash.clone();

    // Backdated first_seen < created_at must be rejected on replay.
    let backdated_path = dir.path().join("backdated.jsonl");
    let backdated = serde_json::to_string(&Relayed {
        first_seen: 7_999,
        record: RelayedRecord::Annex(req.clone()),
    })
    .unwrap();
    std::fs::write(&backdated_path, format!("{backdated}\n")).unwrap();
    assert!(RecoveryRelay::open(&backdated_path).is_err());

    // Conflicting duplicate first_seen for the same hash must be rejected.
    let conflict_path = dir.path().join("conflict.jsonl");
    let line_a = serde_json::to_string(&Relayed {
        first_seen: 8_100,
        record: RelayedRecord::Annex(req.clone()),
    })
    .unwrap();
    let line_b = serde_json::to_string(&Relayed {
        first_seen: 8_050,
        record: RelayedRecord::Annex(req.clone()),
    })
    .unwrap();
    std::fs::write(&conflict_path, format!("{line_a}\n{line_b}\n")).unwrap();
    assert!(RecoveryRelay::open(&conflict_path).is_err());

    // Exact duplicate line is idempotently deduplicated on replay.
    let exact_dup_path = dir.path().join("exact-dup.jsonl");
    std::fs::write(&exact_dup_path, format!("{line_a}\n{line_a}\n")).unwrap();
    let relay = RecoveryRelay::open(&exact_dup_path).unwrap();
    assert_eq!(relay.first_seen(&req_hash), Some(8_100));
    assert!(relay.annex_record(&req_hash).is_some());
}

#[test]
fn open_rejects_unknown_fields_smuggled_into_persisted_jsonl() {
    let dir = tempdir().unwrap();
    let (_, genesis) = signed_genesis(93);
    let valid = Relayed {
        first_seen: 123,
        record: RelayedRecord::Keyset(genesis),
    };

    let mut outer = serde_json::to_value(&valid).unwrap();
    outer
        .as_object_mut()
        .unwrap()
        .insert("smuggled_outer".to_owned(), serde_json::json!("attack"));
    let p_outer = dir.path().join("smuggled-outer.jsonl");
    std::fs::write(&p_outer, format!("{outer}\n")).unwrap();
    assert!(RecoveryRelay::open(&p_outer).is_err());

    let mut inner = serde_json::to_value(&valid).unwrap();
    inner
        .get_mut("record")
        .unwrap()
        .as_object_mut()
        .unwrap()
        .insert("smuggled_inner".to_owned(), serde_json::json!(true));
    let p_inner = dir.path().join("smuggled-inner.jsonl");
    std::fs::write(&p_inner, format!("{inner}\n")).unwrap();
    assert!(RecoveryRelay::open(&p_inner).is_err());
}

#[test]
fn annex_and_keyset_views_isolate_records_and_preserve_arrival_order() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("mixed-order.jsonl");
    let (admin_a, genesis_a) = signed_genesis(94);
    let (_, genesis_b) = signed_genesis(95);
    let req_a = signed_recovery_request(&genesis_a, 96, 97, 3_000);

    // Also construct a direct AnnexRecord via AnnexRecord::sign for a distinct identity.
    let direct_admin = SigningKey::from_bytes(&[98; 32]);
    let direct_dev = SigningKey::from_bytes(&[99; 32]);
    let other_identity = "c".repeat(64);
    let other_head = "d".repeat(64);
    let req_other = AnnexRecord::sign(
        &direct_admin,
        other_head.clone(),
        AnnexEntry::RecoveryRequest {
            identity_id: other_identity.clone(),
            keyset_head_hash: other_head,
            successor_admin_key: pub_hex(&direct_admin),
            successor_device_key: pub_hex(&direct_dev),
            created_at: 4_000,
            reason: "isolation check".to_owned(),
        },
    )
    .unwrap();

    let mut relay = RecoveryRelay::open(&path).unwrap();
    relay
        .relay(RelayedRecord::Keyset(genesis_a.clone()), 100)
        .unwrap();
    relay
        .relay(RelayedRecord::Annex(req_a.clone()), 3_100)
        .unwrap();
    relay
        .relay(RelayedRecord::Keyset(genesis_b.clone()), 200)
        .unwrap();
    relay
        .relay(RelayedRecord::Annex(req_other.clone()), 4_200)
        .unwrap();

    let reopened = RecoveryRelay::open(&path).unwrap();
    // annex_record returns None for keyset hashes and Some for annex hashes.
    assert!(reopened.annex_record(&genesis_a.hash).is_none());
    assert!(reopened.annex_record(&req_a.hash).is_some());

    // annex(identity) isolates records per identity.
    let seen_a = reopened.annex(&pub_hex(&admin_a));
    assert_eq!(seen_a.len(), 1);
    assert_eq!(seen_a[0].first_seen, 3_100);
    assert_eq!(seen_a[0].record.hash, req_a.hash);

    let seen_other = reopened.annex(&other_identity);
    assert_eq!(seen_other.len(), 1);
    assert_eq!(seen_other[0].first_seen, 4_200);
    assert_eq!(seen_other[0].record.hash, req_other.hash);

    // keyset_records preserves arrival order (genesis_a then genesis_b).
    let ks_hashes: Vec<&str> = reopened.keyset_records().map(|r| r.hash.as_str()).collect();
    assert_eq!(
        ks_hashes,
        vec![genesis_a.hash.as_str(), genesis_b.hash.as_str()]
    );
    let ks_times = reopened.keyset_first_seen();
    assert_eq!(ks_times.get(&genesis_a.hash), Some(&100));
    assert_eq!(ks_times.get(&genesis_b.hash), Some(&200));
}
