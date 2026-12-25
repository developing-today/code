#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_native_shell::offline_working_set::{
    Authorization, Observation, Plan, Request, SelectedOutcome, SelectedStatus,
    observations_from_selected_response, plan, plan_offline_presence,
};
use serde::Deserialize;

#[derive(Deserialize)]
struct Fixture {
    request: Request,
    inventory: Vec<Observation>,
    #[serde(rename = "expectedLive")]
    expected_live: Plan,
    #[serde(rename = "expectedOffline")]
    expected_offline: Plan,
}

#[test]
fn selected_response_drives_native_readiness_from_statuses_and_local_readback() {
    // Oracle: the shared selected-response transcript yields the fixture's
    // expected plan, and denial/unrequested value leaks fail closed.
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("../../../fixtures/offline-working-set.json")).unwrap();
    let selected = &fixture["selectedResponse"];
    let request: Request = serde_json::from_value(fixture["request"].clone()).unwrap();
    let outcomes: Vec<SelectedOutcome> =
        serde_json::from_value(selected["selection"].clone()).unwrap();
    let records: std::collections::BTreeMap<String, serde_json::Value> =
        serde_json::from_value(selected["records"].clone()).unwrap();
    let local: std::collections::BTreeMap<String, serde_json::Value> = selected["locallySaved"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| {
            let id = id.as_str().unwrap().to_owned();
            let value = selected["records"]
                .get(&id)
                .cloned()
                .unwrap_or(serde_json::Value::Null);
            (id, value)
        })
        .collect();
    let observations =
        observations_from_selected_response(&request, &outcomes, &records, &local).unwrap();
    let live_plan = plan(&request, &observations, false).unwrap();
    let expected: Plan = serde_json::from_value(selected["expectedPlan"].clone()).unwrap();
    assert_eq!(live_plan, expected);
    for id in ["private-note", "unrequested"] {
        let mut leaking = records.clone();
        leaking.insert(id.to_owned(), serde_json::json!("secret"));
        assert!(
            observations_from_selected_response(&request, &outcomes, &leaking, &local).is_err()
        );
    }
    let stale =
        std::collections::BTreeMap::from([("public-note".to_owned(), serde_json::json!("old"))]);
    let observations =
        observations_from_selected_response(&request, &outcomes, &records, &stale).unwrap();
    assert_eq!(
        plan(&request, &observations, false).unwrap().ready_objects,
        0
    );
    assert_eq!(
        observations
            .iter()
            .find(|item| item.id == "private-note")
            .unwrap()
            .authorization,
        Authorization::Denied
    );
    assert!(
        observations_from_selected_response(
            &request,
            &outcomes,
            &records,
            &std::collections::BTreeMap::from([(
                "unrequested".to_owned(),
                serde_json::Value::Null
            )])
        )
        .is_err()
    );
}

#[test]
fn shared_fixture_matches_live_and_offline_status_contract() {
    // Oracle: pkgs/id/fixtures/offline-working-set.json is consumed by both
    // presenters; statuses/counts match and no denied record data is returned.
    let fixture: Fixture =
        serde_json::from_str(include_str!("../../../fixtures/offline-working-set.json"))
            .unwrap_or_else(|error| panic!("invalid shared offline working-set fixture: {error}"));
    let live = plan(&fixture.request, &fixture.inventory, false)
        .unwrap_or_else(|error| panic!("live fixture plan failed: {error}"));
    let offline = plan(&fixture.request, &fixture.inventory, true)
        .unwrap_or_else(|error| panic!("offline fixture plan failed: {error}"));
    assert_eq!(live, fixture.expected_live);
    assert_eq!(offline, fixture.expected_offline);
    let output = serde_json::to_string(&(live, offline))
        .unwrap_or_else(|error| panic!("could not serialize status-only output: {error}"));
    assert!(!output.contains("private metadata"));
    assert!(!output.contains("1000"));
}

