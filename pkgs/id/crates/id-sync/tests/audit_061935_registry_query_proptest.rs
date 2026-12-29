//! Property-based tests for `id_sync::registry_query` (Crate Audit 1A).
//!
//! Covers staleness bounds, clock-skew saturation, fresh-vs-refused list
//! partitioning, highest-sequence deduplication, and Listed/Delisted/Silent
//! standing attribution. Refs #10712.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{Registry, SignedRegistryList};
use id_sync::registry_query::{
    Standing, attributed_search, fresh_search, list_freshness, staleness_bound,
};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_763_500_000;

fn signed_world(seed: u8, name: &str, seq: u64, issued_at: u64) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&[seed; 32]);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: name.to_owned(),
            description: format!("{name} world"),
            subject: Subject::Endpoint {
                node_id: [seed; 32],
                relay: None,
            },
            occupancy: Occupancy::HasRoom,
            tags: vec!["audit".to_owned()],
            visibility: Visibility::Listed,
            issued_at,
            expires_at: issued_at.saturating_add(3_600),
            seq,
            facts_hash: None,
        },
    )
    .unwrap()
}

fn world_id(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

fn make_registry(seed: u8) -> Registry {
    Registry::new(SigningKey::from_bytes(&[seed; 32]), "audit policy").unwrap()
}

fn reg_key(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

fn publish_single_world(
    reg_seed: u8,
    world_seed: u8,
    seq: u64,
    published_at: u64,
) -> SignedRegistryList {
    let mut reg = make_registry(reg_seed);
    let ann = signed_world(world_seed, "harbor", seq, published_at.saturating_sub(30));
    reg.include(ann, published_at.saturating_sub(10)).unwrap();
    reg.publish(published_at).unwrap()
}

proptest! {
    #[test]
    fn list_freshness_respects_staleness_bound_and_clock_skew(
        published_at in 10_000u64..=BASE_NOW,
        delta in -500i64..=5_000i64,
    ) {
        let signed = publish_single_world(1, 10, 1, published_at);
        let bound = staleness_bound(&signed.list);
        let now = if delta >= 0 {
            published_at.saturating_add(u64::try_from(delta).unwrap_or(0))
        } else {
            published_at.saturating_sub(delta.unsigned_abs())
        };
        let expected_age = now.saturating_sub(published_at);

        match list_freshness(&signed, now) {
            Ok(fresh) => {
                prop_assert!(expected_age <= bound);
                prop_assert_eq!(fresh.copy_age, expected_age);
                prop_assert_eq!(fresh.published_at, published_at);
                prop_assert_eq!(fresh.registry_key, reg_key(1));
            }
            Err(stale) => {
                prop_assert!(expected_age > bound);
                prop_assert_eq!(stale.bound, bound);
                prop_assert_eq!(stale.list.copy_age, expected_age);
                prop_assert!(!stale.to_string().is_empty());
            }
        }
    }

    #[test]
    fn fresh_search_partitions_all_lists_and_excludes_stale_rows(
        stale_extra in 1u64..=10_000,
        fresh_age in 0u64..=30,
    ) {
        let fresh_list = publish_single_world(2, 20, 1, BASE_NOW.saturating_sub(fresh_age));
        let bound = staleness_bound(&fresh_list.list);
        let stale_pub = BASE_NOW.saturating_sub(bound.saturating_add(stale_extra));
        let stale_list = publish_single_world(3, 21, 1, stale_pub);

        let all = vec![fresh_list, stale_list];
        let search = fresh_search(&all, "", None, BASE_NOW);
        prop_assert_eq!(search.lists.len() + search.refused.len(), all.len());
        prop_assert_eq!(search.lists.len(), 1);
        prop_assert_eq!(search.refused.len(), 1);
        prop_assert_eq!(search.rows.len(), 1);
        prop_assert_eq!(search.rows[0].shown.announcement.announcement.world_id, world_id(20));
    }

    #[test]
    fn attributed_search_picks_highest_seq_and_saturates_row_freshness(
        seq_a in 1u64..=100,
        seq_b in 1u64..=100,
        now_offset in -100i64..=100i64,
    ) {
        let issued_at = BASE_NOW - 60;
        let mut reg_a = make_registry(11);
        reg_a.include(signed_world(30, "harbor", seq_a, issued_at), BASE_NOW - 20).unwrap();
        let mut reg_b = make_registry(12);
        reg_b.include(signed_world(30, "harbor", seq_b, issued_at), BASE_NOW - 20).unwrap();
        let lists = vec![
            reg_a.publish(BASE_NOW - 5).unwrap(),
            reg_b.publish(BASE_NOW - 5).unwrap(),
        ];

        let query_now = if now_offset >= 0 {
            BASE_NOW.saturating_add(u64::try_from(now_offset).unwrap_or(0))
        } else {
            BASE_NOW.saturating_sub(now_offset.unsigned_abs())
        };
        let rows = attributed_search(&lists, "", None, query_now);
        prop_assert_eq!(rows.len(), 1);
        let row = &rows[0];
        prop_assert_eq!(row.shown.announcement.announcement.seq, seq_a.max(seq_b));
        prop_assert_eq!(row.listed_by().len(), 2);
        let freshness = row.freshness(query_now);
        prop_assert_eq!(freshness.seq, seq_a.max(seq_b));
        prop_assert_eq!(freshness.issued_at, issued_at);
        prop_assert_eq!(freshness.age, query_now.saturating_sub(issued_at));
    }

    #[test]
    fn standing_reports_listed_delisted_and_silent_accurately(
        reason in "[a-z ]{1,16}",
    ) {
        let mut reg_listed = make_registry(41);
        reg_listed.include(signed_world(50, "harbor", 2, BASE_NOW - 60), BASE_NOW - 30).unwrap();
        let mut reg_delisted = make_registry(42);
        reg_delisted.include(signed_world(50, "harbor", 2, BASE_NOW - 60), BASE_NOW - 30).unwrap();
        reg_delisted.delist(world_id(50), &reason, BASE_NOW - 20).unwrap();
        let mut reg_silent = make_registry(43);

        let lists = vec![
            reg_listed.publish(BASE_NOW - 5).unwrap(),
            reg_delisted.publish(BASE_NOW - 5).unwrap(),
            reg_silent.publish(BASE_NOW - 5).unwrap(),
        ];
        let rows = attributed_search(&lists, "", None, BASE_NOW);
        prop_assert_eq!(rows.len(), 1);
        let row = &rows[0];
        prop_assert_eq!(row.listed_by(), vec![reg_key(41)]);
        prop_assert_eq!(row.attribution.len(), 3);

        let mut saw_listed = false;
        let mut saw_delisted = false;
        let mut saw_silent = false;
        for (rk, standing) in &row.attribution {
            match standing {
                Standing::Listed { seq, .. } if *rk == reg_key(41) && *seq == 2 => saw_listed = true,
                Standing::Delisted { reason: r, .. } if *rk == reg_key(42) && r == &reason => saw_delisted = true,
                Standing::Silent if *rk == reg_key(43) => saw_silent = true,
                other => prop_assert!(false, "unexpected standing {:?} for {:?}", other, rk),
            }
        }
        prop_assert!(saw_listed && saw_delisted && saw_silent);
    }
}
