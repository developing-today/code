//! Wire-contract integration and property tests for `id_caps::portal` and the
//! `portal.send` provider manifest (`WANTS_PROTOCOL.md` §4.1 / `portal.rs`).

use std::collections::BTreeSet;

use id_caps::cap_class::CLASS_WORLD_PORTAL;
use id_caps::portal::{
    MAX_PORTAL_MESSAGE_BYTES, PORTAL_DELIVER_ACTION, PORTAL_RATE_LIMIT, PORTAL_RATE_WINDOW_MS,
    PORTAL_SEND_ACTION, PortalGrantState, PortalGrants, PortalRateWindow, PortalRefusal,
    audit_for_deliver, audit_for_refusal, audit_for_send, check_portal_message,
};
use id_caps::world_caps::{
    ArgumentSchema, ArgumentType, DefaultCeiling, ImpurityKind, MAX_ARGS_BYTES, MAX_EVENT_BYTES,
    PROVIDER_REGISTRY, ProviderBound, ProviderKind, ProviderSide, PurityClass, PurityLevel,
    RequiredScope, min_purity_level_for_known_provider,
};
use proptest::prelude::*;

fn state_from_opt(book: &mut PortalGrants, peer: &str, state: Option<PortalGrantState>) {
    book.restore_state(peer, state);
}

fn refusal_for_variant(idx: u8, peer: &str, bytes: usize) -> PortalRefusal {
    match idx % 6 {
        0 => PortalRefusal::SenderNotGranted {
            peer: peer.to_owned(),
        },
        1 => PortalRefusal::PeerNotGranted {
            peer: peer.to_owned(),
        },
        2 => PortalRefusal::SenderRevoked {
            peer: peer.to_owned(),
        },
        3 => PortalRefusal::PeerRevoked {
            peer: peer.to_owned(),
        },
        4 => PortalRefusal::MessageTooLarge {
            bytes,
            max: MAX_PORTAL_MESSAGE_BYTES,
        },
        _ => PortalRefusal::RateLimited {
            limit: PORTAL_RATE_LIMIT,
            window_ms: PORTAL_RATE_WINDOW_MS,
        },
    }
}

#[test]
fn portal_constants_and_catalog_wire_contract() {
    assert_eq!(MAX_PORTAL_MESSAGE_BYTES, 16 * 1024);
    assert_eq!(MAX_PORTAL_MESSAGE_BYTES * 4, MAX_EVENT_BYTES);
    assert_eq!(PORTAL_RATE_LIMIT, 32);
    assert_eq!(PORTAL_RATE_WINDOW_MS, 60_000);
    assert_eq!(PORTAL_SEND_ACTION, "portal.send");
    assert_eq!(PORTAL_DELIVER_ACTION, "portal.deliver");

    let Some(manifest) = PROVIDER_REGISTRY.get(PORTAL_SEND_ACTION) else {
        assert!(PROVIDER_REGISTRY.get(PORTAL_SEND_ACTION).is_some());
        return;
    };

    assert_eq!(manifest.name, PORTAL_SEND_ACTION);
    assert_eq!(manifest.version, 1);
    assert_eq!(manifest.kind, ProviderKind::Request);
    assert_eq!(manifest.required_scope, RequiredScope::Join);
    assert_eq!(manifest.default_ceiling, DefaultCeiling::Excluded);
    assert_eq!(manifest.side, ProviderSide::Host);
    assert_eq!(manifest.class, CLASS_WORLD_PORTAL);
    assert_eq!(manifest.side_contract_violation(), None);

    match manifest.argument_schema {
        ArgumentSchema::JsonObject(args) => {
            assert_eq!(args.len(), 2);
            assert_eq!(args[0].name, "peer");
            assert_eq!(args[0].value_type, ArgumentType::String);
            assert!(args[0].required);
            assert_eq!(args[1].name, "payload");
            assert_eq!(args[1].value_type, ArgumentType::String);
            assert!(args[1].required);
        }
        other => {
            assert_eq!(
                other,
                ArgumentSchema::JsonObject(&[]),
                "portal.send must declare a JsonObject argument schema"
            );
        }
    }

    assert_eq!(
        manifest.bounds,
        [
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::ResponseBytes(MAX_PORTAL_MESSAGE_BYTES),
        ]
        .as_slice()
    );
    assert_eq!(
        PROVIDER_REGISTRY.purity_for_name(PORTAL_SEND_ACTION),
        PurityClass::Impure(ImpurityKind::CrossAppBridge)
    );
    assert_eq!(
        min_purity_level_for_known_provider(PORTAL_SEND_ACTION),
        PurityLevel::L4GraphContained
    );
}

