//! Cross-module property-based tests for `session_synth` (`mod.rs`) and `mcp_policy`.
//!
//! Covers:
//! - `session_synth::ct_eq_32`, `hex_encode`, `hex_decode_32`, `hex_decode_64`,
//!   domain tag disjointness, and `validate_bounded_label` fail-closed bounds.
//! - `mcp_policy::CeilingLeg` Display / `from_detail` round-trips and rejection.
//! - `mcp_policy::AuditLog` / `verify_audit_chain` hash-chain + signature
//!   verification, tamper detection, and `AuditEvent` serde round-trips.
//! - `PolicySession` quota exhaustion, parking, `world.leave` exit invariant,
//!   sliding-window rate limiting, stale-input rejection, live `refresh_ceiling`,
//!   `OwnerSummary` accounting, and `QuotaLedgerStore` checkout/rejoin invariants.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::agent_quota_ledger::QuotaLedgerStore;
use id_caps::mcp_bridge::{BridgeSession, ToolAction, v1_tool_definitions};
use id_caps::mcp_policy::{
    AuditError, AuditEvent, AuditOutcome, CapabilityCeiling, CeilingLeg, PolicyOutcome,
    PolicySession, QUOTA_PARK_EVENT, Quota, RateLimit, RefusalKind, RoleGrant, verify_audit_chain,
};
use id_caps::role_config::QuotaClass;
use id_caps::session_synth::{
    PREFLIGHT_MANIFEST_DIGEST_DOMAIN, PREFLIGHT_MANIFEST_SIGNING_DOMAIN, PreflightManifestError,
    SESSION_BUNDLE_DIGEST_DOMAIN, SESSION_RECEIPT_DIGEST_DOMAIN, SESSION_STORAGE_SCOPE_DOMAIN,
    ct_eq_32, hex_decode_32, hex_decode_64, hex_encode, validate_bounded_label,
};
use proptest::prelude::*;
use serde_json::json;

const TEST_NOW: u64 = 1_700_000_000;
const WORLD: &str = "tic-tac-toe";

fn host_key(seed_byte: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed_byte; 32])
}

fn make_grant(
    agent_byte: u8,
    frames: u64,
    tool_calls: u64,
    program_invocations: u64,
    rate_limits: Vec<RateLimit>,
) -> RoleGrant {
    let mut tools: BTreeSet<String> = v1_tool_definitions()
        .iter()
        .map(|d| d.name.clone())
        .collect();
    tools.insert("program.invoke".to_owned());
    RoleGrant {
        agent_key: [agent_byte; 32],
        agent_label: "archivist".to_owned(),
        owner: "drew".to_owned(),
        world: WORLD.to_owned(),
        capability_ref: "grant-1".to_owned(),
        ceiling: CapabilityCeiling {
            tools,
            worlds: BTreeSet::from([WORLD.to_owned()]),
            object_classes: BTreeSet::from(["cell".to_owned()]),
            program_allowlist: BTreeSet::from(["scorekeeper".to_owned()]),
        },
        role: "archivist".to_owned(),
        quota_class: QuotaClass {
            budget: Quota {
                frames,
                tool_calls,
                program_invocations,
            },
            replenishment: None,
        },
        rate_limits,
    }
}

