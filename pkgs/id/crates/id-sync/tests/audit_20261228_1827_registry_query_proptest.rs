//! Property-based audit suite for `id_sync::registry_query` (Run 1827).
//!
//! Covers `attributed_search()` union/highest-seq arbitration and `(name, world_id)`
//! ordering, `AttributedRow::freshness()` saturating age computation, `listed_by()`
//! consistency, `staleness_bound()`, `list_freshness()`, and `fresh_search()` stale-list
//! refusal invariants.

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
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

fn sign_world(
    seed: u8,
    name: &str,
    seq: u64,
    occupancy: Occupancy,
    issued_at: u64,
    expires_at: u64,
) -> Option<SignedAnnouncement> {
    let key = SigningKey::from_bytes(&[seed; 32]);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: name.to_owned(),
            description: format!("desc {name}"),
            subject: Subject::Endpoint {
                node_id: [seed; 32],
                relay: None,
            },
            occupancy,
            tags: vec!["federation".to_owned()],
            visibility: Visibility::Listed,
            issued_at,
            expires_at,
            seq,
            facts_hash: None,
        },
    )
    .ok()
}

fn reg_key(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

proptest! {
    #[test]
    fn attributed_search_shows_highest_seq_and_orders_by_name_then_world_id(
        seq_a in 1_u64..1000_u64,
        seq_b in 1_u64..1000_u64,
        occ in arb_occupancy(),
        ask_now_offset in 0_u64..500_u64,
    ) {
        let Ok(mut reg_a) = Registry::new(SigningKey::from_bytes(&[1_u8; 32]), "reg-a") else {
            return Err(TestCaseError::fail("reg_a must construct"));
        };
        let Ok(mut reg_b) = Registry::new(SigningKey::from_bytes(&[2_u8; 32]), "reg-b") else {
            return Err(TestCaseError::fail("reg_b must construct"));
        };

        let Some(w1_a) = sign_world(11, "alpha", seq_a, occ, BASE_NOW - 100, BASE_NOW + 3_600) else {
            return Err(TestCaseError::fail("w1_a must sign"));
        };
        let Some(w1_b) = sign_world(11, "alpha", seq_b, occ, BASE_NOW - 100, BASE_NOW + 3_600) else {
            return Err(TestCaseError::fail("w1_b must sign"));
        };
        let Some(w2_b) = sign_world(12, "beta", 1, occ, BASE_NOW - 100, BASE_NOW + 3_600) else {
            return Err(TestCaseError::fail("w2_b must sign"));
        };

        prop_assert!(reg_a.include(w1_a, BASE_NOW - 50).is_ok());
        prop_assert!(reg_b.include(w1_b, BASE_NOW - 40).is_ok());
        prop_assert!(reg_b.include(w2_b, BASE_NOW - 30).is_ok());

        let Ok(list_a) = reg_a.publish(BASE_NOW - 10) else {
            return Err(TestCaseError::fail("reg_a must publish"));
        };
        let Ok(list_b) = reg_b.publish(BASE_NOW - 10) else {
            return Err(TestCaseError::fail("reg_b must publish"));
        };
        let lists = vec![list_a, list_b];

        let query_now = BASE_NOW + ask_now_offset;
        let rows = attributed_search(&lists, "", Some(occ), query_now);
        prop_assert_eq!(rows.len(), 2);
        prop_assert_eq!(rows[0].shown.announcement.announcement.name.as_str(), "alpha");
        prop_assert_eq!(rows[1].shown.announcement.announcement.name.as_str(), "beta");

        // Highest seq wins for the shared world.
        prop_assert_eq!(rows[0].shown.announcement.announcement.seq, seq_a.max(seq_b));
        prop_assert_eq!(rows[0].listed_by(), vec![reg_key(1), reg_key(2)]);
        prop_assert_eq!(rows[1].listed_by(), vec![reg_key(2)]);

        // First registry is Silent on beta.
        prop_assert_eq!(rows[1].attribution[0].0, reg_key(1));
        prop_assert_eq!(&rows[1].attribution[0].1, &Standing::Silent);

        // Freshness age saturates cleanly without underflow even for timestamps before issued_at.
        let f_before = rows[0].freshness(0);
        prop_assert_eq!(f_before.age, 0);
        let f_now = rows[0].freshness(query_now);
        prop_assert_eq!(f_now.seq, seq_a.max(seq_b));
        prop_assert_eq!(f_now.age, query_now.saturating_sub(BASE_NOW - 100));
    }

    #[test]
    fn fresh_search_enforces_staleness_bound_and_excludes_stale_lists(
        lifetime in 60_u64..3_600_u64,
        extra_age in 1_u64..1_000_u64,
    ) {
        let Ok(mut fresh_reg) = Registry::new(SigningKey::from_bytes(&[3_u8; 32]), "fresh") else {
            return Err(TestCaseError::fail("fresh_reg must construct"));
        };
        let Ok(mut stale_reg) = Registry::new(SigningKey::from_bytes(&[4_u8; 32]), "stale") else {
            return Err(TestCaseError::fail("stale_reg must construct"));
        };

        let issued = BASE_NOW;
        let expires = BASE_NOW + lifetime;
        // The fresh copy is published at check time (below), so its world
        // must still be live then: Registry::publish drops announcements
        // with now >= expires_at (registry.rs:489-491; production test
        // publishing_drops_expired_announcements_without_a_tombstone,
        // registry.rs:868). Its lifetime therefore spans past check_now.
        let fresh_expires = BASE_NOW + lifetime + extra_age + 1;
        let check_now = BASE_NOW + lifetime + extra_age;
        let Some(w_fresh) = sign_world(21, "harbor", 1, Occupancy::HasRoom, issued, fresh_expires) else {
            return Err(TestCaseError::fail("w_fresh must sign"));
        };
        let Some(w_stale) = sign_world(22, "reef", 1, Occupancy::HasRoom, issued, expires) else {
            return Err(TestCaseError::fail("w_stale must sign"));
        };

        prop_assert!(fresh_reg.include(w_fresh, issued).is_ok());
        prop_assert!(stale_reg.include(w_stale, issued).is_ok());

        let Ok(fresh_list) = fresh_reg.publish(check_now) else {
            return Err(TestCaseError::fail("fresh_reg must publish"));
        };
        let Ok(stale_list) = stale_reg.publish(BASE_NOW) else {
            return Err(TestCaseError::fail("stale_reg must publish"));
        };

        prop_assert_eq!(staleness_bound(&fresh_list.list), lifetime + extra_age + 1);
        prop_assert_eq!(staleness_bound(&stale_list.list), lifetime);

        // At exact bound, stale_list is still fresh; past bound it is refused.
        prop_assert!(list_freshness(&stale_list, BASE_NOW + lifetime).is_ok());
        let err = list_freshness(&stale_list, check_now);
        prop_assert!(err.is_err());
        if let Err(stale) = err {
            prop_assert_eq!(stale.bound, lifetime);
            prop_assert_eq!(stale.list.copy_age, lifetime + extra_age);
            prop_assert!(!stale.to_string().is_empty());
        }

        let lists = vec![fresh_list, stale_list];
        let res = fresh_search(&lists, "", None, check_now);
        prop_assert_eq!(res.lists.len(), 1);
        prop_assert_eq!(res.lists[0].registry_key, reg_key(3));
        prop_assert_eq!(res.refused.len(), 1);
        prop_assert_eq!(res.refused[0].list.registry_key, reg_key(4));
        // Refused list must not appear in any returned row attribution.
        for row in &res.rows {
            prop_assert_eq!(row.attribution.len(), 1);
            prop_assert_eq!(row.attribution[0].0, reg_key(3));
        }
    }
}

#[test]
fn empty_registry_list_uses_max_lifetime_staleness_bound() {
    let reg = Registry::new(SigningKey::from_bytes(&[9_u8; 32]), "empty");
    assert!(reg.is_ok());
    if let Ok(mut r) = reg {
        let published = r.publish(BASE_NOW);
        assert!(published.is_ok());
        if let Ok(list) = published {
            assert_eq!(staleness_bound(&list.list), MAX_LIFETIME_SECONDS);
            assert!(list_freshness(&list, BASE_NOW + MAX_LIFETIME_SECONDS).is_ok());
            assert!(list_freshness(&list, BASE_NOW + MAX_LIFETIME_SECONDS + 1).is_err());
        }
    }
}
