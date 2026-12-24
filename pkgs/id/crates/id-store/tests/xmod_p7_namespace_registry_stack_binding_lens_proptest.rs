#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Phase 7 cross-module property-based tests for `namespace_registry`,
//! `namespace_stack`, `namespace_binding_resolution`, and `name_lens` (`Refs #4405`).

use std::collections::BTreeSet;

use id_core::id_shape::{ContentId, HashProfile};
use id_core::graph::namespace_binding::LogicalObjectId;
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use id_store::name_candidates::{ComparisonProfile, NamePath};
use id_store::name_lens::{
    CandidateEvidence, InteractionAttestation, LENS_VERSION, Lens, LensEvidence, PresenceEvidence,
};
use id_store::namespace_registry::{
    LeaseRecord, MAX_CONTEXT_LEN, MutationContext, MutationKind,
};
use id_store::namespace_stack::{
    NamespaceStackError, PinnedBuildEntry, PinnedBuildManifest, StackSource, StackTier,
};
use proptest::prelude::*;

fn visible_ascii(min: usize, max: usize) -> impl Strategy<Value = String> {
    proptest::collection::vec(0x21u8..=0x7eu8, min..=max)
        .prop_map(|bytes| String::from_utf8(bytes).unwrap())
}

fn path_segment() -> impl Strategy<Value = String> {
    proptest::collection::vec(b'a'..=b'z', 1..=16)
        .prop_map(|bytes| String::from_utf8(bytes).unwrap())
}

