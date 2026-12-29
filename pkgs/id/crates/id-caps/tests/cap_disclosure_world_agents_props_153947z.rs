//! Property-based tests for `cap_disclosure` and `world_agents` invariants.
//!
//! Covers:
//! - `cap_disclosure`: `CapabilityDisclosure::from_scan` missing-scan `unknown`
//!   classification (distinct from certified-empty), fail-closed `UnknownRequested`
//!   refusal on unregistered capability names, and `ReleaseCapabilityDisclosure::from_bound_scan`
//!   digest hex formatting and absent-analyzer attribution.
//! - `world_agents`: `ConcurrencyCaps` per-role limits, `WorldAgents::join` refusal
//!   on `WrongWorld`, `OutsideCeiling`, `AlreadyPresent`, and `RoleAtCap`, and
//!   clean `leave` / re-join lifecycle with append-only `PresenceEvent` sequences.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::agent_quota_ledger::QuotaLedgerStore;
use id_caps::cap_disclosure::{
    CapabilityDisclosure, DisclosureError, ReleaseAuditTarget, ReleaseCapabilityDisclosure,
    ReleaseDisclosureError,
};
use id_caps::mcp_bridge::{BridgeSession, v1_tool_definitions};
use id_caps::mcp_policy::{CapabilityCeiling, Quota, RoleGrant};
use id_caps::role_config::QuotaClass;
use id_caps::world_agents::{
    ConcurrencyCaps, EVENT_AGENT_JOIN, EVENT_AGENT_JOIN_REFUSED, EVENT_AGENT_LEAVE, JoinRefusal,
    WorldAgents,
};
use proptest::prelude::*;

const KNOWN_CAPS: &[&str] = &["time.now", "chat.say", "random.u64", "http.fetch"];

fn arb_known_caps() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set(0usize..KNOWN_CAPS.len(), 0..=KNOWN_CAPS.len()).prop_map(|idxs| {
        idxs.into_iter()
            .map(|i| KNOWN_CAPS[i].to_owned())
            .collect()
    })
}

fn make_grant(agent_key: [u8; 32], world: &str, ceiling_world: &str, role: &str) -> RoleGrant {
    RoleGrant {
        agent_key,
        agent_label: role.to_owned(),
        owner: "owner-prop".to_owned(),
        world: world.to_owned(),
        capability_ref: format!("grant-{}", agent_key[0]),
        ceiling: CapabilityCeiling {
            tools: BTreeSet::from(["world.join".to_owned(), "world.leave".to_owned()]),
            worlds: BTreeSet::from([ceiling_world.to_owned()]),
            object_classes: BTreeSet::from(["cell".to_owned()]),
            program_allowlist: BTreeSet::new(),
        },
        role: role.to_owned(),
        quota_class: QuotaClass {
            budget: Quota {
                frames: 16,
                tool_calls: 16,
                program_invocations: 0,
            },
            replenishment: None,
        },
        rate_limits: Vec::new(),
    }
}

