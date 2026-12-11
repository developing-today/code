use id_native_shell::offline_working_set::{Observation, Plan, Request, plan};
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
