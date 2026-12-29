//! Integration tests for `id_native_shell::offline_working_set` covering
//! request-scoped readiness projection, object/byte budget enforcement,
//! fail-closed response validation, and offline presence planning.
//!
//! Refs #788.

use std::collections::BTreeMap;

use id_native_shell::offline_working_set::{
    Authorization, Observation, Request, SelectedOutcome, SelectedStatus, Status,
    observations_from_selected_response, plan, plan_offline_presence,
};

#[test]
fn plan_enforces_priority_order_budgets_and_helper_counters() -> Result<(), String> {
    let request = Request {
        ids: vec![
            "rec-1".to_owned(),
            "rec-2".to_owned(),
            "rec-3".to_owned(),
            "rec-4".to_owned(),
        ],
        max_objects: 2,
        max_bytes: 100,
    };
    let observations = vec![
        Observation {
            id: "rec-1".to_owned(),
            authorization: Authorization::Granted,
            locally_available: true,
            bytes: 60,
        },
        Observation {
            id: "rec-2".to_owned(),
            authorization: Authorization::Denied,
            locally_available: true,
            bytes: 10,
        },
        Observation {
            id: "rec-3".to_owned(),
            authorization: Authorization::Granted,
            locally_available: true,
            bytes: 50, // 60 + 50 > 100 -> OverBudget
        },
        Observation {
            id: "rec-4".to_owned(),
            authorization: Authorization::Granted,
            locally_available: true,
            bytes: 30, // 60 + 30 <= 100 and 2 <= max_objects -> Ready
        },
    ];

    let projected = plan(&request, &observations, false)?;
    assert_eq!(projected.requested_objects, 4);
    assert_eq!(projected.ready_objects, 2);
    assert_eq!(projected.ready_bytes, 90);
    assert_eq!(projected.remaining_objects(), 0);
    assert_eq!(projected.remaining_bytes(), 10);
    assert!(!projected.is_all_ready());
    assert!(!projected.has_offline_unverified());
    assert_eq!(projected.status_for("rec-1"), Some(&Status::Ready));
    assert_eq!(projected.status_for("rec-2"), Some(&Status::Denied));
    assert_eq!(projected.status_for("rec-3"), Some(&Status::OverBudget));
    assert_eq!(projected.status_for("rec-4"), Some(&Status::Ready));
    assert_eq!(projected.status_for("unknown"), None);
    assert_eq!(projected.count_with_status(&Status::Ready), 2);
    assert_eq!(projected.count_with_status(&Status::Denied), 1);
    assert_eq!(projected.count_with_status(&Status::OverBudget), 1);
    assert!(Status::Ready.is_ready());
    assert!(!Status::OfflineUnverified.is_ready());
    assert!(Status::OfflineUnverified.is_offline_unverified());
    Ok(())
}

#[test]
fn offline_presence_marks_saved_records_unverified_and_missing_records_missing(
) -> Result<(), String> {
    let request = Request {
        ids: vec!["doc-a".to_owned(), "doc-b".to_owned()],
        max_objects: 5,
        max_bytes: 1_024,
    };
    // On main the readback must be scoped to the request: an
    // out-of-request ID is a hard error, not ignored
    // (offline_working_set.rs plan_offline_presence).
    assert!(
        plan_offline_presence(
            &request,
            &["doc-a".to_owned(), "unrelated".to_owned()]
        )
        .is_err()
    );
    let saved = vec!["doc-a".to_owned()];

    let offline_plan = plan_offline_presence(&request, &saved)?;
    assert_eq!(offline_plan.ready_objects, 0);
    assert_eq!(offline_plan.ready_bytes, 0);
    assert!(offline_plan.has_offline_unverified());
    assert_eq!(
        offline_plan.status_for("doc-a"),
        Some(&Status::OfflineUnverified)
    );
    assert_eq!(offline_plan.status_for("doc-b"), Some(&Status::Missing));
    assert_eq!(offline_plan.status_for("unrelated"), None);
    Ok(())
}

#[test]
fn observations_from_selected_response_fails_closed_on_mismatched_or_duplicate_ids() {
    let request = Request {
        ids: vec!["a".to_owned(), "b".to_owned()],
        max_objects: 2,
        max_bytes: 512,
    };
    let selection = vec![
        SelectedOutcome {
            id: "a".to_owned(),
            status: SelectedStatus::Granted,
        },
        SelectedOutcome {
            id: "b".to_owned(),
            status: SelectedStatus::Denied,
        },
    ];

    // Live response carrying a value for a Denied ID must fail closed.
    let mut leaked_live = BTreeMap::new();
    leaked_live.insert("a".to_owned(), serde_json::json!({"ok": true}));
    leaked_live.insert("b".to_owned(), serde_json::json!({"secret": true}));
    let local = BTreeMap::new();
    assert!(observations_from_selected_response(&request, &selection, &leaked_live, &local).is_err());

    // Duplicate request IDs must fail closed in plan().
    let dup_request = Request {
        ids: vec!["a".to_owned(), "a".to_owned()],
        max_objects: 2,
        max_bytes: 512,
    };
    assert!(plan(&dup_request, &[], false).is_err());
}
