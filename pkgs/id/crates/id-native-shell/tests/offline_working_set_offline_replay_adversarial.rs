//! Defensive offline-replay adversarial tests for `id_native_shell::offline_working_set` (#28001).
//!
//! Covers fail-closed `selected_records` order/value/scope validation, tampered
//! local readback rejection, offline downgrade of prior grants, deterministic
//! priority-ordered budget accounting, portable selection boundary enforcement,
//! and exact compact JSON byte counting without payload leakage.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_native_shell::offline_working_set::{
    Authorization, Observation, Plan, Request, SelectedOutcome, SelectedStatus, Status,
    observations_from_selected_response, plan, plan_offline_presence,
};
use serde_json::json;

fn sample_request() -> Request {
    Request {
        ids: vec!["a".to_owned(), "b".to_owned()],
        max_objects: 2,
        max_bytes: 128,
    }
}

#[test]
fn offline_replay_selected_response_order_leakage_and_value_mismatch_fail_closed() {
    let req = sample_request();
    let valid_selection = vec![
        SelectedOutcome {
            id: "a".to_owned(),
            status: SelectedStatus::Granted,
        },
        SelectedOutcome {
            id: "b".to_owned(),
            status: SelectedStatus::Denied,
        },
    ];
    let mut live = BTreeMap::new();
    live.insert("a".to_owned(), json!({"k": 1}));
    let mut local = BTreeMap::new();
    local.insert("a".to_owned(), json!({"k": 1}));

    // Reordered selection must fail closed.
    let reordered = vec![valid_selection[1].clone(), valid_selection[0].clone()];
    assert!(observations_from_selected_response(&req, &reordered, &live, &local).is_err());

    // Value attached to a Denied ID must fail closed.
    let mut leaked_live = live.clone();
    leaked_live.insert("b".to_owned(), json!({"secret": true}));
    assert!(
        observations_from_selected_response(&req, &valid_selection, &leaked_live, &local).is_err()
    );

    // Unrequested ID in live_records or locally_saved must fail closed.
    let mut extra_local = local.clone();
    extra_local.insert("unrequested".to_owned(), json!(1));
    assert!(
        observations_from_selected_response(&req, &valid_selection, &live, &extra_local).is_err()
    );

    // Granted outcome missing its live_records entry must fail closed.
    let empty_live = BTreeMap::new();
    assert!(
        observations_from_selected_response(&req, &valid_selection, &empty_live, &local).is_err()
    );

    // Tampered local readback value must never become Ready: locally_available is false -> Missing.
    let mut tampered_local = BTreeMap::new();
    tampered_local.insert("a".to_owned(), json!({"k": 999}));
    let obs = observations_from_selected_response(&req, &valid_selection, &live, &tampered_local)
        .unwrap();
    assert!(!obs[0].locally_available);
    let projected = plan(&req, &obs, false).unwrap();
    assert_eq!(projected.status_for("a"), Some(&Status::Missing));
    assert_eq!(projected.status_for("b"), Some(&Status::Denied));
    assert_eq!(projected.ready_objects, 0);
    assert_eq!(projected.ready_bytes, 0);
}

#[test]
fn offline_replay_offline_flag_overrides_prior_grants_and_never_consumes_ready_budget() {
    let req = sample_request();
    let observations = vec![
        Observation {
            id: "a".to_owned(),
            authorization: Authorization::Granted,
            locally_available: true,
            bytes: 16,
        },
        Observation {
            id: "b".to_owned(),
            authorization: Authorization::Granted,
            locally_available: false,
            bytes: 16,
        },
    ];

    let offline_plan = plan(&req, &observations, true).unwrap();
    assert_eq!(
        offline_plan.status_for("a"),
        Some(&Status::OfflineUnverified)
    );
    assert_eq!(offline_plan.status_for("b"), Some(&Status::Missing));
    assert_eq!(offline_plan.ready_objects, 0);
    assert_eq!(offline_plan.ready_bytes, 0);
    assert!(!offline_plan.is_all_ready());
    assert!(offline_plan.has_offline_unverified());

    // Saving every requested ID offline still never claims Ready.
    let presence = plan_offline_presence(&req, &["a".to_owned(), "b".to_owned()]).unwrap();
    assert_eq!(presence.count_with_status(&Status::OfflineUnverified), 2);
    assert_eq!(presence.ready_objects, 0);
    assert_eq!(presence.ready_bytes, 0);
    assert!(!presence.is_all_ready());
}

