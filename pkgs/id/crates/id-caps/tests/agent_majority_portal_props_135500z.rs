//! Property-based tests for `agent_majority` and `portal` invariants.
//!
//! Covers:
//! - `agent_majority`: `WorldProfile` JSON round-trip and `deny_unknown_fields`
//!   rejection, `VisitorDefaults` defaults, and `ProfileStore::new` initialization.
//! - `portal`: `check_portal_message` mutual-grant precedence over size bounds,
//!   same-world/empty-world refusal, `PortalGrants` state transitions, and
//!   `audit_for_send` / `audit_for_deliver` / `audit_for_refusal` action & outcome shapes.

use id_caps::agent_majority::{
    DEFAULT_SUMMARY_CADENCE_SECS, ProfileStore, ReviewProminence, VisitorDefaults, WorldProfile,
};
use id_caps::population_budget::PopulationPolicy;
use id_caps::portal::{
    MAX_PORTAL_MESSAGE_BYTES, PORTAL_DELIVER_ACTION, PORTAL_SEND_ACTION, PortalGrantState,
    PortalGrants, PortalRefusal, audit_for_deliver, audit_for_refusal, audit_for_send,
    check_portal_message,
};
use proptest::prelude::*;

fn arb_prominence() -> impl Strategy<Value = ReviewProminence> {
    prop_oneof![
        Just(ReviewProminence::Collapsed),
        Just(ReviewProminence::Normal),
        Just(ReviewProminence::Prominent),
    ]
}

fn arb_world_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,16}"
}

fn arb_opt_state() -> impl Strategy<Value = Option<PortalGrantState>> {
    prop_oneof![
        Just(None),
        Just(Some(PortalGrantState::Granted)),
        Just(Some(PortalGrantState::Revoked)),
    ]
}

proptest! {
    #[test]
    fn world_profile_json_round_trip_and_unknown_field_rejection(
        agent_majority in any::<bool>(),
        presence_emphasis in any::<bool>(),
        cadence in 1u64..=86_400u64,
        review_prominence in arb_prominence(),
        role in "[a-z][a-z0-9_-]{1,12}",
    ) {
        let profile = WorldProfile {
            agent_majority,
            visitor_role: role,
            visitor_defaults: VisitorDefaults {
                presence_emphasis,
                summary_cadence_secs: cadence,
                review_prominence,
            },
            population: PopulationPolicy::default(),
        };

        let encoded = match serde_json::to_string(&profile) {
            Ok(s) => s,
            Err(_) => return Err(TestCaseError::fail("WorldProfile must serialize")),
        };
        let decoded: WorldProfile = match serde_json::from_str(&encoded) {
            Ok(p) => p,
            Err(_) => return Err(TestCaseError::fail("WorldProfile must deserialize")),
        };
        prop_assert_eq!(decoded, profile);

        let bad_json = r#"{"visitor_role":"visitor","unexpected_extra":true}"#;
        prop_assert!(serde_json::from_str::<WorldProfile>(bad_json).is_err());

        let defs = VisitorDefaults::default();
        prop_assert_eq!(defs.summary_cadence_secs, DEFAULT_SUMMARY_CADENCE_SECS);
        prop_assert_eq!(defs.review_prominence, ReviewProminence::Normal);

        let _store = ProfileStore::new("world-a", "owner-a");
    }

    #[test]
    fn portal_mutual_grant_precedence_and_audit_shapes(
        from_world in arb_world_id(),
        to_world in arb_world_id(),
        sender_state in arb_opt_state(),
        receiver_state in arb_opt_state(),
        message_bytes in prop_oneof![
            0usize..=MAX_PORTAL_MESSAGE_BYTES,
            (MAX_PORTAL_MESSAGE_BYTES + 1)..=(MAX_PORTAL_MESSAGE_BYTES + 2048),
        ],
    ) {
        let mut sender_grants = PortalGrants::new();
        sender_grants.restore_state(&to_world, sender_state);

        let mut receiver_grants = PortalGrants::new();
        receiver_grants.restore_state(&from_world, receiver_state);

        let res = check_portal_message(
            &sender_grants,
            &receiver_grants,
            &from_world,
            &to_world,
            message_bytes,
        );

        if from_world == to_world {
            prop_assert_eq!(res, Err(PortalRefusal::SenderNotGranted { peer: to_world.clone() }));
        } else {
            match (sender_state, receiver_state) {
                (None, _) => prop_assert_eq!(
                    res,
                    Err(PortalRefusal::SenderNotGranted { peer: to_world.clone() })
                ),
                (Some(PortalGrantState::Revoked), _) => prop_assert_eq!(
                    res,
                    Err(PortalRefusal::SenderRevoked { peer: to_world.clone() })
                ),
                (Some(PortalGrantState::Granted), None) => prop_assert_eq!(
                    res,
                    Err(PortalRefusal::PeerNotGranted { peer: from_world.clone() })
                ),
                (Some(PortalGrantState::Granted), Some(PortalGrantState::Revoked)) => {
                    prop_assert_eq!(
                        res,
                        Err(PortalRefusal::PeerRevoked { peer: from_world.clone() })
                    );
                }
                (Some(PortalGrantState::Granted), Some(PortalGrantState::Granted)) => {
                    if message_bytes > MAX_PORTAL_MESSAGE_BYTES {
                        prop_assert_eq!(
                            res,
                            Err(PortalRefusal::MessageTooLarge {
                                bytes: message_bytes,
                                max: MAX_PORTAL_MESSAGE_BYTES,
                            })
                        );
                    } else {
                        prop_assert!(res.is_ok());
                    }
                }
            }
        }

        let send_audit = audit_for_send(&from_world, &to_world, message_bytes);
        prop_assert_eq!(send_audit.action, PORTAL_SEND_ACTION);
        prop_assert_eq!(send_audit.outcome, "accepted");

        let deliver_audit = audit_for_deliver(&from_world, &to_world, message_bytes);
        prop_assert_eq!(deliver_audit.action, PORTAL_DELIVER_ACTION);
        prop_assert_eq!(deliver_audit.outcome, "accepted");

        let refusal = PortalRefusal::SenderNotGranted { peer: to_world.clone() };
        let refusal_audit = audit_for_refusal(
            PORTAL_SEND_ACTION,
            &refusal,
            &from_world,
            &to_world,
            message_bytes,
        );
        prop_assert_eq!(refusal_audit.action, PORTAL_SEND_ACTION);
        prop_assert_eq!(refusal_audit.outcome, "refused");
    }
}
