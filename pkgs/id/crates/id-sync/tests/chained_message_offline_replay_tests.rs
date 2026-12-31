//! Offline-replay defensive verification tests for `id_sync::chained_message`.
//!
//! Exercises origin-envelope immutability, hop-chain isolation, structural and
//! NFC bounds, hop transplantation and loop/cap enforcement, `DedupeSet` fork
//! preservation and FIFO eviction, and canonical JSON round-tripping
//! (Refs #2036, Refs #3796).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{
    CHAINED_MESSAGE_KIND, ChainedContent, ChainedEnvelope, DEFAULT_MAX_HOPS, DedupeSet, HopRecord,
    MAX_INLINE_CONTENT_BYTES, MAX_PREDECESSORS, MAX_TEXT_BYTES, RelayRefusal, RelayedMessage,
    chain_contains_relay, check_hop_chain, relay_refusal,
};

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn hex_id(byte: u8) -> String {
    format!("{byte:02x}").repeat(32)
}

fn sample_inline_envelope(seed: u8, sequence: u64, payload: &[u8]) -> ChainedEnvelope {
    ChainedEnvelope::signed(
        &key(seed),
        "group.offline.replay",
        sequence,
        Vec::new(),
        "durable",
        ChainedContent::Inline {
            bytes: payload.to_vec(),
        },
        1_735_583_342_000,
    )
    .expect("sample inline envelope must sign")
}

#[test]
fn offline_replay_envelope_id_and_verification_are_hop_independent() {
    let envelope = sample_inline_envelope(1, 1, b"hello offline replay");
    let direct_id = envelope.message_id().expect("direct message_id");
    assert_eq!(direct_id.len(), 64);
    assert_eq!(CHAINED_MESSAGE_KIND, "chained.message");

    let mut relayed = RelayedMessage::new(envelope);
    assert_eq!(relayed.message_id().expect("relayed id"), direct_id);
    relayed.verify_envelope().expect("direct envelope verifies");
    relayed.check_hops().expect("empty hop chain is valid");

    let relay_a = key(10);
    let relay_b = key(11);
    relayed
        .append_hop(&relay_a, 1_735_583_343_000)
        .expect("hop 1 appends");
    relayed
        .append_hop(&relay_b, 1_735_583_344_000)
        .expect("hop 2 appends");
    assert_eq!(relayed.message_id().expect("2-hop id"), direct_id);
    relayed.verify_envelope().expect("2-hop envelope verifies");
    relayed.check_hops().expect("2-hop chain verifies");

    // Corrupting hop metadata breaks check_hops() but never alters envelope
    // validity or message_id().
    let mut corrupted = relayed.clone();
    corrupted.hops[1].received_at = corrupted.hops[1].received_at.saturating_add(1);
    assert!(corrupted.check_hops().is_err());
    assert_eq!(corrupted.message_id().expect("corrupted id"), direct_id);
    corrupted
        .verify_envelope()
        .expect("envelope stays valid despite corrupt hop");

    // Stripping all hops leaves message_id() and verify_envelope() unchanged.
    let mut stripped = relayed;
    stripped.hops.clear();
    assert_eq!(stripped.message_id().expect("stripped id"), direct_id);
    stripped
        .verify_envelope()
        .expect("envelope stays valid with stripped hops");
    stripped.check_hops().expect("empty hop chain verifies");
}

#[test]
fn offline_replay_envelope_tampering_and_key_substitution_rejected() {
    let base = sample_inline_envelope(2, 7, b"immutable payload");
    let base_id = base.message_id().expect("base id");
    base.verify().expect("untampered envelope verifies");

    let mut bad_group = base.clone();
    bad_group.group = String::from("group.tampered");
    assert!(bad_group.verify().is_err());

    let mut bad_seq = base.clone();
    bad_seq.sequence = 8;
    assert!(bad_seq.verify().is_err());

    let mut bad_class = base.clone();
    bad_class.class = String::from("ephemeral");
    assert!(bad_class.verify().is_err());

    let mut bad_at = base.clone();
    bad_at.at = bad_at.at.saturating_add(1);
    assert!(bad_at.verify().is_err());

    let mut bad_content = base.clone();
    bad_content.content = ChainedContent::Inline {
        bytes: b"tampered payload".to_vec(),
    };
    assert!(bad_content.verify().is_err());

    let mut bad_pred = base.clone();
    bad_pred.predecessors.push(hex_id(0xaa));
    assert!(bad_pred.verify().is_err());

    // Substituting another valid Ed25519 public key into `origin` must fail.
    let other_origin = sample_inline_envelope(3, 7, b"immutable payload");
    let mut substituted = base;
    substituted.origin = other_origin.origin.clone();
    assert!(substituted.verify().is_err());
    assert_ne!(other_origin.message_id().expect("other id"), base_id);
}

