//! Property-based tests for `id_sync::registry_query` (Run 158 audit).
//!
//! Covers `staleness_bound`, `list_freshness` thresholds and clock-skew
//! saturation, `attributed_search` highest-seq deduplication and deterministic
//! `(name, world_id)` ordering, non-veto `Standing::Delisted` attribution,
//! `fresh_search` stale-list exclusion, `RowFreshness` age saturation, and
//! shown-entry query/occupancy filtering. Refs #10712.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::registry::Registry;
use id_sync::registry_query::{
    ListFreshness, RowFreshness, Standing, attributed_search, fresh_search, list_freshness,
    staleness_bound,
};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_763_500_000;

fn key_bytes(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

fn signed_world(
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
            description: format!("{name} world"),
            subject: Subject::Endpoint {
                node_id: [seed; 32],
                relay: None,
            },
            occupancy,
            tags: vec!["audit".to_owned()],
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
    Registry::new(SigningKey::from_bytes(&[seed; 32]), "audit registry").unwrap()
}

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::NearFull),
        Just(Occupancy::HasRoom),
        Just(Occupancy::Full),
    ]
}

proptest! {
    #[test]
    fn staleness_bound_matches_max_lifetime_or_default(
        lifetimes in prop::collection::vec(120u64..=MAX_LIFETIME_SECONDS, 0..=4),
    ) {
        let mut reg = make_registry(1);
        for (idx, &life) in lifetimes.iter().enumerate() {
            let seed = 10u8 + u8::try_from(idx).unwrap();
            let issued = BASE_NOW - 60;
            let ann = signed_world(seed, "harbor", 1, Occupancy::HasRoom, issued, issued + life);
            reg.include(ann, BASE_NOW - 50).unwrap();
        }
        let signed = reg.publish(BASE_NOW - 10).unwrap();
        let expected = lifetimes.into_iter().max().unwrap_or(MAX_LIFETIME_SECONDS);
        prop_assert_eq!(staleness_bound(&signed.list), expected);
    }

    #[test]
    fn list_freshness_threshold_and_clock_skew_saturation(
        life in 120u64..=MAX_LIFETIME_SECONDS,
        skew in 0u64..=5_000,
    ) {
        let mut reg = make_registry(2);
        let issued = BASE_NOW - 60;
        reg.include(
            signed_world(20, "beacon", 1, Occupancy::HasRoom, issued, issued + life),
            BASE_NOW - 50,
        )
        .unwrap();
        let published_at = BASE_NOW - 10;
        let signed = reg.publish(published_at).unwrap();

        // Clock behind published_at saturates copy_age to 0 and is accepted.
        let early_now = published_at.saturating_sub(skew);
        let early = list_freshness(&signed, early_now).unwrap();
        prop_assert_eq!(
            early,
            ListFreshness {
                registry_key: key_bytes(2),
                seq: signed.list.seq,
                published_at,
                copy_age: 0,
            }
        );

        // Exactly at the staleness bound is still accepted.
        let at_bound = list_freshness(&signed, published_at + life).unwrap();
        prop_assert_eq!(at_bound.copy_age, life);

        // One second past the bound is refused with StaleList whose Display states age & bound.
        let past_err = list_freshness(&signed, published_at + life + 1).unwrap_err();
        prop_assert_eq!(past_err.bound, life);
        prop_assert_eq!(past_err.list.copy_age, life + 1);
        let msg = past_err.to_string();
        prop_assert!(msg.contains(&format!("{}s old", life + 1)), "expected the asserted condition to hold");
        prop_assert!(msg.contains(&format!("{life}s announcement lifetime")), "expected the asserted condition to hold");
    }

    #[test]
    fn attributed_search_highest_seq_and_deterministic_ordering(
        seq_a in 1u64..=500,
        seq_b in 1u64..=500,
        name_one in "[a-z]{3,8}",
        name_two in "[a-z]{3,8}",
    ) {
        let mut reg_a = make_registry(3);
        let mut reg_b = make_registry(4);

        // World 31 is in both registries with potentially different seqs.
        reg_a
            .include(
                signed_world(31, &name_one, seq_a, Occupancy::HasRoom, BASE_NOW - 60, BASE_NOW + 3_600),
                BASE_NOW - 50,
            )
            .unwrap();
        reg_b
            .include(
                signed_world(31, &name_one, seq_b, Occupancy::HasRoom, BASE_NOW - 60, BASE_NOW + 3_600),
                BASE_NOW - 45,
            )
            .unwrap();

        // World 32 is only in reg_b.
        reg_b
            .include(
                signed_world(32, &name_two, 1, Occupancy::NearFull, BASE_NOW - 60, BASE_NOW + 3_600),
                BASE_NOW - 40,
            )
            .unwrap();

        let lists = vec![
            reg_a.publish(BASE_NOW - 10).unwrap(),
            reg_b.publish(BASE_NOW - 10).unwrap(),
        ];
        let rows = attributed_search(&lists, "", None, BASE_NOW);
        prop_assert_eq!(rows.len(), 2);

        // Deterministic sort by (name, world_id).
        let a0 = &rows[0].shown.announcement.announcement;
        let a1 = &rows[1].shown.announcement.announcement;
        prop_assert!((&a0.name, a0.world_id) < (&a1.name, a1.world_id));

        // Shared world shows max(seq_a, seq_b) and preserves registry order in attribution.
        let shared = rows
            .iter()
            .find(|r| r.shown.announcement.announcement.world_id == key_bytes(31))
            .unwrap();
        prop_assert_eq!(shared.shown.announcement.announcement.seq, seq_a.max(seq_b));
        prop_assert_eq!(shared.attribution.len(), 2);
        prop_assert_eq!(shared.attribution[0].0, key_bytes(3));
        prop_assert_eq!(shared.attribution[1].0, key_bytes(4));
        prop_assert_eq!(shared.listed_by(), vec![key_bytes(3), key_bytes(4)]);
    }

    #[test]
    fn tombstone_is_opinion_never_veto_and_silent_third_registry(
        reason in "[a-z]{4,16}",
        seq in 1u64..=100,
    ) {
        let mut reg_a = make_registry(5);
        reg_a
            .include(
                signed_world(41, "cove", seq, Occupancy::HasRoom, BASE_NOW - 60, BASE_NOW + 3_600),
                BASE_NOW - 50,
            )
            .unwrap();
        reg_a.delist(key_bytes(41), &reason, BASE_NOW - 20).unwrap();

        let mut reg_b = make_registry(6);
        reg_b
            .include(
                signed_world(41, "cove", seq, Occupancy::HasRoom, BASE_NOW - 60, BASE_NOW + 3_600),
                BASE_NOW - 40,
            )
            .unwrap();

        let mut reg_c = make_registry(7);

        let lists = vec![
            reg_a.publish(BASE_NOW - 10).unwrap(),
            reg_b.publish(BASE_NOW - 10).unwrap(),
            reg_c.publish(BASE_NOW - 10).unwrap(),
        ];
        let rows = attributed_search(&lists, "cove", None, BASE_NOW);
        prop_assert_eq!(rows.len(), 1);
        let row = &rows[0];
        prop_assert_eq!(row.attribution.len(), 3);
        match &row.attribution[0] {
            (k, Standing::Delisted { reason: got, .. }) => {
                prop_assert_eq!(*k, key_bytes(5));
                prop_assert_eq!(got, &reason);
            }
            other => prop_assert!(false, "expected Delisted, got {other:?}"),
        }
        prop_assert!(matches!(
            row.attribution[1],
            (k, Standing::Listed { seq: s, .. }) if k == key_bytes(6) && s == seq
        ), "expected the asserted condition to hold");
        prop_assert_eq!(&row.attribution[2], &(key_bytes(7), Standing::Silent));
        prop_assert_eq!(row.listed_by(), vec![key_bytes(6)]);
    }

    #[test]
    fn fresh_search_excludes_stale_lists_and_row_freshness_saturates(
        short_life in 120u64..=600,
        extra_age in 1u64..=500,
        query_offset in 0u64..=1_000,
    ) {
        let mut stale_reg = make_registry(8);
        let issued = BASE_NOW - 60;
        stale_reg
            .include(
                signed_world(51, "harbor", 1, Occupancy::HasRoom, issued, issued + short_life),
                BASE_NOW - 50,
            )
            .unwrap();

        let mut fresh_reg = make_registry(9);
        fresh_reg
            .include(
                signed_world(51, "harbor", 2, Occupancy::HasRoom, issued, issued + 10_000),
                BASE_NOW - 40,
            )
            .unwrap();

        let published_at = BASE_NOW - 10;
        let lists = vec![
            stale_reg.publish(published_at).unwrap(),
            fresh_reg.publish(published_at).unwrap(),
        ];

        let now = published_at + short_life + extra_age;
        let res = fresh_search(&lists, "", None, now);
        prop_assert_eq!(res.refused.len(), 1);
        prop_assert_eq!(res.refused[0].list.registry_key, key_bytes(8));
        prop_assert_eq!(res.lists.len(), 1);
        prop_assert_eq!(res.lists[0].registry_key, key_bytes(9));
        prop_assert_eq!(res.rows.len(), 1);
        prop_assert_eq!(res.rows[0].attribution.len(), 1);
        prop_assert_eq!(res.rows[0].attribution[0].0, key_bytes(9));

        // RowFreshness age saturates at zero if clock is behind issued_at.
        let future_now = issued + query_offset;
        prop_assert_eq!(
            res.rows[0].freshness(future_now),
            RowFreshness {
                seq: 2,
                issued_at: issued,
                age: query_offset,
            }
        );
        let past_now = issued.saturating_sub(query_offset);
        prop_assert_eq!(res.rows[0].freshness(past_now).age, 0);
    }

    #[test]
    fn filters_match_highest_seq_entry_only(
        old_occ in arb_occupancy(),
        new_occ in arb_occupancy(),
        seq_low in 1u64..=50,
        delta in 1u64..=50,
    ) {
        let mut reg_a = make_registry(10);
        reg_a
            .include(
                signed_world(61, "oldname", seq_low, old_occ, BASE_NOW - 60, BASE_NOW + 3_600),
                BASE_NOW - 50,
            )
            .unwrap();

        let mut reg_b = make_registry(11);
        reg_b
            .include(
                signed_world(61, "newname", seq_low + delta, new_occ, BASE_NOW - 60, BASE_NOW + 3_600),
                BASE_NOW - 40,
            )
            .unwrap();

        let lists = vec![
            reg_a.publish(BASE_NOW - 10).unwrap(),
            reg_b.publish(BASE_NOW - 10).unwrap(),
        ];

        // Old name is superseded and must not match.
        prop_assert!(attributed_search(&lists, "oldname", None, BASE_NOW).is_empty());
        // Case-insensitive + whitespace-trimmed match against the shown entry.
        let matched = attributed_search(&lists, "  NEWNAME  ", Some(new_occ), BASE_NOW);
        prop_assert_eq!(matched.len(), 1);
        prop_assert_eq!(matched[0].shown.announcement.announcement.seq, seq_low + delta);
    }
}
