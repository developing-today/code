//! Spec-derived test table: `sanctions` boundary evaluation and removal (issue #20793).
//!
//! Contract in `pkgs/id/crates/id-core/src/sanctions.rs`:
//! - `SanctionsBoundary::new` rejects empty `list_id` (`EmptyListId`), empty `scope`
//!   (`EmptyScope`), and empty `appeal_path` (`EmptyAppealPath`).
//! - `ListVersion::is_active_at(now)` holds for `effective_from <= now` and
//!   (`effective_to` is `None` or `now < effective_to`).
//! - `find_matches` produces `StrongIdentifier` for country code or native id match,
//!   and `WeakNameOnly` for name-only match (native id takes precedence on an entry).
//! - `evaluate` enforces binding first (`WrongList`, `ListNotActive`), then allows
//!   out-of-scope points and non-matches, flags weak matches or grandfathered strong
//!   matches for review (`FlagForReview`), and denies non-grandfathered strong matches
//!   (`Deny`), always recording `list.reference()` and `appeal_path` on Deny/Flag.
//! - `cleared_by_removal` enforces binding, returns `Ok(Some(Cleared))` only when
//!   `matched_under_previous` is true, the point is in scope, and current matches are
//!   empty.
//!
//! Coverage statement: covers boundary construction errors, list version activation
//! windows, match strength/precedence, evaluation rules 0..5, and clearing on removal.

use std::collections::BTreeSet;

use id_core::boundary::{EnforcementPoint, ListVersionRef};
use id_core::sanctions::{
    DecisionOutcome, ListSource, ListVersion, MatchBasis, SanctionsBoundary, SanctionsDecision,
    SanctionsEntry, SanctionsError, SanctionsEvaluationError, SubjectMatch, cleared_by_removal,
    evaluate, find_matches,
};

fn str_set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn sample_list(version: u64, effective_from: u64, effective_to: Option<u64>) -> ListVersion {
    ListVersion {
        id: "op-list".to_owned(),
        version,
        source: ListSource::shipped(),
        effective_from,
        effective_to,
        entries: vec![
            SanctionsEntry::Country {
                code: "XX".to_owned(),
            },
            SanctionsEntry::Entity {
                native_id: "ENT-100".to_owned(),
                names: str_set(&["Acme Shell"]),
            },
            SanctionsEntry::Person {
                native_id: "PER-200".to_owned(),
                names: str_set(&["Alex Doe"]),
                date_of_birth: Some("1980-01-01".to_owned()),
            },
        ],
        signature: "sig-v1".to_owned(),
    }
}

fn sample_boundary() -> Result<SanctionsBoundary, SanctionsError> {
    SanctionsBoundary::new(
        "op-list".to_owned(),
        BTreeSet::from([EnforcementPoint::AccountCreation, EnforcementPoint::Login]),
        "https://example.invalid/appeal".to_owned(),
    )
}

#[test]
fn spec_table_boundary_validation_and_list_window() {
    assert_eq!(
        SanctionsBoundary::new(
            String::new(),
            BTreeSet::from([EnforcementPoint::Login]),
            "appeal".to_owned(),
        ),
        Err(SanctionsError::EmptyListId)
    );
    assert_eq!(
        SanctionsBoundary::new("op-list".to_owned(), BTreeSet::new(), "appeal".to_owned()),
        Err(SanctionsError::EmptyScope)
    );
    assert_eq!(
        SanctionsBoundary::new(
            "op-list".to_owned(),
            BTreeSet::from([EnforcementPoint::Login]),
            String::new(),
        ),
        Err(SanctionsError::EmptyAppealPath)
    );

    let bounded = sample_list(2, 100, Some(200));
    let window_cases: [(u64, bool); 5] = [
        (99, false),
        (100, true),
        (150, true),
        (199, true),
        (200, false),
    ];
    for (now, expected) in window_cases {
        assert_eq!(bounded.is_active_at(now), expected, "is_active_at({now})");
    }

    let open = sample_list(3, 100, None);
    assert!(!open.is_active_at(99));
    assert!(open.is_active_at(100));
    assert!(open.is_active_at(u64::MAX));
    assert_eq!(
        open.reference(),
        ListVersionRef {
            id: "op-list".to_owned(),
            version: 3,
        }
    );
    assert!(open.entry("ENT-100").is_some());
    assert!(open.entry("MISSING").is_none());
    assert!(open.entry("XX").and_then(SanctionsEntry::names).is_none());
}

#[test]
fn spec_table_find_matches_strength_and_precedence() {
    let list = sample_list(1, 0, None);

    let m_country = find_matches(&list, Some("XX"), &str_set(&[]), &str_set(&[]));
    assert_eq!(
        m_country,
        vec![SubjectMatch {
            entry_key: "XX".to_owned(),
            basis: MatchBasis::StrongIdentifier,
        }]
    );

    let m_weak = find_matches(&list, None, &str_set(&[]), &str_set(&["Alex Doe"]));
    assert_eq!(
        m_weak,
        vec![SubjectMatch {
            entry_key: "PER-200".to_owned(),
            basis: MatchBasis::WeakNameOnly,
        }]
    );

    // Native id + name on the same entry yields one StrongIdentifier match.
    let m_both = find_matches(
        &list,
        None,
        &str_set(&["ENT-100"]),
        &str_set(&["Acme Shell"]),
    );
    assert_eq!(
        m_both,
        vec![SubjectMatch {
            entry_key: "ENT-100".to_owned(),
            basis: MatchBasis::StrongIdentifier,
        }]
    );
}