#[test]
fn portal_grants_lifecycle_restore_and_sorted_peers() {
    let mut book = PortalGrants::new();
    assert_eq!(book, PortalGrants::default());
    assert_eq!(book.state("world-a"), None);
    assert!(!book.allows("world-a"));
    assert!(!book.revoke("world-a"));
    assert_eq!(book.peers().count(), 0);

    book.grant("world-z");
    book.grant("world-a");
    book.grant("world-m");

    let listed: Vec<(&str, PortalGrantState)> = book.peers().collect();
    assert_eq!(
        listed,
        vec![
            ("world-a", PortalGrantState::Granted),
            ("world-m", PortalGrantState::Granted),
            ("world-z", PortalGrantState::Granted),
        ]
    );

    assert!(book.revoke("world-m"));
    assert!(!book.revoke("world-m"));
    assert_eq!(book.state("world-m"), Some(PortalGrantState::Revoked));
    assert!(!book.allows("world-m"));

    book.grant("world-m");
    assert_eq!(book.state("world-m"), Some(PortalGrantState::Granted));
    assert!(book.allows("world-m"));

    book.restore_state("world-tombstone", Some(PortalGrantState::Revoked));
    assert_eq!(
        book.state("world-tombstone"),
        Some(PortalGrantState::Revoked)
    );
    assert!(!book.allows("world-tombstone"));

    book.restore_state("world-tombstone", None);
    assert_eq!(book.state("world-tombstone"), None);
}

#[test]
fn check_portal_message_precedence_matrix_and_size_ordering() {
    let states = [
        None,
        Some(PortalGrantState::Revoked),
        Some(PortalGrantState::Granted),
    ];

    for sender_state in states {
        for receiver_state in states {
            let mut sender = PortalGrants::new();
            let mut receiver = PortalGrants::new();
            state_from_opt(&mut sender, "world-b", sender_state);
            state_from_opt(&mut receiver, "world-a", receiver_state);

            for size in [0, 1, MAX_PORTAL_MESSAGE_BYTES, MAX_PORTAL_MESSAGE_BYTES + 1] {
                let res = check_portal_message(&sender, &receiver, "world-a", "world-b", size);
                let expected = match (sender_state, receiver_state) {
                    (None, _) => Err(PortalRefusal::SenderNotGranted {
                        peer: "world-b".to_owned(),
                    }),
                    (Some(PortalGrantState::Revoked), _) => Err(PortalRefusal::SenderRevoked {
                        peer: "world-b".to_owned(),
                    }),
                    (Some(PortalGrantState::Granted), None) => Err(PortalRefusal::PeerNotGranted {
                        peer: "world-a".to_owned(),
                    }),
                    (Some(PortalGrantState::Granted), Some(PortalGrantState::Revoked)) => {
                        Err(PortalRefusal::PeerRevoked {
                            peer: "world-a".to_owned(),
                        })
                    }
                    (Some(PortalGrantState::Granted), Some(PortalGrantState::Granted)) => {
                        if size > MAX_PORTAL_MESSAGE_BYTES {
                            Err(PortalRefusal::MessageTooLarge {
                                bytes: size,
                                max: MAX_PORTAL_MESSAGE_BYTES,
                            })
                        } else {
                            Ok(())
                        }
                    }
                };
                assert_eq!(res, expected);
            }
        }
    }
}

#[test]
fn portal_refusal_wire_codes_are_stable_and_unique() {
    let cases = [
        (
            PortalRefusal::SenderNotGranted {
                peer: "b".to_owned(),
            },
            "portal.sender_not_granted",
        ),
        (
            PortalRefusal::PeerNotGranted {
                peer: "a".to_owned(),
            },
            "portal.peer_not_granted",
        ),
        (
            PortalRefusal::SenderRevoked {
                peer: "b".to_owned(),
            },
            "portal.sender_revoked",
        ),
        (
            PortalRefusal::PeerRevoked {
                peer: "a".to_owned(),
            },
            "portal.peer_revoked",
        ),
        (
            PortalRefusal::MessageTooLarge {
                bytes: MAX_PORTAL_MESSAGE_BYTES + 1,
                max: MAX_PORTAL_MESSAGE_BYTES,
            },
            "portal.message_too_large",
        ),
        (
            PortalRefusal::RateLimited {
                limit: PORTAL_RATE_LIMIT,
                window_ms: PORTAL_RATE_WINDOW_MS,
            },
            "portal.rate_limited",
        ),
    ];

    let mut seen = BTreeSet::new();
    for (refusal, expected_code) in cases {
        assert_eq!(refusal.code(), expected_code);
        assert!(seen.insert(expected_code));
    }
    assert_eq!(seen.len(), 6);
}

