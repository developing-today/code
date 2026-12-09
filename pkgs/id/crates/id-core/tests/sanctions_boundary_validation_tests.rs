#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use std::collections::BTreeSet;
use id_core::boundary::EnforcementPoint;
use id_core::sanctions::{SanctionsBoundary, SanctionsError};

#[test]
fn sanctions_boundary_rejects_empty_required_fields() {
    let scope = BTreeSet::from([EnforcementPoint::Login]);
    assert_eq!(
        SanctionsBoundary::new(String::new(), scope.clone(), "appeal".into()),
        Err(SanctionsError::EmptyListId)
    );
    assert_eq!(
        SanctionsBoundary::new("list".into(), BTreeSet::new(), "appeal".into()),
        Err(SanctionsError::EmptyScope)
    );
    assert_eq!(
        SanctionsBoundary::new("list".into(), scope.clone(), String::new()),
        Err(SanctionsError::EmptyAppealPath)
    );
    let ok = SanctionsBoundary::new("list".into(), scope, "appeal".into()).unwrap();
    assert_eq!(ok.list_id, "list");
    assert!(!format!("{}", SanctionsError::EmptyScope).is_empty());
}
