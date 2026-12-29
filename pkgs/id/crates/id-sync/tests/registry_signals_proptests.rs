#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_sync::registry_signals`.
//!
//! Verifies `SignalLists::verified` deduplication and equivocation refusal,
//! `curators()` / `history()` / `relisted()` / `contested` invariants, and
//! `continuity()` ordering, span, and clock-regression detection.

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::Registry;
use id_sync::registry_signals::{HistoryState, SignalLists};
use proptest::prelude::*;
use id_sync::registry::RegistryEntry;
use id_sync::registry::RegistryList;
use id_sync::registry::SignedRegistryList;
use id_sync::registry::Tombstone;
use id_sync::announcement::MAX_LIFETIME_SECONDS;



const BASE_NOW: u64 = 1_763_500_000;

fn make_announcement(seed: u8, seq: u64, issued_at: u64, expires_at: u64) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&[seed; 32]);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: format!("world-{seed}"),
            description: "desc".to_owned(),
            subject: Subject::Endpoint {
                node_id: [seed; 32],
                relay: None,
            },
            occupancy: Occupancy::HasRoom,
            tags: vec!["tag".to_owned()],
            visibility: Visibility::Listed,
            issued_at,
            expires_at,
            seq,
            facts_hash: None,
        },
    )
    .unwrap()
}

fn make_registry(seed: u8, policy: &str) -> Registry {
    Registry::new(SigningKey::from_bytes(&[seed; 32]), policy).unwrap()
}

