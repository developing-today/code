//! Integration tests for `id_native_shell::offline_working_set` request-scoped
//! readiness projection, budget accounting, and fail-closed response validation
//! (Refs #788).

use std::collections::BTreeMap;

use id_native_shell::offline_working_set::{
    Authorization, Observation, Request, SelectedOutcome, SelectedStatus, Status,
    observations_from_selected_response, plan, plan_offline_presence,
};
use serde_json::json;

fn sample_request() -> Request {
    Request {
        ids: vec![
            String::from("rec-a"),
            String::from("rec-b"),
            String::from("rec-c"),
        ],
        max_objects: 2,
        max_bytes: 32,
    }
}

#[test]
fn observations_from_selected_response_enforces_exact_order_and_granted_values() {
    let req = sample_request();
    let selection = vec![
        SelectedOutcome {
            id: String::from("rec-a"),
            status: SelectedStatus::Granted,
        },
        SelectedOutcome {
            id: String::from("rec-b"),
            status: SelectedStatus::Denied,
        },
        SelectedOutcome {
            id: String::from("rec-c"),
            status: SelectedStatus::Granted,
        },
    ];

    let mut live = BTreeMap::new();
    live.insert(String::from("rec-a"), json!({"k": 1}));
    live.insert(String::from("rec-c"), json!({"k": 2}));

    let mut saved = BTreeMap::new();
    saved.insert(String::from("rec-a"), json!({"k": 1}));
    // Stale local value for rec-c must not count as locally_available.
    saved.insert(String::from("rec-c"), json!({"k": 999}));

    let obs_res = observations_from_selected_response(&req, &selection, &live, &saved);
    assert!(obs_res.is_ok());
    if let Ok(obs) = obs_res {
        assert_eq!(obs.len(), 3);
        assert_eq!(obs[0].authorization, Authorization::Granted);
        assert!(obs[0].locally_available);
        assert_eq!(obs[0].bytes, 7); // compact JSON `{"k":1}`

        assert_eq!(obs[1].authorization, Authorization::Denied);
        assert!(!obs[1].locally_available);
        assert_eq!(obs[1].bytes, 0);

        assert_eq!(obs[2].authorization, Authorization::Granted);
        assert!(!obs[2].locally_available);
        assert_eq!(obs[2].bytes, 7);
    }

    // Reordered selection fails closed.
    let reordered = vec![
        SelectedOutcome {
            id: String::from("rec-b"),
            status: SelectedStatus::Denied,
        },
        SelectedOutcome {
            id: String::from("rec-a"),
            status: SelectedStatus::Granted,
        },
        SelectedOutcome {
            id: String::from("rec-c"),
            status: SelectedStatus::Granted,
        },
    ];
    assert!(observations_from_selected_response(&req, &reordered, &live, &saved).is_err());

    // Live value present for a Denied ID fails closed.
    let mut leaked_live = live.clone();
    leaked_live.insert(String::from("rec-b"), json!({"secret": true}));
    assert!(observations_from_selected_response(&req, &selection, &leaked_live, &saved).is_err());

    // Locally saved key outside the request fails closed.
    let mut extra_saved = saved;
    extra_saved.insert(String::from("unrequested"), json!(1));
    assert!(observations_from_selected_response(&req, &selection, &live, &extra_saved).is_err());
}

#[test]
fn plan_respects_priority_byte_and_object_budgets_and_helper_accessors() {
    let req = Request {
        ids: vec![
            String::from("first"),
            String::from("too-big"),
            String::from("fits-after"),
            String::from("over-objects"),
        ],
        max_objects: 2,
        max_bytes: 20,
    };
    let obs = vec![
        Observation {
            id: String::from("first"),
            authorization: Authorization::Granted,
            locally_available: true,
            bytes: 12,
        },
        Observation {
            id: String::from("too-big"),
            authorization: Authorization::Granted,
            locally_available: true,
            bytes: 15,
        },
        Observation {
            id: String::from("fits-after"),
            authorization: Authorization::Granted,
            locally_available: true,
            bytes: 8,
        },
        Observation {
            id: String::from("over-objects"),
            authorization: Authorization::Granted,
            locally_available: true,
            bytes: 1,
        },
    ];

    let planned = plan(&req, &obs, false);
    assert!(planned.is_ok());
    if let Ok(p) = planned {
        assert_eq!(p.requested_objects, 4);
        assert_eq!(p.ready_objects, 2);
        assert_eq!(p.ready_bytes, 20);
        assert_eq!(p.remaining_objects(), 0);
        assert_eq!(p.remaining_bytes(), 0);
        assert!(!p.is_all_ready());
        assert!(!p.has_offline_unverified());
        assert_eq!(p.count_with_status(&Status::Ready), 2);
        assert_eq!(p.count_with_status(&Status::OverBudget), 2);
        assert_eq!(p.status_for("first"), Some(&Status::Ready));
        assert_eq!(p.status_for("too-big"), Some(&Status::OverBudget));
        assert_eq!(p.status_for("fits-after"), Some(&Status::Ready));
        assert_eq!(p.status_for("over-objects"), Some(&Status::OverBudget));
        assert_eq!(p.status_for("unknown"), None);
    }

    assert!(Status::Ready.is_ready());
    assert!(!Status::Ready.is_offline_unverified());
    assert!(Status::OfflineUnverified.is_offline_unverified());
    assert!(!Status::OfflineUnverified.is_ready());
}

#[test]
fn plan_offline_mode_and_presence_validation_never_grant_ready_budget() {
    let req = Request {
        ids: vec![String::from("doc-1"), String::from("doc-2")],
        max_objects: 2,
        max_bytes: 1024,
    };

    let offline_plan = plan_offline_presence(&req, &[String::from("doc-1")]);
    assert!(offline_plan.is_ok());
    if let Ok(p) = offline_plan {
        assert_eq!(p.ready_objects, 0);
        assert_eq!(p.ready_bytes, 0);
        assert_eq!(p.remaining_objects(), 2);
        assert_eq!(p.remaining_bytes(), 1024);
        assert!(!p.is_all_ready());
        assert!(p.has_offline_unverified());
        assert_eq!(p.status_for("doc-1"), Some(&Status::OfflineUnverified));
        assert_eq!(p.status_for("doc-2"), Some(&Status::Missing));
    }

    // Request exceeding portable bounds (max_objects > 64 or max_bytes > 786_432) is rejected.
    let over_obj_req = Request {
        ids: vec![String::from("doc-1")],
        max_objects: 65,
        max_bytes: 1024,
    };
    assert!(plan_offline_presence(&over_obj_req, &[]).is_err());

    let over_bytes_req = Request {
        ids: vec![String::from("doc-1")],
        max_objects: 1,
        max_bytes: 786_433,
    };
    assert!(plan_offline_presence(&over_bytes_req, &[]).is_err());

    // Duplicate IDs in request are rejected by plan().
    let dup_req = Request {
        ids: vec![String::from("dup"), String::from("dup")],
        max_objects: 2,
        max_bytes: 64,
    };
    assert!(plan(&dup_req, &[], false).is_err());
}
