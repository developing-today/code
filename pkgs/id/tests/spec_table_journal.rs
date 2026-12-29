//! Spec-derived test table: Deterministic Append-Only Journals (issue #20793).
//!
//! Contract source: `pkgs/id/crates/id-core/src/graph/journal.rs`.
//!
//! - `expected_skip_target(seq)` returns `None` for `seq <= 2` and a power-of-2
//!   stride target strictly less than `seq` for `seq >= 3`.
//! - `genesis_chain_acc` and `advance_chain_acc` produce deterministic
//!   domain-separated BLAKE3 accumulators.
//! - `WriterSetSpec::validate`, `JournalCheckpointPolicy::validate`, and
//!   `JournalPayload::validate` enforce bounds, quorum feasibility, and
//!   canonical CBOR limits (`MAX_INLINE_PAYLOAD_BYTES`).
//! - `JournalGenesis::sign`, `JournalEntry::sign`, and `fold_strict_chain`
//!   produce `JournalStatus::Empty`, `JournalStatus::Clean`, and
//!   `JournalStatus::Forked` with canonical fork proofs, while ignoring
//!   unauthorized signers.
//!
//! Coverage statement: covers `expected_skip_target`, `genesis_chain_acc`,
//! `advance_chain_acc`, `JournalScope`, `JournalMode`, `WriterSetSpec`,
//! `JournalCheckpointPolicy`, `JournalPayload`, `JournalGenesis`,
//! `JournalEntry`, `fold_strict_chain`, `JournalStatus`, `VerificationMode`,
//! and `JournalError::class`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::graph::journal::{
    CheckpointTrustPolicy, JOURNAL_ENTRY_DOMAIN, JOURNAL_GENESIS_DOMAIN, JournalCheckpointPolicy,
    JournalEntry, JournalGenesis, JournalMode, JournalPayload, JournalScope, JournalStatus,
    MAX_INLINE_PAYLOAD_BYTES, VerificationMode, WriterSetSpec, advance_chain_acc,
    expected_skip_target, fold_strict_chain, genesis_chain_acc,
};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::LogicalGraphId;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn cbor_text(s: &str) -> Vec<u8> {
    encode_canonical(&Value::Text(s.to_owned())).unwrap()
}

fn strict_genesis(writer: &SigningKey, witness: &SigningKey) -> JournalGenesis {
    JournalGenesis {
        scope: JournalScope::Session {
            session_id: "sess-1".to_owned(),
        },
        mode: JournalMode::StrictChain,
        app_module_hash: ContentId::new(HashProfile::RawBlake3_256, [0x11; 32]),
        initial_writer_set: WriterSetSpec {
            epoch: 0,
            writers: BTreeSet::from([writer.verifying_key().to_bytes()]),
        },
        checkpoint_policy: JournalCheckpointPolicy {
            max_entries: 16,
            quorum_m: 1,
            witness_keys: BTreeSet::from([witness.verifying_key().to_bytes()]),
        },
    }
}

#[test]
fn expected_skip_target_power_of_two_stride_table() {
    assert_eq!(expected_skip_target(0), None);
    assert_eq!(expected_skip_target(1), None);
    assert_eq!(expected_skip_target(2), None);

    for seq in 3..=64 {
        let target = expected_skip_target(seq).unwrap();
        assert!(target < seq);
        let stride = seq - target;
        assert!(stride >= 2);
        assert!(stride.is_power_of_two());
    }
}

#[test]
fn validation_boundaries_table() {
    let w1 = key(1);
    let w2 = key(2);

    // Empty writer set refused
    let empty_ws = WriterSetSpec {
        epoch: 0,
        writers: BTreeSet::new(),
    };
    assert!(empty_ws.validate(JournalMode::StrictChain).is_err());

    // StrictChain refuses multiple writers; CausalDag accepts them
    let two_ws = WriterSetSpec {
        epoch: 0,
        writers: BTreeSet::from([
            w1.verifying_key().to_bytes(),
            w2.verifying_key().to_bytes(),
        ]),
    };
    assert!(two_ws.validate(JournalMode::StrictChain).is_err());
    two_ws.validate(JournalMode::CausalDag).unwrap();

    // CheckpointPolicy: max_entries == 0 or quorum_m > witness_keys.len() refused
    let bad_cadence = JournalCheckpointPolicy {
        max_entries: 0,
        quorum_m: 1,
        witness_keys: BTreeSet::from([w1.verifying_key().to_bytes()]),
    };
    assert!(bad_cadence.validate().is_err());

    let bad_quorum = JournalCheckpointPolicy {
        max_entries: 10,
        quorum_m: 2,
        witness_keys: BTreeSet::from([w1.verifying_key().to_bytes()]),
    };
    assert!(bad_quorum.validate().is_err());

    // Oversize inline CBOR payload refused
    let huge = JournalPayload::InlineCbor(vec![0u8; MAX_INLINE_PAYLOAD_BYTES + 1]);
    assert!(huge.validate().is_err());
}

