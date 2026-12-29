//! Offline-replay verification tests for `id_core::graph::journal`.
//!
//! Covers strict-chain deterministic replay, unauthorized writer filtering,
//! equivocation freeze with canonical `JournalForkProof`, local high-water
//! rollback rejection, and canonical CBOR round-trip of `JournalHighWater`.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::graph::journal::{
    CheckpointTrustPolicy, JournalCheckpointPolicy, JournalEntry, JournalError, JournalGenesis,
    JournalHighWater, JournalMode, JournalPayload, JournalScope, JournalStatus, OpenedJournalEntry,
    OpenedJournalGenesis, VerificationMode, WriterSetSpec, advance_chain_acc, fold_strict_chain,
    genesis_chain_acc,
};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

fn key_from_seed(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes[0] = seed.wrapping_mul(29).wrapping_add(7);
    bytes[1] = seed;
    bytes[31] = seed ^ 0xA5;
    SigningKey::from_bytes(&bytes)
}

fn make_genesis(
    writers_list: &[&SigningKey],
) -> Result<OpenedJournalGenesis, Box<dyn std::error::Error>> {
    let writers: BTreeSet<[u8; 32]> = writers_list
        .iter()
        .map(|k| k.verifying_key().to_bytes())
        .collect();
    let genesis = JournalGenesis {
        scope: JournalScope::User {
            account_id: "acct-offline".to_owned(),
            app_id: "replay-check".to_owned(),
        },
        mode: JournalMode::StrictChain,
        app_module_hash: ContentId::new(HashProfile::RawBlake3_256, [0x24; 32]),
        initial_writer_set: WriterSetSpec { epoch: 0, writers },
        checkpoint_policy: JournalCheckpointPolicy {
            max_entries: 10,
            quorum_m: 0,
            witness_keys: BTreeSet::new(),
        },
    };
    Ok(genesis.sign(
        LogicalGraphId::new([0x01; 32]),
        "test/genesis",
        "owner",
        writers_list[0],
    )?)
}

fn sign_entry(
    genesis: &OpenedJournalGenesis,
    writer: &SigningKey,
    seq: u64,
    prev: EnvelopeId,
    tag: &str,
) -> Result<OpenedJournalEntry, Box<dyn std::error::Error>> {
    let payload_bytes = encode_canonical(&Value::Text(tag.to_owned()))?;
    let entry = JournalEntry {
        journal_id: genesis.id,
        seq,
        prev: vec![prev],
        skip_prev: None,
        writer_set_epoch: 0,
        payload: JournalPayload::InlineCbor(payload_bytes),
    };
    Ok(entry.sign(
        LogicalGraphId::new([0x02; 32]),
        "test/entry",
        "writer",
        writer,
    )?)
}

#[test]
fn strict_chain_fold_is_order_invariant_and_ignores_unauthorized_writers()
-> Result<(), Box<dyn std::error::Error>> {
    let writer = key_from_seed(1);
    let rogue = key_from_seed(2);
    let genesis = make_genesis(&[&writer])?;

    let e1 = sign_entry(&genesis, &writer, 1, genesis.id, "step-1")?;
    let e2 = sign_entry(&genesis, &writer, 2, e1.id, "step-2")?;
    let rogue_e1 = sign_entry(&genesis, &rogue, 1, genesis.id, "rogue-1")?;

    let forward = fold_strict_chain(
        &genesis,
        &[e1.clone(), rogue_e1.clone(), e2.clone()],
        None,
        None,
        None,
        CheckpointTrustPolicy::FullChainOnly,
    )?;
    let reversed = fold_strict_chain(
        &genesis,
        &[e2.clone(), e1.clone(), rogue_e1],
        None,
        None,
        None,
        CheckpointTrustPolicy::FullChainOnly,
    )?;

    assert_eq!(forward.ignored_unauthorized, 1);
    assert_eq!(reversed.ignored_unauthorized, 1);
    assert_eq!(forward.applied_entries.len(), 2);
    assert_eq!(forward.status, reversed.status);

    let acc1 = advance_chain_acc(&genesis_chain_acc(&genesis.id), &e1.id);
    let acc2 = advance_chain_acc(&acc1, &e2.id);
    assert_eq!(
        forward.status,
        JournalStatus::Clean {
            head_seq: 2,
            heads: vec![e2.id],
            chain_acc_hash: acc2,
            verified_mode: VerificationMode::FullChainVerified,
        }
    );
    Ok(())
}

#[test]
fn strict_chain_equivocation_freezes_cleanly_with_canonical_fork_proof()
-> Result<(), Box<dyn std::error::Error>> {
    let writer = key_from_seed(3);
    let genesis = make_genesis(&[&writer])?;

    let e1 = sign_entry(&genesis, &writer, 1, genesis.id, "clean-1")?;
    let e2_left = sign_entry(&genesis, &writer, 2, e1.id, "fork-left")?;
    let e2_right = sign_entry(&genesis, &writer, 2, e1.id, "fork-right")?;

    let res_lr = fold_strict_chain(
        &genesis,
        &[e1.clone(), e2_left.clone(), e2_right.clone()],
        None,
        None,
        None,
        CheckpointTrustPolicy::FullChainOnly,
    )?;
    let res_rl = fold_strict_chain(
        &genesis,
        &[e2_right, e1.clone(), e2_left],
        None,
        None,
        None,
        CheckpointTrustPolicy::FullChainOnly,
    )?;

    assert_eq!(res_lr.status, res_rl.status);
    assert_eq!(res_lr.applied_entries.len(), 1);
    match res_lr.status {
        JournalStatus::Forked {
            fork_seq,
            fork_point,
            proof,
        } => {
            assert_eq!(fork_seq, 2);
            assert_eq!(fork_point, e1.id);
            assert!(proof.entry_a.content_id().digest() < proof.entry_b.content_id().digest());
        }
        other => {
            return Err(format!("expected Forked status, got {other:?}").into());
        }
    }
    Ok(())
}

#[test]
fn strict_chain_rejects_rollback_below_local_high_water_and_round_trips_cbor()
-> Result<(), Box<dyn std::error::Error>> {
    let writer = key_from_seed(4);
    let genesis = make_genesis(&[&writer])?;

    let e1 = sign_entry(&genesis, &writer, 1, genesis.id, "one")?;
    let e2 = sign_entry(&genesis, &writer, 2, e1.id, "two")?;
    let acc1 = advance_chain_acc(&genesis_chain_acc(&genesis.id), &e1.id);
    let acc2 = advance_chain_acc(&acc1, &e2.id);

    let hw = JournalHighWater {
        seq: 2,
        entry_id: e2.id,
        chain_acc_hash: acc2,
    };
    let hw_bytes = hw.to_cbor_bytes()?;
    let decoded_hw = JournalHighWater::from_cbor_bytes(&hw_bytes)?;
    assert_eq!(decoded_hw, hw);

    // Truncated replay (only e1) must fail rollback monotonicity against hw at seq 2.
    let rollback = fold_strict_chain(
        &genesis,
        &[e1],
        None,
        None,
        Some(&decoded_hw),
        CheckpointTrustPolicy::FullChainOnly,
    );
    assert!(matches!(
        rollback,
        Err(JournalError::RollbackDetected { .. })
    ));
    Ok(())
}
