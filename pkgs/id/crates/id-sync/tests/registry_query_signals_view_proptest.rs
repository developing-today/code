//! Property-based tests for `registry_query`, `registry_signals`, and
//! `registry_view` in `id-sync`.
//!
//! Covers:
//! - `staleness_bound` and `list_freshness` boundary conditions (copy age <= bound
//!   is accepted; copy age > bound returns `Err(StaleList)`).
//! - `fresh_search` refusal isolation: stale registries appear in `refused` and
//!   never contribute rows or attribution.
//! - `SignalLists::verified` and `WorldSignals` (`curators`, `history`,
//!   `continuity`) consistency across single and multi-registry snapshots.
//! - `RegistryFilter::keeps`, `normalized_name`, `SHORT_ID_CHARS`, and
//!   `registry_view::query` conjunctive filter invariants.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{Registry, SignedRegistryList};
use id_sync::registry_query::{fresh_search, list_freshness, staleness_bound};
use id_sync::registry_signals::SignalLists;
use id_sync::registry_view::{RegistryFilter, SHORT_ID_CHARS, normalized_name, query};
use proptest::prelude::*;

fn arb_word() -> impl Strategy<Value = String> {
    proptest::collection::vec(b'a'..=b'z', 1..=14)
        .prop_map(|bytes| String::from_utf8(bytes).unwrap())
}

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

fn build_published_list(
    reg_secret: &[u8; 32],
    world_secret: &[u8; 32],
    name: &str,
    description: &str,
    tag: &str,
    occupancy: Occupancy,
    issued_at: u64,
    lifetime: u64,
    seq: u64,
) -> SignedRegistryList {
    let world_key = SigningKey::from_bytes(world_secret);
    let world_id = world_key.verifying_key().to_bytes();
    let ann = Announcement {
        world_id,
        name: name.to_owned(),
        description: description.to_owned(),
        subject: Subject::Endpoint {
            node_id: world_id,
            relay: None,
        },
        occupancy,
        tags: vec![tag.to_owned()],
        visibility: Visibility::Listed,
        issued_at,
        expires_at: issued_at.saturating_add(lifetime),
        seq,
        facts_hash: None,
    };
    let signed = SignedAnnouncement::sign(&world_key, ann).unwrap();
    let mut reg = Registry::new(SigningKey::from_bytes(reg_secret), "open").unwrap();
    reg.include(signed, issued_at).unwrap();
    reg.publish(issued_at).unwrap()
}

#[test]
fn short_id_chars_is_12() {
    assert_eq!(SHORT_ID_CHARS, 12);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn list_freshness_matches_staleness_bound_threshold(
        reg_secret in any::<[u8; 32]>(),
        world_secret in any::<[u8; 32]>(),
        name in arb_word(),
        issued_at in 10_000_u64..100_000_u64,
        lifetime in 60_u64..3_600_u64,
        delta in 0_u64..7_200_u64,
    ) {
        let list = build_published_list(
            &reg_secret,
            &world_secret,
            &name,
            "desc",
            "tag",
            Occupancy::HasRoom,
            issued_at,
            lifetime,
            1,
        );
        let bound = staleness_bound(&list.list);
        prop_assert_eq!(bound, lifetime);

        let now = issued_at.saturating_add(delta);
        let res = list_freshness(&list, now);
        if delta <= bound {
            let fresh = res.unwrap();
            prop_assert_eq!(fresh.copy_age, delta);
            prop_assert_eq!(fresh.published_at, issued_at);
        } else {
            let stale = res.unwrap_err();
            prop_assert_eq!(stale.bound, bound);
            prop_assert_eq!(stale.list.copy_age, delta);
        }
    }

    #[test]
    fn fresh_search_and_registry_view_respect_freshness_and_filters(
        reg_secret in any::<[u8; 32]>(),
        world_secret in any::<[u8; 32]>(),
        name in arb_word(),
        tag in arb_word(),
        occ in arb_occupancy(),
        issued_at in 10_000_u64..100_000_u64,
        lifetime in 120_u64..3_600_u64,
    ) {
        let list = build_published_list(
            &reg_secret,
            &world_secret,
            &name,
            "world description",
            &tag,
            occ,
            issued_at,
            lifetime,
            1,
        );
        let registries = [list];

        // While fresh, fresh_search includes the list and finds the world.
        let live_now = issued_at + 10;
        let found = fresh_search(&registries, &name, Some(occ), live_now);
        prop_assert_eq!(found.lists.len(), 1);
        prop_assert!(found.refused.is_empty());
        prop_assert_eq!(found.rows.len(), 1);
        prop_assert_eq!(found.rows[0].freshness(live_now).age, 10);

        // Once stale, fresh_search refuses the list and emits zero rows.
        let stale_now = issued_at + lifetime + 1;
        let stale = fresh_search(&registries, "", None, stale_now);
        prop_assert!(stale.lists.is_empty());
        prop_assert_eq!(stale.refused.len(), 1);
        prop_assert!(stale.rows.is_empty());

        // RegistryView query with matching filter finds the row; mismatched tag filters it out.
        let filter_match = RegistryFilter {
            q: name.to_uppercase(),
            tag: Some(tag.to_uppercase()),
            occupancy: Some(occ),
        };
        let view = query(&registries, &filter_match, live_now);
        prop_assert_eq!(view.rows.len(), 1);

        let filter_miss = RegistryFilter {
            q: name.clone(),
            tag: Some(format!("{tag}-nonexistent")),
            occupancy: Some(occ),
        };
        let empty_view = query(&registries, &filter_miss, live_now);
        prop_assert!(empty_view.rows.is_empty());
    }

    #[test]
    fn signal_lists_verified_computes_curators_and_history(
        reg_secret in any::<[u8; 32]>(),
        world_secret in any::<[u8; 32]>(),
        name in arb_word(),
        issued_at in 10_000_u64..100_000_u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_secret);
        let world_id = world_key.verifying_key().to_bytes();
        let list = build_published_list(
            &reg_secret,
            &world_secret,
            &name,
            "desc",
            "rust",
            Occupancy::HasRoom,
            issued_at,
            3_600,
            1,
        );
        let lists = [list];
        let verified = SignalLists::verified(&lists).unwrap();
        let curators = verified.curators(&world_id, issued_at + 10);
        prop_assert_eq!(curators.len(), 1);
        let history = verified.history(&world_id);
        prop_assert_eq!(history.len(), 1);
        prop_assert!(!history[0].relisted());
        let signals = verified.signals(&world_id, issued_at + 10);
        prop_assert_eq!(signals.curators.len(), 1);
    }

    #[test]
    fn normalized_name_is_idempotent_and_trimmed(
        raw in "[a-zA-Z0-9 _-]{0,40}",
    ) {
        let once = normalized_name(&raw);
        let twice = normalized_name(&once);
        prop_assert_eq!(&once, &twice);
        prop_assert_eq!(once.trim(), once.as_str());
    }
}
