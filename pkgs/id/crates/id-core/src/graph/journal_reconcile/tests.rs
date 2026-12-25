//! Unit, adversarial, mutation-killer (`MR-01..MR-19`, `BUG-C1..C4`, `BLOCKER-5A`),
//! and `proptest!` suites for [`super`].

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use curve25519_dalek::constants::{ED25519_BASEPOINT_POINT, EIGHT_TORSION};
use ed25519_dalek::SigningKey;
use proptest::prelude::*;

use crate::canonical_cbor::{Value, decode_canonical, encode_canonical};
use crate::id_shape::{ContentId, DIGEST_BYTES, HashProfile};
use crate::signed_envelope::{EnvelopeId, LogicalGraphId};

use super::super::journal::{
    JournalCheckpointPolicy, JournalEntry, JournalForkProof, JournalGenesis, JournalMode,
    JournalPayload, JournalScope, OpenedJournalEntry, OpenedJournalGenesis, WriterSetSpec,
    advance_chain_acc, genesis_chain_acc,
};
use super::*;

fn env_proptest_config(default_cases: u32) -> ProptestConfig {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|raw| raw.parse::<u32>().ok())
        .filter(|&count| count > 0)
        .unwrap_or(default_cases);
    ProptestConfig::with_cases(cases)
}

fn key_from_seed(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes[0] = seed.wrapping_mul(41).wrapping_add(3);
    bytes[1] = seed;
    bytes[31] = seed ^ 0xA5;
    SigningKey::from_bytes(&bytes)
}

fn graph_id(seed: u8) -> LogicalGraphId {
    LogicalGraphId::new([seed; 32])
}

fn make_genesis(
    mode: JournalMode,
    writers_list: &[&SigningKey],
    scope_tag: &str,
) -> OpenedJournalGenesis {
    let writers: BTreeSet<[u8; 32]> = writers_list
        .iter()
        .map(|k| k.verifying_key().to_bytes())
        .collect();
    let genesis = JournalGenesis {
        scope: JournalScope::User {
            account_id: "acct-1".to_owned(),
            app_id: scope_tag.to_owned(),
        },
        mode,
        app_module_hash: ContentId::new(HashProfile::RawBlake3_256, [0x24; 32]),
        initial_writer_set: WriterSetSpec { epoch: 0, writers },
        checkpoint_policy: JournalCheckpointPolicy {
            max_entries: 10,
            quorum_m: 0,
            witness_keys: BTreeSet::new(),
        },
    };
    genesis
        .sign(graph_id(1), "test/genesis", "owner", writers_list[0])
        .unwrap()
}

fn sign_inline_entry(
    genesis: &OpenedJournalGenesis,
    writer: &SigningKey,
    seq: u64,
    prev: Vec<EnvelopeId>,
    epoch: u64,
    tag: &str,
) -> OpenedJournalEntry {
    let bytes = encode_canonical(&Value::Text(tag.to_owned())).unwrap();
    JournalEntry {
        journal_id: genesis.id,
        seq,
        prev,
        skip_prev: None,
        writer_set_epoch: epoch,
        payload: JournalPayload::InlineCbor(bytes),
    }
    .sign(graph_id(2), "test/entry", "writer", writer)
    .unwrap()
}

fn sign_blob_entry(
    genesis: &OpenedJournalGenesis,
    writer: &SigningKey,
    seq: u64,
    prev: Vec<EnvelopeId>,
    epoch: u64,
    blob_seed: u8,
) -> OpenedJournalEntry {
    let blob_id =
        EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [blob_seed; 32]));
    JournalEntry {
        journal_id: genesis.id,
        seq,
        prev,
        skip_prev: None,
        writer_set_epoch: epoch,
        payload: JournalPayload::BlobRef(blob_id),
    }
    .sign(graph_id(3), "test/entry", "writer", writer)
    .unwrap()
}

struct StrictForkFixture {
    genesis: OpenedJournalGenesis,
    writer: SigningKey,
    replacement: SigningKey,
    op1: SigningKey,
    op2: SigningKey,
    prefix: Vec<OpenedJournalEntry>,
    common_ancestor_acc: [u8; DIGEST_BYTES],
    proof: JournalForkProof,
    branch_a: Vec<OpenedJournalEntry>,
    branch_b: Vec<OpenedJournalEntry>,
    report: ForkInspectionReport,
    policy: ForkResolutionPolicy,
}

fn build_strict_fork_fixture(prefix_len: usize, len_a: usize, len_b: usize) -> StrictForkFixture {
    let writer = key_from_seed(1);
    let replacement = key_from_seed(2);
    let op1 = key_from_seed(10);
    let op2 = key_from_seed(11);
    let genesis = make_genesis(JournalMode::StrictChain, &[&writer], "reconcile-app");

    let mut prefix = Vec::with_capacity(prefix_len);
    let mut prev = genesis.id;
    let mut acc = genesis_chain_acc(&genesis.id);
    for seq in 1..=(prefix_len as u64) {
        let e = sign_inline_entry(&genesis, &writer, seq, vec![prev], 0, &format!("p-{seq}"));
        acc = advance_chain_acc(&acc, &e.id);
        prev = e.id;
        prefix.push(e);
    }
    let fork_seq = (prefix_len as u64) + 1;
    let raw_left = sign_inline_entry(&genesis, &writer, fork_seq, vec![prev], 0, "fork-left");
    let raw_right = sign_blob_entry(&genesis, &writer, fork_seq, vec![prev], 0, 0x77);
    let proof = JournalForkProof::canonical(
        genesis.id,
        writer.verifying_key().to_bytes(),
        fork_seq,
        raw_left.id,
        raw_right.id,
    );
    let (root_a, root_b) = if raw_left.id == proof.entry_a {
        (raw_left, raw_right)
    } else {
        (raw_right, raw_left)
    };

    let mut branch_a = vec![root_a];
    for step in 1..len_a {
        let prev_a = branch_a[step - 1].id;
        let next = sign_inline_entry(
            &genesis,
            &writer,
            fork_seq + (step as u64),
            vec![prev_a],
            0,
            &format!("a-{step}"),
        );
        branch_a.push(next);
    }
    let mut branch_b = vec![root_b];
    for step in 1..len_b {
        let prev_b = branch_b[step - 1].id;
        let next = sign_inline_entry(
            &genesis,
            &writer,
            fork_seq + (step as u64),
            vec![prev_b],
            0,
            &format!("b-{step}"),
        );
        branch_b.push(next);
    }

    let report = inspect_fork(&genesis, &proof, &branch_a, &branch_b).unwrap();
    let mut ops = BTreeSet::new();
    ops.insert(op1.verifying_key().to_bytes());
    ops.insert(op2.verifying_key().to_bytes());
    let policy = ForkResolutionPolicy::operator_quorum(2, ops).unwrap();

    StrictForkFixture {
        genesis,
        writer,
        replacement,
        op1,
        op2,
        prefix,
        common_ancestor_acc: acc,
        proof,
        branch_a,
        branch_b,
        report,
        policy,
    }
}

fn build_resolution_payload(
    fx: &StrictForkFixture,
    surviving_branch: ForkBranchSelector,
    with_plan: bool,
) -> JournalForkResolutionPayload {
    let surviving = fx.report.branch(surviving_branch);
    let surviving_acc = surviving
        .entries
        .iter()
        .fold(fx.common_ancestor_acc, |acc, e| {
            advance_chain_acc(&acc, &e.entry_id)
        });
    let receipt = build_archived_branch_receipt(&fx.report, surviving_branch, None).unwrap();
    let reintegration_plan = with_plan.then(|| {
        let archived = fx.report.branch(surviving_branch.opposite());
        let steps = archived
            .entries
            .iter()
            .enumerate()
            .map(|(i, e)| ReintegrationAction::ReplayAsSuccessor {
                source_entry_id: e.entry_id,
                source_payload_digest: e.payload_digest,
                target_seq_offset: (i as u64) + 1,
            })
            .collect();
        BranchReintegrationPlan {
            v: JOURNAL_RECONCILE_WIRE_VERSION,
            journal_id: fx.genesis.id,
            fork_proof_digest: fx.report.fork_proof_digest,
            archived_branch_digest: receipt.archived_branch_digest,
            steps,
        }
    });

    let mut repl_writers = BTreeSet::new();
    repl_writers.insert(fx.replacement.verifying_key().to_bytes());
    JournalForkResolutionPayload {
        v: JOURNAL_RECONCILE_WIRE_VERSION,
        resolution_nonce: [0x11; 16],
        journal_id: fx.genesis.id,
        fork_proof_digest: fx.report.fork_proof_digest,
        common_ancestor_seq: fx.report.common_ancestor_seq,
        common_ancestor_id: fx.report.common_ancestor_id,
        surviving_branch,
        surviving_head_seq: surviving.head_seq,
        surviving_head_id: surviving.head_entry_id,
        surviving_head_chain_acc_hash: surviving_acc,
        surviving_branch_digest: surviving.branch_digest,
        archived_branch_receipt: receipt,
        writer_fence: WriterKeyFence {
            journal_id: fx.genesis.id,
            scope_digest: journal_scope_digest(&fx.genesis.genesis.scope).unwrap(),
            fenced_writer_key: fx.proof.signer,
            fenced_after_seq: surviving.head_seq,
        },
        replacement_writer_set: Some(WriterSetSpec {
            epoch: 1,
            writers: repl_writers,
        }),
        reintegration_plan,
        reason: "resolve accidental dual-device offline fork".to_owned(),
    }
}

