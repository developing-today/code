//! Cross-module property-based tests for `lease_policy` and `world_caps::purity`
//! (`id-caps`, Run 161 / `021035z`).
//!
//! Covers local-first non-expiring ownership fail-closed invariants,
//! `OwnershipScope <-> LeaseDomain` bijection, `DomainLeasePolicy` validation
//! boundaries and atomic updates, single-round TTL negotiation and batch-size
//! enforcement, serde round-trip with `deny_unknown_fields`, `PurityLevel`
//! lattice laws and wire-name round-trips, `PROVIDER_REGISTRY` fail-closed
//! purity classification, `AppLevel -> PurityLevel` projection monotonicity,
//! and cross-module purity-gated lease policy negotiation.

use std::collections::BTreeSet;

use id_caps::app_level::{AppLevel, InputClass};
use id_caps::lease_policy::{
    DomainLeasePolicy, LeasePolicyError, LeasePolicyTable, MAX_POLICY_BATCH_SIZE,
    MAX_POLICY_RENEWAL_DELEGATION_DEPTH, MAX_POLICY_TTL_MS, OwnershipScope, PolicyViolation,
};
use id_caps::world_caps::{
    ImpurityKind, PROVIDER_REGISTRY, PurityClass, PurityLevel, min_purity_level_for_known_provider,
};
use id_core::jini_lease::LeaseDomain;
use proptest::prelude::*;

const ALL_PURITY_LEVELS: [PurityLevel; 7] = [
    PurityLevel::L1Pure,
    PurityLevel::L2ReproducibleWithDeps,
    PurityLevel::L3JournalPure,
    PurityLevel::L4GraphContained,
    PurityLevel::L5FetchImpure,
    PurityLevel::L6GathererPipeline,
    PurityLevel::UnscopedImpure,
];

const ALL_IMPURITY_KINDS: [ImpurityKind; 6] = [
    ImpurityKind::Nondeterministic,
    ImpurityKind::AmbientRead,
    ImpurityKind::StateWrite,
    ImpurityKind::ExternalIo,
    ImpurityKind::CrossAppBridge,
    ImpurityKind::Unknown,
];

const ALL_INPUT_CLASSES: [InputClass; 5] = [
    InputClass::Declared,
    InputClass::Journal,
    InputClass::GraphSnapshot,
    InputClass::ExternalCaptures,
    InputClass::PhaseRecords,
];

const LEASE_ELIGIBLE_SCOPES: [OwnershipScope; 5] = [
    OwnershipScope::DelegatedCapability,
    OwnershipScope::GrantHold,
    OwnershipScope::WorldSession,
    OwnershipScope::WriteEpoch,
    OwnershipScope::NamespaceRegistration,
];

const LEASE_DOMAINS: [LeaseDomain; 5] = [
    LeaseDomain::Capability,
    LeaseDomain::GrantHold,
    LeaseDomain::WorldSession,
    LeaseDomain::WriteEpoch,
    LeaseDomain::NamespaceReg,
];

const KNOWN_PROVIDERS: [(&str, PurityLevel, bool); 8] = [
    ("RocCap", PurityLevel::L1Pure, true),
    ("layout.self", PurityLevel::L1Pure, true),
    ("time.now", PurityLevel::L3JournalPure, false),
    ("world.info", PurityLevel::L3JournalPure, false),
    ("records.read", PurityLevel::L4GraphContained, false),
    ("kv.set", PurityLevel::L4GraphContained, false),
    ("http.fetch", PurityLevel::L5FetchImpure, false),
    ("loc.position", PurityLevel::UnscopedImpure, false),
];

fn arb_purity_level() -> impl Strategy<Value = PurityLevel> {
    (0usize..ALL_PURITY_LEVELS.len()).prop_map(|idx| ALL_PURITY_LEVELS[idx])
}

fn arb_ownership_scope() -> impl Strategy<Value = OwnershipScope> {
    (0usize..OwnershipScope::ALL.len()).prop_map(|idx| OwnershipScope::ALL[idx])
}