#[test]
fn portal_rate_window_boundary_rollover_and_saturation() {
    let mut window = PortalRateWindow::default();
    assert_eq!(window.admitted(), 0);

    let start = 1_000_000_u64;
    for i in 0..PORTAL_RATE_LIMIT {
        assert_eq!(window.admit(start + u64::from(i)), Ok(()));
    }
    assert_eq!(window.admitted(), PORTAL_RATE_LIMIT);

    // One millisecond before rollover still refuses without consuming quota.
    assert_eq!(
        window.admit(start + PORTAL_RATE_WINDOW_MS - 1),
        Err(PortalRefusal::RateLimited {
            limit: PORTAL_RATE_LIMIT,
            window_ms: PORTAL_RATE_WINDOW_MS,
        })
    );
    assert_eq!(window.admitted(), PORTAL_RATE_LIMIT);

    // Exact rollover boundary resets the window and admits the first message.
    assert_eq!(window.admit(start + PORTAL_RATE_WINDOW_MS), Ok(()));
    assert_eq!(window.admitted(), 1);

    // Early-epoch window: the window anchors on the FIRST admitted message
    // (production contract after the rate-window-init hardening in
    // portal.rs `PortalRateWindow::admit`: `admitted == 0` re-anchors
    // `window_start_ms = now_ms`; pinned by production's own unit test
    // `rate_window_anchors_first_admit_for_early_clocks_and_handles_rollback`).
    // Admits at t=500 therefore roll at 500 + PORTAL_RATE_WINDOW_MS, not at
    // PORTAL_RATE_WINDOW_MS — the pre-hardening "anchors at 0" expectation
    // allowed a 2x burst at the epoch boundary and is superseded.
    let mut early = PortalRateWindow::new();
    for _ in 0..PORTAL_RATE_LIMIT {
        assert_eq!(early.admit(500), Ok(()));
    }
    assert_eq!(
        early.admit(PORTAL_RATE_WINDOW_MS - 1),
        Err(PortalRefusal::RateLimited {
            limit: PORTAL_RATE_LIMIT,
            window_ms: PORTAL_RATE_WINDOW_MS,
        })
    );
    assert_eq!(
        early.admit(PORTAL_RATE_WINDOW_MS),
        Err(PortalRefusal::RateLimited {
            limit: PORTAL_RATE_LIMIT,
            window_ms: PORTAL_RATE_WINDOW_MS,
        })
    );
    assert_eq!(early.admit(500 + PORTAL_RATE_WINDOW_MS), Ok(()));
    assert_eq!(early.admitted(), 1);

    // u64::MAX saturating addition never panics or wraps.
    let mut saturated = PortalRateWindow::new();
    assert_eq!(saturated.admit(u64::MAX), Ok(()));
    assert_eq!(saturated.admit(u64::MAX), Ok(()));
}

#[test]
fn portal_audit_shapes_match_wire_contract() {
    let send = audit_for_send("world-a", "world-b", 256);
    assert_eq!(send.action, PORTAL_SEND_ACTION);
    assert_eq!(send.outcome, "accepted");
    assert_eq!(send.parameters["from_world"], "world-a");
    assert_eq!(send.parameters["to_world"], "world-b");
    assert_eq!(send.parameters["bytes"], 256);
    assert!(send.parameters.get("refusal").is_none());

    let deliver = audit_for_deliver("world-a", "world-b", 256);
    assert_eq!(deliver.action, PORTAL_DELIVER_ACTION);
    assert_eq!(deliver.outcome, "accepted");
    assert_eq!(deliver.parameters["from_world"], "world-a");
    assert_eq!(deliver.parameters["to_world"], "world-b");
    assert_eq!(deliver.parameters["bytes"], 256);
    assert!(deliver.parameters.get("refusal").is_none());

    for idx in 0..6_u8 {
        let refusal = refusal_for_variant(idx, "world-b", MAX_PORTAL_MESSAGE_BYTES + 1);
        for action in [PORTAL_SEND_ACTION, PORTAL_DELIVER_ACTION] {
            let entry = audit_for_refusal(
                action,
                &refusal,
                "world-a",
                "world-b",
                MAX_PORTAL_MESSAGE_BYTES + 1,
            );
            assert_eq!(entry.action, action);
            assert_eq!(entry.outcome, "refused");
            assert_eq!(entry.parameters["from_world"], "world-a");
            assert_eq!(entry.parameters["to_world"], "world-b");
            assert_eq!(entry.parameters["bytes"], MAX_PORTAL_MESSAGE_BYTES + 1);
            assert_eq!(entry.parameters["refusal"], refusal.code());
        }
    }
}