proptest! {
    #[test]
    fn mutation_kind_token_roundtrip_and_unknown_rejection(
        bad in "[a-z]{7,16}",
    ) {
        for kind in [
            MutationKind::Create,
            MutationKind::Update,
            MutationKind::Revoke,
            MutationKind::Lease,
            MutationKind::Renew,
        ] {
            let tok = kind.token();
            prop_assert_eq!(MutationKind::from_token(tok).unwrap(), kind);
            prop_assert_eq!(kind.to_string(), tok);
        }
        prop_assert!(MutationKind::from_token(&bad).is_err(), "assertion failed");
    }

    #[test]
    fn mutation_context_enforces_visible_ascii_and_length_bounds(
        principal in visible_ascii(1, 64),
        tenant in visible_ascii(1, 64),
        scope in visible_ascii(1, 64),
        extra in 1usize..=16,
    ) {
        let ctx = MutationContext::new(principal.clone(), tenant.clone(), scope.clone()).unwrap();
        prop_assert_eq!(ctx.principal(), principal);
        prop_assert_eq!(ctx.tenant_scope(), tenant);
        prop_assert_eq!(ctx.authorization_scope(), scope);

        // Empty, whitespace, and overlong fields must fail closed.
        prop_assert!(MutationContext::new("", "t", "s").is_err(), "assertion failed");
        prop_assert!(MutationContext::new("has space", "t", "s").is_err(), "assertion failed");
        let overlong = "a".repeat(MAX_CONTEXT_LEN + extra);
        prop_assert!(MutationContext::new(overlong, "t", "s").is_err(), "assertion failed");
    }

    #[test]
    fn lease_record_liveness_and_overflow_safe_remaining_ttl(
        expires_at in any::<u64>(),
        now in any::<u64>(),
    ) {
        let lease = LeaseRecord { expires_at };
        prop_assert_eq!(lease.is_live(now), now < expires_at);
        let diff = expires_at.saturating_sub(now);
        prop_assert_eq!(lease.remaining_ttl_ms(now), diff.checked_mul(1_000));
        if !lease.is_live(now) {
            prop_assert_eq!(lease.remaining_ttl_ms(now), Some(0));
        }
    }

    #[test]
    fn pinned_build_manifest_insert_idempotence_and_conflict_rejection(
        ns_bytes in any::<[u8; 32]>(),
        target_a in any::<[u8; 32]>(),
        target_b in any::<[u8; 32]>(),
        ver_a in any::<[u8; 32]>(),
        seg1 in path_segment(),
        seg2 in path_segment(),
    ) {
        prop_assert_eq!(StackSource::PinnedBuild.as_str(), "pinned-build");
        prop_assert_eq!(StackSource::Tier(StackTier::LocalOverride).as_str(), "local-override");
        prop_assert_eq!(StackSource::Tier(StackTier::ServerOverride).as_str(), "server-override");
        prop_assert_eq!(StackSource::Tier(StackTier::OfficialChannel).as_str(), "official-channel");

        let ns = LogicalGraphId::new(ns_bytes);
        let mut manifest = PinnedBuildManifest::new(ns);
        prop_assert!(manifest.is_empty(), "assertion failed");

        let path = NamePath::new(vec![seg1.clone(), seg2.clone()], ComparisonProfile::Exact).unwrap();
        let env_a = EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, ver_a));
        let entry_a = PinnedBuildEntry::new(path.clone(), LogicalObjectId::new(target_a), env_a);

        manifest.insert(entry_a.clone()).unwrap();
        prop_assert_eq!(manifest.len(), 1);
        // Re-inserting identical entry is idempotent.
        manifest.insert(entry_a.clone()).unwrap();
        prop_assert_eq!(manifest.len(), 1);
        prop_assert_eq!(manifest.get(&path).unwrap(), Some(&entry_a));

        // Conflicting target on the same path must fail closed.
        if target_a != target_b {
            let entry_b = PinnedBuildEntry::new(path.clone(), LogicalObjectId::new(target_b), env_a);
            prop_assert!(matches!(
                manifest.insert(entry_b),
                Err(NamespaceStackError::ConflictingPin { .. })
            ), "assertion failed");
        }

        // Querying with mismatched ComparisonProfile must fail closed.
        let folded_path = NamePath::new(vec![seg1, seg2], ComparisonProfile::NfkcCaseFold).unwrap();
        prop_assert!(matches!(
            manifest.get(&folded_path),
            Err(NamespaceStackError::ProfileMismatch { .. })
        ), "assertion failed");
    }

    #[test]
    fn name_lens_presence_evidence_never_upgrades_unverified_and_stores_roundtrip(
        candidate in any::<[u8; 32]>(),
        digest in any::<[u8; 32]>(),
        responder_key in any::<[u8; 32]>(),
        observer in any::<[u8; 32]>(),
        observed_at in any::<u64>(),
        epoch in any::<u64>(),
        interactions in any::<u64>(),
    ) {
        let lenses = [
            Lens::LocalOverrides,
            Lens::TotalPopularity,
            Lens::InteractionCohort { cohort: BTreeSet::new() },
            Lens::StandingCohort { accepted_issuers: BTreeSet::new() },
            Lens::AuthorityGroup { group_id: "curators".to_owned() },
        ];
        for lens in &lenses {
            prop_assert_eq!(lens.version(), LENS_VERSION);
            prop_assert!(!lens.name().is_empty(), "assertion failed");
        }

        let none = PresenceEvidence::None;
        prop_assert!(!none.proves_present(), "assertion failed");
        prop_assert_eq!(none.subject_digest(), None);

        let unverified = PresenceEvidence::StoredUnverified {
            subject_digest: digest,
            observed_at,
            location: "local-cache".to_owned(),
        };
        prop_assert!(!unverified.proves_present(), "assertion failed");
        prop_assert_eq!(unverified.subject_digest(), Some(&digest));

        let verified = PresenceEvidence::VerifiedPresent {
            subject_digest: digest,
            responder: "node-1".to_owned(),
            responder_key,
            scope: "default".to_owned(),
            epoch,
            observed_at,
        };
        prop_assert!(verified.proves_present(), "assertion failed");
        prop_assert_eq!(verified.subject_digest(), Some(&digest));

        let mut evidence_map = LensEvidence::new();
        let entry = CandidateEvidence {
            presence: verified,
            interactions: vec![InteractionAttestation {
                observer,
                interactions,
            }],
            standing: vec![],
        };
        evidence_map.insert(candidate, entry.clone());
        prop_assert_eq!(evidence_map.get(&candidate), Some(&entry));
    }
}
