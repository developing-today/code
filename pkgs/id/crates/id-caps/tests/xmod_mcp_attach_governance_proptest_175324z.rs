#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Cross-module property-based tests for `id_caps::mcp_attach` and
//! `id_caps::governance` (Refs #4403, Refs #25105).
//!
//! Verifies `GovernanceScopes` bitmask algebra, attenuation non-amplification,
//! wire-name parsing, and `McpAttachRegistry` tick-boundary staging,
//! resolver partitioning, and origin-based removability enforcement.

use id_caps::governance::GovernanceScopes;
use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpDetachRefusal, McpPublicationResolver, McpResolution,
    RemovabilityPolicy,
};
use proptest::prelude::*;

const WIRE_SCOPES: &[(&str, GovernanceScopes)] = &[
    ("flag", GovernanceScopes::FLAG),
    ("hide", GovernanceScopes::HIDE),
    ("close_report", GovernanceScopes::CLOSE_REPORT),
    ("decide_appeal", GovernanceScopes::DECIDE_APPEAL),
    ("revoke", GovernanceScopes::REVOKE),
    ("admit", GovernanceScopes::ADMIT),
    ("expel", GovernanceScopes::EXPEL),
    ("succeed", GovernanceScopes::SUCCEED),
    ("delegate", GovernanceScopes::DELEGATE),
];

fn arb_valid_scope_bits() -> impl Strategy<Value = u16> {
    0u16..=GovernanceScopes::all_recognized().bits()
}

fn arb_origin() -> impl Strategy<Value = AttachOrigin> {
    prop_oneof![
        Just(AttachOrigin::Config),
        Just(AttachOrigin::Flag),
        Just(AttachOrigin::AdminRuntime),
        Just(AttachOrigin::FleetBoot),
    ]
}

fn arb_target_name() -> impl Strategy<Value = String> {
    "[a-z]{3,10}-[0-9]{1,3}"
}

struct PrefixResolver;

