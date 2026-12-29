//! Defensive offline-replay adversarial tests for `id_core::graph::journal_gossip_verify`
//! (`Refs #27653`, `Refs #6487`).
//!
//! Verifies fail-closed behavior and wait-queue bounds for gossiped journal maintenance records:
//! - out-of-order handovers and prune tombstones wait, deduplicate idempotently, and promote
//!   transitively once the missing predecessor handover arrives
//! - replayed handovers are idempotent while conflicting rotations for a held epoch are rejected
//! - the `MAX_WAITING` wait-queue cap is strictly enforced without dropping earlier waiting entries
//! - cross-journal and cross-scope records are rejected immediately
//! - fork resolutions require an explicit `ForkResolutionPolicy`, matching `scope_digest`, and
//!   valid approver quorum signatures
//! - quorum-deficient prune tombstones are rejected and never parked in `waiting`

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::{Signer as _, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::graph::journal::{
    JournalCheckpoint, JournalCheckpointPolicy, JournalEntry, JournalGenesis, JournalMode,
    JournalPayload, JournalScope, OpenedJournalCheckpoint, OpenedJournalEntry,
    OpenedJournalGenesis, WitnessAttestation, WriterSetSpec, advance_chain_acc, genesis_chain_acc,
};
use id_core::graph::journal_gossip::GossipRecord;
use id_core::graph::journal_gossip_verify::{JournalGossipVerifier, MAX_WAITING, Verdict};
use id_core::graph::journal_handover::{
    HandoverId, JOURNAL_HANDOVER_WIRE_VERSION, PrefixPrunePayload, PrefixPruneTombstone,
    WitnessHandoverCheckpoint, WitnessHandoverPayload, policy_digest,
};
use id_core::graph::journal_reconcile::{
    ArchivedBranchReceipt, ForkBranchSelector, ForkResolutionPolicy,
    JOURNAL_RECONCILE_WIRE_VERSION, JournalForkResolution, JournalForkResolutionPayload,
    WriterKeyFence, journal_scope_digest,
};
use id_core::id_shape::{ContentId, DIGEST_BYTES, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

/// Witness-attestation preimage, reconstructed test-side: production keeps
/// `witness_preimage` `pub(crate)` (graph/journal.rs internal helpers), so
/// this suite rebuilds the wire preimage from the published domain separator
/// (`WITNESS_ATTESTATION_DOMAIN` in graph/journal.rs) and the checkpoint's
/// public `attestation_digest`.
fn witness_preimage(checkpoint_digest: &[u8; DIGEST_BYTES]) -> Vec<u8> {
    let mut out = Vec::with_capacity(b"id/journal-witness/v1\0".len() + DIGEST_BYTES);
    out.extend_from_slice(b"id/journal-witness/v1\0");
    out.extend_from_slice(checkpoint_digest);
    out
}

fn key_from_seed(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes[0] = seed.wrapping_mul(37).wrapping_add(1);
    bytes[1] = seed;
    bytes[31] = seed ^ 0x5A;
    SigningKey::from_bytes(&bytes)
}

fn graph_id(seed: u8) -> LogicalGraphId {
    LogicalGraphId::new([seed; 32])
}

fn policy_of(max_entries: u64, quorum_m: u16, keys: &[&SigningKey]) -> JournalCheckpointPolicy {
    JournalCheckpointPolicy {
        max_entries,
        quorum_m,
        witness_keys: keys.iter().map(|k| k.verifying_key().to_bytes()).collect(),
    }
}

fn make_genesis(
    writer: &SigningKey,
    policy: JournalCheckpointPolicy,
    scope_tag: &str,
) -> OpenedJournalGenesis {
    let mut writers = BTreeSet::new();
    writers.insert(writer.verifying_key().to_bytes());
    let genesis = JournalGenesis {
        scope: JournalScope::Session {
            session_id: scope_tag.to_owned(),
        },
        mode: JournalMode::StrictChain,
        app_module_hash: ContentId::new(HashProfile::RawBlake3_256, [0x42; 32]),
        initial_writer_set: WriterSetSpec { epoch: 0, writers },
        checkpoint_policy: policy,
    };
    genesis
        .sign(graph_id(1), "test/genesis", "writer-0", writer)
        .unwrap()
}

fn build_strict_chain(
    genesis: &OpenedJournalGenesis,
    writer: &SigningKey,
    len: usize,
) -> (Vec<OpenedJournalEntry>, Vec<[u8; DIGEST_BYTES]>) {
    let mut entries = Vec::with_capacity(len);
    let mut accs = Vec::with_capacity(len);
    let mut prev = genesis.id;
    let mut acc = genesis_chain_acc(&genesis.id);
    for seq in 1..=(len as u64) {
        let payload_bytes = encode_canonical(&Value::Map(vec![(
            Value::Text("seq".to_owned()),
            Value::UInt(seq),
        )]))
        .unwrap();
        let entry = JournalEntry {
            journal_id: genesis.id,
            seq,
            prev: vec![prev],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: JournalPayload::InlineCbor(payload_bytes),
        };
        let opened = entry
            .sign(graph_id(1), "test/entry", "writer-0", writer)
            .unwrap();
        acc = advance_chain_acc(&acc, &opened.id);
        prev = opened.id;
        entries.push(opened);
        accs.push(acc);
    }
    (entries, accs)
}

fn make_checkpoint(
    genesis: &OpenedJournalGenesis,
    writer: &SigningKey,
    entry: &OpenedJournalEntry,
    chain_acc_hash: [u8; DIGEST_BYTES],
    witnesses: &[&SigningKey],
) -> OpenedJournalCheckpoint {
    let mut cp = JournalCheckpoint {
        journal_id: genesis.id,
        checkpoint_seq: entry.entry.seq,
        entry_id: entry.id,
        prev_checkpoint_id: None,
        chain_acc_hash,
        state_snapshot: None,
        witness_sigs: Vec::new(),
    };
    let preimage = witness_preimage(&cp.attestation_digest());
    let mut atts: Vec<WitnessAttestation> = witnesses
        .iter()
        .map(|w| WitnessAttestation {
            key: w.verifying_key().to_bytes(),
            signature: w.sign(&preimage).to_bytes(),
        })
        .collect();
    atts.sort_by_key(|a| a.key);
    cp.witness_sigs = atts;
    cp.sign(graph_id(1), "test/cp", "writer-0", writer).unwrap()
}

#[allow(clippy::too_many_arguments)]
fn make_handover(
    genesis: &OpenedJournalGenesis,
    from_epoch: u64,
    prev_handover_id: Option<HandoverId>,
    anchor_entry: &OpenedJournalEntry,
    anchor_acc: [u8; DIGEST_BYTES],
    outgoing_policy: &JournalCheckpointPolicy,
    outgoing_signers: &[&SigningKey],
    next_policy: JournalCheckpointPolicy,
    incoming_signers: &[&SigningKey],
) -> WitnessHandoverCheckpoint {
    let payload = WitnessHandoverPayload {
        v: JOURNAL_HANDOVER_WIRE_VERSION,
        journal_id: genesis.id,
        from_epoch,
        to_epoch: from_epoch + 1,
        prev_handover_id,
        anchor_seq: anchor_entry.entry.seq,
        anchor_entry_id: anchor_entry.id,
        anchor_chain_acc_hash: anchor_acc,
        anchor_checkpoint_id: None,
        prev_policy_digest: policy_digest(outgoing_policy).unwrap(),
        next_policy,
        reason: format!("rotate epoch {from_epoch} -> {}", from_epoch + 1),
    };
    WitnessHandoverCheckpoint::sign(payload, outgoing_policy, outgoing_signers, incoming_signers)
        .unwrap()
}

fn make_resolution(
    genesis: &OpenedJournalGenesis,
    writer: &SigningKey,
    entries: &[OpenedJournalEntry],
    accs: &[[u8; DIGEST_BYTES]],
    scope_digest: [u8; 32],
    approvers: &[&SigningKey],
    policy: &ForkResolutionPolicy,
) -> JournalForkResolution {
    let fork_proof_digest = [0x33; DIGEST_BYTES];
    let fence = WriterKeyFence {
        journal_id: genesis.id,
        scope_digest,
        fenced_writer_key: writer.verifying_key().to_bytes(),
        fenced_after_seq: entries[2].entry.seq,
    };
    let archived_branch_receipt = ArchivedBranchReceipt {
        v: JOURNAL_RECONCILE_WIRE_VERSION,
        journal_id: genesis.id,
        fork_proof_digest,
        archived_branch: ForkBranchSelector::BranchB,
        archived_entry_ids: vec![entries[3].id],
        archived_branch_digest: [0x44; DIGEST_BYTES],
        archive_blob_ref: None,
    };
    let payload = JournalForkResolutionPayload {
        v: JOURNAL_RECONCILE_WIRE_VERSION,
        resolution_nonce: [0x19; 16],
        journal_id: genesis.id,
        fork_proof_digest,
        common_ancestor_seq: entries[1].entry.seq,
        common_ancestor_id: entries[1].id,
        surviving_branch: ForkBranchSelector::BranchA,
        surviving_head_seq: entries[4].entry.seq,
        surviving_head_id: entries[4].id,
        surviving_head_chain_acc_hash: accs[4],
        surviving_branch_digest: [0x55; DIGEST_BYTES],
        archived_branch_receipt,
        writer_fence: fence,
        replacement_writer_set: None,
        reintegration_plan: None,
        reason: "resolve equivocating branch".to_owned(),
    };
    JournalForkResolution::sign(payload, approvers, policy).unwrap()
}

#[test]
fn out_of_order_handovers_and_prune_promote_transitively_and_drain_once() {
    let writer = key_from_seed(1);
    let (w0a, w0b) = (key_from_seed(10), key_from_seed(11));
    let (w1a, w1b) = (key_from_seed(20), key_from_seed(21));
    let (w2a, w2b) = (key_from_seed(30), key_from_seed(31));
    let p0 = policy_of(5, 2, &[&w0a, &w0b]);
    let p1 = policy_of(5, 2, &[&w1a, &w1b]);
    let p2 = policy_of(5, 2, &[&w2a, &w2b]);
    let genesis = make_genesis(&writer, p0.clone(), "gossip-r124-cascade");
    let (entries, accs) = build_strict_chain(&genesis, &writer, 10);

    let h01 = make_handover(
        &genesis,
        0,
        None,
        &entries[3],
        accs[3],
        &p0,
        &[&w0a, &w0b],
        p1.clone(),
        &[&w1a, &w1b],
    );
    let h12 = make_handover(
        &genesis,
        1,
        Some(h01.handover_id().unwrap()),
        &entries[7],
        accs[7],
        &p1,
        &[&w1a, &w1b],
        p2.clone(),
        &[&w2a, &w2b],
    );
    let cp8 = make_checkpoint(&genesis, &writer, &entries[7], accs[7], &[&w2a, &w2b]);
    let prune_payload =
        PrefixPrunePayload::from_checkpoint(&cp8, 2, &p2, None, Some([0xAB; 32]), "compact")
            .unwrap();
    let tombstone = PrefixPruneTombstone::sign(prune_payload, 2, &p2, &[&w2a, &w2b]).unwrap();

    let mut verifier = JournalGossipVerifier::new(genesis).unwrap();
    let rec_prune = GossipRecord::Prune(Box::new(tombstone));
    let rec_h12 = GossipRecord::Handover(Box::new(h12));
    let rec_h01 = GossipRecord::Handover(Box::new(h01));

    // Out-of-order records wait and deduplicate idempotently.
    assert_eq!(verifier.check(&rec_prune), Verdict::Wait);
    assert_eq!(verifier.check(&rec_h12), Verdict::Wait);
    assert_eq!(verifier.check(&rec_h12), Verdict::Wait);
    assert_eq!(verifier.check(&rec_prune), Verdict::Wait);
    assert_eq!(verifier.waiting(), 2);
    assert_eq!(verifier.chain().active_epoch, 0);

    // Arrival of epoch 0->1 handover triggers transitive promotion through epoch 2.
    assert_eq!(verifier.check(&rec_h01), Verdict::Accept);
    assert_eq!(verifier.chain().active_epoch, 2);
    assert_eq!(verifier.waiting(), 0);

    let promoted = verifier.take_promoted();
    assert_eq!(promoted.len(), 2);
    assert!(promoted.contains(&rec_h12));
    assert!(promoted.contains(&rec_prune));
    assert!(verifier.take_promoted().is_empty());
}

#[test]
fn replayed_handover_is_idempotent_while_conflicting_rotation_is_rejected() {
    let writer = key_from_seed(2);
    let (w0a, w0b) = (key_from_seed(12), key_from_seed(13));
    let (w1a, w1b) = (key_from_seed(22), key_from_seed(23));
    let (w2a, w2b) = (key_from_seed(32), key_from_seed(33));
    let p0 = policy_of(5, 2, &[&w0a, &w0b]);
    let p1 = policy_of(5, 2, &[&w1a, &w1b]);
    let p2 = policy_of(5, 2, &[&w2a, &w2b]);
    let genesis = make_genesis(&writer, p0.clone(), "gossip-r124-equivocation");
    let (entries, accs) = build_strict_chain(&genesis, &writer, 6);

    let h01 = make_handover(
        &genesis,
        0,
        None,
        &entries[3],
        accs[3],
        &p0,
        &[&w0a, &w0b],
        p1,
        &[&w1a, &w1b],
    );
    let rival_h01 = make_handover(
        &genesis,
        0,
        None,
        &entries[3],
        accs[3],
        &p0,
        &[&w0a, &w0b],
        p2,
        &[&w2a, &w2b],
    );

    let mut verifier = JournalGossipVerifier::new(genesis).unwrap();
    let rec_h01 = GossipRecord::Handover(Box::new(h01));
    assert_eq!(verifier.check(&rec_h01), Verdict::Accept);
    assert_eq!(verifier.chain().active_epoch, 1);

    // Exact replay of already-verified rotation is accepted idempotently.
    assert_eq!(verifier.check(&rec_h01), Verdict::Accept);
    assert_eq!(verifier.chain().active_epoch, 1);

    // Conflicting rotation for the already-held epoch 0 is rejected.
    let verdict = verifier.check(&GossipRecord::Handover(Box::new(rival_h01)));
    assert!(matches!(verdict, Verdict::Reject(_)));
    assert_eq!(verifier.chain().active_epoch, 1);
}

#[test]
fn waiting_queue_cap_enforces_max_waiting_and_rejects_overflow() {
    let writer = key_from_seed(3);
    let (w0a, w0b) = (key_from_seed(14), key_from_seed(15));
    let (w1a, w1b) = (key_from_seed(24), key_from_seed(25));
    let p0 = policy_of(5, 2, &[&w0a, &w0b]);
    let p1 = policy_of(5, 2, &[&w1a, &w1b]);
    let genesis = make_genesis(&writer, p0.clone(), "gossip-r124-wait-cap");
    let (entries, accs) = build_strict_chain(&genesis, &writer, 4);

    let template = make_handover(
        &genesis,
        0,
        None,
        &entries[2],
        accs[2],
        &p0,
        &[&w0a, &w0b],
        p1,
        &[&w1a, &w1b],
    );

    let mut verifier = JournalGossipVerifier::new(genesis).unwrap();
    let mut first_future: Option<GossipRecord> = None;
    for offset in 1..=(MAX_WAITING as u64) {
        let mut future = template.clone();
        future.payload.from_epoch = offset;
        future.payload.to_epoch = offset + 1;
        let rec = GossipRecord::Handover(Box::new(future));
        if first_future.is_none() {
            first_future = Some(rec.clone());
        }
        assert_eq!(verifier.check(&rec), Verdict::Wait);
    }
    assert_eq!(verifier.waiting(), MAX_WAITING);

    // Re-checking an already-queued record remains Wait even at capacity.
    assert_eq!(
        verifier.check(first_future.as_ref().unwrap()),
        Verdict::Wait
    );
    assert_eq!(verifier.waiting(), MAX_WAITING);

    // One more distinct future-epoch record beyond MAX_WAITING is rejected.
    let mut overflow = template;
    overflow.payload.from_epoch = (MAX_WAITING as u64) + 1;
    overflow.payload.to_epoch = (MAX_WAITING as u64) + 2;
    let overflow_verdict = verifier.check(&GossipRecord::Handover(Box::new(overflow)));
    assert!(matches!(overflow_verdict, Verdict::Reject(_)));
    assert_eq!(verifier.waiting(), MAX_WAITING);
}

#[test]
fn cross_journal_and_cross_scope_records_are_rejected() {
    let writer = key_from_seed(4);
    let (w0a, w0b) = (key_from_seed(16), key_from_seed(17));
    let (w1a, w1b) = (key_from_seed(26), key_from_seed(27));
    let p0 = policy_of(5, 2, &[&w0a, &w0b]);
    let p1 = policy_of(5, 2, &[&w1a, &w1b]);
    let genesis_a = make_genesis(&writer, p0.clone(), "gossip-r124-journal-a");
    let genesis_b = make_genesis(&writer, p0.clone(), "gossip-r124-journal-b");
    let (entries_a, accs_a) = build_strict_chain(&genesis_a, &writer, 6);

    let h01_a = make_handover(
        &genesis_a,
        0,
        None,
        &entries_a[3],
        accs_a[3],
        &p0,
        &[&w0a, &w0b],
        p1,
        &[&w1a, &w1b],
    );
    let scope_a = journal_scope_digest(&genesis_a.genesis.scope).unwrap();
    let fence_a = WriterKeyFence {
        journal_id: genesis_a.id,
        scope_digest: scope_a,
        fenced_writer_key: writer.verifying_key().to_bytes(),
        fenced_after_seq: 3,
    };

    let mut verifier_b = JournalGossipVerifier::new(genesis_b).unwrap();
    assert!(matches!(
        verifier_b.check(&GossipRecord::Handover(Box::new(h01_a))),
        Verdict::Reject(_)
    ));
    assert!(matches!(
        verifier_b.check(&GossipRecord::Fence(fence_a.clone())),
        Verdict::Reject(_)
    ));
    assert_eq!(verifier_b.waiting(), 0);

    // Same journal, wrong scope_digest on a WriterKeyFence is rejected.
    let mut verifier_a = JournalGossipVerifier::new(genesis_a).unwrap();
    assert_eq!(
        verifier_a.check(&GossipRecord::Fence(fence_a.clone())),
        Verdict::Accept
    );
    let mut wrong_scope_fence = fence_a;
    wrong_scope_fence.scope_digest = [0xEE; 32];
    assert!(matches!(
        verifier_a.check(&GossipRecord::Fence(wrong_scope_fence)),
        Verdict::Reject(_)
    ));
}

#[test]
fn fork_resolution_requires_policy_matching_scope_and_quorum() {
    let writer = key_from_seed(5);
    let (w0a, w0b) = (key_from_seed(18), key_from_seed(19));
    let (op1, op2) = (key_from_seed(40), key_from_seed(41));
    let p0 = policy_of(5, 2, &[&w0a, &w0b]);
    let genesis = make_genesis(&writer, p0, "gossip-r124-resolution");
    let (entries, accs) = build_strict_chain(&genesis, &writer, 6);
    let scope_digest = journal_scope_digest(&genesis.genesis.scope).unwrap();

    let mut approver_keys = BTreeSet::new();
    approver_keys.insert(op1.verifying_key().to_bytes());
    approver_keys.insert(op2.verifying_key().to_bytes());
    let policy = ForkResolutionPolicy::operator_quorum(2, approver_keys).unwrap();

    let valid_res = make_resolution(
        &genesis,
        &writer,
        &entries,
        &accs,
        scope_digest,
        &[&op1, &op2],
        &policy,
    );

    // Without a configured ForkResolutionPolicy, even a validly signed resolution is rejected.
    let mut no_policy_verifier = JournalGossipVerifier::new(genesis.clone()).unwrap();
    assert!(matches!(
        no_policy_verifier.check(&GossipRecord::Resolution(Box::new(valid_res.clone()))),
        Verdict::Reject(_)
    ));

    let mut verifier = JournalGossipVerifier::new(genesis.clone())
        .unwrap()
        .with_resolution_policy(policy.clone());

    // Quorum-deficient resolution (truncated approvals) is rejected.
    let mut short_res = valid_res.clone();
    short_res.approvals.truncate(1);
    assert!(matches!(
        verifier.check(&GossipRecord::Resolution(Box::new(short_res))),
        Verdict::Reject(_)
    ));

    // Resolution with mismatched scope_digest is rejected.
    let wrong_scope_res = make_resolution(
        &genesis,
        &writer,
        &entries,
        &accs,
        [0x77; 32],
        &[&op1, &op2],
        &policy,
    );
    assert!(matches!(
        verifier.check(&GossipRecord::Resolution(Box::new(wrong_scope_res))),
        Verdict::Reject(_)
    ));

    // Valid quorum-signed, matching-scope resolution is accepted.
    assert_eq!(
        verifier.check(&GossipRecord::Resolution(Box::new(valid_res))),
        Verdict::Accept
    );
}

#[test]
fn quorum_deficient_prune_tombstone_is_rejected_without_queuing() {
    let writer = key_from_seed(6);
    let (w0a, w0b) = (key_from_seed(28), key_from_seed(29));
    let p0 = policy_of(5, 2, &[&w0a, &w0b]);
    let genesis = make_genesis(&writer, p0.clone(), "gossip-r124-prune-quorum");
    let (entries, accs) = build_strict_chain(&genesis, &writer, 6);

    let cp4 = make_checkpoint(&genesis, &writer, &entries[3], accs[3], &[&w0a, &w0b]);
    let prune_payload =
        PrefixPrunePayload::from_checkpoint(&cp4, 0, &p0, None, Some([0xCD; 32]), "compact")
            .unwrap();
    let mut tombstone = PrefixPruneTombstone::sign(prune_payload, 0, &p0, &[&w0a, &w0b]).unwrap();
    tombstone.witness_sigs.truncate(1);

    let mut verifier = JournalGossipVerifier::new(genesis).unwrap();
    assert!(matches!(
        verifier.check(&GossipRecord::Prune(Box::new(tombstone))),
        Verdict::Reject(_)
    ));
    assert_eq!(verifier.waiting(), 0);
}