#[test]
fn native_readback_requires_exact_utf8_value_at_the_byte_limit() {
    use id_native_shell::offline_working_set::Status;
    use std::collections::BTreeMap;

    let id = "é".repeat(128);
    let request = Request {
        ids: std::iter::once(id.clone())
            .chain((1..64).map(|number| format!("absent-{number}")))
            .collect(),
        max_objects: 64,
        max_bytes: 786_432,
    };
    let selection: Vec<_> = request
        .ids
        .iter()
        .enumerate()
        .map(|(index, id)| SelectedOutcome {
            id: id.clone(),
            status: if index == 0 {
                SelectedStatus::Granted
            } else {
                SelectedStatus::Missing
            },
        })
        .collect();

    // The UTF-8 string and its JSON quotes occupy exactly the declared cap.
    let exact_value = serde_json::Value::String("é".repeat((request.max_bytes - 2) / 2));
    let live = BTreeMap::from([(id.clone(), exact_value)]);
    let facts = observations_from_selected_response(&request, &selection, &live, &live).unwrap();
    let ready = plan(&request, &facts, false).unwrap();
    assert_eq!(ready.requested_objects, 64);
    assert_eq!(ready.ready_objects, 1);
    assert_eq!(ready.ready_bytes, request.max_bytes);
    assert_eq!(ready.items[0].status, Status::Ready);
    assert!(
        ready.items[1..]
            .iter()
            .all(|item| item.status == Status::Missing)
    );

    let stale_value = serde_json::Value::String("ö".repeat((request.max_bytes - 2) / 2));
    let stale = BTreeMap::from([(id.clone(), stale_value)]);
    let facts = observations_from_selected_response(&request, &selection, &live, &stale).unwrap();
    let not_ready = plan(&request, &facts, false).unwrap();
    assert_eq!(not_ready.items[0].status, Status::Missing);
    assert_eq!(not_ready.ready_bytes, 0);

    let oversized_value = serde_json::Value::String("é".repeat((request.max_bytes - 2) / 2) + "a");
    let oversized = BTreeMap::from([(id, oversized_value)]);
    let facts =
        observations_from_selected_response(&request, &selection, &oversized, &oversized).unwrap();
    assert_eq!(facts[0].bytes, request.max_bytes + 1);
    let not_ready = plan(&request, &facts, false).unwrap();
    assert_eq!(not_ready.items[0].status, Status::OverBudget);
    assert_eq!(not_ready.ready_objects, 0);
    assert_eq!(not_ready.ready_bytes, 0);
}

#[test]
fn native_selection_rejects_requests_beyond_portable_limits() {
    use std::collections::BTreeMap;

    for request in [
        Request {
            ids: (0..65).map(|i| format!("selected-{i}")).collect(),
            max_objects: 64,
            max_bytes: 786_432,
        },
        Request {
            ids: vec!["é".repeat(128) + "a"],
            max_objects: 64,
            max_bytes: 786_432,
        },
        Request {
            ids: vec!["selected".to_owned()],
            max_objects: 65,
            max_bytes: 786_432,
        },
        Request {
            ids: vec!["selected".to_owned()],
            max_objects: 64,
            max_bytes: 786_433,
        },
    ] {
        let selection: Vec<_> = request
            .ids
            .iter()
            .map(|id| SelectedOutcome {
                id: id.clone(),
                status: SelectedStatus::Missing,
            })
            .collect();
        assert!(
            observations_from_selected_response(
                &request,
                &selection,
                &BTreeMap::new(),
                &BTreeMap::new(),
            )
            .is_err()
        );
    }
}

#[test]
fn offline_reconnect_requires_a_new_grant_and_matching_readback() {
    use id_native_shell::offline_working_set::Status;
    use std::collections::BTreeMap;

    let id = "chosen-note".to_owned();
    let request = Request {
        ids: vec![id.clone()],
        max_objects: 1,
        max_bytes: 128,
    };
    let old = BTreeMap::from([(id.clone(), serde_json::json!("old fixture"))]);
    let new = BTreeMap::from([(id.clone(), serde_json::json!("new fixture"))]);
    let inspect = |status, live, local| {
        let response = [SelectedOutcome {
            id: id.clone(),
            status,
        }];
        observations_from_selected_response(&request, &response, live, local).unwrap()
    };

    let initial = inspect(SelectedStatus::Granted, &old, &old);
    assert_eq!(
        plan(&request, &initial, false).unwrap().items[0].status,
        Status::Ready
    );
    let disconnected = plan(&request, &initial, true).unwrap();
    assert_eq!(disconnected.items[0].status, Status::OfflineUnverified);
    assert_eq!(
        (disconnected.ready_objects, disconnected.ready_bytes),
        (0, 0)
    );

    let denied_records = BTreeMap::new();
    let denied = inspect(SelectedStatus::Denied, &denied_records, &old);
    let denied_plan = plan(&request, &denied, false).unwrap();
    assert_eq!(denied_plan.items[0].status, Status::Denied);
    assert_eq!((denied_plan.ready_objects, denied_plan.ready_bytes), (0, 0));
    assert!(
        !serde_json::to_string(&denied_plan)
            .unwrap()
            .contains("old fixture")
    );

    let stale = inspect(SelectedStatus::Granted, &new, &old);
    assert_eq!(
        plan(&request, &stale, false).unwrap().items[0].status,
        Status::Missing
    );
    let refreshed = inspect(SelectedStatus::Granted, &new, &new);
    let restored = plan(&request, &refreshed, false).unwrap();
    assert_eq!(restored.items[0].status, Status::Ready);
    assert_eq!(restored.ready_objects, 1);
    assert_eq!(
        restored.ready_bytes,
        serde_json::to_vec(&new[&id]).unwrap().len()
    );
}

