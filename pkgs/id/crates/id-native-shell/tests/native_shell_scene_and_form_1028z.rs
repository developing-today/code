#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_native_shell::offline_working_set::{
    Request, SelectedOutcome, SelectedStatus, Status, observations_from_selected_response,
    plan_offline_presence,
};
use serde_json::json;

fn sample_request() -> Request {
    Request {
        ids: vec!["rec-a".to_owned(), "rec-b".to_owned()],
        max_objects: 2,
        max_bytes: 1024,
    }
}

#[test]
fn observations_fail_closed_on_id_mismatch_and_ungranted_payloads() {
    let req = sample_request();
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

    // Missing live record for a granted ID must fail closed.
    let empty_live = BTreeMap::new();
    let empty_local = BTreeMap::new();
    assert!(
        observations_from_selected_response(&req, &selection, &empty_live, &empty_local).is_err()
    );

    // Payload present for a denied ID must fail closed.
    let leaked_live = BTreeMap::from([
        ("rec-a".to_owned(), json!({"v": 1})),
        ("rec-b".to_owned(), json!({"secret": true})),
    ]);
    assert!(
        observations_from_selected_response(&req, &selection, &leaked_live, &empty_local).is_err()
    );

    // Valid granted-only live payload succeeds and tracks local readback match.
    let valid_live = BTreeMap::from([("rec-a".to_owned(), json!({"v": 1}))]);
    let valid_local = BTreeMap::from([("rec-a".to_owned(), json!({"v": 1}))]);
    let obs =
        observations_from_selected_response(&req, &selection, &valid_live, &valid_local).unwrap();
    assert_eq!(obs.len(), 2);
    assert!(obs[0].locally_available);
    assert!(obs[0].bytes > 0);
    assert!(!obs[1].locally_available);
    assert_eq!(obs[1].bytes, 0);
}

#[test]
fn plan_offline_presence_marks_saved_ids_unverified_and_rejects_foreign_ids() {
    let req = sample_request();
    let saved = vec!["rec-a".to_owned()];
    let plan = plan_offline_presence(&req, &saved).unwrap();
    assert_eq!(plan.requested_objects, 2);
    assert_eq!(plan.ready_objects, 0);
    assert_eq!(plan.ready_bytes, 0);
    assert_eq!(plan.remaining_objects(), 2);
    assert_eq!(plan.remaining_bytes(), 1024);
    assert!(!plan.is_all_ready());
    assert!(plan.has_offline_unverified());
    assert_eq!(plan.status_for("rec-a"), Some(&Status::OfflineUnverified));
    assert_eq!(plan.status_for("rec-b"), Some(&Status::Missing));

    // Foreign readback ID outside the declared request must fail closed.
    let foreign = vec!["rec-other".to_owned()];
    assert!(plan_offline_presence(&req, &foreign).is_err());
}
