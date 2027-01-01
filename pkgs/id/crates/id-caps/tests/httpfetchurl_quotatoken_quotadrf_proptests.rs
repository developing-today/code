//! Property-based tests for `http_fetch_url`, `quota_cap::token`, and `quota_cap::drf`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_caps::http_fetch_url::{
    http_fetch_entry_admits, normalize_http_fetch_host, validate_http_fetch_entry,
    validate_http_fetch_url,
};
use id_caps::quota_cap::DrfScheduler;
use id_caps::quota_cap::{QuotaCapError, ResourceVector};
use id_caps::quota_cap::{QuotaCapToken, is_valid_subscope};
use id_core::jini_lease::{
    LEASE_WIRE_VERSION, LeaseDomain, LeaseFence, LeaseGrant, LeaseId, LeaseToken, LocalLeaseWindow,
};
use proptest::prelude::*;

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

proptest! {
    #[test]
    fn http_fetch_url_normalization_and_entry_matching(
        label in "[a-z][a-z0-9]{1,10}",
        tld in prop_oneof![Just("com"), Just("org"), Just("net")],
        path in "[a-z0-9]{1,8}",
    ) {
        let host = format!("{label}.{tld}");
        let upper = host.to_ascii_uppercase();
        prop_assert_eq!(normalize_http_fetch_host(&upper), host.clone());
        let entry = validate_http_fetch_entry(&upper);
        prop_assert_eq!(entry.ok(), Some(host.clone()));
        let url = format!("https://{host}/{path}");
        prop_assert!(validate_http_fetch_url(&url).is_ok());
        prop_assert!(http_fetch_entry_admits(&host, &url));
        // Current contract (#1062): http URLs validate too, and a bare
        // host entry admits the scheme-default port of either scheme.
        let plain = format!("http://{host}/{path}");
        prop_assert!(validate_http_fetch_url(&plain).is_ok());
        prop_assert!(http_fetch_entry_admits(&host, &plain));
    }

    #[test]
    fn quota_cap_subscope_and_token_cbor_round_trip(
        root_seed in 1_u8..=100,
        holder_seed in 101_u8..=200,
        child_seed in 201_u8..=250,
        ttl_ms in 10_000_u64..=60_000,
        child_ttl_ms in 1_000_u64..=10_000,
    ) {
        prop_assert!(is_valid_subscope("world:alpha", "world:alpha"));
        prop_assert!(is_valid_subscope("world:alpha", "world:alpha:room1"));
        prop_assert!(!is_valid_subscope("world:alpha", "world:alpha2"));

        let grantor = SigningKey::from_bytes(&[root_seed; 32]);
        let holder = SigningKey::from_bytes(&[holder_seed; 32]);
        let child_holder = SigningKey::from_bytes(&[child_seed; 32]);
        let grantor_pk = grantor.verifying_key().to_bytes();
        let holder_pk = holder.verifying_key().to_bytes();
        let child_pk = child_holder.verifying_key().to_bytes();

        let lease = mint_lease(&grantor, holder_pk, ttl_ms, 1, 1);
        prop_assert!(lease.is_some());
        if let Some(lease_tok) = lease {
            let root_limits = ResourceVector::from_array([100, 100, 100, 100, 100, 100]);
            let root = QuotaCapToken::issue_root(
                "tok-root",
                "world:alpha",
                root_limits,
                &lease_tok,
                &grantor_pk,
                ttl_ms,
                &grantor,
                holder_pk,
            );
            prop_assert!(root.is_ok());
            if let Ok(root_tok) = root {
                let encoded = root_tok.encode_canonical_cbor();
                prop_assert!(encoded.is_ok());
                if let Ok(bytes) = encoded {
                    prop_assert_eq!(QuotaCapToken::decode_canonical_cbor(&bytes), Ok(root_tok.clone()));
                }
                let child_limits = ResourceVector::from_array([50, 50, 50, 50, 50, 50]);
                let child = root_tok.attenuate(
                    "tok-child",
                    "world:alpha:room1",
                    child_limits,
                    child_ttl_ms.min(ttl_ms),
                    &holder,
                    child_pk,
                );
                prop_assert!(child.is_ok());
                // Widening TTL must fail closed
                let wide_ttl = root_tok.attenuate(
                    "tok-wide",
                    "world:alpha:room1",
                    child_limits,
                    ttl_ms + 1,
                    &holder,
                    child_pk,
                );
                prop_assert!(matches!(wide_ttl, Err(QuotaCapError::TtlWidening { .. })), "expected Err");
            }
        }
    }

    #[test]
    fn drf_scheduler_preserves_conservation_across_schedule_and_reclaim(
        cap in 20_u64..=100,
        demand in 1_u64..=10,
    ) {
        let pool = ResourceVector::from_array([cap, cap, cap, cap, cap, cap]);
        let sched_res = DrfScheduler::new(pool);
        prop_assert!(sched_res.is_ok());
        if let Ok(mut sched) = sched_res {
            let grantor = SigningKey::from_bytes(&[11_u8; 32]);
            let holder = SigningKey::from_bytes(&[22_u8; 32]);
            let grantor_pk = grantor.verifying_key().to_bytes();
            let holder_pk = holder.verifying_key().to_bytes();
            let lease = mint_lease(&grantor, holder_pk, 60_000, 1, 7);
            prop_assert!(lease.is_some());
            if let Some(lease_tok) = lease {
                let root = QuotaCapToken::issue_root(
                    "tok-drf",
                    "world:drf",
                    pool,
                    &lease_tok,
                    &grantor_pk,
                    60_000,
                    &grantor,
                    holder_pk,
                );
                prop_assert!(root.is_ok());
                if let Ok(root_tok) = root {
                    let window = LocalLeaseWindow::new(1_000, 60_000).unwrap();
                    let fence = LeaseFence::new(1);
                    let task_demand = ResourceVector::from_array([demand, demand, demand, demand, demand, demand]);
                    let reg = sched.register_tenant(
                        "tenant-a",
                        &[root_tok],
                        &grantor_pk,
                        &lease_tok,
                        &grantor_pk,
                        window,
                        fence,
                        task_demand,
                        1_000,
                    );
                    prop_assert_eq!(reg, Ok(()));
                    let grants = sched.schedule_round(1_000, 3);
                    prop_assert!(!grants.is_empty());
                    prop_assert!(sched.conservation_invariant_holds());
                    let reclaimed = sched.reclaim_expired(100_000);
                    prop_assert_eq!(reclaimed.len(), 1);
                    prop_assert!(sched.conservation_invariant_holds());
                    prop_assert_eq!(sched.pool_allocated(), ResourceVector::ZERO);
                }
            }
        }
    }
}
