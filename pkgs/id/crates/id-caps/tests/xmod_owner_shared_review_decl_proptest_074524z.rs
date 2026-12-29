//! Cross-module property-based tests for `owner_review`, `shared_review`, and
//! `declaration` (`20261224-074524z`).
//!
//! Verifies:
//! - `owner_review::short_key` deterministic lowercase hex prefixing.
//! - `ReviewQueue` and `SharedEditQueue` fail-closed `NotPending` behavior on
//!   unknown request IDs and empty `expire` sweeps.
//! - `ContractVersion::compatible_with` equivalence-relation laws (reflexive,
//!   symmetric, transitive iff `major` matches).
//! - `host_attested_identity` determinism, 64-char hex encoding, and
//!   `DeclarationRegistry::load_static_catalog` ceiling agreement with
//!   `PROVIDER_REGISTRY`.

use id_caps::declaration::{
    ContractVersion, DeclarationRegistry, ProviderIdentity, host_attested_identity,
};
use id_caps::owner_review::{ReviewError, ReviewQueue, short_key};
use id_caps::shared_review::{DecideError, SharedEditQueue, requesting_agents};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_short_key_is_deterministic_and_hex(key in any::<[u8; 32]>()) {
        let a = short_key(&key);
        let b = short_key(&key);
        prop_assert_eq!(&a, &b);
        prop_assert!(!a.is_empty());
        prop_assert!(a.bytes().all(|byte| byte.is_ascii_hexdigit()));
    }

    #[test]
    fn prop_review_and_shared_queues_fail_closed_on_unknown_ids(
        ttl_secs in 0u64..=86_400u64,
        request_id in any::<u64>(),
        now in any::<u64>(),
        approver in "[a-z]{1,12}",
    ) {
        let mut owner_q = ReviewQueue::new(ttl_secs);
        prop_assert!(owner_q.pending().is_empty());
        prop_assert!(owner_q.resolutions().is_empty());
        prop_assert_eq!(owner_q.request(request_id), None);
        prop_assert!(owner_q.expire(now).is_empty());
        prop_assert_eq!(
            owner_q.deny(request_id, &approver, now),
            Err(ReviewError::NotPending { request_id })
        );

        let mut shared_q = SharedEditQueue::new(ttl_secs);
        prop_assert!(shared_q.pending().is_empty());
        prop_assert!(shared_q.resolutions().is_empty());
        prop_assert!(shared_q.expire(now).is_empty());
        prop_assert_eq!(
            shared_q.deny(request_id, &approver, now),
            Err(DecideError::NotPending)
        );
        prop_assert!(requesting_agents(shared_q.resolutions()).is_empty());
    }

    #[test]
    fn prop_contract_version_compatibility_is_equivalence_relation(
        a_maj in 0u32..=8u32,
        a_min in 0u32..=100u32,
        b_maj in 0u32..=8u32,
        b_min in 0u32..=100u32,
        c_maj in 0u32..=8u32,
        c_min in 0u32..=100u32,
    ) {
        let a = ContractVersion { major: a_maj, minor: a_min };
        let b = ContractVersion { major: b_maj, minor: b_min };
        let c = ContractVersion { major: c_maj, minor: c_min };

        prop_assert!(a.compatible_with(&a));
        prop_assert_eq!(a.compatible_with(&b), b.compatible_with(&a));
        prop_assert_eq!(a.compatible_with(&b), a_maj == b_maj);
        if a.compatible_with(&b) && b.compatible_with(&c) {
            prop_assert!(a.compatible_with(&c));
        }
    }

    #[test]
    fn prop_host_attested_identity_is_deterministic_and_distinct(
        name_a in "[a-z0-9._-]{1,24}",
        name_b in "[a-z0-9._-]{1,24}",
    ) {
        let id_a1 = host_attested_identity(&name_a);
        let id_a2 = host_attested_identity(&name_a);
        let id_b = host_attested_identity(&name_b);

        prop_assert_eq!(id_a1, id_a2);
        let hex = id_a1.to_hex();
        prop_assert_eq!(hex.len(), 64);
        prop_assert!(hex.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
        prop_assert_eq!(ProviderIdentity(id_a1.0).to_hex(), hex);
        if name_a != name_b {
            prop_assert_ne!(id_a1, id_b);
        }
    }
}

#[test]
fn declaration_registry_static_catalog_matches_provider_registry_ceiling() {
    let mut reg = DeclarationRegistry::new();
    let digests = reg.load_static_catalog(&PROVIDER_REGISTRY);
    assert!(!digests.is_empty());
    assert_eq!(
        reg.default_ceiling_names(),
        PROVIDER_REGISTRY.default_ceiling_names()
    );
}
