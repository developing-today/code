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
use id_sync::registry_query::ListFreshness;
use id_sync::registry_query::RowFreshness;
use id_sync::registry_query::StaleList;
use id_sync::registry::Registry;
use ed25519_dalek::SigningKey;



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

fn distinct_seed(mut seed: [u8; 32], bump: u8) -> [u8; 32] {
    seed[0] = seed[0].wrapping_add(bump);
    seed
}

proptest! {
    #[test]
    fn prop_staleness_bound_is_max_entry_lifetime_or_default_max(
        reg_key in any::<[u8; 32]>(),
        seed in any::<[u8; 32]>(),
        l1 in 1u64..=MAX_LIFETIME_SECONDS,
        l2 in 1u64..=MAX_LIFETIME_SECONDS,
        issued_at in 1_700_000_000u64..=1_800_000_000u64,
    ) {
        let empty = make_signed_list(reg_key, 1, issued_at, Vec::new(), Vec::new());
        prop_assert_eq!(staleness_bound(&empty.list), MAX_LIFETIME_SECONDS);

        let e1 = make_entry(
            seed,
            "alpha",
            Occupancy::HasRoom,
            Visibility::Listed,
            issued_at,
            issued_at + l1,
            1,
            issued_at,
            1,
        );
        let e2 = make_entry(
            distinct_seed(seed, 1),
            "beta",
            Occupancy::HasRoom,
            Visibility::Listed,
            issued_at,
            issued_at + l2,
            1,
            issued_at,
            2,
        );
        prop_assert!(e1.is_some() && e2.is_some());
        if let (Some(a), Some(b)) = (e1, e2) {
            prop_assume!(a.announcement.announcement.world_id != b.announcement.announcement.world_id);
            let list = make_signed_list(reg_key, 2, issued_at, vec![a, b], Vec::new());
            prop_assert_eq!(staleness_bound(&list.list), l1.max(l2));
        }
    }

    #[test]
    fn prop_list_freshness_boundary_and_stale_display(
        reg_key in any::<[u8; 32]>(),
        seed in any::<[u8; 32]>(),
        published_at in 1_700_000_000u64..=1_800_000_000u64,
        lifetime in 10u64..=10_000u64,
        list_seq in 1u64..=1_000u64,
    ) {
        let entry = make_entry(
            seed,
            "harbor",
            Occupancy::HasRoom,
            Visibility::Listed,
            published_at,
            published_at + lifetime,
            1,
            published_at,
            1,
        );
        prop_assert!(entry.is_some());
        if let Some(e) = entry {
            let list = make_signed_list(reg_key, list_seq, published_at, vec![e], Vec::new());

            // Before published_at: copy_age saturates to 0 and succeeds.
            let ahead = list_freshness(&list, published_at - 5);
            prop_assert_eq!(
                ahead,
                Ok(ListFreshness {
                    registry_key: reg_key,
                    seq: list_seq,
                    published_at,
                    copy_age: 0,
                })
            );

            // Exact bound boundary is still fresh.
            let at_bound = list_freshness(&list, published_at + lifetime);
            prop_assert_eq!(
                at_bound,
                Ok(ListFreshness {
                    registry_key: reg_key,
                    seq: list_seq,
                    published_at,
                    copy_age: lifetime,
                })
            );

            // One second past bound is StaleList.
            let past_bound = list_freshness(&list, published_at + lifetime + 1);
            prop_assert_eq!(
                past_bound,
                Err(StaleList {
                    list: ListFreshness {
                        registry_key: reg_key,
                        seq: list_seq,
                        published_at,
                        copy_age: lifetime + 1,
                    },
                    bound: lifetime,
                })
            );
            if let Err(stale) = past_bound {
                prop_assert!(!format!("{stale}").is_empty());
            }
        }
    }

    #[test]
    fn prop_attributed_search_union_highest_seq_and_tombstone_non_veto(
        seed in any::<[u8; 32]>(),
        reg1_key in any::<[u8; 32]>(),
        reg2_key in any::<[u8; 32]>(),
        seq_low in 1u64..=10_000u64,
        seq_delta in 1u64..=10_000u64,
        issued_at in 1_700_000_000u64..=1_800_000_000u64,
        age in 0u64..=1_000u64,
    ) {
        prop_assume!(reg1_key != reg2_key);
        let seq_high = seq_low + seq_delta;
        let expires_at = issued_at + 3_600;
        let now = issued_at + age;

        let s_a = seed;
        let s_b = distinct_seed(seed, 1);
        let s_c = distinct_seed(seed, 2);

        let a_low = make_entry(s_a, "alpha", Occupancy::HasRoom, Visibility::Listed, issued_at, expires_at, seq_low, issued_at, 1);
        let a_high = make_entry(s_a, "alpha", Occupancy::HasRoom, Visibility::Listed, issued_at, expires_at, seq_high, issued_at + 1, 2);
        let b_live = make_entry(s_b, "beta", Occupancy::NearFull, Visibility::Listed, issued_at, expires_at, 5, issued_at, 3);
        let c_live = make_entry(s_c, "gamma", Occupancy::Full, Visibility::Listed, issued_at, expires_at, 9, issued_at, 4);

        prop_assert!(a_low.is_some() && a_high.is_some() && b_live.is_some() && c_live.is_some());
        if let (Some(al), Some(ah), Some(bl), Some(cl)) = (a_low, a_high, b_live, c_live) {
            let id_a = al.announcement.announcement.world_id;
            let id_b = bl.announcement.announcement.world_id;
            let id_c = cl.announcement.announcement.world_id;
            prop_assume!(id_a != id_b && id_b != id_c && id_a != id_c);

            let tomb_b = Tombstone {
                world_id: id_b,
                removed_at: issued_at + 2,
                reason: String::from("policy"),
                registry_seq: 5,
            };

            let list1 = make_signed_list(reg1_key, 10, issued_at, vec![al, bl, cl], Vec::new());
            let list2 = make_signed_list(reg2_key, 10, issued_at, vec![ah], vec![tomb_b]);
            let lists = [list1, list2];

            let rows = attributed_search(&lists, "", None, now);
            prop_assert_eq!(rows.len(), 3);
            // Fixed order: alpha, beta, gamma.
            prop_assert_eq!(rows[0].shown.announcement.announcement.name.as_str(), "alpha");
            prop_assert_eq!(rows[0].shown.announcement.announcement.seq, seq_high);
            prop_assert_eq!(rows[0].listed_by(), vec![reg1_key, reg2_key]);
            prop_assert_eq!(
                rows[0].freshness(now),
                RowFreshness {
                    seq: seq_high,
                    issued_at,
                    age,
                }
            );

            // beta stands despite reg2's tombstone.
            prop_assert_eq!(rows[1].shown.announcement.announcement.name.as_str(), "beta");
            prop_assert_eq!(rows[1].listed_by(), vec![reg1_key]);
            prop_assert_eq!(
                rows[1].attribution[1],
                (
                    reg2_key,
                    Standing::Delisted {
                        removed_at: issued_at + 2,
                        reason: String::from("policy"),
                        registry_seq: 5,
                    }
                )
            );

            // gamma is Silent on reg2.
            prop_assert_eq!(rows[2].shown.announcement.announcement.name.as_str(), "gamma");
            prop_assert_eq!(rows[2].listed_by(), vec![reg1_key]);
            prop_assert_eq!(rows[2].attribution[1], (reg2_key, Standing::Silent));
        }
    }

    #[test]
    fn prop_expired_and_unlisted_entries_excluded_and_silent(
        seed in any::<[u8; 32]>(),
        reg1_key in any::<[u8; 32]>(),
        reg2_key in any::<[u8; 32]>(),
        issued_at in 1_700_000_000u64..=1_800_000_000u64,
    ) {
        prop_assume!(reg1_key != reg2_key);
        let now = issued_at + 500;
        // reg1 has expired copy of world A and unlisted world B.
        let a_exp = make_entry(seed, "alpha", Occupancy::HasRoom, Visibility::Listed, issued_at, now, 10, issued_at, 1);
        let b_unlisted = make_entry(distinct_seed(seed, 1), "beta", Occupancy::HasRoom, Visibility::Unlisted, issued_at, now + 500, 1, issued_at, 2);
        // reg2 has live copy of world A.
        let a_live = make_entry(seed, "alpha", Occupancy::HasRoom, Visibility::Listed, issued_at, now + 500, 2, issued_at, 1);

        prop_assert!(a_exp.is_some() && b_unlisted.is_some() && a_live.is_some());
        if let (Some(ae), Some(bu), Some(al)) = (a_exp, b_unlisted, a_live) {
            prop_assume!(ae.announcement.announcement.world_id != bu.announcement.announcement.world_id);
            let lists = [
                make_signed_list(reg1_key, 10, issued_at, vec![ae, bu], Vec::new()),
                make_signed_list(reg2_key, 10, issued_at, vec![al], Vec::new()),
            ];
            let rows = attributed_search(&lists, "", None, now);
            prop_assert_eq!(rows.len(), 1);
            prop_assert_eq!(rows[0].shown.announcement.announcement.seq, 2);
            prop_assert_eq!(rows[0].attribution[0], (reg1_key, Standing::Silent));
            prop_assert_eq!(rows[0].listed_by(), vec![reg2_key]);
        }
    }

    #[test]
    fn prop_text_and_occupancy_filters_apply_to_shown_announcement_only(
        seed in any::<[u8; 32]>(),
        reg1_key in any::<[u8; 32]>(),
        reg2_key in any::<[u8; 32]>(),
        issued_at in 1_700_000_000u64..=1_800_000_000u64,
    ) {
        prop_assume!(reg1_key != reg2_key);
        let now = issued_at + 10;
        let old_copy = make_entry(seed, "oldname", Occupancy::HasRoom, Visibility::Listed, issued_at, issued_at + 3_600, 1, issued_at, 1);
        let new_copy = make_entry(seed, "newname", Occupancy::Full, Visibility::Listed, issued_at, issued_at + 3_600, 2, issued_at, 2);
        prop_assert!(old_copy.is_some() && new_copy.is_some());
        if let (Some(old_e), Some(new_e)) = (old_copy, new_copy) {
            let lists = [
                make_signed_list(reg1_key, 10, issued_at, vec![old_e], Vec::new()),
                make_signed_list(reg2_key, 10, issued_at, vec![new_e], Vec::new()),
            ];
            // Must not match old name or old occupancy.
            prop_assert!(attributed_search(&lists, "oldname", None, now).is_empty());
            prop_assert!(attributed_search(&lists, "", Some(Occupancy::HasRoom), now).is_empty());
            // Matches current shown name + occupancy.
            let matched = attributed_search(&lists, "NEWNAME", Some(Occupancy::Full), now);
            prop_assert_eq!(matched.len(), 1);
            prop_assert_eq!(matched[0].shown.announcement.announcement.seq, 2);
        }
    }

    #[test]
    fn prop_fresh_search_excludes_stale_lists_from_rows_and_attribution(
        seed in any::<[u8; 32]>(),
        fresh_key in any::<[u8; 32]>(),
        stale_key in any::<[u8; 32]>(),
        now in 1_700_010_000u64..=1_800_000_000u64,
    ) {
        prop_assume!(fresh_key != stale_key);
        // Fresh list published 100s ago with 3600s lifetime.
        let fresh_entry = make_entry(
            seed,
            "freshworld",
            Occupancy::HasRoom,
            Visibility::Listed,
            now - 100,
            now + 3_500,
            1,
            now - 100,
            1,
        );
        // Stale list published 500s ago with only 200s lifetime (copy_age 500 > bound 200).
        let stale_entry = make_entry(
            distinct_seed(seed, 1),
            "staleworld",
            Occupancy::HasRoom,
            Visibility::Listed,
            now - 500,
            now - 300,
            1,
            now - 500,
            1,
        );
        prop_assert!(fresh_entry.is_some() && stale_entry.is_some());
        if let (Some(fe), Some(se)) = (fresh_entry, stale_entry) {
            prop_assume!(fe.announcement.announcement.world_id != se.announcement.announcement.world_id);
            let lists = [
                make_signed_list(fresh_key, 1, now - 100, vec![fe], Vec::new()),
                make_signed_list(stale_key, 1, now - 500, vec![se], Vec::new()),
            ];
            let res = fresh_search(&lists, "", None, now);
            prop_assert_eq!(res.lists.len(), 1);
            prop_assert_eq!(res.lists[0].registry_key, fresh_key);
            prop_assert_eq!(res.refused.len(), 1);
            prop_assert_eq!(res.refused[0].list.registry_key, stale_key);
            prop_assert_eq!(res.rows.len(), 1);
            prop_assert_eq!(res.rows[0].shown.announcement.announcement.name.as_str(), "freshworld");
            prop_assert_eq!(res.rows[0].attribution.len(), 1);
            prop_assert_eq!(res.rows[0].attribution[0].0, fresh_key);
        }
    }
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
        prop_assert!(matches!(rows[0].attribution[0].1, Standing::Listed { .. }));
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

fn key_bytes(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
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

const BASE_NOW: u64 = 1_763_500_000;