fn arb_grant_state() -> impl Strategy<Value = Option<PortalGrantState>> {
    prop_oneof![
        Just(None),
        Just(Some(PortalGrantState::Granted)),
        Just(Some(PortalGrantState::Revoked)),
    ]
}

proptest! {
    #[test]
    fn prop_check_portal_message_grants_always_precede_size(
        from_world in "[a-z0-9_-]{1,16}",
        to_world in "[a-z0-9_-]{1,16}",
        sender_state in arb_grant_state(),
        receiver_state in arb_grant_state(),
        message_bytes in 0_usize..=(MAX_PORTAL_MESSAGE_BYTES + 4096),
    ) {
        let mut sender = PortalGrants::new();
        let mut receiver = PortalGrants::new();
        state_from_opt(&mut sender, &to_world, sender_state);
        state_from_opt(&mut receiver, &from_world, receiver_state);

        let result = check_portal_message(&sender, &receiver, &from_world, &to_world, message_bytes);
        match (sender_state, receiver_state) {
            (None, _) => prop_assert_eq!(result, Err(PortalRefusal::SenderNotGranted { peer: to_world })),
            (Some(PortalGrantState::Revoked), _) => prop_assert_eq!(result, Err(PortalRefusal::SenderRevoked { peer: to_world })),
            (Some(PortalGrantState::Granted), None) => prop_assert_eq!(result, Err(PortalRefusal::PeerNotGranted { peer: from_world })),
            (Some(PortalGrantState::Granted), Some(PortalGrantState::Revoked)) => prop_assert_eq!(result, Err(PortalRefusal::PeerRevoked { peer: from_world })),
            (Some(PortalGrantState::Granted), Some(PortalGrantState::Granted)) => {
                if message_bytes > MAX_PORTAL_MESSAGE_BYTES {
                    prop_assert_eq!(
                        result,
                        Err(PortalRefusal::MessageTooLarge {
                            bytes: message_bytes,
                            max: MAX_PORTAL_MESSAGE_BYTES,
                        })
                    );
                } else {
                    prop_assert_eq!(result, Ok(()));
                }
            }
        }
    }

    #[test]
    fn prop_rate_window_never_exceeds_limit_within_window(
        start_ms in PORTAL_RATE_WINDOW_MS..=(u64::MAX / 2),
        attempts in 0_u32..=80,
    ) {
        let mut window = PortalRateWindow::new();
        let mut ok_count = 0_u32;
        for i in 0..attempts {
            let ts = start_ms + u64::from(i) % PORTAL_RATE_WINDOW_MS;
            if window.admit(ts).is_ok() {
                ok_count += 1;
            }
        }
        let expected_ok = attempts.min(PORTAL_RATE_LIMIT);
        prop_assert_eq!(ok_count, expected_ok);
        prop_assert_eq!(window.admitted(), expected_ok);

        if attempts > 0 {
            prop_assert_eq!(window.admit(start_ms + PORTAL_RATE_WINDOW_MS), Ok(()));
            prop_assert_eq!(window.admitted(), 1);
        }
    }

    #[test]
    fn prop_audit_refusal_parameters_always_carry_stable_code(
        from_world in "[a-z0-9_-]{1,16}",
        to_world in "[a-z0-9_-]{1,16}",
        bytes in 0_usize..=(MAX_PORTAL_MESSAGE_BYTES * 2),
        variant_idx in 0_u8..6,
    ) {
        let refusal = refusal_for_variant(variant_idx, &to_world, bytes);
        let entry = audit_for_refusal(PORTAL_SEND_ACTION, &refusal, &from_world, &to_world, bytes);
        prop_assert_eq!(entry.action, PORTAL_SEND_ACTION);
        prop_assert_eq!(entry.outcome, "refused");
        prop_assert_eq!(entry.parameters["from_world"].as_str(), Some(from_world.as_str()));
        prop_assert_eq!(entry.parameters["to_world"].as_str(), Some(to_world.as_str()));
        prop_assert_eq!(entry.parameters["bytes"].as_u64(), u64::try_from(bytes).ok());
        prop_assert_eq!(entry.parameters["refusal"].as_str(), Some(refusal.code()));
        prop_assert!(refusal.code().starts_with("portal."));
    }
}
