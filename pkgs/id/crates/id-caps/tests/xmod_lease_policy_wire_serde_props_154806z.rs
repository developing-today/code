//! Property-based tests for [`id_caps::lease_policy`] and
//! [`id_caps::session_synth::wire_serde`].
//!
//! Covers the hard local-first non-expiring ownership invariant, scope/domain
//! bijections, atomic `DomainLeasePolicy` validation, single-round lease
//! negotiation clamping and batch bounds, Ed25519-signed `LeaseToken`
//! verification (principal pins, revocation, epoch fencing, monotonic window),
//! `CapExprToml` / `CapRequirementsToml` / `PlatformDeclarationWire` /
//! `CapOfferSetWire` round-trips, DoS bounds, and `deny_unknown_fields`.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapExprParseError, CapOfferSet, CapRequirementsDoc,
    MAX_EXPR_DEPTH, MAX_OPTIONAL_CLAUSES, OptionalClause, ParamVal,
};
use id_caps::lease_policy::{
    DomainLeasePolicy, LeaseCheckContext, LeasePolicyError, LeasePolicyTable,
    MAX_POLICY_BATCH_SIZE, MAX_POLICY_RENEWAL_DELEGATION_DEPTH, MAX_POLICY_TTL_MS,
    OwnershipScope, PolicyViolation,
};
use id_caps::session_synth::PreflightManifestError;
use id_caps::session_synth::platforms::{BuiltinSurface, default_surface_identity};
use id_caps::session_synth::wire_serde::{
    CapExprToml, CapOfferSetWire, CapRequirementsToml, OptionalClauseToml, PlatformDeclarationWire,
};
use id_core::jini_lease::{
    LEASE_WIRE_VERSION, LeaseFence, LeaseGrant, LeaseId, LeaseToken, LocalLeaseWindow,
};
use proptest::prelude::*;

const LOCAL_SCOPES: &[OwnershipScope] = &[
    OwnershipScope::LocalOwner,
    OwnershipScope::LocalPetname,
];

const LEASE_ELIGIBLE_SCOPES: &[OwnershipScope] = &[
    OwnershipScope::DelegatedCapability,
    OwnershipScope::GrantHold,
    OwnershipScope::WorldSession,
    OwnershipScope::WriteEpoch,
    OwnershipScope::NamespaceRegistration,
];

fn arb_local_scope() -> impl Strategy<Value = OwnershipScope> {
    prop::sample::select(LOCAL_SCOPES)
}

fn arb_lease_eligible_scope() -> impl Strategy<Value = OwnershipScope> {
    prop::sample::select(LEASE_ELIGIBLE_SCOPES)
}

fn arb_builtin_surface() -> impl Strategy<Value = BuiltinSurface> {
    prop::sample::select(BuiltinSurface::ALL.to_vec())
}

fn arb_param_val() -> impl Strategy<Value = ParamVal> {
    prop_oneof![
        "[a-z0-9_.-]{1,12}".prop_map(ParamVal::Str),
        (-10_000i64..=10_000i64).prop_map(ParamVal::Int),
        any::<bool>().prop_map(ParamVal::Bool),
        prop::collection::vec("[a-z0-9_.-]{1,8}", 0..=3).prop_map(ParamVal::StrList),
    ]
}

fn arb_cap_expr() -> impl Strategy<Value = CapExpr> {
    let leaf = (
        "[a-z][a-z0-9_.]{1,12}",
        prop::collection::btree_map("[a-z][a-z0-9_]{0,8}", arb_param_val(), 0..=2),
    )
        .prop_map(|(cap, params)| CapExpr::Atom { cap, params });

    leaf.prop_recursive(3, 16, 3, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..=3).prop_map(CapExpr::AllOf),
            prop::collection::vec(inner.clone(), 0..=3).prop_map(CapExpr::AnyOf),
            prop::collection::vec(inner, 0..=3).prop_map(CapExpr::Prefer),
        ]
    })
}

