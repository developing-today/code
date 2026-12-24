//! Phase 16 Part 3 cross-module property-based integration tests for
//! `identity`, `policy`, `license_evidence`, `read_authority`, and
//! `resolution_chain` (`Refs #4405`).

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used, missing_docs)]

use id_store::identity::{
    IDENTITY_KIND, age_lower_bound_ms, display_identity, is_identity_kind, pseudonym,
};
use id_store::license_evidence::{
    LicenseDetection, LicenseEvidence, LicenseEvidenceStatus,
};
use id_store::note_checkpoints::{GroupRoles, NoteAccess, NoteRole};
use id_store::read_authority::{ReadDefaults, ReadLevel, resolve_read, role_for};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_identity_pseudonym_display_and_age_bounds(
        author in any::<[u8; 32]>(),
        display in "[a-zA-Z0-9_-]{1,24}",
        first_seen in 0u64..10_000_000u64,
        delta in 0u64..10_000_000u64,
        bad_kind in "[a-z._-]{1,20}",
    ) {
        prop_assume!(bad_kind != IDENTITY_KIND);
        prop_assert!(is_identity_kind(IDENTITY_KIND));
        prop_assert!(!is_identity_kind(&bad_kind));

        let pseudo = pseudonym(&author);
        prop_assert!(pseudo.starts_with("user-"));
        prop_assert_eq!(pseudo.len(), 15);
        prop_assert!(pseudo[5..].chars().all(|c| c.is_ascii_hexdigit()));

        prop_assert_eq!(display_identity(&author, None), pseudo.clone());
        prop_assert_eq!(display_identity(&author, Some("")), pseudo);
        prop_assert_eq!(display_identity(&author, Some(&display)), display);

        prop_assert_eq!(age_lower_bound_ms(None, first_seen), None);
        prop_assert_eq!(
            age_lower_bound_ms(Some(first_seen), first_seen + delta),
            Some(delta)
        );
        if delta > 0 {
            prop_assert_eq!(age_lower_bound_ms(Some(first_seen + delta), first_seen), None);
        }
    }

    #[test]
    fn prop_license_evidence_exhaustive_status_matrix(
        expr_a in "(MIT|Apache-2\\.0|BSD-3-Clause|GPL-3\\.0-only)",
        expr_b in "(MIT|Apache-2\\.0|BSD-3-Clause|GPL-3\\.0-only)",
    ) {
        prop_assert_eq!(
            LicenseEvidence { declared: None, detected: LicenseDetection::NotRun }.status(),
            LicenseEvidenceStatus::Unobserved
        );
        prop_assert_eq!(
            LicenseEvidence { declared: Some(&expr_a), detected: LicenseDetection::NotRun }.status(),
            LicenseEvidenceStatus::DeclaredOnly
        );
        prop_assert_eq!(
            LicenseEvidence { declared: None, detected: LicenseDetection::Unknown }.status(),
            LicenseEvidenceStatus::Unknown
        );
        prop_assert_eq!(
            LicenseEvidence { declared: Some(&expr_a), detected: LicenseDetection::Unknown }.status(),
            LicenseEvidenceStatus::DeclaredWithUnknownDetection
        );
        prop_assert_eq!(
            LicenseEvidence { declared: None, detected: LicenseDetection::Expression(&expr_b) }.status(),
            LicenseEvidenceStatus::DetectedOnly
        );

        let both = LicenseEvidence {
            declared: Some(&expr_a),
            detected: LicenseDetection::Expression(&expr_b),
        }
        .status();
        if expr_a == expr_b {
            prop_assert_eq!(both, LicenseEvidenceStatus::Agree);
        } else {
            prop_assert_eq!(both, LicenseEvidenceStatus::Disagree);
        }
    }

    #[test]
    fn prop_read_authority_precedence_and_role_resolution(
        owner in any::<[u8; 32]>(),
        guest in any::<[u8; 32]>(),
    ) {
        prop_assume!(owner != guest);
        let scoped = NoteAccess::Scoped(Vec::new());
        let both = ReadDefaults::both(scoped.clone(), NoteAccess::Public);

        let from_obj = resolve_read(Some(&NoteAccess::Public), &both);
        prop_assert_eq!(from_obj.level, ReadLevel::Object);
        prop_assert_eq!(from_obj.access, NoteAccess::Public);

        let from_user = resolve_read(None, &both);
        prop_assert_eq!(from_user.level, ReadLevel::UserDefault);
        prop_assert_eq!(from_user.access, scoped.clone());

        let from_server = resolve_read(None, &ReadDefaults::server(scoped.clone()));
        prop_assert_eq!(from_server.level, ReadLevel::ServerConfig);
        prop_assert_eq!(from_server.access, scoped.clone());

        let from_public = resolve_read(None, &ReadDefaults::none());
        prop_assert_eq!(from_public.level, ReadLevel::Public);
        prop_assert_eq!(from_public.access, NoteAccess::Public);

        let groups = GroupRoles::none();
        prop_assert_eq!(role_for(owner, &scoped, owner, &groups), Some(NoteRole::Admin));
        prop_assert_eq!(role_for(owner, &scoped, guest, &groups), None);
        prop_assert_eq!(role_for(owner, &NoteAccess::Public, guest, &groups), Some(NoteRole::Write));
    }
}
