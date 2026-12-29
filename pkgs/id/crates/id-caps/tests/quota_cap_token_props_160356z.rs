//! Property-based tests for `id_caps::quota_cap` signed token primitives,
//! canonical CBOR round-tripping, delimiter-guarded sub-scoping, monotonic
//! attenuation, and full chain verification (`quota_cap/token.rs`, Refs #20785, #4403).

use ed25519_dalek::SigningKey;
use id_caps::account_quota::AccountQuotas;
use id_caps::quota_cap::{
    MAX_QUOTA_CHAIN_DEPTH, QuotaCapError, QuotaCapToken, ResourceVector, is_valid_subscope,
    verify_chain,
};
use id_core::jini_lease::{
    LEASE_WIRE_VERSION, LeaseDomain, LeaseFence, LeaseGrant, LeaseId, LeaseToken, LocalLeaseWindow,
};
use proptest::prelude::*;

fn key_from_seed(seed: u8) -> SigningKey {
    let byte = if seed == 0 { 1 } else { seed };
    SigningKey::from_bytes(&[byte; 32])
}

fn arb_nonzero_limits() -> impl Strategy<Value = ResourceVector> {
    prop::array::uniform6(1u64..1_000_000u64).prop_map(ResourceVector::from_array)
}

fn arb_segment() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,12}"
}