#[test]
fn domain_tags_are_nul_terminated_and_pairwise_distinct() {
    let tags: [&[u8]; 8] = [
        FORK_PROOF_DIGEST_DOMAIN,
        FORK_BRANCH_DIGEST_DOMAIN,
        FORK_REPORT_DIGEST_DOMAIN,
        WRITER_FENCE_SCOPE_DIGEST_DOMAIN,
        ARCHIVED_BRANCH_RECEIPT_DIGEST_DOMAIN,
        REINTEGRATION_PLAN_DIGEST_DOMAIN,
        FORK_RESOLUTION_SIGNING_DOMAIN,
        FORK_RESOLUTION_ID_DIGEST_DOMAIN,
    ];
    let mut set = BTreeSet::new();
    for tag in tags {
        assert_eq!(tag.last(), Some(&0u8));
        assert!(set.insert(tag));
    }
    assert_eq!(set.len(), 8);
}

#[test]
fn end_to_end_strict_chain_inspection_and_resolution_roundtrip() {
    let fx = build_strict_fork_fixture(2, 3, 2);
    assert_eq!(fx.report.common_ancestor_seq, 2);
    assert_eq!(fx.report.common_ancestor_id, fx.prefix[1].id);
    assert_eq!(fx.report.diverging_diffs.len(), 3);
    assert_eq!(fx.report.affected_summary.total_diverging_entries, 5);
    assert_eq!(fx.report.affected_summary.affected_blob_refs.len(), 1);

    // CBOR roundtrip of report.
    let rep_bytes = fx.report.to_canonical_cbor().unwrap();
    let rep_dec = ForkInspectionReport::decode_canonical(&rep_bytes).unwrap();
    assert_eq!(rep_dec, fx.report);
    assert_eq!(
        rep_dec.report_digest().unwrap(),
        fx.report.report_digest().unwrap()
    );

    // Resolution choosing BranchA with bijective reintegration plan.
    let payload = build_resolution_payload(&fx, ForkBranchSelector::BranchA, true);
    let resolution = JournalForkResolution::sign(payload, &[&fx.op1, &fx.op2], &fx.policy).unwrap();
    let encoded_resolution = resolution.to_canonical_cbor().unwrap();
    let decoded_resolution = JournalForkResolution::decode_canonical(&encoded_resolution).unwrap();
    assert_eq!(decoded_resolution, resolution);

    let verified = verify_fork_resolution_from_entries(
        &fx.genesis,
        &fx.proof,
        &fx.branch_a,
        &fx.branch_b,
        fx.common_ancestor_acc,
        &decoded_resolution,
        &fx.policy,
    )
    .unwrap();
    assert_eq!(verified.unfrozen_high_water.seq, 5);
    assert_eq!(verified.unfrozen_high_water.entry_id, fx.branch_a[2].id);
    assert_eq!(verified.verified_approvers.len(), 2);
}

#[test]
fn causal_dag_fork_inspection_and_resolution() {
    let writer_a = key_from_seed(20);
    let writer_b = key_from_seed(21);
    let op = key_from_seed(22);
    let genesis = make_genesis(JournalMode::CausalDag, &[&writer_a, &writer_b], "dag-app");

    let e1_a1 = sign_inline_entry(&genesis, &writer_a, 1, vec![genesis.id], 0, "a1-v1");
    let e1_a2 = sign_inline_entry(&genesis, &writer_a, 1, vec![genesis.id], 0, "a1-v2");
    let proof = JournalForkProof::canonical(
        genesis.id,
        writer_a.verifying_key().to_bytes(),
        1,
        e1_a1.id,
        e1_a2.id,
    );
    let (ra, rb) = if e1_a1.id == proof.entry_a {
        (e1_a1, e1_a2)
    } else {
        (e1_a2, e1_a1)
    };
    let report = inspect_fork(
        &genesis,
        &proof,
        std::slice::from_ref(&ra),
        std::slice::from_ref(&rb),
    )
    .unwrap();
    assert_eq!(report.common_ancestor_seq, 0);
    assert_eq!(report.common_ancestor_id, genesis.id);

    let mut ops = BTreeSet::new();
    ops.insert(op.verifying_key().to_bytes());
    let policy = ForkResolutionPolicy::operator_quorum(1, ops).unwrap();
    let receipt =
        build_archived_branch_receipt(&report, ForkBranchSelector::BranchA, None).unwrap();
    let surviving_acc = advance_chain_acc(&genesis_chain_acc(&genesis.id), &ra.id);

    let mut repl = BTreeSet::new();
    repl.insert(writer_b.verifying_key().to_bytes());
    let payload = JournalForkResolutionPayload {
        v: JOURNAL_RECONCILE_WIRE_VERSION,
        resolution_nonce: [0x22; 16],
        journal_id: genesis.id,
        fork_proof_digest: report.fork_proof_digest,
        common_ancestor_seq: 0,
        common_ancestor_id: genesis.id,
        surviving_branch: ForkBranchSelector::BranchA,
        surviving_head_seq: 1,
        surviving_head_id: ra.id,
        surviving_head_chain_acc_hash: surviving_acc,
        surviving_branch_digest: report.branch_a.branch_digest,
        archived_branch_receipt: receipt,
        writer_fence: WriterKeyFence {
            journal_id: genesis.id,
            scope_digest: journal_scope_digest(&genesis.genesis.scope).unwrap(),
            fenced_writer_key: proof.signer,
            fenced_after_seq: 1,
        },
        replacement_writer_set: Some(WriterSetSpec {
            epoch: 1,
            writers: repl,
        }),
        reintegration_plan: None,
        reason: "fence equivocating DAG writer A".to_owned(),
    };
    let res = JournalForkResolution::sign(payload, &[&op], &policy).unwrap();
    let verified = verify_fork_resolution(
        &genesis,
        &report,
        genesis_chain_acc(&genesis.id),
        &res,
        &policy,
    )
    .unwrap();
    assert_eq!(verified.unfrozen_high_water.entry_id, ra.id);
}

// MR-01: self-fork (entry_a == entry_b) and reversed order (entry_a > entry_b) rejected.
#[test]
fn rejects_self_fork_and_reversed_fork_proof() {
    let fx = build_strict_fork_fixture(1, 1, 1);
    let self_fork = JournalForkProof {
        entry_b: fx.proof.entry_a,
        ..fx.proof
    };
    assert!(matches!(
        fork_proof_digest(&self_fork),
        Err(ReconcileError::InvalidForkProof { .. })
    ));

    let reversed = JournalForkProof {
        entry_a: fx.proof.entry_b,
        entry_b: fx.proof.entry_a,
        ..fx.proof
    };
    assert!(matches!(
        fork_proof_digest(&reversed),
        Err(ReconcileError::InvalidForkProof { .. })
    ));
}

// MR-02: unauthorized signer fork proof rejected.
#[test]
fn rejects_fork_proof_from_unauthorized_signer() {
    let fx = build_strict_fork_fixture(1, 1, 1);
    let intruder = key_from_seed(99);
    let e1 = sign_inline_entry(&fx.genesis, &intruder, 2, vec![fx.prefix[0].id], 0, "i1");
    let e2 = sign_inline_entry(&fx.genesis, &intruder, 2, vec![fx.prefix[0].id], 0, "i2");
    let bad_proof = JournalForkProof::canonical(
        fx.genesis.id,
        intruder.verifying_key().to_bytes(),
        2,
        e1.id,
        e2.id,
    );
    let (a, b) = if e1.id == bad_proof.entry_a {
        (e1, e2)
    } else {
        (e2, e1)
    };
    assert!(matches!(
        inspect_fork(&fx.genesis, &bad_proof, &[a], &[b]),
        Err(ReconcileError::UnauthorizedForkSigner)
    ));
}

