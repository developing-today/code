//! Property-based tests for `cap_disclosure` and `owner_review` invariants.
//!
//! Covers:
//! - `CapabilityDisclosure::from_scan` acceptance of valid catalog capabilities and rejection
//!   of unknown names with `DisclosureError::UnknownRequested`.
//! - `ReleaseCapabilityDisclosure::from_bound_scan` BLAKE3 hex formatting and state invariants.
//! - `owner_review::short_key` determinism and lowercase-hex hygiene across arbitrary keys.
//! - `ReviewQueue` empty/unknown-id refusal (`ReviewError::NotPending`) and `WorldReview` empties.

use std::collections::BTreeSet;

use id_caps::cap_disclosure::{
    CapabilityDisclosure, DisclosureError, ReleaseAuditTarget, ReleaseCapabilityDisclosure,
};
use id_caps::owner_review::{ReviewError, ReviewQueue, WorldReview, reviewed_roles, short_key};
use proptest::prelude::*;

proptest! {
    #[test]
    fn capability_disclosure_rejects_unknown_names_and_accepts_known_subset(
        use_http in any::<bool>(),
        use_fs in any::<bool>(),
        bogus in "zunknown_[a-z0-9_]{3,14}",
    ) {
        let mut known = BTreeSet::new();
        if use_http {
            known.insert("http.fetch".to_owned());
        }
        if use_fs {
            known.insert("fs.sandbox.write".to_owned());
        }
        let disc = match CapabilityDisclosure::from_scan(known.clone(), None) {
            Ok(d) => d,
            Err(e) => return Err(TestCaseError::fail(format!("known caps failed: {e:?}"))),
        };
        prop_assert_eq!(disc.requested_caps(), &known);
        prop_assert!(disc.is_unknown());
        prop_assert!(!disc.is_certified());
        prop_assert_eq!(disc.certified_used(), None);
        prop_assert_eq!(disc.requested_not_observed(), None);

        let mut with_bogus = known;
        with_bogus.insert(bogus.clone());
        let bad = CapabilityDisclosure::from_scan(with_bogus, None);
        prop_assert!(
            matches!(bad, Err(DisclosureError::UnknownRequested(ref s)) if s.contains(&bogus)),
            "expected UnknownRequested, got {:?}",
            bad
        );
    }

    #[test]
    fn release_capability_disclosure_formats_blake3_digests_without_scan(
        release in any::<[u8; 32]>(),
        program in any::<[u8; 32]>(),
    ) {
        let target = ReleaseAuditTarget { release, program };
        let req = BTreeSet::from(["http.fetch".to_owned()]);
        let rel = match ReleaseCapabilityDisclosure::from_bound_scan(target, req, None) {
            Ok(r) => r,
            Err(e) => return Err(TestCaseError::fail(format!("unexpected error: {e:?}"))),
        };
        prop_assert_eq!(rel.release_blake3().len(), 64);
        prop_assert_eq!(rel.program_blake3().len(), 64);
        prop_assert!(rel.release_blake3().chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
        prop_assert!(rel.program_blake3().chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
        prop_assert_eq!(rel.analyzer_blake3(), None);
        prop_assert!(rel.disclosure().is_unknown());
    }

    #[test]
    fn owner_review_short_key_and_empty_queue_invariants(
        key in any::<[u8; 32]>(),
        ttl in 1_u64..=86_400_u64,
        req_id in any::<u64>(),
        now in any::<u64>(),
        world in "[a-z][a-z0-9-]{2,14}",
    ) {
        let sk1 = short_key(&key);
        let sk2 = short_key(&key);
        prop_assert_eq!(&sk1, &sk2);
        prop_assert!(!sk1.is_empty());
        prop_assert!(sk1.len() <= 64);
        prop_assert!(sk1.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));

        let mut queue = ReviewQueue::new(ttl);
        prop_assert!(queue.pending().is_empty());
        prop_assert!(queue.resolutions().is_empty());
        prop_assert!(queue.request(req_id).is_none());
        prop_assert_eq!(
            queue.deny(req_id, "owner", now),
            Err(ReviewError::NotPending { request_id: req_id })
        );
        prop_assert!(queue.expire(now).is_empty());

        let review = WorldReview::from_audit(&world, std::iter::empty(), 10);
        prop_assert_eq!(review.world.as_str(), world.as_str());
        prop_assert!(review.agents.is_empty());
        prop_assert!(review.agent(&key).is_none());
        prop_assert!(reviewed_roles(&review).is_empty());
    }
}
