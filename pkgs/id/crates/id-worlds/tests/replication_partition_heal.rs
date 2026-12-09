//! Scenario A: terminal visibility under deterministic partition/heal cuts.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "common/replication_chaos.rs"]
#[allow(dead_code)]
mod common;

use common::ChaosHarness;
use proptest::prelude::*;

/// Oracle: every terminal-complete replica equals the source's exact durable
/// bytes, chain cursor, and independently restored canonical state, not merely
/// another replica. Byte equality also forbids duplicate journal entries.
async fn assert_source(harness: &ChaosHarness, index: usize) {
    let observation = harness.observations().last().unwrap();
    assert_eq!(
        observation.replicas[index].committed_journal,
        observation.source_journal
    );
    assert_eq!(
        observation.replicas[index].committed_cursor,
        Some(observation.source_cursor)
    );
    assert_eq!(
        harness.restored_state_hash(index).await.unwrap(),
        harness.source_restored_state_hash().await.unwrap()
    );
}

/// Oracle: disconnect after each possible snapshot chunk (one complete JSONL
/// entry per frame), including before the first frame and after Terminal.
/// All pre-terminal cuts preserve the previous visible image across restart;
/// a post-terminal cut preserves the new image. Healing then accepts new tails.
#[tokio::test]
async fn snapshot_chunk_cut_matrix() {
    for replica in 0..2 {
        let probe = ChaosHarness::new("snapshot-cut-matrix").await.unwrap();
        let baseline_lines = probe
            .observations()
            .last()
            .unwrap()
            .source_journal
            .iter()
            .filter(|byte| **byte == b'\n')
            .count();
        // Two chats each produce a chat and an append stamp, but derive the
        // actual transfer size from a real source instead of hardcoding it.
        let mut probe = probe;
        probe.append_chat("one").await.unwrap();
        probe.append_chat("two").await.unwrap();
        let frames = probe
            .observations()
            .last()
            .unwrap()
            .source_journal
            .iter()
            .filter(|byte| **byte == b'\n')
            .count()
            + 1;
        assert!(frames > baseline_lines + 1);
        for cut in 0..=frames {
            let mut harness = ChaosHarness::new("snapshot-cut-matrix").await.unwrap();
            let old = harness.observations().last().unwrap().replicas[replica].clone();
            let old_hash = harness.restored_state_hash(replica).await.unwrap();
            harness.partition(replica).unwrap();
            harness.append_chat("one").await.unwrap();
            harness.append_chat("two").await.unwrap();
            assert_source(&harness, 1 - replica).await;
            harness.unpartition(replica).unwrap();
            harness.cut_after_frames(replica, cut).unwrap();
            harness.resync_snapshot_chunked(replica).await.unwrap();
            if cut < frames {
                let current = &harness.observations().last().unwrap().replicas[replica];
                assert_eq!(current.committed_cursor, old.committed_cursor, "cut {cut}");
                assert_eq!(
                    current.committed_journal, old.committed_journal,
                    "cut {cut}"
                );
                assert_eq!(
                    harness.restored_state_hash(replica).await.unwrap(),
                    old_hash
                );
            } else {
                assert_source(&harness, replica).await;
            }
            harness.restart_receiver(replica).unwrap();
            if cut < frames {
                assert_eq!(
                    harness.restored_state_hash(replica).await.unwrap(),
                    old_hash
                );
            } else {
                assert_source(&harness, replica).await;
            }
            harness.unpartition(replica).unwrap();
            harness.resync_snapshot(replica).await.unwrap();
            assert_source(&harness, replica).await;
            let healed = harness.observations().last().unwrap().replicas[replica].clone();
            let healed_hash = harness.restored_state_hash(replica).await.unwrap();
            harness.resync_snapshot_chunked(replica).await.unwrap();
            let repeated = &harness.observations().last().unwrap().replicas[replica];
            assert_ne!(
                healed.session_nonce, repeated.session_nonce,
                "reconnect uses a fresh nonce"
            );
            assert_eq!(healed.committed_cursor, repeated.committed_cursor);
            assert_eq!(healed.committed_journal, repeated.committed_journal);
            assert_eq!(
                harness.restored_state_hash(replica).await.unwrap(),
                healed_hash,
                "repeated snapshot is state-idempotent"
            );
            assert_source(&harness, replica).await;
            harness.append_chat("tail-after-heal").await.unwrap();
            assert_source(&harness, 0).await;
            assert_source(&harness, 1).await;
        }
    }
}

