//! Property-based tests for `world_facts`, `lock_diff`, and `http_fetch_url`.
//!
//! Covers `SignedWorldFacts` canonical byte round-trips, signature verification,
//! epoch monotonicity, and platform-subset checks; `diff_locks` / `assess_effect`
//! symmetry and narrowing/widening classification; and `http_fetch_url` host
//! normalization, port matching, and credential/wildcard rejection.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_caps::admission_lock::{AdmissionFacts, DomainLocks, LockExpr, Verb};
use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::http_fetch_url::{
    HttpFetchSource, http_fetch_entry_admits, http_fetch_source_admits, normalize_http_fetch_host,
    validate_http_fetch_entry, validate_http_fetch_url,
};
use id_caps::lock_diff::{LockChange, LockEffect, assess_effect, diff_locks, lock_or_pass};
use id_caps::platform_declaration::{
    PLATFORM_FORMAT_VERSION, PlatformDeclaration, RESERVED_EXTENSIONS,
};
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts, WorldFactsRefusal,
};
use proptest::prelude::*;

fn arb_persistence_policy() -> impl Strategy<Value = PersistencePolicy> {
    prop_oneof![
        Just(PersistencePolicy::Ephemeral),
        Just(PersistencePolicy::LocalDurable),
        Just(PersistencePolicy::ReplicatedDurable),
    ]
}

