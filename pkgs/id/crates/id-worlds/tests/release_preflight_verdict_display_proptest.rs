//! Property-based tests for [`id_worlds::release_preflight`] verified release
//! matching, unverified error display, and missing-provenance refusal.
//!
//! Refs #20785.

use id_worlds::release_preflight::{
    UnverifiedRelease, VerifiedRelease, verify_active_release,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn verified_release_matches_join_and_publisher_exact_equality(
        module_hash in "[a-f0-9]{0,64}",
        release_identity in "[a-f0-9]{0,64}",
        publisher in "[a-f0-9]{0,64}",
        other_module in "[a-f0-9]{0,64}",
        other_identity in "[a-f0-9]{0,64}",
        other_publisher in "[a-f0-9]{0,64}",
    ) {
        let verified = VerifiedRelease {
            module_hash: module_hash.clone(),
            release_identity: release_identity.clone(),
            publisher: publisher.clone(),
        };

        prop_assert!(verified.matches_join(&module_hash, &release_identity));
        prop_assert_eq!(
            verified.matches_join(&other_module, &other_identity),
            other_module == module_hash && other_identity == release_identity
        );
        prop_assert!(verified.is_published_by(&publisher));
        prop_assert_eq!(
            verified.is_published_by(&other_publisher),
            other_publisher == publisher
        );
    }

    #[test]
    fn unverified_release_reason_and_display_preserve_message(reason in ".*") {
        let err = UnverifiedRelease(reason.clone());
        prop_assert_eq!(err.reason(), reason.as_str());
        prop_assert_eq!(err.to_string(), format!("release unavailable: {reason}"));
    }

    #[test]
    fn verify_active_release_rejects_missing_provenance(module_hash in ".*") {
        let result = verify_active_release(&module_hash, None);
        prop_assert_eq!(
            result,
            Err(UnverifiedRelease(
                "the active module has no recorded provenance".to_owned()
            ))
        );
    }
}