/// Oracle: exhaust all tail batch boundaries, independently of generated
/// schedules. A frame cut after Terminal is durable even across restart.
#[tokio::test]
async fn tail_terminal_cut_matrix() {
    for replica in 0..2 {
        for cut in 0..=2 {
            let mut harness = ChaosHarness::new("tail-boundaries").await.unwrap();
            let old = harness.observations().last().unwrap().replicas[replica].clone();
            let old_hash = harness.restored_state_hash(replica).await.unwrap();
            harness.cut_after_frames(replica, cut).unwrap();
            harness.append_chat("tail-boundary").await.unwrap();
            assert_source(&harness, 1 - replica).await;
            if cut < 2 {
                let current = &harness.observations().last().unwrap().replicas[replica];
                assert_eq!(current.committed_cursor, old.committed_cursor);
                assert_eq!(current.committed_journal, old.committed_journal);
                assert_eq!(
                    harness.restored_state_hash(replica).await.unwrap(),
                    old_hash
                );
            } else {
                assert_source(&harness, replica).await;
            }
            harness.restart_receiver(replica).unwrap();
            if cut < 2 {
                assert_eq!(
                    harness.restored_state_hash(replica).await.unwrap(),
                    old_hash
                );
            } else {
                assert_source(&harness, replica).await;
            }
            harness.unpartition(replica).unwrap();
            harness.resync_snapshot(replica).await.unwrap();
            assert_source(&harness, replica).await;
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]
    /// Model oracle: a tail batch has two frames. Zero/one accepted frames
    /// preserve commitment; two commit exactly the source cut. Writer Sync
    /// acknowledgement progresses independently. Fresh snapshot heals every cut.
    #[test]
    fn generated_tail_partition_model(replica in 0usize..2, cut in 0usize..3,
                                      partitioned_appends in 1usize..5) {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
            let mut harness = ChaosHarness::new("tail-cut-model").await.unwrap();
            let old = harness.observations().last().unwrap().replicas[replica].clone();
            let old_hash = harness.restored_state_hash(replica).await.unwrap();
            harness.cut_after_frames(replica, cut).unwrap();
            let ack = harness.append_chat("tail-cut").await.unwrap();
            assert_eq!(harness.observations().last().unwrap().source_ack_sequence, ack);
            if cut < 2 {
                let current = &harness.observations().last().unwrap().replicas[replica];
                assert_eq!(current.committed_cursor, old.committed_cursor);
                assert_eq!(current.committed_journal, old.committed_journal);
                assert_eq!(harness.restored_state_hash(replica).await.unwrap(), old_hash);
            } else {
                assert_source(&harness, replica).await;
            }
            let committed = harness.observations().last().unwrap().replicas[replica].clone();
            for step in 0..partitioned_appends {
                harness.append_chat(&format!("partitioned-{step}")).await.unwrap();
                assert_source(&harness, 1 - replica).await;
                let current = &harness.observations().last().unwrap().replicas[replica];
                assert_eq!(current.committed_cursor, committed.committed_cursor);
                assert_eq!(current.committed_journal, committed.committed_journal);
            }
            harness.restart_receiver(replica).unwrap();
            assert_eq!(harness.observations().last().unwrap().replicas[replica].committed_journal,
                       committed.committed_journal);
            harness.unpartition(replica).unwrap();
            harness.resync_snapshot(replica).await.unwrap();
            harness.append_chat("post-heal-tail").await.unwrap();
            assert_source(&harness, 0).await;
            assert_source(&harness, 1).await;
        });
    }
}

/// Oracle: actual actor compaction emits Reset and rebases the source chain.
/// A healthy same-session receiver replaces (never merges) its old image;
/// the disconnected peer converges by snapshot, then both accept further tails.
/// A retained empty fetch declaration keeps the header stable: header downgrade
/// rejection is tested separately, not relaxed to accommodate compaction.
/// The native stateless fixture has no Wasm module artifact: the canonical hash
/// includes the same explicit loader result/error on source and replicas; this
/// test does not claim successful Wasm execution or module-sidecar coverage.
#[tokio::test]
async fn partition_heal_then_live_compaction_reset() {
    let mut harness = ChaosHarness::with_checkpoint_every("compaction-heal", 4)
        .await
        .unwrap();
    harness.partition(1).unwrap();
    let old = harness.observations().last().unwrap().replicas[1].clone();
    for step in 0..12 {
        harness
            .append_chat(&format!("before-heal-{step}"))
            .await
            .unwrap();
        assert_source(&harness, 0).await;
        assert_eq!(
            harness.observations().last().unwrap().replicas[1].committed_journal,
            old.committed_journal
        );
    }
    harness.unpartition(1).unwrap();
    harness.resync_snapshot(1).await.unwrap();
    let resets_before = harness
        .observations()
        .iter()
        .filter(|o| o.action == "same-session-reset")
        .count();
    for step in 0..12 {
        harness
            .append_chat(&format!("after-heal-{step}"))
            .await
            .unwrap();
        assert_source(&harness, 0).await;
        assert_source(&harness, 1).await;
    }
    let resets_after = harness
        .observations()
        .iter()
        .filter(|o| o.action == "same-session-reset")
        .count();
    assert!(
        resets_before > 0,
        "real compaction must run during partition"
    );
    assert!(
        resets_after > resets_before,
        "reset must also follow healing in the same session"
    );
    harness.restart_receiver(0).unwrap();
    harness.restart_receiver(1).unwrap();
    assert_source(&harness, 0).await;
    assert_source(&harness, 1).await;
    for observation in harness.observations() {
        let header = observation
            .source_journal
            .split(|byte| *byte == b'\n')
            .next()
            .unwrap();
        let created: serde_json::Value = serde_json::from_slice(header).unwrap();
        assert_eq!(created["entry"], "created");
        assert_eq!(
            created["version"],
            id_worlds::world::JOURNAL_VERSION_HTTP_FETCH_SOURCES,
            "compaction must retain the fixture's header requirement"
        );
    }
}

