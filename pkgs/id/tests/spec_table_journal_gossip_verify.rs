//! Spec-derived test table: Journal Gossip Verifier (issue #20793).
//!
//! Contract source: `pkgs/id/crates/id-core/src/graph/journal_gossip_verify.rs`.
//!
//! - `Verdict::accepts()` is true only for `Verdict::Accept` and false for
//!   `Verdict::Wait` and `Verdict::Reject(_)`.
//! - `JournalGossipVerifier::new` initializes from a valid
//!   `OpenedJournalGenesis` with `waiting() == 0` and empty `take_promoted()`.
//! - Records naming a different `journal_id` are rejected immediately with
//!   `Verdict::Reject`.
//! - `GossipRecord::Fence(WriterKeyFence)` is accepted when its `journal_id`,
//!   `scope_digest`, and valid Ed25519 `fenced_writer_key` match the genesis,
//!   and rejected when `scope_digest` mismatches or is zero.
//!
//! Coverage statement: covers `MAX_WAITING`, `Verdict`, `Verdict::accepts`,
//! `JournalGossipVerifier::new`, `chain`, `waiting`, `take_promoted`, and
//! `check` across matching fences, wrong-journal records, and mismatched scope
//! digests.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::graph::journal::{
    JournalCheckpointPolicy, JournalGenesis, JournalMode, JournalScope, OpenedJournalGenesis,
    WriterSetSpec,
};
use id_core::graph::journal_gossip::GossipRecord;
use id_core::graph::journal_gossip_verify::{JournalGossipVerifier, MAX_WAITING, Verdict};
use id_core::graph::journal_reconcile::{WriterKeyFence, journal_scope_digest};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::LogicalGraphId;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn open_test_genesis(
    session_id: &str,
    writer: &SigningKey,
    witness: &SigningKey,
) -> OpenedJournalGenesis {
    let genesis = JournalGenesis {
        scope: JournalScope::Session {
            session_id: session_id.to_owned(),
        },
        mode: JournalMode::StrictChain,
        app_module_hash: ContentId::new(HashProfile::RawBlake3_256, [0x22; 32]),
        initial_writer_set: WriterSetSpec {
            epoch: 0,
            writers: BTreeSet::from([writer.verifying_key().to_bytes()]),
        },
        checkpoint_policy: JournalCheckpointPolicy {
            max_entries: 8,
            quorum_m: 1,
            witness_keys: BTreeSet::from([witness.verifying_key().to_bytes()]),
        },
    };
    genesis
        .sign(LogicalGraphId::new([0x10; 32]), "ctx", "writer", writer)
        .unwrap()
}

#[test]
fn verdict_accepts_and_constants_table() {
    assert_eq!(MAX_WAITING, 64);
    assert!(Verdict::Accept.accepts());
    assert!(!Verdict::Wait.accepts());
    assert!(!Verdict::Reject("bad".to_owned()).accepts());
}

#[test]
fn verifier_initial_state_and_fence_checks_table() {
    let writer = key(1);
    let witness = key(2);
    let genesis_a = open_test_genesis("sess-a", &writer, &witness);
    let genesis_b = open_test_genesis("sess-b", &writer, &witness);

    let mut verifier = JournalGossipVerifier::new(genesis_a.clone()).unwrap();
    assert_eq!(verifier.waiting(), 0);
    assert!(verifier.take_promoted().is_empty());
    assert!(verifier.chain().policy_for_epoch(0).is_some());

    let scope_a = journal_scope_digest(&genesis_a.genesis.scope).unwrap();
    let scope_b = journal_scope_digest(&genesis_b.genesis.scope).unwrap();

    // Valid fence for genesis_a is accepted
    let good_fence = GossipRecord::Fence(WriterKeyFence {
        journal_id: genesis_a.id,
        scope_digest: scope_a,
        fenced_writer_key: writer.verifying_key().to_bytes(),
        fenced_after_seq: 3,
    });
    assert_eq!(verifier.check(&good_fence), Verdict::Accept);

    // Fence naming another journal is rejected
    let other_journal_fence = GossipRecord::Fence(WriterKeyFence {
        journal_id: genesis_b.id,
        scope_digest: scope_b,
        fenced_writer_key: writer.verifying_key().to_bytes(),
        fenced_after_seq: 1,
    });
    assert!(matches!(
        verifier.check(&other_journal_fence),
        Verdict::Reject(_)
    ));

    // Fence with mismatched scope digest is rejected
    let bad_scope_fence = GossipRecord::Fence(WriterKeyFence {
        journal_id: genesis_a.id,
        scope_digest: scope_b,
        fenced_writer_key: writer.verifying_key().to_bytes(),
        fenced_after_seq: 1,
    });
    assert!(matches!(
        verifier.check(&bad_scope_fence),
        Verdict::Reject(_)
    ));

    // Fence with zero scope digest is rejected
    let zero_scope_fence = GossipRecord::Fence(WriterKeyFence {
        journal_id: genesis_a.id,
        scope_digest: [0u8; 32],
        fenced_writer_key: writer.verifying_key().to_bytes(),
        fenced_after_seq: 1,
    });
    assert!(matches!(
        verifier.check(&zero_scope_fence),
        Verdict::Reject(_)
    ));
}
