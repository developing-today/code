//! Property-based tests for `id_sync::registry_signals`.
//!
//! Covers `SignalLists::verified` signature/equivocation validation,
//! `curators` expiry filtering, `history` state deduplication and relist
//! detection, `continuity` ordering/span/regression tracking, and
//! `WorldSignals::contested` invariants.

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::registry::Registry;
use id_sync::registry_signals::{HistoryState, SignalLists};
use proptest::prelude::*;

fn make_signed_ann(
    key: &SigningKey,
    seq: u64,
    issued_at: u64,
    lifetime: u64,
) -> Option<SignedAnnouncement> {
    let ann = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: String::from("Signal Prop World"),
        description: String::from("property test world"),
        subject: Subject::Program {
            content_hash: [7u8; 32],
        },
        occupancy: Occupancy::HasRoom,
        tags: Vec::new(),
        visibility: Visibility::Listed,
        issued_at,
        expires_at: issued_at.saturating_add(lifetime),
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(key, ann).ok()
}

proptest! {
    #[test]
    fn curators_respects_exact_expiry_boundary(
        reg_seed in any::<[u8; 32]>(),
        world_seed in any::<[u8; 32]>(),
        issued_at in 1_000u64..1_000_000u64,
        lifetime in 1u64..=MAX_LIFETIME_SECONDS,
        seq in 1u64..10_000u64,
    ) {
        let reg_key = SigningKey::from_bytes(&reg_seed);
        let reg_pub = reg_key.verifying_key().to_bytes();
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();

        let Some(ann) = make_signed_ann(&world_key, seq, issued_at, lifetime) else {
            return Ok(());
        };
        let Ok(mut reg) = Registry::new(reg_key, "open policy") else {
            return Ok(());
        };
        prop_assert!(reg.include(ann, issued_at.saturating_add(1)).is_ok());
        let Ok(list) = reg.publish(issued_at.saturating_add(2)) else {
            return Ok(());
        };

        let lists = [list];
        let verified = SignalLists::verified(&lists);
        prop_assert!(verified.is_ok());
        if let Ok(signals) = verified {
            let expires_at = issued_at.saturating_add(lifetime);
            let before = signals.curators(&world_id, expires_at.saturating_sub(1));
            prop_assert_eq!(before.len(), 1);
            prop_assert_eq!(before[0].registry_key, reg_pub);
            prop_assert_eq!(before[0].announcement_seq, seq);
            prop_assert_eq!(before[0].included_at, issued_at.saturating_add(1));

            // At or after `expires_at`, the announcement is no longer live.
            prop_assert!(signals.curators(&world_id, expires_at).is_empty());
            prop_assert!(signals.curators(&world_id, expires_at.saturating_add(1)).is_empty());
        }
    }

    #[test]
    fn history_deduplicates_identical_states_and_detects_relisting(
        reg_seed in any::<[u8; 32]>(),
        world_seed in any::<[u8; 32]>(),
        relist in any::<bool>(),
        duplicate_publish in any::<bool>(),
    ) {
        let reg_key = SigningKey::from_bytes(&reg_seed);
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();

        let Some(ann1) = make_signed_ann(&world_key, 1, 1_000, 10_000) else {
            return Ok(());
        };
        let Ok(mut reg) = Registry::new(reg_key, "history policy") else {
            return Ok(());
        };

        let mut snapshots = Vec::new();
        prop_assert!(reg.include(ann1, 1_010).is_ok());
        if let Ok(list1) = reg.publish(1_020) {
            snapshots.push(list1);
        }
        if duplicate_publish {
            if let Ok(list1_dup) = reg.publish(1_030) {
                snapshots.push(list1_dup);
            }
        }

        prop_assert!(reg.delist(world_id, "review", 1_040).is_ok());
        if let Ok(list2) = reg.publish(1_050) {
            snapshots.push(list2);
        }

        if relist {
            if let Some(ann2) = make_signed_ann(&world_key, 2, 1_060, 10_000) {
                prop_assert!(reg.include(ann2, 1_070).is_ok());
                if let Ok(list3) = reg.publish(1_080) {
                    snapshots.push(list3);
                }
            }
        }

        let verified = SignalLists::verified(&snapshots);
        prop_assert!(verified.is_ok());
        if let Ok(signals) = verified {
            let hist = signals.history(&world_id);
            prop_assert_eq!(hist.len(), 1);
            let h = &hist[0];
            // Consecutive events never carry the exact same state.
            for pair in h.events.windows(2) {
                prop_assert_ne!(&pair[0].state, &pair[1].state);
            }
            prop_assert_eq!(h.relisted(), relist);
            if relist {
                prop_assert!(matches!(h.current(), Some(HistoryState::Listed { .. })), "expected Some");
            } else {
                prop_assert!(matches!(h.current(), Some(HistoryState::Delisted { .. })), "expected Some");
            }
        }
    }

    #[test]
    fn contested_holds_iff_one_curates_live_and_another_delists(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        world_seed in any::<[u8; 32]>(),
        b_delists in any::<bool>(),
    ) {
        prop_assume!(seed_a != seed_b);
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();

        let Some(ann) = make_signed_ann(&world_key, 1, 2_000, 10_000) else {
            return Ok(());
        };
        let Ok(mut reg_a) = Registry::new(key_a, "reg-a") else {
            return Ok(());
        };
        let Ok(mut reg_b) = Registry::new(key_b, "reg-b") else {
            return Ok(());
        };

        prop_assert!(reg_a.include(ann.clone(), 2_010).is_ok());
        let Ok(list_a) = reg_a.publish(2_020) else {
            return Ok(());
        };

        if b_delists {
            prop_assert!(reg_b.include(ann, 2_010).is_ok());
            prop_assert!(reg_b.delist(world_id, "policy", 2_015).is_ok());
        } else {
            prop_assert!(reg_b.include(ann, 2_010).is_ok());
        }
        let Ok(list_b) = reg_b.publish(2_025) else {
            return Ok(());
        };

        let lists = [list_a, list_b];
        let verified = SignalLists::verified(&lists);
        prop_assert!(verified.is_ok());
        if let Ok(signals) = verified {
            let ws = signals.signals(&world_id, 2_500);
            prop_assert_eq!(ws.world_id, world_id);
            prop_assert_eq!(ws.contested, b_delists);
            // Once expired, no curator lists it live, so `contested` must be false.
            let expired_ws = signals.signals(&world_id, 20_000);
            prop_assert!(!expired_ws.contested);
        }
    }

    #[test]
    fn continuity_sorts_by_seq_tracks_span_and_clock_regressions(
        reg_seed in any::<[u8; 32]>(),
        world_seed in any::<[u8; 32]>(),
        issued_times in prop::collection::vec(1_000u64..100_000u64, 2..=5),
    ) {
        let reg_key = SigningKey::from_bytes(&reg_seed);
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();

        let Ok(mut reg) = Registry::new(reg_key, "continuity policy") else {
            return Ok(());
        };
        let mut snapshots = Vec::new();
        for (idx, &issued_at) in issued_times.iter().enumerate() {
            let seq = u64::try_from(idx).unwrap_or(0).saturating_add(1);
            let Some(ann) = make_signed_ann(&world_key, seq, issued_at, 5_000) else {
                return Ok(());
            };
            prop_assert!(reg.include(ann, 200_000u64.saturating_add(seq)).is_ok());
            if let Ok(list) = reg.publish(300_000u64.saturating_add(seq)) {
                snapshots.push(list);
            }
        }

        let verified = SignalLists::verified(&snapshots);
        prop_assert!(verified.is_ok());
        if let Ok(signals) = verified {
            let cont = signals.continuity(&world_id);
            prop_assert_eq!(cont.links.len(), issued_times.len());
            for pair in cont.links.windows(2) {
                prop_assert!(pair[0].seq < pair[1].seq);
            }
            prop_assert_eq!(cont.latest(), cont.links.last());

            let min_t = issued_times.iter().copied().min().unwrap_or(0);
            let max_t = issued_times.iter().copied().max().unwrap_or(0);
            prop_assert_eq!(cont.span_seconds(), max_t.saturating_sub(min_t));

            let expected_regressions: Vec<u64> = cont
                .links
                .windows(2)
                .filter(|pair| pair[1].issued_at < pair[0].issued_at)
                .map(|pair| pair[1].seq)
                .collect();
            prop_assert_eq!(cont.regressions, expected_regressions);
            prop_assert!(cont.conflicting_seqs.is_empty());
        }
    }

    #[test]
    fn verified_rejects_tampered_signature_and_same_seq_equivocation(
        reg_seed in any::<[u8; 32]>(),
        world_seed in any::<[u8; 32]>(),
        flip_idx in 0usize..64usize,
    ) {
        let reg_key_a = SigningKey::from_bytes(&reg_seed);
        let reg_key_b = SigningKey::from_bytes(&reg_seed);
        let world_key = SigningKey::from_bytes(&world_seed);

        let Some(ann) = make_signed_ann(&world_key, 1, 5_000, 10_000) else {
            return Ok(());
        };
        let Ok(mut reg_a) = Registry::new(reg_key_a, "policy-one") else {
            return Ok(());
        };
        let Ok(mut reg_b) = Registry::new(reg_key_b, "policy-two") else {
            return Ok(());
        };

        prop_assert!(reg_a.include(ann.clone(), 5_010).is_ok());
        prop_assert!(reg_b.include(ann, 5_010).is_ok());
        let Ok(list_a) = reg_a.publish(5_020) else {
            return Ok(());
        };
        let Ok(list_b) = reg_b.publish(5_025) else {
            return Ok(());
        };

        // Equivocation: same registry key and same list seq with different policy.
        let equiv = [list_a.clone(), list_b];
        prop_assert!(SignalLists::verified(&equiv).is_err());

        // Tampered signature byte must be rejected.
        let mut tampered = list_a;
        if let Some(byte) = tampered.signature.get_mut(flip_idx) {
            *byte ^= 0x01;
        }
        let bad = [tampered];
        prop_assert!(SignalLists::verified(&bad).is_err());
    }
}
