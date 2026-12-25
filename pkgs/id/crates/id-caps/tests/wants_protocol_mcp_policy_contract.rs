//! Contract and property tests for `id_caps::mcp_policy` (`WANTS_PROTOCOL.md` drift audit).
//!
//! Pins the public contract of [`PolicySession`], [`CapabilityCeiling`], [`CeilingLeg`],
//! [`Quota`], [`RateLimit`], [`ParkEvent`], [`AuditOutcome`], [`AuditEvent`], [`AuditError`],
//! [`OwnerSummary`], and [`verify_audit_chain`]:
//! - `CeilingLeg` Display <-> `from_detail` round-trip across all 6 variants.
//! - `AuditOutcome::refusal_code()` stable machine-readable code table and serde round-trips.
//! - Ordered host policy checks: `world.leave` bypass, parking, ceiling, stale-decision
//!   `screen_revision`, sliding-window rate limit, pre-execution quota charge + `ParkEvent`.
//! - `refresh_ceiling` world-membership invariant, `owner_summary` accounting, and
//!   `QuotaLedgerStore` single-checkout + spend persistence across close/reopen.
//! - End-to-end SHA-256 + Ed25519 audit chain verification and tamper detection.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_caps::agent_quota_ledger::QuotaLedgerStore;
use id_caps::mcp_bridge::{BridgeSession, ToolAction, v1_tool_definitions};
use id_caps::mcp_policy::{
    AuditError, AuditEvent, AuditOutcome, CapabilityCeiling, CeilingLeg, OwnerApproval, ParkEvent,
    PolicyOutcome, PolicyRefusal, PolicySession, QUOTA_PARK_EVENT, Quota, RateLimit, RefusalKind,
    RoleGrant, verify_audit_chain,
};
use id_caps::role_config::QuotaClass;
use proptest::prelude::*;
use serde_json::json;

const TEST_NOW: u64 = 1_700_000_000;

fn host_key() -> SigningKey {
    SigningKey::from_bytes(&[9_u8; 32])
}

fn base_grant(budget: Quota, rate_limits: Vec<RateLimit>) -> RoleGrant {
    let mut tools: BTreeSet<String> = v1_tool_definitions()
        .iter()
        .map(|definition| definition.name.clone())
        .collect();
    tools.insert("program.invoke".to_owned());
    RoleGrant {
        agent_key: [5_u8; 32],
        agent_label: "sentinel".to_owned(),
        owner: "drew".to_owned(),
        world: "world-alpha".to_owned(),
        capability_ref: "grant-alpha-1".to_owned(),
        ceiling: CapabilityCeiling {
            tools,
            worlds: BTreeSet::from(["world-alpha".to_owned()]),
            object_classes: BTreeSet::from(["cell".to_owned()]),
            program_allowlist: BTreeSet::from(["scorekeeper".to_owned()]),
        },
        role: "sentinel".to_owned(),
        quota_class: QuotaClass {
            budget,
            replenishment: None,
        },
        rate_limits,
    }
}

fn open_session(grant: RoleGrant, now: u64) -> Option<PolicySession> {
    let bridge = BridgeSession::start(&v1_tool_definitions()).ok()?;
    Some(PolicySession::new(grant, bridge, host_key(), now))
}

#[test]
fn ceiling_leg_display_and_from_detail_roundtrip_all_variants() {
    let legs = [
        CeilingLeg::Tool("chat.post".to_owned()),
        CeilingLeg::World("world-alpha".to_owned()),
        CeilingLeg::ObjectClass("vault".to_owned()),
        CeilingLeg::ClassNotEstablished,
        CeilingLeg::Program("unlisted".to_owned()),
        CeilingLeg::NoProgram,
    ];
    for leg in legs {
        let rendered = format!("{leg}");
        assert_eq!(CeilingLeg::from_detail(&rendered), Some(leg));
    }
    assert_eq!(CeilingLeg::from_detail("unrelated detail"), None);
    assert_eq!(CeilingLeg::from_detail(""), None);
}

