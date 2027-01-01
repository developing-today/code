//! ABI.md boundary audit (Run 250, `2027-01-01T15:22:36Z` / `2027-01-01T09:22:36-0600`).
//!
//! This Rust property-based test exercises `id_worlds::release_preflight` purely
//! on the native host side and does not export or call any Wasm32 guest symbols
//! (`plaza_*` in `pkgs/id/examples/roc-world/ABI.md` or `web_*` in
//! `pkgs/id/examples/roc-web-wasm/ABI.md`), nor the 3-callback native stdio ABI
//! (`roc_init`, `roc_update`, `roc_view` in `pkgs/id/examples/roc-stdio/platform.roc`).
//!
//! Audit result: no ABI signature, layout, ownership, or error-code drift found.

//! Deep property-based invariants for `id_worlds::release_preflight`:
//! `VerifiedRelease::{matches_join, is_published_by}`, `UnverifiedRelease`
//! `Display`/`Error`/reason contract, and fail-closed `verify_active_release`
//! rejection when provenance is absent or non-bundle.
//!
//! Audited module: `pkgs/id/crates/id-worlds/src/release_preflight.rs`.
//! Refs #20785.

#![allow(missing_docs)]

use id_worlds::release_preflight::{UnverifiedRelease, VerifiedRelease, verify_active_release};
use id_worlds::world::ModuleProvenance;
use proptest::prelude::*;

fn hex64_strategy() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn verified_release_matches_join_and_publisher_exact_equality(
        module_hash in hex64_strategy(),
        other_module_hash in hex64_strategy(),
        release_identity in hex64_strategy(),
        other_release_identity in hex64_strategy(),
        publisher in hex64_strategy(),
        other_publisher in hex64_strategy(),
    ) {
        let verified = VerifiedRelease {
            module_hash: module_hash.clone(),
            release_identity: release_identity.clone(),
            publisher: publisher.clone(),
        };

        prop_assert!(verified.matches_join(&module_hash, &release_identity));
        prop_assert_eq!(
            verified.matches_join(&other_module_hash, &release_identity),
            other_module_hash == module_hash
        );
        prop_assert_eq!(
            verified.matches_join(&module_hash, &other_release_identity),
            other_release_identity == release_identity
        );
        prop_assert!(verified.is_published_by(&publisher));
        prop_assert_eq!(
            verified.is_published_by(&other_publisher),
            other_publisher == publisher
        );
    }

    #[test]
    fn unverified_release_display_prefixes_reason_verbatim(
        reason in "[a-zA-Z0-9 _.:,/-]{1,80}",
    ) {
        let err = UnverifiedRelease(reason.clone());
        prop_assert_eq!(err.reason(), reason.as_str());
        prop_assert_eq!(format!("{err}"), format!("release unavailable: {reason}"));
        let as_std_err: &dyn std::error::Error = &err;
        prop_assert!(as_std_err.source().is_none());
    }

    #[test]
    fn verify_active_release_fails_closed_without_provenance_or_with_local_provenance(
        module_hash in hex64_strategy(),
    ) {
        let none_err = verify_active_release(&module_hash, None);
        prop_assert!(none_err.is_err());
        if let Err(err) = none_err {
            prop_assert!(!err.reason().is_empty());
            prop_assert!(format!("{err}").starts_with("release unavailable: "), "expected the asserted condition to hold");
        }

        let local_err = verify_active_release(&module_hash, Some(&ModuleProvenance::Artifact));
        prop_assert!(local_err.is_err());
        if let Err(err) = local_err {
            prop_assert!(!err.reason().is_empty());
            prop_assert!(format!("{err}").starts_with("release unavailable: "), "expected the asserted condition to hold");
        }
    }
}