// MR-03 & MR-04: disjoint fork parents and overlapping branches rejected.
#[test]
fn rejects_disjoint_fork_parents_and_overlapping_branches() {
    let fx = build_strict_fork_fixture(2, 1, 1);
    // Create two entries at seq 3 with DIFFERENT parents (`prefix[0]` vs `prefix[1]`).
    let d1 = sign_inline_entry(&fx.genesis, &fx.writer, 3, vec![fx.prefix[0].id], 0, "d1");
    let d2 = sign_inline_entry(&fx.genesis, &fx.writer, 3, vec![fx.prefix[1].id], 0, "d2");
    let proof = JournalForkProof::canonical(
        fx.genesis.id,
        fx.writer.verifying_key().to_bytes(),
        3,
        d1.id,
        d2.id,
    );
    let (a, b) = if d1.id == proof.entry_a {
        (d1, d2)
    } else {
        (d2, d1)
    };
    assert!(matches!(
        inspect_fork(&fx.genesis, &proof, &[a], &[b]),
        Err(ReconcileError::DisjointForkParents)
    ));

    // Overlapping branches in CausalDag (shared merge entry included in both branches).
    let w_a = key_from_seed(30);
    let genesis = make_genesis(JournalMode::CausalDag, &[&w_a], "overlap-dag");
    let r1 = sign_inline_entry(&genesis, &w_a, 1, vec![genesis.id], 0, "r1");
    let r2 = sign_inline_entry(&genesis, &w_a, 1, vec![genesis.id], 0, "r2");
    let dag_proof =
        JournalForkProof::canonical(genesis.id, w_a.verifying_key().to_bytes(), 1, r1.id, r2.id);
    let (ra, rb) = if r1.id == dag_proof.entry_a {
        (r1, r2)
    } else {
        (r2, r1)
    };
    let shared_child = sign_inline_entry(&genesis, &w_a, 2, vec![ra.id, rb.id], 0, "merge");
    assert!(matches!(
        inspect_fork(
            &genesis,
            &dag_proof,
            &[ra, shared_child.clone()],
            &[rb, shared_child],
        ),
        Err(ReconcileError::OverlappingBranches { .. })
    ));
}

// MR-05 & MR-06: resolution replayed against wrong genesis or wrong fork_proof_digest rejected.
#[test]
fn rejects_resolution_replayed_across_mismatched_genesis_or_fork() {
    let fx = build_strict_fork_fixture(1, 2, 1);
    let payload = build_resolution_payload(&fx, ForkBranchSelector::BranchA, false);
    let res =
        JournalForkResolution::sign(payload.clone(), &[&fx.op1, &fx.op2], &fx.policy).unwrap();

    // Replay against a different genesis.
    let other_genesis = make_genesis(JournalMode::StrictChain, &[&fx.writer], "other-app");
    assert!(matches!(
        verify_fork_resolution(
            &other_genesis,
            &fx.report,
            fx.common_ancestor_acc,
            &res,
            &fx.policy
        ),
        Err(ReconcileError::JournalMismatch { .. })
    ));

    // Mutate fork_proof_digest across payload and receipt, re-sign -> ForkProofMismatch.
    let mut wrong_fp = payload;
    wrong_fp.fork_proof_digest[0] ^= 0xFF;
    wrong_fp.archived_branch_receipt.fork_proof_digest = wrong_fp.fork_proof_digest;
    let res_wrong = JournalForkResolution::sign(wrong_fp, &[&fx.op1, &fx.op2], &fx.policy).unwrap();
    assert!(matches!(
        verify_fork_resolution(
            &fx.genesis,
            &fx.report,
            fx.common_ancestor_acc,
            &res_wrong,
            &fx.policy
        ),
        Err(ReconcileError::ForkProofMismatch { .. })
    ));
}

// MR-07: writer fence with wrong scope_digest or wrong key rejected.
#[test]
fn rejects_writer_fence_wrong_scope_or_wrong_key() {
    let fx = build_strict_fork_fixture(1, 2, 1);
    let mut bad_scope = build_resolution_payload(&fx, ForkBranchSelector::BranchA, false);
    bad_scope.writer_fence.scope_digest[0] ^= 0x01;
    let res_scope =
        JournalForkResolution::sign(bad_scope, &[&fx.op1, &fx.op2], &fx.policy).unwrap();
    assert!(matches!(
        verify_fork_resolution(
            &fx.genesis,
            &fx.report,
            fx.common_ancestor_acc,
            &res_scope,
            &fx.policy
        ),
        Err(ReconcileError::InvalidWriterFence { .. })
    ));

    let mut bad_key = build_resolution_payload(&fx, ForkBranchSelector::BranchA, false);
    bad_key.writer_fence.fenced_writer_key = key_from_seed(88).verifying_key().to_bytes();
    let res_key = JournalForkResolution::sign(bad_key, &[&fx.op1, &fx.op2], &fx.policy).unwrap();
    assert!(matches!(
        verify_fork_resolution(
            &fx.genesis,
            &fx.report,
            fx.common_ancestor_acc,
            &res_key,
            &fx.policy
        ),
        Err(ReconcileError::InvalidWriterFence { .. })
    ));
}

// MR-08: leaky (`fenced_after_seq > surviving_head_seq`) or retroactive (`< common_ancestor_seq`) fence rejected.
#[test]
fn rejects_leaky_or_retroactive_writer_fence_seq() {
    let fx = build_strict_fork_fixture(2, 2, 1);
    let mut leaky = build_resolution_payload(&fx, ForkBranchSelector::BranchA, false);
    leaky.writer_fence.fenced_after_seq = leaky.surviving_head_seq + 1;
    assert!(matches!(
        leaky.validate(),
        Err(ReconcileError::InvalidWriterFence { .. })
    ));

    let mut retroactive = build_resolution_payload(&fx, ForkBranchSelector::BranchA, false);
    retroactive.writer_fence.fenced_after_seq = fx.report.common_ancestor_seq - 1;
    assert!(matches!(
        retroactive.validate(),
        Err(ReconcileError::InvalidWriterFence { .. })
    ));
}

// MR-09: fenced writer key still authorized in replacement_writer_set rejected.
#[test]
fn rejects_fenced_writer_still_in_replacement_writer_set() {
    let fx = build_strict_fork_fixture(1, 1, 1);
    let mut payload = build_resolution_payload(&fx, ForkBranchSelector::BranchA, false);
    let mut same_writer = BTreeSet::new();
    same_writer.insert(fx.writer.verifying_key().to_bytes());
    payload.replacement_writer_set = Some(WriterSetSpec {
        epoch: 1,
        writers: same_writer,
    });
    assert!(matches!(
        payload.validate(),
        Err(ReconcileError::FencedKeyStillAuthorized { .. })
    ));

    // Also reject non-advancing replacement_writer_set epoch (epoch == 0).
    let mut no_advance = build_resolution_payload(&fx, ForkBranchSelector::BranchA, false);
    no_advance.replacement_writer_set.as_mut().unwrap().epoch = 0;
    let res = JournalForkResolution::sign(no_advance, &[&fx.op1, &fx.op2], &fx.policy).unwrap();
    assert!(matches!(
        verify_fork_resolution(
            &fx.genesis,
            &fx.report,
            fx.common_ancestor_acc,
            &res,
            &fx.policy
        ),
        Err(ReconcileError::FencedKeyStillAuthorized { .. })
    ));
}

// MR-10 & MR-12: tampered surviving chain_acc_hash or surviving/archived branch digests rejected.
#[test]
fn rejects_tampered_surviving_or_archived_branch_digests() {
    let fx = build_strict_fork_fixture(1, 2, 2);

    // Tampered surviving_head_chain_acc_hash -> ChainAccMismatch.
    let mut bad_acc = build_resolution_payload(&fx, ForkBranchSelector::BranchA, false);
    bad_acc.surviving_head_chain_acc_hash[0] ^= 0xFF;
    let res_acc = JournalForkResolution::sign(bad_acc, &[&fx.op1, &fx.op2], &fx.policy).unwrap();
    assert!(matches!(
        verify_fork_resolution(
            &fx.genesis,
            &fx.report,
            fx.common_ancestor_acc,
            &res_acc,
            &fx.policy
        ),
        Err(ReconcileError::ChainAccMismatch)
    ));

    // Tampered surviving_branch_digest -> BranchMismatch.
    let mut bad_surv = build_resolution_payload(&fx, ForkBranchSelector::BranchA, false);
    bad_surv.surviving_branch_digest[0] ^= 0x42;
    let res_surv = JournalForkResolution::sign(bad_surv, &[&fx.op1, &fx.op2], &fx.policy).unwrap();
    assert!(matches!(
        verify_fork_resolution(
            &fx.genesis,
            &fx.report,
            fx.common_ancestor_acc,
            &res_surv,
            &fx.policy
        ),
        Err(ReconcileError::BranchMismatch { .. })
    ));

    // Tampered archived_branch_digest -> BranchMismatch.
    let mut bad_arch = build_resolution_payload(&fx, ForkBranchSelector::BranchA, false);
    bad_arch.archived_branch_receipt.archived_branch_digest[0] ^= 0x19;
    let res_arch = JournalForkResolution::sign(bad_arch, &[&fx.op1, &fx.op2], &fx.policy).unwrap();
    assert!(matches!(
        verify_fork_resolution(
            &fx.genesis,
            &fx.report,
            fx.common_ancestor_acc,
            &res_arch,
            &fx.policy
        ),
        Err(ReconcileError::BranchMismatch { .. })
    ));
}

// MR-11: archiving the same branch selected as surviving rejected.
#[test]
fn rejects_archiving_same_branch_as_surviving() {
    let fx = build_strict_fork_fixture(1, 1, 1);
    let mut payload = build_resolution_payload(&fx, ForkBranchSelector::BranchA, false);
    payload.archived_branch_receipt.archived_branch = ForkBranchSelector::BranchA;
    assert!(matches!(
        payload.validate(),
        Err(ReconcileError::BranchMismatch { .. })
    ));
}

