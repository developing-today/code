//! Property-based tests for `portal` mutual-grant/rate-window enforcement and
//! `platform_performance_fixture` ECS workload validation/determinism (run `125259z`).
//!
//! Refs #4403, #25105.

use id_caps::platform_performance_fixture::{
    ECS_WORKLOAD_FIXTURE_ID, ECS_WORKLOAD_FIXTURE_VERSION, EcsWorkloadFixture,
    PerformanceFixtureError,
};
use id_caps::portal::{
    MAX_PORTAL_MESSAGE_BYTES, PORTAL_DELIVER_ACTION, PORTAL_RATE_LIMIT, PORTAL_RATE_WINDOW_MS,
    PORTAL_SEND_ACTION, PortalGrantState, PortalGrants, PortalRateWindow, PortalRefusal,
    audit_for_deliver, audit_for_refusal, audit_for_send, check_portal_message,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn portal_mutual_grant_and_size_bound_invariants(
        from in "[a-z][a-z0-9-]{1,10}",
        to in "[a-z][a-z0-9-]{1,10}",
        size in 0usize..(MAX_PORTAL_MESSAGE_BYTES * 2),
    ) {
        prop_assume!(from != to);
        let mut sender = PortalGrants::new();
        let mut receiver = PortalGrants::new();

        // Neither granted: sender check runs before size check.
        prop_assert_eq!(
            check_portal_message(&sender, &receiver, &from, &to, size),
            Err(PortalRefusal::SenderNotGranted { peer: to.clone() })
        );

        // Only sender granted: peer check runs before size check.
        sender.grant(&to);
        prop_assert_eq!(
            check_portal_message(&sender, &receiver, &from, &to, size),
            Err(PortalRefusal::PeerNotGranted { peer: from.clone() })
        );

        // Both granted: passes iff size <= MAX_PORTAL_MESSAGE_BYTES.
        receiver.grant(&from);
        let res = check_portal_message(&sender, &receiver, &from, &to, size);
        if size <= MAX_PORTAL_MESSAGE_BYTES {
            prop_assert_eq!(res, Ok(()));
        } else {
            prop_assert_eq!(
                res,
                Err(PortalRefusal::MessageTooLarge {
                    bytes: size,
                    max: MAX_PORTAL_MESSAGE_BYTES,
                })
            );
        }

        // Revoking receiver produces PeerRevoked before size check.
        prop_assert!(receiver.revoke(&from));
        prop_assert!(!receiver.revoke(&from));
        prop_assert_eq!(
            check_portal_message(&sender, &receiver, &from, &to, size),
            Err(PortalRefusal::PeerRevoked { peer: from.clone() })
        );

        // Revoking sender produces SenderRevoked before PeerRevoked.
        prop_assert!(sender.revoke(&to));
        prop_assert_eq!(
            check_portal_message(&sender, &receiver, &from, &to, size),
            Err(PortalRefusal::SenderRevoked { peer: to })
        );
    }

    #[test]
    fn portal_self_send_is_always_refused_even_when_granted(
        world in "[a-z][a-z0-9-]{1,10}",
        size in 0usize..=MAX_PORTAL_MESSAGE_BYTES,
    ) {
        let mut grants = PortalGrants::new();
        grants.grant(&world);
        prop_assert_eq!(
            check_portal_message(&grants, &grants, &world, &world, size),
            Err(PortalRefusal::SenderNotGranted { peer: world })
        );
    }

    #[test]
    fn portal_restore_state_roundtrips_exact_grant_state(
        peer in "[a-z][a-z0-9-]{1,12}",
        state in prop_oneof![
            Just(None),
            Just(Some(PortalGrantState::Granted)),
            Just(Some(PortalGrantState::Revoked)),
        ],
    ) {
        let mut grants = PortalGrants::new();
        grants.restore_state(&peer, state);
        prop_assert_eq!(grants.state(&peer), state);
        prop_assert_eq!(grants.allows(&peer), state == Some(PortalGrantState::Granted));
    }

    #[test]
    fn portal_rate_window_admits_exact_limit_then_resets_after_window(
        start_ms in 0u64..10_000_000,
        intra_step in 0u64..1_000,
    ) {
        let mut window = PortalRateWindow::new();
        let step = intra_step.min((PORTAL_RATE_WINDOW_MS - 1) / u64::from(PORTAL_RATE_LIMIT));
        for i in 0..PORTAL_RATE_LIMIT {
            let now = start_ms.saturating_add(step.saturating_mul(u64::from(i)));
            prop_assert_eq!(window.admit(now), Ok(()));
            prop_assert_eq!(window.admitted(), i + 1);
        }

        // Next call within the same window must be refused.
        let blocked_at = start_ms.saturating_add(PORTAL_RATE_WINDOW_MS - 1);
        prop_assert_eq!(
            window.admit(blocked_at),
            Err(PortalRefusal::RateLimited {
                limit: PORTAL_RATE_LIMIT,
                window_ms: PORTAL_RATE_WINDOW_MS,
            })
        );
        prop_assert_eq!(window.admitted(), PORTAL_RATE_LIMIT);

        // Exactly at window_start_ms + PORTAL_RATE_WINDOW_MS, window resets.
        let reset_at = start_ms.saturating_add(PORTAL_RATE_WINDOW_MS);
        prop_assert_eq!(window.admit(reset_at), Ok(()));
        prop_assert_eq!(window.admitted(), 1);
    }

    #[test]
    fn ecs_fixture_rejects_zero_dimensions(
        nonzero in 1u64..1_000,
    ) {
        prop_assert_eq!(
            EcsWorkloadFixture::new(0, nonzero),
            Err(PerformanceFixtureError::ZeroWork)
        );
        prop_assert_eq!(
            EcsWorkloadFixture::new(nonzero, 0),
            Err(PerformanceFixtureError::ZeroWork)
        );
        prop_assert_eq!(
            EcsWorkloadFixture::new(0, 0),
            Err(PerformanceFixtureError::ZeroWork)
        );
    }

    #[test]
    fn ecs_fixture_digest_and_batch_checksum_are_deterministic(
        entities in 1u64..64,
        updates in 1u64..16,
    ) {
        let Ok(f1) = EcsWorkloadFixture::new(entities, updates) else {
            prop_assert!(false, "small positive dimensions must construct cleanly");
            return Ok(());
        };
        let Ok(f2) = EcsWorkloadFixture::new(entities, updates) else {
            prop_assert!(false, "small positive dimensions must construct cleanly");
            return Ok(());
        };
        prop_assert_eq!(f1.entity_count(), entities);
        prop_assert_eq!(f1.updates_per_batch(), updates);
        prop_assert_eq!(f1.update_operations_per_batch(), entities * updates);
        prop_assert_eq!(f1.digest(), f2.digest());
        prop_assert_eq!(f1.digest().len(), 64);

        let r1 = f1.run_batch();
        let r2 = f2.run_batch();
        prop_assert!(r1.is_ok());
        prop_assert_eq!(r1, r2);
    }

    #[test]
    fn ecs_fixture_rejects_work_count_overflow(
        a in (u64::MAX / 16)..=u64::MAX,
    ) {
        let res = EcsWorkloadFixture::new(a, 32);
        prop_assert_eq!(res, Err(PerformanceFixtureError::WorkCountOverflow));
    }
}

#[test]
fn portal_audit_shapes_and_fixture_constants_are_stable() {
    let s = audit_for_send("alpha", "beta", 64);
    assert_eq!(s.action, PORTAL_SEND_ACTION);
    let d = audit_for_deliver("alpha", "beta", 64);
    assert_eq!(d.action, PORTAL_DELIVER_ACTION);
    let r = audit_for_refusal(
        PORTAL_SEND_ACTION,
        &PortalRefusal::RateLimited {
            limit: PORTAL_RATE_LIMIT,
            window_ms: PORTAL_RATE_WINDOW_MS,
        },
        "alpha",
        "beta",
        64,
    );
    assert_eq!(r.action, PORTAL_SEND_ACTION);
    assert_eq!(ECS_WORKLOAD_FIXTURE_ID, "entity-iteration-query");
    assert_eq!(ECS_WORKLOAD_FIXTURE_VERSION, "1");
}
