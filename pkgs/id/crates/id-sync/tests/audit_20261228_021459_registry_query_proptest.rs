#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Targeted property-based audit suite for `id_sync::registry_query` (#10712).
//!
//! Covers `staleness_bound` and `list_freshness` boundary/saturation rules,
//! `attributed_search` highest-seq arbitration, per-registry attribution order,
//! tombstone non-veto semantics, deterministic `(name, world_id)` ordering,
//! `AttributedRow::freshness` and `listed_by`, and `fresh_search` stale-list
//! partitioning.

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
                description: String::from("audit world"),
                subject: Subject::Endpoint {
                    node_id: world_id,
                    relay: None,
                },
                occupancy,
                tags: vec![String::from("sync")],
                visibility,
                issued_at,
                expires_at,
                seq,
                facts_hash: None,
            },
            signature: [0_u8; 64],
        },
        included_at,
        registry_seq,
    }
}

fn make_list(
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
        signature: [0_u8; 64],
    }
}

proptest! {
    #[test]
    fn staleness_bound_and_list_freshness_exact_boundary_and_saturation(
        reg_key in any::<[u8; 32]>(),
        list_seq in any::<u64>(),
        published_at in 0_u64..=10_000_000,
        lifetimes in prop::collection::vec((0_u64..=1_000_000, 0_u64..=1_000_000), 0..=8),
        extra_age in 0_u64..=5_000,
    ) {
        let entries: Vec<RegistryEntry> = lifetimes
            .iter()
            .enumerate()
            .map(|(i, &(issued, expires))| {
                let mut wid = [0_u8; 32];
                wid[0] = i as u8;
                make_entry(
                    wid,
                    format!("world-{i}"),
                    Occupancy::HasRoom,
                    Visibility::Listed,
                    issued,
                    expires,
                    1,
                    issued,
                    1,
                )
            })
            .collect();

        let signed = make_list(reg_key, list_seq, published_at, entries, Vec::new());
        let expected_bound = lifetimes
            .iter()
            .map(|&(issued, expires)| expires.saturating_sub(issued))
            .max()
            .unwrap_or(MAX_LIFETIME_SECONDS);
        prop_assert_eq!(staleness_bound(&signed.list), expected_bound);

        // At exact boundary `now == published_at + bound`, the list is still fresh.
        let exact_now = published_at.saturating_add(expected_bound);
        let fresh = list_freshness(&signed, exact_now).unwrap();
        prop_assert_eq!(fresh.registry_key, reg_key);
        prop_assert_eq!(fresh.seq, list_seq);
        prop_assert_eq!(fresh.copy_age, exact_now.saturating_sub(published_at));

        // Future published_at saturates copy_age to 0 and is fresh.
        let past_now = published_at.saturating_sub(extra_age);
        let future_fresh = list_freshness(&signed, past_now).unwrap();
        prop_assert_eq!(future_fresh.copy_age, 0);

        // Strictly past boundary is refused with StaleList.
        if let Some(stale_now) = published_at
            .checked_add(expected_bound)
            .and_then(|t| t.checked_add(1))
        {
            let err = list_freshness(&signed, stale_now).unwrap_err();
            prop_assert_eq!(err.bound, expected_bound);
            prop_assert_eq!(err.list.copy_age, expected_bound + 1);
            prop_assert!(err.to_string().contains("refusing to serve a stale copy"));
        }
    }

    #[test]
    fn attributed_search_arbitrates_highest_seq_and_preserves_tombstone_non_veto(
        world_id in any::<[u8; 32]>(),
        seq_a in 1_u64..=10_000,
        seq_b in 1_u64..=10_000,
        occ in arb_occupancy(),
        now in 100_u64..=1_000,
        issued_delta in 0_u64..=200,
    ) {
        let issued_at = now.saturating_sub(issued_delta);
        let expires_at = now + 600;
        let reg_a = [0x11_u8; 32];
        let reg_b = [0x22_u8; 32];
        let reg_c = [0x33_u8; 32];
        let reg_d = [0x44_u8; 32];

        let list_a = make_list(
            reg_a,
            1,
            now,
            vec![make_entry(
                world_id,
                String::from("Alpha"),
                occ,
                Visibility::Listed,
                issued_at,
                expires_at,
                seq_a,
                now,
                10,
            )],
            Vec::new(),
        );
        let list_b = make_list(
            reg_b,
            2,
            now,
            vec![make_entry(
                world_id,
                String::from("Alpha"),
                occ,
                Visibility::Listed,
                issued_at,
                expires_at,
                seq_b,
                now,
                20,
            )],
            Vec::new(),
        );
        // Registry C delists the world: must appear as Standing::Delisted, never veto.
        let list_c = make_list(
            reg_c,
            3,
            now,
            Vec::new(),
            vec![Tombstone {
                world_id,
                removed_at: now,
                reason: String::from("spam"),
                registry_seq: 30,
            }],
        );
        // Registry D holds an expired entry: must appear as Standing::Silent.
        let list_d = make_list(
            reg_d,
            4,
            now,
            vec![make_entry(
                world_id,
                String::from("Alpha"),
                occ,
                Visibility::Listed,
                0,
                now, // now >= expires_at => expired
                seq_a.max(seq_b) + 99,
                0,
                40,
            )],
            Vec::new(),
        );

        let registries = [list_a, list_b, list_c, list_d];
        let rows = attributed_search(&registries, "alpha", Some(occ), now);
        prop_assert_eq!(rows.len(), 1);
        let row = &rows[0];
        prop_assert_eq!(row.shown.announcement.announcement.seq, seq_a.max(seq_b));
        prop_assert_eq!(row.freshness(now).age, now.saturating_sub(issued_at));
        prop_assert_eq!(row.listed_by(), vec![reg_a, reg_b]);
        prop_assert_eq!(row.attribution.len(), 4);
        prop_assert_eq!(row.attribution[0].0, reg_a);
        prop_assert_eq!(row.attribution[1].0, reg_b);
        prop_assert_eq!(row.attribution[2].0, reg_c);
        prop_assert_eq!(row.attribution[3].0, reg_d);
        prop_assert!(matches!(row.attribution[2].1, Standing::Delisted { .. }), "expected Standing::Delisted");
        prop_assert_eq!(&row.attribution[3].1, &Standing::Silent);
    }

    #[test]
    fn attributed_search_orders_deterministically_and_excludes_unlisted(
        items in prop::collection::vec(("[a-z]{1,6}", any::<u8>(), any::<bool>()), 1..=12),
    ) {
        let now = 500_u64;
        let mut entries = Vec::new();
        for (idx, (name, id_byte, listed)) in items.into_iter().enumerate() {
            let mut wid = [0_u8; 32];
            wid[0] = id_byte;
            wid[1] = idx as u8;
            let vis = if listed {
                Visibility::Listed
            } else {
                Visibility::Unlisted
            };
            entries.push(make_entry(
                wid,
                name,
                Occupancy::HasRoom,
                vis,
                100,
                1_000,
                1,
                100,
                idx as u64,
            ));
        }
        let registries = [make_list([0xAA; 32], 1, now, entries, Vec::new())];
        let rows = attributed_search(&registries, "", None, now);

        for row in &rows {
            prop_assert_eq!(row.shown.announcement.announcement.visibility, Visibility::Listed);
        }
        for pair in rows.windows(2) {
            let a = &pair[0].shown.announcement.announcement;
            let b = &pair[1].shown.announcement.announcement;
            prop_assert!((a.name.as_str(), a.world_id) <= (b.name.as_str(), b.world_id));
        }
    }

    #[test]
    fn fresh_search_partitions_fresh_and_stale_lists_without_leaking_stale_rows(
        now in 1_000_u64..=10_000,
        fresh_wid in any::<[u8; 32]>(),
        stale_wid in any::<[u8; 32]>(),
    ) {
        prop_assume!(fresh_wid != stale_wid);
        let fresh_list = make_list(
            [0x01; 32],
            1,
            now,
            vec![make_entry(
                fresh_wid,
                String::from("fresh-world"),
                Occupancy::HasRoom,
                Visibility::Listed,
                now - 50,
                now + 500,
                1,
                now,
                1,
            )],
            Vec::new(),
        );
        // Lifetime is 100s, published 200s ago => stale.
        let stale_list = make_list(
            [0x02; 32],
            2,
            now - 200,
            vec![make_entry(
                stale_wid,
                String::from("stale-world"),
                Occupancy::HasRoom,
                Visibility::Listed,
                now - 200,
                now - 100,
                1,
                now - 200,
                1,
            )],
            Vec::new(),
        );

        let registries = [fresh_list, stale_list];
        let result = fresh_search(&registries, "", None, now);
        prop_assert_eq!(result.lists.len(), 1);
        prop_assert_eq!(result.refused.len(), 1);
        prop_assert_eq!(result.lists[0].registry_key, [0x01; 32]);
        prop_assert_eq!(result.refused[0].list.registry_key, [0x02; 32]);
        prop_assert_eq!(result.rows.len(), 1);
        prop_assert_eq!(result.rows[0].shown.announcement.announcement.world_id, fresh_wid);
        prop_assert_eq!(result.rows[0].attribution.len(), 1);
    }
}
