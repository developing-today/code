//! Cross-module property-based tests for `registry`, `registry_query`, and `registry_view`
//! (Refs #1068, #10707, #10712, #18467, #18468, #18855).

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::registry::{Registry, SignedRegistryList};
use id_sync::registry_query::{Standing, attributed_search, list_freshness};
use id_sync::registry_view::{RegistryFilter, SHORT_ID_CHARS, normalized_name, query};
use proptest::prelude::*;

#[path = "support/property.rs"]
mod property;
use property::failed;

fn make_signed_world(
    world_key: &SigningKey,
    name: String,
    tag: String,
    occupancy: Occupancy,
    issued_at: u64,
    lifetime: u64,
    seq: u64,
) -> Result<SignedAnnouncement, TestCaseError> {
    let ann = Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name,
        description: "registry property test world".to_owned(),
        subject: Subject::Endpoint {
            node_id: world_key.verifying_key().to_bytes(),
            relay: None,
        },
        occupancy,
        tags: vec![tag],
        visibility: Visibility::Listed,
        issued_at,
        expires_at: issued_at + lifetime,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(world_key, ann)
        .map_err(failed("valid listed announcement signs"))
}

proptest! {
    #[test]
    fn registry_publish_roundtrip_and_delist_tombstone(
        reg_seed in any::<[u8; 32]>(),
        world_seed in any::<[u8; 32]>(),
        name in "[a-zA-Z0-9 _-]{1,24}",
        tag in "[a-z0-9]{1,12}",
        issued_at in 1_000u64..100_000_000,
        lifetime in 10u64..=MAX_LIFETIME_SECONDS,
        seq in 1u64..10_000,
    ) {
        let reg_key = SigningKey::from_bytes(&reg_seed);
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();

        let mut reg = Registry::new(reg_key.clone(), "open test policy").map_err(failed("Registry::new succeeds"))?;
        let signed = make_signed_world(&world_key, name, tag, Occupancy::HasRoom, issued_at, lifetime, seq)?;
        reg.include(signed, issued_at).map_err(failed("include succeeds"))?;

        let published = reg.publish(issued_at).map_err(failed("publish succeeds"))?;
        prop_assert!(published.verify().is_ok());
        prop_assert!(published.verify_from(&reg.registry_key()).is_ok());
        prop_assert!(published.list.entry(&world_id).is_some());
        prop_assert!(published.list.tombstone(&world_id).is_none());

        let bytes = published.to_bytes().map_err(failed("to_bytes succeeds"))?;
        let decoded = SignedRegistryList::from_bytes(&bytes).map_err(failed("from_bytes round-trips"))?;
        prop_assert_eq!(decoded, published);

        reg.delist(world_id, "policy test removal", issued_at + 1)
            .map_err(failed("delist succeeds"))?;
        let after_delist = reg.publish(issued_at + 1).map_err(failed("second publish succeeds"))?;
        prop_assert!(after_delist.list.entry(&world_id).is_none());
        prop_assert!(after_delist.list.tombstone(&world_id).is_some());
    }

    #[test]
    fn attributed_search_selects_highest_seq_and_reports_standings(
        reg_a_seed in any::<[u8; 32]>(),
        reg_b_seed in any::<[u8; 32]>(),
        world_seed in any::<[u8; 32]>(),
        name in "[a-zA-Z0-9]{2,16}",
        tag in "[a-z0-9]{2,10}",
        issued_at in 1_000u64..100_000_000,
        seq_low in 1u64..5_000,
        seq_bump in 1u64..500,
        age_delta in 0u64..60,
    ) {
        prop_assume!(reg_a_seed != reg_b_seed);
        let reg_a_key = SigningKey::from_bytes(&reg_a_seed);
        let reg_b_key = SigningKey::from_bytes(&reg_b_seed);
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();

        let seq_high = seq_low + seq_bump;
        let now = issued_at + age_delta;

        let mut reg_a = Registry::new(reg_a_key, "registry A").map_err(failed("reg_a"))?;
        let mut reg_b = Registry::new(reg_b_key, "registry B").map_err(failed("reg_b"))?;

        let ann_low = make_signed_world(&world_key, name.clone(), tag.clone(), Occupancy::HasRoom, issued_at, 3600, seq_low)?;
        let ann_high = make_signed_world(&world_key, name.clone(), tag.clone(), Occupancy::NearFull, issued_at, 3600, seq_high)?;

        reg_a.include(ann_low, issued_at).map_err(failed("reg_a include"))?;
        reg_b.include(ann_high, issued_at).map_err(failed("reg_b include"))?;

        let list_a = reg_a.publish(now).map_err(failed("publish A"))?;
        let list_b = reg_b.publish(now).map_err(failed("publish B"))?;

        prop_assert!(list_freshness(&list_a, now).is_ok());
        prop_assert!(list_freshness(&list_b, now).is_ok());

        let lists = [list_a, list_b];
        let rows = attributed_search(&lists, "", None, now);
        prop_assert_eq!(rows.len(), 1);
        let row = &rows[0];
        prop_assert_eq!(row.shown.announcement.announcement.world_id, world_id);
        prop_assert_eq!(row.shown.announcement.announcement.seq, seq_high);
        prop_assert_eq!(row.freshness(now).age, now.saturating_sub(issued_at));
        prop_assert_eq!(row.listed_by().len(), 2);
        prop_assert!(matches!(row.attribution[0].1, Standing::Listed { seq, .. } if seq == seq_low), "expected Listed");
        prop_assert!(matches!(row.attribution[1].1, Standing::Listed { seq, .. } if seq == seq_high), "expected Listed");

        // Registry view query with matching filter keeps the row; mismatched occupancy filters it out.
        let matching_filter = RegistryFilter {
            q: name.to_lowercase(),
            tag: Some(tag.to_uppercase()),
            occupancy: Some(Occupancy::NearFull),
        };
        let view = query(&lists, &matching_filter, now);
        prop_assert_eq!(view.rows.len(), 1);
        prop_assert_eq!(SHORT_ID_CHARS, 12);

        let mismatch_filter = RegistryFilter {
            q: String::new(),
            tag: None,
            occupancy: Some(Occupancy::Full),
        };
        let empty_view = query(&lists, &mismatch_filter, now);
        prop_assert!(empty_view.rows.is_empty());
    }

    #[test]
    fn registry_view_normalized_name_is_idempotent(raw in "[a-zA-Z0-9 _-]{0,40}") {
        let once = normalized_name(&raw);
        let twice = normalized_name(&once);
        prop_assert_eq!(once, twice);
    }
}
