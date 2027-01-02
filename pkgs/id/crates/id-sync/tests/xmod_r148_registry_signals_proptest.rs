//! Property-based tests for `id_sync::registry_signals` (#18466, #10712, #4406).
//!
//! Run 148 (`gemini-id-sync-audit-r148`) producer-authored test suite.

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{Registry, SignedRegistryList};
use id_sync::registry_signals::{HistoryState, SignalLists};
use proptest::prelude::*;

const BASE_TIME: u64 = 1_763_500_000;

fn key_from_byte(byte: u8) -> SigningKey {
    SigningKey::from_bytes(&[byte; 32])
}

fn world_id_from_byte(byte: u8) -> [u8; 32] {
    key_from_byte(byte).verifying_key().to_bytes()
}

fn make_announcement(
    world_byte: u8,
    seq: u64,
    issued_at: u64,
    expires_at: u64,
    description: &str,
) -> Result<SignedAnnouncement, anyhow::Error> {
    let key = key_from_byte(world_byte);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: "Harbor".to_owned(),
            description: description.to_owned(),
            subject: Subject::Endpoint {
                node_id: [8; 32],
                relay: None,
            },
            occupancy: Occupancy::HasRoom,
            tags: vec!["sailing".to_owned()],
            visibility: Visibility::Listed,
            issued_at,
            expires_at,
            seq,
            facts_hash: None,
        },
    )
}

