//! Cross-module property-based tests for `registry_query` and `registry_view`
//! (Run 44, `20261224-021404`, Refs #4406).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::Registry;
use id_sync::registry_query::{Standing, fresh_search, list_freshness, staleness_bound};
use id_sync::registry_view::{
    DetailError, RegistryFilter, SHORT_ID_CHARS, StandingView, detail, normalized_name, query,
};
use proptest::prelude::*;

fn make_world(
    seed: [u8; 32],
    name: String,
    tag: String,
    occupancy: Occupancy,
    seq: u64,
    issued_at: u64,
    expires_at: u64,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&seed);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name,
            description: "registry property test world".to_owned(),
            subject: Subject::Endpoint {
                node_id: [9_u8; 32],
                relay: None,
            },
            occupancy,
            tags: vec![tag],
            visibility: Visibility::Listed,
            issued_at,
            expires_at,
            seq,
            facts_hash: None,
        },
    )
    .unwrap()
}

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

proptest! {
    #[test]
    fn normalized_name_is_idempotent_and_collapses_ascii_whitespace(
        raw in "[A-Za-z0-9 \t\n]{0,40}"
    ) {
        let once = normalized_name(&raw);
        let twice = normalized_name(&once);
        prop_assert_eq!(&once, &twice);
        prop_assert!(!once.starts_with(' '));
        prop_assert!(!once.ends_with(' '));
        prop_assert!(!once.contains("  "));
        prop_assert!(once.chars().all(|c| !c.is_ascii_uppercase()));
    }

    #[test]
    fn list_freshness_boundary_matches_staleness_bound(
        reg_seed in prop::array::uniform32(any::<u8>()),
        world_seed in prop::array::uniform32(any::<u8>()),
        published_at in 1_000_000_u64..1_900_000_000,
        lifetime in 60_u64..7_200,
        age_delta in 0_u64..7_200,
    ) {
        let mut reg = Registry::new(SigningKey::from_bytes(&reg_seed), "open policy").unwrap();
        let ann = make_world(
            world_seed,
            "harbor".to_owned(),
            "calm".to_owned(),
            Occupancy::HasRoom,
            1,
            published_at - 30,
            published_at - 30 + lifetime,
        );
        reg.include(ann, published_at - 10).unwrap();
        let signed_list = reg.publish(published_at).unwrap();

        let bound = staleness_bound(&signed_list.list);
        prop_assert_eq!(bound, lifetime);

        // At exact boundary (copy_age == bound), list is still fresh.
        let at_bound = list_freshness(&signed_list, published_at + bound).unwrap();
        prop_assert_eq!(at_bound.copy_age, bound);

        // Past boundary (copy_age > bound), list is refused as stale.
        let stale_now = published_at + bound + 1 + age_delta;
        let err = list_freshness(&signed_list, stale_now).unwrap_err();
        prop_assert_eq!(err.bound, bound);
        prop_assert_eq!(err.list.copy_age, bound + 1 + age_delta);
    }

    #[test]
    fn fresh_search_and_registry_view_query_agree_on_serving_and_filtering(
        reg_seed in prop::array::uniform32(any::<u8>()),
        world_seed in prop::array::uniform32(any::<u8>()),
        name in "[a-z][a-z0-9]{2,12}",
        tag in "[a-z]{3,10}",
        occ in arb_occupancy(),
        now in 1_500_000_000_u64..1_800_000_000,
    ) {
        let mut reg = Registry::new(SigningKey::from_bytes(&reg_seed), "test policy").unwrap();
        let ann = make_world(
            world_seed,
            name.clone(),
            tag.clone(),
            occ,
            2,
            now - 60,
            now + 3_600,
        );
        reg.include(ann, now - 30).unwrap();
        let list = reg.publish(now - 10).unwrap();
        let lists = vec![list];

        let search = fresh_search(&lists, &name, Some(occ), now);
        prop_assert_eq!(search.lists.len(), 1);
        prop_assert!(search.refused.is_empty());
        prop_assert_eq!(search.rows.len(), 1);

        let filter = RegistryFilter {
            q: name.to_ascii_uppercase(),
            tag: Some(tag.to_ascii_uppercase()),
            occupancy: Some(occ),
        };
        let view = query(&lists, &filter, now);
        prop_assert_eq!(view.lists.len(), 1);
        prop_assert!(view.refused.is_empty());
        prop_assert_eq!(view.rows.len(), 1);
        prop_assert_eq!(view.rows[0].world_id_short.len(), SHORT_ID_CHARS);
        prop_assert!(view.rows[0].world_id.starts_with(&view.rows[0].world_id_short));

        // Unique detail lookup by short_id succeeds; non-hex input fails with NotHex.
        let det = detail(&lists, &view.rows[0].world_id_short, now).unwrap();
        prop_assert_eq!(det.rows.len(), 1);
        prop_assert_eq!(&det.rows[0].world_id, &view.rows[0].world_id);

        let bad_hex = detail(&lists, "not-hex-xyz!", now).unwrap_err();
        prop_assert!(matches!(bad_hex, DetailError::NotHex(_)));
    }

    #[test]
    fn standing_view_conversion_and_json_roundtrip(
        seq in 1_u64..10_000,
        ts in 1_000_u64..2_000_000_000,
        reg_seq in 1_u64..10_000,
        reason in "[a-z ]{1,24}",
    ) {
        let cases = [
            Standing::Listed {
                seq,
                included_at: ts,
                registry_seq: reg_seq,
            },
            Standing::Delisted {
                removed_at: ts,
                reason,
                registry_seq: reg_seq,
            },
            Standing::Silent,
        ];
        for standing in &cases {
            let view = StandingView::from(standing);
            let encoded = serde_json::to_string(&view).unwrap();
            let decoded: StandingView = serde_json::from_str(&encoded).unwrap();
            prop_assert_eq!(decoded, view);
        }
    }
}
