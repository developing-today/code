//! Property-based tests for `world_agents` and `creation_cap`.
//!
//! Producer batch `20261223-160522z` (Refs #4403, Refs #25105).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::agent_quota_ledger::QuotaLedgerStore;
use id_caps::creation_cap::{
    AttenuateError, Attenuation, CreationAct, CreationCap, CreationDenial, CreationGrant,
    CreationLedger, CreationRequest, CreationRights, IssueError, MAX_KIND_LEN, MAX_NAMESPACE_LEN,
    Namespace, ObjectKind, SourceEvent,
};
use id_caps::mcp_bridge::{BridgeSession, v1_tool_definitions};
use id_caps::mcp_policy::{CapabilityCeiling, Quota, RoleGrant};
use id_caps::role_config::QuotaClass;
use id_caps::world_agents::{
    ConcurrencyCaps, EVENT_AGENT_JOIN, EVENT_AGENT_JOIN_REFUSED, EVENT_AGENT_LEAVE, JoinRefusal,
    WorldAgents,
};
use proptest::prelude::*;

fn sample_grant(agent_byte: u8, world: &str, ceiling_world: &str, role: &str) -> RoleGrant {
    RoleGrant {
        agent_key: [agent_byte; 32],
        agent_label: role.to_owned(),
        owner: "owner".to_owned(),
        world: world.to_owned(),
        capability_ref: format!("grant-{agent_byte}"),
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
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn world_agents_concurrency_caps_wrong_world_and_leave_lifecycle(
        cap_limit in 1u32..=3u32,
        first_byte in 1u8..=200u8,
    ) {
        let world = "arena";
        let now = 1_700_000_000u64;
        let caps = ConcurrencyCaps::none().with("participant", cap_limit);
        prop_assert_eq!(caps.cap("participant"), Some(cap_limit));
        prop_assert_eq!(caps.cap("other"), None);

        let mut agents = WorldAgents::new(world, caps);
        let mut store = QuotaLedgerStore::default();
        let Ok(bridge_wrong) = BridgeSession::start(&v1_tool_definitions()) else {
            prop_assert!(false, "v1_tool_definitions must start bridge");
            return Ok(());
        };
        let wrong_world_grant = sample_grant(first_byte, "other-world", "other-world", "participant");
        prop_assert_eq!(
            agents.join(
                wrong_world_grant,
                bridge_wrong,
                SigningKey::from_bytes(&[9; 32]),
                &mut store,
                now,
            ),
            Err(JoinRefusal::WrongWorld {
                granted: "other-world".to_owned(),
            })
        );
        prop_assert_eq!(
            agents.events().last().map(|ev| ev.kind.as_str()),
            Some(EVENT_AGENT_JOIN_REFUSED)
        );

        let mut joined_keys = Vec::new();
        for offset in 0..cap_limit {
            let key_byte = first_byte.wrapping_add(offset as u8).max(1);
            let key = [key_byte; 32];
            if joined_keys.contains(&key) {
                continue;
            }
            let Ok(bridge) = BridgeSession::start(&v1_tool_definitions()) else {
                prop_assert!(false, "v1_tool_definitions must start bridge");
                return Ok(());
            };
            let g = sample_grant(key_byte, world, world, "participant");
            prop_assert_eq!(
                agents.join(g, bridge, SigningKey::from_bytes(&[7; 32]), &mut store, now),
                Ok(())
            );
            joined_keys.push(key);
        }
        prop_assert_eq!(agents.holding("participant"), joined_keys.len() as u64);
        prop_assert_eq!(
            agents.events().last().map(|ev| ev.kind.as_str()),
            Some(EVENT_AGENT_JOIN)
        );

        if joined_keys.len() as u32 == cap_limit {
            let overflow_byte = first_byte.wrapping_add(50).max(1);
            if !joined_keys.contains(&[overflow_byte; 32]) {
                let Ok(bridge_over) = BridgeSession::start(&v1_tool_definitions()) else {
                    prop_assert!(false, "v1_tool_definitions must start bridge");
                    return Ok(());
                };
                let g_over = sample_grant(overflow_byte, world, world, "participant");
                prop_assert_eq!(
                    agents.join(g_over, bridge_over, SigningKey::from_bytes(&[7; 32]), &mut store, now),
                    Err(JoinRefusal::RoleAtCap {
                        role: "participant".to_owned(),
                        cap: cap_limit,
                    })
                );
            }
        }

        if let Some(first_key) = joined_keys.first() {
            prop_assert!(agents.leave(first_key, &mut store, now + 1).is_ok());
            prop_assert_eq!(
                agents.events().last().map(|ev| ev.kind.as_str()),
                Some(EVENT_AGENT_LEAVE)
            );
            prop_assert_eq!(
                agents.holding("participant"),
                (joined_keys.len() - 1) as u64
            );
        }
    }

    #[test]
    fn creation_cap_rights_attenuation_and_ledger_quota_invariants(
        raw_rights in any::<u8>(),
        quota in 1u64..=5u64,
        expires_at in 10u64..10_000u64,
        candidate_quota in 0u64..10u64,
        candidate_exp in 0u64..20_000u64,
        nonce in any::<u64>(),
    ) {
        prop_assert_eq!(
            CreationRights::from_bits(raw_rights).is_some(),
            (raw_rights & !CreationRights::ALL.bits()) == 0
        );
        prop_assert!(Namespace::new(&"a".repeat(MAX_NAMESPACE_LEN + 1)).is_err());
        prop_assert!(ObjectKind::new(&"k".repeat(MAX_KIND_LEN + 1)).is_err());

        let Ok(ns) = Namespace::new("world.notes") else {
            prop_assert!(false, "valid namespace must parse");
            return Ok(());
        };
        let Ok(other_ns) = Namespace::new("world.other") else {
            prop_assert!(false, "valid namespace must parse");
            return Ok(());
        };
        let Ok(kind_a) = ObjectKind::new("note") else {
            prop_assert!(false, "valid kind must parse");
            return Ok(());
        };
        let Ok(kind_b) = ObjectKind::new("tag") else {
            prop_assert!(false, "valid kind must parse");
            return Ok(());
        };

        let empty_holder_grant = CreationGrant {
            holder: String::new(),
            namespace: ns.clone(),
            kinds: BTreeSet::from([kind_a.clone()]),
            rights: CreationRights::ALL,
            quota,
            expires_at,
            nonce,
        };
        prop_assert_eq!(CreationCap::issue(empty_holder_grant), Err(IssueError::EmptyHolder));

        let grant = CreationGrant {
            holder: "app-notes".to_owned(),
            namespace: ns.clone(),
            kinds: BTreeSet::from([kind_a.clone()]),
            rights: CreationRights::OBJECTS,
            quota,
            expires_at,
            nonce,
        };
        let Ok(cap) = CreationCap::issue(grant) else {
            prop_assert!(false, "valid grant must issue");
            return Ok(());
        };

        let att = cap.attenuate(&Attenuation {
            kinds: None,
            rights: None,
            quota: Some(candidate_quota),
            expires_at: Some(candidate_exp),
        });
        if candidate_quota > quota {
            prop_assert_eq!(
                att,
                Err(AttenuateError::LargerQuota {
                    held: quota,
                    requested: candidate_quota,
                })
            );
        } else if candidate_exp > expires_at {
            prop_assert_eq!(
                att,
                Err(AttenuateError::LaterExpiry {
                    held: expires_at,
                    requested: candidate_exp,
                })
            );
        } else {
            prop_assert!(att.is_ok());
        }

        prop_assert_eq!(
            cap.attenuate(&Attenuation {
                kinds: Some(BTreeSet::from([kind_b.clone()])),
                ..Attenuation::default()
            }),
            Err(AttenuateError::KindNotHeld(kind_b.clone()))
        );

        let mut ledger = CreationLedger::new();
        let req_bad_ns = CreationRequest {
            namespace: other_ns.clone(),
            kind: kind_a.clone(),
            act: CreationAct::Object,
            source: SourceEvent::Bridge {
                network: "irc".to_owned(),
                message_id: "m1".to_owned(),
            },
        };
        prop_assert_eq!(
            ledger.authorize(&cap, &req_bad_ns, expires_at - 1),
            Err(CreationDenial::WrongNamespace {
                held: ns.clone(),
                requested: other_ns,
            })
        );
        prop_assert_eq!(ledger.used(&cap.grant), 0);

        let req_ok = CreationRequest {
            namespace: ns,
            kind: kind_a,
            act: CreationAct::Object,
            source: SourceEvent::Fetch {
                url: "https://example.org/feed".to_owned(),
                capture: [1u8; 32],
            },
        };
        for step in 1..=quota {
            let auth = ledger.authorize(&cap, &req_ok, expires_at - 1);
            prop_assert!(auth.is_ok());
            prop_assert_eq!(ledger.used(&cap.grant), step);
        }
        let exhausted = ledger.authorize(&cap, &req_ok, expires_at - 1);
        prop_assert!(matches!(exhausted, Err(CreationDenial::QuotaExhausted(_))));
        prop_assert_eq!(ledger.exhaustion_events().len(), 1);
        let _ = ledger.authorize(&cap, &req_ok, expires_at - 1);
        prop_assert_eq!(ledger.exhaustion_events().len(), 1);
    }
}