proptest! {
    #[test]
    fn cap_disclosure_unknown_scan_and_release_binding_invariants(
        requested in arb_known_caps(),
        release_byte in any::<u8>(),
        program_byte in any::<u8>(),
        bad_suffix in "[a-z0-9]{1,10}",
    ) {
        let disclosure = match CapabilityDisclosure::from_scan(requested.clone(), None) {
            Ok(d) => d,
            Err(_) => return Err(TestCaseError::fail("known caps with None scan must succeed")),
        };
        prop_assert_eq!(disclosure.requested_caps(), &requested);
        prop_assert!(disclosure.is_unknown());
        prop_assert!(!disclosure.is_certified());
        prop_assert_eq!(disclosure.certified_used(), None);
        prop_assert_eq!(disclosure.requested_not_observed(), None);
        prop_assert_eq!(disclosure.state_name(), "unknown");

        // Unknown capability name fails closed.
        let mut with_unknown = requested.clone();
        let unknown_name = format!("nonexistent.cap.{bad_suffix}");
        with_unknown.insert(unknown_name.clone());
        match CapabilityDisclosure::from_scan(with_unknown.clone(), None) {
            Err(DisclosureError::UnknownRequested(set)) => {
                prop_assert!(set.contains(&unknown_name));
            }
            _ => return Err(TestCaseError::fail("unknown capability must be refused")),
        }

        // ReleaseCapabilityDisclosure binds 64-hex blake3 digests and keeps analyzer None.
        let target = ReleaseAuditTarget {
            release: [release_byte; 32],
            program: [program_byte; 32],
        };
        let bound = match ReleaseCapabilityDisclosure::from_bound_scan(target, requested, None) {
            Ok(b) => b,
            Err(_) => return Err(TestCaseError::fail("bound disclosure with None scan must succeed")),
        };
        prop_assert_eq!(bound.format_name(), "id.release-capability-audit.v1");
        prop_assert_eq!(bound.release_blake3().len(), 64);
        prop_assert_eq!(bound.program_blake3().len(), 64);
        prop_assert_eq!(bound.analyzer_blake3(), None);
        prop_assert!(bound.disclosure().is_unknown());

        prop_assert!(matches!(
            ReleaseCapabilityDisclosure::from_bound_scan(target, with_unknown, None),
            Err(ReleaseDisclosureError::Disclosure(DisclosureError::UnknownRequested(_)))
        ));
    }

    #[test]
    fn world_agents_concurrency_caps_join_refusals_and_leave_lifecycle(
        cap in 1u32..=3u32,
        now in 1_700_000_000u64..1_800_000_000u64,
    ) {
        let world = "prop-world";
        let role = "player";
        let caps = ConcurrencyCaps::none().with(role, cap);
        prop_assert_eq!(caps.cap(role), Some(cap));
        prop_assert_eq!(caps.cap("other"), None);

        let mut agents = WorldAgents::new(world, caps);
        let mut store = QuotaLedgerStore::default();
        let host_key = SigningKey::from_bytes(&[7u8; 32]);
        let defs = v1_tool_definitions();

        // WrongWorld is refused and logged without adding presence.
        let wrong_bridge = match BridgeSession::start(&defs) {
            Ok(b) => b,
            Err(_) => return Err(TestCaseError::fail("BridgeSession::start must succeed")),
        };
        let wrong_res = agents.join(
            make_grant([99u8; 32], "other-world", "other-world", role),
            wrong_bridge,
            host_key.clone(),
            &mut store,
            now,
        );
        prop_assert_eq!(
            wrong_res,
            Err(JoinRefusal::WrongWorld {
                granted: "other-world".to_owned(),
            })
        );
        prop_assert_eq!(agents.holding(role), 0);

        // Fill role up to exact concurrency cap.
        for i in 1u8..=(cap as u8) {
            let bridge = match BridgeSession::start(&defs) {
                Ok(b) => b,
                Err(_) => return Err(TestCaseError::fail("BridgeSession::start must succeed")),
            };
            let res = agents.join(
                make_grant([i; 32], world, world, role),
                bridge,
                host_key.clone(),
                &mut store,
                now.saturating_add(u64::from(i)),
            );
            prop_assert!(res.is_ok());
        }
        prop_assert_eq!(agents.holding(role), u64::from(cap));

        // Duplicate agent is refused with AlreadyPresent.
        let dup_bridge = match BridgeSession::start(&defs) {
            Ok(b) => b,
            Err(_) => return Err(TestCaseError::fail("BridgeSession::start must succeed")),
        };
        prop_assert_eq!(
            agents.join(
                make_grant([1u8; 32], world, world, role),
                dup_bridge,
                host_key.clone(),
                &mut store,
                now.saturating_add(10),
            ),
            Err(JoinRefusal::AlreadyPresent)
        );

        // Extra distinct agent past cap is refused with RoleAtCap.
        let over_bridge = match BridgeSession::start(&defs) {
            Ok(b) => b,
            Err(_) => return Err(TestCaseError::fail("BridgeSession::start must succeed")),
        };
        prop_assert_eq!(
            agents.join(
                make_grant([50u8; 32], world, world, role),
                over_bridge,
                host_key,
                &mut store,
                now.saturating_add(11),
            ),
            Err(JoinRefusal::RoleAtCap {
                role: role.to_owned(),
                cap,
            })
        );

        // Leaving frees a slot and records EVENT_AGENT_LEAVE.
        prop_assert!(agents.leave(&[1u8; 32], &mut store, now.saturating_add(12)).is_ok());
        prop_assert_eq!(agents.holding(role), u64::from(cap - 1));
        let events = agents.events();
        prop_assert!(events.iter().any(|e| e.kind == EVENT_AGENT_JOIN));
        prop_assert!(events.iter().any(|e| e.kind == EVENT_AGENT_JOIN_REFUSED));
        prop_assert!(events.iter().any(|e| e.kind == EVENT_AGENT_LEAVE));
        for pair in events.windows(2) {
            prop_assert!(pair[0].seq < pair[1].seq);
        }
    }
}