proptest! {
    #[test]
    fn world_facts_sign_round_trip_and_epoch_validation(
        op_seed in any::<[u8; 32]>(),
        plat_seed in any::<[u8; 32]>(),
        world in "[a-z][a-z0-9_-]{1,16}",
        ruleset in "[a-z][a-z0-9_-]{1,16}",
        epoch in 1u64..1_000_000u64,
        issued_at in 1u64..1_000_000u64,
        ttl in 1u64..100_000u64,
        policy in arb_persistence_policy(),
    ) {
        let op_key = SigningKey::from_bytes(&op_seed);
        let plat_key = SigningKey::from_bytes(&plat_seed);

        // Policy wire name round-trip.
        prop_assert_eq!(PersistencePolicy::from_name(policy.name()), Some(policy));
        prop_assert_eq!(PersistencePolicy::from_name("unknown-policy"), None);

        let platform = PlatformDeclaration {
            format_version: PLATFORM_FORMAT_VERSION,
            platform: "test-platform".to_owned(),
            identity: ProviderIdentity::from_verifying_key(&plat_key.verifying_key()),
            epoch: 1,
            version: ContractVersion { major: 1, minor: 0 },
            issued_at,
            expires_at: None,
            components: vec!["gateway".to_owned()],
            offered_capabilities: vec!["kv.get".to_owned(), "kv.set".to_owned()],
            reserved_extensions: RESERVED_EXTENSIONS.iter().map(|s| (*s).to_owned()).collect(),
        };

        let facts = WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world,
            operator: ProviderIdentity::from_verifying_key(&op_key.verifying_key()),
            epoch,
            ruleset,
            exercised_capabilities: vec!["kv.get".to_owned()],
            persistence_policy: policy,
            platform_digest: platform.digest(),
            issued_at,
            expires_at: Some(issued_at + ttl),
        };

        // Canonical bytes and signed wire bytes round-trip cleanly.
        let canon = facts.canonical_bytes();
        prop_assert_eq!(WorldFacts::from_canonical_bytes(&canon), Ok(facts.clone()));
        prop_assert_eq!(facts.digest().len(), 64);

        let signed = SignedWorldFacts::sign(facts, &op_key);
        let wire = signed.to_bytes();
        let decoded = SignedWorldFacts::from_bytes(&wire).unwrap();
        prop_assert_eq!(decoded.clone(), signed);
        prop_assert_eq!(decoded.verify_and_validate(&platform, Some(epoch - 1)), Ok(()));

        // Non-forward epoch is refused.
        prop_assert_eq!(
            decoded.verify_and_validate(&platform, Some(epoch)),
            Err(WorldFactsRefusal::EpochNotForward {
                previous: epoch,
                offered: epoch,
            })
        );

        // Tampering with signature byte fails verification.
        let mut tampered = decoded;
        tampered.signature[0] ^= 0x01;
        prop_assert_eq!(tampered.verify_signature(), Err(WorldFactsRefusal::BadSignature));
    }

    #[test]
    fn lock_diff_and_effect_classification_invariants(
        role_name in "[a-z]{3,12}",
        tag_name in "[a-z]{3,12}",
        agent_key in any::<[u8; 32]>(),
    ) {
        let mut empty: DomainLocks = BTreeMap::new();
        let mut with_role: DomainLocks = BTreeMap::new();
        with_role.insert(Verb::Speak, LockExpr::Role(role_name.clone()));

        let mut with_tag: DomainLocks = BTreeMap::new();
        with_tag.insert(Verb::Speak, LockExpr::Tag(tag_name.clone()));

        // Identical sets produce empty diff and Neutral effect.
        prop_assert!(diff_locks(&with_role, &with_role).is_empty());
        prop_assert_eq!(lock_or_pass(&empty, Verb::Speak), LockExpr::Const(true));

        // Adding a lock reports Added; removing reports Removed.
        let added = diff_locks(&empty, &with_role);
        prop_assert_eq!(added.len(), 1);
        prop_assert_eq!(added[0].verb(), Verb::Speak);
        prop_assert!(matches!(added[0], LockChange::Added { verb: Verb::Speak, nodes: 1, depth: 1 }), "expected Added");

        let removed = diff_locks(&with_role, &empty);
        prop_assert_eq!(removed.len(), 1);
        prop_assert!(matches!(removed[0], LockChange::Removed { verb: Verb::Speak, nodes: 1, depth: 1 }), "expected Removed");

        // Probe with neither role nor tag fails the new lock -> adding narrows, removing widens.
        let mut role_only = AdmissionFacts {
            agent: agent_key,
            keys: BTreeSet::new(),
            roles: BTreeSet::from([role_name]),
            tags: BTreeSet::new(),
            members: BTreeSet::new(),
            scopes: None,
        };
        let tag_only = AdmissionFacts {
            agent: agent_key,
            keys: BTreeSet::new(),
            roles: BTreeSet::new(),
            tags: BTreeSet::from([tag_name]),
            members: BTreeSet::new(),
            scopes: None,
        };
        prop_assert_eq!(
            assess_effect(&empty, &with_role, Verb::Speak, std::slice::from_ref(&tag_only)),
            LockEffect::Narrows
        );
        prop_assert_eq!(
            assess_effect(&with_role, &empty, Verb::Speak, std::slice::from_ref(&tag_only)),
            LockEffect::Widens
        );
        prop_assert_eq!(
            assess_effect(&with_role, &with_tag, Verb::Speak, &[role_only.clone(), tag_only]),
            LockEffect::Mixed
        );

        // Self-diff is always Neutral.
        role_only.roles.clear();
        empty.clear();
        prop_assert_eq!(
            assess_effect(&with_role, &with_role, Verb::Speak, &[role_only]),
            LockEffect::Neutral
        );
    }

    #[test]
    fn http_fetch_url_normalization_and_port_admission(
        label in "[a-z][a-z0-9]{1,12}",
        port in 1024u16..=65000u16,
    ) {
        let upper_host = format!("{}.EXAMPLE.COM.", label.to_ascii_uppercase());
        let expected_host = format!("{label}.example.com");
        prop_assert_eq!(normalize_http_fetch_host(&upper_host), expected_host.clone());

        let canonical = validate_http_fetch_entry(&upper_host).unwrap();
        prop_assert_eq!(&canonical, &expected_host);

        // Bare host admits default scheme ports (443 for https, 80 for http) but NOT custom ports.
        let https_default = format!("https://{expected_host}/api");
        let https_custom = format!("https://{expected_host}:{port}/api");
        prop_assert_eq!(validate_http_fetch_url(&https_default).unwrap(), expected_host.clone());
        prop_assert!(http_fetch_entry_admits(&canonical, &https_default));
        prop_assert!(!http_fetch_entry_admits(&canonical, &https_custom));

        // Explicit host:port entry admits that port and refuses default port.
        let with_port = validate_http_fetch_entry(&format!("{expected_host}:{port}")).unwrap();
        let src = HttpFetchSource {
            entry: with_port.clone(),
            capture_lifetime_ms: Some(5_000),
        };
        prop_assert!(http_fetch_source_admits(&src, &https_custom));
        prop_assert!(!http_fetch_entry_admits(&with_port, &https_default));

        // Wildcards, schemes in entries, credentials in URLs, and non-HTTP schemes are refused.
        prop_assert!(validate_http_fetch_entry(&format!("*.{expected_host}")).is_err(), "condition must hold");
        prop_assert!(validate_http_fetch_entry(&https_default).is_err());
        prop_assert!(validate_http_fetch_url(&format!("https://user:pass@{expected_host}/")).is_err(), "condition must hold");
        prop_assert!(validate_http_fetch_url(&format!("ftp://{expected_host}/file")).is_err(), "condition must hold");
    }
}