// MR-13: incomplete (silent LWW drop!) or duplicate reintegration plan rejected.
#[test]
fn rejects_incomplete_or_duplicate_reintegration_plan() {
    let fx = build_strict_fork_fixture(1, 2, 2);
    let mut dropped = build_resolution_payload(&fx, ForkBranchSelector::BranchA, true);
    dropped.reintegration_plan.as_mut().unwrap().steps.pop();
    assert!(matches!(
        dropped.validate(),
        Err(ReconcileError::ReintegrationMismatch { .. })
    ));

    let mut dup = build_resolution_payload(&fx, ForkBranchSelector::BranchA, true);
    let first = dup.reintegration_plan.as_ref().unwrap().steps[0].clone();
    dup.reintegration_plan.as_mut().unwrap().steps[1] = first;
    assert!(matches!(
        dup.validate(),
        Err(ReconcileError::ReintegrationMismatch { .. })
    ));
}

// MR-14: equivocating writer forbidden from self-approving resolution when policy forbids it.
#[test]
fn rejects_equivocating_writer_self_approving_resolution() {
    let fx = build_strict_fork_fixture(1, 1, 1);
    let mut auth = BTreeSet::new();
    auth.insert(fx.writer.verifying_key().to_bytes());
    auth.insert(fx.op1.verifying_key().to_bytes());
    let policy = ForkResolutionPolicy::operator_quorum(1, auth).unwrap();
    assert!(policy.forbid_equivocating_signer);

    let payload = build_resolution_payload(&fx, ForkBranchSelector::BranchA, false);
    assert!(matches!(
        JournalForkResolution::sign(payload, &[&fx.writer], &policy),
        Err(ReconcileError::EquivocatingSignerForbidden)
    ));
}

// MR-15: insufficient quorum, duplicate approver, and weak torsion keys rejected.
#[test]
fn rejects_insufficient_quorum_duplicate_and_weak_approver_keys() {
    let fx = build_strict_fork_fixture(1, 1, 1);
    let payload = build_resolution_payload(&fx, ForkBranchSelector::BranchA, false);

    // Insufficient quorum (1 of 2).
    assert!(matches!(
        JournalForkResolution::sign(payload.clone(), &[&fx.op1], &fx.policy),
        Err(ReconcileError::InsufficientQuorum {
            required: 2,
            verified: 1
        })
    ));

    // Duplicate approver.
    let mut res = JournalForkResolution::sign(payload, &[&fx.op1, &fx.op2], &fx.policy).unwrap();
    res.approvals[1] = res.approvals[0];
    assert!(matches!(
        res.verify_signatures(&fx.policy),
        Err(ReconcileError::DuplicateApprover)
    ));

    // Zero quorum policy rejected.
    assert!(matches!(
        ForkResolutionPolicy::operator_quorum(0, fx.policy.authorized_keys),
        Err(ReconcileError::InsufficientQuorum {
            required: 1,
            verified: 0
        })
    ));

    // All 8 EIGHT_TORSION + mixed-order keys rejected.
    for point in &EIGHT_TORSION {
        let compressed = point.compress().to_bytes();
        assert!(matches!(
            verify_reconcile_public_key(&compressed, "k"),
            Err(ReconcileError::WeakKey { field: "k" })
        ));
    }
    let mixed = (ED25519_BASEPOINT_POINT + EIGHT_TORSION[1])
        .compress()
        .to_bytes();
    assert!(matches!(
        verify_reconcile_public_key(&mixed, "mixed"),
        Err(ReconcileError::WeakKey { field: "mixed" })
    ));
}

// MR-16: evaluate_fenced_entry blocks losing branch, third equivocation, and post-fence writes.
#[test]
fn evaluate_fenced_entry_blocks_losing_branch_and_post_fence_writes() {
    let fx = build_strict_fork_fixture(2, 2, 2);
    let payload = build_resolution_payload(&fx, ForkBranchSelector::BranchA, false);
    let fence = &payload.writer_fence;
    let committed_surviving: Vec<EnvelopeId> = fx.branch_a.iter().map(|e| e.id).collect();

    // Clean pre-fork prefix entry allowed.
    assert_eq!(
        evaluate_fenced_entry(fence, &committed_surviving, 2, &fx.prefix[1]).unwrap(),
        FencedEntryDecision::Allowed
    );
    // Committed surviving entry allowed.
    assert_eq!(
        evaluate_fenced_entry(fence, &committed_surviving, 2, &fx.branch_a[0]).unwrap(),
        FencedEntryDecision::Allowed
    );
    // Losing branch entry in (common_ancestor_seq, fenced_after_seq] blocked!
    assert_eq!(
        evaluate_fenced_entry(fence, &committed_surviving, 2, &fx.branch_b[0]).unwrap(),
        FencedEntryDecision::RejectedArchivedOrUnselected
    );
    // Third equivocation e_c at seq 3 blocked!
    let third = sign_inline_entry(
        &fx.genesis,
        &fx.writer,
        3,
        vec![fx.prefix[1].id],
        0,
        "third-eq",
    );
    assert_eq!(
        evaluate_fenced_entry(fence, &committed_surviving, 2, &third).unwrap(),
        FencedEntryDecision::RejectedArchivedOrUnselected
    );
    // Post-fence write by fenced writer at seq > fenced_after_seq blocked!
    let post_fence = sign_inline_entry(
        &fx.genesis,
        &fx.writer,
        fence.fenced_after_seq + 1,
        vec![fx.branch_a[1].id],
        0,
        "after-fence",
    );
    assert_eq!(
        evaluate_fenced_entry(fence, &committed_surviving, 2, &post_fence).unwrap(),
        FencedEntryDecision::RejectedFenced
    );
    // Replacement writer at seq > fenced_after_seq allowed!
    let repl_entry = sign_inline_entry(
        &fx.genesis,
        &fx.replacement,
        fence.fenced_after_seq + 1,
        vec![fx.branch_a[1].id],
        1,
        "replacement-write",
    );
    assert_eq!(
        evaluate_fenced_entry(fence, &committed_surviving, 2, &repl_entry).unwrap(),
        FencedEntryDecision::Allowed
    );
}

#[test]
fn closed_cbor_rejects_unknown_fields_and_explicit_null() {
    let fx = build_strict_fork_fixture(1, 1, 1);
    let payload = build_resolution_payload(&fx, ForkBranchSelector::BranchA, false);
    let Value::Map(mut pairs) = decode_canonical(&payload.to_canonical_cbor().unwrap()).unwrap()
    else {
        panic!("expected map");
    };
    pairs.push((Value::Text("reintegration_plan".to_owned()), Value::Null));
    let null_cbor = encode_canonical(&Value::Map(pairs)).unwrap();
    assert!(matches!(
        JournalForkResolutionPayload::decode_canonical(&null_cbor),
        Err(ReconcileError::InvalidField {
            field: "reintegration_plan",
            ..
        })
    ));
}

#[test]
fn rejects_replay_as_successor_with_tampered_source_payload_digest() {
    // Kills BUG-C1 / rev2 BLOCKER-5B (verify.rs source_payload_digest cross-check).
    let fx = build_strict_fork_fixture(1, 2, 2);
    let mut payload = build_resolution_payload(&fx, ForkBranchSelector::BranchA, true);

    let ok_res =
        JournalForkResolution::sign(payload.clone(), &[&fx.op1, &fx.op2], &fx.policy).unwrap();
    assert!(
        verify_fork_resolution(
            &fx.genesis,
            &fx.report,
            fx.common_ancestor_acc,
            &ok_res,
            &fx.policy,
        )
        .is_ok()
    );

    let plan = payload.reintegration_plan.as_mut().unwrap();
    match &mut plan.steps[0] {
        ReintegrationAction::ReplayAsSuccessor {
            source_payload_digest,
            ..
        } => {
            source_payload_digest[0] ^= 0xDE;
        }
        other => panic!("expected ReplayAsSuccessor, got {other:?}"),
    }
    let bad_res = JournalForkResolution::sign(payload, &[&fx.op1, &fx.op2], &fx.policy).unwrap();
    assert!(matches!(
        verify_fork_resolution(
            &fx.genesis,
            &fx.report,
            fx.common_ancestor_acc,
            &bad_res,
            &fx.policy,
        ),
        Err(ReconcileError::ReintegrationMismatch { .. })
    ));
}

