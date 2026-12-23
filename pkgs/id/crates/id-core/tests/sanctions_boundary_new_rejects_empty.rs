#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::boundary::EnforcementPoint;
use id_core::sanctions::{SanctionsBoundary, SanctionsError};

#[test]
fn sanctions_boundary_new_enforces_non_empty_invariants() {
    let scope = BTreeSet::from([EnforcementPoint::AccountCreation]);

    assert_eq!(
        SanctionsBoundary::new(
            String::new(),
            scope.clone(),
            String::from("mailto:appeals@example.org")
        ),
        Err(SanctionsError::EmptyListId)
    );
    assert_eq!(
        SanctionsBoundary::new(
            String::from("op-list"),
            BTreeSet::new(),
            String::from("mailto:appeals@example.org")
        ),
        Err(SanctionsError::EmptyScope)
    );
    assert_eq!(
        SanctionsBoundary::new(String::from("op-list"), scope.clone(), String::new()),
        Err(SanctionsError::EmptyAppealPath)
    );

    let ok = SanctionsBoundary::new(
        String::from("op-list"),
        scope.clone(),
        String::from("mailto:appeals@example.org"),
    )
    .unwrap();
    assert_eq!(ok.list_id, "op-list");
    assert_eq!(ok.scope, scope);
    assert_eq!(ok.appeal_path, "mailto:appeals@example.org");
}
