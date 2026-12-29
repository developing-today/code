//! Cross-module property-based tests for `quota_cap::token` and `cap_profile`
//! (`Refs #4403`, `Refs #25105`).
//!
//! Verifies delimiter-guarded sub-scope narrowing, signed `QuotaCapToken`
//! canonical CBOR round-trip and monotonic attenuation under `verify_chain`,
//! `AccountQuotas` ceiling preservation, `TypedCapProfile` round-trip and
//! subset/diff algebra, and joint attenuation monotonicity.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::account_quota::AccountQuotas;
use id_caps::cap_expr::{CAP_EXPR_SCHEMA_VERSION, CapExpr, CapRequirementsDoc, OptionalClause};
use id_caps::cap_profile::{CapName, CapProfileError, TypedCapProfile};
use id_caps::quota_cap::{
    MAX_QUOTA_CHAIN_DEPTH, QUOTA_CAP_VERSION, QuotaCapToken, is_valid_subscope, verify_chain,
};
use id_caps::quota_cap::{QuotaCapError, ResourceVector};
use id_caps::world_caps::PROVIDER_REGISTRY;
use id_core::jini_lease::{
    LEASE_WIRE_VERSION, LeaseDomain, LeaseFence, LeaseGrant, LeaseId, LeaseToken, LocalLeaseWindow,
};
use proptest::prelude::*;

fn valid_registry_caps() -> Vec<&'static str> {
    PROVIDER_REGISTRY
        .entries()
        .iter()
        .map(|entry| entry.name)
        .filter(|name| *name != "RegistryProbe")
        .collect()
}

