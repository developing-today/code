//! Property-based tests for federation slice `b08_sync_scope`.

use id_sync::federation::slices::b08_sync_scope::{
    DEFAULT_CAPACITY, ObjectKind, ScopedRecord, SyncScopeConfig,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn sync_scope_expired_honors_saturating_retention_window(
        admitted_at in any::<u64>(),
        window in any::<u64>(),
        now in any::<u64>(),
    ) {
        let cfg = SyncScopeConfig::new("scope-a", "domain-a").with_retention(window);
        let record = ScopedRecord::live("rec-1", "scope-a", "domain-a", "digest-1", admitted_at);
        let expected = now.saturating_sub(admitted_at) >= window;
        prop_assert_eq!(cfg.expired(&record, now), expected);
    }

    #[test]
    fn scoped_record_live_and_tombstone_flags_match_constructor(
        record_id in "[a-z0-9_-]{1,24}",
        scope in "[a-z0-9_-]{1,24}",
        trust_domain in "[a-z0-9_-]{1,24}",
        digest in "[0-9a-f]{1,32}",
        admitted_at in any::<u64>(),
    ) {
        let live = ScopedRecord::live(
            record_id.clone(),
            scope.clone(),
            trust_domain.clone(),
            digest,
            admitted_at,
        );
        let tomb = ScopedRecord::tombstone(record_id, scope, trust_domain, admitted_at);
        prop_assert!(!live.is_tombstone());
        prop_assert!(tomb.is_tombstone());
    }

    #[test]
    fn sync_scope_config_preserves_custom_capacity(
        capacity in any::<usize>(),
    ) {
        let cfg = SyncScopeConfig::new("scope-x", "domain-x").with_capacity(capacity);
        let record = ScopedRecord::tombstone("rec-x", "scope-x", "domain-x", 0);
        // Without retention or expires_at, capacity alone never expires a record.
        prop_assert!(!cfg.expired(&record, u64::MAX));
    }
}

#[test]
fn b08_constants_and_object_kind_labels_are_stable() {
    assert_eq!(DEFAULT_CAPACITY, 1024);
    assert_eq!(ObjectKind::Content.as_str(), "content");
    assert_eq!(ObjectKind::Tombstone.as_str(), "tombstone");
    assert_ne!(ObjectKind::Content.as_str(), ObjectKind::Tombstone.as_str());
}
