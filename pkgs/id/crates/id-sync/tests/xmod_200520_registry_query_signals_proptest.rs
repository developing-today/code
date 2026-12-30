//! Additive cross-module property tests for `registry_query` and
//! `registry_signals` (Run 20261224-200520, Refs #4406, Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::Registry;
use id_sync::registry_query::{
    Standing, attributed_search, fresh_search, list_freshness, staleness_bound,
};
use id_sync::registry_signals::{HistoryState, SignalLists};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_763_500_000;

fn make_announcement(
    world_seed: u8,
    name: &str,
    seq: u64,
    issued_at: u64,
    expires_at: u64,
    occupancy: Occupancy,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&[world_seed; 32]);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: name.to_owned(),
            description: format!("{name} harbor"),
            subject: Subject::Endpoint {
                node_id: [world_seed; 32],
                relay: None,
            },
            occupancy,
            tags: vec!["sailing".to_owned()],
            visibility: Visibility::Listed,
            issued_at,
            expires_at,
            seq,
            facts_hash: None,
        },
    )
    .expect("valid test announcement")
}

fn world_key(world_seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[world_seed; 32])
        .verifying_key()
        .to_bytes()
}

fn make_registry(reg_seed: u8, policy: &str) -> Registry {
    Registry::new(SigningKey::from_bytes(&[reg_seed; 32]), policy).expect("valid test registry")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(40))]

    #[test]
    fn prop_attributed_search_and_signal_curators_agree(
        seq_a in 1u64..=50u64,
        seq_b in 1u64..=50u64,
        seq_c in 1u64..=50u64,
        include_c in any::<bool>(),
        age_offset in 0u64..=500u64,
    ) {
        let now = BASE_NOW.saturating_add(age_offset);
        let issued_at = BASE_NOW.saturating_sub(60);
        let expires_at = now.saturating_add(3_600);
        let wid = world_key(11);

        let mut reg_a = make_registry(1, "policy-a");
        let mut reg_b = make_registry(2, "policy-b");
        let mut reg_c = make_registry(3, "policy-c");

        reg_a
            .include(make_announcement(11, "harbor", seq_a, issued_at, expires_at, Occupancy::HasRoom), BASE_NOW)
            .expect("include a");
        reg_b
            .include(make_announcement(11, "harbor", seq_b, issued_at, expires_at, Occupancy::HasRoom), BASE_NOW)
            .expect("include b");
        if include_c {
            reg_c
                .include(make_announcement(11, "harbor", seq_c, issued_at, expires_at, Occupancy::HasRoom), BASE_NOW)
                .expect("include c");
        }

        let lists = vec![
            reg_a.publish(BASE_NOW).expect("pub a"),
            reg_b.publish(BASE_NOW).expect("pub b"),
            reg_c.publish(BASE_NOW).expect("pub c"),
        ];

        let rows = attributed_search(&lists, "", None, now);
        prop_assert_eq!(rows.len(), 1);

        let expected_max_seq = if include_c {
            seq_a.max(seq_b).max(seq_c)
        } else {
            seq_a.max(seq_b)
        };
        prop_assert_eq!(rows[0].shown.announcement.announcement.seq, expected_max_seq);

        let freshness = rows[0].freshness(now);
        prop_assert_eq!(freshness.seq, expected_max_seq);
        prop_assert_eq!(freshness.issued_at, issued_at);
        prop_assert_eq!(freshness.age, now.saturating_sub(issued_at));

        let listed_keys: BTreeSet<[u8; 32]> = rows[0].listed_by().into_iter().collect();
        let signals = SignalLists::verified(&lists).expect("verified lists");
        let curator_keys: BTreeSet<[u8; 32]> = signals
            .curators(&wid, now)
            .into_iter()
            .map(|c| c.registry_key)
            .collect();

        prop_assert_eq!(listed_keys, curator_keys);
        prop_assert_eq!(rows[0].attribution.len(), lists.len());
    }

    #[test]
    fn prop_fresh_search_partitions_lists_by_staleness_bound(
        lifetime_a in 120u64..=3_600u64,
        lifetime_b in 120u64..=3_600u64,
        copy_age_a in 0u64..=5_000u64,
        copy_age_b in 0u64..=5_000u64,
    ) {
        let pub_a = BASE_NOW.saturating_sub(copy_age_a);
        let pub_b = BASE_NOW.saturating_sub(copy_age_b);

        let mut reg_a = make_registry(21, "policy-fresh-a");
        let mut reg_b = make_registry(22, "policy-fresh-b");

        let ann_a = make_announcement(
            31,
            "alpha",
            1,
            pub_a,
            pub_a.saturating_add(lifetime_a),
            Occupancy::HasRoom,
        );
        let ann_b = make_announcement(
            32,
            "beta",
            1,
            pub_b,
            pub_b.saturating_add(lifetime_b),
            Occupancy::HasRoom,
        );

        reg_a.include(ann_a, pub_a).expect("include a");
        reg_b.include(ann_b, pub_b).expect("include b");

        let list_a = reg_a.publish(pub_a).expect("pub a");
        let list_b = reg_b.publish(pub_b).expect("pub b");

        let bound_a = staleness_bound(&list_a.list);
        let bound_b = staleness_bound(&list_b.list);
        prop_assert_eq!(bound_a, lifetime_a);
        prop_assert_eq!(bound_b, lifetime_b);
        prop_assert_eq!(list_freshness(&list_a, BASE_NOW).is_ok(), copy_age_a <= bound_a);
        prop_assert_eq!(list_freshness(&list_b, BASE_NOW).is_ok(), copy_age_b <= bound_b);

        let all_lists = vec![list_a, list_b];
        let result = fresh_search(&all_lists, "", None, BASE_NOW);
        prop_assert_eq!(result.lists.len() + result.refused.len(), all_lists.len());

        let refused_keys: BTreeSet<[u8; 32]> =
            result.refused.iter().map(|s| s.list.registry_key).collect();
        for row in &result.rows {
            for (rk, _) in &row.attribution {
                prop_assert!(!refused_keys.contains(rk));
            }
        }
    }

    #[test]
    fn prop_delist_contest_and_relist_signals_agree_with_standing(
        relist_b in any::<bool>(),
        seq_initial in 1u64..=10u64,
        seq_relist in 11u64..=20u64,
    ) {
        let wid = world_key(41);
        let t0 = BASE_NOW.saturating_sub(300);
        let t1 = BASE_NOW.saturating_sub(200);
        let t2 = BASE_NOW.saturating_sub(100);
        let exp = BASE_NOW.saturating_add(3_600);

        let mut reg_a = make_registry(51, "curator-a");
        let mut reg_b = make_registry(52, "curator-b");

        let ann1 = make_announcement(41, "cove", seq_initial, t0, exp, Occupancy::HasRoom);
        reg_a.include(ann1.clone(), t0).expect("a include");
        let a_snap = reg_a.publish(t0).expect("a pub");

        reg_b.include(ann1, t0).expect("b include");
        let b_snap0 = reg_b.publish(t0).expect("b pub0");

        reg_b.delist(wid, "offline", t1).expect("b delist");
        let b_snap1 = reg_b.publish(t1).expect("b pub1");

        let mut snapshots = vec![a_snap.clone(), b_snap0, b_snap1.clone()];
        let latest_b = if relist_b {
            let ann2 = make_announcement(41, "cove", seq_relist, t2, exp, Occupancy::HasRoom);
            reg_b.include(ann2, t2).expect("b relist");
            let b_snap2 = reg_b.publish(t2).expect("b pub2");
            snapshots.push(b_snap2.clone());
            b_snap2
        } else {
            b_snap1
        };

        // Attributed search over newest snapshots
        let newest = vec![a_snap, latest_b];
        let rows = attributed_search(&newest, "", None, BASE_NOW);
        prop_assert_eq!(rows.len(), 1);
        let b_standing = &rows[0].attribution[1].1;
        if relist_b {
            prop_assert!(matches!(b_standing, Standing::Listed { seq, .. } if *seq == seq_relist), "expected Standing::Listed");
        } else {
            prop_assert!(matches!(b_standing, Standing::Delisted { reason, .. } if reason == "offline"), "expected Standing::Delisted");
        }

        // Cross-check with SignalLists over full history
        let signal_lists = SignalLists::verified(&snapshots).expect("verified snapshots");
        let ws = signal_lists.signals(&wid, BASE_NOW);
        prop_assert_eq!(ws.contested, !relist_b);

        let b_key = reg_b.registry_key();
        let b_hist = ws
            .history
            .iter()
            .find(|h| h.registry_key == b_key)
            .expect("registry b history");
        prop_assert_eq!(b_hist.relisted(), relist_b);
        if relist_b {
            prop_assert!(matches!(b_hist.current(), Some(HistoryState::Listed { .. })), "expected Some");
        } else {
            prop_assert!(matches!(b_hist.current(), Some(HistoryState::Delisted { .. })), "expected Some");
        }
    }

    #[test]
    fn prop_continuity_tracks_monotonic_links_and_clock_regressions(
        t1 in 1_763_499_000u64..=1_763_499_500u64,
        t2 in 1_763_498_500u64..=1_763_499_800u64,
        t3 in 1_763_498_500u64..=1_763_499_900u64,
    ) {
        let wid = world_key(61);
        let exp = BASE_NOW.saturating_add(3_600);

        let mut reg = make_registry(71, "timeline");
        reg.include(make_announcement(61, "reef", 1, t1, exp, Occupancy::HasRoom), BASE_NOW - 30)
            .expect("inc 1");
        let s1 = reg.publish(BASE_NOW - 30).expect("pub 1");

        reg.include(make_announcement(61, "reef", 2, t2, exp, Occupancy::HasRoom), BASE_NOW - 20)
            .expect("inc 2");
        let s2 = reg.publish(BASE_NOW - 20).expect("pub 2");

        reg.include(make_announcement(61, "reef", 3, t3, exp, Occupancy::HasRoom), BASE_NOW - 10)
            .expect("inc 3");
        let s3 = reg.publish(BASE_NOW - 10).expect("pub 3");

        let lists = vec![s1, s2, s3];
        let sl = SignalLists::verified(&lists).expect("verified");
        let cont = sl.continuity(&wid);

        prop_assert_eq!(cont.links.len(), 3);
        prop_assert!(cont.conflicting_seqs.is_empty());
        prop_assert_eq!(cont.latest().map(|l| l.seq), Some(3));

        let min_t = t1.min(t2).min(t3);
        let max_t = t1.max(t2).max(t3);
        prop_assert_eq!(cont.span_seconds(), max_t - min_t);

        let mut expected_regs = Vec::new();
        if t2 < t1 {
            expected_regs.push(2);
        }
        if t3 < t2 {
            expected_regs.push(3);
        }
        prop_assert_eq!(cont.regressions, expected_regs);
    }
}