#[test]
fn audit_outcome_refusal_codes_and_wire_serde_are_stable() {
    assert_eq!(AuditOutcome::Executed.refusal_code(), None);
    assert_eq!(
        AuditOutcome::RefusedCeiling {
            detail: "x".to_owned(),
        }
        .refusal_code(),
        Some("ceiling")
    );
    assert_eq!(
        AuditOutcome::RefusedQuota {
            axis: "frames".to_owned(),
        }
        .refusal_code(),
        Some("quota")
    );
    assert_eq!(AuditOutcome::RefusedParked.refusal_code(), Some("parked"));
    assert_eq!(
        AuditOutcome::RefusedStaleInput {
            token: 1,
            current: 2,
        }
        .refusal_code(),
        Some("stale_input")
    );
    assert_eq!(
        AuditOutcome::RefusedRateLimit {
            tool: "chat.post".to_owned(),
            limit: 1,
            window_secs: 60,
        }
        .refusal_code(),
        Some("rate_limited")
    );
    assert_eq!(
        AuditOutcome::RefusedBridge {
            detail: "err".to_owned(),
        }
        .refusal_code(),
        Some("bridge")
    );

    let approval = OwnerApproval {
        request_id: 42,
        approver: "drew".to_owned(),
    };
    let approval_json = serde_json::to_string(&approval);
    assert!(approval_json.is_ok());
    if let Ok(raw) = approval_json {
        let decoded: Result<OwnerApproval, _> = serde_json::from_str(&raw);
        assert_eq!(decoded.ok(), Some(approval));
    }

    assert_eq!(QUOTA_PARK_EVENT, "agent parked, quota exhausted");
}

