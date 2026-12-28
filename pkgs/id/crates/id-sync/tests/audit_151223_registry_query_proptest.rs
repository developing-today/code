//! Property-based audit suite for `id_sync::registry_query` (run 20261226-151223).
//!
//! Covers union-of-worlds attribution invariants, highest-seq arbitration across
//! multiple registries, non-vetoing tombstone standing, deterministic ordering by
//! `(name, world_id)`, `staleness_bound` / `list_freshness` boundary checks, and
//! `fresh_search` stale-list exclusion.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::registry::{Registry, SignedRegistryList};
use id_sync::registry_query::{
    Standing, attributed_search, fresh_search, list_freshness, staleness_bound,
};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_763_500_000;

fn make_announcement(
    seed: u8,
    name: &str,
    seq: u64,
    occupancy: Occupancy,
    visibility: Visibility,
    issued_at: u64,
    expires_at: u64,
) -> SignedAnnouncement {
    let mut bytes = [0_u8; 32];
    bytes.fill(seed.max(1));
    let key = SigningKey::from_bytes(&bytes);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: name.to_owned(),
            description: format!("{name} description"),
            subject: Subject::Endpoint {
                node_id: [seed.max(1); 32],
                relay: None,
            },
            occupancy,
            tags: vec!["audit".to_owned()],
            visibility,
            issued_at,
            expires_at,
            seq,
            facts_hash: None,
        },
    )
    .unwrap()
}

