//! Cross-module Phase 6 property-based tests spanning `setup_custody`,
//! `setup_journal`, and `use_count_bounds` (#4405).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use proptest::prelude::*;
use tempfile::tempdir;

use id_store::setup_journal::{DirGenesisPublisher, GENESIS_RECORD_EXTENSION};
use id_store::use_count_bounds::{
    CapabilityGrant, HostUseEnforcer, LocalUsePolicy, UseDecision,
};

#[cfg(unix)]
use ed25519_dalek::SigningKey;
#[cfg(unix)]
use id_core::setup_ceremony::KeyCustody;
#[cfg(unix)]
use id_store::setup_custody::FileKeyCustody;

proptest! {
    #[test]
    fn dir_genesis_publisher_record_paths_are_deterministic_and_injective(
        id_a in any::<[u8; 32]>(),
        id_b in any::<[u8; 32]>(),
    ) {
        prop_assert_eq!(GENESIS_RECORD_EXTENSION, "genesis");
        let dir = tempdir().unwrap();
        let publisher = DirGenesisPublisher::new(dir.path());
        prop_assert_eq!(publisher.dir(), dir.path());

        let path_a = publisher.record_path(&id_a);
        let path_b = publisher.record_path(&id_b);

        prop_assert_eq!(path_a.parent(), Some(dir.path()));
        prop_assert_eq!(
            path_a.extension().and_then(|s| s.to_str()),
            Some(GENESIS_RECORD_EXTENSION)
        );
        prop_assert_eq!(path_a == path_b, id_a == id_b);
    }

    #[test]
    fn host_use_enforcer_finite_limit_and_serde_roundtrip(
        grant_id in "[a-z0-9\\-]{1,24}",
        capability in "[a-z0-9._]{1,24}",
        holder in "[a-z0-9_]{1,24}",
        limit in 0u64..=32u64,
        extra_attempts in 1usize..=8usize,
    ) {
        let grant = CapabilityGrant::new(grant_id.clone(), capability, holder);
        let mut enforcer = HostUseEnforcer::new(&grant, LocalUsePolicy::limited(limit));
        prop_assert_eq!(enforcer.grant_id.as_str(), grant_id.as_str());
        prop_assert_eq!(enforcer.used, 0);

        for step in 1..=limit {
            prop_assert!(enforcer.would_admit());
            let decision = enforcer.record_use();
            prop_assert_eq!(
                decision,
                UseDecision::Admitted {
                    used: step,
                    remaining: Some(limit - step),
                }
            );
        }

        prop_assert!(!enforcer.would_admit());
        for _ in 0..extra_attempts {
            prop_assert_eq!(enforcer.record_use(), UseDecision::DeniedLocalLimit { limit });
            prop_assert_eq!(enforcer.used, limit);
        }

        let json = serde_json::to_string(&enforcer).unwrap();
        let decoded: HostUseEnforcer = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded, enforcer);
    }

    #[test]
    fn host_use_enforcer_unlimited_saturates_without_overflow(
        grant_id in "[a-z0-9]{1,16}",
        steps in 1usize..=10usize,
    ) {
        let grant = CapabilityGrant::new(grant_id, "cap.read", "actor");
        let mut enforcer = HostUseEnforcer::new(&grant, LocalUsePolicy::unlimited());
        enforcer.used = u64::MAX - 1;

        prop_assert!(enforcer.would_admit());
        prop_assert_eq!(
            enforcer.record_use(),
            UseDecision::Admitted {
                used: u64::MAX,
                remaining: None,
            }
        );
        for _ in 0..steps {
            prop_assert!(enforcer.would_admit());
            prop_assert_eq!(
                enforcer.record_use(),
                UseDecision::Admitted {
                    used: u64::MAX,
                    remaining: None,
                }
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn file_key_custody_roundtrip_no_overwrite_and_idempotent_destroy(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
    ) {
        let dir = tempdir().unwrap();
        let path = dir.path().join("native-id.key");
        let mut custody = FileKeyCustody::new(&path);
        prop_assert_eq!(custody.path(), path.as_path());
        prop_assert!(custody.load().unwrap().is_none());

        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);

        custody.create(&key_a).unwrap();
        prop_assert_eq!(custody.load().unwrap().unwrap().to_bytes(), seed_a);

        // Creating again over an existing key must fail without replacing it.
        prop_assert!(custody.create(&key_b).is_err());
        prop_assert_eq!(custody.load().unwrap().unwrap().to_bytes(), seed_a);

        // Destroy is idempotent and clears load().
        custody.destroy().unwrap();
        custody.destroy().unwrap();
        prop_assert!(custody.load().unwrap().is_none());
    }
}