#[test]
fn policy_session_enforces_ordered_checks_parking_leave_bypass_and_audit_chain() {
    let budget = Quota {
        frames: 3,
        tool_calls: 10,
        program_invocations: 1,
    };
    let rate_limits = vec![RateLimit {
        tool: "chat.post".to_owned(),
        max_calls: 1,
        window_secs: 10,
    }];
    let grant = base_grant(budget, rate_limits);
    let session_opt = open_session(grant, TEST_NOW);
    assert!(session_opt.is_some());
    let Some(mut session) = session_opt else {
        return;
    };

    // 1. world.join succeeds and charges 1 frame + 1 tool_call.
    let join_out = session.act("world.join", &json!({ "capability": "cap-1" }), TEST_NOW);
    assert!(matches!(
        join_out,
        PolicyOutcome::Executed(ToolAction::SendFrame(_))
    ));
    assert_eq!(
        session.spend(TEST_NOW),
        Quota {
            frames: 1,
            tool_calls: 1,
            program_invocations: 0,
        }
    );

    // 2. Unlisted program refused at ceiling, charged zero.
    let ceil_out = session.act(
        "program.invoke",
        &json!({ "program": "forbidden" }),
        TEST_NOW,
    );
    assert!(matches!(
        ceil_out,
        PolicyOutcome::Refused(PolicyRefusal {
            kind: RefusalKind::Ceiling,
            park_event: None,
            ..
        })
    ));

    // 3. Stale screen_revision refused before rate limit / quota, charged zero.
    let stale_out = session.act(
        "chat.post",
        &json!({ "text": "stale", "screen_revision": 99 }),
        TEST_NOW,
    );
    assert!(matches!(
        stale_out,
        PolicyOutcome::Refused(PolicyRefusal {
            kind: RefusalKind::StaleInput,
            park_event: None,
            ..
        })
    ));

    // 4. First chat.post executes (frames: 2); second within 10s hits rate limit (charged zero).
    let chat1 = session.act("chat.post", &json!({ "text": "one" }), TEST_NOW);
    assert!(matches!(
        chat1,
        PolicyOutcome::Executed(ToolAction::SendFrame(_))
    ));
    let chat_rl = session.act("chat.post", &json!({ "text": "two" }), TEST_NOW + 5);
    assert!(matches!(
        chat_rl,
        PolicyOutcome::Refused(PolicyRefusal {
            kind: RefusalKind::RateLimited,
            park_event: None,
            ..
        })
    ));

    // 5. After window slides (TEST_NOW + 10), chat.post executes (frames: 3 = budget).
    let chat2 = session.act("chat.post", &json!({ "text": "three" }), TEST_NOW + 10);
    assert!(matches!(
        chat2,
        PolicyOutcome::Executed(ToolAction::SendFrame(_))
    ));

    // 6. Next frame-charging call exhausts frames budget and parks the agent with ParkEvent.
    let park_out = session.act("chat.post", &json!({ "text": "four" }), TEST_NOW + 25);
    match park_out {
        PolicyOutcome::Refused(PolicyRefusal {
            kind: RefusalKind::Quota,
            park_event:
                Some(ParkEvent {
                    kind,
                    reason,
                    message,
                    world,
                    at,
                    replenishes_at,
                    ..
                }),
            ..
        }) => {
            assert_eq!(kind, "agent_parked");
            assert_eq!(reason, "quota_exhausted");
            assert_eq!(message, QUOTA_PARK_EVENT);
            assert_eq!(world, "world-alpha");
            assert_eq!(at, TEST_NOW + 25);
            assert_eq!(replenishes_at, None);
        }
        _ => assert!(matches!(RefusalKind::Parked, RefusalKind::Quota)),
    }
    assert!(session.is_parked());

    // 7. Subsequent normal call while parked returns Refused(Parked) with no new park_event.
    let while_parked = session.act("chat.post", &json!({ "text": "five" }), TEST_NOW + 40);
    assert!(matches!(
        while_parked,
        PolicyOutcome::Refused(PolicyRefusal {
            kind: RefusalKind::Parked,
            park_event: None,
            ..
        })
    ));

    // 8. world.leave bypasses parking and quota, charges zero, and is still audited.
    let leave_out = session.act("world.leave", &json!({}), TEST_NOW + 41);
    assert!(matches!(
        leave_out,
        PolicyOutcome::Executed(ToolAction::Close)
    ));
    assert_eq!(
        session.spend(TEST_NOW + 41),
        Quota {
            frames: 3,
            tool_calls: 3,
            program_invocations: 0,
        }
    );

    // 9. refresh_ceiling refuses a ceiling omitting grant.world, accepts one keeping it.
    let mut bad_ceiling = session.grant().ceiling.clone();
    bad_ceiling.worlds.clear();
    assert!(matches!(
        session.refresh_ceiling(bad_ceiling),
        Err(PolicyRefusal {
            kind: RefusalKind::Ceiling,
            ..
        })
    ));
    let mut narrower = session.grant().ceiling.clone();
    narrower.program_allowlist.clear();
    assert!(session.refresh_ceiling(narrower).is_ok());
    assert!(session.grant().ceiling.program_allowlist.is_empty());

    // 10. Owner summary accounting and render match audit log.
    let summary = session.owner_summary(TEST_NOW + 41);
    assert_eq!(summary.actions, 9);
    assert_eq!(summary.executed, 4);
    assert_eq!(summary.refusals, 5);
    assert!(summary.parked);
    let expected_codes = BTreeMap::from([
        ("ceiling".to_owned(), 1_u64),
        ("parked".to_owned(), 1_u64),
        ("quota".to_owned(), 1_u64),
        ("rate_limited".to_owned(), 1_u64),
        ("stale_input".to_owned(), 1_u64),
    ]);
    assert_eq!(summary.refusals_by_code, expected_codes);
    let rendered = summary.render();
    assert!(rendered.contains("sentinel"));
    assert!(rendered.contains("world-alpha"));
    assert!(rendered.contains("parked, quota exhausted"));

    // 11. Audit chain verifies end-to-end and survives JSON round-trip.
    assert!(session.verify_audit().is_ok());
    let serialized = serde_json::to_string(session.audit_events());
    assert!(serialized.is_ok());
    if let Ok(raw) = serialized {
        let roundtripped: Result<Vec<AuditEvent>, _> = serde_json::from_str(&raw);
        assert!(roundtripped.is_ok());
        if let Ok(events) = roundtripped {
            assert!(verify_audit_chain(&events, &session.host_verifying_key()).is_ok());

            // Tampering with prev_hash breaks link.
            let mut broken = events.clone();
            broken[1].prev_hash[0] ^= 0xff;
            assert_eq!(
                verify_audit_chain(&broken, &session.host_verifying_key()),
                Err(AuditError::BrokenLink { seq: 1 })
            );

            // Tampering with hash triggers HashMismatch.
            let mut bad_hash = events.clone();
            bad_hash[0].hash[0] ^= 0xff;
            assert_eq!(
                verify_audit_chain(&bad_hash, &session.host_verifying_key()),
                Err(AuditError::HashMismatch { seq: 0 })
            );

            // Tampering with signature triggers BadSignature.
            let mut bad_sig = events;
            bad_sig[0].signature[0] ^= 0xff;
            assert_eq!(
                verify_audit_chain(&bad_sig, &session.host_verifying_key()),
                Err(AuditError::BadSignature { seq: 0 })
            );
        }
    }
}

