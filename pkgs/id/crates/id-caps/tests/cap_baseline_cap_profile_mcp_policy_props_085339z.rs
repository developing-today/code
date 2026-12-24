#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `cap_baseline`, `cap_profile`, and `mcp_policy`
//! (`id-caps` audit batch `20261223-085339z`, Refs #4403, Refs #25105).

use id_caps::cap_baseline::{BaselineHistoryKind, BaselineStore, CapBaseline};
use id_caps::cap_profile::CapName;
use id_caps::mcp_policy::{AuditLog, CeilingLeg, QUOTA_PARK_EVENT, Quota};
use id_caps::world_caps::CATALOG;
use ed25519_dalek::SigningKey;
use proptest::prelude::*;
use std::collections::BTreeSet;

proptest! {
    #[test]
    fn cap_baseline_establish_evaluate_and_store_roundtrip(
        world_id in "[a-z][a-z0-9_-]{1,18}",
        release_id in "[a-z0-9._-]{1,18}",
        class_a in r"[a-z]{3,10}\.[a-z]{3,10}",
        class_b in r"[a-z]{3,10}\.[a-z]{3,10}",
        table_ver in 1u32..100u32,
    ) {
        let mut initial = BTreeSet::new();
        initial.insert(class_a.clone());
        let mut baseline = CapBaseline::establish(
            &world_id,
            &release_id,
            initial,
            table_ver,
            BaselineHistoryKind::Established,
            "2026-12-23T08:53:39Z",
        );
        prop_assert!(baseline.key_is_current());
        prop_assert!(baseline.message_set().contains(class_a.as_str()));

        let same_set: BTreeSet<&str> = [class_a.as_str()].into_iter().collect();
        let diff_same = baseline.evaluate(&same_set);
        prop_assert!(diff_same.new_classes.is_empty());

        let mut store = BaselineStore::new();
        store.insert(baseline.clone());
        prop_assert!(store.get(&world_id).is_some());
        prop_assert!(store.evaluate(&world_id, &same_set).is_some());

        let revoked = baseline.revoke_class(&class_a, "2026-12-23T08:54:00Z");
        prop_assert!(revoked);
        prop_assert!(!baseline.message_set().contains(class_a.as_str()));
        if class_b != class_a {
            prop_assert!(!baseline.revoke_class(&class_b, "2026-12-23T08:54:01Z"));
        }
    }

    #[test]
    fn cap_profile_name_parse_roundtrip_and_rejects_unknown(
        idx in 0..CATALOG.len(),
        suffix in "[a-z0-9_]{3,16}",
    ) {
        let known = CATALOG[idx];
        let parsed = CapName::parse(known).expect("every catalog name must parse into CapName");
        prop_assert_eq!(parsed.as_str(), known);
        prop_assert_eq!(parsed.manifest().name, known);

        let unknown = format!("nonexistent_cap_{suffix}");
        prop_assert!(CapName::parse(&unknown).is_err());
    }

    #[test]
    fn mcp_policy_empty_audit_log_verifies_and_quota_zero(
        key_bytes in any::<[u8; 32]>(),
        unknown_detail in "[a-z0-9_]{3,20}".prop_filter("exclude ceiling leg words", |s| {
            !s.contains("host") && !s.contains("world") && !s.contains("role") && !s.contains("scope")
        }),
    ) {
        let signing_key = SigningKey::from_bytes(&key_bytes);
        let expected_vk = signing_key.verifying_key();
        let log = AuditLog::new(signing_key);
        prop_assert_eq!(log.host_verifying_key(), expected_vk);
        prop_assert!(log.events().is_empty());
        prop_assert!(log.verify().is_ok());

        let zero = Quota::zero();
        prop_assert_eq!(zero, Quota::zero());
        prop_assert!(!QUOTA_PARK_EVENT.is_empty());
        prop_assert!(CeilingLeg::from_detail(&unknown_detail).is_none());
    }
}
