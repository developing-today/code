#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Cross-module property-based tests for `registry` and `registry_view`
//! (Run 55, Refs #4406).

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::registry::{Registry, SignedRegistryList};
use id_sync::registry_view::{
    DetailError, RegistryFilter, SHORT_ID_CHARS, detail, normalized_name, query, statements,
};
use proptest::prelude::*;

fn make_announcement(
    world_key: &SigningKey,
    name: &str,
    description: &str,
    tags: Vec<String>,
    occupancy: Occupancy,
    issued_at: u64,
    lifetime: u64,
    seq: u64,
) -> SignedAnnouncement {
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
        tags,
        visibility: Visibility::Listed,
        issued_at,
        expires_at: issued_at.saturating_add(lifetime),
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(world_key, ann).expect("announcement signs cleanly")
}

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_registry_publish_bytes_roundtrip_resume_and_tamper_rejection(
        reg_seed in 1u8..80,
        other_reg_seed in 81u8..160,
        world_seed in 161u8..240,
        issued_at in 1_000u64..50_000,
        lifetime in 60u64..3_600,
        occ in arb_occupancy(),
    ) {
        let reg_key = SigningKey::from_bytes(&[reg_seed; 32]);
        let other_key = SigningKey::from_bytes(&[other_reg_seed; 32]);
        let world_key = SigningKey::from_bytes(&[world_seed; 32]);
        let world_id = world_key.verifying_key().to_bytes();

        let ann = make_announcement(
            &world_key,
            "Meadow",
            "Peaceful test world",
            vec!["cozy".to_owned()],
            occ,
            issued_at,
            lifetime,
            1,
        );

        let mut reg = Registry::new(reg_key.clone(), "community open list").unwrap();
        let seq = reg.include(ann, issued_at + 1).unwrap();
        prop_assert!(seq >= 1);
        let published = reg.publish(issued_at + 2).unwrap();

        // Wire round-trip and verification.
        let bytes = published.to_bytes().unwrap();
        let decoded = SignedRegistryList::from_bytes(&bytes).unwrap();
        prop_assert_eq!(decoded.clone(), published);
        prop_assert!(decoded.verify().is_ok());
        prop_assert!(decoded.verify_from(&reg.registry_key()).is_ok());
        prop_assert!(decoded.verify_from(&other_key.verifying_key().to_bytes()).is_err());
        prop_assert!(decoded.list.entry(&world_id).is_some());
        prop_assert_eq!(decoded.list.live_entries(issued_at + 3).count(), 1);
        prop_assert_eq!(decoded.list.live_entries(issued_at + lifetime).count(), 0);

        // Resume preserves state and allows delist -> tombstone.
        let mut resumed = Registry::resume(reg_key, &decoded).unwrap();
        resumed.delist(world_id, "archived", issued_at + 4).unwrap();
        let snap2 = resumed.publish(issued_at + 5).unwrap();
        prop_assert!(snap2.list.entry(&world_id).is_none());
        prop_assert!(snap2.list.tombstone(&world_id).is_some());
    }

    #[test]
    fn prop_registry_view_query_lookalikes_detail_and_statements(
        reg_seed in 1u8..60,
        w1_seed in 61u8..120,
        w2_seed in 121u8..180,
        issued_at in 2_000u64..40_000,
        lifetime in 120u64..3_600,
        occ in arb_occupancy(),
    ) {
        let reg_key = SigningKey::from_bytes(&[reg_seed; 32]);
        let w1_key = SigningKey::from_bytes(&[w1_seed; 32]);
        let w2_key = SigningKey::from_bytes(&[w2_seed; 32]);

        let a1 = make_announcement(
            &w1_key,
            "Starlight Hub",
            "first hub",
            vec!["hub".to_owned()],
            occ,
            issued_at,
            lifetime,
            1,
        );
        // Same normalized name (extra spaces + different case) triggers lookalike detection.
        let a2 = make_announcement(
            &w2_key,
            "  starlight   hub ",
            "second hub",
            vec!["hub".to_owned()],
            occ,
            issued_at + 1,
            lifetime,
            1,
        );

        let mut reg = Registry::new(reg_key, "curated hubs").unwrap();
        reg.include(a1, issued_at + 2).unwrap();
        reg.include(a2, issued_at + 2).unwrap();
        let list = reg.publish(issued_at + 3).unwrap();

        let filter = RegistryFilter {
            q: "starlight".to_owned(),
            tag: Some("hub".to_owned()),
            occupancy: Some(occ),
        };
        let now = issued_at + 10;
        let view = query(&[list.clone()], &filter, now);

        prop_assert_eq!(view.now, now);
        prop_assert_eq!(view.lists.len(), 1);
        prop_assert!(view.refused.is_empty());
        prop_assert_eq!(view.rows.len(), 2);

        for row in &view.rows {
            prop_assert_eq!(row.world_id_short.len(), SHORT_ID_CHARS);
            prop_assert_eq!(row.lookalikes.len(), 1);
            prop_assert_eq!(row.attribution.len(), 1);
        }

        // Known world_id resolves via detail(); unknown hex returns UnknownWorld.
        let first_id = &view.rows[0].world_id;
        let det = detail(&[list.clone()], first_id, now).expect("detail resolves");
        prop_assert_eq!(&det.rows[0].world_id, first_id);

        let unknown = detail(&[list.clone()], &"00".repeat(32), now);
        prop_assert!(matches!(unknown, Err(DetailError::NotFound(_))));

        // statements() returns one RegistryStatement per live listed world.
        let (stmts, refused) = statements(&[list], now);
        prop_assert_eq!(stmts.len(), 1);
        prop_assert!(refused.is_empty());
    }

    #[test]
    fn prop_normalized_name_is_idempotent_and_collapses_whitespace(
        raw in "[A-Za-z0-9 \t\n]{0,48}",
    ) {
        let once = normalized_name(&raw);
        let twice = normalized_name(&once);
        prop_assert_eq!(&once, &twice);
        prop_assert!(!once.starts_with(' '));
        prop_assert!(!once.ends_with(' '));
        prop_assert!(!once.contains("  "));
    }
}
