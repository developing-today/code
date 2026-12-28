//! Property-based tests for `id_caps::membrane` and `id_caps::cap_disclosure`.
//!
//! Covers `Membrane` handle derivation trees, transitive revocation, dead-subtree
//! non-regrowth, count invariants, and `CapabilityDisclosure` /
//! `ReleaseCapabilityDisclosure` fail-closed validation and target binding.

use std::collections::BTreeSet;

use id_caps::cap_disclosure::{
    BoundCapabilityScan, CapabilityDisclosure, DisclosureError, ReleaseAuditTarget,
    ReleaseCapabilityDisclosure, ReleaseDisclosureError,
};
use id_caps::membrane::{Boundary, HandleId, Membrane, MembraneError};
use id_caps::used_caps::UsedCaps;
use proptest::prelude::*;

fn boundary_strat() -> impl Strategy<Value = Boundary> {
    prop_oneof![
        Just(Boundary::Embed),
        Just(Boundary::Integrate),
        Just(Boundary::ExternalBridge),
    ]
}

fn known_cap_strat() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("chat.say".to_owned()),
        Just("records.read".to_owned()),
        Just("schedule.at".to_owned()),
        Just("loc.position".to_owned()),
        Just("time.now".to_owned()),
    ]
}

fn known_cap_set_strat() -> impl Strategy<Value = BTreeSet<String>> {
    proptest::collection::btree_set(known_cap_strat(), 0..=5)
}

proptest! {
    #[test]
    fn prop_membrane_derivation_tree_and_transitive_revocation(
        cap in known_cap_strat(),
        b1 in boundary_strat(),
        b2 in boundary_strat(),
        b3 in boundary_strat(),
    ) {
        let mut m = Membrane::new();
        prop_assert!(m.is_empty());
        prop_assert_eq!(m.len(), 0);

        let root = m.grant(&cap);
        prop_assert!(m.is_root(root));
        prop_assert_eq!(m.depth(root), Some(0));
        prop_assert_eq!(m.parent(root), None);
        prop_assert_eq!(m.boundary(root), None);
        prop_assert_eq!(m.capability(root), Some(cap.as_str()));

        let c1 = m.derive(root, b1, &cap).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let c2 = m.derive(root, b2, &cap).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let gc = m.derive(c1, b3, &cap).map_err(|e| TestCaseError::fail(e.to_string()))?;

        prop_assert_eq!(m.depth(c1), Some(1));
        prop_assert_eq!(m.depth(gc), Some(2));
        prop_assert_eq!(m.parent(gc), Some(c1));
        prop_assert_eq!(m.boundary(c1), Some(b1));
        prop_assert_eq!(b1.is_in_process(), !b1.is_external());
        prop_assert_eq!(m.len(), 4);
        prop_assert_eq!(m.live_count(), 4);
        prop_assert_eq!(m.revoked_count(), 0);

        // Revoking c1 transitively revokes c1 and gc, leaving root and c2 live.
        let invalidated = m.revoke(c1).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(invalidated, BTreeSet::from([c1, gc]));
        prop_assert!(!m.is_live(c1));
        prop_assert!(!m.is_live(gc));
        prop_assert!(m.is_live(root));
        prop_assert!(m.is_live(c2));
        prop_assert_eq!(m.live_count() + m.revoked_count(), m.len());

        // Dead subtree cannot regrow.
        prop_assert_eq!(m.derive(c1, b2, &cap), Err(MembraneError::Revoked(c1)));
        prop_assert_eq!(m.check(gc), Err(MembraneError::Revoked(gc)));

        // Re-revoking an already-revoked handle is idempotent (empty set).
        let again = m.revoke(c1).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(again.is_empty());

        // Unknown handle fails cleanly.
        let bogus = HandleId(u64::MAX);
        prop_assert_eq!(m.check(bogus), Err(MembraneError::UnknownHandle(bogus)));
        prop_assert_eq!(m.revoke(bogus), Err(MembraneError::UnknownHandle(bogus)));
    }

    #[test]
    fn prop_capability_disclosure_and_release_target_binding(
        requested in known_cap_set_strat(),
        used in known_cap_set_strat(),
        partial in any::<bool>(),
        rel_digest in prop::array::uniform32(any::<u8>()),
        prog_digest in prop::array::uniform32(any::<u8>()),
        ana_digest in prop::array::uniform32(any::<u8>()),
    ) {
        // Without a scan, disclosure is Unknown and uncertified.
        let none_disc = CapabilityDisclosure::from_scan(requested.clone(), None)
            .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        prop_assert!(none_disc.is_unknown());
        prop_assert!(!none_disc.is_certified());
        prop_assert_eq!(none_disc.certified_used(), None);
        prop_assert_eq!(none_disc.requested_caps(), &requested);

        // Uncertified scan yields NotCertified (not unknown, not certified).
        let scan = UsedCaps::new(
            used,
            false,
            BTreeSet::from(["main.init".to_owned()]),
            partial,
            BTreeSet::new(),
        )
        .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let scan_disc = CapabilityDisclosure::from_scan(requested.clone(), Some(&scan))
            .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        prop_assert!(!scan_disc.is_unknown());
        prop_assert!(!scan_disc.is_certified());
        prop_assert_eq!(scan_disc.requested_not_observed(), None);

        // Matching ReleaseAuditTarget binds cleanly; mismatched target fails closed.
        let target = ReleaseAuditTarget {
            release: rel_digest,
            program: prog_digest,
        };
        let bound = BoundCapabilityScan {
            target,
            analyzer: ana_digest,
            used: &scan,
        };
        let rel_disc = ReleaseCapabilityDisclosure::from_bound_scan(
            target,
            requested.clone(),
            Some(bound),
        )
        .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        prop_assert_eq!(rel_disc.release_blake3().len(), 64);
        prop_assert_eq!(rel_disc.program_blake3().len(), 64);
        prop_assert!(rel_disc.analyzer_blake3().is_some());

        let mut wrong_rel = rel_digest;
        wrong_rel[0] ^= 0xFF;
        let wrong_target = ReleaseAuditTarget {
            release: wrong_rel,
            program: prog_digest,
        };
        let mismatch = ReleaseCapabilityDisclosure::from_bound_scan(
            wrong_target,
            requested,
            Some(bound),
        );
        prop_assert_eq!(mismatch, Err(ReleaseDisclosureError::TargetMismatch));
    }
}

#[test]
fn cap_disclosure_rejects_unknown_requested_capability() {
    let err = CapabilityDisclosure::from_scan(
        BTreeSet::from(["not.in.catalog".to_owned()]),
        None,
    );
    assert!(matches!(err, Err(DisclosureError::UnknownRequested(_))));
}
