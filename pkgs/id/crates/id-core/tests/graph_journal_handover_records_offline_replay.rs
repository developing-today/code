#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Defensive offline-replay verification tests for `id_core::graph::journal_handover::records`.
//!
//! Covers `WitnessHandoverPayload` and `PrefixPrunePayload` structural invariants,
//! dual-quorum domain separation against cross-role signature replay on overlapping
//! witness sets, canonical CBOR closed-schema unknown-key rejection, policy-digest
//! binding, and deterministic content-addressed IDs (`Refs #6487`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, decode_canonical, encode_canonical};
use id_core::graph::journal::{
    JournalCheckpointPolicy, JournalEntry, JournalGenesis, JournalMode, JournalPayload,
    JournalScope, OpenedJournalEntry, OpenedJournalGenesis, WriterSetSpec, advance_chain_acc,
    genesis_chain_acc,
};
use id_core::graph::journal_handover::{
    HandoverError, HandoverId, JOURNAL_HANDOVER_WIRE_VERSION, MAX_HANDOVER_REASON_BYTES,
    PrefixPrunePayload, PrefixPruneTombstone, WitnessHandoverCheckpoint, WitnessHandoverPayload,
    policy_digest,
};
use id_core::id_shape::{ContentId, DIGEST_BYTES, HashProfile};
use id_core::signed_envelope::LogicalGraphId;

fn key(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes[0] = seed.wrapping_mul(29).wrapping_add(3);
    bytes[1] = seed;
    bytes[31] = seed ^ 0xA5;
    SigningKey::from_bytes(&bytes)
}

fn policy_of(max_entries: u64, quorum_m: u16, keys: &[&SigningKey]) -> JournalCheckpointPolicy {
    JournalCheckpointPolicy {
        max_entries,
        quorum_m,
        witness_keys: keys.iter().map(|k| k.verifying_key().to_bytes()).collect(),
    }
}

fn mk_chain(
    writer: &SigningKey,
    policy: JournalCheckpointPolicy,
) -> (OpenedJournalGenesis, OpenedJournalEntry, [u8; DIGEST_BYTES]) {
    let mut writers = BTreeSet::new();
    writers.insert(writer.verifying_key().to_bytes());
    let genesis = JournalGenesis {
        scope: JournalScope::Session {
            session_id: "offline-replay-handover".to_owned(),
        },
        mode: JournalMode::StrictChain,
        app_module_hash: ContentId::new(HashProfile::RawBlake3_256, [0x11; 32]),
        initial_writer_set: WriterSetSpec { epoch: 0, writers },
        checkpoint_policy: policy,
    }
    .sign(LogicalGraphId::new([7u8; 32]), "test/genesis", "w0", writer)
    .expect("sign genesis");

    let payload_bytes = encode_canonical(&Value::Map(vec![(
        Value::Text("seq".to_owned()),
        Value::UInt(1),
    )]))
    .expect("encode entry payload");
    let entry = JournalEntry {
        journal_id: genesis.id,
        seq: 1,
        prev: vec![genesis.id],
        skip_prev: None,
        writer_set_epoch: 0,
        payload: JournalPayload::InlineCbor(payload_bytes),
    }
    .sign(LogicalGraphId::new([7u8; 32]), "test/entry", "w0", writer)
    .expect("sign entry");
    let acc = advance_chain_acc(&genesis_chain_acc(&genesis.id), &entry.id);
    (genesis, entry, acc)
}

fn mk_handover_payload(
    genesis: &OpenedJournalGenesis,
    entry: &OpenedJournalEntry,
    acc: [u8; DIGEST_BYTES],
    outgoing: &JournalCheckpointPolicy,
    incoming: JournalCheckpointPolicy,
) -> WitnessHandoverPayload {
    WitnessHandoverPayload {
        v: JOURNAL_HANDOVER_WIRE_VERSION,
        journal_id: genesis.id,
        from_epoch: 0,
        to_epoch: 1,
        prev_handover_id: None,
        anchor_seq: 1,
        anchor_entry_id: entry.id,
        anchor_chain_acc_hash: acc,
        anchor_checkpoint_id: None,
        prev_policy_digest: policy_digest(outgoing).expect("policy digest"),
        next_policy: incoming,
        reason: "scheduled witness key rotation".to_owned(),
    }
}

