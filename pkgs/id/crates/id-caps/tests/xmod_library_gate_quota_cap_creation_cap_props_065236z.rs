//! Cross-module property-based tests for `library_gate`, `quota_cap`, and `creation_cap`
//! (`id-caps` Run 120, `065236z`, `Refs #20785`, `Refs #4403`).
//!
//! Covers:
//! - `library_gate::check_import` three-subset satisfiability, exhaustive sorted
//!   excess reporting, unknown/version-mismatch partitioning, uncertified used-set
//!   fail-closed refusal, and unverified provenance enforcement.
//! - `quota_cap::{ResourceVector, ExactShare}` overflow-checked arithmetic,
//!   dominance lattice, canonical GCD rational reduction, `u128` total order,
//!   `dominant_dimension` deterministic tie-breaking, and `max_tasks_fitting`.
//! - `creation_cap::{Namespace, ObjectKind, CreationRights, CreationCap, CreationLedger}`
//!   name/bit validation, issuance & monotonic attenuation, denial priority order,
//!   shared grant quota accounting across attenuated copies, first-exhaustion
//!   journaling, and `Provenance::digest` sensitivity.

use std::collections::BTreeSet;

use id_caps::account_quota::AccountQuotas;
use id_caps::creation_cap::{
    AttenuateError, Attenuation, CreationAct, CreationCap, CreationDenial, CreationGrant,
    CreationLedger, CreationRights, MAX_KIND_LEN, MAX_NAMESPACE_LEN, NameError, Namespace,
    ObjectKind, Provenance, SourceEvent,
};
use id_caps::library_gate::{
    GateFailure, GateInputs, GateOutcome, GateSubreason, IMPORT_REQUIREMENT_UNMET, check_import,
};
use id_caps::library_manifest::PlatformRequirement;
use id_caps::library_resolution::{CheckedSurface, ImportSource, ResolutionOutcome, ResolutionRecord};
use id_caps::quota_cap::{ExactShare, QuotaCapError, ResourceDimension, ResourceVector};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn arb_resource_vector() -> impl Strategy<Value = ResourceVector> {
    prop::array::uniform6(any::<u64>()).prop_map(ResourceVector::from_array)
}

fn arb_bounded_resource_vector(max_val: u64) -> impl Strategy<Value = ResourceVector> {
    prop::array::uniform6(0..=max_val).prop_map(ResourceVector::from_array)
}

fn arb_nonzero_pool(max_val: u64) -> impl Strategy<Value = ResourceVector> {
    prop::array::uniform6(1..=max_val).prop_map(ResourceVector::from_array)
}

fn arb_valid_namespace_str() -> impl Strategy<Value = String> {
    prop::collection::vec("[a-zA-Z0-9._:-]{1,10}", 1..=4).prop_map(|segs| segs.join("/"))
}

fn arb_valid_kind_str() -> impl Strategy<Value = String> {
    "[a-z0-9._-]{1,16}"
}

fn arb_source_event() -> impl Strategy<Value = SourceEvent> {
    prop_oneof![
        (
            "[a-z0-9:/._-]{1,24}",
            prop::array::uniform32(any::<u8>()),
        )
            .prop_map(|(url, capture)| SourceEvent::Fetch { url, capture }),
        ("[a-z0-9._-]{1,16}", "[a-z0-9._-]{1,16}").prop_map(|(network, message_id)| {
            SourceEvent::Bridge {
                network,
                message_id,
            }
        }),
    ]
}

fn arb_creation_act() -> impl Strategy<Value = CreationAct> {
    prop_oneof![Just(CreationAct::Object), Just(CreationAct::Link)]
}

fn make_record(
    reqs: Vec<PlatformRequirement>,
    declared_only: bool,
    platform: &str,
    catalog_version: &str,
) -> ResolutionRecord {
    ResolutionRecord {
        importing_world: String::from("audit-world"),
        library_name: String::from("audit-lib"),
        library_version: String::from("1.0.0"),
        manifest_hash: String::from("blake3:deadbeef"),
        source: ImportSource::Registry,
        declared_only,
        closure: Vec::new(),
        transitive_requirements: reqs,
        checked_surface: Some(CheckedSurface {
            platform: String::from(platform),
            catalog_version: String::from(catalog_version),
        }),
        outcome: ResolutionOutcome::Resolved,
    }
}

fn find_failure(failures: &[GateFailure], sub: GateSubreason) -> Option<&GateFailure> {
    failures.iter().find(|f| f.subreason == sub)
}

