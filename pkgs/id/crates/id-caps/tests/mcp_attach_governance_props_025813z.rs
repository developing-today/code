//! Property-based tests for `mcp_attach` and `governance` (`id-caps`).
//!
//! Covers MCP attachment staging, tick boundary commits, removability policies,
//! target partitioning invariants, and `GovernanceScopes` lattice, implication,
//! role, and attenuation laws.

use std::collections::BTreeMap;

use id_caps::governance::GovernanceScopes;
use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpDetachRefusal, McpPublicationResolver, McpResolution,
    RemovabilityPolicy,
};
use proptest::prelude::*;

fn arb_origin() -> impl Strategy<Value = AttachOrigin> {
    prop_oneof![
        Just(AttachOrigin::Config),
        Just(AttachOrigin::Flag),
        Just(AttachOrigin::AdminRuntime),
        Just(AttachOrigin::FleetBoot),
    ]
}

fn arb_policy() -> impl Strategy<Value = RemovabilityPolicy> {
    (any::<bool>(), any::<bool>(), any::<bool>(), any::<bool>()).prop_map(
        |(cfg, flg, adm, flt)| {
            RemovabilityPolicy::default()
                .with(AttachOrigin::Config, cfg)
                .with(AttachOrigin::Flag, flg)
                .with(AttachOrigin::AdminRuntime, adm)
                .with(AttachOrigin::FleetBoot, flt)
        },
    )
}

fn arb_target() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9/._-]{1,18}"
}

struct MapResolver {
    entries: BTreeMap<String, McpResolution>,
}

impl McpPublicationResolver for MapResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        self.entries
            .get(target)
            .cloned()
            .unwrap_or_else(|| McpResolution::Unresolved {
                reason: String::from("not found"),
            })
    }
}

fn arb_scope_bits() -> impl Strategy<Value = GovernanceScopes> {
    let all = GovernanceScopes::all_recognized().bits();
    (0_u16..=all).prop_filter_map("valid recognized scope bits", GovernanceScopes::from_bits)
}

