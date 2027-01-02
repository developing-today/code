//! Property-based invariants for `id_worlds::release_preflight` (Refs #20785).

use id_worlds::release_preflight::{UnverifiedRelease, VerifiedRelease, verify_active_release};
use proptest::prelude::*;

fn hex_str() -> impl Strategy<Value = String> {
    prop::array::uniform16(0_u8..16).prop_map(|digits| {
        digits
            .into_iter()
            .map(|digit| char::from(b"0123456789abcdef"[usize::from(digit)]))
            .collect()
    })
}

proptest! {
    #[test]
    fn verified_release_matches_join_and_publisher_exactly(
        module_hash in hex_str(),
        other_hash in hex_str(),
        release_identity in hex_str(),
        other_identity in hex_str(),
        publisher in hex_str(),
        other_publisher in hex_str(),
    ) {
        let rel = VerifiedRelease {
            module_hash: module_hash.clone(),
            release_identity: release_identity.clone(),
            publisher: publisher.clone(),
        };
        prop_assert!(rel.matches_join(&module_hash, &release_identity));
        prop_assert!(rel.is_published_by(&publisher));

        if other_hash != module_hash {
            prop_assert!(!rel.matches_join(&other_hash, &release_identity));
        }
        if other_identity != release_identity {
            prop_assert!(!rel.matches_join(&module_hash, &other_identity));
        }
        if other_publisher != publisher {
            prop_assert!(!rel.is_published_by(&other_publisher));
        }
    }

    #[test]
    fn unverified_release_display_and_reason_round_trip(reason in ".*") {
        let err = UnverifiedRelease(reason.clone());
        prop_assert_eq!(err.reason(), reason.as_str());
        prop_assert_eq!(err.to_string(), format!("release unavailable: {reason}"));
    }

    #[test]
    fn missing_provenance_is_always_refused(module_hash in ".*") {
        let result = verify_active_release(&module_hash, None);
        prop_assert!(result.is_err(), "None provenance must fail preflight");
        if let Err(err) = result {
            prop_assert!(err.reason().contains("no recorded provenance"));
        }
    }
}
