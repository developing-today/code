#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Cross-module property-based invariants across `constitution`, `governance`,
//! and `owner_review`.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::constitution::{
    Authority, Charter, ConstitutionError, MAX_APPEAL_LEVELS, MAX_PERIOD_MS,
    MAX_PRE_APPROVAL_REVIEWERS, Outcome, Power, Proposal, Tally, Threshold, ratify,
};
use id_caps::governance::GovernanceScopes;
use id_caps::mcp_bridge::{BridgeSession, v1_tool_definitions};
use id_caps::mcp_policy::{CapabilityCeiling, PolicyOutcome, PolicySession, Quota, RoleGrant};
use id_caps::owner_review::{
    OfferRefusal, ReviewDecision, ReviewError, ReviewQueue, short_key,
};
use id_caps::role_config::{QuotaClass, ReviewPolicy};
use proptest::prelude::*;
use serde_json::json;

fn arb_threshold() -> impl Strategy<Value = Threshold> {
    (1u8..=100u8, 51u8..=100u8).prop_map(|(quorum_percent, approve_percent)| Threshold {
        quorum_percent,
        approve_percent,
    })
}

fn arb_charter() -> impl Strategy<Value = Charter> {
    (
        arb_threshold(),
        arb_threshold(),
        0u64..=MAX_PERIOD_MS,
        0u64..=MAX_PERIOD_MS,
        1u8..=MAX_APPEAL_LEVELS,
        0u64..=MAX_PERIOD_MS,
        0u64..=MAX_PERIOD_MS,
        arb_threshold(),
        any::<bool>(),
        1u8..=MAX_PRE_APPROVAL_REVIEWERS,
    )
        .prop_map(
            |(
                ordinary,
                raw_amend,
                notice_ms,
                amendment_delay_ms,
                appeal_levels,
                appeal_window_ms,
                moderator_term_ms,
                recall,
                pre_approval,
                pre_approval_reviewers,
            )| {
                let amendment = Threshold {
                    quorum_percent: raw_amend.quorum_percent.max(ordinary.quorum_percent),
                    approve_percent: raw_amend.approve_percent.max(ordinary.approve_percent),
                };
                Charter {
                    ordinary,
                    amendment,
                    notice_ms,
                    amendment_delay_ms,
                    appeal_levels,
                    appeal_window_ms,
                    moderator_term_ms,
                    recall,
                    pre_approval,
                    pre_approval_reviewers,
                }
            },
        )
}

