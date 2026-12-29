//! Defensive offline-replay verification suite for `id_core::sanctions` (Refs #5683).
//!
//! Validates boundary construction invariants, list-id and half-open active-window
//! binding, weak vs. strong match evaluation, grandfathering without cutoff,
//! deterministic strongest-match tie-breaking, removal clearing semantics, and
//! `#[serde(deny_unknown_fields)]` tamper rejection.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_core::boundary::{EnforcementPoint, ListVersionRef};
use id_core::sanctions::{
    DecisionOutcome, ListSource, ListVersion, MatchBasis, SanctionsBoundary, SanctionsDecision,
    SanctionsEntry, SanctionsError, SanctionsEvaluationError, cleared_by_removal, evaluate,
    find_matches,
};

fn str_set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn sample_list(
    id: &str,
    version: u64,
    effective_from: u64,
    effective_to: Option<u64>,
) -> ListVersion {
    ListVersion {
        id: id.to_owned(),
        version,
        source: ListSource::OperatorSupplied {
            derivation: "operator snapshot 2026-12-25".to_owned(),
        },
        effective_from,
        effective_to,
        entries: vec![
            SanctionsEntry::Country {
                code: "CU".to_owned(),
            },
            SanctionsEntry::Entity {
                native_id: "ENT-100".to_owned(),
                names: str_set(&["Acme Shell Corp"]),
            },
            SanctionsEntry::Person {
                native_id: "PER-200".to_owned(),
                names: str_set(&["Alex Morgan"]),
                date_of_birth: Some("1980-01-01".to_owned()),
            },
        ],
        signature: "sig-placeholder-v1".to_owned(),
    }
}

fn sample_boundary(list_id: &str) -> SanctionsBoundary {
    let mut scope = BTreeSet::new();
    scope.insert(EnforcementPoint::AccountCreation);
    scope.insert(EnforcementPoint::BridgeFederation);
    SanctionsBoundary::new(
        list_id.to_owned(),
        scope,
        "https://operator.example/appeals/sanctions".to_owned(),
    )
    .expect("valid sample boundary")
}

#[test]
fn boundary_constructor_refuses_empty_list_scope_or_appeal_path() {
    let mut scope = BTreeSet::new();
    scope.insert(EnforcementPoint::AccountCreation);

    assert_eq!(
        SanctionsBoundary::new(String::new(), scope.clone(), "https://a.example".to_owned()),
        Err(SanctionsError::EmptyListId)
    );
    assert_eq!(
        SanctionsBoundary::new(
            "ofac-v1".to_owned(),
            BTreeSet::new(),
            "https://a.example".to_owned()
        ),
        Err(SanctionsError::EmptyScope)
    );
    assert_eq!(
        SanctionsBoundary::new("ofac-v1".to_owned(), scope, String::new()),
        Err(SanctionsError::EmptyAppealPath)
    );
}

#[test]
fn evaluate_and_cleared_enforce_list_binding_and_half_open_active_window() {
    let boundary = sample_boundary("list-alpha");
    let list = sample_list("list-alpha", 3, 1_000, Some(2_000));
    let wrong_list = sample_list("list-beta", 3, 1_000, Some(2_000));
    let empty = BTreeSet::new();

    // Half-open [effective_from, effective_to) window checks.
    assert!(!list.is_active_at(999));
    assert!(list.is_active_at(1_000));
    assert!(list.is_active_at(1_999));
    assert!(!list.is_active_at(2_000));

    // Wrong list id must fail closed on both evaluate and cleared_by_removal.
    assert_eq!(
        evaluate(
            &boundary,
            &wrong_list,
            EnforcementPoint::AccountCreation,
            None,
            &empty,
            &empty,
            false,
            1_500,
        ),
        Err(SanctionsEvaluationError::WrongList {
            expected: "list-alpha".to_owned(),
            actual: "list-beta".to_owned(),
        })
    );
    assert_eq!(
        cleared_by_removal(
            &boundary,
            &wrong_list,
            EnforcementPoint::AccountCreation,
            true,
            None,
            &empty,
            &empty,
            1_500,
        ),
        Err(SanctionsEvaluationError::WrongList {
            expected: "list-alpha".to_owned(),
            actual: "list-beta".to_owned(),
        })
    );

    // Inactive window (before effective_from and at effective_to) must fail closed.
    for inactive_now in [999_u64, 2_000_u64] {
        assert_eq!(
            evaluate(
                &boundary,
                &list,
                EnforcementPoint::AccountCreation,
                None,
                &empty,
                &empty,
                false,
                inactive_now,
            ),
            Err(SanctionsEvaluationError::ListNotActive {
                id: "list-alpha".to_owned(),
                version: 3,
                now: inactive_now,
            })
        );
        assert_eq!(
            cleared_by_removal(
                &boundary,
                &list,
                EnforcementPoint::AccountCreation,
                true,
                None,
                &empty,
                &empty,
                inactive_now,
            ),
            Err(SanctionsEvaluationError::ListNotActive {
                id: "list-alpha".to_owned(),
                version: 3,
                now: inactive_now,
            })
        );
    }
}