#[test]
fn absent_and_overbudget_records_do_not_consume_later_slots() {
    use id_native_shell::offline_working_set::Status;
    use std::collections::BTreeMap;

    let request = Request {
        ids: ["missing", "too-large", "first-small", "next-small"]
            .map(str::to_owned)
            .to_vec(),
        max_objects: 1,
        max_bytes: 4,
    };
    let selection: Vec<_> = request
        .ids
        .iter()
        .cloned()
        .zip([
            SelectedStatus::Missing,
            SelectedStatus::Granted,
            SelectedStatus::Granted,
            SelectedStatus::Granted,
        ])
        .map(|(id, status)| SelectedOutcome { id, status })
        .collect();
    let saved = BTreeMap::from([
        ("too-large".to_owned(), serde_json::json!("longer")),
        ("first-small".to_owned(), serde_json::json!("é")),
        ("next-small".to_owned(), serde_json::json!("a")),
    ]);
    let observations =
        observations_from_selected_response(&request, &selection, &saved, &saved).unwrap();
    let ready = plan(&request, &observations, false).unwrap();
    assert_eq!(
        ready
            .items
            .iter()
            .map(|item| item.status.clone())
            .collect::<Vec<_>>(),
        [
            Status::Missing,
            Status::OverBudget,
            Status::Ready,
            Status::OverBudget
        ]
    );
    assert_eq!((ready.ready_objects, ready.ready_bytes), (1, 4));
}

#[test]
fn offline_presence_matches_the_shared_cross_client_fixture() {
    // The native entry point consumes only present IDs, not the fixture's
    // prior authorization outcomes or record bytes. The web presenter uses
    // this same fixture when matching offline output across hosts.
    let fixture: Fixture =
        serde_json::from_str(include_str!("../../../fixtures/offline-working-set.json")).unwrap();
    let saved: Vec<_> = fixture
        .inventory
        .iter()
        .filter(|entry| entry.locally_available)
        .map(|entry| entry.id.clone())
        .collect();
    let expected = fixture.expected_offline;
    let offline = plan_offline_presence(&fixture.request, &saved).unwrap();
    assert_eq!(offline, expected);
    assert_eq!((offline.ready_objects, offline.ready_bytes), (0, 0));
}

#[test]
fn offline_presence_follows_request_order_not_readback_order() {
    use id_native_shell::offline_working_set::Status;

    let request = Request {
        ids: ["z-first", "m-missing", "a-last"]
            .map(str::to_owned)
            .to_vec(),
        max_objects: 0,
        max_bytes: 0,
    };
    let forward = ["z-first", "a-last"].map(str::to_owned);
    let reverse = ["a-last", "z-first"].map(str::to_owned);

    let expected = plan_offline_presence(&request, &forward).unwrap();
    let reordered = plan_offline_presence(&request, &reverse).unwrap();
    assert_eq!(reordered, expected);
    assert_eq!(reordered.requested_objects, 3);
    assert_eq!((reordered.ready_objects, reordered.ready_bytes), (0, 0));
    assert_eq!(
        reordered
            .items
            .iter()
            .map(|item| (item.id.as_str(), item.status.clone()))
            .collect::<Vec<_>>(),
        [
            ("z-first", Status::OfflineUnverified),
            ("m-missing", Status::Missing),
            ("a-last", Status::OfflineUnverified),
        ]
    );
}

