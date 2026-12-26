#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_sync::registry_query` (Run 72 audit, Refs #4406, Refs #20785).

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

fn make_world(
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
                node_id: [8; 32],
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
    .expect("valid test announcement")
}

fn make_registry(seed: u8) -> Registry {
    Registry::new(SigningKey::from_bytes(&[seed; 32]), "audit registry")
        .expect("valid test registry")
}

fn reg_key(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

fn world_id(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

proptest! {
    #[test]
    fn attributed_search_picks_highest_seq_and_preserves_registry_order(
        seq_a in 1u64..=10_000,
        seq_b in 1u64..=10_000,
        reg_a_seed in 1u8..=100,
        reg_b_seed in 101u8..=200,
        world_seed in 201u8..=250,
    ) {
        let mut a = make_registry(reg_a_seed);
        a.include(
            make_world(world_seed, "harbor", seq_a, Occupancy::HasRoom, BASE_NOW - 60, BASE_NOW + 3_600),
            BASE_NOW - 50,
        )
        .expect("include a");

        let mut b = make_registry(reg_b_seed);
        b.include(
            make_world(world_seed, "harbor", seq_b, Occupancy::HasRoom, BASE_NOW - 60, BASE_NOW + 3_600),
            BASE_NOW - 40,
        )
        .expect("include b");

        let lists = vec![
            a.publish(BASE_NOW - 10).expect("publish a"),
            b.publish(BASE_NOW - 10).expect("publish b"),
        ];

        let rows = attributed_search(&lists, "", None, BASE_NOW);
        prop_assert_eq!(rows.len(), 1);
        prop_assert_eq!(rows[0].shown.announcement.announcement.seq, seq_a.max(seq_b));
        prop_assert_eq!(rows[0].attribution.len(), 2);
        prop_assert_eq!(rows[0].attribution[0].0, reg_key(reg_a_seed));
        prop_assert_eq!(rows[0].attribution[1].0, reg_key(reg_b_seed));
        prop_assert_eq!(
            rows[0].listed_by(),
            vec![reg_key(reg_a_seed), reg_key(reg_b_seed)]
        );
        match (&rows[0].attribution[0].1, &rows[0].attribution[1].1) {
            (Standing::Listed { seq: sa, .. }, Standing::Listed { seq: sb, .. }) => {
                prop_assert_eq!(*sa, seq_a);
                prop_assert_eq!(*sb, seq_b);
            }
            other => prop_assert!(false, "expected Listed/Listed, got {:?}", other),
        }
    }

    #[test]
    fn tombstone_is_opinion_never_veto_and_absent_registry_is_silent(
        reason in "[a-z][a-z0-9 ]{2,24}",
        seq in 1u64..=1_000,
    ) {
        let mut a = make_registry(1);
        a.include(
            make_world(11, "beacon", seq, Occupancy::HasRoom, BASE_NOW - 60, BASE_NOW + 3_600),
            BASE_NOW - 50,
        )
        .expect("include a");
        a.delist(world_id(11), &reason, BASE_NOW - 20)
            .expect("delist a");

        let mut b = make_registry(2);
        b.include(
            make_world(11, "beacon", seq, Occupancy::HasRoom, BASE_NOW - 60, BASE_NOW + 3_600),
            BASE_NOW - 40,
        )
        .expect("include b");

        let mut c = make_registry(3);

        let lists = vec![
            a.publish(BASE_NOW - 10).expect("publish a"),
            b.publish(BASE_NOW - 10).expect("publish b"),
            c.publish(BASE_NOW - 10).expect("publish c"),
        ];

        let rows = attributed_search(&lists, "beacon", Some(Occupancy::HasRoom), BASE_NOW);
        prop_assert_eq!(rows.len(), 1);
        prop_assert_eq!(rows[0].listed_by(), vec![reg_key(2)]);
        match &rows[0].attribution[0].1 {
            Standing::Delisted { reason: r, .. } => prop_assert_eq!(r, &reason),
            other => prop_assert!(false, "expected Delisted, got {:?}", other),
        }
        prop_assert!(matches!(rows[0].attribution[1].1, Standing::Listed { .. }), "expected Standing::Listed");
        prop_assert_eq!(&rows[0].attribution[2].1, &Standing::Silent);
    }

    #[test]
    fn row_freshness_age_saturates_without_underflow(
        issued_at in 10_000u64..=BASE_NOW,
        lifetime in 1u64..=MAX_LIFETIME_SECONDS,
        query_offset in 0u64..=10_000,
        before_issued in any::<bool>(),
    ) {
        let expires_at = issued_at.saturating_add(lifetime);
        let mut a = make_registry(4);
        a.include(
            make_world(12, "compass", 7, Occupancy::HasRoom, issued_at, expires_at),
            issued_at,
        )
        .expect("include a");
        let list = a.publish(issued_at).expect("publish a");

        let now = if before_issued {
            issued_at.saturating_sub(query_offset)
        } else {
            issued_at.saturating_add(query_offset.min(lifetime.saturating_sub(1)))
        };

        let lists = [list];
        let rows = attributed_search(&lists, "", None, now);
        prop_assert_eq!(rows.len(), 1);
        let f = rows[0].freshness(now);
        prop_assert_eq!(f.seq, 7);
        prop_assert_eq!(f.issued_at, issued_at);
        prop_assert_eq!(f.age, now.saturating_sub(issued_at));
    }

    #[test]
    fn staleness_bound_and_list_freshness_boundary(
        lifetime in 60u64..=MAX_LIFETIME_SECONDS,
        extra in 0u64..=1_000,
    ) {
        let published_at = BASE_NOW;
        let mut a = make_registry(5);
        a.include(
            make_world(13, "dock", 1, Occupancy::HasRoom, published_at, published_at + lifetime),
            published_at,
        )
        .expect("include a");
        let signed = a.publish(published_at).expect("publish a");

        let bound = staleness_bound(&signed.list);
        prop_assert_eq!(bound, lifetime);

        // At exactly published_at + bound, list is still fresh.
        let at_edge = list_freshness(&signed, published_at.saturating_add(bound));
        prop_assert!(at_edge.is_ok());
        prop_assert_eq!(at_edge.expect("fresh at edge").copy_age, bound);

        // Strictly past published_at + bound, list is refused as stale.
        let stale_now = published_at.saturating_add(bound).saturating_add(1).saturating_add(extra);
        let err = list_freshness(&signed, stale_now).expect_err("must be stale");
        prop_assert_eq!(err.bound, bound);
        prop_assert_eq!(err.list.copy_age, stale_now.saturating_sub(published_at));
        prop_assert!(err.to_string().contains("stale"));
    }

    #[test]
    fn fresh_search_refuses_stale_lists_and_orders_by_name_then_world_id(
        lifetime in 120u64..=3_600,
    ) {
        let mut fresh_reg = make_registry(6);
        fresh_reg
            .include(
                make_world(21, "zeta", 1, Occupancy::HasRoom, BASE_NOW - 10, BASE_NOW + lifetime),
                BASE_NOW - 5,
            )
            .expect("include zeta");
        fresh_reg
            .include(
                make_world(22, "alpha", 1, Occupancy::HasRoom, BASE_NOW - 10, BASE_NOW + lifetime),
                BASE_NOW - 5,
            )
            .expect("include alpha");
        let fresh_list = fresh_reg.publish(BASE_NOW).expect("publish fresh");

        let mut stale_reg = make_registry(7);
        stale_reg
            .include(
                make_world(23, "middle", 1, Occupancy::HasRoom, BASE_NOW - 5_000, BASE_NOW - 4_900),
                BASE_NOW - 4_950,
            )
            .expect("include stale");
        let stale_list = stale_reg.publish(BASE_NOW - 4_950).expect("publish stale");

        let lists = [fresh_list, stale_list];
        let res = fresh_search(&lists, "", None, BASE_NOW + 10);
        prop_assert_eq!(res.lists.len(), 1);
        prop_assert_eq!(res.refused.len(), 1);
        prop_assert_eq!(res.refused[0].list.registry_key, reg_key(7));
        prop_assert_eq!(res.rows.len(), 2);
        prop_assert_eq!(res.rows[0].shown.announcement.announcement.name.as_str(), "alpha");
        prop_assert_eq!(res.rows[1].shown.announcement.announcement.name.as_str(), "zeta");
        for row in &res.rows {
            prop_assert_eq!(row.attribution.len(), 1);
            prop_assert_eq!(row.attribution[0].0, reg_key(6));
        }
    }
}