fn mint_lease(
    grantor: &SigningKey,
    holder_pk: [u8; 32],
    ttl_ms: u64,
    epoch: u64,
    nonce: u64,
) -> Result<LeaseToken, TestCaseError> {
    let issuer_pk = grantor.verifying_key().to_bytes();
    let lease_id = LeaseId::derive_deterministic(&issuer_pk, LeaseDomain::Capability, "hub", nonce);
    let grant = LeaseGrant {
        version: LEASE_WIRE_VERSION,
        lease_id,
        domain: LeaseDomain::Capability,
        resource_id: "hub".to_owned(),
        scope_id: format!("tenant:{nonce}"),
        scope_digest: [u8::try_from((nonce % 250) + 1).unwrap_or(1); 32],
        issuer_pk,
        holder_pk,
        epoch,
        granted_ttl_ms: ttl_ms,
        renewable: true,
        max_renew_ttl_ms: ttl_ms,
        renewer_delegate_pk: None,
    };
    LeaseToken::sign(grant, grantor).map_err(|e| TestCaseError::fail(format!("lease sign: {e:?}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn is_valid_subscope_delimiter_guard_and_prefix_escape_rejection(
        parent in arb_segment(),
        child_seg in arb_segment(),
        extra_char in "[a-z0-9]",
    ) {
        prop_assert!(is_valid_subscope(&parent, &parent));
        prop_assert!(is_valid_subscope(&parent, &format!("{parent}/{child_seg}")), "subscope joined by '/' must be valid");
        prop_assert!(is_valid_subscope(&parent, &format!("{parent}:{child_seg}")), "subscope joined by ':' must be valid");

        // Prefix-collision escape without '/' or ':' delimiter must be refused.
        prop_assert!(!is_valid_subscope(&parent, &format!("{parent}{extra_char}")), "prefix extension without a delimiter must be refused");
        // Bare trailing delimiter with empty suffix must be refused.
        prop_assert!(!is_valid_subscope(&parent, &format!("{parent}/")), "bare trailing '/' delimiter must be refused");
        prop_assert!(!is_valid_subscope(&parent, &format!("{parent}:")), "bare trailing ':' delimiter must be refused");
        // Empty scopes are always refused.
        prop_assert!(!is_valid_subscope("", &parent));
        prop_assert!(!is_valid_subscope(&parent, ""));
        prop_assert!(!is_valid_subscope("", ""));
    }

    #[test]
    fn quota_cap_token_canonical_cbor_roundtrip_and_tamper_rejection(
        token_id in arb_segment(),
        scope in arb_segment(),
        limits in arb_nonzero_limits(),
        lease_ttl in 1_000u64..100_000u64,
        token_ttl_ratio in 1u64..=100u64,
        epoch in 1u64..1_000u64,
        nonce in 1u64..10_000u64,
        flip_idx in 0usize..64usize,
    ) {
        let grantor = key_from_seed(11);
        let issuer = key_from_seed(12);
        let holder = key_from_seed(13);
        let grantor_pk = grantor.verifying_key().to_bytes();
        let holder_pk = holder.verifying_key().to_bytes();
        let lease = mint_lease(&grantor, holder_pk, lease_ttl, epoch, nonce)?;
        let granted_ttl_ms = ((lease_ttl * token_ttl_ratio) / 100).max(1);

        let token = QuotaCapToken::issue_root(
            token_id,
            scope,
            limits,
            &lease,
            &grantor_pk,
            granted_ttl_ms,
            &issuer,
            holder_pk,
        )
        .map_err(|e| TestCaseError::fail(format!("issue_root: {e:?}")))?;

        prop_assert!(token.verify_self().is_ok());

        let cbor = token
            .encode_canonical_cbor()
            .map_err(|e| TestCaseError::fail(format!("encode: {e:?}")))?;
        let decoded = QuotaCapToken::decode_canonical_cbor(&cbor)
            .map_err(|e| TestCaseError::fail(format!("decode: {e:?}")))?;
        prop_assert_eq!(&decoded, &token);
        prop_assert_eq!(
            decoded.digest().map_err(|e| TestCaseError::fail(format!("{e:?}")))?,
            token.digest().map_err(|e| TestCaseError::fail(format!("{e:?}")))?
        );

        // Trailing bytes must fail canonical CBOR decoding.
        let mut with_trailing = cbor;
        with_trailing.push(0x00);
        prop_assert!(QuotaCapToken::decode_canonical_cbor(&with_trailing).is_err());

        // Single-byte signature tamper must fail verify_self.
        let mut tampered = token;
        tampered.signature[flip_idx] ^= 0x01;
        prop_assert!(matches!(
            tampered.verify_self(),
            Err(QuotaCapError::InvalidSignature { depth: 0 })
        ), "expected InvalidSignature at depth 0");
    }

    #[test]
    fn quota_cap_token_attenuation_monotonicity_and_chain_verification(
        root_scope in arb_segment(),
        child_seg in arb_segment(),
        parent_limits in arb_nonzero_limits(),
        lease_ttl in 2_000u64..100_000u64,
        anchor in 0u64..50_000u64,
        epoch in 1u64..500u64,
        nonce in 1u64..5_000u64,
    ) {
        let grantor = key_from_seed(21);
        let root_issuer = key_from_seed(22);
        let holder_a = key_from_seed(23);
        let holder_b = key_from_seed(24);
        let wrong_signer = key_from_seed(25);

        let grantor_pk = grantor.verifying_key().to_bytes();
        let root_pk = root_issuer.verifying_key().to_bytes();
        let holder_a_pk = holder_a.verifying_key().to_bytes();
        let holder_b_pk = holder_b.verifying_key().to_bytes();

        let lease = mint_lease(&grantor, holder_a_pk, lease_ttl, epoch, nonce)?;
        let root_ttl = lease_ttl;
        let child_ttl = (root_ttl / 2).max(1);

        let root = QuotaCapToken::issue_root(
            "tok-root",
            root_scope.clone(),
            parent_limits,
            &lease,
            &grantor_pk,
            root_ttl,
            &root_issuer,
            holder_a_pk,
        )
        .map_err(|e| TestCaseError::fail(format!("issue_root: {e:?}")))?;

        // Signer mismatch must fail at attenuation time.
        let child_limits = ResourceVector {
            compute_fuel: (parent_limits.compute_fuel / 2).max(1),
            memory_bytes: (parent_limits.memory_bytes / 2).max(1),
            storage_bytes: (parent_limits.storage_bytes / 2).max(1),
            ingress_bandwidth_bps: (parent_limits.ingress_bandwidth_bps / 2).max(1),
            egress_bandwidth_bps: (parent_limits.egress_bandwidth_bps / 2).max(1),
            concurrent_slots: (parent_limits.concurrent_slots / 2).max(1),
        };
        let child_scope = format!("{root_scope}/{child_seg}");

        prop_assert!(matches!(
            root.attenuate("tok-bad", &child_scope, child_limits, child_ttl, &wrong_signer, holder_b_pk),
            Err(QuotaCapError::SignerNotParentHolder)
        ), "expected SignerNotParentHolder");

        // Scope widening must fail at attenuation time.
        prop_assert!(matches!(
            root.attenuate("tok-wide", format!("{root_scope}x"), child_limits, child_ttl, &holder_a, holder_b_pk),
            Err(QuotaCapError::ScopeWidening { .. })
        ), "expected ScopeWidening");

        // TTL widening must fail at attenuation time.
        if root_ttl < u64::MAX {
            prop_assert!(matches!(
                root.attenuate("tok-ttl", &child_scope, child_limits, root_ttl + 1, &holder_a, holder_b_pk),
                Err(QuotaCapError::TtlWidening { .. })
            ), "expected TtlWidening");
        }

        // Valid monotonic attenuation.
        let child = root
            .attenuate("tok-child", &child_scope, child_limits, child_ttl, &holder_a, holder_b_pk)
            .map_err(|e| TestCaseError::fail(format!("attenuate: {e:?}")))?;
        prop_assert_eq!(child.chain_depth, 1);
        prop_assert!(child.chain_depth <= MAX_QUOTA_CHAIN_DEPTH);

        let window = LocalLeaseWindow::new(anchor, lease_ttl)
            .map_err(|e| TestCaseError::fail(format!("window: {e:?}")))?;
        let fence = LeaseFence::new(epoch);
        let chain = [root, child];

        // Valid strictly before effective leaf deadline (anchor + child_ttl).
        let effective_deadline = window
            .deadline_mono_ms()
            .min(anchor.saturating_add(child_ttl));
        if effective_deadline > anchor {
            let valid_now = effective_deadline - 1;
            let leaf = verify_chain(
                &chain,
                &root_pk,
                &lease,
                &grantor_pk,
                &window,
                &fence,
                |_| false,
                valid_now,
            )
            .map_err(|e| TestCaseError::fail(format!("verify_chain valid: {e:?}")))?;
            prop_assert_eq!(leaf.chain_depth, 1);
        }

        // Expired at exact effective leaf deadline.
        prop_assert!(matches!(
            verify_chain(
                &chain,
                &root_pk,
                &lease,
                &grantor_pk,
                &window,
                &fence,
                |_| false,
                effective_deadline,
            ),
            Err(QuotaCapError::LeaseExpired { .. })
        ), "expected LeaseExpired at the effective deadline");

        // Clock before window anchor fails closed.
        if anchor > 0 {
            prop_assert!(matches!(
                verify_chain(
                    &chain,
                    &root_pk,
                    &lease,
                    &grantor_pk,
                    &window,
                    &fence,
                    |_| false,
                    anchor - 1,
                ),
                Err(QuotaCapError::ClockBeforeWindowAnchor { .. })
            ), "expected ClockBeforeWindowAnchor");
        }

        // Revocation fails closed.
        prop_assert!(matches!(
            verify_chain(
                &chain,
                &root_pk,
                &lease,
                &grantor_pk,
                &window,
                &fence,
                |_| true,
                anchor,
            ),
            Err(QuotaCapError::LeaseRevoked { .. })
        ), "expected LeaseRevoked");

        // Stale epoch fence fails closed.
        let advanced_fence = LeaseFence::new(epoch.saturating_add(1));
        prop_assert!(matches!(
            verify_chain(
                &chain,
                &root_pk,
                &lease,
                &grantor_pk,
                &window,
                &advanced_fence,
                |_| false,
                anchor,
            ),
            Err(QuotaCapError::StaleLeaseEpoch { .. })
        ), "expected StaleLeaseEpoch");
    }

    #[test]
    fn quota_cap_token_account_quota_bridge_consistency(
        limits in arb_nonzero_limits(),
        max_fuel in 0u64..1_000_000u64,
        max_storage in 0u64..1_000_000u64,
        max_worlds in 0u32..500_000u32,
    ) {
        let grantor = key_from_seed(31);
        let issuer = key_from_seed(32);
        let holder = key_from_seed(33);
        let grantor_pk = grantor.verifying_key().to_bytes();
        let holder_pk = holder.verifying_key().to_bytes();
        let lease = mint_lease(&grantor, holder_pk, 5_000, 1, 1)?;

        let token = QuotaCapToken::issue_root(
            "tok-bridge",
            "tenant-a",
            limits,
            &lease,
            &grantor_pk,
            5_000,
            &issuer,
            holder_pk,
        )
        .map_err(|e| TestCaseError::fail(format!("issue_root: {e:?}")))?;

        let mut quotas = AccountQuotas::default();
        quotas.max_fuel_per_second = max_fuel;
        quotas.max_storage_bytes = max_storage;
        quotas.max_worlds = max_worlds;

        let expected = limits.compute_fuel <= quotas.max_fuel_per_second
            && limits.storage_bytes <= quotas.max_storage_bytes
            && limits.concurrent_slots <= u64::from(quotas.max_worlds);
        prop_assert_eq!(token.fits_account_quotas(&quotas), expected);
    }
}