#[test]
fn handover_payload_rejects_broken_epoch_chain_zero_quorum_and_bad_anchor() {
    let writer = key(1);
    let w1 = key(2);
    let w2 = key(3);
    let outgoing = policy_of(10, 1, &[&w1]);
    let incoming = policy_of(10, 1, &[&w2]);
    let (genesis, entry, acc) = mk_chain(&writer, outgoing.clone());
    let base = mk_handover_payload(&genesis, &entry, acc, &outgoing, incoming);
    assert!(base.validate().is_ok());

    let mut bad_ver = base.clone();
    bad_ver.v = JOURNAL_HANDOVER_WIRE_VERSION + 1;
    assert!(matches!(
        bad_ver.validate(),
        Err(HandoverError::UnsupportedVersion { .. })
    ));

    let mut gap_epoch = base.clone();
    gap_epoch.to_epoch = 2;
    assert!(matches!(
        gap_epoch.validate(),
        Err(HandoverError::InvalidField {
            field: "to_epoch",
            ..
        })
    ));

    let mut overflow_epoch = base.clone();
    overflow_epoch.from_epoch = u64::MAX;
    overflow_epoch.to_epoch = u64::MAX;
    assert!(matches!(
        overflow_epoch.validate(),
        Err(HandoverError::InvalidField {
            field: "from_epoch",
            ..
        })
    ));

    let mut epoch0_with_prev = base.clone();
    epoch0_with_prev.prev_handover_id = Some(HandoverId::new([0x22; 32]));
    assert!(matches!(
        epoch0_with_prev.validate(),
        Err(HandoverError::BrokenHandoverChain { epoch: 0, .. })
    ));

    let mut epoch1_missing_prev = base.clone();
    epoch1_missing_prev.from_epoch = 1;
    epoch1_missing_prev.to_epoch = 2;
    epoch1_missing_prev.prev_handover_id = None;
    assert!(matches!(
        epoch1_missing_prev.validate(),
        Err(HandoverError::BrokenHandoverChain { epoch: 1, .. })
    ));

    let mut zero_anchor = base.clone();
    zero_anchor.anchor_seq = 0;
    assert!(matches!(
        zero_anchor.validate(),
        Err(HandoverError::InvalidField {
            field: "anchor_seq",
            ..
        })
    ));

    let mut genesis_anchor = base.clone();
    genesis_anchor.anchor_entry_id = genesis.id;
    assert!(matches!(
        genesis_anchor.validate(),
        Err(HandoverError::InvalidField {
            field: "anchor_entry_id",
            ..
        })
    ));

    let mut zero_quorum = base.clone();
    zero_quorum.next_policy.quorum_m = 0;
    assert!(matches!(
        zero_quorum.validate(),
        Err(HandoverError::InsufficientQuorum {
            required: 1,
            verified: 0
        })
    ));

    let mut long_reason = base;
    long_reason.reason = "x".repeat(MAX_HANDOVER_REASON_BYTES + 1);
    assert!(matches!(
        long_reason.validate(),
        Err(HandoverError::InvalidField {
            field: "reason",
            ..
        })
    ));
}

#[test]
fn handover_checkpoint_domain_separation_rejects_swapped_signatures_on_overlapping_witness() {
    let writer = key(10);
    let shared_witness = key(11);
    let outgoing = policy_of(10, 1, &[&shared_witness]);
    let incoming = policy_of(20, 1, &[&shared_witness]);
    let (genesis, entry, acc) = mk_chain(&writer, outgoing.clone());
    let payload = mk_handover_payload(&genesis, &entry, acc, &outgoing, incoming);

    let cp =
        WitnessHandoverCheckpoint::sign(payload, &outgoing, &[&shared_witness], &[&shared_witness])
            .expect("sign handover checkpoint");
    assert!(cp.verify_against_policy(&outgoing).is_ok());

    let mut swapped = cp.clone();
    std::mem::swap(&mut swapped.prev_epoch_sigs, &mut swapped.next_epoch_sigs);
    assert!(swapped.verify_against_policy(&outgoing).is_err());

    let mut copied_outgoing = cp;
    copied_outgoing.next_epoch_sigs = copied_outgoing.prev_epoch_sigs.clone();
    assert!(copied_outgoing.verify_against_policy(&outgoing).is_err());
}

#[test]
fn handover_checkpoint_canonical_cbor_roundtrip_and_id_determinism() {
    let writer = key(20);
    let w1 = key(21);
    let w2 = key(22);
    let outgoing = policy_of(16, 1, &[&w1]);
    let incoming = policy_of(16, 1, &[&w2]);
    let (genesis, entry, acc) = mk_chain(&writer, outgoing.clone());
    let payload = mk_handover_payload(&genesis, &entry, acc, &outgoing, incoming);

    let cp = WitnessHandoverCheckpoint::sign(payload, &outgoing, &[&w1], &[&w2])
        .expect("sign handover checkpoint");
    let id1 = cp.handover_id().expect("handover id");
    let bytes = cp.to_canonical_cbor().expect("encode handover");
    let decoded = WitnessHandoverCheckpoint::decode_canonical(&bytes).expect("decode handover");
    assert_eq!(decoded, cp);
    assert_eq!(decoded.handover_id().expect("decoded id"), id1);
    assert!(decoded.verify_against_policy(&outgoing).is_ok());

    let wrong_policy = policy_of(16, 1, &[&w2]);
    assert!(matches!(
        decoded.verify_against_policy(&wrong_policy),
        Err(HandoverError::PolicyDigestMismatch { epoch: 0 })
    ));
}

