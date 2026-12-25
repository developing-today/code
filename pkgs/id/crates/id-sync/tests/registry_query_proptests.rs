//! Property-based tests for `id_sync::registry_query`.
//!
//! Covers `staleness_bound`, `list_freshness`, `StaleList` formatting,
//! `attributed_search` union/attribution/ordering/filtering invariants,
//! and `fresh_search` stale-list partitioning.

use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::registry::{RegistryEntry, RegistryList, SignedRegistryList, Tombstone};
use id_sync::registry_query::{
    Standing, attributed_search, fresh_search, list_freshness, staleness_bound,
};
use proptest::prelude::*;

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

fn arb_visibility() -> impl Strategy<Value = Visibility> {
    prop_oneof![Just(Visibility::Listed), Just(Visibility::Unlisted)]
}

fn make_entry(
    world_id: [u8; 32],
    name: String,
    occupancy: Occupancy,
    visibility: Visibility,
    issued_at: u64,
    expires_at: u64,
    seq: u64,
    included_at: u64,
    registry_seq: u64,
) -> RegistryEntry {
    RegistryEntry {
        announcement: SignedAnnouncement {
            announcement: Announcement {
                world_id,
                name,
                description: String::from("prop world"),
                subject: Subject::Endpoint {
                    node_id: world_id,
                    relay: None,
                },
                occupancy,
                tags: vec![String::from("tag")],
                visibility,
                issued_at,
                expires_at,
                seq,
                facts_hash: None,
            },
            signature: [0u8; 64],
        },
        included_at,
        registry_seq,
    }
}

fn make_signed_list(
    registry_key: [u8; 32],
    seq: u64,
    published_at: u64,
    entries: Vec<RegistryEntry>,
    tombstones: Vec<Tombstone>,
) -> SignedRegistryList {
    SignedRegistryList {
        list: RegistryList {
            registry_key,
            policy: String::from("open"),
            seq,
            published_at,
            entries,
            tombstones,
        },
        signature: [0u8; 64],
    }
}

#[test]
fn staleness_bound_empty_list_uses_max_lifetime_seconds() {
    let list = RegistryList {
        registry_key: [1u8; 32],
        policy: String::from("open"),
        seq: 1,
        published_at: 100,
        entries: Vec::new(),
        tombstones: Vec::new(),
    };
    assert_eq!(staleness_bound(&list), MAX_LIFETIME_SECONDS);
}

