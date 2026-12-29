//! Cross-module property-based tests for `cap_state`, `mcp_attach`,
//! and `platform_context` in `id-caps` (`Refs #20785`, `Refs #4403`, `Refs #25105`).

use std::collections::BTreeMap;

use id_caps::cap_expr::{ParamVal, ShortfallNode, ShortfallReason};
use id_caps::cap_state::{
    CAP_STATE_KIND, CAP_STATE_VERSION, CapStateError, CapStateEvent, CapStateOptional, first_reason,
};
use id_caps::declaration::ContractVersion;
use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpDetachRefusal, McpPublicationResolver, McpResolution,
    RemovabilityPolicy,
};
use id_caps::platform_context::{
    CeilingTable, CeilingViolation, ContextError, LibraryManifest, PlatformContext, PlatformTarget,
    check_library,
};
use proptest::prelude::*;

fn arb_shortfall_reason() -> impl Strategy<Value = ShortfallReason> {
    prop_oneof![
        Just(ShortfallReason::UnknownCapability),
        Just(ShortfallReason::NotOfferedByHost),
        Just(ShortfallReason::NotOfferedByClient),
        Just(ShortfallReason::DeniedByUser),
        Just(ShortfallReason::UnknownParameter),
        Just(ShortfallReason::InvalidParameterType),
        Just(ShortfallReason::ParamNarrowingViolation),
        Just(ShortfallReason::IncompatibleMerge),
        Just(ShortfallReason::EmptyChoice),
        Just(ShortfallReason::DepthLimitExceeded),
    ]
}

fn arb_param_val() -> impl Strategy<Value = ParamVal> {
    prop_oneof![
        "[a-zA-Z0-9._:/-]{0,20}".prop_map(ParamVal::Str),
        any::<i64>().prop_map(ParamVal::Int),
        any::<bool>().prop_map(ParamVal::Bool),
        prop::collection::vec("[a-z0-9._-]{1,12}", 0..=4).prop_map(ParamVal::StrList),
    ]
}

fn arb_cap_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_.]{1,14}"
}

fn arb_cap_state_optional() -> impl Strategy<Value = CapStateOptional> {
    (
        any::<bool>(),
        prop::option::of(arb_shortfall_reason()),
        prop::option::of("[a-zA-Z0-9 .,_-]{1,30}"),
    )
        .prop_map(|(granted, reason, degrade_note)| {
            if granted {
                CapStateOptional {
                    granted: true,
                    reason: None,
                    degrade_note: None,
                }
            } else {
                CapStateOptional {
                    granted: false,
                    reason,
                    degrade_note,
                }
            }
        })
}

fn arb_valid_cap_state_event() -> impl Strategy<Value = CapStateEvent> {
    (
        "[0-9a-f]{8,32}",
        prop::collection::btree_map(
            arb_cap_name(),
            prop::collection::btree_map("[a-z_]{1,10}", arb_param_val(), 0..=3),
            0..=4,
        ),
        prop::collection::btree_map("[a-z][a-z0-9-]{1,14}", arb_cap_state_optional(), 0..=4),
    )
        .prop_map(|(agreement_hash, granted, optional)| CapStateEvent {
            agreement_hash,
            granted,
            kind: CAP_STATE_KIND.to_owned(),
            optional,
            version: CAP_STATE_VERSION,
        })
}

fn arb_origin() -> impl Strategy<Value = AttachOrigin> {
    prop_oneof![
        Just(AttachOrigin::Config),
        Just(AttachOrigin::Flag),
        Just(AttachOrigin::AdminRuntime),
        Just(AttachOrigin::FleetBoot),
    ]
}

struct PrefixResolver;

