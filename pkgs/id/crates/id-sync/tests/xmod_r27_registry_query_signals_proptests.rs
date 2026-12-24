#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `registry_query` and `registry_signals`.
//!
//! Covers:
//! - `staleness_bound` and `list_freshness` boundary conditions (empty list fallback,
//!   exact boundary acceptance, stale list refusal with exact `copy_age` and `bound`).
//! - `attributed_search` union/highest-`seq` arbitration, attribution ordering, and
//!   `RowFreshness::age` saturation.
//! - `fresh_search` partition of served vs refused lists.
//! - `SignalLists::verified` signature verification, identical-state deduplication,
//!   `history`/`relisted`, `continuity`/`span_seconds`/`regressions`, and `contested`.

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::registry::Registry;
use id_sync::registry_query::{
    Standing, attributed_search, fresh_search, list_freshness, staleness_bound,
};
use id_sync::registry_signals::{HistoryState, SignalLists};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_763_500_000;

fn signed_announcement(
    world_seed: u8,
    name: &str,
    seq: u64,
    issued_at: u64,
    lifetime: u64,
    occupancy: Occupancy,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&[world_seed; 32]);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: name.to_owned(),
            description: format!("world {name} seq {seq}"),
            subject: Subject::Endpoint {
                node_id: [world_seed; 32],
                relay: None,
            },
            occupancy,
            tags: vec!["tag".to_owned()],
            visibility: Visibility::Listed,
            issued_at,
            expires_at: issued_at.saturating_add(lifetime),
            seq,
            facts_hash: None,
        },
    )
    .expect("sign valid announcement")
}

fn world_id(world_seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[world_seed; 32])
        .verifying_key()
        .to_bytes()
}

fn make_registry(reg_seed: u8) -> Registry {
    Registry::new(SigningKey::from_bytes(&[reg_seed; 32]), "open policy")
        .expect("create registry")
}

