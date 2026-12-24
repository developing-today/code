//! Property-based tests for `instance_pool`, `instance_persistence`, and
//! `sandbox` (Wave 5 #9 audit, Refs #20785).

#![allow(missing_docs)]

use std::collections::BTreeSet;

use id_worlds::instance_persistence::{WorldPersistenceError, validate_hosted_backup_url};
use id_worlds::instance_pool::{
    GraduationError, GraduationSnapshot, HostingShape, verify_graduation_invariants,
};
use proptest::prelude::*;

fn shape_from_idx(idx: u8) -> HostingShape {
    match idx % 4 {
        0 => HostingShape::SoloLan,
        1 => HostingShape::FriendTicket,
        2 => HostingShape::CommunityHub,
        _ => HostingShape::HostedBackstop,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_hosting_shape_graduation_preserves_identity_schema_and_caps(
        world_id in "[a-z][a-z0-9_-]{0,20}",
        journal_schema in "id\\.journal/v[1-9]",
        caps in prop::collection::btree_set("[a-z_]{2,12}", 0..5),
        before_idx in 0u8..4u8,
        after_idx in 0u8..4u8,
    ) {
        let before_shape = shape_from_idx(before_idx);
        let after_shape = shape_from_idx(after_idx);
        prop_assert!(!before_shape.as_str().is_empty());
        prop_assert!(!after_shape.as_str().is_empty());

        let before = GraduationSnapshot {
            world_id: world_id.clone(),
            journal_schema: journal_schema.clone(),
            capabilities: caps.clone(),
            shape: before_shape,
        };
        let after = GraduationSnapshot {
            world_id: world_id.clone(),
            journal_schema: journal_schema.clone(),
            capabilities: caps.clone(),
            shape: after_shape,
        };
        prop_assert_eq!(verify_graduation_invariants(&before, &after), Ok(()));

        // Blank world_id or journal_schema must fail with EmptyField.
        let mut blank_world = after.clone();
        blank_world.world_id = "   ".to_owned();
        prop_assert_eq!(
            verify_graduation_invariants(&before, &blank_world),
            Err(GraduationError::EmptyField { field: "world_id" })
        );

        let mut blank_schema = after.clone();
        blank_schema.journal_schema = String::new();
        prop_assert_eq!(
            verify_graduation_invariants(&before, &blank_schema),
            Err(GraduationError::EmptyField {
                field: "journal_schema"
            })
        );

        // Mutating world_id, journal_schema, or capabilities must fail with exact error variant.
        let mut changed_world = after.clone();
        changed_world.world_id = format!("{world_id}-mut");
        prop_assert!(matches!(
            verify_graduation_invariants(&before, &changed_world),
            Err(GraduationError::WorldIdChanged { .. })
        ), "expected Err");

        let mut changed_schema = after.clone();
        changed_schema.journal_schema = format!("{journal_schema}-mut");
        prop_assert!(matches!(
            verify_graduation_invariants(&before, &changed_schema),
            Err(GraduationError::JournalSchemaChanged { .. })
        ), "expected Err");

        let mut changed_caps = after;
        let mut drifted: BTreeSet<String> = caps;
        drifted.insert("extra_cap_sentinel".to_owned());
        changed_caps.capabilities = drifted;
        prop_assert_eq!(
            verify_graduation_invariants(&before, &changed_caps),
            Err(GraduationError::CapabilitiesChanged)
        );
    }

    #[test]
    fn prop_validate_hosted_backup_url_enforces_https_or_loopback_and_rejects_unsafe(
        host in "[a-z]{3,12}\\.[a-z]{2,6}",
        seg in "[a-z0-9_-]{1,12}",
    ) {
        let https_url = format!("https://{host}/{seg}/");
        let ok_https = validate_hosted_backup_url(&https_url);
        prop_assert!(ok_https.is_ok());
        if let Ok(normalized) = ok_https {
            prop_assert!(!normalized.ends_with('/'));
            prop_assert!(normalized.starts_with("https://"));
        }

        // Loopback HTTP is explicitly permitted for local testing.
        let loopback = format!("http://127.0.0.1:8080/{seg}");
        prop_assert!(validate_hosted_backup_url(&loopback).is_ok());

        // Non-loopback HTTP, embedded credentials, queries, fragments, and backslashes must fail.
        for bad in [
            format!("http://{host}/{seg}"),
            format!("ftp://{host}/{seg}"),
            format!("https://user:pass@{host}/{seg}"),
            format!("https://{host}/{seg}?token=1"),
            format!("https://{host}/{seg}#frag"),
            format!("https://{host}\\{seg}"),
            String::new(),
        ] {
            prop_assert!(matches!(
                validate_hosted_backup_url(&bad),
                Err(WorldPersistenceError::InvalidHostedUrl { .. })
            ), "expected Err");
        }
    }
}
