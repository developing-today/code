#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_native_shell::offline_working_set::{
    Authorization, Observation, Plan, Request, SelectedOutcome, SelectedStatus,
    observations_from_selected_response, plan,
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
