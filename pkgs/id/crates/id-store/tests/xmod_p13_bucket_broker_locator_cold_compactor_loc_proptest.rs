//! Phase 13 cross-module property-based integration tests for `bucket_broker`,
//! `bucket_locator`, `cold_compactor`, `location_index`, and `location_policy` (`Refs #4405`).

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used, missing_docs)]

use id_core::id_shape::{ContentId, HashProfile};
use id_core::location_ref::TypedLocator;
use id_store::bucket_broker::{MemoryStorage, ObjectKey, ObjectStorage};
use id_store::location_index::{
    AccessClass, LOCATIONS_VIEW_KEY, LocationAssertion, LocationState, MAX_LABEL_BYTES,
    RECORD_VERSION, TOMBSTONE_DOMAIN, TombstoneKind,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `MemoryStorage` under `bucket_broker` must isolate distinct tenants,
    /// preserve exact byte payloads on `put`/`get`/`head`, and report exact
    /// deletion semantics on `delete`.
    #[test]
    fn prop_bucket_broker_memory_storage_tenant_isolation(
        tenant_a in 1u64..1_000,
        tenant_b in 1_001u64..2_000,
        key_bytes in any::<[u8; 32]>(),
        payload_a in prop::collection::vec(any::<u8>(), 0..=256),
        payload_b in prop::collection::vec(any::<u8>(), 0..=256),
    ) {
        let mut storage = MemoryStorage::default();
        let key = ObjectKey::from_bytes(key_bytes);

        prop_assert_eq!(storage.get(tenant_a, &key).unwrap(), None);
        prop_assert_eq!(storage.head(tenant_a, &key).unwrap(), None);
        prop_assert!(!storage.delete(tenant_a, &key).unwrap());

        storage.put(tenant_a, key, payload_a.clone()).unwrap();
        storage.put(tenant_b, key, payload_b.clone()).unwrap();

        prop_assert_eq!(storage.get(tenant_a, &key).unwrap(), Some(payload_a.clone()));
        prop_assert_eq!(storage.get(tenant_b, &key).unwrap(), Some(payload_b.clone()));
        prop_assert_eq!(storage.head(tenant_a, &key).unwrap(), Some(payload_a.len() as u64));
        prop_assert_eq!(storage.head(tenant_b, &key).unwrap(), Some(payload_b.len() as u64));
        prop_assert_eq!(storage.list(tenant_a).unwrap(), vec![key]);

        prop_assert!(storage.delete(tenant_a, &key).unwrap());
        prop_assert_eq!(storage.get(tenant_a, &key).unwrap(), None);
        prop_assert_eq!(storage.get(tenant_b, &key).unwrap(), Some(payload_b));
    }

    /// `location_index` enum tokens and `LocationAssertion` value serialization
    /// must round-trip losslessly and reject invalid tokens.
    #[test]
    fn prop_location_index_tokens_and_assertion_roundtrip(
        digest in any::<[u8; 32]>(),
        ns in "[a-z0-9_-]{1,24}",
        tenant in "[a-z0-9_-]{1,24}",
        signer in "[a-z0-9_-]{1,24}",
        observed_at in any::<u64>(),
        bad_token in "[A-Z]{4,16}",
    ) {
        prop_assert_eq!(RECORD_VERSION, 1);
        prop_assert_eq!(TOMBSTONE_DOMAIN, "id.location-tombstone/v1");
        prop_assert_eq!(LOCATIONS_VIEW_KEY, "locations");
        prop_assert_eq!(MAX_LABEL_BYTES, 256);

        for class in [AccessClass::Public, AccessClass::Scope, AccessClass::StoredUnverified] {
            prop_assert_eq!(AccessClass::from_token(class.token()).unwrap(), class);
        }
        prop_assert!(AccessClass::from_token(&bad_token).is_err());

        for state in [
            LocationState::Fresh,
            LocationState::Stale,
            LocationState::Deleted,
            LocationState::Unverified,
        ] {
            prop_assert_eq!(LocationState::from_token(state.token()).unwrap(), state);
        }
        prop_assert!(LocationState::from_token(&bad_token).is_err());

        for kind in [TombstoneKind::Delete, TombstoneKind::Stale] {
            prop_assert_eq!(TombstoneKind::from_token(kind.token()).unwrap(), kind);
        }
        prop_assert!(TombstoneKind::from_token(&bad_token).is_err());

        let assertion = LocationAssertion {
            content_id: ContentId::new(HashProfile::RawBlake3_256, digest),
            occurrence_ref: Some(String::from("occ-p13")),
            source_version_ref: Some(String::from("v1")),
            locator: TypedLocator::parse_tagged("r2/acct/bucket/path/item.bin").unwrap(),
            namespace_id: ns,
            tenant_scope: tenant,
            observed_at,
            access_class: AccessClass::Scope,
            signer,
        };
        let val = assertion.to_value().unwrap();
        let decoded = LocationAssertion::from_value(&val).unwrap();
        prop_assert_eq!(decoded, assertion);
    }
}