impl McpPublicationResolver for PrefixResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        if let Some(rest) = target.strip_prefix("mcp:") {
            McpResolution::Mcp {
                endpoint: format!("  ep-{rest}  "),
            }
        } else if target.starts_with("empty-ep:") {
            McpResolution::Mcp {
                endpoint: "   ".to_owned(),
            }
        } else if target.starts_with("plain:") {
            McpResolution::NotMcp
        } else {
            McpResolution::Unresolved {
                reason: "not found".to_owned(),
            }
        }
    }
}

fn expected_first_reason(node: &ShortfallNode) -> Option<ShortfallReason> {
    match node {
        ShortfallNode::Atom { reason, .. } => Some(*reason),
        ShortfallNode::AllOfFailed { children } => children.iter().find_map(expected_first_reason),
        ShortfallNode::AnyOfNoneMatched { attempted }
        | ShortfallNode::PreferNoneMatched { attempted } => {
            attempted.iter().find_map(expected_first_reason)
        }
    }
}

proptest! {
    #[test]
    fn cap_state_canonical_json_roundtrip_and_accessors(event in arb_valid_cap_state_event()) {
        let json1 = event.to_json().map_err(|e| TestCaseError::fail(format!("{e}")))?;
        let decoded = CapStateEvent::from_json(&json1)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert_eq!(&decoded, &event);

        let json2 = decoded.to_json().map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert_eq!(json1, json2);

        prop_assert_eq!(decoded.granted_count(), event.granted.len());
        prop_assert_eq!(decoded.optional_count(), event.optional.len());
        prop_assert!(!decoded.cap_granted("nonexistent.cap.xyz"));
        prop_assert!(!decoded.optional_granted("nonexistent-clause-xyz"));
        prop_assert_eq!(decoded.granted_params("nonexistent.cap.xyz"), None);
        prop_assert_eq!(decoded.optional_reason("nonexistent-clause-xyz"), None);
        prop_assert_eq!(decoded.optional_degrade_note("nonexistent-clause-xyz"), None);

        for (cap, params) in &event.granted {
            prop_assert!(decoded.cap_granted(cap));
            prop_assert_eq!(decoded.granted_params(cap), Some(params));
        }
        for (id, opt) in &event.optional {
            prop_assert_eq!(decoded.optional_granted(id), opt.granted);
            prop_assert_eq!(decoded.optional_reason(id), opt.reason);
            prop_assert_eq!(decoded.optional_degrade_note(id), opt.degrade_note.as_deref());
        }
    }

    #[test]
    fn cap_state_from_json_refusal_invariants(
        bad_kind in "[a-z_]{1,12}".prop_filter("not cap_state", |k| k != CAP_STATE_KIND),
        bad_version in any::<u32>().prop_filter("not v1", |v| *v != CAP_STATE_VERSION),
        reason in arb_shortfall_reason(),
        refusal_case in 0u8..6u8,
    ) {
        let mut event = CapStateEvent {
            agreement_hash: "deadbeef".to_owned(),
            granted: BTreeMap::new(),
            kind: CAP_STATE_KIND.to_owned(),
            optional: BTreeMap::new(),
            version: CAP_STATE_VERSION,
        };

        match refusal_case {
            0 => {
                event.kind = bad_kind.clone();
                let json = event.to_json().map_err(|e| TestCaseError::fail(format!("{e}")))?;
                match CapStateEvent::from_json(&json) {
                    Err(CapStateError::WrongKind(found)) => prop_assert_eq!(found, bad_kind),
                    other => return Err(TestCaseError::fail(format!("expected WrongKind, got {other:?}"))),
                }
            }
            1 => {
                event.version = bad_version;
                let json = event.to_json().map_err(|e| TestCaseError::fail(format!("{e}")))?;
                match CapStateEvent::from_json(&json) {
                    Err(CapStateError::UnsupportedVersion(v)) => prop_assert_eq!(v, bad_version),
                    other => return Err(TestCaseError::fail(format!("expected UnsupportedVersion, got {other:?}"))),
                }
            }
            2 => {
                event.agreement_hash = "   ".to_owned();
                let json = event.to_json().map_err(|e| TestCaseError::fail(format!("{e}")))?;
                prop_assert!(matches!(CapStateEvent::from_json(&json), Err(CapStateError::Json(_))), "expected Err(CapStateError::Json)");
            }
            3 => {
                event.granted.insert("  ".to_owned(), BTreeMap::new());
                let json = event.to_json().map_err(|e| TestCaseError::fail(format!("{e}")))?;
                prop_assert!(matches!(CapStateEvent::from_json(&json), Err(CapStateError::Json(_))), "expected Err(CapStateError::Json)");
            }
            4 => {
                event.optional.insert(
                    " ".to_owned(),
                    CapStateOptional {
                        granted: false,
                        reason: Some(reason),
                        degrade_note: None,
                    },
                );
                let json = event.to_json().map_err(|e| TestCaseError::fail(format!("{e}")))?;
                prop_assert!(matches!(CapStateEvent::from_json(&json), Err(CapStateError::Json(_))), "expected Err(CapStateError::Json)");
            }
            _ => {
                event.optional.insert(
                    "cache".to_owned(),
                    CapStateOptional {
                        granted: true,
                        reason: Some(reason),
                        degrade_note: Some("note".to_owned()),
                    },
                );
                let json = event.to_json().map_err(|e| TestCaseError::fail(format!("{e}")))?;
                prop_assert!(matches!(CapStateEvent::from_json(&json), Err(CapStateError::Json(_))), "expected Err(CapStateError::Json)");
            }
        }
    }

    #[test]
    fn cap_state_first_reason_depth_first_ast_order(
        reasons in prop::collection::vec(arb_shortfall_reason(), 0..=4),
        wrapper in 0u8..3u8,
        leading_empty in any::<bool>(),
    ) {
        let mut nodes: Vec<ShortfallNode> = Vec::new();
        if leading_empty {
            nodes.push(ShortfallNode::AllOfFailed {
                children: Vec::new(),
            });
            nodes.push(ShortfallNode::AnyOfNoneMatched {
                attempted: Vec::new(),
            });
        }
        for (idx, reason) in reasons.iter().copied().enumerate() {
            nodes.push(ShortfallNode::Atom {
                cap: format!("cap.{idx}"),
                param: None,
                reason,
                detail: "shortfall".to_owned(),
            });
        }

        let tree = match wrapper {
            0 => ShortfallNode::AllOfFailed { children: nodes },
            1 => ShortfallNode::AnyOfNoneMatched { attempted: nodes },
            _ => ShortfallNode::PreferNoneMatched { attempted: nodes },
        };

        prop_assert_eq!(first_reason(&tree), expected_first_reason(&tree));
        prop_assert_eq!(first_reason(&tree), reasons.first().copied());
    }

    #[test]
    fn mcp_attach_removability_policy_default_and_with_independence(
        c in any::<bool>(),
        f in any::<bool>(),
        a in any::<bool>(),
        b in any::<bool>(),
    ) {
        let def = RemovabilityPolicy::default();
        prop_assert!(!def.removable(AttachOrigin::Config));
        prop_assert!(def.removable(AttachOrigin::Flag));
        prop_assert!(def.removable(AttachOrigin::AdminRuntime));
        prop_assert!(def.removable(AttachOrigin::FleetBoot));

        let custom = RemovabilityPolicy::default()
            .with(AttachOrigin::Config, c)
            .with(AttachOrigin::Flag, f)
            .with(AttachOrigin::AdminRuntime, a)
            .with(AttachOrigin::FleetBoot, b);
        let reg = McpAttachRegistry::new(custom);
        prop_assert_eq!(reg.removable(AttachOrigin::Config), c);
        prop_assert_eq!(reg.removable(AttachOrigin::Flag), f);
        prop_assert_eq!(reg.removable(AttachOrigin::AdminRuntime), a);
        prop_assert_eq!(reg.removable(AttachOrigin::FleetBoot), b);
    }

    #[test]
    fn mcp_attach_batch_partition_and_tick_snapshot_invariants(
        origin in arb_origin(),
        raw_targets in prop::collection::vec(
            prop_oneof![
                "[a-z]{1,4}".prop_map(|s| format!(" mcp:{s} ")),
                "[a-z]{1,4}".prop_map(|s| format!("empty-ep:{s}")),
                "[a-z]{1,4}".prop_map(|s| format!("plain:{s}")),
                "[a-z]{1,4}".prop_map(|s| format!("unknown:{s}")),
                Just("   ".to_owned()),
            ],
            0..=12,
        ),
    ) {
        let mut reg = McpAttachRegistry::new(RemovabilityPolicy::default());
        let report = reg.attach(&raw_targets, origin, &PrefixResolver);

        let classified_count = report.staged.len()
            + report.already_attached.len()
            + report.not_mcp.len()
            + report.unresolved.len()
            + report.invalid.len();
        prop_assert_eq!(classified_count, raw_targets.len());
        prop_assert_eq!(reg.has_staged(), !report.staged.is_empty());

        let snap1 = reg.begin_tick();
        prop_assert_eq!(snap1.tick, 1);
        prop_assert!(!reg.has_staged());
        prop_assert_eq!(snap1.list_changed, !report.staged.is_empty());
        prop_assert_eq!(snap1.entries.len(), report.staged.len());
        for target in &report.staged {
            let entry = snap1
                .get(target)
                .ok_or_else(|| TestCaseError::fail("staged target missing from tick snapshot"))?;
            prop_assert_eq!(entry.target.as_str(), target.as_str());
            prop_assert_eq!(entry.origin, origin);
            prop_assert_eq!(entry.endpoint.trim(), entry.endpoint.as_str());
            prop_assert!(!entry.endpoint.is_empty());
        }

        let snap2 = reg.begin_tick();
        prop_assert_eq!(snap2.tick, 2);
        prop_assert!(!snap2.list_changed);
        prop_assert_eq!(snap2.entries, snap1.entries);
    }

    #[test]
    fn mcp_attach_detach_policy_and_staged_withdrawal(
        origin in arb_origin(),
        allow_remove in any::<bool>(),
        apply_before_detach in any::<bool>(),
        suffix in "[a-z0-9]{1,8}",
    ) {
        let target = format!("mcp:{suffix}");
        let policy = RemovabilityPolicy::default().with(origin, allow_remove);
        let mut reg = McpAttachRegistry::new(policy);

        let report = reg.attach([&target], origin, &PrefixResolver);
        prop_assert_eq!(report.staged, vec![target.clone()]);

        if apply_before_detach {
            let snap = reg.begin_tick();
            prop_assert!(snap.list_changed);
            prop_assert!(snap.get(&target).is_some());
        }

        let res = reg.detach(&format!("  {target}  "));
        if !allow_remove {
            prop_assert_eq!(res, Err(McpDetachRefusal::NotRemovable { origin }));
            let snap = reg.begin_tick();
            prop_assert!(snap.get(&target).is_some());
        } else {
            prop_assert_eq!(res, Ok(()));
            if !apply_before_detach {
                // Withdrawing a staged-only attach leaves nothing staged and no change at tick.
                prop_assert!(!reg.has_staged());
                let snap = reg.begin_tick();
                prop_assert!(!snap.list_changed);
                prop_assert!(snap.entries.is_empty());
            } else {
                prop_assert!(reg.has_staged());
                let snap = reg.begin_tick();
                prop_assert!(snap.list_changed);
                prop_assert!(snap.get(&target).is_none());
            }
            prop_assert_eq!(reg.detach(&target), Err(McpDetachRefusal::NotAttached));
        }
    }

    #[test]
    fn platform_context_check_library_exact_violations(
        known_caps in prop::collection::btree_set(arb_cap_name(), 0..=5),
        requires in prop::collection::btree_set(arb_cap_name(), 0..=5),
        known_major in 0u32..4u32,
        known_minor in 0u32..4u32,
        include_unknown_target in any::<bool>(),
    ) {
        let known_target = PlatformTarget::new(
            "gemini",
            ContractVersion {
                major: known_major,
                minor: known_minor,
            },
        );
        let unknown_target = PlatformTarget::new(
            "gemini",
            ContractVersion {
                major: known_major + 10,
                minor: known_minor,
            },
        );

        let mut table = CeilingTable::new();
        table.set(known_target.clone(), known_caps.iter().cloned());

        let mut targets = vec![known_target.clone()];
        if include_unknown_target {
            targets.push(unknown_target.clone());
        }
        let manifest = LibraryManifest {
            name: "pure-lib".to_owned(),
            requires: requires.clone(),
            targets,
        };

        let violations = check_library(&manifest, &table);
        let mut expected: Vec<CeilingViolation> = requires
            .difference(&known_caps)
            .map(|cap| CeilingViolation::AboveCeiling {
                target: known_target.clone(),
                capability: cap.clone(),
            })
            .collect();
        if include_unknown_target {
            expected.push(CeilingViolation::UnknownTarget(unknown_target));
        }
        prop_assert_eq!(violations, expected);
    }

    #[test]
    fn platform_context_grant_and_require_soundness(
        ceiling in prop::collection::btree_set(arb_cap_name(), 0..=5),
        requested in prop::collection::btree_set(arb_cap_name(), 0..=5),
        probe in arb_cap_name(),
        register_target in any::<bool>(),
    ) {
        let target = PlatformTarget::new("gemini", ContractVersion { major: 1, minor: 0 });
        let mut table = CeilingTable::new();
        if register_target {
            table.set(target.clone(), ceiling.iter().cloned());
        }

        let res = PlatformContext::grant(&table, target.clone(), requested.iter().cloned());
        if register_target && requested.is_subset(&ceiling) {
            let ctx = res.map_err(|e| TestCaseError::fail(format!("{e}")))?;
            prop_assert_eq!(ctx.target(), &target);
            prop_assert_eq!(ctx.granted(), &requested);
            if requested.contains(&probe) {
                prop_assert_eq!(ctx.require(&probe), Ok(()));
            } else {
                prop_assert_eq!(ctx.require(&probe), Err(ContextError::NotGranted(probe)));
            }
        } else {
            match res {
                Err(ContextError::Ceiling(violations)) => prop_assert!(!violations.is_empty()),
                other => return Err(TestCaseError::fail(format!("expected Ceiling error, got {other:?}"))),
            }
        }
    }

    #[test]
    fn platform_context_narrow_monotonicity_and_widening_refusal(
        parent_caps in prop::collection::btree_set(arb_cap_name(), 0..=5),
        child_req in prop::collection::vec(arb_cap_name(), 0..=5),
        probe in arb_cap_name(),
    ) {
        let target = PlatformTarget::new("gemini", ContractVersion { major: 2, minor: 1 });
        let mut table = CeilingTable::new();
        table.set(target.clone(), parent_caps.iter().cloned());
        let parent = PlatformContext::grant(&table, target, parent_caps.iter().cloned())
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;

        let first_missing = child_req.iter().find(|c| !parent_caps.contains(*c)).cloned();
        let res = parent.narrow(child_req.iter().cloned());

        if let Some(missing) = first_missing {
            prop_assert_eq!(res, Err(ContextError::Widening(missing)));
        } else {
            let child = res.map_err(|e| TestCaseError::fail(format!("{e}")))?;
            prop_assert_eq!(child.target(), parent.target());
            prop_assert!(child.granted().is_subset(parent.granted()));
            if child.require(&probe).is_ok() {
                prop_assert_eq!(parent.require(&probe), Ok(()));
            }
        }
    }
}