/// Oracle: a supported header bump is a same-session signed snapshot reset,
/// chained to the previous frame digest. Header and bytes change only at its
/// Terminal. Downgrade is refused without changing the committed source image.
/// This is a protocol fixture, not a claim that the actor upgrades to version 2
/// (ordinary current writers already use a newer append-stamp header).
#[test]
fn same_session_header_reset_is_terminal_atomic() {
    use ed25519_dalek::SigningKey;
    use id_worlds::world::{
        DurableReceiver, ReceiverProgress, ReplicationEnvelope, SignedReplicationEnvelope,
        frame_digest,
    };
    let dir = tempfile::TempDir::new().unwrap();
    let key = SigningKey::from_bytes(&[91; 32]);
    let source = *key.verifying_key().as_bytes();
    let nonce = [43; 16];
    let mut receiver = DurableReceiver::open(dir.path(), "header-reset", source).unwrap();
    receiver.begin_session(nonce);
    let mut previous = [0; 32];
    let mut old = Vec::new();
    for version in [1, 2] {
        let bytes = format!(
            "{{\"entry\":\"created\",\"world_id\":\"header-reset\",\"version\":{version}}}\n"
        )
        .into_bytes();
        let envelope = ReplicationEnvelope::snapshot(
            "header-reset",
            source,
            version,
            nonce,
            previous,
            bytes.clone(),
        )
        .unwrap();
        let cursor = envelope.cursor_after;
        let frame = SignedReplicationEnvelope::sign(envelope, &key)
            .unwrap()
            .encode_frame()
            .unwrap();
        let old_cursor = receiver.committed_cursor();
        assert!(matches!(
            receiver.accept_frame(&frame).unwrap(),
            ReceiverProgress::Staged { .. }
        ));
        assert_eq!(receiver.read_journal().unwrap(), old);
        assert_eq!(receiver.committed_cursor(), old_cursor);
        assert_eq!(
            receiver.header_version(),
            if version == 1 { None } else { Some(1) }
        );
        previous = frame_digest(&frame);
        let terminal = SignedReplicationEnvelope::sign(
            ReplicationEnvelope::terminal("header-reset", source, version, nonce, cursor, previous),
            &key,
        )
        .unwrap()
        .encode_frame()
        .unwrap();
        assert_eq!(
            receiver.accept_frame(&terminal).unwrap(),
            ReceiverProgress::Committed { cursor }
        );
        previous = frame_digest(&terminal);
        assert_eq!(receiver.read_journal().unwrap(), bytes);
        assert_eq!(receiver.header_version(), Some(version));
        old = bytes;
    }
    let downgrade = ReplicationEnvelope::snapshot(
        "header-reset",
        source,
        1,
        nonce,
        previous,
        b"{\"entry\":\"created\",\"world_id\":\"header-reset\",\"version\":1}\n".to_vec(),
    )
    .unwrap();
    let frame = SignedReplicationEnvelope::sign(downgrade, &key)
        .unwrap()
        .encode_frame()
        .unwrap();
    assert!(receiver.accept_frame(&frame).is_err());
    assert_eq!(receiver.read_journal().unwrap(), old);
    assert_eq!(receiver.header_version(), Some(2));
    let committed = receiver.committed_cursor();
    let restarted = DurableReceiver::open(dir.path(), "header-reset", source).unwrap();
    assert_eq!(restarted.read_journal().unwrap(), old);
    assert_eq!(restarted.committed_cursor(), committed);
    assert_eq!(restarted.header_version(), Some(2));
}