fn arb_valid_domain_policy() -> impl Strategy<Value = DomainLeasePolicy> {
    (
        1u64..=10_000u64,
        1u64..=100_000u64,
        0u64..=100_000u64,
        0u64..=100_000u64,
        0u8..=MAX_POLICY_RENEWAL_DELEGATION_DEPTH,
        1usize..=MAX_POLICY_BATCH_SIZE,
    )
        .prop_map(
            |(margin, min_extra, def_extra, max_extra, depth, batch)| {
                let min_ttl_ms = margin + min_extra;
                let default_ttl_ms = min_ttl_ms + def_extra;
                let max_ttl_ms = (default_ttl_ms + max_extra).min(MAX_POLICY_TTL_MS);
                let default_ttl_ms = default_ttl_ms.min(max_ttl_ms);
                let min_ttl_ms = min_ttl_ms.min(default_ttl_ms);
                DomainLeasePolicy {
                    min_ttl_ms,
                    default_ttl_ms,
                    max_ttl_ms,
                    min_renewal_margin_ms: margin.min(min_ttl_ms - 1).max(1),
                    max_renewal_delegation_depth: depth,
                    max_batch_size: batch,
                }
            },
        )
        .prop_filter("strict margin < min_ttl", |p| {
            p.min_renewal_margin_ms > 0 && p.min_renewal_margin_ms < p.min_ttl_ms
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Hard local-first invariant: `LocalOwner` and `LocalPetname` NEVER expire
    /// and fail closed FIRST with `LocalOwnershipCannotExpire` across every
    /// scope-taking API regardless of requested TTL, renewability, or batch size.
    #[test]
    fn prop_local_ownership_scopes_never_expire_across_all_apis(
        scope in arb_local_scope(),
        requested_ttl in prop::option::of(any::<u64>()),
        renewable in any::<bool>(),
        batch_len in any::<usize>(),
    ) {
        let table = LeasePolicyTable::default_policy();

        prop_assert!(scope.is_local_non_expiring());
        prop_assert!(!scope.is_lease_eligible());
        prop_assert_eq!(scope.lease_domain(), None);

        let expected = LeasePolicyError::LocalOwnershipCannotExpire { scope };
        prop_assert_eq!(expected.code(), "local_ownership_cannot_expire");
        let expected_display = format!("{expected}");
        prop_assert!(!expected_display.is_empty());

        prop_assert_eq!(scope.require_lease_domain(), Err(expected.clone()));
        prop_assert_eq!(table.policy_for_scope(scope), Err(expected.clone()));
        prop_assert_eq!(table.validate_batch_size(scope, batch_len), Err(expected.clone()));
        prop_assert_eq!(
            table.negotiate_for_scope(scope, requested_ttl, renewable),
            Err(expected)
        );
    }

    /// The five lease-eligible `OwnershipScope` variants form a total bijection
    /// with `LeaseDomain`, and all seven `OwnershipScope::ALL` names are unique.
    #[test]
    fn prop_ownership_scope_lease_domain_bijection_and_names(
        scope in arb_lease_eligible_scope(),
    ) {
        prop_assert!(scope.is_lease_eligible());
        prop_assert!(!scope.is_local_non_expiring());

        let Ok(domain) = scope.require_lease_domain() else {
            return Err(TestCaseError::fail("lease-eligible scope must map to a domain"));
        };
        prop_assert_eq!(scope.lease_domain(), Some(domain));
        prop_assert_eq!(OwnershipScope::from_lease_domain(domain), scope);
        prop_assert_eq!(format!("{scope}"), scope.as_str());

        let names: BTreeSet<&str> = OwnershipScope::ALL
            .iter()
            .map(|s| s.as_str())
            .collect();
        prop_assert_eq!(names.len(), OwnershipScope::ALL.len());
    }

    /// Valid `DomainLeasePolicy` values pass validation and install atomically,
    /// whereas every invariant violation is rejected without mutating the table.
    #[test]
    fn prop_domain_lease_policy_validate_and_atomic_set_rejects_invalid(
        scope in arb_lease_eligible_scope(),
        valid_policy in arb_valid_domain_policy(),
    ) {
        let Ok(domain) = scope.require_lease_domain() else {
            return Err(TestCaseError::fail("expected lease domain"));
        };
        prop_assert_eq!(valid_policy.validate(domain), Ok(()));

        let mut table = LeasePolicyTable::default_policy();
        prop_assert_eq!(table.set_domain_policy(domain, valid_policy), Ok(()));
        prop_assert_eq!(*table.policy_for_domain(domain), valid_policy);
        prop_assert_eq!(table.validate(), Ok(()));

        let snapshot = table.clone();

        // ZeroMinTtl
        let mut bad = valid_policy;
        bad.min_ttl_ms = 0;
        prop_assert_eq!(
            table.set_domain_policy(domain, bad),
            Err(LeasePolicyError::InvalidPolicy {
                domain,
                violation: PolicyViolation::ZeroMinTtl,
            })
        );
        prop_assert_eq!(&table, &snapshot);

        // MaxTtlExceedsCeiling
        let mut bad = valid_policy;
        bad.max_ttl_ms = MAX_POLICY_TTL_MS + 1;
        prop_assert!(matches!(
            table.set_domain_policy(domain, bad),
            Err(LeasePolicyError::InvalidPolicy {
                violation: PolicyViolation::MaxTtlExceedsCeiling { .. },
                ..
            })
        ), "expected Err(LeasePolicyError::InvalidPolicy)");
        prop_assert_eq!(&table, &snapshot);

        // ZeroRenewalMargin
        let mut bad = valid_policy;
        bad.min_renewal_margin_ms = 0;
        prop_assert_eq!(
            table.set_domain_policy(domain, bad),
            Err(LeasePolicyError::InvalidPolicy {
                domain,
                violation: PolicyViolation::ZeroRenewalMargin,
            })
        );
        prop_assert_eq!(&table, &snapshot);

        // DelegationDepthExceedsCeiling
        let mut bad = valid_policy;
        bad.max_renewal_delegation_depth = MAX_POLICY_RENEWAL_DELEGATION_DEPTH + 1;
        prop_assert!(matches!(
            table.set_domain_policy(domain, bad),
            Err(LeasePolicyError::InvalidPolicy {
                violation: PolicyViolation::DelegationDepthExceedsCeiling { .. },
                ..
            })
        ), "expected Err(LeasePolicyError::InvalidPolicy)");
        prop_assert_eq!(&table, &snapshot);

        // ZeroBatchSize and BatchSizeExceedsCeiling
        let mut bad = valid_policy;
        bad.max_batch_size = 0;
        prop_assert_eq!(
            table.set_domain_policy(domain, bad),
            Err(LeasePolicyError::InvalidPolicy {
                domain,
                violation: PolicyViolation::ZeroBatchSize,
            })
        );
        bad.max_batch_size = MAX_POLICY_BATCH_SIZE + 1;
        prop_assert!(matches!(
            table.set_domain_policy(domain, bad),
            Err(LeasePolicyError::InvalidPolicy {
                violation: PolicyViolation::BatchSizeExceedsCeiling { .. },
                ..
            })
        ), "expected Err(LeasePolicyError::InvalidPolicy)");
        prop_assert_eq!(&table, &snapshot);
    }

    /// `negotiate_for_scope` rejects `Some(0)` and `< min_ttl_ms` without
    /// clamping up, clamps `> max_ttl_ms` down to `max_ttl_ms`, and
    /// `validate_batch_size` enforces `1..=max_batch_size`.
    #[test]
    fn prop_negotiate_for_scope_clamping_and_batch_bounds(
        scope in arb_lease_eligible_scope(),
        requested_ttl in prop::option::of(prop_oneof![
            Just(0u64),
            1u64..=10_000_000u64,
            Just(u64::MAX),
        ]),
        renewable in any::<bool>(),
        batch_len in 0usize..=1_500usize,
    ) {
        let table = LeasePolicyTable::default_policy();
        let Ok(domain) = scope.require_lease_domain() else {
            return Err(TestCaseError::fail("expected lease domain"));
        };
        let policy = table.policy_for_domain(domain);

        let res = table.negotiate_for_scope(scope, requested_ttl, renewable);
        match requested_ttl {
            Some(0) => prop_assert_eq!(res, Err(LeasePolicyError::ZeroRequestedTtl)),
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
                let Ok(terms) = res else {
                    return Err(TestCaseError::fail("expected Ok negotiation"));
                };
                prop_assert_eq!(terms.scope, scope);
                prop_assert_eq!(terms.domain, domain);
                prop_assert_eq!(terms.granted_ttl_ms, req.min(policy.max_ttl_ms));
                prop_assert_eq!(terms.renewable, renewable);
                prop_assert_eq!(
                    terms.max_renew_ttl_ms,
                    if renewable { policy.max_ttl_ms } else { 0 }
                );
                prop_assert_eq!(
                    terms.recommended_renew_after_ms,
                    terms.granted_ttl_ms.saturating_sub(policy.min_renewal_margin_ms)
                );
            }
            None => {
                let Ok(terms) = res else {
                    return Err(TestCaseError::fail("expected Ok default negotiation"));
                };
                prop_assert_eq!(terms.granted_ttl_ms, policy.default_ttl_ms);
            }
        }

        let batch_res = table.validate_batch_size(scope, batch_len);
        if batch_len == 0 || batch_len > policy.max_batch_size {
            prop_assert_eq!(
                batch_res,
                Err(LeasePolicyError::BatchSizeOutOfBounds {
                    domain,
                    batch_len,
                    max_batch_size: policy.max_batch_size,
                })
            );
        } else {
            prop_assert_eq!(batch_res, Ok(()));
        }
    }

    /// `verify_token_for_scope` accepts valid signed tokens within policy
    /// bounds and fails closed on revocation, principal/scope pin mismatches,
    /// stale epochs, pre-anchor clocks, expiry, and local-ownership scopes.
    #[test]
    fn prop_verify_token_for_scope_pins_revocation_epoch_and_window(
        scope in arb_lease_eligible_scope(),
        issuer_seed in 1u8..=120u8,
        holder_seed in 121u8..=240u8,
        scope_digest in any::<[u8; 32]>(),
        epoch in 1u64..=1_000u64,
        anchor_ms in 10_000u64..=500_000u64,
        elapsed_frac in 0u64..=99u64,
    ) {
        let table = LeasePolicyTable::default_policy();
        let Ok(domain) = scope.require_lease_domain() else {
            return Err(TestCaseError::fail("expected lease domain"));
        };
        let policy = table.policy_for_domain(domain);
        let ttl_ms = policy.default_ttl_ms;

        let issuer = SigningKey::from_bytes(&[issuer_seed; 32]);
        let issuer_pk = issuer.verifying_key().to_bytes();
        let holder_pk = SigningKey::from_bytes(&[holder_seed; 32])
            .verifying_key()
            .to_bytes();
        let lease_id = LeaseId::derive_deterministic(&issuer_pk, domain, "res://prop", epoch);

        let grant = LeaseGrant {
            version: LEASE_WIRE_VERSION,
            lease_id,
            domain,
            resource_id: "res://prop".to_owned(),
            scope_id: "scope://prop".to_owned(),
            scope_digest,
            issuer_pk,
            holder_pk,
            epoch,
            granted_ttl_ms: ttl_ms,
            renewable: true,
            max_renew_ttl_ms: policy.max_ttl_ms,
            renewer_delegate_pk: None,
        };
        let Ok(token) = LeaseToken::sign(grant, &issuer) else {
            return Err(TestCaseError::fail("failed to sign LeaseToken"));
        };
        let Ok(window) = LocalLeaseWindow::new(anchor_ms, ttl_ms) else {
            return Err(TestCaseError::fail("failed to construct LocalLeaseWindow"));
        };
        let fence = LeaseFence::new(epoch);
        let elapsed_ms = (ttl_ms / 100) * elapsed_frac;
        let now_mono_ms = anchor_ms + elapsed_ms;

        let ok_ctx = LeaseCheckContext {
            window: &window,
            fence: &fence,
            now_mono_ms,
            is_revoked: false,
            expected_grantor: Some(issuer_pk),
            expected_holder: Some(holder_pk),
            expected_scope_digest: Some(scope_digest),
        };
        let Ok(verified) = table.verify_token_for_scope(scope, &token, &ok_ctx) else {
            return Err(TestCaseError::fail("valid signed token should verify"));
        };
        let expected_rem = window.deadline_mono_ms() - now_mono_ms;
        prop_assert_eq!(verified.scope, scope);
        prop_assert_eq!(verified.domain, domain);
        prop_assert_eq!(verified.epoch, epoch);
        prop_assert_eq!(verified.remaining_ms, expected_rem);
        prop_assert_eq!(verified.renewal_due, policy.is_within_renewal_window(expected_rem));

        // Local ownership always fails closed FIRST even for a valid signed token.
        prop_assert_eq!(
            table.verify_token_for_scope(OwnershipScope::LocalOwner, &token, &ok_ctx),
            Err(LeasePolicyError::LocalOwnershipCannotExpire {
                scope: OwnershipScope::LocalOwner,
            })
        );

        // Revoked token -> LeaseRevoked.
        let mut rev_ctx = ok_ctx;
        rev_ctx.is_revoked = true;
        prop_assert!(matches!(
            table.verify_token_for_scope(scope, &token, &rev_ctx),
            Err(LeasePolicyError::LeaseRevoked { .. })
        ), "expected Err(LeasePolicyError::LeaseRevoked)");

        // Wrong grantor pin -> GrantorMismatch.
        let mut wrong_grantor = ok_ctx;
        let mut flipped = issuer_pk;
        flipped[0] ^= 0xff;
        wrong_grantor.expected_grantor = Some(flipped);
        prop_assert_eq!(
            table.verify_token_for_scope(scope, &token, &wrong_grantor),
            Err(LeasePolicyError::GrantorMismatch)
        );

        // Wrong holder pin -> HolderMismatch.
        let mut wrong_holder = ok_ctx;
        let mut flipped_h = holder_pk;
        flipped_h[0] ^= 0xff;
        wrong_holder.expected_holder = Some(flipped_h);
        prop_assert_eq!(
            table.verify_token_for_scope(scope, &token, &wrong_holder),
            Err(LeasePolicyError::HolderMismatch)
        );

        // Wrong scope digest -> ScopeDigestMismatch.
        let mut wrong_digest = ok_ctx;
        let mut flipped_d = scope_digest;
        flipped_d[0] ^= 0xff;
        wrong_digest.expected_scope_digest = Some(flipped_d);
        prop_assert_eq!(
            table.verify_token_for_scope(scope, &token, &wrong_digest),
            Err(LeasePolicyError::ScopeDigestMismatch)
        );

        // Stale epoch -> StaleLeaseEpoch.
        let higher_fence = LeaseFence::new(epoch + 1);
        let mut stale_ctx = ok_ctx;
        stale_ctx.fence = &higher_fence;
        prop_assert_eq!(
            table.verify_token_for_scope(scope, &token, &stale_ctx),
            Err(LeasePolicyError::StaleLeaseEpoch {
                presented: epoch,
                active: epoch + 1,
            })
        );

        // Clock before anchor -> ClockBeforeWindowAnchor.
        let mut pre_ctx = ok_ctx;
        pre_ctx.now_mono_ms = anchor_ms - 1;
        prop_assert_eq!(
            table.verify_token_for_scope(scope, &token, &pre_ctx),
            Err(LeasePolicyError::ClockBeforeWindowAnchor {
                anchor_mono_ms: anchor_ms,
                now_mono_ms: anchor_ms - 1,
            })
        );

        // Clock at deadline -> LeaseExpired.
        let mut exp_ctx = ok_ctx;
        exp_ctx.now_mono_ms = window.deadline_mono_ms();
        prop_assert!(matches!(
            table.verify_token_for_scope(scope, &token, &exp_ctx),
            Err(LeasePolicyError::LeaseExpired { .. })
        ), "expected Err(LeasePolicyError::LeaseExpired)");
    }

    /// `CapExprToml` round-trips arbitrary `CapExpr` trees through JSON and
    /// rejects malformed nodes, unknown operators (such as `not`), and depth
    /// exceeding `MAX_EXPR_DEPTH`.
    #[test]
    fn prop_cap_expr_toml_roundtrip_and_malformed_rejection(
        expr in arb_cap_expr(),
        bad_op in prop_oneof![
            Just("not".to_owned()),
            Just("xor".to_owned()),
            Just("nand".to_owned()),
        ],
    ) {
        let wire = CapExprToml::from_cap_expr(&expr);
        let Ok(json) = serde_json::to_string(&wire) else {
            return Err(TestCaseError::fail("failed to serialize CapExprToml"));
        };
        let Ok(decoded_wire) = serde_json::from_str::<CapExprToml>(&json) else {
            return Err(TestCaseError::fail("failed to deserialize CapExprToml"));
        };
        prop_assert_eq!(&decoded_wire, &wire);
        prop_assert_eq!(decoded_wire.to_cap_expr(), Ok(expr));

        // Malformed: both cap and op.
        let both = CapExprToml {
            cap: Some("Ui".to_owned()),
            params: None,
            op: Some("all_of".to_owned()),
            items: Some(Vec::new()),
        };
        prop_assert!(matches!(both.to_cap_expr(), Err(CapExprParseError::MalformedNode(_))), "expected Err(CapExprParseError::MalformedNode)");

        // Malformed: neither cap nor op.
        let neither = CapExprToml {
            cap: None,
            params: None,
            op: None,
            items: None,
        };
        prop_assert!(matches!(neither.to_cap_expr(), Err(CapExprParseError::MalformedNode(_))), "expected Err(CapExprParseError::MalformedNode)");

        // Malformed: atom with items.
        let atom_items = CapExprToml {
            cap: Some("Ui".to_owned()),
            params: None,
            op: None,
            items: Some(Vec::new()),
        };
        prop_assert!(matches!(
            atom_items.to_cap_expr(),
            Err(CapExprParseError::MalformedNode(_))
        ), "expected Err(CapExprParseError::MalformedNode)");

        // Malformed: combinator with params or missing items.
        let op_params = CapExprToml {
            cap: None,
            params: Some(BTreeMap::new()),
            op: Some("all_of".to_owned()),
            items: Some(Vec::new()),
        };
        prop_assert!(matches!(
            op_params.to_cap_expr(),
            Err(CapExprParseError::MalformedNode(_))
        ), "expected Err(CapExprParseError::MalformedNode)");
        let op_no_items = CapExprToml {
            cap: None,
            params: None,
            op: Some("all_of".to_owned()),
            items: None,
        };
        prop_assert!(matches!(
            op_no_items.to_cap_expr(),
            Err(CapExprParseError::MalformedNode(_))
        ), "expected Err(CapExprParseError::MalformedNode)");

        // Unknown operator (no negation / non-monotonic ops allowed).
        let unknown_op = CapExprToml {
            cap: None,
            params: None,
            op: Some(bad_op.clone()),
            items: Some(Vec::new()),
        };
        prop_assert_eq!(
            unknown_op.to_cap_expr(),
            Err(CapExprParseError::UnknownOperator(bad_op))
        );

        // Depth exceeding MAX_EXPR_DEPTH fails closed.
        let mut deep = CapExprToml {
            cap: Some("Ui".to_owned()),
            params: None,
            op: None,
            items: None,
        };
        for _ in 0..MAX_EXPR_DEPTH {
            deep = CapExprToml {
                cap: None,
                params: None,
                op: Some("all_of".to_owned()),
                items: Some(vec![deep]),
            };
        }
        prop_assert!(matches!(
            deep.to_cap_expr(),
            Err(CapExprParseError::DepthLimitExceeded { .. })
        ), "expected Err(CapExprParseError::DepthLimitExceeded)");
    }

    /// `CapRequirementsToml` round-trips valid documents, enforces
    /// `MAX_OPTIONAL_CLAUSES`, and rejects unknown JSON fields.
    #[test]
    fn prop_cap_requirements_toml_roundtrip_and_optional_cap_bound(
        required in arb_cap_expr(),
        opt_exprs in prop::collection::vec(
            (arb_cap_expr(), prop::option::of("[a-zA-Z0-9 ._-]{1,20}")),
            0..=4,
        ),
    ) {
        let optional: Vec<OptionalClause> = opt_exprs
            .into_iter()
            .enumerate()
            .map(|(i, (expr, degrade_note))| OptionalClause {
                id: format!("opt-{i}"),
                expr,
                degrade_note,
            })
            .collect();
        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required,
            optional,
        };

        let wire = CapRequirementsToml::from_requirements_doc(&doc);
        let Ok(json) = serde_json::to_string(&wire) else {
            return Err(TestCaseError::fail("failed to serialize CapRequirementsToml"));
        };
        let Ok(parsed_wire) = serde_json::from_str::<CapRequirementsToml>(&json) else {
            return Err(TestCaseError::fail("failed to deserialize CapRequirementsToml"));
        };
        prop_assert_eq!(parsed_wire.to_requirements_doc(), Ok(doc));

        // empty_v1() always succeeds as AllOf([]).
        let Ok(empty_doc) = CapRequirementsToml::empty_v1().to_requirements_doc() else {
            return Err(TestCaseError::fail("empty_v1 should validate"));
        };
        prop_assert_eq!(empty_doc.required, CapExpr::AllOf(Vec::new()));
        prop_assert!(empty_doc.optional.is_empty());

        // > MAX_OPTIONAL_CLAUSES fails closed.
        let mut too_many = CapRequirementsToml::empty_v1();
        too_many.optional = (0..=MAX_OPTIONAL_CLAUSES)
            .map(|i| OptionalClauseToml {
                id: format!("clause-{i}"),
                expr: CapExprToml {
                    cap: Some("Ui".to_owned()),
                    params: None,
                    op: None,
                    items: None,
                },
                degrade_note: None,
            })
            .collect();
        prop_assert_eq!(
            too_many.to_requirements_doc(),
            Err(CapExprParseError::TooManyOptionalClauses {
                count: MAX_OPTIONAL_CLAUSES + 1,
                max: MAX_OPTIONAL_CLAUSES,
            })
        );

        // Unknown top-level key rejected by deny_unknown_fields.
        let bad_json = json.replacen('{', "{\"extra_unknown\":1,", 1);
        prop_assert!(serde_json::from_str::<CapRequirementsToml>(&bad_json).is_err());
    }

    /// `PlatformDeclarationWire` round-trips built-in surface declarations
    /// losslessly through JSON and fails closed on malformed `identity_hex` or
    /// unknown fields.
    #[test]
    fn prop_platform_declaration_wire_roundtrip_and_bad_hex_rejection(
        surface in arb_builtin_surface(),
        epoch in 1u64..=100_000u64,
        issued_at in 1u64..=1_000_000u64,
        bad_hex in prop_oneof![
            Just(String::new()),
            Just("deadbeef".to_owned()),
            Just("z".repeat(64)),
            Just("0".repeat(63)),
            Just("0".repeat(65)),
        ],
    ) {
        let identity = default_surface_identity(surface);
        let decl = surface.declaration(identity, epoch, issued_at);
        let wire = PlatformDeclarationWire::from_declaration(&decl);

        prop_assert_eq!(wire.identity_hex.len(), 64);
        let Ok(json) = serde_json::to_string(&wire) else {
            return Err(TestCaseError::fail("failed to serialize PlatformDeclarationWire"));
        };
        let Ok(decoded_wire) = serde_json::from_str::<PlatformDeclarationWire>(&json) else {
            return Err(TestCaseError::fail("failed to deserialize PlatformDeclarationWire"));
        };
        prop_assert_eq!(decoded_wire.to_declaration(), Ok(decl));

        let mut corrupt = wire;
        corrupt.identity_hex = bad_hex;
        prop_assert!(matches!(
            corrupt.to_declaration(),
            Err(PreflightManifestError::InvalidField {
                field: "platform_declaration.identity_hex",
                ..
            })
        ), "expected Err(PreflightManifestError::InvalidField)");

        let bad_json = json.replacen('{', "{\"rogue_field\":true,", 1);
        prop_assert!(serde_json::from_str::<PlatformDeclarationWire>(&bad_json).is_err());
    }

    /// `CapOfferSetWire` and `LeasePolicyTable` round-trip losslessly through
    /// JSON and enforce `#[serde(deny_unknown_fields)]`.
    #[test]
    fn prop_offer_set_wire_and_lease_policy_table_json_deny_unknown_fields(
        caps in prop::collection::btree_map(
            "[a-z][a-z0-9_.]{1,12}",
            prop::collection::btree_map("[a-z][a-z0-9_]{0,8}", arb_param_val(), 0..=3),
            0..=5,
        ),
    ) {
        let set = CapOfferSet { caps };
        let wire = CapOfferSetWire::from_offer_set(&set);
        let Ok(json) = serde_json::to_string(&wire) else {
            return Err(TestCaseError::fail("failed to serialize CapOfferSetWire"));
        };
        let Ok(decoded) = serde_json::from_str::<CapOfferSetWire>(&json) else {
            return Err(TestCaseError::fail("failed to deserialize CapOfferSetWire"));
        };
        prop_assert_eq!(decoded.to_offer_set(), set);

        let bad_offer_json = json.replacen('{', "{\"unexpected\":1,", 1);
        prop_assert!(serde_json::from_str::<CapOfferSetWire>(&bad_offer_json).is_err());

        let table = LeasePolicyTable::default_policy();
        let Ok(table_json) = serde_json::to_string(&table) else {
            return Err(TestCaseError::fail("failed to serialize LeasePolicyTable"));
        };
        let Ok(decoded_table) = serde_json::from_str::<LeasePolicyTable>(&table_json) else {
            return Err(TestCaseError::fail("failed to deserialize LeasePolicyTable"));
        };
        prop_assert_eq!(decoded_table, table);

        let bad_table_json = table_json.replacen('{', "{\"unknown_domain\":{},", 1);
        prop_assert!(serde_json::from_str::<LeasePolicyTable>(&bad_table_json).is_err());
    }
}
