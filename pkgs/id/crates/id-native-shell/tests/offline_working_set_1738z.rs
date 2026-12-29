#![allow(missing_docs)]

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
fn observations_from_selected_response_maps_statuses_and_local_readback() -> Result<(), String> {
    let req = sample_request(&["doc-a", "doc-b", "doc-c", "doc-d"], 4, 256);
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
            status: SelectedStatus::Missing,
        },
    ];

    let mut live_records = BTreeMap::new();
    live_records.insert("doc-a".to_owned(), json!({"title": "alpha"}));
    live_records.insert("doc-b".to_owned(), json!({"title": "beta-v2"}));

    let mut locally_saved = BTreeMap::new();
    locally_saved.insert("doc-a".to_owned(), json!({"title": "alpha"}));
    locally_saved.insert("doc-b".to_owned(), json!({"title": "beta-v1"}));

    let observations =
        observations_from_selected_response(&req, &selection, &live_records, &locally_saved)?;
    assert_eq!(observations.len(), 4);
    assert_eq!(observations[0].authorization, Authorization::Granted);
    assert!(observations[0].locally_available);
    assert_eq!(observations[0].bytes, r#"{"title":"alpha"}"#.len());
    assert_eq!(observations[1].authorization, Authorization::Granted);
    assert!(!observations[1].locally_available);
    assert_eq!(observations[2].authorization, Authorization::Denied);
    assert_eq!(observations[2].bytes, 0);
    assert_eq!(observations[3].authorization, Authorization::Missing);

    let projected = plan(&req, &observations, false)?;
    assert_eq!(projected.status_for("doc-a"), Some(&Status::Ready));
    assert_eq!(projected.status_for("doc-b"), Some(&Status::Missing));
    assert_eq!(projected.status_for("doc-c"), Some(&Status::Denied));
    assert_eq!(projected.status_for("doc-d"), Some(&Status::Missing));
    assert_eq!(projected.ready_objects, 1);
    assert_eq!(projected.ready_bytes, r#"{"title":"alpha"}"#.len());
    assert!(!projected.is_all_ready());
    Ok(())
}

#[test]
fn observations_from_selected_response_fails_closed_on_mismatches() {
    let req = sample_request(&["first", "second"], 2, 128);
    let ordered = vec![
        SelectedOutcome {
            id: "first".to_owned(),
            status: SelectedStatus::Granted,
        },
        SelectedOutcome {
            id: "second".to_owned(),
            status: SelectedStatus::Denied,
        },
    ];
    let swapped = vec![ordered[1].clone(), ordered[0].clone()];

    let mut live = BTreeMap::new();
    live.insert("first".to_owned(), json!(1));
    let empty_saved = BTreeMap::new();

    assert!(observations_from_selected_response(&req, &swapped, &live, &empty_saved).is_err());

    let mut leaked_denied = live.clone();
    leaked_denied.insert("second".to_owned(), json!(2));
    assert!(
        observations_from_selected_response(&req, &ordered, &leaked_denied, &empty_saved).is_err()
    );

    let missing_granted = BTreeMap::new();
    assert!(
        observations_from_selected_response(&req, &ordered, &missing_granted, &empty_saved)
            .is_err()
    );

    let mut extra_saved = BTreeMap::new();
    extra_saved.insert("unrequested".to_owned(), json!(9));
    assert!(observations_from_selected_response(&req, &ordered, &live, &extra_saved).is_err());

    let over_limit = sample_request(&["first"], 1, 786_433);
    let one_outcome = vec![ordered[0].clone()];
    assert!(
        observations_from_selected_response(&over_limit, &one_outcome, &live, &empty_saved)
            .is_err()
    );
}

#[test]
fn plan_enforces_priority_order_object_and_byte_budgets() -> Result<(), String> {
    let req = sample_request(&["p1", "p2", "p3", "p4"], 2, 50);
    let observations = vec![
        Observation {
            id: "p1".to_owned(),
            authorization: Authorization::Granted,
            locally_available: true,
            bytes: 30,
        },
        Observation {
            id: "p2".to_owned(),
            authorization: Authorization::Granted,
            locally_available: true,
            bytes: 25,
        },
        Observation {
            id: "p3".to_owned(),
            authorization: Authorization::Granted,
            locally_available: true,
            bytes: 20,
        },
        Observation {
            id: "p4".to_owned(),
            authorization: Authorization::Granted,
            locally_available: true,
            bytes: 1,
        },
    ];

    let projected = plan(&req, &observations, false)?;
    assert_eq!(projected.status_for("p1"), Some(&Status::Ready));
    assert_eq!(projected.status_for("p2"), Some(&Status::OverBudget));
    assert_eq!(projected.status_for("p3"), Some(&Status::Ready));
    assert_eq!(projected.status_for("p4"), Some(&Status::OverBudget));
    assert_eq!(projected.ready_objects, 2);
    assert_eq!(projected.ready_bytes, 50);
    assert_eq!(projected.remaining_objects(), 0);
    assert_eq!(projected.remaining_bytes(), 0);
    assert_eq!(projected.count_with_status(&Status::Ready), 2);
    assert_eq!(projected.count_with_status(&Status::OverBudget), 2);
    assert!(!projected.is_all_ready());
    assert!(!projected.has_offline_unverified());
    Ok(())
}

#[test]
fn plan_offline_mode_and_presence_never_grant_readiness() -> Result<(), String> {
    let req = sample_request(&["alpha", "beta"], 2, 100);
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

    let offline_plan = plan(&req, &observations, true)?;
    assert_eq!(
        offline_plan.status_for("alpha"),
        Some(&Status::OfflineUnverified)
    );
    assert_eq!(offline_plan.status_for("beta"), Some(&Status::Missing));
    assert_eq!(offline_plan.ready_objects, 0);
    assert_eq!(offline_plan.ready_bytes, 0);
    assert!(offline_plan.has_offline_unverified());

    let presence = plan_offline_presence(&req, &["alpha".to_owned()])?;
    assert_eq!(
        presence.status_for("alpha"),
        Some(&Status::OfflineUnverified)
    );
    assert_eq!(presence.status_for("beta"), Some(&Status::Missing));
    assert_eq!(presence.remaining_objects(), 2);
    assert_eq!(presence.remaining_bytes(), 100);

    let too_many_bytes = sample_request(&["alpha"], 1, 786_433);
    assert!(plan_offline_presence(&too_many_bytes, &[]).is_err());
    Ok(())
}

#[test]
fn plan_rejects_invalid_request_and_observation_ids() {
    let empty_id_req = sample_request(&[""], 1, 64);
    assert!(plan(&empty_id_req, &[], false).is_err());

    let dup_req = sample_request(&["dup", "dup"], 2, 64);
    assert!(plan(&dup_req, &[], false).is_err());

    let valid_req = sample_request(&["ok"], 1, 64);
    let empty_obs = vec![Observation {
        id: String::new(),
        authorization: Authorization::Granted,
        locally_available: true,
        bytes: 4,
    }];
    assert!(plan(&valid_req, &empty_obs, false).is_err());

    let dup_obs = vec![
        Observation {
            id: "ok".to_owned(),
            authorization: Authorization::Granted,
            locally_available: true,
            bytes: 4,
        },
        Observation {
            id: "ok".to_owned(),
            authorization: Authorization::Denied,
            locally_available: false,
            bytes: 0,
        },
    ];
    assert!(plan(&valid_req, &dup_obs, false).is_err());
}