proptest! {
    #[test]
    fn proptest_charter_ratify_authority_and_amendment_delay_invariants(
        charter in arb_charter(),
        next_charter in arb_charter(),
        power_idx in 0usize..Power::ALL.len(),
        eligible in 0u64..=1_000u64,
        approve in 0u64..=1_000u64,
        reject in 0u64..=1_000u64,
        opened_at_ms in 0u64..=(u64::MAX / 2),
        elapsed_ms in 0u64..=(MAX_PERIOD_MS * 2),
    ) {
        prop_assert!(charter.validate().is_ok());
        prop_assert!(next_charter.validate().is_ok());

        let power = Power::ALL[power_idx];
        let is_amend = power == Power::AmendCharter;
        let now_ms = opened_at_ms.saturating_add(elapsed_ms);
        let tally = Tally { eligible, approve, reject };

        // Mismatched `amended` field is always refused before authority or tally checks.
        let bad_proposal = Proposal {
            power,
            opened_at_ms,
            amended: if is_amend { None } else { Some(next_charter.clone()) },
        };
        prop_assert_eq!(
            ratify(&charter, &bad_proposal, tally, now_ms),
            Err(ConstitutionError::AmendmentMismatch)
        );

        let proposal = Proposal {
            power,
            opened_at_ms,
            amended: if is_amend { Some(next_charter) } else { None },
        };
        let outcome = ratify(&charter, &proposal, tally, now_ms).unwrap();

        match power.authority() {
            Authority::Invariant => prop_assert_eq!(outcome, Outcome::Forbidden),
            Authority::HostOperator => prop_assert_eq!(outcome, Outcome::HostOnly),
            Authority::WorldAdmin | Authority::Community => {
                let until_ms = opened_at_ms.saturating_add(charter.notice_ms);
                if now_ms < until_ms {
                    prop_assert_eq!(outcome, Outcome::NoticePending { until_ms });
                } else if !charter.threshold_for(power).met_by(tally) {
                    prop_assert_eq!(outcome, Outcome::NotPassed);
                } else if power.authority() == Authority::WorldAdmin {
                    prop_assert_eq!(outcome, Outcome::AwaitsAdmin);
                } else if is_amend {
                    // Must use the current charter's amendment_delay_ms, never the proposed one.
                    prop_assert_eq!(
                        outcome,
                        Outcome::Effective {
                            effective_at_ms: now_ms.saturating_add(charter.amendment_delay_ms),
                        }
                    );
                } else {
                    prop_assert_eq!(outcome, Outcome::Effective { effective_at_ms: now_ms });
                }
            }
        }

        // Threshold::met_by rejects invalid tallies (zero eligible or cast > eligible).
        let th = charter.threshold_for(power);
        if eligible == 0 || u128::from(approve) + u128::from(reject) > u128::from(eligible) {
            prop_assert!(!th.met_by(tally));
        } else if th.met_by(tally) && approve.saturating_add(reject) < eligible {
            // Monotonicity: adding one approval within eligible never flips true -> false.
            let boosted = Tally {
                eligible,
                approve: approve + 1,
                reject,
            };
            prop_assert!(th.met_by(boosted));
        }
    }

    #[test]
    fn proptest_governance_scopes_lattice_attenuation_and_wire_roundtrip(
        a_bits in 0u16..512u16,
        b_bits in 0u16..512u16,
        c_bits in 0u16..512u16,
        extra_high in 1u16..=127u16,
    ) {
        let a = GovernanceScopes::from_bits(a_bits).unwrap();
        let b = GovernanceScopes::from_bits(b_bits).unwrap();
        let c = GovernanceScopes::from_bits(c_bits).unwrap();

        prop_assert_eq!(a.bits(), a_bits);
        prop_assert_eq!(a.implied(), a);

        // Any bit outside the 9 recognized bits is rejected fail-closed.
        let invalid_bits = a_bits | (extra_high << 9);
        prop_assert!(GovernanceScopes::from_bits(invalid_bits).is_none());

        // Lattice laws.
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert_eq!(a.union(a), a);
        prop_assert_eq!(a.intersect(a), a);
        prop_assert_eq!(a.intersect(b).contains(c), a.contains(c) && b.contains(c));

        // Attenuation requires DELEGATE and subset containment; never manufactures SUCCEED.
        match a.attenuate(b) {
            Some(delegated) => {
                prop_assert_eq!(delegated, b);
                prop_assert!(a.contains(GovernanceScopes::DELEGATE));
                prop_assert!(a.contains(b));
                if !a.is_successor() {
                    prop_assert!(!delegated.is_successor());
                }
            }
            None => {
                prop_assert!(!a.contains(GovernanceScopes::DELEGATE) || !a.contains(b));
            }
        }

        // Unknown wire names are rejected fail-closed.
        prop_assert!(GovernanceScopes::from_names(["flag", "unknown_scope"]).is_none());
        prop_assert_eq!(
            // MODERATION now spans the report/appeal/revoke
            // neighbourhood (five actions, including "revoke").
            GovernanceScopes::from_names(["flag", "hide", "close_report", "decide_appeal", "revoke"]),
            Some(GovernanceScopes::MODERATION)
        );
    }

    #[test]
    fn proptest_owner_review_queue_ttl_expiry_and_denial_invariants(
        agent_key in any::<[u8; 32]>(),
        host_seed in any::<[u8; 32]>(),
        now in 1u64..=10_000_000u64,
        ttl_secs in 1u64..=86_400u64,
        unknown_id in 100u64..=10_000u64,
    ) {
        let short = short_key(&agent_key);
        prop_assert!(!short.is_empty());
        prop_assert!(short.chars().all(|ch| ch.is_ascii_hexdigit()));

        let defs = v1_tool_definitions();
        let bridge = BridgeSession::start(&defs).unwrap();
        let grant = RoleGrant {
            agent_key,
            agent_label: "scout".to_owned(),
            owner: "alice".to_owned(),
            world: "world-1".to_owned(),
            capability_ref: "cap-ref-1".to_owned(),
            ceiling: CapabilityCeiling {
                tools: BTreeSet::from(["world.join".to_owned()]),
                worlds: BTreeSet::from(["world-1".to_owned()]),
                object_classes: BTreeSet::new(),
                program_allowlist: BTreeSet::new(),
            },
            role: "scout".to_owned(),
            quota_class: QuotaClass {
                budget: Quota {
                    frames: 10,
                    tool_calls: 10,
                    program_invocations: 10,
                },
                replenishment: None,
            },
            rate_limits: Vec::new(),
        };
        let mut session = PolicySession::new(grant, bridge, SigningKey::from_bytes(&host_seed), now);
        let args = json!({"text": "hello"});
        let outcome = session.act("chat.post", &args, now);
        prop_assert!(matches!(outcome, PolicyOutcome::Refused(_)));

        let mut queue = ReviewQueue::new(ttl_secs);
        prop_assert_eq!(
            queue.deny(unknown_id, "alice", now),
            Err(ReviewError::NotPending { request_id: unknown_id })
        );

        let off_policy = ReviewPolicy {
            queue_above_ceiling: false,
            digest_every_refusals: 0,
        };
        prop_assert_eq!(
            queue.offer(&session, &off_policy, "chat.post", &args, now),
            Err(OfferRefusal::QueueingOff)
        );

        let on_policy = ReviewPolicy {
            queue_above_ceiling: true,
            digest_every_refusals: 0,
        };
        let req_id = queue.offer(&session, &on_policy, "chat.post", &args, now).unwrap();
        prop_assert_eq!(
            queue.offer(&session, &on_policy, "chat.post", &args, now),
            Err(OfferRefusal::AlreadyHeld { request_id: req_id })
        );
        prop_assert_eq!(
            queue.deny(req_id, "mallory", now),
            Err(ReviewError::NotOwner {
                request_id: req_id,
                owner: "alice".to_owned(),
            })
        );

        let expired = queue.expire(now.saturating_add(ttl_secs));
        prop_assert_eq!(expired, vec![req_id]);
        prop_assert!(queue.pending().is_empty());
        prop_assert_eq!(queue.resolutions().len(), 1);
        prop_assert_eq!(queue.resolutions()[0].decision.clone(), ReviewDecision::Expired);
    }
}
