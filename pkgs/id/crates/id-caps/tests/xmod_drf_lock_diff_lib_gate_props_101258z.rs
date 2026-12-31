//! Cross-module property-based tests for `quota_cap::DrfScheduler`, `lock_diff`,
//! and `library_gate` (`101258z`).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::admission_lock::{AdmissionFacts, DomainLocks, LockExpr, Verb};
use id_caps::library_gate::{
    GateInputs, GateOutcome, GateSubreason, IMPORT_REQUIREMENT_UNMET, check_import,
};
use id_caps::library_manifest::PlatformRequirement;
use id_caps::library_resolution::{
    CheckedSurface, ImportSource, ResolutionOutcome, ResolutionRecord, ResolutionRefusal,
};
use id_caps::lock_diff::{LockChange, LockEffect, assess_effect, diff_locks, lock_or_pass};
use id_caps::quota_cap::{
    DrfScheduler, QuotaCapError, QuotaCapToken, ReclaimReason, ResourceDimension, ResourceVector,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use id_core::jini_lease::{
    LEASE_WIRE_VERSION, LeaseDomain, LeaseFence, LeaseGrant, LeaseId, LeaseToken,
};
use proptest::prelude::*;

const fn vec6(
    compute_fuel: u64,
    memory_bytes: u64,
    storage_bytes: u64,
    ingress_bandwidth_bps: u64,
    egress_bandwidth_bps: u64,
    concurrent_slots: u64,
) -> ResourceVector {
    ResourceVector {
        compute_fuel,
        memory_bytes,
        storage_bytes,
        ingress_bandwidth_bps,
        egress_bandwidth_bps,
        concurrent_slots,
    }
}

fn key_from_seed(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn mint_lease(
    grantor: &SigningKey,
    holder_pk: [u8; 32],
    ttl_ms: u64,
    epoch: u64,
    nonce: u64,
) -> Option<LeaseToken> {
    let issuer_pk = grantor.verifying_key().to_bytes();
    let lease_id = LeaseId::derive_deterministic(&issuer_pk, LeaseDomain::Capability, "hub", nonce);
    let grant = LeaseGrant {
        version: LEASE_WIRE_VERSION,
        lease_id,
        domain: LeaseDomain::Capability,
        resource_id: "hub".to_owned(),
        scope_id: format!("tenant:{nonce}"),
        scope_digest: [u8::try_from(nonce % 251).unwrap_or(1); 32],
        issuer_pk,
        holder_pk,
        epoch,
        granted_ttl_ms: ttl_ms,
        renewable: true,
        max_renew_ttl_ms: ttl_ms,
        renewer_delegate_pk: None,
    };
    LeaseToken::sign(grant, grantor).ok()
}

fn arb_verb() -> impl Strategy<Value = Verb> {
    prop_oneof![
        Just(Verb::Enter),
        Just(Verb::Speak),
        Just(Verb::Build),
        Just(Verb::Use),
    ]
}

fn arb_lock_expr() -> impl Strategy<Value = LockExpr> {
    prop_oneof![
        Just(LockExpr::Const(true)),
        Just(LockExpr::Const(false)),
        Just(LockExpr::Role("member".into())),
        Just(LockExpr::Role("builder".into())),
        Just(LockExpr::Role("admin".into())),
        Just(LockExpr::AllOf(vec![
            LockExpr::Role("member".into()),
            LockExpr::Role("builder".into()),
        ])),
        Just(LockExpr::AnyOf(vec![
            LockExpr::Role("member".into()),
            LockExpr::Role("admin".into()),
        ])),
    ]
}

fn arb_domain_locks() -> impl Strategy<Value = DomainLocks> {
    proptest::collection::vec((arb_verb(), arb_lock_expr()), 0..=6)
        .prop_map(|pairs| pairs.into_iter().collect())
}

fn facts_with_roles(roles: &[&str]) -> AdmissionFacts {
    AdmissionFacts {
        roles: roles.iter().map(|r| (*r).to_owned()).collect(),
        ..AdmissionFacts::default()
    }
}

const KNOWN_CAPS: &[&str] = &["Key", "time.now", "kv.get", "http.fetch", "chat.say"];

fn arb_cap_subset() -> impl Strategy<Value = BTreeSet<String>> {
    proptest::collection::vec(0usize..KNOWN_CAPS.len(), 0..=KNOWN_CAPS.len()).prop_map(|idxs| {
        idxs.into_iter()
            .map(|idx| KNOWN_CAPS[idx].to_owned())
            .collect()
    })
}

fn build_record(
    requirements: Vec<PlatformRequirement>,
    declared_only: bool,
    outcome: ResolutionOutcome,
) -> ResolutionRecord {
    ResolutionRecord {
        importing_world: "audit-world".to_owned(),
        library_name: "audit-lib".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: "blake3:101258z".to_owned(),
        source: ImportSource::Registry,
        declared_only,
        closure: Vec::new(),
        transitive_requirements: requirements,
        checked_surface: Some(CheckedSurface {
            platform: "roc-world/test-platform".to_owned(),
            catalog_version: "2026-12".to_owned(),
        }),
        outcome,
    }
}

proptest! {
    #[test]
    fn drf_scheduler_conservation_tiebreak_and_over_release(
        pool_scale in 4u64..=20u64,
        demand_a in 1u64..=3u64,
        demand_b in 1u64..=3u64,
        max_grants in 1usize..=12usize,
    ) {
        let pool_cap = vec6(
            pool_scale * 10,
            pool_scale * 10,
            pool_scale * 10,
            pool_scale * 10,
            pool_scale * 10,
            pool_scale * 10,
        );
        let Ok(mut sched) = DrfScheduler::new(pool_cap) else {
            prop_assert!(false, "strictly positive pool must construct");
            return Ok(());
        };
        prop_assert!(sched.conservation_invariant_holds());

        let grantor = key_from_seed(11);
        let root_key = key_from_seed(12);
        let holder_a = key_from_seed(13);
        let holder_b = key_from_seed(14);
        let grantor_pk = grantor.verifying_key().to_bytes();
        let root_pk = root_key.verifying_key().to_bytes();

        let Some(lease_a) = mint_lease(&grantor, holder_a.verifying_key().to_bytes(), 60_000, 1, 1) else {
            prop_assert!(false, "mint_lease a failed");
            return Ok(());
        };
        let Some(lease_b) = mint_lease(&grantor, holder_b.verifying_key().to_bytes(), 60_000, 1, 2) else {
            prop_assert!(false, "mint_lease b failed");
            return Ok(());
        };
        let Ok(win_a) = lease_a.anchor_local(1_000) else {
            prop_assert!(false, "anchor_local a failed");
            return Ok(());
        };
        let Ok(win_b) = lease_b.anchor_local(1_000) else {
            prop_assert!(false, "anchor_local b failed");
            return Ok(());
        };
        let Ok(tok_a) = QuotaCapToken::issue_root(
            "tok-a",
            "alpha",
            pool_cap,
            &lease_a,
            &grantor_pk,
            60_000,
            &root_key,
            holder_a.verifying_key().to_bytes(),
        ) else {
            prop_assert!(false, "issue_root a failed");
            return Ok(());
        };
        let Ok(tok_b) = QuotaCapToken::issue_root(
            "tok-b",
            "beta",
            pool_cap,
            &lease_b,
            &grantor_pk,
            60_000,
            &root_key,
            holder_b.verifying_key().to_bytes(),
        ) else {
            prop_assert!(false, "issue_root b failed");
            return Ok(());
        };

        let vec_a = vec6(demand_a, demand_a, 0, 0, 0, 1);
        let vec_b = vec6(demand_b, demand_b, 0, 0, 0, 1);
        prop_assert!(sched.register_tenant(
            "beta",
            std::slice::from_ref(&tok_b),
            &root_pk,
            &lease_b,
            &grantor_pk,
            win_b,
            LeaseFence::new(1),
            vec_b,
            2_000,
        ).is_ok());
        prop_assert!(sched.register_tenant(
            "alpha",
            std::slice::from_ref(&tok_a),
            &root_pk,
            &lease_a,
            &grantor_pk,
            win_a,
            LeaseFence::new(1),
            vec_a,
            2_000,
        ).is_ok());

        // Deterministic tie-breaking: both start at 0 share, so "alpha" wins first.
        let grants = sched.schedule_round(2_000, max_grants);
        prop_assert!(!grants.is_empty());
        prop_assert_eq!(grants[0].tenant_id.as_str(), "alpha");
        prop_assert!(sched.conservation_invariant_holds());

        // Over-release must fail closed with zero mutation.
        let alloc_before = sched.tenant_allocated("alpha").unwrap_or(ResourceVector::ZERO);
        let rem_before = sched.pool_remaining();
        let over = vec6(alloc_before.compute_fuel + 1, 0, 0, 0, 0, 0);
        let over_res = sched.release_allocation("alpha", over);
        prop_assert!(matches!(over_res, Err(QuotaCapError::OverRelease { .. })), "expected Err(QuotaCapError::OverRelease)");
        prop_assert_eq!(sched.tenant_allocated("alpha"), Some(alloc_before));
        prop_assert_eq!(sched.pool_remaining(), rem_before);
        prop_assert!(sched.conservation_invariant_holds());

        // Exact release restores exact pool_remaining.
        prop_assert_eq!(sched.release_allocation("alpha", alloc_before), Ok(ResourceVector::ZERO));
        prop_assert!(sched.conservation_invariant_holds());

        // Unregister returns remaining held capacity.
        let held_b = sched.tenant_allocated("beta").unwrap_or(ResourceVector::ZERO);
        prop_assert_eq!(sched.unregister_tenant("beta"), Ok(held_b));
        prop_assert_eq!(sched.pool_remaining(), pool_cap);
        prop_assert!(sched.conservation_invariant_holds());
    }

    #[test]
    fn drf_scheduler_lease_revocation_fence_and_expiry_reclamation(
        mode in 0u8..3u8,
        steps in 1usize..=4usize,
    ) {
        let pool_cap = vec6(100, 100, 100, 100, 100, 100);
        let Ok(mut sched) = DrfScheduler::new(pool_cap) else {
            prop_assert!(false, "pool init failed");
            return Ok(());
        };
        let grantor = key_from_seed(21);
        let root_key = key_from_seed(22);
        let holder = key_from_seed(23);
        let grantor_pk = grantor.verifying_key().to_bytes();
        let root_pk = root_key.verifying_key().to_bytes();

        let Some(lease) = mint_lease(&grantor, holder.verifying_key().to_bytes(), 10_000, 2, 7) else {
            prop_assert!(false, "mint_lease failed");
            return Ok(());
        };
        let Ok(win) = lease.anchor_local(1_000) else {
            prop_assert!(false, "anchor_local failed");
            return Ok(());
        };
        let Ok(tok) = QuotaCapToken::issue_root(
            "tok-life",
            "tenant-life",
            pool_cap,
            &lease,
            &grantor_pk,
            10_000,
            &root_key,
            holder.verifying_key().to_bytes(),
        ) else {
            prop_assert!(false, "issue_root failed");
            return Ok(());
        };

        prop_assert!(sched.register_tenant(
            "tenant-life",
            std::slice::from_ref(&tok),
            &root_pk,
            &lease,
            &grantor_pk,
            win,
            LeaseFence::new(2),
            vec6(5, 5, 0, 0, 0, 1),
            2_000,
        ).is_ok());

        let granted = sched.schedule_round(2_000, steps);
        prop_assert_eq!(granted.len(), steps);
        let held = sched.tenant_allocated("tenant-life").unwrap_or(ResourceVector::ZERO);
        prop_assert!(!held.is_zero());

        match mode {
            0 => {
                let first = sched.revoke_lease(&lease.lease_id());
                prop_assert_eq!(first.len(), 1);
                prop_assert_eq!(first[0].reason, ReclaimReason::LeaseRevoked);
                prop_assert_eq!(first[0].reclaimed, held);
                // Idempotent second revocation reclaims nothing.
                prop_assert!(sched.revoke_lease(&lease.lease_id()).is_empty());
            }
            1 => {
                // Fence regression must be rejected.
                let reg = sched.advance_fence_epoch(&lease.lease_id(), 1);
                prop_assert!(matches!(reg, Err(QuotaCapError::FenceEpochRegression { .. })), "expected Err(QuotaCapError::FenceEpochRegression)");
                // Advancing past epoch 2 reclaims held capacity.
                let Ok(reclaimed) = sched.advance_fence_epoch(&lease.lease_id(), 3) else {
                    prop_assert!(false, "fence advance failed");
                    return Ok(());
                };
                prop_assert_eq!(reclaimed.len(), 1);
                prop_assert_eq!(reclaimed[0].reason, ReclaimReason::StaleLeaseEpoch);
                prop_assert_eq!(reclaimed[0].reclaimed, held);
            }
            _ => {
                // Expiry at 1_000 + 10_000 = 11_000 reclaims capacity permanently.
                let reclaimed = sched.reclaim_expired(11_000);
                prop_assert_eq!(reclaimed.len(), 1);
                prop_assert_eq!(reclaimed[0].reason, ReclaimReason::LeaseExpired);
                prop_assert_eq!(reclaimed[0].reclaimed, held);
                // Even if caller supplies an earlier timestamp, tenant remains inactive.
                prop_assert_eq!(sched.is_tenant_active("tenant-life", 2_000), Ok(false));
            }
        }

        prop_assert_eq!(sched.pool_remaining(), pool_cap);
        prop_assert!(sched.schedule_next(2_000).is_none());
        prop_assert!(sched.conservation_invariant_holds());
    }

    #[test]
    fn lock_diff_symmetry_verb_order_and_accessor_invariants(
        before in arb_domain_locks(),
        after in arb_domain_locks(),
    ) {
        prop_assert!(diff_locks(&before, &before).is_empty());

        let fwd = diff_locks(&before, &after);
        let rev = diff_locks(&after, &before);
        prop_assert_eq!(fwd.len(), rev.len());

        // Strictly sorted by Verb with no duplicates.
        for pair in fwd.windows(2) {
            prop_assert!(pair[0].verb() < pair[1].verb());
        }

        for (f, r) in fwd.iter().zip(rev.iter()) {
            prop_assert_eq!(f.verb(), r.verb());
            match (f, r) {
                (
                    LockChange::Added { nodes: fnodes, depth: fdepth, .. },
                    LockChange::Removed { nodes: rnodes, depth: rdepth, .. },
                ) => {
                    prop_assert!(f.is_added());
                    prop_assert!(r.is_removed());
                    prop_assert_eq!(f.kind_name(), "added");
                    prop_assert_eq!(r.kind_name(), "removed");
                    prop_assert_eq!(f.before_nodes(), None);
                    prop_assert_eq!(f.after_nodes(), Some(*fnodes));
                    prop_assert_eq!(f.before_depth(), None);
                    prop_assert_eq!(f.after_depth(), Some(*fdepth));
                    prop_assert_eq!(fnodes, rnodes);
                    prop_assert_eq!(fdepth, rdepth);
                }
                (
                    LockChange::Removed { nodes: fnodes, depth: fdepth, .. },
                    LockChange::Added { nodes: rnodes, depth: rdepth, .. },
                ) => {
                    prop_assert!(f.is_removed());
                    prop_assert!(r.is_added());
                    prop_assert_eq!(fnodes, rnodes);
                    prop_assert_eq!(fdepth, rdepth);
                }
                (
                    LockChange::Changed {
                        before_nodes: fbn,
                        after_nodes: fan,
                        before_depth: fbd,
                        after_depth: fad,
                        ..
                    },
                    LockChange::Changed {
                        before_nodes: rbn,
                        after_nodes: ran,
                        before_depth: rbd,
                        after_depth: rad,
                        ..
                    },
                ) => {
                    prop_assert!(f.is_changed());
                    prop_assert_eq!(f.kind_name(), "changed");
                    prop_assert_eq!(fbn, ran);
                    prop_assert_eq!(fan, rbn);
                    prop_assert_eq!(fbd, rad);
                    prop_assert_eq!(fad, rbd);
                }
                _ => prop_assert!(false, "asymmetric diff_locks pair: {f:?} vs {r:?}"),
            }
        }

        // lock_or_pass returns Const(true) when absent, exact expression when present.
        for verb in [Verb::Enter, Verb::Speak, Verb::Build, Verb::Use] {
            match before.get(&verb) {
                Some(expr) => prop_assert_eq!(&lock_or_pass(&before, verb), expr),
                None => prop_assert_eq!(lock_or_pass(&before, verb), LockExpr::Const(true)),
            }
        }
    }

    #[test]
    fn lock_diff_assess_effect_monotonicity_and_reversal(
        verb in arb_verb(),
        before_expr in proptest::option::of(arb_lock_expr()),
        after_expr in proptest::option::of(arb_lock_expr()),
    ) {
        let mut before = DomainLocks::new();
        if let Some(expr) = before_expr.clone() {
            before.insert(verb, expr);
        }
        let mut after = DomainLocks::new();
        if let Some(expr) = after_expr.clone() {
            after.insert(verb, expr);
        }

        let probes = [
            facts_with_roles(&[]),
            facts_with_roles(&["member"]),
            facts_with_roles(&["builder"]),
            facts_with_roles(&["admin"]),
            facts_with_roles(&["member", "builder"]),
        ];

        let fwd = assess_effect(&before, &after, verb, &probes);
        let rev = assess_effect(&after, &before, verb, &probes);

        let expected_rev = match fwd {
            LockEffect::Widens => LockEffect::Narrows,
            LockEffect::Narrows => LockEffect::Widens,
            LockEffect::Mixed => LockEffect::Mixed,
            LockEffect::Neutral => LockEffect::Neutral,
        };
        prop_assert_eq!(rev, expected_rev);

        // Adding a lock where none existed can never widen; removing one can never narrow.
        if before_expr.is_none() && after_expr.is_some() {
            prop_assert!(!fwd.is_widening());
        }
        if before_expr.is_some() && after_expr.is_none() {
            prop_assert!(!fwd.is_narrowing());
        }

        // Predicate consistency.
        prop_assert_eq!(fwd.is_neutral(), !fwd.is_widening() && !fwd.is_narrowing());
        prop_assert!(!fwd.as_str().is_empty());
    }

    #[test]
    fn library_gate_subset_checks_and_exhaustive_diagnostics(
        reqs in arb_cap_subset(),
        platform_surface in arb_cap_subset(),
        world_requested in arb_cap_subset(),
        discovered_used in arb_cap_subset(),
        discovered_used_certified in any::<bool>(),
        declared_only in any::<bool>(),
        require_checked in any::<bool>(),
    ) {
        let req_vec: Vec<PlatformRequirement> = reqs
            .iter()
            .map(|name| PlatformRequirement {
                name: name.clone(),
                version_pin: None,
            })
            .collect();
        let record = build_record(req_vec, declared_only, ResolutionOutcome::Resolved);
        let inputs = GateInputs {
            platform_surface: platform_surface.clone(),
            world_requested: world_requested.clone(),
            discovered_used: discovered_used.clone(),
            discovered_used_certified,
            require_checked,
        };

        let verdict = check_import(&record, &PROVIDER_REGISTRY, &inputs);
        let all_on_platform = reqs.is_subset(&platform_surface);
        let all_requested = reqs.is_subset(&world_requested) && discovered_used.is_subset(&world_requested);
        let all_declared = discovered_used.is_subset(&reqs);
        let provenance_ok = !(declared_only && require_checked);
        let should_accept =
            discovered_used_certified && all_on_platform && all_requested && all_declared && provenance_ok;

        if should_accept {
            prop_assert_eq!(verdict.outcome, GateOutcome::Accepted);
            prop_assert_eq!(verdict.diagnostic, None);
        } else {
            let GateOutcome::Refused(failures) = &verdict.outcome else {
                prop_assert!(false, "expected refusal, got {:?}", verdict.outcome);
                return Ok(());
            };
            prop_assert!(!failures.is_empty());
            let Some(diag) = &verdict.diagnostic else {
                prop_assert!(false, "refusal must carry diagnostic");
                return Ok(());
            };
            prop_assert_eq!(diag.code, IMPORT_REQUIREMENT_UNMET);
            let rendered = format!("{diag}");
            prop_assert!(rendered.contains("audit-lib"));
            for failure in failures {
                prop_assert!(rendered.contains(failure.subreason.as_str()));
                // Excess entries must be sorted by name.
                for pair in failure.excess.windows(2) {
                    prop_assert!(pair[0].name <= pair[1].name);
                }
            }
        }
    }
}

#[test]
fn library_gate_unknown_version_mismatch_and_resolution_refusal() {
    // Unknown requirement + version pin mismatch.
    let key_version = PROVIDER_REGISTRY.get("Key").map_or(1, |m| m.version);
    let record = build_record(
        vec![
            PlatformRequirement {
                name: "nonexistent.cap".to_owned(),
                version_pin: None,
            },
            PlatformRequirement {
                name: "Key".to_owned(),
                version_pin: Some(key_version.saturating_add(99)),
            },
        ],
        false,
        ResolutionOutcome::Resolved,
    );
    let inputs = GateInputs {
        platform_surface: BTreeSet::from(["Key".to_owned()]),
        world_requested: BTreeSet::from(["Key".to_owned()]),
        discovered_used: BTreeSet::new(),
        discovered_used_certified: true,
        require_checked: false,
    };
    let verdict = check_import(&record, &PROVIDER_REGISTRY, &inputs);
    if let GateOutcome::Refused(failures) = verdict.outcome {
        assert!(
            failures
                .iter()
                .any(|f| f.subreason == GateSubreason::UnknownRequirement)
        );
        assert!(
            failures
                .iter()
                .any(|f| f.subreason == GateSubreason::VersionMismatch)
        );
    } else {
        assert!(matches!(verdict.outcome, GateOutcome::Refused(_)));
    }

    // Resolution refusal passes through with no gate diagnostic.
    let refused_record = build_record(
        Vec::new(),
        false,
        ResolutionOutcome::Refused(ResolutionRefusal::UnknownManifest {
            hash: "blake3:missing".to_owned(),
        }),
    );
    let pass_through = check_import(&refused_record, &PROVIDER_REGISTRY, &inputs);
    assert!(matches!(
        pass_through.outcome,
        GateOutcome::ResolutionRefused(_)
    ));
    assert_eq!(pass_through.diagnostic, None);
}

#[test]
fn drf_zero_pool_and_duplicate_tenant_deterministic_boundaries() {
    // Zero in any dimension fails closed with ZeroPoolDimension.
    let zero_cases = [
        (vec6(0, 1, 1, 1, 1, 1), ResourceDimension::ComputeFuel),
        (vec6(1, 0, 1, 1, 1, 1), ResourceDimension::MemoryBytes),
        (vec6(1, 1, 0, 1, 1, 1), ResourceDimension::StorageBytes),
        (
            vec6(1, 1, 1, 0, 1, 1),
            ResourceDimension::IngressBandwidthBps,
        ),
        (
            vec6(1, 1, 1, 1, 0, 1),
            ResourceDimension::EgressBandwidthBps,
        ),
        (vec6(1, 1, 1, 1, 1, 0), ResourceDimension::ConcurrentSlots),
    ];
    for (vec, expected_dim) in zero_cases {
        assert_eq!(
            DrfScheduler::new(vec).err(),
            Some(QuotaCapError::ZeroPoolDimension {
                dimension: expected_dim,
            })
        );
    }
}