fn excess_names(failure: &GateFailure) -> Vec<String> {
    failure.excess.iter().map(|e| e.name.clone()).collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    // 1. library_gate: three-subset satisfiability & exhaustive sorted excess reporting
    #[test]
    fn prop_library_gate_subset_satisfiability_and_exhaustiveness(
        req_mask in 0u8..64u8,
        plat_mask in 0u8..64u8,
        world_mask in 0u8..64u8,
        used_mask in 0u8..64u8,
    ) {
        let entries = PROVIDER_REGISTRY.entries();
        let pool_len = entries.len().min(6);
        prop_assume!(pool_len >= 4);

        let mut reqs = Vec::new();
        let mut req_names = BTreeSet::new();
        let mut platform_surface = BTreeSet::new();
        let mut world_requested = BTreeSet::new();
        let mut discovered_used = BTreeSet::new();

        for (bit, entry) in entries.iter().take(pool_len).enumerate() {
            let flag = 1u8 << bit;
            if req_mask & flag != 0 {
                reqs.push(PlatformRequirement {
                    name: entry.name.to_owned(),
                    version_pin: Some(entry.version),
                });
                req_names.insert(entry.name.to_owned());
            }
            if plat_mask & flag != 0 {
                platform_surface.insert(entry.name.to_owned());
            }
            if world_mask & flag != 0 {
                world_requested.insert(entry.name.to_owned());
            }
            if used_mask & flag != 0 {
                discovered_used.insert(entry.name.to_owned());
            }
        }

        let rec = make_record(reqs, false, "roc-world/test-platform", "2026-12");
        let inputs = GateInputs {
            platform_surface: platform_surface.clone(),
            world_requested: world_requested.clone(),
            discovered_used: discovered_used.clone(),
            discovered_used_certified: true,
            require_checked: false,
        };

        let verdict = check_import(&rec, &PROVIDER_REGISTRY, &inputs);

        let expected_not_on_platform: Vec<String> = req_names
            .difference(&platform_surface)
            .cloned()
            .collect();
        let mut expected_not_requested_set = BTreeSet::new();
        for name in req_names.difference(&world_requested) {
            expected_not_requested_set.insert(name.clone());
        }
        for name in discovered_used.difference(&world_requested) {
            expected_not_requested_set.insert(name.clone());
        }
        let expected_not_requested: Vec<String> = expected_not_requested_set.into_iter().collect();
        let expected_undeclared: Vec<String> = discovered_used
            .difference(&req_names)
            .cloned()
            .collect();

        let should_accept = expected_not_on_platform.is_empty()
            && expected_not_requested.is_empty()
            && expected_undeclared.is_empty();

        if should_accept {
            prop_assert_eq!(verdict.outcome, GateOutcome::Accepted);
            prop_assert!(verdict.diagnostic.is_none());
        } else {
            let GateOutcome::Refused(ref failures) = verdict.outcome else {
                return Err(TestCaseError::fail("expected GateOutcome::Refused"));
            };
            let Some(ref diag) = verdict.diagnostic else {
                return Err(TestCaseError::fail("expected ImportDiagnostic on refusal"));
            };
            prop_assert_eq!(diag.code, IMPORT_REQUIREMENT_UNMET);
            prop_assert_eq!(&diag.failures, failures);

            if expected_not_on_platform.is_empty() {
                prop_assert!(find_failure(failures, GateSubreason::NotOnPlatform).is_none());
            } else {
                let Some(f) = find_failure(failures, GateSubreason::NotOnPlatform) else {
                    return Err(TestCaseError::fail("missing NotOnPlatform failure"));
                };
                prop_assert_eq!(excess_names(f), expected_not_on_platform);
            }

            if expected_not_requested.is_empty() {
                prop_assert!(find_failure(failures, GateSubreason::NotRequested).is_none());
            } else {
                let Some(f) = find_failure(failures, GateSubreason::NotRequested) else {
                    return Err(TestCaseError::fail("missing NotRequested failure"));
                };
                prop_assert_eq!(excess_names(f), expected_not_requested);
            }

            if expected_undeclared.is_empty() {
                prop_assert!(find_failure(failures, GateSubreason::DeclarationMismatch).is_none());
            } else {
                let Some(f) = find_failure(failures, GateSubreason::DeclarationMismatch) else {
                    return Err(TestCaseError::fail("missing DeclarationMismatch failure"));
                };
                prop_assert_eq!(excess_names(f), expected_undeclared);
            }
        }
    }

    // 2. library_gate: unknown names, version mismatch partitioning, uncertified used set, provenance
    #[test]
    fn prop_library_gate_version_pin_unknown_uncertified_and_provenance(
        unknown_suffix in "[a-z0-9]{1,8}",
        version_delta in 1u32..50u32,
        certified in any::<bool>(),
        declared_only in any::<bool>(),
        require_checked in any::<bool>(),
    ) {
        let entries = PROVIDER_REGISTRY.entries();
        prop_assume!(!entries.is_empty());
        let first = &entries[0];
        let unknown_name = format!("nonexistent.cap.{unknown_suffix}");
        let bad_version = first.version.wrapping_add(version_delta);
        prop_assume!(bad_version != first.version);

        let rec = make_record(
            vec![
                PlatformRequirement {
                    name: unknown_name.clone(),
                    version_pin: None,
                },
                PlatformRequirement {
                    name: first.name.to_owned(),
                    version_pin: Some(bad_version),
                },
            ],
            declared_only,
            "roc-world/min",
            "2026-12",
        );

        let inputs = GateInputs {
            platform_surface: BTreeSet::new(),
            world_requested: BTreeSet::new(),
            discovered_used: BTreeSet::new(),
            discovered_used_certified: certified,
            require_checked,
        };

        let verdict = check_import(&rec, &PROVIDER_REGISTRY, &inputs);
        let GateOutcome::Refused(ref failures) = verdict.outcome else {
            return Err(TestCaseError::fail("expected Refused for unknown+version mismatch"));
        };
        let Some(ref diag) = verdict.diagnostic else {
            return Err(TestCaseError::fail("expected ImportDiagnostic"));
        };

        // Unknown and version-mismatched names are partitioned out of NotOnPlatform / NotRequested
        let Some(unk_f) = find_failure(failures, GateSubreason::UnknownRequirement) else {
            return Err(TestCaseError::fail("missing UnknownRequirement"));
        };
        prop_assert_eq!(excess_names(unk_f), vec![unknown_name]);

        let Some(ver_f) = find_failure(failures, GateSubreason::VersionMismatch) else {
            return Err(TestCaseError::fail("missing VersionMismatch"));
        };
        prop_assert_eq!(excess_names(ver_f), vec![first.name.to_owned()]);

        prop_assert!(find_failure(failures, GateSubreason::NotOnPlatform).is_none());
        prop_assert!(find_failure(failures, GateSubreason::NotRequested).is_none());

        // Certification check
        prop_assert_eq!(
            find_failure(failures, GateSubreason::UncertifiedUsedSet).is_some(),
            !certified
        );

        // Provenance check
        prop_assert_eq!(
            find_failure(failures, GateSubreason::UnverifiedProvenance).is_some(),
            declared_only && require_checked
        );

        // Display contains key fields and canonical code
        let rendered = diag.to_string();
        prop_assert!(rendered.contains(IMPORT_REQUIREMENT_UNMET));
        prop_assert!(rendered.contains("audit-lib"));
        prop_assert!(rendered.contains("audit-world"));
        prop_assert!(rendered.contains("blake3:deadbeef"));

        // Even an empty-requirement pure library MUST refuse when discovered_used_certified == false
        let pure_rec = make_record(Vec::new(), false, "roc-world/min", "2026-12");
        let pure_inputs = GateInputs {
            platform_surface: BTreeSet::new(),
            world_requested: BTreeSet::new(),
            discovered_used: BTreeSet::new(),
            discovered_used_certified: false,
            require_checked: false,
        };
        let pure_verdict = check_import(&pure_rec, &PROVIDER_REGISTRY, &pure_inputs);
        let GateOutcome::Refused(ref pure_failures) = pure_verdict.outcome else {
            return Err(TestCaseError::fail("uncertified pure library must refuse"));
        };
        prop_assert!(find_failure(pure_failures, GateSubreason::UncertifiedUsedSet).is_some());
    }

    // 3. quota_cap::ResourceVector checked arithmetic, array bijection, and dominance lattice
    #[test]
    fn prop_resource_vector_checked_arithmetic_and_dominance_lattice(
        a in arb_resource_vector(),
        b in arb_resource_vector(),
        k in any::<u64>(),
    ) {
        // Array round-trip and dimension indexing
        let arr = a.as_array();
        prop_assert_eq!(ResourceVector::from_array(arr), a);
        for (idx, dim) in ResourceDimension::ALL.iter().enumerate() {
            prop_assert_eq!(a.get(*dim), arr[idx]);
        }

        // checked_add commutativity and exact inverse with checked_sub
        let sum_ab = a.checked_add(b);
        let sum_ba = b.checked_add(a);
        prop_assert_eq!(sum_ab, sum_ba);
        if let Some(c) = sum_ab {
            prop_assert_eq!(c.checked_sub(b), Some(a));
            prop_assert_eq!(c.checked_sub(a), Some(b));
            prop_assert!(a.is_dominated_by(&c));
            prop_assert!(b.is_dominated_by(&c));
        }

        // checked_sub agrees with is_dominated_by and saturating_sub
        let sub_ab = a.checked_sub(b);
        prop_assert_eq!(sub_ab.is_some(), b.is_dominated_by(&a));
        if let Some(diff) = sub_ab {
            prop_assert_eq!(diff, a.saturating_sub(b));
            prop_assert_eq!(diff.checked_add(b), Some(a));
        }

        // component_min is commutative and lower bound of both operands
        let m1 = a.component_min(b);
        let m2 = b.component_min(a);
        prop_assert_eq!(m1, m2);
        prop_assert!(m1.is_dominated_by(&a));
        prop_assert!(m1.is_dominated_by(&b));

        // checked_mul_scalar edge identities and per-dimension overflow match
        prop_assert_eq!(a.checked_mul_scalar(0), Some(ResourceVector::ZERO));
        prop_assert_eq!(a.checked_mul_scalar(1), Some(a));
        let expected_mul_ok = ResourceDimension::ALL
            .iter()
            .all(|d| a.get(*d).checked_mul(k).is_some());
        prop_assert_eq!(a.checked_mul_scalar(k).is_some(), expected_mul_ok);

        // first_exceeding_dimension agrees with is_dominated_by and reports earliest violation
        match a.first_exceeding_dimension(&b) {
            None => prop_assert!(a.is_dominated_by(&b)),
            Some((bad_dim, av, bv)) => {
                prop_assert!(!a.is_dominated_by(&b));
                prop_assert!(av > bv);
                prop_assert_eq!(a.get(bad_dim), av);
                prop_assert_eq!(b.get(bad_dim), bv);
                for dim in ResourceDimension::ALL {
                    if dim == bad_dim {
                        break;
                    }
                    prop_assert!(a.get(dim) <= b.get(dim));
                }
            }
        }
    }

    // 4. quota_cap::ExactShare canonical GCD reduction, scaling invariance, and u128 total order
    #[test]
    fn prop_exact_share_canonical_reduction_and_total_order(
        n1 in any::<u64>(),
        d1 in 1u64..=u64::MAX,
        n2 in any::<u64>(),
        d2 in 1u64..=u64::MAX,
        scale in 1u64..=1000u64,
    ) {
        // Zero denominator always fails closed
        prop_assert_eq!(ExactShare::new(n1, 0), None);
        prop_assert_eq!(
            ExactShare::try_new(n1, 0, ResourceDimension::ComputeFuel),
            Err(QuotaCapError::ZeroPoolDimension {
                dimension: ResourceDimension::ComputeFuel,
            })
        );

        // Zero numerator canonicalizes to 0/1
        let zero = ExactShare::new(0, d1);
        prop_assert_eq!(zero, Some(ExactShare::ZERO));

        let Some(s1) = ExactShare::new(n1, d1) else {
            return Err(TestCaseError::fail("nonzero denom must yield Some"));
        };
        let Some(s2) = ExactShare::new(n2, d2) else {
            return Err(TestCaseError::fail("nonzero denom must yield Some"));
        };

        // Scaling invariance when multiplication does not overflow
        if let (Some(sn), Some(sd)) = (n1.checked_mul(scale), d1.checked_mul(scale)) {
            prop_assert_eq!(ExactShare::new(sn, sd), Some(s1));
        }

        // Exact u128 cross-multiplication total order
        let lhs = u128::from(n1) * u128::from(d2);
        let rhs = u128::from(n2) * u128::from(d1);
        prop_assert_eq!(s1.cmp(&s2), lhs.cmp(&rhs));
        prop_assert_eq!(s1 == s2, lhs == rhs);
        prop_assert_eq!(s1.cmp(&s2), s2.cmp(&s1).reverse());
        prop_assert_eq!(s1.exceeds_one(), s1 > ExactShare::ONE);
        prop_assert_eq!(s1.is_zero(), n1 == 0);
    }

    // 5. quota_cap::ResourceVector dominant_dimension, zero-pool fail-closed, max_tasks_fitting
    #[test]
    fn prop_resource_vector_dominant_share_and_max_tasks_fitting(
        demand in arb_bounded_resource_vector(10_000),
        pool in arb_nonzero_pool(100_000),
        zero_idx in 0usize..6usize,
    ) {
        // Zero dimension in pool must fail closed with ZeroPoolDimension
        let mut bad_pool_arr = pool.as_array();
        bad_pool_arr[zero_idx] = 0;
        let bad_pool = ResourceVector::from_array(bad_pool_arr);
        let expected_zero_dim = ResourceDimension::ALL[zero_idx];
        prop_assert_eq!(bad_pool.first_zero_dimension(), Some(expected_zero_dim));
        prop_assert_eq!(
            demand.dominant_dimension(&bad_pool),
            Err(QuotaCapError::ZeroPoolDimension {
                dimension: expected_zero_dim,
            })
        );

        // Positive pool yields dominant dimension >= every dim, ties broken by earliest index
        let Ok((best_dim, best_share)) = demand.dominant_dimension(&pool) else {
            return Err(TestCaseError::fail("nonzero pool must yield Ok dominant_dimension"));
        };
        prop_assert_eq!(demand.dominant_share(&pool), Ok(best_share));
        let mut seen_best = false;
        for dim in ResourceDimension::ALL {
            let Ok(dim_share) = ExactShare::try_new(demand.get(dim), pool.get(dim), dim) else {
                return Err(TestCaseError::fail("nonzero pool dim must yield Ok share"));
            };
            prop_assert!(best_share >= dim_share);
            if dim == best_dim {
                prop_assert_eq!(dim_share, best_share);
                seen_best = true;
            } else if !seen_best {
                // Earlier dimensions must be strictly less than best_share
                prop_assert!(dim_share < best_share);
            }
        }

        // max_tasks_fitting
        prop_assert_eq!(pool.max_tasks_fitting(&ResourceVector::ZERO), None);
        if !demand.is_zero() {
            let Some(k) = pool.max_tasks_fitting(&demand) else {
                return Err(TestCaseError::fail("nonzero demand must yield Some(k)"));
            };
            let Some(total_k) = demand.checked_mul_scalar(k) else {
                return Err(TestCaseError::fail("demand * k must not overflow"));
            };
            prop_assert!(total_k.is_dominated_by(&pool));
            if let Some(k_plus_1) = k.checked_add(1) {
                if let Some(total_next) = demand.checked_mul_scalar(k_plus_1) {
                    prop_assert!(!total_next.is_dominated_by(&pool));
                }
            }
        }
    }

    // 6. creation_cap: Namespace, ObjectKind, and CreationRights validation & serde round-trips
    #[test]
    fn prop_creation_cap_name_and_rights_validation(
        ns_str in arb_valid_namespace_str(),
        kind_str in arb_valid_kind_str(),
        raw_bits in any::<u8>(),
        extra_len in 1usize..16usize,
    ) {
        // Valid Namespace round-trips through JSON and Display
        let Ok(ns) = Namespace::new(&ns_str) else {
            return Err(TestCaseError::fail("valid namespace must be accepted"));
        };
        prop_assert_eq!(ns.as_str(), ns_str.as_str());
        prop_assert_eq!(ns.to_string(), ns_str.clone());
        let Ok(ns_json) = serde_json::to_string(&ns) else {
            return Err(TestCaseError::fail("namespace serialize failed"));
        };
        let Ok(ns_back) = serde_json::from_str::<Namespace>(&ns_json) else {
            return Err(TestCaseError::fail("namespace deserialize failed"));
        };
        prop_assert_eq!(ns_back, ns);

        // Invalid Namespace rejections
        prop_assert_eq!(Namespace::new(""), Err(NameError::Empty));
        let too_long_ns = "a".repeat(MAX_NAMESPACE_LEN + extra_len);
        prop_assert_eq!(
            Namespace::new(&too_long_ns),
            Err(NameError::TooLong {
                len: MAX_NAMESPACE_LEN + extra_len,
                max: MAX_NAMESPACE_LEN,
            })
        );
        let leading_slash = format!("/{ns_str}");
        prop_assert_eq!(Namespace::new(&leading_slash), Err(NameError::EmptySegment));
        let double_slash = format!("{ns_str}//{ns_str}");
        prop_assert_eq!(Namespace::new(&double_slash), Err(NameError::EmptySegment));
        prop_assert_eq!(Namespace::new("bad space"), Err(NameError::BadChar(' ')));

        // Valid ObjectKind round-trips through JSON
        let Ok(kind) = ObjectKind::new(&kind_str) else {
            return Err(TestCaseError::fail("valid object kind must be accepted"));
        };
        prop_assert_eq!(kind.as_str(), kind_str.as_str());
        let Ok(kind_json) = serde_json::to_string(&kind) else {
            return Err(TestCaseError::fail("kind serialize failed"));
        };
        let Ok(kind_back) = serde_json::from_str::<ObjectKind>(&kind_json) else {
            return Err(TestCaseError::fail("kind deserialize failed"));
        };
        prop_assert_eq!(kind_back, kind);

        // Invalid ObjectKind rejections
        prop_assert_eq!(ObjectKind::new(""), Err(NameError::Empty));
        prop_assert_eq!(ObjectKind::new("Upper"), Err(NameError::BadChar('U')));
        prop_assert_eq!(ObjectKind::new("a/b"), Err(NameError::BadChar('/')));
        let too_long_kind = "k".repeat(MAX_KIND_LEN + extra_len);
        prop_assert_eq!(
            ObjectKind::new(&too_long_kind),
            Err(NameError::TooLong {
                len: MAX_KIND_LEN + extra_len,
                max: MAX_KIND_LEN,
            })
        );

        // CreationRights bitmask validation
        let parsed = CreationRights::from_bits(raw_bits);
        prop_assert_eq!(parsed.is_some(), raw_bits <= CreationRights::ALL.bits());
        if let Some(r) = parsed {
            prop_assert_eq!(r.bits(), raw_bits);
            prop_assert!(r.contains(r));
            prop_assert!(r.contains(CreationRights::NONE));
            prop_assert!(CreationRights::ALL.contains(r));
            prop_assert_eq!(r.union(r), r);
            prop_assert_eq!(r.union(CreationRights::OBJECTS), CreationRights::OBJECTS.union(r));
        }
    }

    // 7. creation_cap: issuance validation, nonce distinctness, and monotonic attenuation
    #[test]
    fn prop_creation_cap_issuance_and_monotonic_attenuation(
        ns_str in arb_valid_namespace_str(),
        k1_str in arb_valid_kind_str(),
        k2_str in arb_valid_kind_str(),
        quota in 1u64..1000u64,
        narrow_quota_delta in 0u64..500u64,
        expires_at in 100u64..10_000u64,
        narrow_expiry_delta in 0u64..99u64,
        nonce1 in any::<u64>(),
        nonce2 in any::<u64>(),
    ) {
        prop_assume!(k1_str != k2_str);
        prop_assume!(nonce1 != nonce2);

        let Ok(ns) = Namespace::new(&ns_str) else {
            return Err(TestCaseError::fail("valid ns"));
        };
        let Ok(k1) = ObjectKind::new(&k1_str) else {
            return Err(TestCaseError::fail("valid k1"));
        };
        let Ok(k2) = ObjectKind::new(&k2_str) else {
            return Err(TestCaseError::fail("valid k2"));
        };

        let mut both_kinds = BTreeSet::new();
        both_kinds.insert(k1.clone());
        both_kinds.insert(k2.clone());

        let Ok(cap1) = CreationCap::issue(CreationGrant {
            holder: String::from("curator-app"),
            namespace: ns.clone(),
            kinds: both_kinds.clone(),
            rights: CreationRights::ALL,
            quota,
            expires_at,
            nonce: nonce1,
        }) else {
            return Err(TestCaseError::fail("valid grant 1 must issue"));
        };

        let Ok(cap2) = CreationCap::issue(CreationGrant {
            holder: String::from("curator-app"),
            namespace: ns,
            kinds: both_kinds,
            rights: CreationRights::ALL,
            quota,
            expires_at,
            nonce: nonce2,
        }) else {
            return Err(TestCaseError::fail("valid grant 2 must issue"));
        };

        // Distinct nonces produce distinct GrantIds
        prop_assert_ne!(cap1.grant, cap2.grant);

        // Empty attenuation is identity
        prop_assert_eq!(cap1.attenuate(&Attenuation::default()), Ok(cap1.clone()));

        // Valid narrowing preserves grant, holder, namespace
        let target_quota = quota.saturating_sub(narrow_quota_delta);
        let target_expiry = expires_at.saturating_sub(narrow_expiry_delta);
        let mut sub_kinds = BTreeSet::new();
        sub_kinds.insert(k1.clone());

        let Ok(narrowed) = cap1.attenuate(&Attenuation {
            kinds: Some(sub_kinds.clone()),
            rights: Some(CreationRights::OBJECTS),
            quota: Some(target_quota),
            expires_at: Some(target_expiry),
        }) else {
            return Err(TestCaseError::fail("valid narrowing must succeed"));
        };
        prop_assert_eq!(narrowed.grant, cap1.grant);
        prop_assert_eq!(&narrowed.holder, &cap1.holder);
        prop_assert_eq!(&narrowed.namespace, &cap1.namespace);
        prop_assert_eq!(&narrowed.kinds, &sub_kinds);
        prop_assert_eq!(narrowed.rights, CreationRights::OBJECTS);
        prop_assert_eq!(narrowed.quota, target_quota);
        prop_assert_eq!(narrowed.expires_at, target_expiry);

        // Widening attempts from `narrowed` MUST fail closed
        prop_assert_eq!(
            narrowed.attenuate(&Attenuation {
                kinds: Some(BTreeSet::new()),
                ..Attenuation::default()
            }),
            Err(AttenuateError::NoKinds)
        );
        let mut extra_kinds = BTreeSet::new();
        extra_kinds.insert(k2.clone());
        prop_assert_eq!(
            narrowed.attenuate(&Attenuation {
                kinds: Some(extra_kinds),
                ..Attenuation::default()
            }),
            Err(AttenuateError::KindNotHeld(k2))
        );
        prop_assert_eq!(
            narrowed.attenuate(&Attenuation {
                rights: Some(CreationRights::NONE),
                ..Attenuation::default()
            }),
            Err(AttenuateError::NoRights)
        );
        prop_assert_eq!(
            narrowed.attenuate(&Attenuation {
                rights: Some(CreationRights::LINKS),
                ..Attenuation::default()
            }),
            Err(AttenuateError::RightsNotHeld {
                held: CreationRights::OBJECTS,
                requested: CreationRights::LINKS,
            })
        );
        prop_assert_eq!(
            narrowed.attenuate(&Attenuation {
                quota: Some(target_quota + 1),
                ..Attenuation::default()
            }),
            Err(AttenuateError::LargerQuota {
                held: target_quota,
                requested: target_quota + 1,
            })
        );
        prop_assert_eq!(
            narrowed.attenuate(&Attenuation {
                expires_at: Some(target_expiry + 1),
                ..Attenuation::default()
            }),
            Err(AttenuateError::LaterExpiry {
                held: target_expiry,
                requested: target_expiry + 1,
            })
        );
    }

    // 8. creation_cap::CreationLedger denial order, shared grant quota, first exhaustion, provenance digest
    #[test]
    fn prop_creation_ledger_denial_order_shared_grant_quota_and_provenance(
        ns1_str in arb_valid_namespace_str(),
        ns2_str in arb_valid_namespace_str(),
        k1_str in arb_valid_kind_str(),
        k2_str in arb_valid_kind_str(),
        quota in 1u64..=6u64,
        expires_at in 50u64..1000u64,
        source in arb_source_event(),
        act in arb_creation_act(),
        nonce in any::<u64>(),
    ) {
        prop_assume!(ns1_str != ns2_str);
        prop_assume!(k1_str != k2_str);

        let Ok(ns1) = Namespace::new(&ns1_str) else {
            return Err(TestCaseError::fail("valid ns1"));
        };
        let Ok(ns2) = Namespace::new(&ns2_str) else {
            return Err(TestCaseError::fail("valid ns2"));
        };
        let Ok(k1) = ObjectKind::new(&k1_str) else {
            return Err(TestCaseError::fail("valid k1"));
        };
        let Ok(k2) = ObjectKind::new(&k2_str) else {
            return Err(TestCaseError::fail("valid k2"));
        };

        let mut kinds = BTreeSet::new();
        kinds.insert(k1.clone());

        let Ok(root_cap) = CreationCap::issue(CreationGrant {
            holder: String::from("bridge-curator"),
            namespace: ns1.clone(),
            kinds,
            rights: act.right(),
            quota,
            expires_at,
            nonce,
        }) else {
            return Err(TestCaseError::fail("valid root cap"));
        };

        let sub_quota = (quota / 2).max(1);
        let Ok(sub_cap) = root_cap.attenuate(&Attenuation {
            quota: Some(sub_quota),
            ..Attenuation::default()
        }) else {
            return Err(TestCaseError::fail("valid sub cap"));
        };

        let mut ledger = CreationLedger::new();
        let valid_now = expires_at - 1;

        // Denial priority: Expired beats WrongNamespace/KindNotGranted/ActNotGranted
        let bad_all_req = id_caps::creation_cap::CreationRequest {
            namespace: ns2.clone(),
            kind: k2.clone(),
            act: if act == CreationAct::Object {
                CreationAct::Link
            } else {
                CreationAct::Object
            },
            source: source.clone(),
        };
        prop_assert_eq!(
            ledger.authorize(&root_cap, &bad_all_req, expires_at),
            Err(CreationDenial::Expired {
                expires_at,
                now: expires_at,
            })
        );
        prop_assert_eq!(
            ledger.authorize(&root_cap, &bad_all_req, valid_now),
            Err(CreationDenial::WrongNamespace {
                held: ns1.clone(),
                requested: ns2,
            })
        );
        let bad_kind_req = id_caps::creation_cap::CreationRequest {
            namespace: ns1.clone(),
            kind: k2.clone(),
            act: bad_all_req.act,
            source: source.clone(),
        };
        prop_assert_eq!(
            ledger.authorize(&root_cap, &bad_kind_req, valid_now),
            Err(CreationDenial::KindNotGranted(k2))
        );
        let bad_act_req = id_caps::creation_cap::CreationRequest {
            namespace: ns1.clone(),
            kind: k1.clone(),
            act: bad_all_req.act,
            source: source.clone(),
        };
        prop_assert_eq!(
            ledger.authorize(&root_cap, &bad_act_req, valid_now),
            Err(CreationDenial::ActNotGranted(bad_all_req.act))
        );
        // None of the denied requests changed ledger count
        prop_assert_eq!(ledger.used(&root_cap.grant), 0);

        // Shared grant quota: spend `sub_quota` through `sub_cap`, then remaining through `root_cap`
        let ok_req = id_caps::creation_cap::CreationRequest {
            namespace: ns1,
            kind: k1,
            act,
            source,
        };
        let mut prev_digest: Option<[u8; 32]> = None;
        for seq in 1..=sub_quota {
            let Ok(prov) = ledger.authorize(&sub_cap, &ok_req, valid_now) else {
                return Err(TestCaseError::fail("expected sub_cap creation to succeed"));
            };
            prop_assert_eq!(prov.sequence, seq);
            prop_assert_eq!(prov.grant, root_cap.grant);
            let d = prov.digest();
            if let Some(pd) = prev_digest {
                prop_assert_ne!(d, pd);
            }
            prev_digest = Some(d);
            // Provenance JSON round-trip preserves digest
            let Ok(json) = serde_json::to_string(&prov) else {
                return Err(TestCaseError::fail("provenance serialize failed"));
            };
            let Ok(back) = serde_json::from_str::<Provenance>(&json) else {
                return Err(TestCaseError::fail("provenance deserialize failed"));
            };
            prop_assert_eq!(back.digest(), d);
        }

        // sub_cap is now exhausted
        let sub_exhausted = ledger.authorize(&sub_cap, &ok_req, valid_now);
        prop_assert!(matches!(sub_exhausted, Err(CreationDenial::QuotaExhausted(_))));
        prop_assert_eq!(ledger.exhaustion_events().len(), 1);

        // Remaining quota under root_cap still succeeds, sharing the exact same sequence counter
        for seq in (sub_quota + 1)..=quota {
            let Ok(prov) = ledger.authorize(&root_cap, &ok_req, valid_now) else {
                return Err(TestCaseError::fail("expected root_cap remaining quota to succeed"));
            };
            prop_assert_eq!(prov.sequence, seq);
        }
        prop_assert_eq!(ledger.used(&root_cap.grant), quota);

        // Further exhaustion on root_cap returns QuotaExhausted but does NOT duplicate exhaustion_events
        let root_exhausted = ledger.authorize(&root_cap, &ok_req, valid_now);
        prop_assert!(matches!(root_exhausted, Err(CreationDenial::QuotaExhausted(_))));
        prop_assert_eq!(ledger.exhaustion_events().len(), 1);
    }

    // 9. Cross-module bridge: certified gate + AccountQuotas -> ResourceVector + attenuated CreationCap
    #[test]
    fn prop_cross_module_gate_quota_and_creation_cap_invariants(
        max_fuel in 1u64..1_000_000u64,
        max_storage in 1u64..1_000_000u64,
        max_worlds in 1u32..64u32,
        mem_bytes in 1u64..1_000_000u64,
        ingress in 1u64..1_000_000u64,
        egress in 1u64..1_000_000u64,
        ns_str in arb_valid_namespace_str(),
        kind_str in arb_valid_kind_str(),
        nonce in any::<u64>(),
    ) {
        let entries = PROVIDER_REGISTRY.entries();
        prop_assume!(!entries.is_empty());
        let cap_entry = &entries[0];

        // 1. Library gate accepts when certified and all 3 subset invariants hold
        let rec = make_record(
            vec![PlatformRequirement {
                name: cap_entry.name.to_owned(),
                version_pin: Some(cap_entry.version),
            }],
            false,
            "roc-world/curator-platform",
            "2026-12",
        );
        let mut cap_set = BTreeSet::new();
        cap_set.insert(cap_entry.name.to_owned());
        let verdict = check_import(
            &rec,
            &PROVIDER_REGISTRY,
            &GateInputs {
                platform_surface: cap_set.clone(),
                world_requested: cap_set.clone(),
                discovered_used: cap_set,
                discovered_used_certified: true,
                require_checked: true,
            },
        );
        prop_assert_eq!(verdict.outcome, GateOutcome::Accepted);

        // 2. AccountQuotas lifts cleanly into an all-nonzero ResourceVector ceiling
        let mut acct = AccountQuotas::default();
        acct.max_fuel_per_second = max_fuel;
        acct.max_storage_bytes = max_storage;
        acct.max_worlds = max_worlds;
        let ceiling = ResourceVector::from_account_quotas(&acct, mem_bytes, ingress, egress);
        prop_assert!(ceiling.all_nonzero());
        let half = ResourceVector {
            compute_fuel: max_fuel / 2,
            memory_bytes: mem_bytes / 2,
            storage_bytes: max_storage / 2,
            ingress_bandwidth_bps: ingress / 2,
            egress_bandwidth_bps: egress / 2,
            concurrent_slots: u64::from(max_worlds) / 2,
        };
        prop_assert!(half.is_dominated_by(&ceiling));
        let Ok(dom_share) = half.dominant_share(&ceiling) else {
            return Err(TestCaseError::fail("dominant_share on all-nonzero ceiling must succeed"));
        };
        prop_assert!(!dom_share.exceeds_one());

        // 3. Issued CreationCap with quota bound by max_worlds attenuates monotonically
        let Ok(ns) = Namespace::new(&ns_str) else {
            return Err(TestCaseError::fail("valid ns"));
        };
        let Ok(kind) = ObjectKind::new(&kind_str) else {
            return Err(TestCaseError::fail("valid kind"));
        };
        let mut kinds = BTreeSet::new();
        kinds.insert(kind);
        let Ok(cap) = CreationCap::issue(CreationGrant {
            holder: String::from("curator-world"),
            namespace: ns,
            kinds,
            rights: CreationRights::ALL,
            quota: u64::from(max_worlds),
            expires_at: 2_000,
            nonce,
        }) else {
            return Err(TestCaseError::fail("valid creation cap"));
        };
        let Ok(child) = cap.attenuate(&Attenuation {
            rights: Some(CreationRights::OBJECTS),
            quota: Some(u64::from(max_worlds) / 2),
            expires_at: Some(1_000),
            ..Attenuation::default()
        }) else {
            return Err(TestCaseError::fail("attenuation must succeed"));
        };
        prop_assert_eq!(child.grant, cap.grant);
        prop_assert!(child.quota <= cap.quota);
        prop_assert!(child.expires_at <= cap.expires_at);
        prop_assert!(cap.rights.contains(child.rights));
    }
}