#[test]
fn offline_replay_structural_bounds_nfc_and_blob_validation() {
    // Exact inline bound succeeds; +1 byte fails.
    let at_bound = ChainedEnvelope::signed(
        &key(4),
        "g",
        1,
        Vec::new(),
        "c",
        ChainedContent::Inline {
            bytes: vec![0x5a; MAX_INLINE_CONTENT_BYTES],
        },
        10,
    )
    .expect("exact inline bound succeeds");
    at_bound.verify().expect("exact inline bound verifies");

    assert!(
        ChainedEnvelope::signed(
            &key(4),
            "g",
            2,
            Vec::new(),
            "c",
            ChainedContent::Inline {
                bytes: vec![0x5a; MAX_INLINE_CONTENT_BYTES + 1],
            },
            10,
        )
        .is_err()
    );

    // Predecessor count bound and uniqueness.
    let max_preds: Vec<String> = (1..=MAX_PREDECESSORS)
        .map(|idx| {
            let byte = u8::try_from(idx).expect("MAX_PREDECESSORS fits in u8");
            hex_id(byte)
        })
        .collect();
    let with_max_preds = ChainedEnvelope::signed(
        &key(4),
        "g",
        3,
        max_preds.clone(),
        "c",
        ChainedContent::Blob {
            hash: hex_id(0xef),
            size: 4096,
        },
        11,
    )
    .expect("MAX_PREDECESSORS succeeds");
    with_max_preds.verify().expect("blob envelope verifies");

    let mut too_many_preds = max_preds;
    too_many_preds.push(hex_id(0xfe));
    assert!(
        ChainedEnvelope::signed(
            &key(4),
            "g",
            4,
            too_many_preds,
            "c",
            ChainedContent::Inline { bytes: Vec::new() },
            12,
        )
        .is_err()
    );

    // Duplicate predecessor and malformed predecessor rejected.
    assert!(
        ChainedEnvelope::signed(
            &key(4),
            "g",
            5,
            vec![hex_id(0x11), hex_id(0x11)],
            "c",
            ChainedContent::Inline { bytes: Vec::new() },
            13,
        )
        .is_err()
    );
    assert!(
        ChainedEnvelope::signed(
            &key(4),
            "g",
            6,
            vec![String::from("not-hex")],
            "c",
            ChainedContent::Inline { bytes: Vec::new() },
            14,
        )
        .is_err()
    );

    // Non-NFC group/class, empty text, oversized text, and malformed blob hash rejected.
    assert!(
        ChainedEnvelope::signed(
            &key(4),
            "caf\u{0065}\u{0301}",
            7,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: Vec::new() },
            15,
        )
        .is_err()
    );
    assert!(
        ChainedEnvelope::signed(
            &key(4),
            "g",
            8,
            Vec::new(),
            "e\u{0301}",
            ChainedContent::Inline { bytes: Vec::new() },
            16,
        )
        .is_err()
    );
    assert!(
        ChainedEnvelope::signed(
            &key(4),
            &"a".repeat(MAX_TEXT_BYTES + 1),
            9,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: Vec::new() },
            17,
        )
        .is_err()
    );
    assert!(
        ChainedEnvelope::signed(
            &key(4),
            "g",
            10,
            Vec::new(),
            "durable",
            ChainedContent::Blob {
                hash: String::from("abcd"),
                size: 1,
            },
            18,
        )
        .is_err()
    );

    // deny_unknown_fields rejects injected extra fields on deserialization.
    let mut envelope_val = serde_json::to_value(&at_bound).expect("envelope to json");
    envelope_val
        .as_object_mut()
        .expect("json object")
        .insert(String::from("injected"), serde_json::json!(true));
    assert!(serde_json::from_value::<ChainedEnvelope>(envelope_val).is_err());
}

