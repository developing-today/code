//! Property-based edge tests for `b04_signature_suites`, `b08_sync_scope`, `b09_anti_entropy`, and `b17_query_grants`.
//!
//! Producer batch `20261224-180928` (Run 62, Rank #1).

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b04_signature_suites::{
    SIGNATURE_DOMAIN_PREFIX, SUITE_ED25519_DET_CBOR_V1, SuiteRegistry, known_suite,
    signing_preimage,
};
use id_sync::federation::slices::b08_sync_scope::{ScopedRecord, SyncScopeConfig};
use id_sync::federation::slices::b09_anti_entropy::{Inventory, divergence, object_digest};
use id_sync::federation::slices::b17_query_grants::{
    HOP_CEILING, ORIGIN_QUERY_DOMAIN, RECEIPT_DOMAIN, RELAY_GRANT_DOMAIN, RESPONSE_DOMAIN,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_b04_suite_registry_and_signing_preimage(
        suite_id in any::<u16>(),
        body1 in prop::collection::vec(any::<u8>(), 0..=128),
        body2 in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let reg = SuiteRegistry::v1();
        let is_v1 = suite_id == SUITE_ED25519_DET_CBOR_V1;
        prop_assert_eq!(known_suite(suite_id).is_some(), is_v1);
        prop_assert_eq!(reg.allows(suite_id), is_v1);

        let p1 = signing_preimage(&body1);
        prop_assert_eq!(&p1, &signing_preimage(&body1));
        prop_assert!(p1.starts_with(SIGNATURE_DOMAIN_PREFIX));
        if body1 != body2 {
            prop_assert_ne!(p1, signing_preimage(&body2));
        }
    }

    #[test]
    fn prop_b08_scoped_record_retention_and_tombstone(
        id in "[a-z0-9-]{1,16}",
        scope in "[a-z0-9:/_-]{1,16}",
        domain in "[a-z0-9.-]{1,16}",
        digest in "[a-f0-9]{8,16}",
        admitted_at in 0u64..=100_000,
        retention in 1u64..=50_000,
    ) {
        let cfg = SyncScopeConfig::new(scope.clone(), domain.clone()).with_retention(retention);
        let live = ScopedRecord::live(id.clone(), scope.clone(), domain.clone(), digest, admitted_at);
        let tomb = ScopedRecord::tombstone(id, scope, domain, admitted_at);

        prop_assert!(!live.is_tombstone());
        prop_assert!(tomb.is_tombstone());
        prop_assert!(!cfg.expired(&live, admitted_at));
        prop_assert!(!cfg.expired(&live, admitted_at.saturating_add(retention - 1)));
        prop_assert!(cfg.expired(&live, admitted_at.saturating_add(retention).saturating_add(1)));
    }

    #[test]
    fn prop_b09_inventory_divergence_reflexivity_and_symmetry(
        obj_a in any::<[u8; 32]>(),
        obj_b in any::<[u8; 32]>(),
        vers_a in prop::collection::vec(any::<[u8; 32]>(), 1..=6),
        vers_b in prop::collection::vec(any::<[u8; 32]>(), 1..=6),
    ) {
        let set_a: BTreeSet<[u8; 32]> = vers_a.into_iter().collect();
        let set_b: BTreeSet<[u8; 32]> = vers_b.into_iter().collect();
        prop_assert_eq!(object_digest(&obj_a, &set_a), object_digest(&obj_a, &set_a));

        let mut map1 = BTreeMap::new();
        map1.insert(obj_a, set_a.clone());
        let inv1 = Inventory::from_object_versions(map1);

        let mut map2 = BTreeMap::new();
        map2.insert(obj_b, set_b.clone());
        let inv2 = Inventory::from_object_versions(map2);

        prop_assert_eq!(inv1.object_count(), 1);
        prop_assert_eq!(inv1.version_count(), set_a.len());
        prop_assert!(divergence(&inv1, &inv1).is_empty());
        prop_assert_eq!(divergence(&inv1, &inv2).len(), divergence(&inv2, &inv1).len());
    }
}

#[test]
fn b17_query_grant_domains_are_distinct_and_hop_ceiling_positive() {
    assert!(HOP_CEILING > 0);
    let domains = [
        ORIGIN_QUERY_DOMAIN,
        RELAY_GRANT_DOMAIN,
        RESPONSE_DOMAIN,
        RECEIPT_DOMAIN,
    ];
    let unique: BTreeSet<&[u8]> = domains.into_iter().collect();
    assert_eq!(unique.len(), 4);
    assert!(unique.iter().all(|d| !d.is_empty()));
}
