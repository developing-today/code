#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_sync::registry_query`.
//!
//! Verifies union-of-worlds highest-seq selection, opinion-free `(name, world_id)`
//! ordering, tombstone-is-opinion-not-veto attribution, occupancy filtering,
//! `RowFreshness` age calculations, and `staleness_bound` / `list_freshness` /
//! `fresh_search` stale-list refusal invariants.

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::registry::Registry;
use id_sync::registry_query::{
    Standing, attributed_search, fresh_search, list_freshness, staleness_bound,
};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_763_500_000;

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop::sample::select(vec![Occupancy::HasRoom, Occupancy::NearFull, Occupancy::Full])
}

fn make_announcement(
    seed: u8,
    name: &str,
    seq: u64,
    occupancy: Occupancy,
    issued_at: u64,
    expires_at: u64,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&[seed; 32]);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: name.to_owned(),
            description: format!("{name} description"),
            subject: Subject::Endpoint {
                node_id: [seed; 32],
                relay: None,
            },
            occupancy,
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

fn make_registry(seed: u8) -> Registry {
    Registry::new(SigningKey::from_bytes(&[seed; 32]), "test registry").unwrap()
}

fn key_bytes(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

proptest! {
    #[test]
    fn attributed_search_union_highest_seq_and_ordering_invariants(
        seq_a in 1_u64..=100,
        seq_b in 1_u64..=100,
        occ_a in arb_occupancy(),
        occ_b in arb_occupancy(),
        name_shared in "[a-z]{3,10}",
        name_only_a in "[a-z]{3,10}",
        name_only_b in "[a-z]{3,10}",
    ) {
        let mut reg_a = make_registry(1);
        let mut reg_b = make_registry(2);

        // Shared world (seed 10) listed by both registries with possibly different seqs.
        reg_a
            .include(
                make_announcement(10, &name_shared, seq_a, occ_a, BASE_NOW - 100, BASE_NOW + 3_600),
                BASE_NOW - 50,
            )
            .unwrap();
        reg_b
            .include(
                make_announcement(10, &name_shared, seq_b, occ_b, BASE_NOW - 90, BASE_NOW + 3_600),
                BASE_NOW - 40,
            )
            .unwrap();

        // Exclusive worlds (seed 11 on A, seed 12 on B).
        reg_a
            .include(
                make_announcement(11, &name_only_a, 1, occ_a, BASE_NOW - 80, BASE_NOW + 3_600),
                BASE_NOW - 30,
            )
            .unwrap();
        reg_b
            .include(
                make_announcement(12, &name_only_b, 1, occ_b, BASE_NOW - 70, BASE_NOW + 3_600),
                BASE_NOW - 20,
            )
            .unwrap();

        let lists = vec![
            reg_a.publish(BASE_NOW - 10).unwrap(),
            reg_b.publish(BASE_NOW - 10).unwrap(),
        ];
        let rows = attributed_search(&lists, "", None, BASE_NOW);
        prop_assert_eq!(rows.len(), 3);

        // Fixed opinion-free ordering: by (name, world_id).
        for pair in rows.windows(2) {
            let left = &pair[0].shown.announcement.announcement;
            let right = &pair[1].shown.announcement.announcement;
            prop_assert!((&left.name, left.world_id) < (&right.name, right.world_id));
        }

        // Shared world shows max(seq_a, seq_b) and attributes both registries in order.
        let shared_id = key_bytes(10);
        let shared_row = rows
            .iter()
            .find(|row| row.shown.announcement.announcement.world_id == shared_id)
            .unwrap();
        prop_assert_eq!(
            shared_row.shown.announcement.announcement.seq,
            seq_a.max(seq_b)
        );
        prop_assert_eq!(shared_row.attribution.len(), 2);
        prop_assert_eq!(shared_row.attribution[0].0, key_bytes(1));
        prop_assert_eq!(shared_row.attribution[1].0, key_bytes(2));
        prop_assert_eq!(shared_row.listed_by(), vec![key_bytes(1), key_bytes(2)]);

        // Occupancy filter returns only rows whose shown announcement matches.
        let filtered = attributed_search(&lists, "", Some(occ_a), BASE_NOW);
        for row in &filtered {
            prop_assert_eq!(row.shown.announcement.announcement.occupancy, occ_a);
        }
    }

    #[test]
    fn delisted_tombstone_is_opinion_never_veto(
        reason in "[a-z0-9 ]{1,32}",
        seq in 1_u64..=50,
    ) {
        let mut reg_a = make_registry(3);
        let mut reg_b = make_registry(4);

        let ann = make_announcement(20, "harbor", seq, Occupancy::HasRoom, BASE_NOW - 100, BASE_NOW + 3_600);
        reg_a.include(ann.clone(), BASE_NOW - 50).unwrap();
        reg_b.include(ann, BASE_NOW - 50).unwrap();
        reg_b.delist(key_bytes(20), &reason, BASE_NOW - 20).unwrap();

        let lists = vec![
            reg_a.publish(BASE_NOW - 10).unwrap(),
            reg_b.publish(BASE_NOW - 10).unwrap(),
        ];

        // World still stands because reg_a lists it live; reg_b shows Delisted.
        let rows = attributed_search(&lists, "", None, BASE_NOW);
        prop_assert_eq!(rows.len(), 1);
        prop_assert_eq!(rows[0].listed_by(), vec![key_bytes(3)]);
        prop_assert!(matches!(rows[0].attribution[0].1, Standing::Listed { .. }), "expected Listed");
        match &rows[0].attribution[1].1 {
            Standing::Delisted {
                reason: shown_reason,
                ..
            } => prop_assert_eq!(shown_reason, &reason),
            other => prop_assert!(false, "expected Standing::Delisted, got {other:?}"),
        }

        // Querying only reg_b returns 0 rows because no queried registry lists it live.
        let only_b = attributed_search(&lists[1..], "", None, BASE_NOW);
        prop_assert!(only_b.is_empty());
    }

    #[test]
    fn row_freshness_and_staleness_bound_and_fresh_search_invariants(
        lifetime in 60_u64..=3_600,
        copy_age_fresh in 0_u64..=60,
        extra_stale in 1_u64..=1_000,
        query_offset in 0_u64..=500,
    ) {
        // Empty registry list has staleness_bound == MAX_LIFETIME_SECONDS.
        let empty_reg = make_registry(5);
        let empty_list = empty_reg.publish(BASE_NOW).unwrap();
        prop_assert_eq!(staleness_bound(&empty_list.list), MAX_LIFETIME_SECONDS);

        let mut fresh_reg = make_registry(6);
        let mut stale_reg = make_registry(7);
        let issued_at = BASE_NOW - 10;
        let expires_at = issued_at + lifetime;

        fresh_reg
            .include(
                make_announcement(30, "freshworld", 2, Occupancy::HasRoom, issued_at, expires_at),
                BASE_NOW - 5,
            )
            .unwrap();
        stale_reg
            .include(
                make_announcement(31, "staleworld", 2, Occupancy::HasRoom, issued_at, expires_at),
                BASE_NOW - 5,
            )
            .unwrap();

        let fresh_published_at = BASE_NOW;
        let fresh_list = fresh_reg.publish(fresh_published_at).unwrap();
        let stale_published_at = BASE_NOW.saturating_sub(lifetime + extra_stale);
        let stale_list = stale_reg.publish(stale_published_at).unwrap();

        prop_assert_eq!(staleness_bound(&fresh_list.list), lifetime);
        prop_assert_eq!(staleness_bound(&stale_list.list), lifetime);

        let now = fresh_published_at + copy_age_fresh.min(lifetime);
        prop_assert!(list_freshness(&fresh_list, now).is_ok());
        let stale_err = list_freshness(&stale_list, now).unwrap_err();
        prop_assert_eq!(stale_err.bound, lifetime);
        prop_assert!(stale_err.list.copy_age > lifetime);

        let lists = vec![fresh_list, stale_list];
        let result = fresh_search(&lists, "", None, now);
        prop_assert_eq!(result.lists.len(), 1);
        prop_assert_eq!(result.refused.len(), 1);
        prop_assert_eq!(result.lists[0].registry_key, key_bytes(6));
        prop_assert_eq!(result.refused[0].list.registry_key, key_bytes(7));

        // Only the fresh list's world is returned and attributed solely to the fresh list.
        if now < expires_at {
            prop_assert_eq!(result.rows.len(), 1);
            prop_assert_eq!(result.rows[0].attribution.len(), 1);
            prop_assert_eq!(result.rows[0].attribution[0].0, key_bytes(6));

            let probe_now = issued_at.saturating_add(query_offset);
            let rf = result.rows[0].freshness(probe_now);
            prop_assert_eq!(rf.seq, 2);
            prop_assert_eq!(rf.issued_at, issued_at);
            prop_assert_eq!(rf.age, probe_now.saturating_sub(issued_at));
        }
    }
}