fn key_bytes(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

proptest! {
    #[test]
    fn verified_deduplicates_republications_and_rejects_equivocation(
        pub_delta in 1_u64..=1_000,
        seq in 1_u64..=50,
    ) {
        let mut reg = make_registry(1, "policy-a");
        reg.include(
            make_announcement(10, seq, BASE_NOW - 100, BASE_NOW + 3_600),
            BASE_NOW - 50,
        )
        .unwrap();

        let snap_old = reg.publish(BASE_NOW).unwrap();
        let snap_new = reg.publish(BASE_NOW + pub_delta).unwrap();

        // Identical state republished at same seq with newer published_at deduplicates to newest.
        let lists = vec![snap_old, snap_new.clone()];
        let verified = SignalLists::verified(&lists).unwrap();
        let curators = verified.curators(&key_bytes(10), BASE_NOW + 10);
        prop_assert_eq!(curators.len(), 1);
        prop_assert_eq!(curators[0].published_at, BASE_NOW + pub_delta);

        // Different list signed by same registry at same seq is refused as equivocation.
        let mut forked = make_registry(1, "policy-b");
        forked
            .include(
                make_announcement(11, seq, BASE_NOW - 100, BASE_NOW + 3_600),
                BASE_NOW - 50,
            )
            .unwrap();
        let snap_fork = forked.publish(BASE_NOW + pub_delta).unwrap();
        let conflicting = vec![snap_new, snap_fork];
        prop_assert!(SignalLists::verified(&conflicting).is_err());
    }

    #[test]
    fn curators_history_relisted_and_contested_invariants(
        reason_a in "[a-z0-9 ]{1,24}",
        reason_b in "[a-z0-9 ]{1,24}",
    ) {
        let world_id = key_bytes(20);

        // Registry A: Listed -> Delisted -> Relisted.
        let mut reg_a = make_registry(2, "curated-a");
        reg_a
            .include(
                make_announcement(20, 1, BASE_NOW - 300, BASE_NOW + 3_600),
                BASE_NOW - 250,
            )
            .unwrap();
        let a1 = reg_a.publish(BASE_NOW - 200).unwrap();
        reg_a.delist(world_id, &reason_a, BASE_NOW - 150).unwrap();
        let a2 = reg_a.publish(BASE_NOW - 140).unwrap();
        reg_a
            .include(
                make_announcement(20, 2, BASE_NOW - 100, BASE_NOW + 3_600),
                BASE_NOW - 90,
            )
            .unwrap();
        let a3 = reg_a.publish(BASE_NOW - 80).unwrap();

        // Registry B: Listed -> Delisted (stays delisted).
        let mut reg_b = make_registry(3, "curated-b");
        reg_b
            .include(
                make_announcement(20, 1, BASE_NOW - 300, BASE_NOW + 3_600),
                BASE_NOW - 240,
            )
            .unwrap();
        let b1 = reg_b.publish(BASE_NOW - 190).unwrap();
        reg_b.delist(world_id, &reason_b, BASE_NOW - 120).unwrap();
        let b2 = reg_b.publish(BASE_NOW - 110).unwrap();

        let lists = vec![a3, a1, b2, a2, b1];
        let verified = SignalLists::verified(&lists).unwrap();
        let sigs = verified.signals(&world_id, BASE_NOW);

        // Only Registry A currently curates the world; contested is true because B's newest is Delisted.
        prop_assert_eq!(sigs.world_id, world_id);
        prop_assert_eq!(sigs.curators.len(), 1);
        prop_assert_eq!(sigs.curators[0].registry_key, key_bytes(2));
        prop_assert!(sigs.contested);

        let hist_a = sigs
            .history
            .iter()
            .find(|h| h.registry_key == key_bytes(2))
            .unwrap();
        prop_assert!(hist_a.relisted());
        prop_assert!(matches!(hist_a.current(), Some(HistoryState::Listed { .. })), "expected Listed");

        let hist_b = sigs
            .history
            .iter()
            .find(|h| h.registry_key == key_bytes(3))
            .unwrap();
        prop_assert!(!hist_b.relisted());
        prop_assert!(matches!(hist_b.current(), Some(HistoryState::Delisted { .. })), "expected Delisted");
    }

    #[test]
    fn continuity_links_span_and_clock_regression_invariants(
        t1 in 1_763_400_000_u64..=1_763_450_000,
        t2 in 1_763_400_000_u64..=1_763_450_000,
        t3 in 1_763_400_000_u64..=1_763_450_000,
    ) {
        let world_id = key_bytes(30);
        let mut reg = make_registry(4, "continuity");

        reg.include(make_announcement(30, 1, t1, t1 + 3_600), t1 + 1)
            .unwrap();
        let s1 = reg.publish(t1 + 2).unwrap();

        reg.include(make_announcement(30, 2, t2, t2 + 3_600), t2 + 1)
            .unwrap();
        let s2 = reg.publish(t2 + 2).unwrap();

        reg.include(make_announcement(30, 3, t3, t3 + 3_600), t3 + 1)
            .unwrap();
        let s3 = reg.publish(t3 + 2).unwrap();

        let lists = vec![s3, s1, s2];
        let verified = SignalLists::verified(&lists).unwrap();
        let cont = verified.continuity(&world_id);

        prop_assert_eq!(cont.links.len(), 3);
        prop_assert_eq!(cont.links[0].seq, 1);
        prop_assert_eq!(cont.links[1].seq, 2);
        prop_assert_eq!(cont.links[2].seq, 3);
        prop_assert_eq!(cont.latest().map(|l| l.seq), Some(3));

        let min_t = t1.min(t2).min(t3);
        let max_t = t1.max(t2).max(t3);
        prop_assert_eq!(cont.span_seconds(), max_t - min_t);

        let mut expected_regressions = Vec::new();
        if t2 < t1 {
            expected_regressions.push(2_u64);
        }
        if t3 < t2 {
            expected_regressions.push(3_u64);
        }
        prop_assert_eq!(cont.regressions, expected_regressions);
        prop_assert!(cont.conflicting_seqs.is_empty());
    }
}

fn distinct_seed(mut seed: [u8; 32], bump: u8) -> [u8; 32] {
    seed[0] = seed[0].wrapping_add(bump);
    seed
}

fn make_entry(
    world_sk: &SigningKey,
    name: &str,
    issued_at: u64,
    expires_at: u64,
    seq: u64,
    included_at: u64,
    registry_seq: u64,
) -> Option<RegistryEntry> {
    let ann = Announcement {
        world_id: world_sk.verifying_key().to_bytes(),
        name: name.to_owned(),
        description: String::from("signal test"),
        subject: Subject::Endpoint {
            node_id: world_sk.verifying_key().to_bytes(),
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec![String::from("test")],
        visibility: Visibility::Listed,
        issued_at,
        expires_at,
        seq,
        facts_hash: None,
    };
    let signed = SignedAnnouncement::sign(world_sk, ann).ok()?;
    Some(RegistryEntry {
        announcement: signed,
        included_at,
        registry_seq,
    })
}

proptest! {
    #[test]
    fn prop_verified_dedups_republished_same_state_and_rejects_conflicting_same_seq(
        reg_seed in any::<[u8; 32]>(),
        world_seed in any::<[u8; 32]>(),
        t1 in 1_700_000_000u64..=1_800_000_000u64,
        gap in 1u64..=1_000u64,
    ) {
        let reg_sk = SigningKey::from_bytes(&reg_seed);
        let world_sk = SigningKey::from_bytes(&world_seed);
        let world_id = world_sk.verifying_key().to_bytes();
        let t2 = t1 + gap;

        let e = make_entry(&world_sk, "harbor", t1, t1 + 3_600, 1, t1, 1);
        prop_assert!(e.is_some());
        if let Some(entry) = e {
            let l1 = sign_list(&reg_sk, "open", 1, t1, vec![entry.clone()], Vec::new());
            let l2 = sign_list(&reg_sk, "open", 1, t2, vec![entry.clone()], Vec::new());
            let l_conflict = sign_list(&reg_sk, "strict", 1, t2, vec![entry], Vec::new());
            prop_assert!(l1.is_some() && l2.is_some() && l_conflict.is_some());
            if let (Some(a), Some(b), Some(c)) = (l1, l2, l_conflict) {
                let both_same = [a.clone(), b];
                let verified = SignalLists::verified(&both_same);
                prop_assert!(verified.is_ok());
                if let Ok(sl) = verified {
                    let curators = sl.curators(&world_id, t1 + 10);
                    prop_assert_eq!(curators.len(), 1);
                    prop_assert_eq!(curators[0].published_at, t2);
                }

                let conflicting = [a.clone(), c];
                prop_assert!(SignalLists::verified(&conflicting).is_err());

                let mut forged = a;
                forged.signature[0] ^= 0x01;
                prop_assert!(SignalLists::verified(&[forged]).is_err());
            }
        }
    }

    #[test]
    fn prop_curators_reflects_only_newest_live_snapshot_ordered_by_registry_key(
        reg1_seed in any::<[u8; 32]>(),
        world_seed in any::<[u8; 32]>(),
        t0 in 1_700_000_000u64..=1_800_000_000u64,
    ) {
        let reg1_sk = SigningKey::from_bytes(&reg1_seed);
        let reg2_sk = SigningKey::from_bytes(&distinct_seed(reg1_seed, 1));
        prop_assume!(reg1_sk.verifying_key() != reg2_sk.verifying_key());
        let world_sk = SigningKey::from_bytes(&world_seed);
        let world_id = world_sk.verifying_key().to_bytes();

        let expires_at = t0 + 3_600;
        let e = make_entry(&world_sk, "harbor", t0, expires_at, 1, t0, 1);
        prop_assert!(e.is_some());
        if let Some(entry) = e {
            let tomb = Tombstone {
                world_id,
                removed_at: t0 + 50,
                reason: String::from("delisted"),
                registry_seq: 2,
            };
            let r1_s1 = sign_list(&reg1_sk, "p1", 1, t0, vec![entry.clone()], Vec::new());
            let r1_s2 = sign_list(&reg1_sk, "p1", 2, t0 + 50, Vec::new(), vec![tomb]);
            let r2_s1 = sign_list(&reg2_sk, "p2", 1, t0, vec![entry], Vec::new());
            prop_assert!(r1_s1.is_some() && r1_s2.is_some() && r2_s1.is_some());
            if let (Some(a), Some(b), Some(c)) = (r1_s1, r1_s2, r2_s1) {
                let lists = [a, b, c];
                let verified = SignalLists::verified(&lists);
                prop_assert!(verified.is_ok());
                if let Ok(sl) = verified {
                    let live = sl.curators(&world_id, t0 + 100);
                    prop_assert_eq!(live.len(), 1);
                    prop_assert_eq!(live[0].registry_key, reg2_sk.verifying_key().to_bytes());
                    prop_assert!(sl.curators(&world_id, expires_at).is_empty());
                }
            }
        }
    }

    #[test]
    fn prop_history_dedups_repeated_states_tracks_relisted_and_absent(
        reg_seed in any::<[u8; 32]>(),
        world_seed in any::<[u8; 32]>(),
        t0 in 1_700_000_000u64..=1_800_000_000u64,
    ) {
        let reg_sk = SigningKey::from_bytes(&reg_seed);
        let world_sk = SigningKey::from_bytes(&world_seed);
        let world_id = world_sk.verifying_key().to_bytes();

        let e1 = make_entry(&world_sk, "harbor", t0, t0 + 3_600, 1, t0, 1);
        let e2 = make_entry(&world_sk, "harbor", t0 + 30, t0 + 3_630, 2, t0 + 30, 3);
        prop_assert!(e1.is_some() && e2.is_some());
        if let (Some(entry1), Some(entry2)) = (e1, e2) {
            let tomb = Tombstone {
                world_id,
                removed_at: t0 + 20,
                reason: String::from("pause"),
                registry_seq: 2,
            };
            let s1 = sign_list(&reg_sk, "p", 1, t0, vec![entry1.clone()], Vec::new());
            let s2 = sign_list(&reg_sk, "p", 2, t0 + 10, vec![entry1], Vec::new());
            let s3 = sign_list(&reg_sk, "p", 3, t0 + 20, Vec::new(), vec![tomb]);
            let s4 = sign_list(&reg_sk, "p", 4, t0 + 30, vec![entry2], Vec::new());
            let s5 = sign_list(&reg_sk, "p", 5, t0 + 40, Vec::new(), Vec::new());
            prop_assert!(s1.is_some() && s2.is_some() && s3.is_some() && s4.is_some() && s5.is_some());
            if let (Some(a), Some(b), Some(c), Some(d), Some(e)) = (s1, s2, s3, s4, s5) {
                let relist_chain = [a.clone(), b, c, d];
                if let Ok(sl) = SignalLists::verified(&relist_chain) {
                    let hist = sl.history(&world_id);
                    prop_assert_eq!(hist.len(), 1);
                    // s1 and s2 have identical Listed state -> deduplicated to 3 events total.
                    prop_assert_eq!(hist[0].events.len(), 3);
                    prop_assert!(hist[0].relisted());
                    prop_assert!(matches!(hist[0].current(), Some(HistoryState::Listed { .. })));
                }

                let lapse_chain = [a, e];
                if let Ok(sl) = SignalLists::verified(&lapse_chain) {
                    let hist = sl.history(&world_id);
                    prop_assert_eq!(hist.len(), 1);
                    prop_assert!(!hist[0].relisted());
                    prop_assert_eq!(hist[0].current(), Some(&HistoryState::Absent));
                }
            }
        }
    }

    #[test]
    fn prop_continuity_orders_by_seq_computes_span_and_flags_regressions_and_conflicts(
        reg1_seed in any::<[u8; 32]>(),
        world_seed in any::<[u8; 32]>(),
        t_high in 1_700_010_000u64..=1_800_000_000u64,
        back in 1u64..=5_000u64,
        seq1 in 1u64..=1_000u64,
        seq_gap in 1u64..=1_000u64,
    ) {
        let reg1_sk = SigningKey::from_bytes(&reg1_seed);
        let reg2_sk = SigningKey::from_bytes(&distinct_seed(reg1_seed, 1));
        prop_assume!(reg1_sk.verifying_key() != reg2_sk.verifying_key());
        let world_sk = SigningKey::from_bytes(&world_seed);
        let world_id = world_sk.verifying_key().to_bytes();

        let seq2 = seq1 + seq_gap;
        let t_low = t_high - back;

        // seq1 has issued_at = t_high, seq2 has issued_at = t_low < t_high (regression).
        let e1 = make_entry(&world_sk, "harbor", t_high, t_high + 3_600, seq1, t_high, 1);
        let e2 = make_entry(&world_sk, "harbor", t_low, t_low + 3_600, seq2, t_high + 10, 1);
        // Conflicting second announcement at same seq1 with different name.
        let e1_alt = make_entry(&world_sk, "harbor-alt", t_high, t_high + 3_600, seq1, t_high, 2);
        prop_assert!(e1.is_some() && e2.is_some() && e1_alt.is_some());
        if let (Some(a), Some(b), Some(alt)) = (e1, e2, e1_alt) {
            let l1 = sign_list(&reg1_sk, "p1", 1, t_high, vec![a], Vec::new());
            let l2 = sign_list(&reg2_sk, "p2", 1, t_high + 10, vec![b], Vec::new());
            let l2_alt = sign_list(&reg2_sk, "p2", 2, t_high + 20, vec![alt], Vec::new());
            prop_assert!(l1.is_some() && l2.is_some() && l2_alt.is_some());
            if let (Some(x), Some(y), Some(z)) = (l1, l2, l2_alt) {
                let lists = [x, y, z];
                if let Ok(sl) = SignalLists::verified(&lists) {
                    let cont = sl.continuity(&world_id);
                    prop_assert_eq!(cont.links.len(), 2);
                    prop_assert_eq!(cont.links[0].seq, seq1);
                    prop_assert_eq!(cont.links[1].seq, seq2);
                    prop_assert_eq!(cont.regressions, vec![seq2]);
                    prop_assert_eq!(cont.conflicting_seqs, vec![seq1]);
                    prop_assert_eq!(cont.span_seconds(), back);
                    prop_assert_eq!(cont.latest().map(|l| l.seq), Some(seq2));
                }
            }
        }
    }

    #[test]
    fn prop_world_signals_contested_iff_curated_and_delisted(
        reg1_seed in any::<[u8; 32]>(),
        world_seed in any::<[u8; 32]>(),
        t0 in 1_700_000_000u64..=1_800_000_000u64,
    ) {
        let reg1_sk = SigningKey::from_bytes(&reg1_seed);
        let reg2_sk = SigningKey::from_bytes(&distinct_seed(reg1_seed, 1));
        prop_assume!(reg1_sk.verifying_key() != reg2_sk.verifying_key());
        let world_sk = SigningKey::from_bytes(&world_seed);
        let world_id = world_sk.verifying_key().to_bytes();

        let expires_at = t0 + 3_600;
        let e = make_entry(&world_sk, "harbor", t0, expires_at, 1, t0, 1);
        prop_assert!(e.is_some());
        if let Some(entry) = e {
            let tomb = Tombstone {
                world_id,
                removed_at: t0 + 10,
                reason: String::from("spam"),
                registry_seq: 1,
            };
            let l1 = sign_list(&reg1_sk, "p1", 1, t0, vec![entry], Vec::new());
            let l2_delist = sign_list(&reg2_sk, "p2", 1, t0 + 10, Vec::new(), vec![tomb]);
            let l2_empty = sign_list(&reg2_sk, "p2", 1, t0 + 10, Vec::new(), Vec::new());
            prop_assert!(l1.is_some() && l2_delist.is_some() && l2_empty.is_some());
            if let (Some(a), Some(b), Some(c)) = (l1, l2_delist, l2_empty) {
                let contested_lists = [a.clone(), b];
                if let Ok(sl) = SignalLists::verified(&contested_lists) {
                    prop_assert!(sl.signals(&world_id, t0 + 20).contested);
                    // Once expired, curators is empty so contested becomes false.
                    prop_assert!(!sl.signals(&world_id, expires_at).contested);
                }

                let uncontested_lists = [a, c];
                if let Ok(sl) = SignalLists::verified(&uncontested_lists) {
                    prop_assert!(!sl.signals(&world_id, t0 + 20).contested);
                }
            }
        }
    }
}

fn sign_list(
    reg_sk: &SigningKey,
    policy: &str,
    seq: u64,
    published_at: u64,
    mut entries: Vec<RegistryEntry>,
    mut tombstones: Vec<Tombstone>,
) -> Option<SignedRegistryList> {
    entries.sort_by_key(|e| e.announcement.announcement.world_id);
    tombstones.sort_by_key(|t| t.world_id);
    let list = RegistryList {
        registry_key: reg_sk.verifying_key().to_bytes(),
        policy: policy.to_owned(),
        seq,
        published_at,
        entries,
        tombstones,
    };
    let body = list.encode_body().ok()?;
    let signature = reg_sk.sign(&body).to_bytes();
    Some(SignedRegistryList { list, signature })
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
                prop_assert!(matches!(h.current(), Some(HistoryState::Listed { .. })));
            } else {
                prop_assert!(matches!(h.current(), Some(HistoryState::Delisted { .. })));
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