fn signing_key(seed: u8) -> SigningKey {
    // Avoid zero-only edge if desired; any 32-byte seed yields a valid Ed25519 key.
    SigningKey::from_bytes(&[seed.wrapping_add(1); 32])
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

fn nonzero_vec6(
    compute_fuel: u64,
    memory_bytes: u64,
    storage_bytes: u64,
    ingress_bandwidth_bps: u64,
    egress_bandwidth_bps: u64,
    concurrent_slots: u64,
) -> ResourceVector {
    ResourceVector {
        compute_fuel: compute_fuel.max(1),
        memory_bytes: memory_bytes.max(1),
        storage_bytes: storage_bytes.max(1),
        ingress_bandwidth_bps: ingress_bandwidth_bps.max(1),
        egress_bandwidth_bps: egress_bandwidth_bps.max(1),
        concurrent_slots: concurrent_slots.max(1),
    }
}

proptest! {
    #[test]
    fn subscope_delimiter_guard_blocks_prefix_collisions(
        parent in "[a-z][a-z0-9-]{0,16}",
        suffix in "[a-z0-9_-]{1,12}",
        use_colon in any::<bool>(),
    ) {
        prop_assert!(is_valid_subscope(&parent, &parent));
        prop_assert!(!is_valid_subscope("", &parent));
        prop_assert!(!is_valid_subscope(&parent, ""));

        let delim = if use_colon { ':' } else { '/' };
        let child = format!("{parent}{delim}{suffix}");
        prop_assert!(is_valid_subscope(&parent, &child));

        // Trailing delimiter with empty suffix must be rejected.
        let trailing = format!("{parent}{delim}");
        prop_assert!(!is_valid_subscope(&parent, &trailing));

        // Prefix collision without delimiter boundary must be rejected.
        let collision = format!("{parent}x{suffix}");
        prop_assert!(!is_valid_subscope(&parent, &collision));
    }

    #[test]
    fn quota_token_cbor_roundtrip_attenuation_and_effective_deadline(
        seed_base in 1u8..200u8,
        lease_ttl in 2_000u64..100_000u64,
        root_ttl_frac in 1u64..=10u64,
        child_ttl_frac in 1u64..=10u64,
        fuel in 10u64..100_000u64,
        mem in 10u64..100_000u64,
        storage in 10u64..100_000u64,
        ingress in 10u64..100_000u64,
        egress in 10u64..100_000u64,
        slots in 1u64..64u64,
        epoch in 1u64..100u64,
    ) {
        let grantor = signing_key(seed_base);
        let root_issuer = signing_key(seed_base.wrapping_add(1));
        let root_holder = signing_key(seed_base.wrapping_add(2));
        let child_holder = signing_key(seed_base.wrapping_add(3));

        let grantor_pk = grantor.verifying_key().to_bytes();
        let root_issuer_pk = root_issuer.verifying_key().to_bytes();
        let root_holder_pk = root_holder.verifying_key().to_bytes();
        let child_holder_pk = child_holder.verifying_key().to_bytes();

        let lease_opt = mint_lease(&grantor, root_holder_pk, lease_ttl, epoch, u64::from(seed_base));
        prop_assert!(lease_opt.is_some());
        let Some(lease) = lease_opt else { return Ok(()); };

        let root_ttl = (lease_ttl * root_ttl_frac / 10).max(2);
        let child_ttl = (root_ttl * child_ttl_frac / 10).max(1).min(root_ttl);
        let root_limits = nonzero_vec6(fuel, mem, storage, ingress, egress, slots);
        let child_limits = nonzero_vec6(
            fuel / 2,
            mem / 2,
            storage / 2,
            ingress / 2,
            egress / 2,
            (slots / 2).max(1),
        );

        let root_res = QuotaCapToken::issue_root(
            format!("tok-root-{seed_base}"),
            "tenant-a",
            root_limits,
            &lease,
            &grantor_pk,
            root_ttl,
            &root_issuer,
            root_holder_pk,
        );
        prop_assert!(root_res.is_ok());
        let Ok(root) = root_res else { return Ok(()); };
        prop_assert_eq!(root.version, QUOTA_CAP_VERSION);
        prop_assert_eq!(root.chain_depth, 0);
        prop_assert!(root.parent_digest.is_none());
        prop_assert!(root.verify_self().is_ok());

        // Canonical CBOR round-trip & digest determinism.
        let encoded_res = root.encode_canonical_cbor();
        prop_assert!(encoded_res.is_ok());
        let Ok(encoded) = encoded_res else { return Ok(()); };
        let decoded_res = QuotaCapToken::decode_canonical_cbor(&encoded);
        prop_assert!(decoded_res.is_ok());
        let Ok(decoded) = decoded_res else { return Ok(()); };
        prop_assert_eq!(&decoded, &root);
        prop_assert_eq!(decoded.digest(), root.digest());

        // Monotonic attenuation.
        let child_res = root.attenuate(
            format!("tok-child-{seed_base}"),
            "tenant-a/world-1",
            child_limits,
            child_ttl,
            &root_holder,
            child_holder_pk,
        );
        prop_assert!(child_res.is_ok());
        let Ok(child) = child_res else { return Ok(()); };
        prop_assert_eq!(child.chain_depth, 1);
        prop_assert!(child.chain_depth <= MAX_QUOTA_CHAIN_DEPTH);
        prop_assert_eq!(child.parent_digest, root.digest().ok());

        // Chain verification before effective leaf deadline succeeds; at deadline fails.
        let granted_at = 1_000u64;
        let win_res = LocalLeaseWindow::new(granted_at, lease_ttl);
        prop_assert!(win_res.is_ok());
        let Ok(win) = win_res else { return Ok(()); };
        let fence = LeaseFence::new(epoch);
        let chain = [root.clone(), child.clone()];

        let eff_deadline = granted_at.saturating_add(child_ttl);
        let ok_now = eff_deadline.saturating_sub(1);
        let verified = verify_chain(
            &chain,
            &root_issuer_pk,
            &lease,
            &grantor_pk,
            &win,
            &fence,
            |_| false,
            ok_now,
        );
        prop_assert!(verified.is_ok());

        let expired = verify_chain(
            &chain,
            &root_issuer_pk,
            &lease,
            &grantor_pk,
            &win,
            &fence,
            |_| false,
            eff_deadline,
        );
        prop_assert!(expired.is_err());

        // Revocation fails closed.
        let revoked = verify_chain(
            &chain,
            &root_issuer_pk,
            &lease,
            &grantor_pk,
            &win,
            &fence,
            |_| true,
            ok_now,
        );
        prop_assert!(matches!(revoked, Err(QuotaCapError::LeaseRevoked { .. })), "expected LeaseRevoked");

        // AccountQuotas monotonicity: if root fits, attenuated child also fits.
        let quotas = AccountQuotas {
            max_worlds: u32::try_from(root_limits.concurrent_slots).unwrap_or(u32::MAX),
            max_storage_bytes: root_limits.storage_bytes,
            max_fuel_per_second: root_limits.compute_fuel,
        };
        prop_assert!(root.fits_account_quotas(&quotas));
        prop_assert!(child.fits_account_quotas(&quotas));
    }

    #[test]
    fn typed_cap_profile_roundtrip_subset_algebra_and_rejections(
        req_picks in prop::collection::vec(0usize..64, 1..6),
        opt_picks in prop::collection::vec(0usize..64, 0..4),
        unknown_suffix in "[a-z0-9_]{1,10}",
    ) {
        let caps = valid_registry_caps();
        prop_assume!(!caps.is_empty());

        let req_atoms: Vec<CapExpr> = req_picks
            .iter()
            .map(|&idx| CapExpr::atom(caps[idx % caps.len()]))
            .collect();
        let opt_clauses: Vec<OptionalClause> = opt_picks
            .iter()
            .enumerate()
            .map(|(i, &idx)| OptionalClause {
                id: format!("opt_{i}"),
                expr: CapExpr::atom(caps[idx % caps.len()]),
                degrade_note: Some(format!("degrade {i}")),
            })
            .collect();

        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::AllOf(req_atoms),
            optional: opt_clauses,
        };

        let profile_res = TypedCapProfile::from_doc(&doc);
        prop_assert!(profile_res.is_ok());
        let Ok(profile) = profile_res else { return Ok(()); };
        prop_assert_eq!(profile.to_doc(), doc.clone());
        prop_assert_eq!(profile.has_optional(), !profile.optional.is_empty());

        let union: BTreeSet<CapName> = profile
            .required_names()
            .union(&profile.optional_names())
            .copied()
            .collect();
        prop_assert_eq!(profile.names(), union);
        for name in profile.names() {
            prop_assert!(profile.contains(name));
        }

        // Narrowed profile (required-only) is a subset of full profile.
        let narrowed_doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: doc.required.clone(),
            optional: Vec::new(),
        };
        let narrowed_res = TypedCapProfile::from_doc(&narrowed_doc);
        prop_assert!(narrowed_res.is_ok());
        let Ok(narrowed) = narrowed_res else { return Ok(()); };
        prop_assert!(narrowed.is_subset_of(&profile));
        prop_assert!(narrowed.names_not_in(&profile).is_empty());
        prop_assert!(narrowed.required_names_not_in(&profile).is_empty());
        prop_assert!(profile.required_names_not_in(&narrowed).is_subset(&profile.names_not_in(&narrowed)));

        // Reject test-only probe and unknown capability names.
        prop_assert_eq!(
            CapName::parse("RegistryProbe"),
            Err(CapProfileError::TestOnlyCapability)
        );
        let bad_name = format!("bogus.cap.{unknown_suffix}");
        prop_assert_eq!(
            CapName::parse(&bad_name),
            Err(CapProfileError::UnknownCapability { name: bad_name })
        );
    }

    #[test]
    fn widening_quota_or_ttl_is_always_rejected_on_attenuate(
        seed in 1u8..180u8,
        base_val in 10u64..10_000u64,
        widen_by in 1u64..100u64,
    ) {
        let grantor = signing_key(seed);
        let issuer = signing_key(seed.wrapping_add(1));
        let holder = signing_key(seed.wrapping_add(2));
        let child_holder = signing_key(seed.wrapping_add(3));
        let grantor_pk = grantor.verifying_key().to_bytes();
        let holder_pk = holder.verifying_key().to_bytes();
        let child_holder_pk = child_holder.verifying_key().to_bytes();

        let lease_opt = mint_lease(&grantor, holder_pk, 60_000, 1, u64::from(seed));
        prop_assert!(lease_opt.is_some());
        let Some(lease) = lease_opt else { return Ok(()); };

        let root_limits = nonzero_vec6(base_val, base_val, base_val, base_val, base_val, 4);
        let root_res = QuotaCapToken::issue_root(
            "tok-root",
            "tenant-b",
            root_limits,
            &lease,
            &grantor_pk,
            30_000,
            &issuer,
            holder_pk,
        );
        prop_assert!(root_res.is_ok());
        let Ok(root) = root_res else { return Ok(()); };

        // Limit widening rejected.
        let wider_limits = ResourceVector {
            compute_fuel: base_val.saturating_add(widen_by),
            ..root_limits
        };
        let wide_res = root.attenuate(
            "tok-wide",
            "tenant-b/sub",
            wider_limits,
            15_000,
            &holder,
            child_holder_pk,
        );
        prop_assert!(matches!(wide_res, Err(QuotaCapError::LimitWidening { .. })), "expected LimitWidening");

        // TTL widening rejected.
        let ttl_res = root.attenuate(
            "tok-ttl",
            "tenant-b/sub",
            root_limits,
            30_000u64.saturating_add(widen_by),
            &holder,
            child_holder_pk,
        );
        prop_assert!(matches!(ttl_res, Err(QuotaCapError::TtlWidening { .. })), "expected TtlWidening");
    }
}