#[test]
fn rejects_writer_fence_cutting_off_surviving_entries_by_fenced_writer() {
    // Kills rev2 BLOCKER-5A (min_fence_seq <= fenced_after_seq <= surviving.head_seq).
    // Subcase A: StrictChain single writer (surviving BranchA has seqs 2, 3, 4).
    let fx = build_strict_fork_fixture(1, 3, 1);
    let mut p_cut = build_resolution_payload(&fx, ForkBranchSelector::BranchA, false);
    p_cut.writer_fence.fenced_after_seq = 3;
    let res_cut = JournalForkResolution::sign(p_cut, &[&fx.op1, &fx.op2], &fx.policy).unwrap();
    assert!(matches!(
        verify_fork_resolution(
            &fx.genesis,
            &fx.report,
            fx.common_ancestor_acc,
            &res_cut,
            &fx.policy,
        ),
        Err(ReconcileError::InvalidWriterFence { .. })
    ));

    let mut p_anc = build_resolution_payload(&fx, ForkBranchSelector::BranchA, false);
    p_anc.writer_fence.fenced_after_seq = fx.report.common_ancestor_seq;
    let res_anc = JournalForkResolution::sign(p_anc, &[&fx.op1, &fx.op2], &fx.policy).unwrap();
    assert!(matches!(
        verify_fork_resolution(
            &fx.genesis,
            &fx.report,
            fx.common_ancestor_acc,
            &res_anc,
            &fx.policy,
        ),
        Err(ReconcileError::InvalidWriterFence { .. })
    ));

    // Subcase B: Multi-writer CausalDag where W_A writes seqs 1..=2 and W_B extends to seq=5.
    let w_a = key_from_seed(141);
    let w_b = key_from_seed(142);
    let op = key_from_seed(143);
    let genesis = make_genesis(JournalMode::CausalDag, &[&w_a, &w_b], "blocker5a-dag");
    let raw_1 = sign_inline_entry(&genesis, &w_a, 1, vec![genesis.id], 0, "dag-a");
    let raw_2 = sign_inline_entry(&genesis, &w_a, 1, vec![genesis.id], 0, "dag-b");
    let proof = JournalForkProof::canonical(
        genesis.id,
        w_a.verifying_key().to_bytes(),
        1,
        raw_1.id,
        raw_2.id,
    );
    let (ra, rb) = if raw_1.id == proof.entry_a {
        (raw_1, raw_2)
    } else {
        (raw_2, raw_1)
    };
    let a2 = sign_inline_entry(&genesis, &w_a, 2, vec![ra.id], 0, "dag-a2");
    let b5 = sign_inline_entry(&genesis, &w_b, 5, vec![a2.id], 0, "dag-b5");
    let report = inspect_fork(&genesis, &proof, &[ra, a2], &[rb]).unwrap();
    // Re-inspect with b5 appended on branch_a so surviving.head_seq == 5 while W_A max seq == 2.
    let raw_1b = sign_inline_entry(&genesis, &w_a, 1, vec![genesis.id], 0, "dag-a");
    let raw_2b = sign_inline_entry(&genesis, &w_a, 1, vec![genesis.id], 0, "dag-b");
    let (ra2, rb2) = if raw_1b.id == proof.entry_a {
        (raw_1b, raw_2b)
    } else {
        (raw_2b, raw_1b)
    };
    let a2b = sign_inline_entry(&genesis, &w_a, 2, vec![ra2.id], 0, "dag-a2");
    let report_full = inspect_fork(&genesis, &proof, &[ra2, a2b, b5], &[rb2]).unwrap();
    assert_eq!(report_full.branch_a.head_seq, 5);
    assert_eq!(report.common_ancestor_seq, 0);

    let mut ops = BTreeSet::new();
    ops.insert(op.verifying_key().to_bytes());
    let policy = ForkResolutionPolicy::operator_quorum(1, ops).unwrap();
    let anc_acc = genesis_chain_acc(&genesis.id);
    let surv = &report_full.branch_a;
    let surv_acc = surv
        .entries
        .iter()
        .fold(anc_acc, |acc, e| advance_chain_acc(&acc, &e.entry_id));
    let receipt =
        build_archived_branch_receipt(&report_full, ForkBranchSelector::BranchA, None).unwrap();
    let base_payload = JournalForkResolutionPayload {
        v: JOURNAL_RECONCILE_WIRE_VERSION,
        resolution_nonce: [0x5A; 16],
        journal_id: genesis.id,
        fork_proof_digest: report_full.fork_proof_digest,
        common_ancestor_seq: report_full.common_ancestor_seq,
        common_ancestor_id: report_full.common_ancestor_id,
        surviving_branch: ForkBranchSelector::BranchA,
        surviving_head_seq: surv.head_seq,
        surviving_head_id: surv.head_entry_id,
        surviving_head_chain_acc_hash: surv_acc,
        surviving_branch_digest: surv.branch_digest,
        archived_branch_receipt: receipt,
        writer_fence: WriterKeyFence {
            journal_id: genesis.id,
            scope_digest: journal_scope_digest(&genesis.genesis.scope).unwrap(),
            fenced_writer_key: proof.signer,
            fenced_after_seq: 1,
        },
        replacement_writer_set: None,
        reintegration_plan: None,
        reason: "causal dag boundary".to_owned(),
    };

    // fenced_after_seq = 1 < max surviving seq of W_A (2) => InvalidWriterFence.
    let res_too_low = JournalForkResolution::sign(base_payload.clone(), &[&op], &policy).unwrap();
    assert!(matches!(
        verify_fork_resolution(&genesis, &report_full, anc_acc, &res_too_low, &policy),
        Err(ReconcileError::InvalidWriterFence { .. })
    ));

    // fenced_after_seq = 2 == max surviving seq of W_A (< head_seq = 5) => Ok.
    let mut exact_payload = base_payload;
    exact_payload.writer_fence.fenced_after_seq = 2;
    let res_exact = JournalForkResolution::sign(exact_payload, &[&op], &policy).unwrap();
    assert!(verify_fork_resolution(&genesis, &report_full, anc_acc, &res_exact, &policy).is_ok());
}