#[test]
fn offline_replay_deterministic_priority_budget_and_object_cap_boundaries() {
    let req = Request {
        ids: vec![
            "first".to_owned(),
            "second".to_owned(),
            "third".to_owned(),
            "fourth".to_owned(),
        ],
        max_objects: 2,
        max_bytes: 20,
    };
    let observations = vec![
        Observation {
            id: "first".to_owned(),
            authorization: Authorization::Granted,
            locally_available: true,
            bytes: 15,
        },
        Observation {
            id: "second".to_owned(),
            authorization: Authorization::Granted,
            locally_available: true,
            bytes: 10,
        },
        Observation {
            id: "third".to_owned(),
            authorization: Authorization::Granted,
            locally_available: true,
            bytes: 5,
        },
        Observation {
            id: "fourth".to_owned(),
            authorization: Authorization::Granted,
            locally_available: true,
            bytes: 0,
        },
    ];

    let projected = plan(&req, &observations, false).unwrap();
    assert_eq!(projected.status_for("first"), Some(&Status::Ready));
    assert_eq!(projected.status_for("second"), Some(&Status::OverBudget));
    assert_eq!(projected.status_for("third"), Some(&Status::Ready));
    assert_eq!(projected.status_for("fourth"), Some(&Status::OverBudget));
    assert_eq!(projected.ready_objects, 2);
    assert_eq!(projected.ready_bytes, 20);
    assert_eq!(projected.remaining_objects(), 0);
    assert_eq!(projected.remaining_bytes(), 0);
    assert_eq!(projected.count_with_status(&Status::OverBudget), 2);
    assert!(!projected.is_all_ready());
}

#[test]
fn offline_replay_request_bounds_and_duplicate_id_validation() {
    // Empty request IDs must fail closed in plan_offline_presence.
    let empty_req = Request {
        ids: Vec::new(),
        max_objects: 1,
        max_bytes: 64,
    };
    assert!(plan_offline_presence(&empty_req, &[]).is_err());

    // 64 IDs at max_bytes == 786_432 succeeds; 65 IDs or 786_433 bytes fails closed.
    let max_ids: Vec<String> = (0..64).map(|i| format!("id-{i}")).collect();
    let at_cap = Request {
        ids: max_ids.clone(),
        max_objects: 64,
        max_bytes: 786_432,
    };
    assert!(plan_offline_presence(&at_cap, &[]).is_ok());

    let mut over_bytes = at_cap.clone();
    over_bytes.max_bytes = 786_433;
    assert!(plan_offline_presence(&over_bytes, &[]).is_err());

    let mut over_ids = at_cap;
    over_ids.ids.push("id-64".to_owned());
    assert!(plan_offline_presence(&over_ids, &[]).is_err());

    // ID length 256 succeeds; 257 fails closed.
    let ok_len = Request {
        ids: vec!["x".repeat(256)],
        max_objects: 1,
        max_bytes: 64,
    };
    assert!(plan_offline_presence(&ok_len, &[]).is_ok());
    let too_long = Request {
        ids: vec!["x".repeat(257)],
        max_objects: 1,
        max_bytes: 64,
    };
    assert!(plan_offline_presence(&too_long, &[]).is_err());

    // Duplicate or empty IDs in request or observations fail closed in plan().
    let dup_req = Request {
        ids: vec!["a".to_owned(), "a".to_owned()],
        max_objects: 2,
        max_bytes: 64,
    };
    assert!(plan(&dup_req, &[], false).is_err());

    let valid_req = sample_request();
    let dup_obs = vec![
        Observation {
            id: "a".to_owned(),
            authorization: Authorization::Granted,
            locally_available: true,
            bytes: 4,
        },
        Observation {
            id: "a".to_owned(),
            authorization: Authorization::Denied,
            locally_available: false,
            bytes: 0,
        },
    ];
    assert!(plan(&valid_req, &dup_obs, false).is_err());
}

#[test]
fn offline_replay_json_byte_counting_and_plan_roundtrip_without_value_leakage() {
    let req = sample_request();
    let payload = json!({"title": "working-set", "nested": [1, 2, 3], "ok": true});
    let expected_len = serde_json::to_vec(&payload).unwrap().len();

    let selection = vec![
        SelectedOutcome {
            id: "a".to_owned(),
            status: SelectedStatus::Granted,
        },
        SelectedOutcome {
            id: "b".to_owned(),
            status: SelectedStatus::Missing,
        },
    ];
    let mut live = BTreeMap::new();
    live.insert("a".to_owned(), payload.clone());
    let mut local = BTreeMap::new();
    local.insert("a".to_owned(), payload);

    let obs = observations_from_selected_response(&req, &selection, &live, &local).unwrap();
    assert_eq!(obs[0].bytes, expected_len);
    assert_eq!(obs[1].bytes, 0);

    let projected = plan(&req, &obs, false).unwrap();
    assert_eq!(projected.ready_bytes, expected_len);

    let wire = serde_json::to_string(&projected).unwrap();
    assert!(!wire.contains("working-set"));
    assert!(wire.contains("\"requestedObjects\":2"));
    assert!(wire.contains("\"readyObjects\":1"));
    let decoded: Plan = serde_json::from_str(&wire).unwrap();
    assert_eq!(decoded, projected);
}