#[test]
fn weak_name_match_and_grandfathered_strong_match_flag_without_denying() {
    let boundary = sample_boundary("list-alpha");
    let list = sample_list("list-alpha", 7, 1_000, None);
    let empty = BTreeSet::new();
    let weak_names = str_set(&["Alex Morgan"]);
    let strong_ids = str_set(&["PER-200"]);

    // Weak name-only match flags for review, never denies, even without existing access.
    let weak_decision = evaluate(
        &boundary,
        &list,
        EnforcementPoint::AccountCreation,
        None,
        &empty,
        &weak_names,
        false,
        1_500,
    )
    .expect("active bound list evaluates");
    assert_eq!(weak_decision.outcome, DecisionOutcome::FlagForReview);
    assert_eq!(weak_decision.matched_entry.as_deref(), Some("PER-200"));
    assert_eq!(
        weak_decision.appeal_path.as_deref(),
        Some(boundary.appeal_path.as_str())
    );
    assert_eq!(
        weak_decision.list,
        ListVersionRef {
            id: "list-alpha".to_owned(),
            version: 7,
        }
    );

    // Strong match against an already-admitted subject grandfathers to FlagForReview.
    let grandfathered = evaluate(
        &boundary,
        &list,
        EnforcementPoint::AccountCreation,
        None,
        &strong_ids,
        &empty,
        true,
        1_500,
    )
    .expect("grandfathered evaluation succeeds");
    assert_eq!(grandfathered.outcome, DecisionOutcome::FlagForReview);
    assert_eq!(grandfathered.matched_entry.as_deref(), Some("PER-200"));

    // Strong match without existing access denies and names the appeal path.
    let denied = evaluate(
        &boundary,
        &list,
        EnforcementPoint::AccountCreation,
        None,
        &strong_ids,
        &empty,
        false,
        1_500,
    )
    .expect("strong deny evaluation succeeds");
    assert_eq!(denied.outcome, DecisionOutcome::Deny);
    assert_eq!(denied.matched_entry.as_deref(), Some("PER-200"));
    assert_eq!(
        denied.appeal_path.as_deref(),
        Some(boundary.appeal_path.as_str())
    );
}

#[test]
fn strongest_match_tiebreak_and_out_of_scope_isolation_are_deterministic() {
    let boundary = sample_boundary("list-alpha");
    let list_forward = sample_list("list-alpha", 4, 1_000, None);
    let mut list_reversed = list_forward.clone();
    list_reversed.entries.reverse();

    let ids = str_set(&["ENT-100"]);
    let names = str_set(&["Alex Morgan"]);

    // find_matches reports both the strong entity match and the weak person match.
    let found = find_matches(&list_forward, Some("CU"), &ids, &names);
    assert_eq!(found.len(), 3);
    assert!(
        found
            .iter()
            .any(|m| m.entry_key == "PER-200" && m.basis == MatchBasis::WeakNameOnly)
    );
    assert!(
        found
            .iter()
            .any(|m| m.entry_key == "ENT-100" && m.basis == MatchBasis::StrongIdentifier)
    );
    assert!(
        found
            .iter()
            .any(|m| m.entry_key == "CU" && m.basis == MatchBasis::StrongIdentifier)
    );

    // Strongest match selection is deterministic regardless of entry order in list.entries.
    let d1 = evaluate(
        &boundary,
        &list_forward,
        EnforcementPoint::BridgeFederation,
        Some("CU"),
        &ids,
        &names,
        false,
        1_200,
    )
    .expect("forward evaluation succeeds");
    let d2 = evaluate(
        &boundary,
        &list_reversed,
        EnforcementPoint::BridgeFederation,
        Some("CU"),
        &ids,
        &names,
        false,
        1_200,
    )
    .expect("reversed evaluation succeeds");
    assert_eq!(d1, d2);
    assert_eq!(d1.outcome, DecisionOutcome::Deny);
    assert_eq!(d1.matched_entry.as_deref(), Some("ENT-100"));

    // An interaction outside boundary.scope is allowed with no matched entry or appeal path.
    let out_of_scope = evaluate(
        &boundary,
        &list_forward,
        EnforcementPoint::Login,
        Some("CU"),
        &ids,
        &names,
        false,
        1_200,
    )
    .expect("out-of-scope evaluation succeeds");
    assert_eq!(out_of_scope.outcome, DecisionOutcome::Allow);
    assert_eq!(out_of_scope.matched_entry, None);
    assert_eq!(out_of_scope.appeal_path, None);
}