#[test]
fn spec_table_evaluate_binding_and_decision_rules() -> Result<(), Box<dyn std::error::Error>> {
    let boundary = sample_boundary()?;
    let active = sample_list(4, 100, Some(200));

    let mut wrong_list = active.clone();
    wrong_list.id = "other-list".to_owned();
    assert_eq!(
        evaluate(
            &boundary,
            &wrong_list,
            EnforcementPoint::Login,
            None,
            &str_set(&[]),
            &str_set(&[]),
            false,
            150,
        ),
        Err(SanctionsEvaluationError::WrongList {
            expected: "op-list".to_owned(),
            actual: "other-list".to_owned(),
        })
    );

    assert_eq!(
        evaluate(
            &boundary,
            &active,
            EnforcementPoint::Login,
            None,
            &str_set(&[]),
            &str_set(&[]),
            false,
            200,
        ),
        Err(SanctionsEvaluationError::ListNotActive {
            id: "op-list".to_owned(),
            version: 4,
            now: 200,
        })
    );

    let appeal = Some("https://example.invalid/appeal".to_owned());
    let lref = active.reference();

    // Rule 1: out of scope -> Allow even on strong country match.
    assert_eq!(
        evaluate(
            &boundary,
            &active,
            EnforcementPoint::BlobStorage,
            Some("XX"),
            &str_set(&[]),
            &str_set(&[]),
            false,
            150,
        )?,
        SanctionsDecision {
            list: lref.clone(),
            point: EnforcementPoint::BlobStorage,
            outcome: DecisionOutcome::Allow,
            matched_entry: None,
            appeal_path: None,
        }
    );

    // Rule 2: no match -> Allow.
    assert_eq!(
        evaluate(
            &boundary,
            &active,
            EnforcementPoint::AccountCreation,
            Some("US"),
            &str_set(&[]),
            &str_set(&[]),
            false,
            150,
        )?,
        SanctionsDecision {
            list: lref.clone(),
            point: EnforcementPoint::AccountCreation,
            outcome: DecisionOutcome::Allow,
            matched_entry: None,
            appeal_path: None,
        }
    );

    // Rule 3: weak name-only match -> FlagForReview.
    assert_eq!(
        evaluate(
            &boundary,
            &active,
            EnforcementPoint::AccountCreation,
            None,
            &str_set(&[]),
            &str_set(&["Alex Doe"]),
            false,
            150,
        )?,
        SanctionsDecision {
            list: lref.clone(),
            point: EnforcementPoint::AccountCreation,
            outcome: DecisionOutcome::FlagForReview,
            matched_entry: Some("PER-200".to_owned()),
            appeal_path: appeal.clone(),
        }
    );

    // Rule 4: strong match + existing access -> FlagForReview (grandfathering).
    assert_eq!(
        evaluate(
            &boundary,
            &active,
            EnforcementPoint::Login,
            Some("XX"),
            &str_set(&[]),
            &str_set(&[]),
            true,
            150,
        )?,
        SanctionsDecision {
            list: lref.clone(),
            point: EnforcementPoint::Login,
            outcome: DecisionOutcome::FlagForReview,
            matched_entry: Some("XX".to_owned()),
            appeal_path: appeal.clone(),
        }
    );

    // Rule 5: strong match + no existing access -> Deny (strong beats weak).
    assert_eq!(
        evaluate(
            &boundary,
            &active,
            EnforcementPoint::AccountCreation,
            None,
            &str_set(&["ENT-100"]),
            &str_set(&["Alex Doe"]),
            false,
            150,
        )?,
        SanctionsDecision {
            list: lref,
            point: EnforcementPoint::AccountCreation,
            outcome: DecisionOutcome::Deny,
            matched_entry: Some("ENT-100".to_owned()),
            appeal_path: appeal,
        }
    );
    Ok(())
}

#[test]
fn spec_table_cleared_by_removal() -> Result<(), Box<dyn std::error::Error>> {
    let boundary = sample_boundary()?;
    let active = sample_list(5, 100, None);

    assert_eq!(
        cleared_by_removal(
            &boundary,
            &active,
            EnforcementPoint::Login,
            false,
            None,
            &str_set(&[]),
            &str_set(&[]),
            150,
        )?,
        None
    );

    assert_eq!(
        cleared_by_removal(
            &boundary,
            &active,
            EnforcementPoint::Login,
            true,
            Some("XX"),
            &str_set(&[]),
            &str_set(&[]),
            150,
        )?,
        None
    );

    assert_eq!(
        cleared_by_removal(
            &boundary,
            &active,
            EnforcementPoint::RelayTransit,
            true,
            None,
            &str_set(&[]),
            &str_set(&[]),
            150,
        )?,
        None
    );

    assert_eq!(
        cleared_by_removal(
            &boundary,
            &active,
            EnforcementPoint::Login,
            true,
            Some("US"),
            &str_set(&[]),
            &str_set(&[]),
            150,
        )?,
        Some(SanctionsDecision {
            list: active.reference(),
            point: EnforcementPoint::Login,
            outcome: DecisionOutcome::Cleared,
            matched_entry: None,
            appeal_path: None,
        })
    );
    Ok(())
}