#[test]
fn rejects_forged_fork_inspection_report_and_degenerate_resolution_head() {
    // Kills BUG-C2 across all 7 subcases (2A..2G) without BranchSummary masking.
    let fx = build_strict_fork_fixture(1, 2, 2);

    // 2A: common_ancestor_seq >= fork_proof.seq (in-memory, wire decode, and verify_fork_resolution).
    let mut forged_eq = fx.report.clone();
    forged_eq.common_ancestor_seq = fx.proof.seq;
    assert!(matches!(
        forged_eq.validate(),
        Err(ReconcileError::InvalidField {
            field: "report.common_ancestor_seq",
            ..
        })
    ));

    let Value::Map(mut pairs) = decode_canonical(&fx.report.to_canonical_cbor().unwrap()).unwrap()
    else {
        panic!("expected report map");
    };
    for (k, v) in &mut pairs {
        if matches!(k, Value::Text(s) if s == "common_ancestor_seq") {
            *v = Value::UInt(3);
        }
    }
    let forged_cbor = encode_canonical(&Value::Map(pairs)).unwrap();
    assert!(matches!(
        ForkInspectionReport::decode_canonical(&forged_cbor),
        Err(ReconcileError::InvalidField {
            field: "report.common_ancestor_seq",
            ..
        })
    ));

    let valid_res = JournalForkResolution::sign(
        build_resolution_payload(&fx, ForkBranchSelector::BranchA, false),
        &[&fx.op1, &fx.op2],
        &fx.policy,
    )
    .unwrap();
    let mut forged_gt = fx.report.clone();
    forged_gt.common_ancestor_seq = 3;
    assert!(matches!(
        verify_fork_resolution(
            &fx.genesis,
            &forged_gt,
            fx.common_ancestor_acc,
            &valid_res,
            &fx.policy,
        ),
        Err(ReconcileError::InvalidField {
            field: "report.common_ancestor_seq",
            ..
        })
    ));

    // 2A-DAG: CausalDag common_ancestor_seq >= fork_proof.seq with non-genesis common_ancestor_id
    // (kills MC-B3 at records.rs:400 without StrictChain line 409 or genesis line 421 masking).
    let dag_w1 = key_from_seed(151);
    let dag_w2 = key_from_seed(152);
    let dag_gen = make_genesis(JournalMode::CausalDag, &[&dag_w1, &dag_w2], "mcb3-dag");
    let dag_left = sign_inline_entry(&dag_gen, &dag_w1, 1, vec![dag_gen.id], 0, "mcb3-a");
    let dag_right = sign_inline_entry(&dag_gen, &dag_w1, 1, vec![dag_gen.id], 0, "mcb3-b");
    let dag_proof = JournalForkProof::canonical(
        dag_gen.id,
        dag_w1.verifying_key().to_bytes(),
        1,
        dag_left.id,
        dag_right.id,
    );
    let (dag_a, dag_b) = if dag_left.id == dag_proof.entry_a {
        (dag_left, dag_right)
    } else {
        (dag_right, dag_left)
    };
    let non_genesis_anc_id = dag_a.id;
    let dag_report = inspect_fork(&dag_gen, &dag_proof, &[dag_a], &[dag_b]).unwrap();
    let dag_report_cbor = dag_report.to_canonical_cbor().unwrap();
    for bad_seq in [dag_proof.seq, dag_proof.seq + 4] {
        let mut forged_dag = dag_report.clone();
        forged_dag.common_ancestor_seq = bad_seq;
        forged_dag.common_ancestor_id = non_genesis_anc_id;
        assert!(matches!(
            forged_dag.validate(),
            Err(ReconcileError::InvalidField {
                field: "report.common_ancestor_seq",
                ..
            })
        ));

        let Value::Map(mut dag_pairs) = decode_canonical(&dag_report_cbor).unwrap() else {
            panic!("expected dag report map");
        };
        for (k, v) in &mut dag_pairs {
            if matches!(k, Value::Text(s) if s == "common_ancestor_seq") {
                *v = Value::UInt(bad_seq);
            } else if matches!(k, Value::Text(s) if s == "common_ancestor_id") {
                *v = Value::Bytes(non_genesis_anc_id.content_id().digest().to_vec());
            }
        }
        let forged_dag_cbor = encode_canonical(&Value::Map(dag_pairs)).unwrap();
        assert!(matches!(
            ForkInspectionReport::decode_canonical(&forged_dag_cbor),
            Err(ReconcileError::InvalidField {
                field: "report.common_ancestor_seq",
                ..
            })
        ));
    }

    // 2B: StrictChain common_ancestor_seq < fork_proof.seq - 1 (non-zero so 2C does not mask).
    let fx2 = build_strict_fork_fixture(2, 2, 1);
    let mut forged_sc = fx2.report.clone();
    forged_sc.common_ancestor_seq = 1;
    assert!(matches!(
        forged_sc.validate(),
        Err(ReconcileError::InvalidField {
            field: "report.common_ancestor_seq",
            ..
        })
    ));

    // 2C: (common_ancestor_seq == 0) != (common_ancestor_id == journal_id) both directions.
    let fx0 = build_strict_fork_fixture(0, 1, 1);
    let mut forged_zero_non_gen = fx0.report.clone();
    forged_zero_non_gen.common_ancestor_id = fx0.branch_a[0].id;
    assert!(matches!(
        forged_zero_non_gen.validate(),
        Err(ReconcileError::InvalidField {
            field: "report.common_ancestor_id",
            ..
        })
    ));
    let mut forged_nonzero_gen = fx2.report.clone();
    forged_nonzero_gen.common_ancestor_id = fx2.genesis.id;
    assert!(matches!(
        forged_nonzero_gen.validate(),
        Err(ReconcileError::InvalidField {
            field: "report.common_ancestor_id",
            ..
        })
    ));

    // 2D: branch_{a,b}.entries[0].seq != fork_proof.seq (recompute branch_digest to avoid masking).
    for selector in [ForkBranchSelector::BranchA, ForkBranchSelector::BranchB] {
        let mut forged = fx.report.clone();
        let branch = match selector {
            ForkBranchSelector::BranchA => &mut forged.branch_a,
            ForkBranchSelector::BranchB => &mut forged.branch_b,
        };
        branch.entries[0].seq = 999;
        branch.entries[1].seq = 1000;
        branch.head_seq = 1000;
        branch.branch_digest = compute_branch_digest(
            &fx.genesis.id,
            &fx.report.fork_proof_digest,
            selector,
            &branch.entries,
        )
        .unwrap();
        assert!(matches!(
            forged.validate(),
            Err(ReconcileError::BranchMismatch { .. })
        ));
    }

    // 2E: branch_{a,b}.entries[0].signer_key != fork_proof.signer.
    let alt_signer = key_from_seed(77).verifying_key().to_bytes();
    for selector in [ForkBranchSelector::BranchA, ForkBranchSelector::BranchB] {
        let mut forged = fx.report.clone();
        let branch = match selector {
            ForkBranchSelector::BranchA => &mut forged.branch_a,
            ForkBranchSelector::BranchB => &mut forged.branch_b,
        };
        branch.entries[0].signer_key = alt_signer;
        branch.branch_digest = compute_branch_digest(
            &fx.genesis.id,
            &fx.report.fork_proof_digest,
            selector,
            &branch.entries,
        )
        .unwrap();
        assert!(matches!(
            forged.validate(),
            Err(ReconcileError::BranchMismatch { .. })
        ));
    }

    // 2F: StrictChain non-contiguous entries[i].seq != entries[i - 1].seq + 1.
    for selector in [ForkBranchSelector::BranchA, ForkBranchSelector::BranchB] {
        let mut forged = fx.report.clone();
        let branch = match selector {
            ForkBranchSelector::BranchA => &mut forged.branch_a,
            ForkBranchSelector::BranchB => &mut forged.branch_b,
        };
        branch.entries[1].seq = 5;
        branch.head_seq = 5;
        branch.branch_digest = compute_branch_digest(
            &fx.genesis.id,
            &fx.report.fork_proof_digest,
            selector,
            &branch.entries,
        )
        .unwrap();
        let expected_name = selector.as_str();
        assert!(matches!(
            forged.validate(),
            Err(ReconcileError::InvalidBranch { branch: name, .. }) if name == expected_name
        ));
    }

    // 2G: JournalForkResolutionPayload::validate rejects surviving_head_seq == common_ancestor_seq.
    let mut deg = build_resolution_payload(&fx, ForkBranchSelector::BranchA, false);
    deg.surviving_head_seq = deg.common_ancestor_seq;
    deg.writer_fence.fenced_after_seq = deg.common_ancestor_seq;
    assert!(matches!(
        deg.validate(),
        Err(ReconcileError::InvalidField {
            field: "surviving_head_seq",
            ..
        })
    ));
}

#[test]
fn rejects_unauthorized_non_root_branch_signers_in_strict_and_causal_dag() {
    // Kills BUG-C5 Part A (records.rs StrictChain all-entries signer == fork_proof.signer)
    // and Part B (verify.rs prior_writer_set.contains(&entry.signer_key) across both branches)
    // orthogonally with zero mutual masking.
    fn forge_branch_entry_signer_cbor(
        report_cbor: &[u8],
        branch_key: &str,
        entry_idx: usize,
        new_signer: [u8; 32],
        new_digest: [u8; DIGEST_BYTES],
    ) -> Vec<u8> {
        let Value::Map(mut pairs) = decode_canonical(report_cbor).unwrap() else {
            panic!("expected report map");
        };
        for (k, v) in &mut pairs {
            if matches!(k, Value::Text(s) if s == branch_key) {
                let Value::Map(bpairs) = v else {
                    panic!("expected branch map");
                };
                for (bk, bv) in bpairs {
                    if matches!(bk, Value::Text(s) if s == "branch_digest") {
                        *bv = Value::Bytes(new_digest.to_vec());
                    } else if matches!(bk, Value::Text(s) if s == "entries") {
                        let Value::Array(items) = bv else {
                            panic!("expected entries array");
                        };
                        let Value::Map(epairs) = &mut items[entry_idx] else {
                            panic!("expected entry map");
                        };
                        for (ek, ev) in epairs {
                            if matches!(ek, Value::Text(s) if s == "signer_key") {
                                *ev = Value::Bytes(new_signer.to_vec());
                            }
                        }
                    }
                }
            }
        }
        encode_canonical(&Value::Map(pairs)).unwrap()
    }

    // Part A (StrictChain): forge branch_{a,b}.entries[1].signer_key != fork_proof.signer.
    let fx = build_strict_fork_fixture(1, 2, 2);
    let base_cbor = fx.report.to_canonical_cbor().unwrap();
    let strict_intruder = key_from_seed(199).verifying_key().to_bytes();
    for selector in [ForkBranchSelector::BranchA, ForkBranchSelector::BranchB] {
        let mut forged = fx.report.clone();
        let branch = match selector {
            ForkBranchSelector::BranchA => &mut forged.branch_a,
            ForkBranchSelector::BranchB => &mut forged.branch_b,
        };
        branch.entries[1].signer_key = strict_intruder;
        let new_digest = compute_branch_digest(
            &fx.genesis.id,
            &fx.report.fork_proof_digest,
            selector,
            &branch.entries,
        )
        .unwrap();
        branch.branch_digest = new_digest;
        let expected_name = selector.as_str();

        assert!(matches!(
            forged.validate(),
            Err(ReconcileError::InvalidBranch { branch: name, .. }) if name == expected_name
        ));
        assert!(matches!(
            forged.to_canonical_cbor(),
            Err(ReconcileError::InvalidBranch { branch: name, .. }) if name == expected_name
        ));
        let forged_cbor = forge_branch_entry_signer_cbor(
            &base_cbor,
            expected_name,
            1,
            strict_intruder,
            new_digest,
        );
        assert!(matches!(
            ForkInspectionReport::decode_canonical(&forged_cbor),
            Err(ReconcileError::InvalidBranch { branch: name, .. }) if name == expected_name
        ));

        let mut payload = build_resolution_payload(&fx, ForkBranchSelector::BranchA, false);
        payload.surviving_branch_digest = forged.branch_a.branch_digest;
        payload.archived_branch_receipt.archived_branch_digest = forged.branch_b.branch_digest;
        if selector == ForkBranchSelector::BranchA {
            // Retroactive fence (2 < 3) targeting rev2 BLOCKER-5A bypass (probe_r9).
            payload.writer_fence.fenced_after_seq = 2;
        }
        let res = JournalForkResolution::sign(payload, &[&fx.op1, &fx.op2], &fx.policy).unwrap();
        assert!(matches!(
            verify_fork_resolution(
                &fx.genesis,
                &forged,
                fx.common_ancestor_acc,
                &res,
                &fx.policy,
            ),
            Err(ReconcileError::InvalidBranch { branch: name, .. }) if name == expected_name
        ));
    }

    // Part B (CausalDag): forge branch_{a,b}.entries[1].signer_key to an intruder NOT in
    // prior_writer_set. validate() & decode_canonical() succeed (proving Part A does not mask
    // Part B), while verify_fork_resolution() fails closed with InvalidBranch.
    let w_a = key_from_seed(201);
    let w_b = key_from_seed(202);
    let op = key_from_seed(203);
    let dag_intruder = key_from_seed(204).verifying_key().to_bytes();
    let dag_gen = make_genesis(JournalMode::CausalDag, &[&w_a, &w_b], "bug-c5-dag");
    let raw_1 = sign_inline_entry(&dag_gen, &w_a, 1, vec![dag_gen.id], 0, "c5-a1");
    let raw_2 = sign_inline_entry(&dag_gen, &w_a, 1, vec![dag_gen.id], 0, "c5-b1");
    let dag_proof = JournalForkProof::canonical(
        dag_gen.id,
        w_a.verifying_key().to_bytes(),
        1,
        raw_1.id,
        raw_2.id,
    );
    let (ra, rb) = if raw_1.id == dag_proof.entry_a {
        (raw_1, raw_2)
    } else {
        (raw_2, raw_1)
    };
    let a2 = sign_inline_entry(&dag_gen, &w_a, 2, vec![ra.id], 0, "c5-a2");
    let b2 = sign_inline_entry(&dag_gen, &w_a, 2, vec![rb.id], 0, "c5-b2");
    let dag_report = inspect_fork(&dag_gen, &dag_proof, &[ra, a2], &[rb, b2]).unwrap();
    let mut ops = BTreeSet::new();
    ops.insert(op.verifying_key().to_bytes());
    let dag_policy = ForkResolutionPolicy::operator_quorum(1, ops).unwrap();
    let dag_anc_acc = genesis_chain_acc(&dag_gen.id);
    let dag_surv_acc = dag_report
        .branch_a
        .entries
        .iter()
        .fold(dag_anc_acc, |acc, e| advance_chain_acc(&acc, &e.entry_id));

    for selector in [ForkBranchSelector::BranchA, ForkBranchSelector::BranchB] {
        let mut forged = dag_report.clone();
        let branch = match selector {
            ForkBranchSelector::BranchA => &mut forged.branch_a,
            ForkBranchSelector::BranchB => &mut forged.branch_b,
        };
        branch.entries[1].signer_key = dag_intruder;
        branch.branch_digest = compute_branch_digest(
            &dag_gen.id,
            &dag_report.fork_proof_digest,
            selector,
            &branch.entries,
        )
        .unwrap();
        let expected_name = selector.as_str();

        assert!(forged.validate().is_ok());
        let decoded_forged =
            ForkInspectionReport::decode_canonical(&forged.to_canonical_cbor().unwrap()).unwrap();
        assert_eq!(decoded_forged, forged);

        let receipt =
            build_archived_branch_receipt(&decoded_forged, ForkBranchSelector::BranchA, None)
                .unwrap();
        let payload = JournalForkResolutionPayload {
            v: JOURNAL_RECONCILE_WIRE_VERSION,
            resolution_nonce: [0xC5; 16],
            journal_id: dag_gen.id,
            fork_proof_digest: decoded_forged.fork_proof_digest,
            common_ancestor_seq: decoded_forged.common_ancestor_seq,
            common_ancestor_id: decoded_forged.common_ancestor_id,
            surviving_branch: ForkBranchSelector::BranchA,
            surviving_head_seq: decoded_forged.branch_a.head_seq,
            surviving_head_id: decoded_forged.branch_a.head_entry_id,
            surviving_head_chain_acc_hash: dag_surv_acc,
            surviving_branch_digest: decoded_forged.branch_a.branch_digest,
            archived_branch_receipt: receipt,
            writer_fence: WriterKeyFence {
                journal_id: dag_gen.id,
                scope_digest: journal_scope_digest(&dag_gen.genesis.scope).unwrap(),
                fenced_writer_key: dag_proof.signer,
                fenced_after_seq: if selector == ForkBranchSelector::BranchA {
                    1
                } else {
                    2
                },
            },
            replacement_writer_set: None,
            reintegration_plan: None,
            reason: "bug-c5 causal dag unauthorized signer".to_owned(),
        };
        let res = JournalForkResolution::sign(payload, &[&op], &dag_policy).unwrap();
        assert!(matches!(
            verify_fork_resolution(&dag_gen, &decoded_forged, dag_anc_acc, &res, &dag_policy),
            Err(ReconcileError::InvalidBranch { branch: name, .. }) if name == expected_name
        ));
    }
}