#[test]
fn handover_payload_closed_cbor_rejects_unknown_extra_field() {
    let writer = key(30);
    let w1 = key(31);
    let w2 = key(32);
    let outgoing = policy_of(10, 1, &[&w1]);
    let incoming = policy_of(10, 1, &[&w2]);
    let (genesis, entry, acc) = mk_chain(&writer, outgoing.clone());
    let payload = mk_handover_payload(&genesis, &entry, acc, &outgoing, incoming);

    let bytes = payload.to_canonical_cbor().expect("encode payload");
    let Value::Map(mut entries) = decode_canonical(&bytes).expect("decode raw cbor") else {
        unreachable!("payload must encode as CBOR map");
    };
    entries.push((Value::Text("injected".to_owned()), Value::UInt(1)));
    let tampered = encode_canonical(&Value::Map(entries)).expect("re-encode tampered");
    assert!(WitnessHandoverPayload::decode_canonical(&tampered).is_err());
}

#[test]
fn prefix_prune_payload_rejects_invalid_boundaries_and_zero_anchor_digest() {
    let writer = key(40);
    let w1 = key(41);
    let policy = policy_of(10, 1, &[&w1]);
    let (genesis, entry, acc) = mk_chain(&writer, policy.clone());

    let valid = PrefixPrunePayload::from_anchor(
        genesis.id,
        1,
        entry.id,
        acc,
        0,
        &policy,
        None,
        None,
        "retention window compaction",
    )
    .expect("valid prune payload");
    assert_eq!(valid.retained_from_seq, 2);

    // Zero boundary is rejected at construction. `from_anchor` surfaces
    // `compute_anchor_digest`'s anchor_seq check (InvalidField) before
    // `validate`'s InvalidPruneBoundary check is reached; the fail-closed
    // outcome is the contract asserted here.
    assert!(matches!(
        PrefixPrunePayload::from_anchor(
            genesis.id,
            0,
            entry.id,
            acc,
            0,
            &policy,
            None,
            None,
            "zero boundary"
        ),
        Err(HandoverError::InvalidField {
            field: "anchor_seq",
            ..
        })
    ));

    assert!(matches!(
        PrefixPrunePayload::from_anchor(
            genesis.id,
            u64::MAX,
            entry.id,
            acc,
            0,
            &policy,
            None,
            None,
            "overflow boundary"
        ),
        Err(HandoverError::InvalidPruneBoundary {
            pruned_through_seq: u64::MAX,
            ..
        })
    ));

    let mut non_adjacent = valid.clone();
    non_adjacent.retained_from_seq = 5;
    assert!(matches!(
        non_adjacent.validate(),
        Err(HandoverError::InvalidPruneBoundary {
            pruned_through_seq: 1,
            retained_from_seq: 5
        })
    ));

    let mut zero_digest = valid;
    zero_digest.anchor_checkpoint_digest = [0u8; DIGEST_BYTES];
    assert!(matches!(
        zero_digest.validate(),
        Err(HandoverError::InvalidField {
            field: "anchor_checkpoint_digest",
            ..
        })
    ));
}

#[test]
fn prefix_prune_tombstone_sign_verify_and_epoch_policy_binding() {
    let writer = key(50);
    let w1 = key(51);
    let w2 = key(52);
    let policy = policy_of(10, 1, &[&w1]);
    let other_policy = policy_of(10, 1, &[&w2]);
    let (genesis, entry, acc) = mk_chain(&writer, policy.clone());

    let payload = PrefixPrunePayload::from_anchor(
        genesis.id,
        1,
        entry.id,
        acc,
        0,
        &policy,
        None,
        Some([0xAB; DIGEST_BYTES]),
        "cold-tier archive compaction",
    )
    .expect("prune payload");

    let tomb = PrefixPruneTombstone::sign(payload, 0, &policy, &[&w1]).expect("sign tombstone");
    let id1 = tomb.tombstone_id().expect("tombstone id");
    let bytes = tomb.to_canonical_cbor().expect("encode tombstone");
    let decoded = PrefixPruneTombstone::decode_canonical(&bytes).expect("decode tombstone");
    assert_eq!(decoded, tomb);
    assert_eq!(decoded.tombstone_id().expect("decoded id"), id1);
    assert!(decoded.verify_against_policy(0, &policy).is_ok());

    assert!(matches!(
        decoded.verify_against_policy(1, &policy),
        Err(HandoverError::InvalidField {
            field: "witness_epoch",
            ..
        })
    ));
    assert!(matches!(
        decoded.verify_against_policy(0, &other_policy),
        Err(HandoverError::PolicyDigestMismatch { epoch: 0 })
    ));
}
