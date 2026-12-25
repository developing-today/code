//! Property-based invariants for `instance_pool` hosting-shape graduation and `world::clock`.

use std::collections::BTreeSet;
use std::str::FromStr;
use std::time::Duration;

use id_worlds::instance_pool::{
    GraduationError, GraduationSnapshot, HostingShape, verify_graduation_invariants,
};
use id_worlds::world::clock::{Clock, ManualClock, SystemClock};
use proptest::prelude::*;

fn shape_strategy() -> impl Strategy<Value = HostingShape> {
    prop_oneof![
        Just(HostingShape::SoloLan),
        Just(HostingShape::FriendTicket),
        Just(HostingShape::CommunityHub),
        Just(HostingShape::HostedBackstop),
    ]
}

fn non_empty_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._/-]{0,23}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn hosting_shape_parse_roundtrip_and_monotonic_obligations(
        shape in shape_strategy(),
        bad_raw in "[a-z]{12,18}",
    ) {
        let parsed = HostingShape::from_str(shape.as_str());
        prop_assert_eq!(parsed, Ok(shape));

        let ob = shape.obligations();
        prop_assert_eq!(ob.shape, shape);
        prop_assert!(ob.allows_custom_encrypted_relay);
        prop_assert!(ob.preserves_world_id_on_graduation);

        match shape {
            HostingShape::SoloLan => {
                prop_assert!(!ob.requires_endpoint_ticket);
                prop_assert!(!ob.supports_multi_instance_pool);
                prop_assert!(!ob.requires_central_hosted_custody);
            }
            HostingShape::FriendTicket => {
                prop_assert!(ob.requires_endpoint_ticket);
                prop_assert!(!ob.supports_multi_instance_pool);
                prop_assert!(!ob.requires_central_hosted_custody);
            }
            HostingShape::CommunityHub => {
                prop_assert!(ob.requires_endpoint_ticket);
                prop_assert!(ob.supports_multi_instance_pool);
                prop_assert!(!ob.requires_central_hosted_custody);
            }
            HostingShape::HostedBackstop => {
                prop_assert!(ob.requires_endpoint_ticket);
                prop_assert!(ob.supports_multi_instance_pool);
                prop_assert!(ob.requires_central_hosted_custody);
            }
        }

        let json = serde_json::to_string(&ob);
        prop_assert!(json.is_ok());
        if let Ok(encoded) = json {
            let decoded: Result<id_worlds::instance_pool::ShapeObligations, _> =
                serde_json::from_str(&encoded);
            prop_assert_eq!(decoded.ok(), Some(ob));
        }

        let unknown = format!("invalid-{bad_raw}");
        prop_assert!(HostingShape::from_str(&unknown).is_err());
    }

    #[test]
    fn graduation_invariants_accept_shape_change_and_reject_drift(
        world_id in non_empty_id_strategy(),
        other_world_id in non_empty_id_strategy(),
        schema in non_empty_id_strategy(),
        other_schema in non_empty_id_strategy(),
        caps in proptest::collection::btree_set(non_empty_id_strategy(), 0..6),
        extra_cap in non_empty_id_strategy(),
        before_shape in shape_strategy(),
        after_shape in shape_strategy(),
    ) {
        prop_assume!(world_id != other_world_id);
        prop_assume!(schema != other_schema);
        prop_assume!(!caps.contains(&extra_cap));

        let before = GraduationSnapshot {
            world_id: world_id.clone(),
            journal_schema: schema.clone(),
            capabilities: caps.clone(),
            shape: before_shape,
        };
        let after = GraduationSnapshot {
            world_id: world_id.clone(),
            journal_schema: schema.clone(),
            capabilities: caps.clone(),
            shape: after_shape,
        };
        prop_assert_eq!(verify_graduation_invariants(&before, &after), Ok(()));

        let mut empty_world = after.clone();
        empty_world.world_id = "   ".to_owned();
        prop_assert_eq!(
            verify_graduation_invariants(&before, &empty_world),
            Err(GraduationError::EmptyField { field: "world_id" })
        );

        let mut empty_schema = after.clone();
        empty_schema.journal_schema = String::new();
        prop_assert_eq!(
            verify_graduation_invariants(&before, &empty_schema),
            Err(GraduationError::EmptyField {
                field: "journal_schema",
            })
        );

        let mut changed_world = after.clone();
        changed_world.world_id = other_world_id.clone();
        prop_assert_eq!(
            verify_graduation_invariants(&before, &changed_world),
            Err(GraduationError::WorldIdChanged {
                before: world_id,
                after: other_world_id,
            })
        );

        let mut changed_schema = after.clone();
        changed_schema.journal_schema = other_schema.clone();
        prop_assert_eq!(
            verify_graduation_invariants(&before, &changed_schema),
            Err(GraduationError::JournalSchemaChanged {
                before: schema,
                after: other_schema,
            })
        );

        let mut changed_caps = after;
        let mut drifted: BTreeSet<String> = caps;
        drifted.insert(extra_cap);
        changed_caps.capabilities = drifted;
        prop_assert_eq!(
            verify_graduation_invariants(&before, &changed_caps),
            Err(GraduationError::CapabilitiesChanged)
        );
    }

    #[test]
    fn manual_clock_monotonicity_saturation_and_dual_face_lockstep(
        epoch_ms in 0u64..10_000_000_000u64,
        steps in proptest::collection::vec(0u64..1_000_000u64, 1..16),
    ) {
        let clock = ManualClock::new(epoch_ms);
        let start_instant = clock.now_instant();
        let mut total_ms = 0u64;

        for step in steps {
            let prev_ms = clock.now_ms();
            let prev_inst = clock.now_instant();
            clock.advance(step);
            total_ms = total_ms.saturating_add(step);

            prop_assert!(clock.now_ms() >= prev_ms);
            prop_assert!(clock.now_instant() >= prev_inst);
            prop_assert_eq!(clock.now_ms(), epoch_ms.saturating_add(total_ms));
            prop_assert_eq!(
                clock.now_instant().saturating_duration_since(start_instant),
                Duration::from_millis(total_ms)
            );
        }

        // Advancing by u64::MAX must saturate now_ms without wrapping backward.
        clock.advance(u64::MAX);
        prop_assert_eq!(clock.now_ms(), u64::MAX);
        prop_assert!(SystemClock.now_ms() > 0);
    }
}