#[test]
fn offline_readback_rejects_duplicates_and_out_of_scope_ids() {
    let request = Request {
        ids: ["one", "two", "three"].map(str::to_owned).to_vec(),
        max_objects: 3,
        max_bytes: 64,
    };
    for invalid in [["one", "one"], ["one", "unselected"]] {
        let readback = invalid.map(str::to_owned);
        assert!(plan_offline_presence(&request, &readback).is_err());
    }
}

#[test]
fn explicit_zero_native_budgets_preserve_nonbudget_statuses() {
    use id_native_shell::offline_working_set::Status;
    use std::collections::BTreeMap;

    let ids = ["saved", "missing", "denied"].map(str::to_owned).to_vec();
    let selection: Vec<_> = ids
        .iter()
        .cloned()
        .zip([
            SelectedStatus::Granted,
            SelectedStatus::Missing,
            SelectedStatus::Denied,
        ])
        .map(|(id, status)| SelectedOutcome { id, status })
        .collect();
    let live = BTreeMap::from([("saved".to_owned(), serde_json::json!("é"))]);
    let mut saved = live.clone();
    saved.insert("denied".to_owned(), serde_json::json!("old local content"));

    for (max_objects, max_bytes, first, totals) in [
        (0, 4, Status::OverBudget, (0, 0)),
        (1, 0, Status::OverBudget, (0, 0)),
        (0, 0, Status::OverBudget, (0, 0)),
        (1, 4, Status::Ready, (1, 4)),
    ] {
        let request = Request {
            ids: ids.clone(),
            max_objects,
            max_bytes,
        };
        let observations =
            observations_from_selected_response(&request, &selection, &live, &saved).unwrap();
        let result = plan(&request, &observations, false).unwrap();
        assert_eq!((result.ready_objects, result.ready_bytes), totals);
        let statuses: Vec<_> = result
            .items
            .iter()
            .map(|item| item.status.clone())
            .collect();
        assert_eq!(statuses, [first, Status::Missing, Status::Denied]);
    }
}

#[test]
fn native_byte_count_matches_compact_json_for_all_value_kinds() {
    for value in [
        serde_json::json!(null),
        serde_json::json!(true),
        serde_json::json!(-1.25),
        serde_json::json!("café\n雪"),
        serde_json::json!([null, 2, "é"]),
        serde_json::json!({"label": "A \"quote\" and \\ slash", "notes": ["雪", null]}),
    ] {
        let expected = serde_json::to_vec(&value).unwrap().len();
        let request = Request {
            ids: vec!["saved".to_owned()],
            max_objects: 1,
            max_bytes: expected,
        };
        let selected = [SelectedOutcome {
            id: "saved".to_owned(),
            status: SelectedStatus::Granted,
        }];
        let records = std::collections::BTreeMap::from([("saved".to_owned(), value)]);
        let observations =
            observations_from_selected_response(&request, &selected, &records, &records).unwrap();
        assert_eq!(observations[0].bytes, expected);
        assert_eq!(
            plan(&request, &observations, false).unwrap().ready_bytes,
            expected
        );
        let below = Request {
            max_bytes: expected - 1,
            ..request
        };
        assert_eq!(
            plan(&below, &observations, false).unwrap().items[0].status,
            id_native_shell::offline_working_set::Status::OverBudget
        );
    }
}

#[test]
fn shared_reconnect_snapshots_keep_evicted_and_denied_objects_out_of_budget() {
    #[derive(Deserialize)]
    struct Snapshot {
        label: String,
        offline: bool,
        inventory: Vec<Observation>,
        expected: Plan,
    }

    #[derive(Deserialize)]
    struct Scenario {
        request: Request,
        snapshots: Vec<Snapshot>,
    }

    let scenario: Scenario = serde_json::from_str(include_str!(
        "../../../fixtures/offline-working-set-reconnect.json"
    ))
    .unwrap();
    for snapshot in scenario.snapshots {
        let report = plan(&scenario.request, &snapshot.inventory, snapshot.offline).unwrap();
        assert_eq!(report, snapshot.expected, "{}", snapshot.label);
    }
    println!("ID_OFFLINE_WORKING_SET_NATIVE_RECONNECT_OK");
}