fn resign_list(
    mut list: SignedRegistryList,
    reg_byte: u8,
) -> Result<SignedRegistryList, anyhow::Error> {
    let signing = key_from_byte(reg_byte);
    let body = list.list.encode_body()?;
    list.signature = signing.sign(&body).to_bytes();
    Ok(list)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn proptest_curators_order_dedup_and_expiry_invariants(
        reg_a_byte in any::<u8>(),
        reg_delta in 1u8..=255u8,
        world_byte in any::<u8>(),
        seq_a in 1u64..1_000u64,
        seq_b in 1u64..1_000u64,
        // A's second publication happens after a generated delay of up to
        // 499 seconds, so keep the announcement live through that point.
        ttl in 600u64..10_000u64,
        republish_delay in 1u64..500u64,
    ) {
        let reg_b_byte = reg_a_byte.wrapping_add(reg_delta);
        let world_id = world_id_from_byte(world_byte);
        let issued_at = BASE_TIME;
        let expires_at = issued_at.saturating_add(ttl);

        let Ok(mut reg_a) = Registry::new(key_from_byte(reg_a_byte), "policy-a") else {
            prop_assert!(false, "Registry::new for reg_a must succeed");
            return Ok(());
        };
        let Ok(mut reg_b) = Registry::new(key_from_byte(reg_b_byte), "policy-b") else {
            prop_assert!(false, "Registry::new for reg_b must succeed");
            return Ok(());
        };

        let Ok(ann_a) = make_announcement(world_byte, seq_a, issued_at, expires_at, "world a") else {
            prop_assert!(false, "signing ann_a must succeed");
            return Ok(());
        };
        let Ok(ann_b) = make_announcement(world_byte, seq_b, issued_at, expires_at, "world b") else {
            prop_assert!(false, "signing ann_b must succeed");
            return Ok(());
        };

        let Ok(_) = reg_a.include(ann_a, issued_at.saturating_add(1)) else {
            prop_assert!(false, "reg_a.include must succeed");
            return Ok(());
        };
        let pub_a_first_at = issued_at.saturating_add(10);
        let pub_a_second_at = pub_a_first_at.saturating_add(republish_delay);
        let Ok(list_a_1) = reg_a.publish(pub_a_first_at) else {
            prop_assert!(false, "reg_a first publish must succeed");
            return Ok(());
        };
        let Ok(list_a_2) = reg_a.publish(pub_a_second_at) else {
            prop_assert!(false, "reg_a second publish must succeed");
            return Ok(());
        };

        let Ok(_) = reg_b.include(ann_b, issued_at.saturating_add(2)) else {
            prop_assert!(false, "reg_b.include must succeed");
            return Ok(());
        };
        let Ok(list_b) = reg_b.publish(issued_at.saturating_add(15)) else {
            prop_assert!(false, "reg_b.publish must succeed");
            return Ok(());
        };

        let forward = vec![list_a_1.clone(), list_a_2.clone(), list_b.clone()];
        let reversed = vec![list_b, list_a_2, list_a_1];

        let Ok(sig_fwd) = SignalLists::verified(&forward) else {
            prop_assert!(false, "SignalLists::verified on forward lists must succeed");
            return Ok(());
        };
        let Ok(sig_rev) = SignalLists::verified(&reversed) else {
            prop_assert!(false, "SignalLists::verified on reversed lists must succeed");
            return Ok(());
        };

        let curators = sig_fwd.curators(&world_id, issued_at.saturating_add(20));
        prop_assert_eq!(curators.len(), 2);
        prop_assert!(curators[0].registry_key < curators[1].registry_key);

        // Identical-state republication at same seq keeps the latest published_at.
        let key_a = key_from_byte(reg_a_byte).verifying_key().to_bytes();
        let found_a = curators.iter().find(|c| c.registry_key == key_a);
        prop_assert!(found_a.is_some());
        if let Some(inc_a) = found_a {
            prop_assert_eq!(inc_a.published_at, pub_a_second_at);
        }

        // At or past expires_at, no curator includes the expired announcement.
        prop_assert!(sig_fwd.curators(&world_id, expires_at).is_empty());

        // Curators and history are invariant to input list ordering.
        prop_assert_eq!(
            sig_fwd.curators(&world_id, issued_at.saturating_add(20)),
            sig_rev.curators(&world_id, issued_at.saturating_add(20))
        );
        prop_assert_eq!(sig_fwd.history(&world_id), sig_rev.history(&world_id));
    }

    #[test]
    fn proptest_history_relisted_contested_and_fork_rejection(
        reg_a_byte in any::<u8>(),
        reg_delta in 1u8..=255u8,
        world_byte in any::<u8>(),
        seq1 in 1u64..500u64,
        seq_step in 1u64..500u64,
    ) {
        let reg_b_byte = reg_a_byte.wrapping_add(reg_delta);
        let world_id = world_id_from_byte(world_byte);
        let issued_at = BASE_TIME;
        let expires_at = issued_at.saturating_add(3_600);

        let Ok(mut reg_a) = Registry::new(key_from_byte(reg_a_byte), "curated-a") else {
            prop_assert!(false, "Registry::new reg_a must succeed");
            return Ok(());
        };
        let Ok(mut reg_b) = Registry::new(key_from_byte(reg_b_byte), "curated-b") else {
            prop_assert!(false, "Registry::new reg_b must succeed");
            return Ok(());
        };

        let Ok(a1) = make_announcement(world_byte, seq1, issued_at, expires_at, "v1") else {
            prop_assert!(false, "signing a1 must succeed");
            return Ok(());
        };
        let Ok(a2) = make_announcement(
            world_byte,
            seq1.saturating_add(seq_step),
            issued_at.saturating_add(100),
            expires_at,
            "v2",
        ) else {
            prop_assert!(false, "signing a2 must succeed");
            return Ok(());
        };

        // Registry A: list -> delist -> relist.
        let Ok(_) = reg_a.include(a1.clone(), issued_at.saturating_add(10)) else {
            prop_assert!(false, "reg_a include 1 must succeed");
            return Ok(());
        };
        let Ok(sa1) = reg_a.publish(issued_at.saturating_add(20)) else {
            prop_assert!(false, "reg_a publish 1 must succeed");
            return Ok(());
        };
        let Ok(_) = reg_a.delist(world_id, "temporary pause", issued_at.saturating_add(30)) else {
            prop_assert!(false, "reg_a delist must succeed");
            return Ok(());
        };
        let Ok(sa2) = reg_a.publish(issued_at.saturating_add(40)) else {
            prop_assert!(false, "reg_a publish 2 must succeed");
            return Ok(());
        };
        let Ok(_) = reg_a.include(a2, issued_at.saturating_add(110)) else {
            prop_assert!(false, "reg_a relist must succeed");
            return Ok(());
        };
        let Ok(sa3) = reg_a.publish(issued_at.saturating_add(120)) else {
            prop_assert!(false, "reg_a publish 3 must succeed");
            return Ok(());
        };

        // Registry B: list -> delist.
        let Ok(_) = reg_b.include(a1, issued_at.saturating_add(15)) else {
            prop_assert!(false, "reg_b include must succeed");
            return Ok(());
        };
        let Ok(sb1) = reg_b.publish(issued_at.saturating_add(25)) else {
            prop_assert!(false, "reg_b publish 1 must succeed");
            return Ok(());
        };
        let Ok(_) = reg_b.delist(world_id, "off-topic", issued_at.saturating_add(35)) else {
            prop_assert!(false, "reg_b delist must succeed");
            return Ok(());
        };
        let Ok(sb2) = reg_b.publish(issued_at.saturating_add(45)) else {
            prop_assert!(false, "reg_b publish 2 must succeed");
            return Ok(());
        };

        let lists = vec![sa1.clone(), sa2, sa3, sb1, sb2];
        let Ok(signals) = SignalLists::verified(&lists) else {
            prop_assert!(false, "SignalLists::verified must succeed");
            return Ok(());
        };

        let world_sig = signals.signals(&world_id, issued_at.saturating_add(200));
        prop_assert!(world_sig.contested);
        prop_assert_eq!(world_sig.curators.len(), 1);
        prop_assert_eq!(world_sig.history.len(), 2);

        let key_a = key_from_byte(reg_a_byte).verifying_key().to_bytes();
        let key_b = key_from_byte(reg_b_byte).verifying_key().to_bytes();
        if let Some(hist_a) = world_sig.history.iter().find(|h| h.registry_key == key_a) {
            prop_assert!(hist_a.relisted());
            prop_assert!(matches!(hist_a.current(), Some(HistoryState::Listed { .. })), "expected Some");
        } else {
            prop_assert!(false, "registry A history must be present");
        }
        if let Some(hist_b) = world_sig.history.iter().find(|h| h.registry_key == key_b) {
            prop_assert!(!hist_b.relisted());
            prop_assert!(matches!(hist_b.current(), Some(HistoryState::Delisted { .. })), "expected Some");
        } else {
            prop_assert!(false, "registry B history must be present");
        }

        // Contradictory state at the same registry seq must be rejected by SignalLists::verified.
        let mut forked = sa1.clone();
        forked.list.policy = "forked-policy".to_owned();
        let Ok(forked_signed) = resign_list(forked, reg_a_byte) else {
            prop_assert!(false, "resigning forked list must succeed");
            return Ok(());
        };
        let fork_lists = vec![sa1, forked_signed];
        prop_assert!(SignalLists::verified(&fork_lists).is_err());
    }

    #[test]
    fn proptest_continuity_sorting_regressions_span_and_conflicts(
        world_byte in any::<u8>(),
        s1 in 1u64..100u64,
        d1 in 1u64..100u64,
        d2 in 1u64..100u64,
        t1_off in 0u64..500u64,
        t2_off in 0u64..500u64,
        t3_off in 0u64..500u64,
    ) {
        let s2 = s1.saturating_add(d1);
        let s3 = s2.saturating_add(d2);
        let t1 = BASE_TIME.saturating_add(t1_off);
        let t2 = BASE_TIME.saturating_add(t2_off);
        let t3 = BASE_TIME.saturating_add(t3_off);
        let expires_at = BASE_TIME.saturating_add(10_000);
        let world_id = world_id_from_byte(world_byte);

        let Ok(mut reg1) = Registry::new(key_from_byte(1), "r1") else {
            prop_assert!(false, "Registry::new r1 must succeed");
            return Ok(());
        };
        let Ok(mut reg2) = Registry::new(key_from_byte(2), "r2") else {
            prop_assert!(false, "Registry::new r2 must succeed");
            return Ok(());
        };

        let Ok(ann1) = make_announcement(world_byte, s1, t1, expires_at, "one") else {
            prop_assert!(false, "signing ann1 must succeed");
            return Ok(());
        };
        let Ok(ann2) = make_announcement(world_byte, s2, t2, expires_at, "two") else {
            prop_assert!(false, "signing ann2 must succeed");
            return Ok(());
        };
        let Ok(ann3) = make_announcement(world_byte, s3, t3, expires_at, "three") else {
            prop_assert!(false, "signing ann3 must succeed");
            return Ok(());
        };

        let Ok(_) = reg1.include(ann1, BASE_TIME.saturating_add(600)) else {
            prop_assert!(false, "reg1 include ann1 must succeed");
            return Ok(());
        };
        let Ok(l1) = reg1.publish(BASE_TIME.saturating_add(601)) else {
            prop_assert!(false, "reg1 publish l1 must succeed");
            return Ok(());
        };
        let Ok(_) = reg1.include(ann2, BASE_TIME.saturating_add(602)) else {
            prop_assert!(false, "reg1 include ann2 must succeed");
            return Ok(());
        };
        let Ok(l2) = reg1.publish(BASE_TIME.saturating_add(603)) else {
            prop_assert!(false, "reg1 publish l2 must succeed");
            return Ok(());
        };
        let Ok(_) = reg1.include(ann3, BASE_TIME.saturating_add(604)) else {
            prop_assert!(false, "reg1 include ann3 must succeed");
            return Ok(());
        };
        let Ok(l3) = reg1.publish(BASE_TIME.saturating_add(605)) else {
            prop_assert!(false, "reg1 publish l3 must succeed");
            return Ok(());
        };

        let lists = vec![l3.clone(), l1.clone(), l2.clone()];
        let Ok(signals) = SignalLists::verified(&lists) else {
            prop_assert!(false, "SignalLists::verified must succeed");
            return Ok(());
        };

        let cont = signals.continuity(&world_id);
        let seqs: Vec<u64> = cont.links.iter().map(|l| l.seq).collect();
        prop_assert_eq!(seqs, vec![s1, s2, s3]);
        prop_assert_eq!(cont.latest().map(|l| l.seq), Some(s3));
        prop_assert!(cont.conflicting_seqs.is_empty());

        let min_t = t1.min(t2).min(t3);
        let max_t = t1.max(t2).max(t3);
        prop_assert_eq!(cont.span_seconds(), max_t - min_t);

        let mut expected_regressions = Vec::new();
        if t2 < t1 {
            expected_regressions.push(s2);
        }
        if t3 < t2 {
            expected_regressions.push(s3);
        }
        prop_assert_eq!(cont.regressions, expected_regressions);

        // A second registry holding a conflicting signed announcement at seq s1 surfaces s1 in conflicting_seqs.
        let Ok(ann1_conflict) = make_announcement(world_byte, s1, t1, expires_at, "different-body")
        else {
            prop_assert!(false, "signing conflicting ann1 must succeed");
            return Ok(());
        };
        let Ok(_) = reg2.include(ann1_conflict, BASE_TIME.saturating_add(610)) else {
            prop_assert!(false, "reg2 include conflict must succeed");
            return Ok(());
        };
        let Ok(l_conflict) = reg2.publish(BASE_TIME.saturating_add(611)) else {
            prop_assert!(false, "reg2 publish conflict must succeed");
            return Ok(());
        };
        let with_conflict = vec![l1, l2, l3, l_conflict];
        let Ok(sig_conflict) = SignalLists::verified(&with_conflict) else {
            prop_assert!(false, "SignalLists::verified with conflicting announcement must succeed");
            return Ok(());
        };
        let cont_conflict = sig_conflict.continuity(&world_id);
        prop_assert_eq!(cont_conflict.conflicting_seqs, vec![s1]);
        prop_assert_eq!(cont_conflict.links.len(), 3);
    }
}