proptest! {
    #[test]
    fn staleness_bound_equals_max_saturating_lifetime(
        windows in prop::collection::vec((any::<u64>(), any::<u64>()), 1..=12)
    ) {
        let mut expected = 0u64;
        let mut entries = Vec::with_capacity(windows.len());
        for (idx, (issued_at, expires_at)) in windows.into_iter().enumerate() {
            expected = expected.max(expires_at.saturating_sub(issued_at));
            let mut world_id = [0u8; 32];
            world_id[0] = u8::try_from(idx).unwrap_or(u8::MAX);
            entries.push(make_entry(
                world_id,
                format!("w-{idx}"),
                Occupancy::HasRoom,
                Visibility::Listed,
                issued_at,
                expires_at,
                1,
                issued_at,
                1,
            ));
        }

        let list = RegistryList {
            registry_key: [7u8; 32],
            policy: String::from("open"),
            seq: 1,
            published_at: 0,
            entries,
            tombstones: Vec::new(),
        };
        prop_assert_eq!(staleness_bound(&list), expected);
    }

    #[test]
    fn list_freshness_respects_exact_staleness_boundary(
        published_at in 0u64..1_000_000_000u64,
        lifetime in 0u64..=MAX_LIFETIME_SECONDS,
        seq in 1u64..10_000u64,
    ) {
        let entry = make_entry(
            [2u8; 32],
            String::from("alpha"),
            Occupancy::HasRoom,
            Visibility::Listed,
            published_at,
            published_at.saturating_add(lifetime),
            1,
            published_at,
            seq,
        );
        let signed = make_signed_list([9u8; 32], seq, published_at, vec![entry], Vec::new());

        // Ahead of `now` saturates copy_age to 0 and is fresh.
        let before = list_freshness(&signed, published_at.saturating_sub(50));
        prop_assert!(before.is_ok());
        if let Ok(fresh) = before {
            prop_assert_eq!(fresh.copy_age, 0);
            prop_assert_eq!(fresh.registry_key, [9u8; 32]);
            prop_assert_eq!(fresh.seq, seq);
            prop_assert_eq!(fresh.published_at, published_at);
        }

        // Exactly at `published_at + lifetime` is still fresh (strict `>` check).
        let at_bound = published_at.saturating_add(lifetime);
        let exact = list_freshness(&signed, at_bound);
        prop_assert!(exact.is_ok());
        if let Ok(fresh) = exact {
            prop_assert_eq!(fresh.copy_age, lifetime);
        }

        // One second past the bound is refused as `StaleList`.
        if let Some(past_bound) = at_bound.checked_add(1) {
            let stale = list_freshness(&signed, past_bound);
            prop_assert!(stale.is_err());
            if let Err(err) = stale {
                prop_assert_eq!(err.bound, lifetime);
                prop_assert_eq!(err.list.copy_age, lifetime.saturating_add(1));
                let rendered = format!("{err}");
                prop_assert!(rendered.contains(&format!("seq {seq}")), "condition must hold");
                prop_assert!(rendered.contains(&format!("{lifetime}s")), "condition must hold");
            }
        }
    }

    #[test]
    fn attributed_search_unions_highest_seq_preserves_order_and_sorts(
        now in 1_000u64..50_000u64,
        seq_a in 1u64..1_000u64,
        seq_b in 1u64..1_000u64,
        vis_b in arb_visibility(),
        expired_b in any::<bool>(),
        tombstone_b in any::<bool>(),
        name_a in "[a-z]{1,8}",
        name_b in "[a-z]{1,8}",
    ) {
        let world_shared = [10u8; 32];
        let world_only_a = [20u8; 32];
        let key_a = [1u8; 32];
        let key_b = [2u8; 32];

        let entry_a_shared = make_entry(
            world_shared,
            name_a.clone(),
            Occupancy::HasRoom,
            Visibility::Listed,
            now.saturating_sub(100),
            now.saturating_add(500),
            seq_a,
            now.saturating_sub(50),
            11,
        );
        let entry_a_only = make_entry(
            world_only_a,
            name_b,
            Occupancy::NearFull,
            Visibility::Listed,
            now.saturating_sub(200),
            now.saturating_add(500),
            5,
            now.saturating_sub(100),
            12,
        );

        let expires_b = if expired_b {
            now
        } else {
            now.saturating_add(500)
        };
        let entry_b_shared = make_entry(
            world_shared,
            name_a,
            Occupancy::HasRoom,
            vis_b,
            now.saturating_sub(100),
            expires_b,
            seq_b,
            now.saturating_sub(25),
            21,
        );

        let tombstones_b = if tombstone_b {
            vec![Tombstone {
                world_id: world_shared,
                removed_at: now.saturating_sub(10),
                reason: String::from("policy"),
                registry_seq: 22,
            }]
        } else {
            Vec::new()
        };

        let list_a = make_signed_list(
            key_a,
            1,
            now,
            vec![entry_a_shared, entry_a_only],
            Vec::new(),
        );
        let list_b = make_signed_list(key_b, 2, now, vec![entry_b_shared], tombstones_b);
        let registries = vec![list_a, list_b];

        let rows = attributed_search(&registries, "", None, now);
        prop_assert_eq!(rows.len(), 2);

        // Ordering is by `(name, world_id)`.
        let k0 = (
            rows[0].shown.announcement.announcement.name.as_str(),
            rows[0].shown.announcement.announcement.world_id,
        );
        let k1 = (
            rows[1].shown.announcement.announcement.name.as_str(),
            rows[1].shown.announcement.announcement.world_id,
        );
        prop_assert!(k0 <= k1);

        let b_shows = !expired_b && vis_b == Visibility::Listed;
        for row in &rows {
            prop_assert_eq!(row.attribution.len(), 2);
            prop_assert_eq!(row.attribution[0].0, key_a);
            prop_assert_eq!(row.attribution[1].0, key_b);

            let ann = &row.shown.announcement.announcement;
            let freshness = row.freshness(now);
            prop_assert_eq!(freshness.seq, ann.seq);
            prop_assert_eq!(freshness.issued_at, ann.issued_at);
            prop_assert_eq!(freshness.age, now.saturating_sub(ann.issued_at));

            if ann.world_id == world_shared {
                let expected_seq = if b_shows { seq_a.max(seq_b) } else { seq_a };
                prop_assert_eq!(ann.seq, expected_seq);
                if b_shows {
                    prop_assert_eq!(row.listed_by(), vec![key_a, key_b]);
                } else {
                    prop_assert_eq!(row.listed_by(), vec![key_a]);
                    if tombstone_b {
                        prop_assert!(matches!(row.attribution[1].1, Standing::Delisted { .. }), "expected Delisted");
                    } else {
                        prop_assert_eq!(&row.attribution[1].1, &Standing::Silent);
                    }
                }
            } else {
                prop_assert_eq!(row.listed_by(), vec![key_a]);
                prop_assert_eq!(&row.attribution[1].1, &Standing::Silent);
            }
        }
    }

    #[test]
    fn fresh_search_excludes_stale_lists_from_rows_and_attribution(
        now in 10_000u64..100_000u64,
        stale_lifetime in 1u64..1_000u64,
    ) {
        let key_fresh = [3u8; 32];
        let key_stale = [4u8; 32];

        let fresh_entry = make_entry(
            [30u8; 32],
            String::from("fresh-world"),
            Occupancy::HasRoom,
            Visibility::Listed,
            now.saturating_sub(10),
            now.saturating_add(500),
            1,
            now.saturating_sub(5),
            1,
        );
        let stale_published = now.saturating_sub(stale_lifetime).saturating_sub(1);
        let stale_entry = make_entry(
            [40u8; 32],
            String::from("stale-world"),
            Occupancy::HasRoom,
            Visibility::Listed,
            stale_published,
            stale_published.saturating_add(stale_lifetime),
            1,
            stale_published,
            1,
        );

        let registries = vec![
            make_signed_list(key_fresh, 1, now, vec![fresh_entry], Vec::new()),
            make_signed_list(key_stale, 2, stale_published, vec![stale_entry], Vec::new()),
        ];

        let result = fresh_search(&registries, "", None, now);
        prop_assert_eq!(result.lists.len(), 1);
        prop_assert_eq!(result.refused.len(), 1);
        prop_assert_eq!(result.lists[0].registry_key, key_fresh);
        prop_assert_eq!(result.refused[0].list.registry_key, key_stale);
        prop_assert_eq!(result.rows.len(), 1);
        prop_assert_eq!(result.rows[0].shown.announcement.announcement.world_id, [30u8; 32]);
        prop_assert_eq!(result.rows[0].attribution.len(), 1);
        prop_assert_eq!(result.rows[0].attribution[0].0, key_fresh);
    }

    #[test]
    fn attributed_search_filters_by_exact_occupancy(
        occ_a in arb_occupancy(),
        occ_b in arb_occupancy(),
        wanted in arb_occupancy(),
    ) {
        let now = 5_000u64;
        let list = make_signed_list(
            [5u8; 32],
            1,
            now,
            vec![
                make_entry(
                    [51u8; 32],
                    String::from("world-a"),
                    occ_a,
                    Visibility::Listed,
                    4_000,
                    6_000,
                    1,
                    4_500,
                    1,
                ),
                make_entry(
                    [52u8; 32],
                    String::from("world-b"),
                    occ_b,
                    Visibility::Listed,
                    4_000,
                    6_000,
                    1,
                    4_500,
                    2,
                ),
            ],
            Vec::new(),
        );
        let registries = vec![list];
        let rows = attributed_search(&registries, "", Some(wanted), now);
        let expected_count = usize::from(occ_a == wanted) + usize::from(occ_b == wanted);
        prop_assert_eq!(rows.len(), expected_count);
        for row in &rows {
            prop_assert_eq!(row.shown.announcement.announcement.occupancy, wanted);
        }
    }
}