proptest! {
    /// Every input target to `McpAttachRegistry::attach` lands in exactly one report bucket,
    /// and staging never mutates the applied view until `begin_tick`.
    #[test]
    fn attach_partitions_inputs_and_commits_on_tick(
        targets in prop::collection::vec(arb_target(), 1..=8),
        origin in arb_origin(),
        policy in arb_policy(),
    ) {
        let mut entries = BTreeMap::new();
        for (idx, t) in targets.iter().enumerate() {
            let res = match idx % 3 {
                0 => McpResolution::Mcp {
                    endpoint: format!("mcp://host/{t}"),
                },
                1 => McpResolution::NotMcp,
                _ => McpResolution::Unresolved {
                    reason: String::from("offline"),
                },
            };
            entries.entry(t.clone()).or_insert(res);
        }
        let resolver = MapResolver { entries };
        let mut reg = McpAttachRegistry::new(policy);

        let report = reg.attach(&targets, origin, &resolver);
        let total = report.staged.len()
            + report.already_attached.len()
            + report.not_mcp.len()
            + report.unresolved.len()
            + report.invalid.len();
        prop_assert_eq!(total, targets.len());
        prop_assert_eq!(reg.has_staged(), !report.staged.is_empty());

        let snap1 = reg.begin_tick();
        prop_assert_eq!(snap1.tick, 1);
        prop_assert_eq!(snap1.list_changed, !report.staged.is_empty());
        prop_assert!(!reg.has_staged());

        for staged_target in &report.staged {
            let attached = match snap1.get(staged_target) {
                Some(entry) => entry,
                None => {
                    return Err(TestCaseError::fail(format!(
                        "staged target {staged_target} missing from tick snapshot"
                    )));
                }
            };
            prop_assert_eq!(attached.origin, origin);
        }

        // Subsequent tick with no new staging reports list_changed == false.
        let snap2 = reg.begin_tick();
        prop_assert_eq!(snap2.tick, 2);
        prop_assert!(!snap2.list_changed);
        prop_assert_eq!(snap2.entries, snap1.entries);
    }

    /// `detach` respects `RemovabilityPolicy` for attached entries and refuses missing targets.
    #[test]
    fn detach_enforces_removability_policy_and_not_attached(
        target in arb_target(),
        missing in arb_target(),
        origin in arb_origin(),
        policy in arb_policy(),
    ) {
        let mut entries = BTreeMap::new();
        entries.insert(
            target.clone(),
            McpResolution::Mcp {
                endpoint: format!("mcp://node/{target}"),
            },
        );
        let resolver = MapResolver { entries };
        let mut reg = McpAttachRegistry::new(policy.clone());

        prop_assert_eq!(reg.removable(origin), policy.removable(origin));
        let _ = reg.attach([target.as_str()], origin, &resolver);
        let _ = reg.begin_tick();

        if missing != target {
            prop_assert_eq!(reg.detach(&missing), Err(McpDetachRefusal::NotAttached));
        }

        let res = reg.detach(&target);
        if policy.removable(origin) {
            prop_assert_eq!(res, Ok(()));
            let snap = reg.begin_tick();
            prop_assert!(snap.list_changed);
            prop_assert!(snap.get(&target).is_none());
        } else {
            prop_assert_eq!(res, Err(McpDetachRefusal::NotRemovable { origin }));
            let snap = reg.begin_tick();
            prop_assert!(!snap.list_changed);
            prop_assert!(snap.get(&target).is_some());
        }
    }

    /// `GovernanceScopes::from_bits` rejects any unrecognized bit outside `all_recognized()`.
    #[test]
    fn governance_from_bits_rejects_unrecognized_bits(raw in any::<u16>()) {
        let all = GovernanceScopes::all_recognized().bits();
        let parsed = GovernanceScopes::from_bits(raw);
        if (raw & !all) == 0 {
            match parsed {
                Some(scopes) => prop_assert_eq!(scopes.bits(), raw),
                None => return Err(TestCaseError::fail("recognized bits should parse")),
            }
        } else {
            prop_assert!(parsed.is_none());
        }
    }

    /// Union, intersection, and `contains` satisfy Boolean lattice laws.
    #[test]
    fn governance_scopes_boolean_lattice_laws(
        a in arb_scope_bits(),
        b in arb_scope_bits(),
        c in arb_scope_bits(),
    ) {
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert_eq!(a.union(b).union(c), a.union(b.union(c)));
        prop_assert_eq!(a.intersect(b).intersect(c), a.intersect(b.intersect(c)));
        prop_assert!(a.union(b).contains(a));
        prop_assert!(a.union(b).contains(b));
        prop_assert!(a.contains(a.intersect(b)));
        prop_assert!(b.contains(a.intersect(b)));
        prop_assert!(a.contains(GovernanceScopes::EMPTY));
    }

    /// `implied` is extensive, monotone, and idempotent, and `attenuate` never escalates beyond `self.implied()`.
    #[test]
    fn governance_implied_and_attenuate_invariants(
        parent in arb_scope_bits(),
        requested in arb_scope_bits(),
    ) {
        let imp = parent.implied();
        prop_assert!(imp.contains(parent));
        prop_assert_eq!(imp.implied(), imp);
        prop_assert_eq!(parent.is_successor(), parent.contains(GovernanceScopes::SUCCEED));

        match parent.attenuate(requested) {
            Some(granted) => {
                prop_assert_eq!(granted, requested);
                prop_assert!(imp.contains(granted));
            }
            None => {
                // Refusal has exactly three sources in the current
                // contract: requested names bits outside ALL_BITS, the
                // holder lacks DELEGATE, or requested is not a subset of
                // the implied set. The strategy only draws recognized
                // bits, so refusal implies one of the latter two.
                prop_assert!(
                    !imp.contains(requested)
                        || !parent.contains(GovernanceScopes::DELEGATE)
                );
            }
        }
    }

    /// `from_role` and `from_names` accept canonical names and fail closed on unknown strings.
    #[test]
    fn governance_roles_and_names_fail_closed(unknown in "unknown_[a-z]{3,10}") {
        prop_assert_eq!(
            GovernanceScopes::from_role("moderator"),
            Some(GovernanceScopes::MODERATION)
        );
        prop_assert!(GovernanceScopes::from_role(&unknown).is_none());
        prop_assert!(GovernanceScopes::from_names(["flag", unknown.as_str()]).is_none());

        let valid = GovernanceScopes::from_names(["flag", "hide", "close_report"]);
        let expected = GovernanceScopes::FLAG
            .union(GovernanceScopes::HIDE)
            .union(GovernanceScopes::CLOSE_REPORT);
        prop_assert_eq!(valid, Some(expected));
    }
}