impl McpPublicationResolver for PrefixResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        if target.starts_with("mcp-") {
            McpResolution::Mcp {
                endpoint: format!("https://{target}.example.invalid/mcp"),
            }
        } else if target.starts_with("plain-") {
            McpResolution::NotMcp
        } else {
            McpResolution::Unresolved {
                reason: "not_found".to_string(),
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// `GovernanceScopes::from_bits` accepts exactly bitmasks within
    /// `all_recognized()`, and union/intersect/contains/implied satisfy
    /// lattice laws.
    #[test]
    fn governance_scopes_bitmask_and_lattice_invariants(
        raw_bits in any::<u16>(),
        a_bits in arb_valid_scope_bits(),
        b_bits in arb_valid_scope_bits(),
    ) {
        let all_bits = GovernanceScopes::all_recognized().bits();
        let parsed = GovernanceScopes::from_bits(raw_bits);
        if raw_bits & !all_bits == 0 {
            prop_assert!(parsed.is_some());
            if let Some(s) = parsed {
                prop_assert_eq!(s.bits(), raw_bits);
                prop_assert_eq!(s.implied(), s);
                prop_assert_eq!(s.is_successor(), s.contains(GovernanceScopes::SUCCEED));
            }
        } else {
            prop_assert!(parsed.is_none());
        }

        if let (Some(a), Some(b)) = (
            GovernanceScopes::from_bits(a_bits),
            GovernanceScopes::from_bits(b_bits),
        ) {
            let u = a.union(b);
            let i = a.intersect(b);
            prop_assert!(u.contains(a));
            prop_assert!(u.contains(b));
            prop_assert!(a.contains(i));
            prop_assert!(b.contains(i));
            prop_assert_eq!(a.union(GovernanceScopes::EMPTY), a);
            prop_assert_eq!(a.intersect(GovernanceScopes::EMPTY), GovernanceScopes::EMPTY);
        } else {
            prop_assert!(false, "valid scope bits must decode");
        }
    }

    /// `GovernanceScopes::attenuate` succeeds if and only if the holder carries
    /// `DELEGATE` and already contains every requested bit; it can never
    /// manufacture `SUCCEED` or any unheld scope.
    #[test]
    fn governance_attenuate_never_amplifies(
        holder_bits in arb_valid_scope_bits(),
        req_bits in arb_valid_scope_bits(),
    ) {
        let Some(holder) = GovernanceScopes::from_bits(holder_bits) else {
            prop_assert!(false, "valid holder bits must decode");
            return Ok(());
        };
        let Some(req) = GovernanceScopes::from_bits(req_bits) else {
            prop_assert!(false, "valid requested bits must decode");
            return Ok(());
        };

        let expected = holder.contains(GovernanceScopes::DELEGATE) && holder.contains(req);
        let attenuated = holder.attenuate(req);
        if expected {
            prop_assert_eq!(attenuated, Some(req));
            if let Some(granted) = attenuated {
                prop_assert!(holder.contains(granted));
                if !holder.is_successor() {
                    prop_assert!(!granted.is_successor());
                }
            }
        } else {
            prop_assert!(attenuated.is_none());
        }
    }

    /// `GovernanceScopes::from_names` round-trips every subset of recognized
    /// wire scope names, rejects unknown names, and matches the `moderator`
    /// role preset.
    #[test]
    fn governance_from_names_and_roles(
        mask in 0u16..(1u16 << 9),
        bad_name in "[a-z]{4,10}_unknown",
    ) {
        let mut names: Vec<&str> = Vec::new();
        let mut expected = GovernanceScopes::EMPTY;
        for (idx, (name, scope)) in WIRE_SCOPES.iter().enumerate() {
            if (mask & (1u16 << idx)) != 0 {
                names.push(*name);
                expected = expected.union(*scope);
            }
        }

        prop_assert_eq!(GovernanceScopes::from_names(names.iter().copied()), Some(expected));

        let mut with_bad = names;
        with_bad.push(&bad_name);
        prop_assert_eq!(GovernanceScopes::from_names(with_bad), None);

        prop_assert_eq!(
            GovernanceScopes::from_role("moderator"),
            Some(GovernanceScopes::MODERATION)
        );
        prop_assert!(GovernanceScopes::MODERATION.is_moderator());
        prop_assert!(!GovernanceScopes::MODERATION.is_successor());
        prop_assert!(GovernanceScopes::from_role(&bad_name).is_none());
    }

    /// `McpAttachRegistry` enforces tick-boundary visibility, monotonic tick
    /// numbers, `list_changed` transitions, and the exact `RemovabilityPolicy`
    /// matrix across all `AttachOrigin` variants.
    #[test]
    fn mcp_attach_tick_boundary_and_removability_matrix(
        allow_cfg in any::<bool>(),
        allow_flag in any::<bool>(),
        allow_admin in any::<bool>(),
        allow_boot in any::<bool>(),
        origin in arb_origin(),
        suffix in arb_target_name(),
    ) {
        let policy = RemovabilityPolicy::default()
            .with(AttachOrigin::Config, allow_cfg)
            .with(AttachOrigin::Flag, allow_flag)
            .with(AttachOrigin::AdminRuntime, allow_admin)
            .with(AttachOrigin::FleetBoot, allow_boot);

        let expected_removable = match origin {
            AttachOrigin::Config => allow_cfg,
            AttachOrigin::Flag => allow_flag,
            AttachOrigin::AdminRuntime => allow_admin,
            AttachOrigin::FleetBoot => allow_boot,
        };
        prop_assert_eq!(policy.removable(origin), expected_removable);

        let mut reg = McpAttachRegistry::new(policy);
        prop_assert_eq!(reg.removable(origin), expected_removable);
        prop_assert!(!reg.has_staged());

        let target = format!("mcp-{suffix}");
        let report = reg.attach([target.as_str()], origin, &PrefixResolver);
        prop_assert_eq!(report.staged, vec![target.clone()]);
        prop_assert!(reg.has_staged());

        let snap1 = reg.begin_tick();
        prop_assert_eq!(snap1.tick, 1);
        prop_assert!(snap1.list_changed);
        prop_assert!(!reg.has_staged());
        if let Some(entry) = snap1.get(&target) {
            prop_assert_eq!(entry.origin, origin);
            prop_assert_eq!(entry.target.as_str(), target.as_str());
        } else {
            prop_assert!(false, "attached target must be present after begin_tick");
        }

        let snap2 = reg.begin_tick();
        prop_assert_eq!(snap2.tick, 2);
        prop_assert!(!snap2.list_changed);

        let detach_res = reg.detach(&target);
        if expected_removable {
            prop_assert_eq!(detach_res, Ok(()));
            let snap3 = reg.begin_tick();
            prop_assert!(snap3.list_changed);
            prop_assert!(snap3.get(&target).is_none());
            prop_assert_eq!(reg.detach(&target), Err(McpDetachRefusal::NotAttached));
        } else {
            prop_assert_eq!(detach_res, Err(McpDetachRefusal::NotRemovable { origin }));
            let snap3 = reg.begin_tick();
            prop_assert!(!snap3.list_changed);
            prop_assert!(snap3.get(&target).is_some());
        }
    }

    /// `McpAttachRegistry::attach` partitions mixed resolver outcomes into
    /// disjoint `AttachReport` buckets and only activates `Mcp` targets.
    #[test]
    fn mcp_attach_partitions_mixed_targets_disjointly(
        mcp_id in arb_target_name(),
        plain_id in arb_target_name(),
        missing_id in arb_target_name(),
        origin in arb_origin(),
    ) {
        let mcp_target = format!("mcp-{mcp_id}");
        let plain_target = format!("plain-{plain_id}");
        let missing_target = format!("other-{missing_id}");

        let mut reg = McpAttachRegistry::new(RemovabilityPolicy::default());
        let report = reg.attach(
            [
                mcp_target.as_str(),
                plain_target.as_str(),
                missing_target.as_str(),
                "   ",
            ],
            origin,
            &PrefixResolver,
        );

        prop_assert_eq!(report.staged, vec![mcp_target.clone()]);
        prop_assert_eq!(report.not_mcp, vec![plain_target]);
        prop_assert_eq!(report.unresolved.len(), 1);
        prop_assert_eq!(report.unresolved[0].0.as_str(), missing_target.as_str());
        prop_assert_eq!(report.invalid, vec!["   ".to_string()]);

        let snap = reg.begin_tick();
        prop_assert_eq!(snap.entries.len(), 1);
        prop_assert!(snap.get(&mcp_target).is_some());

        // Re-attaching the same target reports already_attached without re-staging.
        let repeat = reg.attach([mcp_target.as_str()], origin, &PrefixResolver);
        prop_assert!(repeat.staged.is_empty());
        prop_assert_eq!(repeat.already_attached, vec![mcp_target]);
    }
}