fn make_registry(seed: u8) -> Registry {
    let mut bytes = [0_u8; 32];
    bytes.fill(seed.max(1));
    Registry::new(SigningKey::from_bytes(&bytes), "audit registry").unwrap()
}

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::NearFull),
        Just(Occupancy::HasRoom),
        Just(Occupancy::Full),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn attributed_search_picks_highest_seq_and_preserves_registry_order(
        seq_a in 1_u64..1_000,
        seq_b in 1_u64..1_000,
        occ in arb_occupancy(),
    ) {
        let mut reg_a = make_registry(1);
        reg_a
            .include(
                make_announcement(10, "harbor", seq_a, occ, Visibility::Listed, BASE_NOW - 60, BASE_NOW + 3_600),
                BASE_NOW - 50,
            )
            .unwrap();
        let mut reg_b = make_registry(2);
        reg_b
            .include(
                make_announcement(10, "harbor", seq_b, occ, Visibility::Listed, BASE_NOW - 60, BASE_NOW + 3_600),
                BASE_NOW - 40,
            )
            .unwrap();
        let mut reg_c = make_registry(3);

        let list_a = reg_a.publish(BASE_NOW - 10).unwrap();
        let list_b = reg_b.publish(BASE_NOW - 10).unwrap();
        let list_c = reg_c.publish(BASE_NOW - 10).unwrap();
        let key_a = list_a.list.registry_key;
        let key_b = list_b.list.registry_key;
        let key_c = list_c.list.registry_key;
        let lists = vec![list_a, list_b, list_c];

        let rows = attributed_search(&lists, "", Some(occ), BASE_NOW);
        prop_assert_eq!(rows.len(), 1);
        let row = &rows[0];
        prop_assert_eq!(row.shown.announcement.announcement.seq, seq_a.max(seq_b));
        prop_assert_eq!(row.attribution.len(), 3);
        prop_assert_eq!(row.attribution[0].0, key_a);
        prop_assert_eq!(row.attribution[1].0, key_b);
        prop_assert_eq!(row.attribution[2].0, key_c);
        prop_assert!(matches!(row.attribution[0].1, Standing::Listed { seq, .. } if seq == seq_a), "expected Standing::Listed with seq_a");
        prop_assert!(matches!(row.attribution[1].1, Standing::Listed { seq, .. } if seq == seq_b), "expected Standing::Listed with seq_b");
        prop_assert_eq!(&row.attribution[2].1, &Standing::Silent);
        prop_assert_eq!(row.listed_by(), vec![key_a, key_b]);
    }

    #[test]
    fn tombstone_never_vetoes_live_listing_on_other_registry(
        seq in 1_u64..500,
        reason in "[a-z ]{3,24}",
    ) {
        let ann = make_announcement(
            20,
            "cove",
            seq,
            Occupancy::HasRoom,
            Visibility::Listed,
            BASE_NOW - 100,
            BASE_NOW + 3_600,
        );
        let wid = ann.announcement.world_id;

        let mut reg_live = make_registry(4);
        reg_live.include(ann.clone(), BASE_NOW - 50).unwrap();

        let mut reg_delisted = make_registry(5);
        reg_delisted.include(ann, BASE_NOW - 50).unwrap();
        reg_delisted.delist(wid, &reason, BASE_NOW - 20).unwrap();

        let lists = vec![
            reg_live.publish(BASE_NOW - 10).unwrap(),
            reg_delisted.publish(BASE_NOW - 10).unwrap(),
        ];
        let rows = attributed_search(&lists, "cove", None, BASE_NOW);
        prop_assert_eq!(rows.len(), 1);
        prop_assert!(matches!(rows[0].attribution[0].1, Standing::Listed { .. }), "expected Standing::Listed");
        prop_assert!(
            matches!(
                &rows[0].attribution[1].1,
                Standing::Delisted { reason: r, .. } if r == &reason
            ),
            "expected Standing::Delisted with the given reason"
        );
    }

    #[test]
    fn rows_are_sorted_by_name_then_world_id(
        names in prop::collection::vec("[a-z]{2,8}", 2..=6),
    ) {
        let mut reg = make_registry(6);
        for (idx, name) in names.iter().enumerate() {
            let seed = u8::try_from(30 + idx).unwrap();
            let ann = make_announcement(
                seed,
                name,
                1,
                Occupancy::NearFull,
                Visibility::Listed,
                BASE_NOW - 60,
                BASE_NOW + 3_600,
            );
            reg.include(ann, BASE_NOW - 30).unwrap();
        }
        let lists = vec![reg.publish(BASE_NOW - 10).unwrap()];
        let rows = attributed_search(&lists, "", None, BASE_NOW);
        prop_assert_eq!(rows.len(), names.len());
        for pair in rows.windows(2) {
            let a = &pair[0].shown.announcement.announcement;
            let b = &pair[1].shown.announcement.announcement;
            prop_assert!((&a.name, a.world_id) <= (&b.name, b.world_id));
        }
    }

    #[test]
    fn staleness_bound_and_list_freshness_enforced_at_exact_boundary(
        lifetime in 60_u64..=MAX_LIFETIME_SECONDS,
        delta in 0_u64..=120,
    ) {
        let mut reg = make_registry(7);
        let ann = make_announcement(
            40,
            "beacon",
            1,
            Occupancy::HasRoom,
            Visibility::Listed,
            BASE_NOW,
            BASE_NOW + lifetime,
        );
        reg.include(ann, BASE_NOW).unwrap();
        let published: SignedRegistryList = reg.publish(BASE_NOW).unwrap();

        prop_assert_eq!(staleness_bound(&published.list), lifetime);
        // At exact boundary `now = BASE_NOW + lifetime`, copy_age == bound -> Ok.
        let at_bound = list_freshness(&published, BASE_NOW + lifetime);
        prop_assert!(at_bound.is_ok());
        prop_assert_eq!(at_bound.unwrap().copy_age, lifetime);

        // One second past bound -> Err(StaleList).
        let stale_now = BASE_NOW.saturating_add(lifetime).saturating_add(1).saturating_add(delta);
        let stale = list_freshness(&published, stale_now);
        prop_assert!(stale.is_err());
        let err = stale.unwrap_err();
        prop_assert_eq!(err.bound, lifetime);
        prop_assert!(!err.to_string().is_empty());

        // fresh_search refuses stale list and serves 0 rows.
        let lists = [published];
        let fs = fresh_search(&lists, "", None, stale_now);
        prop_assert!(fs.lists.is_empty());
        prop_assert_eq!(fs.refused.len(), 1);
        prop_assert!(fs.rows.is_empty());
    }

    #[test]
    fn row_freshness_age_saturates_when_issued_in_future(
        issued_at in (BASE_NOW + 1)..=(BASE_NOW + 500),
        query_now in 0_u64..=BASE_NOW,
    ) {
        let mut reg = make_registry(8);
        let ann = make_announcement(
            50,
            "future",
            3,
            Occupancy::Full,
            Visibility::Listed,
            issued_at,
            issued_at + 3_600,
        );
        reg.include(ann, BASE_NOW).unwrap();
        let lists = vec![reg.publish(BASE_NOW).unwrap()];
        let rows = attributed_search(&lists, "", None, query_now);
        prop_assert_eq!(rows.len(), 1);
        let f = rows[0].freshness(query_now);
        prop_assert_eq!(f.seq, 3);
        prop_assert_eq!(f.issued_at, issued_at);
        prop_assert_eq!(f.age, 0);
    }
}

#[test]
fn empty_registry_list_defaults_staleness_bound_to_max_lifetime() {
    let mut reg = make_registry(9);
    let published = reg.publish(BASE_NOW).unwrap();
    assert_eq!(staleness_bound(&published.list), MAX_LIFETIME_SECONDS);
}