#[test]
fn cleared_by_removal_requires_prior_match_in_scope_and_current_non_match() {
    let boundary = sample_boundary("list-alpha");
    let current = sample_list("list-alpha", 9, 2_000, None);
    let empty = BTreeSet::new();
    let still_listed = str_set(&["ENT-100"]);

    // Matched previously, now absent in current version, and in-scope -> Cleared decision.
    let cleared = cleared_by_removal(
        &boundary,
        &current,
        EnforcementPoint::AccountCreation,
        true,
        None,
        &empty,
        &empty,
        2_500,
    )
    .expect("cleared_by_removal succeeds");
    assert_eq!(
        cleared,
        Some(SanctionsDecision {
            list: ListVersionRef {
                id: "list-alpha".to_owned(),
                version: 9,
            },
            point: EnforcementPoint::AccountCreation,
            outcome: DecisionOutcome::Cleared,
            matched_entry: None,
            appeal_path: None,
        })
    );

    // Did not match previously -> None.
    assert_eq!(
        cleared_by_removal(
            &boundary,
            &current,
            EnforcementPoint::AccountCreation,
            false,
            None,
            &empty,
            &empty,
            2_500,
        )
        .expect("no prior match"),
        None
    );

    // Still matches under current -> None (cannot clear an active match).
    assert_eq!(
        cleared_by_removal(
            &boundary,
            &current,
            EnforcementPoint::AccountCreation,
            true,
            None,
            &still_listed,
            &empty,
            2_500,
        )
        .expect("still matches"),
        None
    );

    // Out-of-scope enforcement point -> None.
    assert_eq!(
        cleared_by_removal(
            &boundary,
            &current,
            EnforcementPoint::BlobStorage,
            true,
            None,
            &empty,
            &empty,
            2_500,
        )
        .expect("out of scope"),
        None
    );
}

#[test]
fn serde_deny_unknown_fields_rejects_injected_fields_on_list_boundary_and_decision() {
    let shipped = ListSource::shipped();
    assert_eq!(
        shipped,
        ListSource::ShippedStartingPoint {
            label: ListSource::SHIPPED_LABEL.to_owned(),
        }
    );

    let list = sample_list("list-alpha", 1, 1_000, None);
    let mut list_val = serde_json::to_value(&list).expect("serialize list");
    list_val
        .as_object_mut()
        .expect("json object")
        .insert("injected".to_owned(), serde_json::json!(true));
    assert!(serde_json::from_value::<ListVersion>(list_val).is_err());

    let boundary = sample_boundary("list-alpha");
    let mut boundary_val = serde_json::to_value(&boundary).expect("serialize boundary");
    boundary_val
        .as_object_mut()
        .expect("json object")
        .insert("bypass".to_owned(), serde_json::json!(1));
    assert!(serde_json::from_value::<SanctionsBoundary>(boundary_val).is_err());

    let decision = SanctionsDecision {
        list: list.reference(),
        point: EnforcementPoint::AccountCreation,
        outcome: DecisionOutcome::Allow,
        matched_entry: None,
        appeal_path: None,
    };
    let mut dec_val = serde_json::to_value(&decision).expect("serialize decision");
    dec_val
        .as_object_mut()
        .expect("json object")
        .insert("extra".to_owned(), serde_json::json!("tamper"));
    assert!(serde_json::from_value::<SanctionsDecision>(dec_val).is_err());
}