fn make_session(grant: RoleGrant, key_byte: u8) -> Option<PolicySession> {
    let bridge = BridgeSession::start(&v1_tool_definitions()).ok()?;
    Some(PolicySession::new(
        grant,
        bridge,
        host_key(key_byte),
        TEST_NOW,
    ))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_session_synth_ct_eq_32_hex_and_domain_tags(
        a in any::<[u8; 32]>(),
        b in any::<[u8; 32]>(),
        sig_lo in any::<[u8; 32]>(),
        sig_hi in any::<[u8; 32]>(),
        flip_byte in 0usize..32,
        flip_bit in 0u8..8,
    ) {
        prop_assert!(ct_eq_32(&a, &a));
        prop_assert_eq!(ct_eq_32(&a, &b), a == b);
        prop_assert_eq!(ct_eq_32(&a, &b), ct_eq_32(&b, &a));

        let mut mutated = a;
        mutated[flip_byte] ^= 1_u8 << flip_bit;
        prop_assert!(!ct_eq_32(&a, &mutated));

        // 32-byte lowercase hex round-trip + uppercase/length rejection.
        let hex32 = hex_encode(&a);
        prop_assert_eq!(hex32.len(), 64);
        prop_assert!(hex32.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)));
        prop_assert_eq!(hex_decode_32(&hex32, "digest"), Ok(a));
        prop_assert!(
            matches!(
                hex_decode_32(&hex32[..62], "digest"),
                Err(PreflightManifestError::InvalidField { field: "digest", .. })
            ),
            "expected InvalidField digest for truncated hex"
        );
        if hex32.bytes().any(|c| (b'a'..=b'f').contains(&c)) {
            let upper = hex32.to_ascii_uppercase();
            prop_assert!(
                matches!(
                    hex_decode_32(&upper, "digest"),
                    Err(PreflightManifestError::InvalidField { field: "digest", .. })
                ),
                "expected InvalidField digest for uppercase hex"
            );
        }

        // 64-byte lowercase hex round-trip.
        let mut sig = [0u8; 64];
        sig[..32].copy_from_slice(&sig_lo);
        sig[32..].copy_from_slice(&sig_hi);
        let hex64 = hex_encode(&sig);
        prop_assert_eq!(hex64.len(), 128);
        prop_assert_eq!(hex_decode_64(&hex64, "signature"), Ok(sig));

        // All 5 domain separation tags are NUL-terminated and pairwise distinct.
        let domains: [&[u8]; 5] = [
            PREFLIGHT_MANIFEST_DIGEST_DOMAIN,
            PREFLIGHT_MANIFEST_SIGNING_DOMAIN,
            SESSION_BUNDLE_DIGEST_DOMAIN,
            SESSION_RECEIPT_DIGEST_DOMAIN,
            SESSION_STORAGE_SCOPE_DOMAIN,
        ];
        let mut uniq = BTreeSet::new();
        for d in domains {
            prop_assert_eq!(d.last().copied(), Some(0u8));
            prop_assert!(uniq.insert(d));
        }
    }

    #[test]
    fn prop_session_synth_validate_bounded_label_bounds(
        core in "[a-zA-Z0-9._-]{1,40}",
        max_bytes in 1usize..64,
    ) {
        let res = validate_bounded_label(&core, "world_id", max_bytes);
        if core.len() <= max_bytes {
            prop_assert_eq!(res, Ok(()));
        } else {
            prop_assert!(
                matches!(
                    res,
                    Err(PreflightManifestError::InvalidField { field: "world_id", .. })
                ),
                "expected InvalidField world_id"
            );
        }

        // Empty / whitespace / padded / control / line-separator inputs always fail closed.
        prop_assert!(validate_bounded_label("", "world_id", 64).is_err());
        prop_assert!(validate_bounded_label("   ", "world_id", 64).is_err());
        let padded = format!(" {core}");
        prop_assert!(validate_bounded_label(&padded, "world_id", 128).is_err());
        let with_nul = format!("{core}\0x");
        prop_assert!(validate_bounded_label(&with_nul, "world_id", 128).is_err());
        let with_lsep = format!("{core}\u{2028}x");
        prop_assert!(validate_bounded_label(&with_lsep, "world_id", 128).is_err());
    }

    #[test]
    fn prop_mcp_policy_ceiling_leg_roundtrip(
        ident in "[a-z][a-z0-9._-]{1,24}",
        noise in "[a-z0-9]{1,24}",
    ) {
        let legs = [
            CeilingLeg::Tool(ident.clone()),
            CeilingLeg::World(ident.clone()),
            CeilingLeg::ObjectClass(ident.clone()),
            CeilingLeg::ClassNotEstablished,
            CeilingLeg::Program(ident),
            CeilingLeg::NoProgram,
        ];
        for leg in legs {
            let rendered = format!("{leg}");
            prop_assert_eq!(CeilingLeg::from_detail(&rendered), Some(leg));
        }

        let unrelated = format!("unrecognized:{noise}");
        prop_assert_eq!(CeilingLeg::from_detail(&unrelated), None);
    }

    #[test]
    fn prop_mcp_policy_audit_chain_tamper_detection_and_serde(
        key_byte in 1u8..250,
        chats in 1usize..5,
        tamper_mode in 0u8..4,
    ) {
        let grant = make_grant(3, 32, 32, 4, Vec::new());
        let Some(mut session) = make_session(grant, key_byte) else {
            prop_assert!(false, "failed to create PolicySession");
            return Ok(());
        };

        let join_res = session.act("world.join", &json!({ "capability": "cap-1" }), TEST_NOW);
        prop_assert!(matches!(
            join_res,
            PolicyOutcome::Executed(ToolAction::SendFrame(_))
        ));

        for i in 0..chats {
            let msg = format!("msg-{i}");
            let at = TEST_NOW + u64::try_from(i).unwrap_or(0) + 1;
            let res = session.act("chat.post", &json!({ "text": msg }), at);
            prop_assert!(matches!(res, PolicyOutcome::Executed(_)));
        }

        let leave_res = session.act("world.leave", &json!({}), TEST_NOW + 100);
        prop_assert!(matches!(leave_res, PolicyOutcome::Executed(_)));

        prop_assert_eq!(session.verify_audit(), Ok(()));
        let events = session.audit_events();
        prop_assert_eq!(events.len(), chats + 2);
        prop_assert_eq!(events[0].prev_hash, [0u8; 32]);

        // Serde round-trip of full AuditEvent chain preserves verification.
        let encoded = match serde_json::to_string(events) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "audit serialize failed: {err}");
                return Ok(());
            }
        };
        let mut decoded: Vec<AuditEvent> = match serde_json::from_str(&encoded) {
            Ok(v) => v,
            Err(err) => {
                prop_assert!(false, "audit deserialize failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(&decoded, events);
        let vk = session.host_verifying_key();
        prop_assert_eq!(verify_audit_chain(&decoded, &vk), Ok(()));

        // Any tamper breaks verify_audit_chain.
        let last_idx = decoded.len() - 1;
        match tamper_mode {
            0 => {
                decoded[last_idx].seq += 1;
                prop_assert!(
                    matches!(
                        verify_audit_chain(&decoded, &vk),
                        Err(AuditError::BrokenLink { .. })
                    ),
                    "expected BrokenLink"
                );
            }
            1 => {
                decoded[last_idx].prev_hash[0] ^= 0xff;
                prop_assert!(
                    matches!(
                        verify_audit_chain(&decoded, &vk),
                        Err(AuditError::BrokenLink { .. })
                    ),
                    "expected BrokenLink"
                );
            }
            2 => {
                decoded[last_idx].hash[0] ^= 0xff;
                prop_assert!(
                    matches!(
                        verify_audit_chain(&decoded, &vk),
                        Err(AuditError::HashMismatch { .. })
                    ),
                    "expected HashMismatch"
                );
            }
            _ => {
                decoded[last_idx].signature[0] ^= 0xff;
                prop_assert!(
                    matches!(
                        verify_audit_chain(&decoded, &vk),
                        Err(AuditError::BadSignature { .. })
                    ),
                    "expected BadSignature"
                );
            }
        }
    }

    #[test]
    fn prop_mcp_policy_quota_parks_and_world_leave_exempt(
        budget_frames in 1u64..5,
    ) {
        let grant = make_grant(4, budget_frames, 64, 2, Vec::new());
        let Some(mut session) = make_session(grant, 9) else {
            prop_assert!(false, "failed to create PolicySession");
            return Ok(());
        };

        // world.join consumes 1 frame + 1 tool_call.
        let join = session.act("world.join", &json!({ "capability": "cap-1" }), TEST_NOW);
        prop_assert!(matches!(join, PolicyOutcome::Executed(_)));

        // Consume remaining frame budget with chat.post.
        for i in 1..budget_frames {
            let res = session.act("chat.post", &json!({ "text": "hi" }), TEST_NOW + i);
            prop_assert!(matches!(res, PolicyOutcome::Executed(_)));
        }
        prop_assert!(!session.is_parked());

        // Next chat.post exceeds frames budget -> Refused(Quota) + ParkEvent.
        let over = session.act(
            "chat.post",
            &json!({ "text": "over" }),
            TEST_NOW + budget_frames + 1,
        );
        match over {
            PolicyOutcome::Refused(refusal) => {
                prop_assert_eq!(refusal.kind, RefusalKind::Quota);
                let Some(park) = refusal.park_event else {
                    prop_assert!(false, "expected ParkEvent on quota exhaustion");
                    return Ok(());
                };
                prop_assert_eq!(park.kind, "agent_parked");
                prop_assert_eq!(park.reason, "quota_exhausted");
                prop_assert_eq!(park.message, QUOTA_PARK_EVENT);
                prop_assert_eq!(park.world, WORLD);
            }
            PolicyOutcome::Executed(_) => {
                prop_assert!(false, "expected quota refusal");
                return Ok(());
            }
        }
        prop_assert!(session.is_parked());

        // Further chat.post while parked returns Refused(Parked) without extra spend.
        let spend_before = session.spend(TEST_NOW + budget_frames + 2);
        let while_parked = session.act(
            "chat.post",
            &json!({ "text": "still parked" }),
            TEST_NOW + budget_frames + 2,
        );
        match while_parked {
            PolicyOutcome::Refused(refusal) => {
                prop_assert_eq!(refusal.kind, RefusalKind::Parked);
                prop_assert!(refusal.park_event.is_none());
            }
            PolicyOutcome::Executed(_) => {
                prop_assert!(false, "expected parked refusal");
                return Ok(());
            }
        }
        prop_assert_eq!(session.spend(TEST_NOW + budget_frames + 2), spend_before);

        // world.leave is never refused even when parked, and costs zero quota.
        let leave = session.act("world.leave", &json!({}), TEST_NOW + budget_frames + 3);
        prop_assert!(matches!(leave, PolicyOutcome::Executed(_)));
        prop_assert_eq!(session.spend(TEST_NOW + budget_frames + 3), spend_before);
        prop_assert_eq!(session.verify_audit(), Ok(()));
    }

    #[test]
    fn prop_mcp_policy_rate_limit_and_stale_token(
        max_calls in 1u64..4,
        window_secs in 5u64..60,
        stale_rev in 1u64..50,
    ) {
        let rate_limits = vec![RateLimit {
            tool: "chat.post".to_owned(),
            max_calls,
            window_secs,
        }];
        let grant = make_grant(5, 64, 64, 2, rate_limits);
        let Some(mut session) = make_session(grant, 11) else {
            prop_assert!(false, "failed to create PolicySession");
            return Ok(());
        };
        prop_assert!(
            matches!(
                session.act("world.join", &json!({ "capability": "cap-1" }), TEST_NOW),
                PolicyOutcome::Executed(_)
            ),
            "expected Executed for world.join"
        );

        // Mismatched screen_revision fails with StaleInput before rate limit / quota.
        let stale = session.act(
            "chat.post",
            &json!({ "text": "stale", "screen_revision": stale_rev }),
            TEST_NOW + 1,
        );
        match stale {
            PolicyOutcome::Refused(r) => prop_assert_eq!(r.kind, RefusalKind::StaleInput),
            PolicyOutcome::Executed(_) => {
                prop_assert!(false, "expected StaleInput refusal");
                return Ok(());
            }
        }

        // Exactly max_calls admitted inside window.
        let t_start = TEST_NOW + 2;
        for _ in 0..max_calls {
            let ok = session.act("chat.post", &json!({ "text": "ok" }), t_start);
            prop_assert!(matches!(ok, PolicyOutcome::Executed(_)));
        }

        // Next call inside window is rate-limited with zero quota charge.
        let spend_before = session.spend(t_start);
        let limited = session.act("chat.post", &json!({ "text": "too fast" }), t_start + 1);
        match limited {
            PolicyOutcome::Refused(r) => prop_assert_eq!(r.kind, RefusalKind::RateLimited),
            PolicyOutcome::Executed(_) => {
                prop_assert!(false, "expected RateLimited refusal");
                return Ok(());
            }
        }
        prop_assert_eq!(session.spend(t_start + 1), spend_before);

        // Once window_secs elapses, chat.post is admitted again.
        let after_window = session.act(
            "chat.post",
            &json!({ "text": "recovered" }),
            t_start + window_secs,
        );
        prop_assert!(matches!(after_window, PolicyOutcome::Executed(_)));
        prop_assert_eq!(session.verify_audit(), Ok(()));
    }

    #[test]
    fn prop_mcp_policy_refresh_ceiling_and_owner_summary(
        key_byte in 1u8..250,
    ) {
        let grant = make_grant(6, 16, 16, 2, Vec::new());
        let Some(mut session) = make_session(grant, key_byte) else {
            prop_assert!(false, "failed to create PolicySession");
            return Ok(());
        };

        // Refreshing with a ceiling that omits the session's world fails closed.
        let mut missing_world = session.grant().ceiling.clone();
        missing_world.worlds.clear();
        let bad_refresh = session.refresh_ceiling(missing_world);
        prop_assert!(matches!(
            bad_refresh,
            Err(refusal) if refusal.kind == RefusalKind::Ceiling
        ));

        // Lowering the ceiling (removing chat.post) takes effect immediately.
        let mut lowered = session.grant().ceiling.clone();
        lowered.tools.remove("chat.post");
        prop_assert_eq!(session.refresh_ceiling(lowered), Ok(()));

        prop_assert!(
            matches!(
                session.act("world.join", &json!({ "capability": "cap-1" }), TEST_NOW),
                PolicyOutcome::Executed(_)
            ),
            "expected Executed for world.join"
        );
        let refused_chat = session.act("chat.post", &json!({ "text": "nope" }), TEST_NOW + 1);
        prop_assert!(matches!(
            refused_chat,
            PolicyOutcome::Refused(r) if r.kind == RefusalKind::Ceiling
        ));

        let summary = session.owner_summary(TEST_NOW + 2);
        prop_assert_eq!(summary.actions, summary.executed + summary.refusals);
        let by_code_sum: u64 = summary.refusals_by_code.values().sum();
        prop_assert_eq!(by_code_sum, summary.refusals);
        prop_assert_eq!(summary.refusals_by_code.get("ceiling").copied(), Some(1));
        prop_assert!(!summary.parked);

        let rendered = summary.render();
        prop_assert!(rendered.contains("archivist"));
        prop_assert!(rendered.contains(WORLD));
        prop_assert!(!rendered.contains("parked, quota exhausted"));
    }

    #[test]
    fn prop_xmod_stored_ledger_rejoin_and_session_synth_hex_digest_coherence(
        agent_byte in 10u8..240,
        key_byte in 1u8..250,
    ) {
        let mut store = QuotaLedgerStore::new();
        let grant_a = make_grant(agent_byte, 16, 16, 2, Vec::new());
        let grant_b = grant_a.clone();

        let Some(bridge_a) = BridgeSession::start(&v1_tool_definitions()).ok() else {
            prop_assert!(false, "bridge start failed");
            return Ok(());
        };
        let mut session_a = match PolicySession::open_stored(
            grant_a,
            bridge_a,
            host_key(key_byte),
            &mut store,
            TEST_NOW,
        ) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "open_stored failed: {err:?}");
                return Ok(());
            }
        };

        // Duplicate live checkout for the same (agent, world) is rejected.
        let Some(bridge_dup) = BridgeSession::start(&v1_tool_definitions()).ok() else {
            prop_assert!(false, "bridge start failed");
            return Ok(());
        };
        let dup = PolicySession::open_stored(
            grant_b.clone(),
            bridge_dup,
            host_key(key_byte),
            &mut store,
            TEST_NOW,
        );
        prop_assert!(dup.is_err());

        prop_assert!(
            matches!(
                session_a.act("world.join", &json!({ "capability": "cap-1" }), TEST_NOW),
                PolicyOutcome::Executed(_)
            ),
            "expected Executed for world.join"
        );
        let spend_after_join = session_a.spend(TEST_NOW + 1);
        prop_assert_eq!(spend_after_join.frames, 1);
        prop_assert_eq!(spend_after_join.tool_calls, 1);

        // Cross-module: audit event hashes and signatures round-trip through session_synth hex + ct_eq_32.
        for event in session_a.audit_events() {
            prop_assert_eq!(&event.outcome, &AuditOutcome::Executed);
            let h_hex = hex_encode(&event.hash);
            let h_dec = match hex_decode_32(&h_hex, "audit_hash") {
                Ok(b) => b,
                Err(err) => {
                    prop_assert!(false, "hex_decode_32 failed: {err}");
                    return Ok(());
                }
            };
            prop_assert!(ct_eq_32(&h_dec, &event.hash));

            let s_hex = hex_encode(&event.signature);
            let s_dec = match hex_decode_64(&s_hex, "audit_sig") {
                Ok(b) => b,
                Err(err) => {
                    prop_assert!(false, "hex_decode_64 failed: {err}");
                    return Ok(());
                }
            };
            prop_assert_eq!(s_dec, event.signature);
        }

        // Closing returns the ledger; reopening preserves prior spend.
        session_a.close(&mut store);
        let Some(bridge_b) = BridgeSession::start(&v1_tool_definitions()).ok() else {
            prop_assert!(false, "bridge start failed");
            return Ok(());
        };
        let session_b = match PolicySession::open_stored(
            grant_b,
            bridge_b,
            host_key(key_byte),
            &mut store,
            TEST_NOW + 5,
        ) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "rejoin open_stored failed: {err:?}");
                return Ok(());
            }
        };
        prop_assert_eq!(session_b.spend(TEST_NOW + 5), spend_after_join);
    }
}