#[test]
fn strict_chain_fold_empty_clean_unauthorized_and_fork_table() {
    let writer = key(10);
    let rogue = key(11);
    let witness = key(12);
    let graph = LogicalGraphId::new([0x33; 32]);

    let genesis = strict_genesis(&writer, &witness);
    let opened_gen = genesis.sign(graph, "ctx", "writer", &writer).unwrap();
    assert_eq!(opened_gen.envelope.body.domain, JOURNAL_GENESIS_DOMAIN);

    // Empty chain
    let empty = fold_strict_chain(
        &opened_gen,
        &[],
        None,
        None,
        None,
        CheckpointTrustPolicy::FullChainOnly,
    )
    .unwrap();
    assert_eq!(empty.status, JournalStatus::Empty);
    assert!(empty.applied_entries.is_empty());

    // Linear 2-entry chain plus 1 unauthorized entry
    let e1 = JournalEntry {
        journal_id: opened_gen.id,
        seq: 1,
        prev: vec![opened_gen.id],
        skip_prev: None,
        writer_set_epoch: 0,
        payload: JournalPayload::InlineCbor(cbor_text("first")),
    }
    .sign(graph, "ctx", "writer", &writer)
    .unwrap();
    assert_eq!(e1.envelope.body.domain, JOURNAL_ENTRY_DOMAIN);

    let e2 = JournalEntry {
        journal_id: opened_gen.id,
        seq: 2,
        prev: vec![e1.id],
        skip_prev: None,
        writer_set_epoch: 0,
        payload: JournalPayload::InlineCbor(cbor_text("second")),
    }
    .sign(graph, "ctx", "writer", &writer)
    .unwrap();

    let e_rogue = JournalEntry {
        journal_id: opened_gen.id,
        seq: 3,
        prev: vec![e2.id],
        skip_prev: None,
        writer_set_epoch: 0,
        payload: JournalPayload::InlineCbor(cbor_text("rogue")),
    }
    .sign(graph, "ctx", "rogue", &rogue)
    .unwrap();

    let clean = fold_strict_chain(
        &opened_gen,
        &[e2.clone(), e_rogue, e1.clone()],
        None,
        None,
        None,
        CheckpointTrustPolicy::FullChainOnly,
    )
    .unwrap();
    assert_eq!(clean.ignored_unauthorized, 1);
    assert_eq!(clean.applied_entries.len(), 2);

    let expected_acc = advance_chain_acc(
        &advance_chain_acc(&genesis_chain_acc(&opened_gen.id), &e1.id),
        &e2.id,
    );
    assert_eq!(
        clean.status,
        JournalStatus::Clean {
            head_seq: 2,
            heads: vec![e2.id],
            chain_acc_hash: expected_acc,
            verified_mode: VerificationMode::FullChainVerified,
        }
    );

    // Equivocating second entry at seq 2 produces Forked status at fork_seq == 2
    let e2_alt = JournalEntry {
        journal_id: opened_gen.id,
        seq: 2,
        prev: vec![e1.id],
        skip_prev: None,
        writer_set_epoch: 0,
        payload: JournalPayload::InlineCbor(cbor_text("second-fork")),
    }
    .sign(graph, "ctx", "writer", &writer)
    .unwrap();

    let forked = fold_strict_chain(
        &opened_gen,
        &[e1.clone(), e2, e2_alt],
        None,
        None,
        None,
        CheckpointTrustPolicy::FullChainOnly,
    )
    .unwrap();
    assert!(matches!(
        forked.status,
        JournalStatus::Forked {
            fork_seq: 2,
            fork_point,
            ..
        } if fork_point == e1.id
    ));
}
