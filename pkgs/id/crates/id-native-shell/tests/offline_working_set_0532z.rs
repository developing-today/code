//! Regression tests for request-scoped offline working set readiness planning
//! in `id-native-shell` (#788).

use std::collections::BTreeMap;

use id_native_shell::offline_working_set::{
    Authorization, Observation, Request, SelectedOutcome, SelectedStatus, Status,
    observations_from_selected_response, plan, plan_offline_presence,
};
use serde_json::json;

fn sample_request(ids: &[&str], max_objects: usize, max_bytes: usize) -> Request {
    Request {
        ids: ids.iter().map(|id| (*id).to_owned()).collect(),
        max_objects,
        max_bytes,
    }
}

#[test]
fn observations_fail_closed_on_mismatched_order_or_extra_values() {
    let req = sample_request(&["doc/a", "doc/b"], 2, 1024);

    // Wrong order
    let wrong_order = vec![
        SelectedOutcome {
            id: "doc/b".to_owned(),
            status: SelectedStatus::Missing,
        },
        SelectedOutcome {
            id: "doc/a".to_owned(),
            status: SelectedStatus::Missing,
        },
    ];
    assert!(
        observations_from_selected_response(&req, &wrong_order, &BTreeMap::new(), &BTreeMap::new())
            .is_err()
    );

    // Live record supplied for a Denied ID must fail closed.
    let denied = vec![
        SelectedOutcome {
            id: "doc/a".to_owned(),
            status: SelectedStatus::Denied,
        },
        SelectedOutcome {
            id: "doc/b".to_owned(),
            status: SelectedStatus::Missing,
        },
    ];
    let mut leaked_live = BTreeMap::new();
    leaked_live.insert("doc/a".to_owned(), json!({"secret": true}));
    assert!(
        observations_from_selected_response(&req, &denied, &leaked_live, &BTreeMap::new()).is_err()
    );

    // Granted ID without a live record value must fail closed.
    let granted_missing_val = vec![
        SelectedOutcome {
            id: "doc/a".to_owned(),
            status: SelectedStatus::Granted,
        },
        SelectedOutcome {
            id: "doc/b".to_owned(),
            status: SelectedStatus::Missing,
        },
    ];
    assert!(
        observations_from_selected_response(
            &req,
            &granted_missing_val,
            &BTreeMap::new(),
            &BTreeMap::new()
        )
        .is_err()
    );

    // Extra locally_saved key outside request must fail closed.
    let mut extra_local = BTreeMap::new();
    extra_local.insert("doc/outside".to_owned(), json!(1));
    assert!(
        observations_from_selected_response(&req, &denied, &BTreeMap::new(), &extra_local).is_err()
    );
}

#[test]
fn observations_count_compact_json_bytes_and_verify_local_readback_equality() -> Result<(), String> {
    let req = sample_request(&["doc/a", "doc/b"], 2, 1024);
    let selection = vec![
        SelectedOutcome {
            id: "doc/a".to_owned(),
            status: SelectedStatus::Granted,
        },
        SelectedOutcome {
            id: "doc/b".to_owned(),
            status: SelectedStatus::Granted,
        },
    ];
    let mut live = BTreeMap::new();
    live.insert("doc/a".to_owned(), json!({"k": "v"}));
    live.insert("doc/b".to_owned(), json!([1, 2, 3]));

    let mut local = BTreeMap::new();
    local.insert("doc/a".to_owned(), json!({"k": "v"}));
    // Stale local copy for doc/b does not match live value.
    local.insert("doc/b".to_owned(), json!([1, 2, 99]));

    let obs = observations_from_selected_response(&req, &selection, &live, &local)?;
    assert_eq!(obs.len(), 2);
    assert_eq!(obs[0].id, "doc/a");
    assert_eq!(obs[0].authorization, Authorization::Granted);
    assert!(obs[0].locally_available);
    assert_eq!(obs[0].bytes, r#"{"k":"v"}"#.len());

    assert_eq!(obs[1].id, "doc/b");
    assert_eq!(obs[1].authorization, Authorization::Granted);
    assert!(!obs[1].locally_available);
    assert_eq!(obs[1].bytes, "[1,2,3]".len());
    Ok(())
}

#[test]
fn online_plan_enforces_priority_byte_and_object_budgets() -> Result<(), String> {
    let req = sample_request(&["a", "b", "c", "d", "e"], 2, 100);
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
            bytes: 40,
        },
        Observation {
            id: "d".to_owned(),
            authorization: Authorization::Granted,
            locally_available: true,
            bytes: 1,
        },
        Observation {
            id: "e".to_owned(),
            authorization: Authorization::Denied,
            locally_available: true,
            bytes: 10,
        },
    ];

    let projected = plan(&req, &observations, false)?;
    assert_eq!(projected.status_for("a"), Some(&Status::Ready));
    // "b" exceeds remaining 40 bytes -> OverBudget.
    assert_eq!(projected.status_for("b"), Some(&Status::OverBudget));
    // "c" fits remaining 40 bytes and fills the 2nd object slot -> Ready.
    assert_eq!(projected.status_for("c"), Some(&Status::Ready));
    // "d" exceeds max_objects (2) -> OverBudget.
    assert_eq!(projected.status_for("d"), Some(&Status::OverBudget));
    // "e" is Denied.
    assert_eq!(projected.status_for("e"), Some(&Status::Denied));

    assert_eq!(projected.requested_objects, 5);
    assert_eq!(projected.ready_objects, 2);
    assert_eq!(projected.ready_bytes, 100);
    assert_eq!(projected.remaining_objects(), 0);
    assert_eq!(projected.remaining_bytes(), 0);
    assert_eq!(projected.count_with_status(&Status::Ready), 2);
    assert_eq!(projected.count_with_status(&Status::OverBudget), 2);
    assert_eq!(projected.count_with_status(&Status::Denied), 1);
    assert!(!projected.is_all_ready());
    assert!(!projected.has_offline_unverified());
    Ok(())
}

#[test]
fn offline_mode_and_presence_helper_never_report_ready() -> Result<(), String> {
    let req = sample_request(&["doc/1", "doc/2"], 2, 512);
    let observations = vec![
        Observation {
            id: "doc/1".to_owned(),
            authorization: Authorization::Granted,
            locally_available: true,
            bytes: 32,
        },
        Observation {
            id: "doc/2".to_owned(),
            authorization: Authorization::Granted,
            locally_available: false,
            bytes: 32,
        },
    ];

    let offline_plan = plan(&req, &observations, true)?;
    assert_eq!(
        offline_plan.status_for("doc/1"),
        Some(&Status::OfflineUnverified)
    );
    assert_eq!(offline_plan.status_for("doc/2"), Some(&Status::Missing));
    assert_eq!(offline_plan.ready_objects, 0);
    assert_eq!(offline_plan.ready_bytes, 0);
    assert!(offline_plan.has_offline_unverified());
    assert!(!offline_plan.is_all_ready());

    let presence = plan_offline_presence(&req, &["doc/1".to_owned()])?;
    assert_eq!(presence, offline_plan);
    assert!(Status::Ready.is_ready());
    assert!(!Status::OfflineUnverified.is_ready());
    assert!(Status::OfflineUnverified.is_offline_unverified());
    assert!(!Status::Missing.is_offline_unverified());
    Ok(())
}
