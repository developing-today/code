//! Property-based tests for `id_sync::registry_signals` (Crate Audit 1A, Run 2234).
//!
//! Covers `SignalLists::verified` signature/conflict validation, curator inclusion
//! ordering by registry key, tombstone history & delist-then-relist detection,
//! contested-world flagging, announcement-text neutrality (§5 exclusion), and
//! `Continuity` span/regression invariants.

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::Registry;
use id_sync::registry_signals::{Continuity, ContinuityLink, HistoryState, SignalLists};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_763_500_000;

fn make_announcement(
    world_seed: [u8; 32],
    seq: u64,
    issued_at: u64,
    expires_at: u64,
    description: &str,
) -> Result<SignedAnnouncement, String> {
    let key = SigningKey::from_bytes(&world_seed);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: "AuditWorld".to_owned(),
            description: description.to_owned(),
            subject: Subject::Endpoint {
                node_id: [9u8; 32],
                relay: None,
            },
            occupancy: Occupancy::HasRoom,
            tags: vec!["audit".to_owned()],
            visibility: Visibility::Listed,
            issued_at,
            expires_at,
            seq,
            facts_hash: None,
        },
    )
    .map_err(|e| format!("sign announcement failed: {e}"))
}

proptest! {
    #[test]
    fn continuity_span_seconds_matches_min_max_issued_at_and_zero_for_empty(
        times in prop::collection::vec(0u64..10_000_000_000, 0..12),
    ) {
        let links: Vec<ContinuityLink> = times
            .iter()
            .enumerate()
            .map(|(idx, &issued_at)| ContinuityLink {
                seq: u64::try_from(idx + 1).unwrap_or(u64::MAX),
                issued_at,
                expires_at: issued_at.saturating_add(3_600),
            })
            .collect();
        let cont = Continuity {
            links: links.clone(),
            regressions: Vec::new(),
            conflicting_seqs: Vec::new(),
        };
        if times.len() < 2 {
            prop_assert_eq!(cont.span_seconds(), 0);
        } else {
            let min_t = times.iter().copied().min().unwrap_or(0);
            let max_t = times.iter().copied().max().unwrap_or(0);
            prop_assert_eq!(cont.span_seconds(), max_t - min_t);
        }
        prop_assert_eq!(cont.latest(), links.last());
    }

    #[test]
    fn delist_then_relist_sets_relisted_and_one_delisted_one_listed_is_contested(
        world_seed in any::<[u8; 32]>(),
        reg_a_seed in any::<[u8; 32]>(),
        reg_b_seed in any::<[u8; 32]>(),
        reason in "[a-z ]{3,20}",
    ) {
        prop_assume!(reg_a_seed != reg_b_seed);
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();

        let Ok(ann1) = make_announcement(world_seed, 1, BASE_NOW - 300, BASE_NOW + 3_600, "v1") else {
            return Err(TestCaseError::fail("make ann1 failed"));
        };
        let Ok(ann2) = make_announcement(world_seed, 2, BASE_NOW - 100, BASE_NOW + 3_600, "v2") else {
            return Err(TestCaseError::fail("make ann2 failed"));
        };

        // Registry A: list -> delist (snapshot 1, snapshot 2).
        let Ok(mut reg_a) = Registry::new(SigningKey::from_bytes(&reg_a_seed), "policy-a") else {
            return Err(TestCaseError::fail("reg_a init failed"));
        };
        if reg_a.include(ann1.clone(), BASE_NOW - 250).is_err() {
            return Err(TestCaseError::fail("reg_a include failed"));
        }
        let Ok(a_snap1) = reg_a.publish(BASE_NOW - 240) else {
            return Err(TestCaseError::fail("reg_a publish 1 failed"));
        };
        if reg_a.delist(world_id, &reason, BASE_NOW - 200).is_err() {
            return Err(TestCaseError::fail("reg_a delist failed"));
        }
        let Ok(a_snap2) = reg_a.publish(BASE_NOW - 190) else {
            return Err(TestCaseError::fail("reg_a publish 2 failed"));
        };

        // Registry B: list -> delist -> relist (3 snapshots).
        let Ok(mut reg_b) = Registry::new(SigningKey::from_bytes(&reg_b_seed), "policy-b") else {
            return Err(TestCaseError::fail("reg_b init failed"));
        };
        if reg_b.include(ann1, BASE_NOW - 250).is_err() {
            return Err(TestCaseError::fail("reg_b include 1 failed"));
        }
        let Ok(b_snap1) = reg_b.publish(BASE_NOW - 240) else {
            return Err(TestCaseError::fail("reg_b publish 1 failed"));
        };
        if reg_b.delist(world_id, &reason, BASE_NOW - 180).is_err() {
            return Err(TestCaseError::fail("reg_b delist failed"));
        }
        let Ok(b_snap2) = reg_b.publish(BASE_NOW - 170) else {
            return Err(TestCaseError::fail("reg_b publish 2 failed"));
        };
        if reg_b.include(ann2, BASE_NOW - 90).is_err() {
            return Err(TestCaseError::fail("reg_b relist failed"));
        }
        let Ok(b_snap3) = reg_b.publish(BASE_NOW - 80) else {
            return Err(TestCaseError::fail("reg_b publish 3 failed"));
        };

        let lists = vec![a_snap1, a_snap2, b_snap1, b_snap2, b_snap3];
        let Ok(verified) = SignalLists::verified(&lists) else {
            return Err(TestCaseError::fail("SignalLists::verified failed"));
        };
        let signals = verified.signals(&world_id, BASE_NOW);

        // Only Registry B currently includes the world; Registry A delisted it -> contested.
        prop_assert_eq!(signals.curators.len(), 1);
        let reg_b_key = SigningKey::from_bytes(&reg_b_seed).verifying_key().to_bytes();
        prop_assert_eq!(signals.curators[0].registry_key, reg_b_key);
        prop_assert!(signals.contested);

        // Registry B's history must show relisted() == true and current() == Listed.
        let Some(hist_b) = signals.history.iter().find(|h| h.registry_key == reg_b_key) else {
            return Err(TestCaseError::fail("missing history for reg_b"));
        };
        prop_assert!(hist_b.relisted());
        prop_assert!(matches!(hist_b.current(), Some(HistoryState::Listed { .. })), "expected HistoryState::Listed");

        // Continuity must see both seq 1 and seq 2 in ascending order with zero regressions.
        let seqs: Vec<u64> = signals.continuity.links.iter().map(|l| l.seq).collect();
        prop_assert_eq!(seqs, vec![1, 2]);
        prop_assert!(signals.continuity.regressions.is_empty());
    }

    #[test]
    fn announcement_description_text_does_not_alter_signals_and_tampered_list_fails_verify(
        world_seed in any::<[u8; 32]>(),
        reg_seed in any::<[u8; 32]>(),
        desc_a in "[a-zA-Z0-9 ]{1,30}",
        desc_b in "[a-zA-Z0-9 ]{1,30}",
    ) {
        let world_id = SigningKey::from_bytes(&world_seed).verifying_key().to_bytes();

        let Ok(ann_a) = make_announcement(world_seed, 5, BASE_NOW - 100, BASE_NOW + 3_600, &desc_a) else {
            return Err(TestCaseError::fail("make ann_a failed"));
        };
        let Ok(ann_b) = make_announcement(world_seed, 5, BASE_NOW - 100, BASE_NOW + 3_600, &desc_b) else {
            return Err(TestCaseError::fail("make ann_b failed"));
        };

        let Ok(mut r1) = Registry::new(SigningKey::from_bytes(&reg_seed), "neutral") else {
            return Err(TestCaseError::fail("r1 init failed"));
        };
        let Ok(mut r2) = Registry::new(SigningKey::from_bytes(&reg_seed), "neutral") else {
            return Err(TestCaseError::fail("r2 init failed"));
        };
        if r1.include(ann_a, BASE_NOW - 50).is_err() || r2.include(ann_b, BASE_NOW - 50).is_err() {
            return Err(TestCaseError::fail("include failed"));
        }
        let Ok(list_a) = r1.publish(BASE_NOW - 40) else {
            return Err(TestCaseError::fail("publish a failed"));
        };
        let Ok(list_b) = r2.publish(BASE_NOW - 40) else {
            return Err(TestCaseError::fail("publish b failed"));
        };

        let lists_a = [list_a.clone()];
        let lists_b = [list_b];
        let Ok(va) = SignalLists::verified(&lists_a) else {
            return Err(TestCaseError::fail("verified a failed"));
        };
        let Ok(vb) = SignalLists::verified(&lists_b) else {
            return Err(TestCaseError::fail("verified b failed"));
        };
        prop_assert_eq!(va.signals(&world_id, BASE_NOW), vb.signals(&world_id, BASE_NOW));

        // Tampering with the registry list signature must cause SignalLists::verified to fail.
        let mut tampered = list_a;
        tampered.signature[0] ^= 0xFF;
        let bad = [tampered];
        prop_assert!(SignalLists::verified(&bad).is_err());
    }
}