proptest! {
    #[test]
    fn staleness_bound_and_list_freshness_respect_exact_boundary(
        lifetime_a in 60u64..MAX_LIFETIME_SECONDS,
        lifetime_b in 60u64..MAX_LIFETIME_SECONDS,
        age_delta in 0u64..500u64,
    ) {
        // Empty list falls back to MAX_LIFETIME_SECONDS.
        let mut empty_reg = make_registry(10);
        let empty_list = empty_reg.publish(BASE_NOW).expect("publish empty list");
        prop_assert_eq!(staleness_bound(&empty_list.list), MAX_LIFETIME_SECONDS);
        prop_assert!(list_freshness(&empty_list, BASE_NOW.saturating_add(MAX_LIFETIME_SECONDS)).is_ok());
        let stale_empty = list_freshness(
            &empty_list,
            BASE_NOW.saturating_add(MAX_LIFETIME_SECONDS).saturating_add(1),
        )
        .expect_err("empty list past MAX_LIFETIME_SECONDS must be stale");
        prop_assert_eq!(stale_empty.bound, MAX_LIFETIME_SECONDS);

        // Non-empty list uses max(expires_at - issued_at).
        let mut reg = make_registry(11);
        reg.include(
            signed_announcement(1, "Alpha", 1, BASE_NOW, lifetime_a, Occupancy::HasRoom),
            BASE_NOW,
        )
        .expect("include alpha");
        reg.include(
            signed_announcement(2, "Beta", 1, BASE_NOW, lifetime_b, Occupancy::HasRoom),
            BASE_NOW,
        )
        .expect("include beta");
        let published = reg.publish(BASE_NOW).expect("publish non-empty list");
        let expected_bound = lifetime_a.max(lifetime_b);
        prop_assert_eq!(staleness_bound(&published.list), expected_bound);

        // At exact bound, list is fresh.
        let ok = list_freshness(&published, BASE_NOW.saturating_add(expected_bound))
            .expect("list at exact staleness bound must be fresh");
        prop_assert_eq!(ok.copy_age, expected_bound);

        // Strictly past bound, list is refused with exact copy_age and bound.
        let over_age = expected_bound.saturating_add(1).saturating_add(age_delta);
        let err = list_freshness(&published, BASE_NOW.saturating_add(over_age))
            .expect_err("list past staleness bound must be refused");
        prop_assert_eq!(err.bound, expected_bound);
        prop_assert_eq!(err.list.copy_age, over_age);
    }

    #[test]
    fn attributed_search_arbitrates_highest_seq_and_fresh_search_partitions_lists(
        seq_a in 1u64..1_000u64,
        seq_b in 1u64..1_000u64,
        now_offset in 0u64..600u64,
    ) {
        let mut reg_a = make_registry(21);
        let mut reg_b = make_registry(22);
        let mut reg_stale = make_registry(23);

        reg_a
            .include(
                signed_announcement(5, "Harbor", seq_a, BASE_NOW, 3_600, Occupancy::HasRoom),
                BASE_NOW,
            )
            .expect("reg_a include");
        reg_b
            .include(
                signed_announcement(5, "Harbor", seq_b, BASE_NOW, 3_600, Occupancy::HasRoom),
                BASE_NOW,
            )
            .expect("reg_b include");
        reg_stale
            .include(
                signed_announcement(6, "OldWorld", 1, BASE_NOW - 10_000, 120, Occupancy::HasRoom),
                BASE_NOW - 10_000,
            )
            .expect("reg_stale include");

        let list_a = reg_a.publish(BASE_NOW).expect("publish a");
        let list_b = reg_b.publish(BASE_NOW).expect("publish b");
        let list_stale = reg_stale.publish(BASE_NOW - 10_000).expect("publish stale");

        let query_now = BASE_NOW.saturating_add(now_offset);
        let two_lists = vec![list_a.clone(), list_b.clone()];
        let rows = attributed_search(&two_lists, "", None, query_now);
        prop_assert_eq!(rows.len(), 1);
        let row = &rows[0];
        prop_assert_eq!(row.shown.announcement.announcement.seq, seq_a.max(seq_b));
        prop_assert_eq!(row.attribution.len(), 2);
        prop_assert_eq!(row.listed_by().len(), 2);
        prop_assert_eq!(row.freshness(query_now).age, now_offset);
        prop_assert!(matches!(row.attribution[0].1, Standing::Listed { seq, .. } if seq == seq_a), "expected Listed");
        prop_assert!(matches!(row.attribution[1].1, Standing::Listed { seq, .. } if seq == seq_b), "expected Listed");

        // fresh_search excludes stale list from served lists and rows.
        let three_lists = vec![list_a, list_stale, list_b];
        let fresh = fresh_search(&three_lists, "", None, query_now);
        prop_assert_eq!(fresh.lists.len(), 2);
        prop_assert_eq!(fresh.refused.len(), 1);
        prop_assert_eq!(fresh.lists.len() + fresh.refused.len(), three_lists.len());
        prop_assert_eq!(fresh.rows.len(), 1);
        prop_assert_eq!(fresh.rows[0].attribution.len(), 2);
    }

    #[test]
    fn registry_signals_history_continuity_and_contested_invariants(
        t1 in (BASE_NOW - 500)..(BASE_NOW - 100),
        t2 in (BASE_NOW - 500)..(BASE_NOW - 100),
        relist_flag in any::<bool>(),
    ) {
        let wid = world_id(9);
        let mut reg_a = make_registry(31);
        let mut reg_b = make_registry(32);

        // Registry A: list -> delist -> (optional relist)
        reg_a
            .include(
                signed_announcement(9, "Beacon", 1, t1, 3_600, Occupancy::HasRoom),
                BASE_NOW - 90,
            )
            .expect("a include 1");
        let a1 = reg_a.publish(BASE_NOW - 80).expect("a publish 1");

        reg_a
            .delist(wid, "policy violation", BASE_NOW - 70)
            .expect("a delist");
        let a2 = reg_a.publish(BASE_NOW - 60).expect("a publish 2");

        let mut lists = vec![a1, a2];
        if relist_flag {
            reg_a
                .include(
                    signed_announcement(9, "Beacon", 2, t2, 3_600, Occupancy::HasRoom),
                    BASE_NOW - 50,
                )
                .expect("a relist");
            let a3 = reg_a.publish(BASE_NOW - 40).expect("a publish 3");
            lists.push(a3);
        }

        // Registry B always lists the world live at seq 2 (or 3).
        reg_b
            .include(
                signed_announcement(9, "Beacon", 3, t2, 3_600, Occupancy::HasRoom),
                BASE_NOW - 30,
            )
            .expect("b include");
        let b1 = reg_b.publish(BASE_NOW - 20).expect("b publish");
        // Duplicate republish of b1 at newer published_at with same seq/state must deduplicate.
        let b1_copy = b1.clone();
        lists.push(b1);
        lists.push(b1_copy);

        let verified = SignalLists::verified(&lists).expect("verify all lists");
        let sig = verified.signals(&wid, BASE_NOW);

        // Contested iff reg_a ended in Delisted while reg_b includes it live.
        prop_assert_eq!(sig.contested, !relist_flag);

        // Check reg_a history and relisted() flag.
        let reg_a_key = SigningKey::from_bytes(&[31; 32]).verifying_key().to_bytes();
        let hist_a = sig
            .history
            .iter()
            .find(|h| h.registry_key == reg_a_key)
            .expect("history for reg_a");
        prop_assert_eq!(hist_a.relisted(), relist_flag);
        if relist_flag {
            prop_assert!(matches!(hist_a.current(), Some(HistoryState::Listed { .. })), "expected Some");
        } else {
            prop_assert!(matches!(hist_a.current(), Some(HistoryState::Delisted { .. })), "expected Some");
        }

        // Continuity invariants: strictly ascending seq, exact span_seconds, regression detection.
        let cont = &sig.continuity;
        prop_assert!(cont.links.len() >= 2);
        for pair in cont.links.windows(2) {
            prop_assert!(pair[0].seq < pair[1].seq);
        }
        let min_ts = cont.links.iter().map(|l| l.issued_at).min().unwrap();
        let max_ts = cont.links.iter().map(|l| l.issued_at).max().unwrap();
        prop_assert_eq!(cont.span_seconds(), max_ts - min_ts);
        let expected_regression = t2 < t1;
        prop_assert_eq!(!cont.regressions.is_empty(), expected_regression);
    }

    #[test]
    fn registry_signals_rejects_tampered_list_signature(
        flip_idx in 0usize..64usize,
    ) {
        let mut reg = make_registry(41);
        reg.include(
            signed_announcement(12, "Harbor", 1, BASE_NOW, 3_600, Occupancy::HasRoom),
            BASE_NOW,
        )
        .expect("include");
        let mut bad = reg.publish(BASE_NOW).expect("publish");
        bad.signature[flip_idx] ^= 0x01;
        prop_assert!(SignalLists::verified(&[bad]).is_err());
    }
}