#[test]
fn offline_replay_hop_record_transplantation_and_self_hop_rejected() {
    let msg_a = sample_inline_envelope(20, 1, b"message A");
    let msg_b = sample_inline_envelope(20, 2, b"message B");
    let id_a = msg_a.message_id().expect("id_a");
    let id_b = msg_b.message_id().expect("id_b");
    assert_ne!(id_a, id_b);

    let relay = key(21);
    let hop_a = HopRecord::signed(&relay, &id_a, None, 1_000).expect("hop_a signs");
    hop_a.verify(&id_a).expect("hop_a verifies on msg_a");

    // Transplanting hop_a onto msg_b fails both hop.verify and check_hop_chain.
    assert!(hop_a.verify(&id_b).is_err());
    assert!(check_hop_chain(&id_b, std::slice::from_ref(&hop_a), DEFAULT_MAX_HOPS).is_err());

    // Self-hop rejected at signing time.
    let self_relay_hex = hop_a.relay.clone();
    assert!(HopRecord::signed(&relay, &id_a, Some(&self_relay_hex), 1_001).is_err());

    // Malformed message_id and previous_hop rejected.
    assert!(HopRecord::signed(&relay, "short", None, 1_002).is_err());
    assert!(HopRecord::signed(&relay, &id_a, Some("not-a-relay"), 1_003).is_err());

    // Mutating previous_hop after signing fails verification.
    let mut tampered = hop_a;
    tampered.previous_hop = Some(hex_id(0x33));
    assert!(tampered.verify(&id_a).is_err());
}

#[test]
fn offline_replay_hop_chain_linkage_loop_and_cap_enforced() {
    let envelope = sample_inline_envelope(30, 1, b"chain enforcement");
    let message_id = envelope.message_id().expect("message_id");
    let mut relayed = RelayedMessage::new(envelope);

    let r1 = key(31);
    let r2 = key(32);
    let r3 = key(33);
    let r4 = key(34);
    let r5 = key(35);

    let h1 = relayed.append_hop(&r1, 100).expect("hop 1");
    let h2 = relayed.append_hop(&r2, 200).expect("hop 2");
    assert!(chain_contains_relay(&relayed.hops, &h1.relay));
    assert_eq!(
        relay_refusal(&relayed.hops, &h1.relay, DEFAULT_MAX_HOPS),
        Some(RelayRefusal::AlreadyInChain)
    );
    // Loop attempt by r1 must be refused without mutating hops.
    assert!(relayed.append_hop(&r1, 250).is_err());
    assert_eq!(relayed.hops.len(), 2);

    relayed.append_hop(&r3, 300).expect("hop 3");
    relayed.append_hop(&r4, 400).expect("hop 4");
    assert_eq!(relayed.hops.len(), DEFAULT_MAX_HOPS);
    relayed.check_hops().expect("4-hop chain verifies");

    // Cap reached for a new relay r5.
    let h5_probe = HopRecord::signed(&r5, &message_id, None, 500).expect("probe key hex");
    assert_eq!(
        relay_refusal(&relayed.hops, &h5_probe.relay, DEFAULT_MAX_HOPS),
        Some(RelayRefusal::CapReached)
    );
    assert!(relayed.append_hop(&r5, 500).is_err());
    assert_eq!(relayed.hops.len(), DEFAULT_MAX_HOPS);

    // Reordering valid hops breaks linkage and fails check_hop_chain.
    let swapped = vec![h2, h1];
    assert!(check_hop_chain(&message_id, &swapped, DEFAULT_MAX_HOPS).is_err());

    // Zero cap accepts empty chain and rejects any non-empty chain.
    check_hop_chain(&message_id, &[], 0).expect("empty chain under cap 0");
    assert!(check_hop_chain(&message_id, &relayed.hops[..1], 0).is_err());
}

