//! Integration tests for `id_native_shell::offline_working_set`.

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
fn observations_from_selected_response_maps_statuses_bytes_and_local_match() -> Result<(), String> {
    let request = sample_request(&["doc-a", "doc-b", "doc-c", "doc-d"], 4, 256);
    let selection = vec![
        SelectedOutcome {
            id: "doc-a".to_owned(),
            status: SelectedStatus::Granted,
        },
        SelectedOutcome {
            id: "doc-b".to_owned(),
            status: SelectedStatus::Granted,
        },
        SelectedOutcome {
            id: "doc-c".to_owned(),
            status: SelectedStatus::Denied,
        },
        SelectedOutcome {
            id: "doc-d".to_owned(),
            status: SelectedStatus::OverBudget,
        },
    ];

    let val_a = json!({"k": "v"});
    let val_b = json!({"n": 42});
    let mut live_records = BTreeMap::new();
    live_records.insert("doc-a".to_owned(), val_a.clone());
    live_records.insert("doc-b".to_owned(), val_b);

    let mut locally_saved = BTreeMap::new();
    locally_saved.insert("doc-a".to_owned(), val_a);
    locally_saved.insert("doc-b".to_owned(), json!({"n": 99}));

    let observations =
        observations_from_selected_response(&request, &selection, &live_records, &locally_saved)?;
    assert_eq!(observations.len(), 4);

    assert_eq!(observations[0].id, "doc-a");
    assert_eq!(observations[0].authorization, Authorization::Granted);
    assert!(observations[0].locally_available);
    assert_eq!(observations[0].bytes, r#"{"k":"v"}"#.len());

    assert_eq!(observations[1].id, "doc-b");
    assert_eq!(observations[1].authorization, Authorization::Granted);
    assert!(!observations[1].locally_available);
    assert_eq!(observations[1].bytes, r#"{"n":42}"#.len());

    assert_eq!(observations[2].authorization, Authorization::Denied);
    assert_eq!(observations[2].bytes, 0);

    assert_eq!(observations[3].authorization, Authorization::OverBudget);
    assert_eq!(observations[3].bytes, 0);
    Ok(())
}

#[test]
fn observations_from_selected_response_rejects_mismatched_order_and_ungranted_values() {
    let request = sample_request(&["doc-a", "doc-b"], 2, 128);
    let wrong_order = vec![
        SelectedOutcome {
            id: "doc-b".to_owned(),
            status: SelectedStatus::Missing,
        },
        SelectedOutcome {
            id: "doc-a".to_owned(),
            status: SelectedStatus::Missing,
        },
    ];
    let empty = BTreeMap::new();
    assert!(observations_from_selected_response(&request, &wrong_order, &empty, &empty).is_err());

    let valid_selection = vec![
        SelectedOutcome {
            id: "doc-a".to_owned(),
            status: SelectedStatus::Granted,
        },
        SelectedOutcome {
            id: "doc-b".to_owned(),
            status: SelectedStatus::Denied,
        },
    ];
    // Granted ID missing from live_records must fail closed.
    assert!(
        observations_from_selected_response(&request, &valid_selection, &empty, &empty).is_err()
    );

    // Denied ID carrying a live value must fail closed.
    let mut leaked_live = BTreeMap::new();
    leaked_live.insert("doc-a".to_owned(), json!(1));
    leaked_live.insert("doc-b".to_owned(), json!(2));
    assert!(
        observations_from_selected_response(&request, &valid_selection, &leaked_live, &empty)
            .is_err()
    );

    // Unrequested ID in locally_saved must fail closed.
    let mut valid_live = BTreeMap::new();
    valid_live.insert("doc-a".to_owned(), json!(1));
    let mut extra_local = BTreeMap::new();
    extra_local.insert("doc-z".to_owned(), json!(3));
    assert!(
        observations_from_selected_response(
            &request,
            &valid_selection,
            &valid_live,
            &extra_local
        )
        .is_err()
    );
}

#[test]
fn plan_enforces_object_and_byte_budgets_in_request_order() -> Result<(), String> {
    let request = sample_request(&["first", "second", "third", "fourth"], 2, 30);
    let observations = vec![
        Observation {
            id: "first".to_owned(),
            authorization: Authorization::Granted,
            locally_available: true,
            bytes: 20,
        },
        Observation {
            id: "second".to_owned(),
            authorization: Authorization::Granted,
            locally_available: true,
            bytes: 15,
        },
        Observation {
            id: "third".to_owned(),
            authorization: Authorization::Granted,
            locally_available: true,
            bytes: 10,
        },
        Observation {
            id: "fourth".to_owned(),
            authorization: Authorization::Granted,
            locally_available: true,
            bytes: 1,
        },
    ];

    let projected = plan(&request, &observations, false)?;
    assert_eq!(projected.status_for("first"), Some(&Status::Ready));
    assert_eq!(projected.status_for("second"), Some(&Status::OverBudget));
    assert_eq!(projected.status_for("third"), Some(&Status::Ready));
    assert_eq!(projected.status_for("fourth"), Some(&Status::OverBudget));
    assert_eq!(projected.ready_objects, 2);
    assert_eq!(projected.ready_bytes, 30);
    assert_eq!(projected.remaining_objects(), 0);
    assert_eq!(projected.remaining_bytes(), 0);
    assert!(!projected.is_all_ready());
    Ok(())
}

#[test]
fn plan_offline_mode_downgrades_local_records_and_rejects_duplicate_ids() -> Result<(), String> {
    let request = sample_request(&["alpha", "beta"], 2, 100);
    let observations = vec![
        Observation {
            id: "alpha".to_owned(),
            authorization: Authorization::Granted,
            locally_available: true,
            bytes: 12,
        },
        Observation {
            id: "beta".to_owned(),
            authorization: Authorization::Granted,
            locally_available: false,
            bytes: 12,
        },
    ];

    let offline = plan(&request, &observations, true)?;
    assert_eq!(offline.status_for("alpha"), Some(&Status::OfflineUnverified));
    assert_eq!(offline.status_for("beta"), Some(&Status::Missing));
    assert_eq!(offline.ready_objects, 0);
    assert_eq!(offline.ready_bytes, 0);
    assert!(offline.has_offline_unverified());

    let dup_request = sample_request(&["alpha", "alpha"], 2, 100);
    assert!(plan(&dup_request, &observations, false).is_err());

    let empty_id_request = sample_request(&[""], 1, 100);
    assert!(plan(&empty_id_request, &[], false).is_err());

    let dup_obs = vec![
        Observation {
            id: "alpha".to_owned(),
            authorization: Authorization::Granted,
            locally_available: true,
            bytes: 4,
        },
        Observation {
            id: "alpha".to_owned(),
            authorization: Authorization::Denied,
            locally_available: false,
            bytes: 0,
        },
    ];
    assert!(plan(&request, &dup_obs, false).is_err());
    Ok(())
}

#[test]
fn plan_offline_presence_rejects_oversized_byte_budget_and_empty_request() {
    let empty_req = sample_request(&[], 1, 64);
    assert!(plan_offline_presence(&empty_req, &[]).is_err());

    let huge_bytes = sample_request(&["a"], 1, 786_433);
    assert!(plan_offline_presence(&huge_bytes, &[]).is_err());

    let ok_req = sample_request(&["a", "b"], 2, 786_432);
    assert!(plan_offline_presence(&ok_req, &["a".to_owned()]).is_ok());
}