#[test]
fn rejects_reintegration_plan_replay_seq_u64_overflow() {
    // Kills BUG-C3 (surviving_head_seq.checked_add(plan.replay_count() as u64)).
    let fx = build_strict_fork_fixture(1, 2, 2);
    let mut payload = build_resolution_payload(&fx, ForkBranchSelector::BranchA, true);
    assert_eq!(
        payload.reintegration_plan.as_ref().unwrap().replay_count(),
        2
    );

    payload.surviving_head_seq = u64::MAX;
    payload.writer_fence.fenced_after_seq = u64::MAX;
    assert!(matches!(
        payload.validate(),
        Err(ReconcileError::ReintegrationMismatch { .. })
    ));

    payload.surviving_head_seq = u64::MAX - 1;
    payload.writer_fence.fenced_after_seq = u64::MAX - 1;
    assert!(matches!(
        payload.validate(),
        Err(ReconcileError::ReintegrationMismatch { .. })
    ));

    // Exact u64::MAX boundary is valid.
    payload.surviving_head_seq = u64::MAX - 2;
    payload.writer_fence.fenced_after_seq = u64::MAX - 2;
    assert!(payload.validate().is_ok());

    // ArchiveOnly (replay_count == 0) at u64::MAX is valid.
    let plan = payload.reintegration_plan.as_mut().unwrap();
    for step in &mut plan.steps {
        let eid = step.source_entry_id();
        *step = ReintegrationAction::ArchiveOnly {
            source_entry_id: eid,
            rationale: "archive only".to_owned(),
        };
    }
    payload.surviving_head_seq = u64::MAX;
    payload.writer_fence.fenced_after_seq = u64::MAX;
    assert!(payload.validate().is_ok());
}

#[test]
fn evaluate_fenced_entry_rejects_inverted_common_ancestor_and_fence_bounds() {
    // Kills BUG-C4 (verify.rs:839 common_ancestor_seq > fence.fenced_after_seq).
    let fx = build_strict_fork_fixture(2, 2, 2);
    let mut fence = build_resolution_payload(&fx, ForkBranchSelector::BranchA, false).writer_fence;
    fence.fenced_after_seq = 1;
    let committed = vec![fx.branch_a[0].id, fx.branch_a[1].id];
    let repl_entry = sign_inline_entry(
        &fx.genesis,
        &fx.replacement,
        5,
        vec![fx.branch_a[1].id],
        1,
        "repl-write",
    );

    for entry in [&fx.branch_b[0], &fx.prefix[0], &fx.branch_a[1], &repl_entry] {
        assert!(matches!(
            evaluate_fenced_entry(&fence, &committed, 3, entry),
            Err(ReconcileError::InvalidWriterFence { .. })
        ));
    }
}

#[test]
fn rejects_non_contiguous_reintegration_target_seq_offsets() {
    // Kills MR-17 (records.rs:959, L772, L950).
    let fx = build_strict_fork_fixture(1, 2, 2);
    let base_plan = build_resolution_payload(&fx, ForkBranchSelector::BranchA, true)
        .reintegration_plan
        .unwrap();
    let expected_ids: Vec<EnvelopeId> = fx
        .report
        .branch_b
        .entries
        .iter()
        .map(|e| e.entry_id)
        .collect();

    for bad_pair in [(1u64, 3u64), (0u64, 1u64), (2u64, 3u64), (1u64, 1u64)] {
        let mut plan = base_plan.clone();
        if let ReintegrationAction::ReplayAsSuccessor {
            target_seq_offset, ..
        } = &mut plan.steps[0]
        {
            *target_seq_offset = bad_pair.0;
        }
        if let ReintegrationAction::ReplayAsSuccessor {
            target_seq_offset, ..
        } = &mut plan.steps[1]
        {
            *target_seq_offset = bad_pair.1;
        }
        assert!(
            matches!(
                plan.validate_bijection(&expected_ids),
                Err(ReconcileError::ReintegrationMismatch { .. })
            ),
            "expected ReintegrationMismatch for offsets {bad_pair:?}"
        );
    }
}

#[test]
fn rejects_unsorted_resolution_approvals_on_wire() {
    // Kills MR-19 (codec.rs:530 strict ascending approval key order).
    let fx = build_strict_fork_fixture(1, 1, 1);
    let payload = build_resolution_payload(&fx, ForkBranchSelector::BranchA, false);
    let res = JournalForkResolution::sign(payload, &[&fx.op1, &fx.op2], &fx.policy).unwrap();
    let Value::Map(mut pairs) = decode_canonical(&res.to_canonical_cbor().unwrap()).unwrap() else {
        panic!("expected resolution map");
    };
    for (k, v) in &mut pairs {
        if matches!(k, Value::Text(s) if s == "approvals") {
            let Value::Array(items) = v else {
                panic!("expected approvals array");
            };
            assert_eq!(items.len(), 2);
            items.reverse();
        }
    }
    let unsorted_cbor = encode_canonical(&Value::Map(pairs)).unwrap();
    assert!(matches!(
        JournalForkResolution::decode_canonical(&unsorted_cbor),
        Err(ReconcileError::InvalidField {
            field: "approvals",
            ..
        })
    ));
}

