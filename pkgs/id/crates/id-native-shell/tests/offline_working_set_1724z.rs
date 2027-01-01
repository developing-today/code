//! Additive request-scoped offline working-set readiness and budget tests for
//! `id-native-shell::offline_working_set` (`Refs #788`).

use std::collections::BTreeMap;

use id_native_shell::offline_working_set::{
    Authorization, Observation, Request, SelectedOutcome, SelectedStatus, Status,
    observations_from_selected_response, plan, plan_offline_presence,
};
use serde_json::json;

#[test]
fn selected_response_validation_fails_closed_on_order_and_value_mismatches() {
    let request = Request {
        ids: vec!["rec-a".to_owned(), "rec-b".to_owned()],
        max_objects: 2,
        max_bytes: 1024,
    };

    // Out-of-order selection IDs fail closed.
    let reversed = vec![
        SelectedOutcome {
            id: "rec-b".to_owned(),
            status: SelectedStatus::Granted,
        },
        SelectedOutcome {
            id: "rec-a".to_owned(),
            status: SelectedStatus::Denied,
        },
    ];
    let mut live = BTreeMap::new();
    live.insert("rec-b".to_owned(), json!({"v": 1}));
    let saved = live.clone();
    assert!(observations_from_selected_response(&request, &reversed, &live, &saved).is_err());

    // Live record carried for a denied ID fails closed.
    let selection = vec![
        SelectedOutcome {
            id: "rec-a".to_owned(),
            status: SelectedStatus::Granted,
        },
        SelectedOutcome {
            id: "rec-b".to_owned(),
            status: SelectedStatus::Denied,
        },
    ];
    let mut leaked_live = BTreeMap::new();
    leaked_live.insert("rec-a".to_owned(), json!({"v": 1}));
    leaked_live.insert("rec-b".to_owned(), json!({"secret": true}));
    assert!(
        observations_from_selected_response(&request, &selection, &leaked_live, &BTreeMap::new())
            .is_err()
    );

    // Local readback carrying an unrequested ID fails closed.
    let mut valid_live = BTreeMap::new();
    valid_live.insert("rec-a".to_owned(), json!({"v": 1}));
    let mut extra_saved = valid_live.clone();
    extra_saved.insert("rec-outside".to_owned(), json!({"v": 2}));
    assert!(
        observations_from_selected_response(&request, &selection, &valid_live, &extra_saved)
            .is_err()
    );
}

#[test]
fn live_plan_enforces_object_and_byte_budgets_deterministically() -> Result<(), String> {
    let request = Request {
        ids: vec![
            "rec-1".to_owned(),
            "rec-2".to_owned(),
            "rec-3".to_owned(),
            "rec-4".to_owned(),
        ],
        max_objects: 2,
        max_bytes: 16,
    };

    let selection = vec![
        SelectedOutcome {
            id: "rec-1".to_owned(),
            status: SelectedStatus::Granted,
        },
        SelectedOutcome {
            id: "rec-2".to_owned(),
            status: SelectedStatus::Granted,
        },
        SelectedOutcome {
            id: "rec-3".to_owned(),
            status: SelectedStatus::Granted,
        },
        SelectedOutcome {
            id: "rec-4".to_owned(),
            status: SelectedStatus::Denied,
        },
    ];

    // Compact JSON for {"k":1} is 7 bytes; {"payload":"abcdefghij"} is 24 bytes (> 9 remaining).
    let mut live = BTreeMap::new();
    live.insert("rec-1".to_owned(), json!({"k": 1}));
    live.insert("rec-2".to_owned(), json!({"payload": "abcdefghij"}));
    live.insert("rec-3".to_owned(), json!({"k": 3}));

    let mut saved = BTreeMap::new();
    saved.insert("rec-1".to_owned(), json!({"k": 1}));
    saved.insert("rec-2".to_owned(), json!({"payload": "abcdefghij"}));
    // rec-3 has stale local bytes -> locally_available = false -> Missing.
    saved.insert("rec-3".to_owned(), json!({"k": 999}));

    let observations = observations_from_selected_response(&request, &selection, &live, &saved)?;
    assert_eq!(observations.len(), 4);
    assert_eq!(observations[0].bytes, 7);
    assert!(observations[0].locally_available);
    assert!(!observations[2].locally_available);

    let projection = plan(&request, &observations, false)?;
    assert_eq!(projection.requested_objects, 4);
    assert_eq!(projection.ready_objects, 1);
    assert_eq!(projection.ready_bytes, 7);
    assert_eq!(projection.remaining_objects(), 1);
    assert_eq!(projection.remaining_bytes(), 9);
    assert!(!projection.is_all_ready());
    assert!(!projection.has_offline_unverified());
    assert_eq!(projection.status_for("rec-1"), Some(&Status::Ready));
    assert_eq!(projection.status_for("rec-2"), Some(&Status::OverBudget));
    assert_eq!(projection.status_for("rec-3"), Some(&Status::Missing));
    assert_eq!(projection.status_for("rec-4"), Some(&Status::Denied));
    assert_eq!(projection.count_with_status(&Status::Ready), 1);
    assert_eq!(projection.count_with_status(&Status::OverBudget), 1);
    assert_eq!(projection.count_with_status(&Status::Missing), 1);
    assert_eq!(projection.count_with_status(&Status::Denied), 1);
    Ok(())
}

#[test]
fn offline_presence_marks_saved_ids_unverified_without_spending_ready_budget() -> Result<(), String>
{
    let request = Request {
        ids: vec!["doc-1".to_owned(), "doc-2".to_owned()],
        max_objects: 2,
        max_bytes: 512,
    };

    let offline_plan = plan_offline_presence(&request, &["doc-1".to_owned()])?;
    assert_eq!(offline_plan.ready_objects, 0);
    assert_eq!(offline_plan.ready_bytes, 0);
    assert!(!offline_plan.is_all_ready());
    assert!(offline_plan.has_offline_unverified());
    assert_eq!(
        offline_plan.status_for("doc-1"),
        Some(&Status::OfflineUnverified)
    );
    assert_eq!(offline_plan.status_for("doc-2"), Some(&Status::Missing));

    // Unknown saved ID is rejected.
    assert!(plan_offline_presence(&request, &["doc-unknown".to_owned()]).is_err());

    // Direct all-ready check when both observations are granted, local, and within budget.
    let all_ready_obs = vec![
        Observation {
            id: "doc-1".to_owned(),
            authorization: Authorization::Granted,
            locally_available: true,
            bytes: 64,
        },
        Observation {
            id: "doc-2".to_owned(),
            authorization: Authorization::Granted,
            locally_available: true,
            bytes: 128,
        },
    ];
    let ready_plan = plan(&request, &all_ready_obs, false)?;
    assert!(ready_plan.is_all_ready());
    assert_eq!(ready_plan.ready_objects, 2);
    assert_eq!(ready_plan.ready_bytes, 192);
    assert_eq!(ready_plan.remaining_objects(), 0);
    assert_eq!(ready_plan.remaining_bytes(), 320);
    Ok(())
}
