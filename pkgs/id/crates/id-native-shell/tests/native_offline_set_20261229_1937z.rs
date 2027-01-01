//! Integration tests for `id-native-shell` request-scoped offline working-set
//! readiness projection, live response verification, and budget enforcement
//! (Refs #788, #5582, #10235).

use std::collections::BTreeMap;

use id_native_shell::offline_working_set::{
    Authorization, Observation, Request, SelectedOutcome, SelectedStatus, Status,
    observations_from_selected_response, plan, plan_offline_presence,
};
use serde_json::json;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn sample_request(ids: &[&str], max_objects: usize, max_bytes: usize) -> Request {
    Request {
        ids: ids.iter().map(|id| (*id).to_owned()).collect(),
        max_objects,
        max_bytes,
    }
}

#[test]
fn observations_from_selected_response_verifies_order_grants_and_local_match() -> TestResult {
    let request = sample_request(&["doc-1", "doc-2", "doc-3"], 3, 4_096);
    let selection = vec![
        SelectedOutcome {
            id: "doc-1".to_owned(),
            status: SelectedStatus::Granted,
        },
        SelectedOutcome {
            id: "doc-2".to_owned(),
            status: SelectedStatus::Denied,
        },
        SelectedOutcome {
            id: "doc-3".to_owned(),
            status: SelectedStatus::Missing,
        },
    ];

    let mut live_records = BTreeMap::new();
    live_records.insert("doc-1".to_owned(), json!({"title": "alpha"}));

    let mut locally_saved = BTreeMap::new();
    locally_saved.insert("doc-1".to_owned(), json!({"title": "alpha"}));

    let observations =
        observations_from_selected_response(&request, &selection, &live_records, &locally_saved)?;
    assert_eq!(observations.len(), 3);
    assert_eq!(observations[0].authorization, Authorization::Granted);
    assert!(observations[0].locally_available);
    assert!(observations[0].bytes > 0);
    assert_eq!(observations[1].authorization, Authorization::Denied);
    assert_eq!(observations[1].bytes, 0);
    assert_eq!(observations[2].authorization, Authorization::Missing);

    // Extra live record for a non-granted ID must fail closed.
    let mut leaked_live = live_records.clone();
    leaked_live.insert("doc-2".to_owned(), json!({"secret": true}));
    assert!(
        observations_from_selected_response(&request, &selection, &leaked_live, &locally_saved)
            .is_err()
    );

    // Out-of-order selection must fail closed.
    let mut reordered = selection.clone();
    reordered.swap(0, 1);
    assert!(
        observations_from_selected_response(&request, &reordered, &live_records, &locally_saved)
            .is_err()
    );
    Ok(())
}

#[test]
fn plan_enforces_priority_order_object_and_byte_budgets() -> TestResult {
    let request = sample_request(&["a", "b", "c", "d"], 2, 100);
    let observations = vec![
        Observation {
            id: "a".to_owned(),
            authorization: Authorization::Granted,
            locally_available: true,
            bytes: 60,
        },
        Observation {
            id: "b".to_owned(),
            authorization: Authorization::Granted,
            locally_available: true,
            bytes: 50,
        },
        Observation {
            id: "c".to_owned(),
            authorization: Authorization::Granted,
            locally_available: true,
            bytes: 30,
        },
        Observation {
            id: "d".to_owned(),
            authorization: Authorization::Granted,
            locally_available: true,
            bytes: 5,
        },
    ];

    let projected = plan(&request, &observations, false)?;
    // "a" (60B) fits -> Ready; "b" (50B) exceeds remaining 40B -> OverBudget;
    // "c" (30B) fits remaining 40B and fills max_objects (2) -> Ready;
    // "d" (5B) exceeds max_objects -> OverBudget.
    assert_eq!(projected.status_for("a"), Some(&Status::Ready));
    assert_eq!(projected.status_for("b"), Some(&Status::OverBudget));
    assert_eq!(projected.status_for("c"), Some(&Status::Ready));
    assert_eq!(projected.status_for("d"), Some(&Status::OverBudget));
    assert_eq!(projected.ready_objects, 2);
    assert_eq!(projected.ready_bytes, 90);
    assert_eq!(projected.remaining_objects(), 0);
    assert_eq!(projected.remaining_bytes(), 10);
    assert_eq!(projected.count_with_status(&Status::Ready), 2);
    assert_eq!(projected.count_with_status(&Status::OverBudget), 2);
    assert!(!projected.is_all_ready());
    assert!(!projected.has_offline_unverified());
    Ok(())
}

#[test]
fn plan_offline_presence_marks_saved_ids_unverified_without_consuming_budget() -> TestResult {
    let request = sample_request(&["rec-1", "rec-2", "rec-3"], 3, 2_048);
    let saved_ids = vec!["rec-1".to_owned(), "rec-3".to_owned()];

    let offline_plan = plan_offline_presence(&request, &saved_ids)?;
    assert_eq!(
        offline_plan.status_for("rec-1"),
        Some(&Status::OfflineUnverified)
    );
    assert_eq!(offline_plan.status_for("rec-2"), Some(&Status::Missing));
    assert_eq!(
        offline_plan.status_for("rec-3"),
        Some(&Status::OfflineUnverified)
    );
    assert_eq!(offline_plan.ready_objects, 0);
    assert_eq!(offline_plan.ready_bytes, 0);
    assert!(offline_plan.has_offline_unverified());
    assert!(!offline_plan.is_all_ready());

    // Readback containing an ID outside the request fails closed.
    let rogue = vec!["rec-1".to_owned(), "unrequested".to_owned()];
    assert!(plan_offline_presence(&request, &rogue).is_err());

    // Duplicate IDs in request fail closed.
    let dup_req = sample_request(&["rec-1", "rec-1"], 2, 1_024);
    assert!(plan_offline_presence(&dup_req, &["rec-1".to_owned()]).is_err());
    Ok(())
}
