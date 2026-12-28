//! Property-based tests for `id_sync::registry_signals` curator, history, and continuity invariants (#4406, #25105).

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::registry::Registry;
use id_sync::registry_signals::{HistoryState, SignalLists};
use proptest::prelude::*;

fn sign_announcement(
    world_seed: [u8; 32],
    node_id: [u8; 32],
    description: &str,
    issued_at: u64,
    expires_at: u64,
    seq: u64,
) -> Result<SignedAnnouncement, TestCaseError> {
    let key = SigningKey::from_bytes(&world_seed);
    let announcement = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: "harbor".to_owned(),
        description: description.to_owned(),
        subject: Subject::Endpoint {
            node_id,
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["signals".to_owned()],
        visibility: Visibility::Listed,
        issued_at,
        expires_at,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(&key, announcement)
        .map_err(|err| TestCaseError::fail(format!("failed to sign announcement: {err:#}")))
}

fn new_registry(seed: [u8; 32], policy: &str) -> Result<Registry, TestCaseError> {
    Registry::new(SigningKey::from_bytes(&seed), policy)
        .map_err(|err| TestCaseError::fail(format!("failed to create registry: {err:#}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn curators_respect_expiry_boundary_and_key_ordering(
        world_seed in any::<[u8; 32]>(),
        reg_a_seed in any::<[u8; 32]>(),
        reg_b_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        issued_at in 1_700_000_000u64..1_800_000_000,
        lifetime in 2u64..=MAX_LIFETIME_SECONDS,
        seq in 1u64..=10_000,
        extra in 0u64..=10_000,
    ) {
        prop_assume!(reg_a_seed != reg_b_seed);
        let expires_at = issued_at.saturating_add(lifetime);
        let world_id = SigningKey::from_bytes(&world_seed)
            .verifying_key()
            .to_bytes();
        let ann = sign_announcement(world_seed, node_id, "calm harbor", issued_at, expires_at, seq)?;

        let mut reg_a = new_registry(reg_a_seed, "open policy A")?;
        let mut reg_b = new_registry(reg_b_seed, "open policy B")?;
        if reg_a.include(ann.clone(), issued_at).is_err() {
            return Err(TestCaseError::fail("reg_a include failed"));
        }
        if reg_b.include(ann, issued_at).is_err() {
            return Err(TestCaseError::fail("reg_b include failed"));
        }
        let Ok(list_a) = reg_a.publish(issued_at) else {
            return Err(TestCaseError::fail("reg_a publish failed"));
        };
        let Ok(list_b) = reg_b.publish(issued_at) else {
            return Err(TestCaseError::fail("reg_b publish failed"));
        };

        let lists = vec![list_b, list_a];
        let Ok(verified) = SignalLists::verified(&lists) else {
            return Err(TestCaseError::fail("SignalLists::verified failed"));
        };

        let live_now = issued_at.saturating_add(lifetime / 2);
        let curators = verified.curators(&world_id, live_now);
        prop_assert_eq!(curators.len(), 2);
        prop_assert!(curators[0].registry_key < curators[1].registry_key);
        prop_assert_eq!(curators[0].announcement_seq, seq);
        prop_assert_eq!(curators[1].announcement_seq, seq);

        let expired_now = expires_at.saturating_add(extra);
        prop_assert!(verified.curators(&world_id, expired_now).is_empty());
    }

    #[test]
    fn relist_history_and_contested_signal_invariants(
        world_seed in any::<[u8; 32]>(),
        reg_a_seed in any::<[u8; 32]>(),
        reg_b_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        issued_at in 1_700_000_000u64..1_800_000_000,
    ) {
        prop_assume!(reg_a_seed != reg_b_seed);
        let expires_at = issued_at.saturating_add(7_200);
        let world_id = SigningKey::from_bytes(&world_seed)
            .verifying_key()
            .to_bytes();

        let ann1 = sign_announcement(world_seed, node_id, "v1", issued_at, expires_at, 1)?;
        let ann2 = sign_announcement(world_seed, node_id, "v2", issued_at + 20, expires_at, 2)?;

        let mut reg_a = new_registry(reg_a_seed, "curator A")?;
        if reg_a.include(ann1.clone(), issued_at).is_err() {
            return Err(TestCaseError::fail("reg_a initial include failed"));
        }
        let Ok(a_snap1) = reg_a.publish(issued_at) else {
            return Err(TestCaseError::fail("reg_a snap1 publish failed"));
        };
        if reg_a.delist(world_id, "temporary pause", issued_at + 10).is_err() {
            return Err(TestCaseError::fail("reg_a delist failed"));
        }
        let Ok(a_snap2) = reg_a.publish(issued_at + 10) else {
            return Err(TestCaseError::fail("reg_a snap2 publish failed"));
        };
        if reg_a.include(ann2, issued_at + 20).is_err() {
            return Err(TestCaseError::fail("reg_a relist include failed"));
        }
        let Ok(a_snap3) = reg_a.publish(issued_at + 20) else {
            return Err(TestCaseError::fail("reg_a snap3 publish failed"));
        };

        let mut reg_b = new_registry(reg_b_seed, "curator B")?;
        if reg_b.include(ann1, issued_at).is_err() {
            return Err(TestCaseError::fail("reg_b include failed"));
        }
        let Ok(b_snap1) = reg_b.publish(issued_at) else {
            return Err(TestCaseError::fail("reg_b snap1 publish failed"));
        };
        if reg_b.delist(world_id, "policy mismatch", issued_at + 15).is_err() {
            return Err(TestCaseError::fail("reg_b delist failed"));
        }
        let Ok(b_snap2) = reg_b.publish(issued_at + 15) else {
            return Err(TestCaseError::fail("reg_b snap2 publish failed"));
        };

        let key_a = reg_a.registry_key();
        let key_b = reg_b.registry_key();
        let lists = vec![b_snap2, a_snap3, a_snap1, b_snap1, a_snap2];
        let Ok(verified) = SignalLists::verified(&lists) else {
            return Err(TestCaseError::fail("SignalLists::verified failed"));
        };

        let signals = verified.signals(&world_id, issued_at + 30);
        prop_assert_eq!(signals.world_id, world_id);
        prop_assert_eq!(signals.curators.len(), 1);
        prop_assert_eq!(signals.curators[0].registry_key, key_a);
        prop_assert!(signals.contested);

        let hist_a = signals.history.iter().find(|h| h.registry_key == key_a);
        let hist_b = signals.history.iter().find(|h| h.registry_key == key_b);
        let (Some(hist_a), Some(hist_b)) = (hist_a, hist_b) else {
            return Err(TestCaseError::fail("expected history for both registries"));
        };
        prop_assert!(hist_a.relisted());
        prop_assert!(matches!(hist_a.current(), Some(HistoryState::Listed { announcement_seq: 2, .. })), "expected Listed at announcement_seq 2");
        prop_assert!(!hist_b.relisted());
        prop_assert!(matches!(hist_b.current(), Some(HistoryState::Delisted { .. })), "expected Delisted");
    }

    #[test]
    fn continuity_detects_span_latest_and_clock_regression(
        world_seed in any::<[u8; 32]>(),
        reg_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        issued_at in 1_700_001_000u64..1_800_000_000,
        backstep in 1u64..=500,
        seq1 in 1u64..=5_000,
        seq_delta in 1u64..=5_000,
    ) {
        let seq2 = seq1.saturating_add(seq_delta);
        let earlier_issued = issued_at.saturating_sub(backstep);
        let expires_at = issued_at.saturating_add(3_600);
        let world_id = SigningKey::from_bytes(&world_seed)
            .verifying_key()
            .to_bytes();

        let ann1 = sign_announcement(world_seed, node_id, "first", issued_at, expires_at, seq1)?;
        let ann2 = sign_announcement(world_seed, node_id, "second", earlier_issued, expires_at, seq2)?;

        let mut reg = new_registry(reg_seed, "continuity policy")?;
        if reg.include(ann1, issued_at).is_err() {
            return Err(TestCaseError::fail("include ann1 failed"));
        }
        let Ok(snap1) = reg.publish(issued_at) else {
            return Err(TestCaseError::fail("publish snap1 failed"));
        };
        if reg.include(ann2, issued_at + 10).is_err() {
            return Err(TestCaseError::fail("include ann2 failed"));
        }
        let Ok(snap2) = reg.publish(issued_at + 10) else {
            return Err(TestCaseError::fail("publish snap2 failed"));
        };

        let lists = vec![snap2, snap1];
        let Ok(verified) = SignalLists::verified(&lists) else {
            return Err(TestCaseError::fail("SignalLists::verified failed"));
        };
        let continuity = verified.continuity(&world_id);
        prop_assert_eq!(continuity.links.len(), 2);
        prop_assert_eq!(continuity.links[0].seq, seq1);
        prop_assert_eq!(continuity.links[1].seq, seq2);
        prop_assert_eq!(continuity.latest().map(|l| l.seq), Some(seq2));
        prop_assert_eq!(continuity.regressions.clone(), vec![seq2]);
        prop_assert_eq!(continuity.span_seconds(), backstep);
        prop_assert!(continuity.conflicting_seqs.is_empty());
    }

    #[test]
    fn duplicate_snapshot_deduplicates_and_equivocation_is_rejected(
        world_seed in any::<[u8; 32]>(),
        reg_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        issued_at in 1_700_000_000u64..1_800_000_000,
        repub_delta in 1u64..=1_000,
    ) {
        let expires_at = issued_at.saturating_add(3_600);
        let world_id = SigningKey::from_bytes(&world_seed)
            .verifying_key()
            .to_bytes();
        let ann = sign_announcement(world_seed, node_id, "steady", issued_at, expires_at, 1)?;

        let mut reg = new_registry(reg_seed, "policy one")?;
        if reg.include(ann.clone(), issued_at).is_err() {
            return Err(TestCaseError::fail("include failed"));
        }
        let Ok(first_pub) = reg.publish(issued_at) else {
            return Err(TestCaseError::fail("first publish failed"));
        };
        let later_ts = issued_at.saturating_add(repub_delta);
        let Ok(second_pub) = reg.publish(later_ts) else {
            return Err(TestCaseError::fail("second publish failed"));
        };

        let dedup_lists = vec![first_pub.clone(), second_pub];
        let Ok(verified) = SignalLists::verified(&dedup_lists) else {
            return Err(TestCaseError::fail("identical state republish should verify"));
        };
        let curators = verified.curators(&world_id, issued_at);
        prop_assert_eq!(curators.len(), 1);
        prop_assert_eq!(curators[0].published_at, later_ts);

        // Same registry key signing different policy at the same seq must be rejected.
        let mut forked = new_registry(reg_seed, "contradictory policy two")?;
        if forked.include(ann, issued_at).is_err() {
            return Err(TestCaseError::fail("forked include failed"));
        }
        let Ok(forked_pub) = forked.publish(issued_at) else {
            return Err(TestCaseError::fail("forked publish failed"));
        };
        let equivocating = vec![first_pub, forked_pub];
        prop_assert!(SignalLists::verified(&equivocating).is_err());
    }

    #[test]
    fn conflicting_world_announcements_at_same_seq_are_recorded(
        world_seed in any::<[u8; 32]>(),
        reg_a_seed in any::<[u8; 32]>(),
        reg_b_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        issued_at in 1_700_000_000u64..1_800_000_000,
        seq in 1u64..=10_000,
    ) {
        prop_assume!(reg_a_seed != reg_b_seed);
        let expires_at = issued_at.saturating_add(3_600);
        let world_id = SigningKey::from_bytes(&world_seed)
            .verifying_key()
            .to_bytes();

        let ann_a = sign_announcement(world_seed, node_id, "desc alpha", issued_at, expires_at, seq)?;
        let ann_b = sign_announcement(world_seed, node_id, "desc beta", issued_at, expires_at, seq)?;

        let mut reg_a = new_registry(reg_a_seed, "policy A")?;
        let mut reg_b = new_registry(reg_b_seed, "policy B")?;
        if reg_a.include(ann_a, issued_at).is_err() || reg_b.include(ann_b, issued_at).is_err() {
            return Err(TestCaseError::fail("registry include failed"));
        }
        let (Ok(list_a), Ok(list_b)) = (reg_a.publish(issued_at), reg_b.publish(issued_at)) else {
            return Err(TestCaseError::fail("registry publish failed"));
        };

        let lists = vec![list_a, list_b];
        let Ok(verified) = SignalLists::verified(&lists) else {
            return Err(TestCaseError::fail("SignalLists::verified failed"));
        };
        let continuity = verified.continuity(&world_id);
        prop_assert_eq!(continuity.links.len(), 1);
        prop_assert_eq!(continuity.conflicting_seqs, vec![seq]);
    }
}