#[test]
fn rejects_cross_journal_report_or_resolution_with_valid_counterpart() {
    // Kills BOTH MR-05b (verify.rs:669) AND MR-05a (verify.rs:651).
    let fx = build_strict_fork_fixture(1, 1, 1);
    let payload = build_resolution_payload(&fx, ForkBranchSelector::BranchA, false);
    let res = JournalForkResolution::sign(payload, &[&fx.op1, &fx.op2], &fx.policy).unwrap();

    let other_genesis = make_genesis(JournalMode::StrictChain, &[&fx.writer], "other-journal");
    let other_p1 = sign_inline_entry(
        &other_genesis,
        &fx.writer,
        1,
        vec![other_genesis.id],
        0,
        "other-p1",
    );
    let other_acc = advance_chain_acc(&genesis_chain_acc(&other_genesis.id), &other_p1.id);
    let raw_l = sign_inline_entry(
        &other_genesis,
        &fx.writer,
        2,
        vec![other_p1.id],
        0,
        "other-left",
    );
    let raw_r = sign_inline_entry(
        &other_genesis,
        &fx.writer,
        2,
        vec![other_p1.id],
        0,
        "other-right",
    );
    let other_proof = JournalForkProof::canonical(
        other_genesis.id,
        fx.writer.verifying_key().to_bytes(),
        2,
        raw_l.id,
        raw_r.id,
    );
    let (other_a, other_b) = if raw_l.id == other_proof.entry_a {
        (raw_l, raw_r)
    } else {
        (raw_r, raw_l)
    };
    let other_report = inspect_fork(&other_genesis, &other_proof, &[other_a], &[other_b]).unwrap();

    // MR-05b: report matches other_genesis, resolution belongs to fx.genesis.
    assert!(matches!(
        verify_fork_resolution(&other_genesis, &other_report, other_acc, &res, &fx.policy),
        Err(ReconcileError::JournalMismatch { expected, found })
            if expected == other_genesis.id && found == fx.genesis.id
    ));

    // MR-05a: resolution matches fx.genesis, report belongs to other_genesis.
    assert!(matches!(
        verify_fork_resolution(
            &fx.genesis,
            &other_report,
            fx.common_ancestor_acc,
            &res,
            &fx.policy,
        ),
        Err(ReconcileError::JournalMismatch { expected, found })
            if expected == fx.genesis.id && found == other_genesis.id
    ));
}

proptest! {
    #![proptest_config(env_proptest_config(32))]

    // Property 6: fork_proof_digest canonical order invariance + reversed/equal rejection.
    #[test]
    fn prop_fork_proof_digest_canonical_and_order_sensitive(
        a_seed in any::<[u8; 32]>(),
        b_seed in any::<[u8; 32]>(),
        seq in 1u64..1000u64,
    ) {
        prop_assume!(a_seed != b_seed);
        let writer = key_from_seed(5);
        let jid = EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [1u8; 32]));
        let id_a = EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, a_seed));
        let id_b = EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, b_seed));
        let p_ab = JournalForkProof::canonical(jid, writer.verifying_key().to_bytes(), seq, id_a, id_b);
        let p_ba = JournalForkProof::canonical(jid, writer.verifying_key().to_bytes(), seq, id_b, id_a);
        prop_assert_eq!(fork_proof_digest(&p_ab).unwrap(), fork_proof_digest(&p_ba).unwrap());

        let reversed = JournalForkProof {
            entry_a: p_ab.entry_b,
            entry_b: p_ab.entry_a,
            ..p_ab
        };
        prop_assert!(fork_proof_digest(&reversed).is_err());

        let equal = JournalForkProof {
            entry_b: p_ab.entry_a,
            ..p_ab
        };
        prop_assert!(fork_proof_digest(&equal).is_err());
    }

    // Property 7: CBOR roundtrip and bitflip/trailing rejection.
    #[test]
    fn prop_reconcile_cbor_roundtrip_and_tamper_rejection(
        flip_idx in 0usize..128usize,
    ) {
        let fx = build_strict_fork_fixture(1, 2, 2);
        let payload = build_resolution_payload(&fx, ForkBranchSelector::BranchB, true);
        let res = JournalForkResolution::sign(payload, &[&fx.op1, &fx.op2], &fx.policy).unwrap();

        let bytes = res.to_canonical_cbor().unwrap();
        let dec = JournalForkResolution::decode_canonical(&bytes).unwrap();
        prop_assert_eq!(&dec, &res);

        let mut trailing = bytes.clone();
        trailing.push(0x01);
        prop_assert!(JournalForkResolution::decode_canonical(&trailing).is_err());

        let mut flipped = bytes;
        let pos = flip_idx % flipped.len();
        flipped[pos] ^= 0x01;
        let ok = JournalForkResolution::decode_canonical(&flipped)
            .and_then(|r| verify_fork_resolution(&fx.genesis, &fx.report, fx.common_ancestor_acc, &r, &fx.policy));
        prop_assert!(ok.is_err());
    }

    // Property 8: inspect_fork summary invariants across random prefix/branch lengths.
    #[test]
    fn prop_inspect_fork_summary_invariants(
        prefix_len in 0usize..=4usize,
        len_a in 1usize..=6usize,
        len_b in 1usize..=6usize,
    ) {
        let fx = build_strict_fork_fixture(prefix_len, len_a, len_b);
        prop_assert_eq!(fx.report.diverging_diffs.len(), len_a.max(len_b));
        prop_assert_eq!(fx.report.affected_summary.total_diverging_entries, (len_a + len_b) as u64);
        prop_assert_eq!(fx.report.common_ancestor_seq, fx.proof.seq - 1);
        let d1 = fx.report.report_digest().unwrap();
        let rep2 = inspect_fork(&fx.genesis, &fx.proof, &fx.branch_a, &fx.branch_b).unwrap();
        prop_assert_eq!(d1, rep2.report_digest().unwrap());
    }

    // Property 9: unfrozen_high_water matches full chain fold for either BranchA or BranchB.
    #[test]
    fn prop_fork_resolution_unfrozen_high_water_matches_surviving_branch(
        choose_b in any::<bool>(),
        len_a in 1usize..=4usize,
        len_b in 1usize..=4usize,
    ) {
        let fx = build_strict_fork_fixture(2, len_a, len_b);
        let selector = if choose_b {
            ForkBranchSelector::BranchB
        } else {
            ForkBranchSelector::BranchA
        };
        let payload = build_resolution_payload(&fx, selector, true);
        let res = JournalForkResolution::sign(payload, &[&fx.op1, &fx.op2], &fx.policy).unwrap();
        let verified = verify_fork_resolution(
            &fx.genesis, &fx.report, fx.common_ancestor_acc, &res, &fx.policy
        ).unwrap();

        let (surviving_entries, losing_entries) = if choose_b {
            (&fx.branch_b, &fx.branch_a)
        } else {
            (&fx.branch_a, &fx.branch_b)
        };
        let mut expected_acc = genesis_chain_acc(&fx.genesis.id);
        for e in fx.prefix.iter().chain(surviving_entries.iter()) {
            expected_acc = advance_chain_acc(&expected_acc, &e.id);
        }
        prop_assert_eq!(verified.unfrozen_high_water.chain_acc_hash, expected_acc);
        prop_assert_eq!(verified.unfrozen_high_water.entry_id, surviving_entries.last().unwrap().id);

        let committed_ids: Vec<EnvelopeId> = surviving_entries.iter().map(|e| e.id).collect();
        for lost in losing_entries {
            let dec = evaluate_fenced_entry(
                &verified.writer_fence,
                &committed_ids,
                fx.report.common_ancestor_seq,
                lost,
            ).unwrap();
            prop_assert_ne!(dec, FencedEntryDecision::Allowed);
        }
    }

    // Property 10: reintegration plan bijection catches any omission, duplicate, or extraneous ID.
    #[test]
    fn prop_reintegration_plan_bijection_no_silent_drop(
        len_b in 1usize..=5usize,
        omit_idx in 0usize..5usize,
    ) {
        let fx = build_strict_fork_fixture(1, 2, len_b);
        let payload = build_resolution_payload(&fx, ForkBranchSelector::BranchA, true);
        let plan = payload.reintegration_plan.as_ref().unwrap();
        let archived_ids = &payload.archived_branch_receipt.archived_entry_ids;
        prop_assert!(plan.validate_bijection(archived_ids).is_ok());

        let mut omitted = plan.clone();
        omitted.steps.remove(omit_idx % omitted.steps.len());
        prop_assert!(omitted.validate_bijection(archived_ids).is_err());

        let mut extra = plan.clone();
        extra.steps.push(ReintegrationAction::ArchiveOnly {
            source_entry_id: EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [0xFE; 32])),
            rationale: "extraneous".to_owned(),
        });
        prop_assert!(extra.validate_bijection(archived_ids).is_err());
    }
}
