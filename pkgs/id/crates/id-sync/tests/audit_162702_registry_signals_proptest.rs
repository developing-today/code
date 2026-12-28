//! Property-based tests for `id_sync::registry_signals` curator inclusion,
//! tombstone history, continuity tracking, and anti-gaming invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{Registry, SignedRegistryList};
use id_sync::registry_signals::{HistoryState, SignalLists};
use proptest::prelude::*;

const BASE_TIME: u64 = 1_763_500_000;

fn make_announcement(
    world_key: &SigningKey,
    seq: u64,
    issued_at: u64,
    expires_at: u64,
    name: &str,
    description: &str,
    tags: &[String],
) -> SignedAnnouncement {
    SignedAnnouncement::sign(
        world_key,
        Announcement {
            world_id: world_key.verifying_key().to_bytes(),
            name: name.to_owned(),
            description: description.to_owned(),
            subject: Subject::Endpoint {
                node_id: [8_u8; 32],
                relay: None,
            },
            occupancy: Occupancy::HasRoom,
            tags: tags.to_vec(),
            visibility: Visibility::Listed,
            issued_at,
            expires_at,
            seq,
            facts_hash: None,
        },
    )
    .unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn signals_are_order_invariant_and_respect_expiry_boundary(
        world_seed in any::<[u8; 32]>(),
        reg_a_seed in any::<[u8; 32]>(),
        reg_b_seed in any::<[u8; 32]>(),
        seq_1 in 1_u64..100_u64,
        seq_gap in 1_u64..100_u64,
        lifetime in 600_u64..86_400_u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let reg_a_key = SigningKey::from_bytes(&reg_a_seed);
        let reg_b_key = SigningKey::from_bytes(&reg_b_seed);
        prop_assume!(reg_a_key.verifying_key() != reg_b_key.verifying_key());

        let seq_2 = seq_1 + seq_gap;
        let issued_1 = BASE_TIME - 300;
        let issued_2 = BASE_TIME - 100;
        let expires = BASE_TIME + lifetime;

        let ann_1 = make_announcement(&world_key, seq_1, issued_1, expires, "w", "d", &[]);
        let ann_2 = make_announcement(&world_key, seq_2, issued_2, expires, "w", "d", &[]);

        let mut reg_a = Registry::new(reg_a_key, "policy a").unwrap();
        reg_a.include(ann_1.clone(), BASE_TIME - 250).unwrap();
        let a_s1 = reg_a.publish(BASE_TIME - 240).unwrap();
        let a_s1_repub = reg_a.publish(BASE_TIME - 230).unwrap();

        let mut reg_b = Registry::new(reg_b_key, "policy b").unwrap();
        reg_b.include(ann_2, BASE_TIME - 90).unwrap();
        let b_s1 = reg_b.publish(BASE_TIME - 80).unwrap();

        let forward = vec![a_s1.clone(), a_s1_repub.clone(), b_s1.clone()];
        let reversed = vec![b_s1, a_s1_repub, a_s1];

        let sig_fwd = SignalLists::verified(&forward).unwrap().signals(&world_id, BASE_TIME);
        let sig_rev = SignalLists::verified(&reversed).unwrap().signals(&world_id, BASE_TIME);
        prop_assert_eq!(&sig_fwd, &sig_rev);
        prop_assert_eq!(sig_fwd.curators.len(), 2);
        prop_assert!(!sig_fwd.contested);
        prop_assert_eq!(sig_fwd.continuity.links.len(), 2);
        prop_assert_eq!(sig_fwd.continuity.span_seconds(), issued_2 - issued_1);
        prop_assert_eq!(sig_fwd.continuity.latest().map(|l| l.seq), Some(seq_2));

        // Exactly at expires_at, both curator inclusions become void.
        let at_expiry = SignalLists::verified(&forward).unwrap().curators(&world_id, expires);
        prop_assert!(at_expiry.is_empty());
        let before_expiry = SignalLists::verified(&forward).unwrap().curators(&world_id, expires - 1);
        prop_assert_eq!(before_expiry.len(), 2);
    }

    #[test]
    fn delist_relist_and_contested_invariants_hold(
        world_seed in any::<[u8; 32]>(),
        reg_a_seed in any::<[u8; 32]>(),
        reg_b_seed in any::<[u8; 32]>(),
        reason in "[a-zA-Z0-9 _-]{1,40}",
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let reg_a_key = SigningKey::from_bytes(&reg_a_seed);
        let reg_b_key = SigningKey::from_bytes(&reg_b_seed);
        prop_assume!(reg_a_key.verifying_key() != reg_b_key.verifying_key());

        let ann_1 = make_announcement(&world_key, 1, BASE_TIME - 400, BASE_TIME + 3_600, "w", "d", &[]);
        let ann_2 = make_announcement(&world_key, 2, BASE_TIME - 200, BASE_TIME + 3_600, "w", "d", &[]);

        // Registry A: include -> delist (not relisted yet).
        let mut reg_a = Registry::new(reg_a_key, "policy a").unwrap();
        reg_a.include(ann_1.clone(), BASE_TIME - 390).unwrap();
        let a1 = reg_a.publish(BASE_TIME - 380).unwrap();
        reg_a.delist(world_id, &reason, BASE_TIME - 300).unwrap();
        let a2 = reg_a.publish(BASE_TIME - 290).unwrap();

        // Registry B: includes the world -> contested when combined with A's delist.
        let mut reg_b = Registry::new(reg_b_key, "policy b").unwrap();
        reg_b.include(ann_1, BASE_TIME - 350).unwrap();
        let b1 = reg_b.publish(BASE_TIME - 340).unwrap();

        let contested_lists = vec![a1.clone(), a2.clone(), b1.clone()];
        let contested_sig = SignalLists::verified(&contested_lists)
            .unwrap()
            .signals(&world_id, BASE_TIME);
        prop_assert!(contested_sig.contested);
        prop_assert_eq!(contested_sig.curators.len(), 1);
        let hist_a = contested_sig
            .history
            .iter()
            .find(|h| h.registry_key == a1.list.registry_key)
            .unwrap();
        prop_assert!(!hist_a.relisted());
        prop_assert!(matches!(hist_a.current(), Some(HistoryState::Delisted { .. })), "expected Delisted history state");

        // Registry A relists -> no longer contested, and relisted() becomes true.
        reg_a.include(ann_2, BASE_TIME - 190).unwrap();
        let a3 = reg_a.publish(BASE_TIME - 180).unwrap();
        let relisted_lists = vec![a1, a2, a3, b1];
        let relisted_sig = SignalLists::verified(&relisted_lists)
            .unwrap()
            .signals(&world_id, BASE_TIME);
        prop_assert!(!relisted_sig.contested);
        prop_assert_eq!(relisted_sig.curators.len(), 2);
        let hist_a_after = relisted_sig
            .history
            .iter()
            .find(|h| h.registry_key == relisted_lists[0].list.registry_key)
            .unwrap();
        prop_assert!(hist_a_after.relisted());
        prop_assert!(matches!(hist_a_after.current(), Some(HistoryState::Listed { .. })), "expected Listed history state after relist");
    }

    #[test]
    fn text_changes_do_not_affect_signals_and_contradictions_are_caught(
        world_seed in any::<[u8; 32]>(),
        reg_a_seed in any::<[u8; 32]>(),
        reg_b_seed in any::<[u8; 32]>(),
        name_a in "[a-zA-Z0-9]{1,20}",
        name_b in "[a-zA-Z0-9]{1,20}",
        desc_b in "[a-zA-Z0-9 ]{1,40}",
        seq in 1_u64..1000_u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let reg_a_key = SigningKey::from_bytes(&reg_a_seed);
        let reg_b_key = SigningKey::from_bytes(&reg_b_seed);
        prop_assume!(reg_a_key.verifying_key() != reg_b_key.verifying_key());

        let ann_plain = make_announcement(
            &world_key,
            seq,
            BASE_TIME - 100,
            BASE_TIME + 3_600,
            &name_a,
            "plain",
            &["tag1".to_owned()],
        );
        let ann_boast = make_announcement(
            &world_key,
            seq,
            BASE_TIME - 100,
            BASE_TIME + 3_600,
            &name_b,
            &desc_b,
            &["trending".to_owned(), "top1".to_owned()],
        );

        let mut r1 = Registry::new(SigningKey::from_bytes(&reg_a_seed), "policy").unwrap();
        r1.include(ann_plain.clone(), BASE_TIME - 90).unwrap();
        let l1 = r1.publish(BASE_TIME - 80).unwrap();

        let mut r2 = Registry::new(SigningKey::from_bytes(&reg_a_seed), "policy").unwrap();
        r2.include(ann_boast.clone(), BASE_TIME - 90).unwrap();
        let l2 = r2.publish(BASE_TIME - 80).unwrap();

        // Identical signals regardless of announcement text/tags.
        let s1 = SignalLists::verified(&[l1.clone()]).unwrap().signals(&world_id, BASE_TIME);
        let s2 = SignalLists::verified(&[l2]).unwrap().signals(&world_id, BASE_TIME);
        prop_assert_eq!(s1, s2);

        // Two different lists signed by the same registry at the same seq must be rejected.
        let mut r_fork = Registry::new(SigningKey::from_bytes(&reg_a_seed), "different policy").unwrap();
        r_fork.include(ann_plain.clone(), BASE_TIME - 90).unwrap();
        let l_fork: SignedRegistryList = r_fork.publish(BASE_TIME - 80).unwrap();
        prop_assert!(SignalLists::verified(&[l1.clone(), l_fork]).is_err());

        // Two registries holding different announcements at the same world seq flag conflicting_seqs.
        if ann_plain != ann_boast {
            let mut rb = Registry::new(reg_b_key, "policy b").unwrap();
            rb.include(ann_boast, BASE_TIME - 90).unwrap();
            let lb = rb.publish(BASE_TIME - 80).unwrap();
            let cont = SignalLists::verified(&[l1, lb]).unwrap().continuity(&world_id);
            prop_assert_eq!(cont.conflicting_seqs, vec![seq]);
        }
    }

    #[test]
    fn clock_regressions_are_flagged_in_continuity(
        world_seed in any::<[u8; 32]>(),
        reg_seed in any::<[u8; 32]>(),
        t_first in (BASE_TIME - 500)..(BASE_TIME - 100),
        backstep in 1_u64..200_u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let reg_key = SigningKey::from_bytes(&reg_seed);

        let ann_1 = make_announcement(&world_key, 1, t_first, BASE_TIME + 3_600, "w", "d", &[]);
        let ann_2 = make_announcement(&world_key, 2, t_first - backstep, BASE_TIME + 3_600, "w", "d", &[]);

        let mut reg = Registry::new(reg_key, "policy").unwrap();
        reg.include(ann_1, BASE_TIME - 90).unwrap();
        let l1 = reg.publish(BASE_TIME - 80).unwrap();
        reg.include(ann_2, BASE_TIME - 70).unwrap();
        let l2 = reg.publish(BASE_TIME - 60).unwrap();

        let cont = SignalLists::verified(&[l1, l2]).unwrap().continuity(&world_id);
        prop_assert_eq!(cont.links.len(), 2);
        prop_assert_eq!(&cont.regressions, &vec![2]);
        prop_assert_eq!(cont.span_seconds(), backstep);
    }
}