fn arb_eligible_scope() -> impl Strategy<Value = OwnershipScope> {
    (0usize..LEASE_ELIGIBLE_SCOPES.len()).prop_map(|idx| LEASE_ELIGIBLE_SCOPES[idx])
}

fn arb_lease_domain() -> impl Strategy<Value = LeaseDomain> {
    (0usize..LEASE_DOMAINS.len()).prop_map(|idx| LEASE_DOMAINS[idx])
}

proptest! {
    #[test]
    fn ownership_scope_bijection_and_local_non_expiring_fail_closed(
        scope in arb_ownership_scope(),
        requested_ttl_ms in prop::option::of(any::<u64>()),
        renewable in any::<bool>(),
        batch_len in any::<usize>(),
    ) {
        prop_assert_eq!(scope.is_local_non_expiring(), !scope.is_lease_eligible());
        prop_assert_eq!(scope.is_local_non_expiring(), scope.lease_domain().is_none());
        prop_assert_eq!(scope.to_string(), scope.as_str());

        if let Some(domain) = scope.lease_domain() {
            prop_assert_eq!(OwnershipScope::from_lease_domain(domain), scope);
            prop_assert_eq!(scope.require_lease_domain(), Ok(domain));
        } else {
            prop_assert_eq!(
                scope.require_lease_domain(),
                Err(LeasePolicyError::LocalOwnershipCannotExpire { scope })
            );

            // Even on a corrupted table (min_ttl_ms = 0), local ownership MUST fail closed FIRST.
            let mut broken = LeasePolicyTable::default_policy();
            broken.capability.min_ttl_ms = 0;
            prop_assert_eq!(
                broken.policy_for_scope(scope),
                Err(LeasePolicyError::LocalOwnershipCannotExpire { scope })
            );
            prop_assert_eq!(
                broken.negotiate_for_scope(scope, requested_ttl_ms, renewable),
                Err(LeasePolicyError::LocalOwnershipCannotExpire { scope })
            );
            prop_assert_eq!(
                broken.validate_batch_size(scope, batch_len),
                Err(LeasePolicyError::LocalOwnershipCannotExpire { scope })
            );
        }
    }

    #[test]
    fn domain_lease_policy_validation_boundaries_and_atomic_set(
        domain in arb_lease_domain(),
        min_ttl_ms in prop_oneof![Just(0u64), 1u64..10_000, Just(MAX_POLICY_TTL_MS)],
        default_ttl_ms in prop_oneof![Just(0u64), 1u64..20_000, Just(MAX_POLICY_TTL_MS)],
        max_ttl_ms in prop_oneof![
            Just(0u64),
            1u64..20_000,
            Just(MAX_POLICY_TTL_MS),
            Just(MAX_POLICY_TTL_MS.saturating_add(1)),
        ],
        min_renewal_margin_ms in prop_oneof![Just(0u64), 1u64..15_000],
        max_renewal_delegation_depth in 0u8..=MAX_POLICY_RENEWAL_DELEGATION_DEPTH.saturating_add(2),
        max_batch_size in prop_oneof![
            Just(0usize),
            1usize..=MAX_POLICY_BATCH_SIZE,
            Just(MAX_POLICY_BATCH_SIZE + 1),
        ],
    ) {
        let candidate = DomainLeasePolicy {
            min_ttl_ms,
            default_ttl_ms,
            max_ttl_ms,
            min_renewal_margin_ms,
            max_renewal_delegation_depth,
            max_batch_size,
        };

        let expected_valid = min_ttl_ms > 0
            && max_ttl_ms <= MAX_POLICY_TTL_MS
            && min_ttl_ms <= default_ttl_ms
            && default_ttl_ms <= max_ttl_ms
            && min_renewal_margin_ms > 0
            && min_renewal_margin_ms < max_ttl_ms
            && min_renewal_margin_ms < min_ttl_ms
            && max_renewal_delegation_depth <= MAX_POLICY_RENEWAL_DELEGATION_DEPTH
            && max_batch_size > 0
            && max_batch_size <= MAX_POLICY_BATCH_SIZE;

        let validation = candidate.validate(domain);
        prop_assert_eq!(validation.is_ok(), expected_valid);

        let mut table = LeasePolicyTable::default_policy();
        let before = table.clone();
        let set_res = table.set_domain_policy(domain, candidate);
        prop_assert_eq!(set_res.is_ok(), expected_valid);

        if expected_valid {
            prop_assert_eq!(*table.policy_for_domain(domain), candidate);
            prop_assert!(table.validate().is_ok());
            prop_assert_eq!(
                candidate.allows_renewal_delegation(),
                max_renewal_delegation_depth > 0
            );
        } else {
            // Atomicity: failed set_domain_policy leaves the table untouched.
            prop_assert_eq!(table, before);
            if let Err(LeasePolicyError::InvalidPolicy {
                domain: err_domain,
                violation,
            }) = set_res
            {
                prop_assert_eq!(err_domain, domain);
                prop_assert!(!violation.to_string().is_empty());
            } else {
                return Err(TestCaseError::fail(format!(
                    "expected InvalidPolicy error, got {set_res:?}"
                )));
            }
        }
    }

    #[test]
    fn negotiate_for_scope_ttl_clamping_and_batch_size_bounds(
        scope in arb_eligible_scope(),
        requested_ttl_ms in prop_oneof![
            Just(None),
            Just(Some(0u64)),
            (1u64..100_000).prop_map(Some),
            Just(Some(u64::MAX)),
        ],
        renewable in any::<bool>(),
        batch_len in prop_oneof![Just(0usize), 1usize..512, Just(MAX_POLICY_BATCH_SIZE + 5)],
        remaining_ms in 0u64..100_000,
    ) {
        let table = LeasePolicyTable::default_policy();
        prop_assert!(table.validate().is_ok());

        let domain = scope.require_lease_domain().map_err(|err| {
            TestCaseError::fail(format!("eligible scope rejected: {err}"))
        })?;
        let policy = *table.policy_for_domain(domain);

        let res = table.negotiate_for_scope(scope, requested_ttl_ms, renewable);
        match requested_ttl_ms {
            None => {
                let terms = res.map_err(|err| {
                    TestCaseError::fail(format!("default negotiation failed: {err}"))
                })?;
                prop_assert_eq!(terms.scope, scope);
                prop_assert_eq!(terms.domain, domain);
                prop_assert_eq!(terms.granted_ttl_ms, policy.default_ttl_ms);
                prop_assert_eq!(terms.renewable, renewable);
                prop_assert_eq!(
                    terms.max_renew_ttl_ms,
                    if renewable { policy.max_ttl_ms } else { 0 }
                );
                prop_assert_eq!(
                    terms.recommended_renew_after_ms,
                    policy.recommended_renew_after_ms(terms.granted_ttl_ms)
                );
            }
            Some(0) => {
                prop_assert_eq!(res, Err(LeasePolicyError::ZeroRequestedTtl));
            }
            Some(req) if req < policy.min_ttl_ms => {
                prop_assert_eq!(
                    res,
                    Err(LeasePolicyError::RequestedTtlBelowMin {
                        domain,
                        requested_ttl_ms: req,
                        min_ttl_ms: policy.min_ttl_ms,
                    })
                );
            }
            Some(req) => {
                let terms = res.map_err(|err| {
                    TestCaseError::fail(format!("valid negotiation failed: {err}"))
                })?;
                prop_assert_eq!(terms.granted_ttl_ms, req.min(policy.max_ttl_ms));
                prop_assert!(terms.granted_ttl_ms >= policy.min_ttl_ms);
                prop_assert!(terms.granted_ttl_ms <= policy.max_ttl_ms);
                prop_assert_eq!(
                    terms.recommended_renew_after_ms,
                    terms.granted_ttl_ms.saturating_sub(policy.min_renewal_margin_ms)
                );
            }
        }

        prop_assert_eq!(
            policy.is_within_renewal_window(remaining_ms),
            remaining_ms <= policy.min_renewal_margin_ms
        );

        let batch_res = table.validate_batch_size(scope, batch_len);
        let batch_ok = batch_len > 0 && batch_len <= policy.max_batch_size;
        prop_assert_eq!(batch_res.is_ok(), batch_ok);
        if !batch_ok {
            prop_assert_eq!(
                batch_res,
                Err(LeasePolicyError::BatchSizeOutOfBounds {
                    domain,
                    batch_len,
                    max_batch_size: policy.max_batch_size,
                })
            );
        }
    }

    #[test]
    fn lease_policy_table_serde_roundtrip_and_deny_unknown_fields(
        min_ttl_ms in 100u64..1_000,
        extra_default in 0u64..5_000,
        extra_max in 0u64..10_000,
        margin_sub in 1u64..100,
        depth in 0u8..=MAX_POLICY_RENEWAL_DELEGATION_DEPTH,
        batch in 1usize..=MAX_POLICY_BATCH_SIZE,
    ) {
        let default_ttl_ms = min_ttl_ms.saturating_add(extra_default);
        let max_ttl_ms = default_ttl_ms.saturating_add(extra_max);
        let min_renewal_margin_ms = min_ttl_ms - margin_sub;

        let policy = DomainLeasePolicy {
            min_ttl_ms,
            default_ttl_ms,
            max_ttl_ms,
            min_renewal_margin_ms,
            max_renewal_delegation_depth: depth,
            max_batch_size: batch,
        };
        let mut table = LeasePolicyTable::default_policy();
        table
            .set_domain_policy(LeaseDomain::Capability, policy)
            .map_err(|err| TestCaseError::fail(format!("valid policy rejected: {err}")))?;

        let json = serde_json::to_string(&table)
            .map_err(|err| TestCaseError::fail(format!("serialize failed: {err}")))?;
        let decoded: LeasePolicyTable = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("deserialize failed: {err}")))?;
        prop_assert_eq!(decoded, table);

        // Injecting an unknown top-level field must fail due to deny_unknown_fields.
        let mut value: serde_json::Value = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("json value parse failed: {err}")))?;
        if let Some(obj) = value.as_object_mut() {
            obj.insert("unexpected_extra_field".to_owned(), serde_json::json!(true));
        }
        let with_extra = serde_json::to_string(&value)
            .map_err(|err| TestCaseError::fail(format!("json value serialize failed: {err}")))?;
        prop_assert!(serde_json::from_str::<LeasePolicyTable>(&with_extra).is_err());
    }

    #[test]
    fn purity_level_lattice_laws_and_wire_name_roundtrip(
        a in arb_purity_level(),
        b in arb_purity_level(),
        c in arb_purity_level(),
    ) {
        // Semilattice laws: associativity, commutativity, idempotence, identity, absorbing top.
        prop_assert_eq!(a.join(b).join(c), a.join(b.join(c)));
        prop_assert_eq!(a.join(b), b.join(a));
        prop_assert_eq!(a.join(a), a);
        prop_assert_eq!(PurityLevel::L1Pure.join(a), a);
        prop_assert_eq!(PurityLevel::UnscopedImpure.join(a), PurityLevel::UnscopedImpure);

        // Ordinal agrees with Ord.
        prop_assert_eq!(a <= b, a.ordinal() <= b.ordinal());
        prop_assert_eq!(a.join(b), std::cmp::max(a, b));

        // Wire name, Display, legacy alias, and serde round-trip.
        prop_assert_eq!(PurityLevel::from_wire_name(a.wire_name()), Some(a));
        prop_assert_eq!(a.to_string(), a.wire_name());
        prop_assert_eq!(PurityLevel::from_wire_name("impure"), Some(PurityLevel::UnscopedImpure));
        prop_assert_eq!(PurityLevel::from_wire_name("unknown_tier_xyz"), None);
        prop_assert_eq!(a.is_certified(), a != PurityLevel::UnscopedImpure);
        prop_assert_eq!(a.to_legacy_class().is_pure(), a == PurityLevel::L1Pure);

        let wire_json = serde_json::to_string(&a)
            .map_err(|err| TestCaseError::fail(format!("serialize PurityLevel failed: {err}")))?;
        prop_assert_eq!(wire_json.as_str(), format!("\"{}\"", a.wire_name()));
        let back: PurityLevel = serde_json::from_str(&wire_json)
            .map_err(|err| TestCaseError::fail(format!("deserialize PurityLevel failed: {err}")))?;
        prop_assert_eq!(back, a);
    }

    #[test]
    fn purity_provider_registry_fail_closed_and_consistency(
        known_idx in 0usize..KNOWN_PROVIDERS.len(),
        unknown_suffix in "[a-z0-9_]{1,12}",
    ) {
        let (name, expected_level, expected_pure) = KNOWN_PROVIDERS[known_idx];
        prop_assert_eq!(min_purity_level_for_known_provider(name), expected_level);
        prop_assert_eq!(PROVIDER_REGISTRY.min_purity_level_for_name(name), expected_level);
        prop_assert_eq!(PROVIDER_REGISTRY.purity_for_name(name).is_pure(), expected_pure);

        // Unregistered / wildcard / dynamic / probe names fail closed.
        let synthetic_unknown = format!("unregistered.cap.{unknown_suffix}");
        for bad in ["*", "<unknown>", "RegistryProbe", synthetic_unknown.as_str()] {
            prop_assert_eq!(
                min_purity_level_for_known_provider(bad),
                PurityLevel::UnscopedImpure
            );
            prop_assert_eq!(
                PROVIDER_REGISTRY.min_purity_level_for_name(bad),
                PurityLevel::UnscopedImpure
            );
            prop_assert_eq!(
                PROVIDER_REGISTRY.purity_for_name(bad),
                PurityClass::Impure(ImpurityKind::Unknown)
            );
        }
    }

    #[test]
    fn purity_level_from_app_level_monotonicity_and_uncertified_fail_closed(
        mask_a in 0u8..32,
        mask_b in 0u8..32,
        outward_a in any::<bool>(),
        outward_b in any::<bool>(),
        certified in any::<bool>(),
    ) {
        let build_classes = |mask: u8| -> BTreeSet<InputClass> {
            let mut set = BTreeSet::new();
            for (idx, class) in ALL_INPUT_CLASSES.iter().enumerate() {
                if (mask & (1u8 << idx)) != 0 {
                    set.insert(*class);
                }
            }
            set
        };

        let level_a = AppLevel {
            classes: build_classes(mask_a),
            outward: outward_a,
            certified,
        };
        let p_a = PurityLevel::from_app_level(&level_a);

        if !certified {
            prop_assert_eq!(p_a, PurityLevel::UnscopedImpure);
        } else {
            prop_assert!(p_a.is_certified());
            if outward_a {
                prop_assert!(p_a >= PurityLevel::L4GraphContained);
            }
            if mask_a == 0 && !outward_a {
                prop_assert_eq!(p_a, PurityLevel::L1Pure);
            }

            // Adding input classes or outward effects is monotone in PurityLevel.
            let superset = AppLevel {
                classes: build_classes(mask_a | mask_b),
                outward: outward_a || outward_b,
                certified: true,
            };
            let p_sup = PurityLevel::from_app_level(&superset);
            prop_assert!(p_sup >= p_a);
        }
    }

    #[test]
    fn purity_class_serde_and_accessor_invariants(
        is_pure in any::<bool>(),
        kind_idx in 0usize..ALL_IMPURITY_KINDS.len(),
    ) {
        let class = if is_pure {
            PurityClass::Pure
        } else {
            PurityClass::Impure(ALL_IMPURITY_KINDS[kind_idx])
        };

        prop_assert_eq!(class.is_pure(), is_pure);
        prop_assert_eq!(class.impurity_kind().is_none(), is_pure);
        if !is_pure {
            prop_assert_eq!(class.impurity_kind(), Some(ALL_IMPURITY_KINDS[kind_idx]));
        }

        let json = serde_json::to_string(&class)
            .map_err(|err| TestCaseError::fail(format!("serialize PurityClass failed: {err}")))?;
        let decoded: PurityClass = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("deserialize PurityClass failed: {err}")))?;
        prop_assert_eq!(decoded, class);
    }

    #[test]
    fn xmod_purity_level_gating_lease_policy_scope_negotiation(
        idx_a in 0usize..KNOWN_PROVIDERS.len(),
        idx_b in 0usize..KNOWN_PROVIDERS.len(),
        requested_ttl_ms in prop::option::of(60_000u64..100_000_000),
        renewable in any::<bool>(),
    ) {
        let level_a = PROVIDER_REGISTRY.min_purity_level_for_name(KNOWN_PROVIDERS[idx_a].0);
        let level_b = PROVIDER_REGISTRY.min_purity_level_for_name(KNOWN_PROVIDERS[idx_b].0);
        let combined = level_a.join(level_b);

        let table = LeasePolicyTable::default_policy();

        // Map combined purity tier to ownership scope:
        // - L1Pure stays local non-expiring (LocalOwner) -> never negotiates a lease.
        // - L3JournalPure / L4GraphContained negotiate under DelegatedCapability.
        // - L5FetchImpure / UnscopedImpure negotiate under WriteEpoch (strictest TTL & zero delegation).
        let scope = if combined == PurityLevel::L1Pure {
            OwnershipScope::LocalOwner
        } else if combined <= PurityLevel::L4GraphContained {
            OwnershipScope::DelegatedCapability
        } else {
            OwnershipScope::WriteEpoch
        };

        let negotiation = table.negotiate_for_scope(scope, requested_ttl_ms, renewable);
        if combined == PurityLevel::L1Pure {
            prop_assert_eq!(
                negotiation,
                Err(LeasePolicyError::LocalOwnershipCannotExpire {
                    scope: OwnershipScope::LocalOwner,
                })
            );
        } else {
            let terms = negotiation.map_err(|err| {
                TestCaseError::fail(format!("impure scope negotiation failed: {err}"))
            })?;
            let policy = table
                .policy_for_scope(scope)
                .map_err(|err| TestCaseError::fail(format!("policy lookup failed: {err}")))?;
            prop_assert!(terms.granted_ttl_ms <= policy.max_ttl_ms);
            prop_assert!(terms.granted_ttl_ms >= policy.min_ttl_ms);

            if combined >= PurityLevel::L5FetchImpure {
                // WriteEpoch forbids third-party renewal delegation and caps TTL tighter than Capability.
                prop_assert!(!policy.allows_renewal_delegation());
                prop_assert!(policy.max_ttl_ms <= table.capability.max_ttl_ms);
            }
        }
    }
}

#[test]
fn policy_violation_display_and_error_codes_non_empty() {
    let sample_violations = [
        PolicyViolation::ZeroMinTtl,
        PolicyViolation::MaxTtlExceedsCeiling {
            max_ttl_ms: MAX_POLICY_TTL_MS + 1,
            ceiling_ms: MAX_POLICY_TTL_MS,
        },
        PolicyViolation::ZeroRenewalMargin,
        PolicyViolation::ZeroBatchSize,
    ];
    for violation in sample_violations {
        let err = LeasePolicyError::InvalidPolicy {
            domain: LeaseDomain::Capability,
            violation,
        };
        assert!(!err.code().is_empty());
        assert!(!err.to_string().is_empty());
    }
}