#[test]
fn stored_ledger_refuses_duplicate_live_checkout_and_persists_spend() {
    let budget = Quota {
        frames: 5,
        tool_calls: 10,
        program_invocations: 1,
    };
    let grant = base_grant(budget, Vec::new());
    let mut store = QuotaLedgerStore::new();

    let b1 = BridgeSession::start(&v1_tool_definitions());
    let b2 = BridgeSession::start(&v1_tool_definitions());
    assert!(b1.is_ok());
    assert!(b2.is_ok());
    let (Ok(bridge1), Ok(bridge2)) = (b1, b2) else {
        return;
    };

    let s1_res =
        PolicySession::open_stored(grant.clone(), bridge1, host_key(), &mut store, TEST_NOW);
    assert!(s1_res.is_ok());
    let Ok(mut s1) = s1_res else {
        return;
    };

    // Second live checkout for the same (agent_key, world) is refused.
    assert!(
        PolicySession::open_stored(grant.clone(), bridge2, host_key(), &mut store, TEST_NOW)
            .is_err()
    );

    let _ = s1.act("world.join", &json!({ "capability": "cap-1" }), TEST_NOW);
    s1.close(&mut store);

    let b3 = BridgeSession::start(&v1_tool_definitions());
    assert!(b3.is_ok());
    let Ok(bridge3) = b3 else {
        return;
    };
    let s2_res = PolicySession::open_stored(grant, bridge3, host_key(), &mut store, TEST_NOW + 1);
    assert!(s2_res.is_ok());
    if let Ok(s2) = s2_res {
        assert_eq!(
            s2.spend(TEST_NOW + 1),
            Quota {
                frames: 1,
                tool_calls: 1,
                program_invocations: 0,
            }
        );
    }
}

proptest! {
    #[test]
    fn prop_ceiling_leg_display_roundtrips(
        name in "[a-z][a-z0-9_.-]{0,20}",
    ) {
        let legs = [
            CeilingLeg::Tool(name.clone()),
            CeilingLeg::World(name.clone()),
            CeilingLeg::ObjectClass(name.clone()),
            CeilingLeg::Program(name),
        ];
        for leg in legs {
            let rendered = format!("{leg}");
            prop_assert_eq!(CeilingLeg::from_detail(&rendered), Some(leg));
        }
    }

    #[test]
    fn prop_audit_chain_tamper_always_detected(
        flip in 1_u8..=255_u8,
    ) {
        let budget = Quota {
            frames: 5,
            tool_calls: 10,
            program_invocations: 1,
        };
        let session_opt = open_session(base_grant(budget, Vec::new()), TEST_NOW);
        prop_assert!(session_opt.is_some());
        let Some(mut session) = session_opt else {
            return Ok(());
        };
        let _ = session.act("world.join", &json!({ "capability": "cap-1" }), TEST_NOW);
        let key = session.host_verifying_key();
        let events = session.audit_events().to_vec();
        prop_assert!(verify_audit_chain(&events, &key).is_ok());

        let mut bad_hash = events.clone();
        bad_hash[0].hash[0] ^= flip;
        prop_assert_eq!(
            verify_audit_chain(&bad_hash, &key),
            Err(AuditError::HashMismatch { seq: 0 })
        );

        let mut bad_sig = events;
        bad_sig[0].signature[0] ^= flip;
        prop_assert_eq!(
            verify_audit_chain(&bad_sig, &key),
            Err(AuditError::BadSignature { seq: 0 })
        );
    }

    #[test]
    fn prop_rate_limit_sliding_window_boundary(
        max_calls in 1_u64..4,
        window_secs in 5_u64..60,
    ) {
        let budget = Quota {
            frames: 50,
            tool_calls: 50,
            program_invocations: 5,
        };
        let limits = vec![RateLimit {
            tool: "chat.post".to_owned(),
            max_calls,
            window_secs,
        }];
        let session_opt = open_session(base_grant(budget, limits), TEST_NOW);
        prop_assert!(session_opt.is_some());
        let Some(mut session) = session_opt else {
            return Ok(());
        };
        let _ = session.act("world.join", &json!({ "capability": "cap-1" }), TEST_NOW);

        for _ in 0..max_calls {
            let out = session.act("chat.post", &json!({ "text": "ok" }), TEST_NOW);
            prop_assert!(matches!(
                out,
                PolicyOutcome::Executed(ToolAction::SendFrame(_))
            ));
        }

        // Just before window expiry: refused as RateLimited.
        let blocked = session.act(
            "chat.post",
            &json!({ "text": "blocked" }),
            TEST_NOW + window_secs - 1,
        );
        prop_assert!(matches!(
            blocked,
            PolicyOutcome::Refused(PolicyRefusal {
                kind: RefusalKind::RateLimited,
                ..
            })
        ), "expected Refused");

        // Exactly at window expiry: slides out and executes.
        let allowed = session.act(
            "chat.post",
            &json!({ "text": "allowed" }),
            TEST_NOW + window_secs,
        );
        prop_assert!(matches!(
            allowed,
            PolicyOutcome::Executed(ToolAction::SendFrame(_))
        ));
    }
}