#[test]
fn offline_replay_dedupe_set_preserves_forks_and_suppresses_duplicates() {
    let fork_a = sample_inline_envelope(40, 1, b"branch-a");
    let fork_b = sample_inline_envelope(40, 1, b"branch-b");
    let id_a = fork_a.message_id().expect("id_a");
    let id_b = fork_b.message_id().expect("id_b");
    assert_ne!(id_a, id_b);

    let mut dedupe = DedupeSet::new();
    assert!(dedupe.is_empty());
    assert!(dedupe.observe(&fork_a).expect("observe fork_a"));
    assert!(dedupe.observe(&fork_b).expect("observe fork_b"));
    assert_eq!(dedupe.len(), 2);
    assert_eq!(dedupe.evicted(), 0);
    assert!(dedupe.contains(&id_a));
    assert!(dedupe.contains(&id_b));

    // Re-observing either fork via another relay path suppresses forwarding
    // without touching length or eviction count.
    assert!(!dedupe.observe(&fork_a).expect("duplicate fork_a"));
    assert!(!dedupe.observe(&fork_b).expect("duplicate fork_b"));
    assert_eq!(dedupe.len(), 2);
    assert_eq!(dedupe.evicted(), 0);
}

#[test]
fn offline_replay_dedupe_set_fifo_eviction_and_zero_capacity() {
    let env_a = sample_inline_envelope(50, 1, b"a");
    let env_b = sample_inline_envelope(50, 2, b"b");
    let env_c = sample_inline_envelope(50, 3, b"c");
    let id_a = env_a.message_id().expect("id_a");
    let id_b = env_b.message_id().expect("id_b");
    let id_c = env_c.message_id().expect("id_c");

    let mut dedupe = DedupeSet::with_capacity(2);
    assert_eq!(dedupe.capacity(), 2);
    assert!(dedupe.observe(&env_a).expect("first a"));
    assert!(dedupe.observe(&env_b).expect("first b"));
    // Duplicate hit does not evict or refresh FIFO order.
    assert!(!dedupe.observe(&env_a).expect("dup a"));
    assert_eq!(dedupe.evicted(), 0);

    // Observing c evicts oldest (a).
    assert!(dedupe.observe(&env_c).expect("first c"));
    assert_eq!(dedupe.len(), 2);
    assert_eq!(dedupe.evicted(), 1);
    assert!(!dedupe.contains(&id_a));
    assert!(dedupe.contains(&id_b));
    assert!(dedupe.contains(&id_c));

    // Re-observing evicted a treats it as unseen and evicts b.
    assert!(dedupe.observe(&env_a).expect("re-observe evicted a"));
    assert_eq!(dedupe.evicted(), 2);
    assert!(dedupe.contains(&id_a));
    assert!(!dedupe.contains(&id_b));
    assert!(dedupe.contains(&id_c));

    // Zero capacity disables retention cleanly without panicking.
    let mut disabled = DedupeSet::with_capacity(0);
    assert_eq!(disabled.capacity(), 0);
    assert!(disabled.observe(&env_a).expect("cap 0 first"));
    assert!(disabled.observe(&env_a).expect("cap 0 second"));
    assert!(disabled.is_empty());
    assert_eq!(disabled.len(), 0);
    assert_eq!(disabled.evicted(), 0);
}

#[test]
fn offline_replay_json_roundtrip_preserves_canonical_id_and_verification() {
    let first = sample_inline_envelope(60, 1, b"first");
    let first_id = first.message_id().expect("first_id");
    let second = ChainedEnvelope::signed(
        &key(60),
        "group.offline.replay",
        2,
        vec![first_id],
        "durable",
        ChainedContent::Blob {
            hash: hex_id(0x99),
            size: 1_048_576,
        },
        1_735_583_345_000,
    )
    .expect("second envelope signs");
    let expected_id = second.message_id().expect("second_id");

    let mut relayed = RelayedMessage::new(second);
    relayed
        .append_hop(&key(61), 1_735_583_346_000)
        .expect("hop 1");
    relayed
        .append_hop(&key(62), 1_735_583_347_000)
        .expect("hop 2");

    let wire = serde_json::to_string(&relayed).expect("serialize relayed");
    let decoded: RelayedMessage = serde_json::from_str(&wire).expect("deserialize relayed");
    assert_eq!(decoded, relayed);
    assert_eq!(decoded.message_id().expect("decoded id"), expected_id);
    decoded
        .verify_envelope()
        .expect("decoded envelope verifies");
    decoded.check_hops().expect("decoded hop chain verifies");
}
