//! Golden vectors for the `atlas.vfs-location/v1` profile (#18487).
//!
//! Oracle: **golden**. `test-vectors/vfs-location-v1.json` is a copy of
//! the H1 design's `fixtures/vfs-location-v1.json`
//! (`doc/2026-11-25T01-14-10Z_design_atlas_vfs_h1_location_profile_14177/`),
//! whose expected values were reviewed by hand and are checked by the
//! design's `fixtures/check_profile.py`. Every record must give the same
//! artifact id, view, `extras`, reports and projectability as that
//! reference, and folding the five event streams must give the same
//! query results and row states.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;
use std::path::Path;

use id_core::vfs_location::{
    LocationIdentity, LocationView, PROFILE_ID, RowState, artifact_id, canonical_json, project,
};
use serde_json::{Map, Value, json};

const VECTORS: &str = include_str!("../../../test-vectors/vfs-location-v1.json");

fn vectors() -> Value {
    serde_json::from_str(VECTORS).unwrap()
}

fn records(vectors: &Value) -> &Map<String, Value> {
    vectors["records"].as_object().unwrap()
}

#[test]
fn the_vectors_name_this_profile() {
    assert_eq!(vectors()["profile"], PROFILE_ID);
}

#[test]
fn the_vector_copy_matches_the_design_fixture() {
    // A standalone crate can omit the design. The flake supplies the
    // canonical file explicitly and a missing supplied file is an error.
    let checkout = Path::new(env!("CARGO_MANIFEST_DIR")).join(
        "../../../../doc/2026-11-25T01-14-10Z_design_atlas_vfs_h1_location_profile_14177/fixtures/vfs-location-v1.json",
    );
    let supplied = std::env::var_os("ID_TEST_VFS_DESIGN");
    if supplied.is_none() && !checkout.try_exists().expect("check VFS design path") {
        return;
    }
    let design = supplied.as_deref().map(Path::new).unwrap_or(&checkout);
    let bytes = std::fs::read_to_string(design).expect("read canonical VFS design fixture");
    assert_eq!(
        bytes, VECTORS,
        "test-vectors/vfs-location-v1.json drifted from the design fixture; the design changes first"
    );
}

#[test]
fn every_record_has_its_artifact_id() {
    let vectors = vectors();
    for (name, record) in records(&vectors) {
        assert_eq!(
            Value::from(artifact_id(&record["object"])),
            record["artifact_id"],
            "{name}: {}",
            canonical_json(&record["object"])
        );
    }
}

#[test]
fn every_record_projects_as_the_reference_does() {
    let vectors = vectors();
    let mut checked = 0;
    for (name, record) in records(&vectors) {
        let projection = project(&record["object"]);
        let expect = record["expect"].as_object().unwrap();
        for (key, want) in expect {
            let have = match key.as_str() {
                "view" => projection
                    .view
                    .as_ref()
                    .map_or(Value::Null, LocationView::to_json),
                "extras" => projection.extras.clone().map_or(Value::Null, Value::Object),
                "reports" => projection.reports_json(),
                "projectable" => Value::Bool(projection.projectable),
                other => panic!("{name}: unknown expectation {other}"),
            };
            assert_eq!(&have, want, "{name} {key}");
            checked += 1;
        }
    }
    assert!(checked >= 15, "only {checked} expectations checked");
}

#[test]
fn an_unknown_locator_variant_round_trips_through_extras() {
    let vectors = vectors();
    let record = &records(&vectors)["bad-locator-tag"]["object"];
    let projection = project(record);
    assert!(!projection.projectable);
    assert_eq!(
        projection.extras.as_ref().unwrap().get("locator"),
        Some(&record["fields"]["locator"])
    );
}

/// The H3 fold of the vectors' event streams, as `check_profile.py`
/// folds them: a non-projectable record adds no row.
fn fold(
    events: &[Value],
    records: &Map<String, Value>,
) -> BTreeMap<String, (Value, RowState, String)> {
    let mut rows = BTreeMap::new();
    for event in events {
        match event["op"].as_str().unwrap() {
            "assert" => {
                let name = event["record"].as_str().unwrap();
                let projection = project(&records[name]["object"]);
                let Some(identity) = projection.identity() else {
                    continue;
                };
                let view = projection.view.unwrap();
                rows.insert(
                    key(&identity),
                    (view.to_json(), view.initial_state(), name.to_owned()),
                );
            }
            "tombstone" => {
                let identity = event["identity"].as_str().unwrap();
                let row = rows
                    .get_mut(identity)
                    .unwrap_or_else(|| panic!("tombstone for unknown identity {identity}"));
                row.1 = match event["kind"].as_str().unwrap() {
                    "delete" => RowState::Deleted,
                    "stale" => RowState::Stale,
                    other => panic!("unknown tombstone kind {other}"),
                };
            }
            other => panic!("unknown op {other}"),
        }
    }
    rows
}

fn key(identity: &LocationIdentity) -> String {
    [
        identity.namespace.as_str(),
        identity.tenant_scope.as_str(),
        identity.content_id.as_str(),
        identity.locator.as_str(),
    ]
    .join("|")
}

#[test]
fn every_step_gives_the_reference_queries_and_states() {
    let vectors = vectors();
    let records = records(&vectors);
    let query = &vectors["queries"];
    let steps = vectors["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 5);
    for step in steps {
        let rows = fold(step["events"].as_array().unwrap(), records);
        let pick = |field: &str, test: &dyn Fn(&Value) -> bool| {
            let mut names: Vec<&str> = rows
                .values()
                .filter(|(view, state, _)| *state != RowState::Deleted && test(&view[field]))
                .map(|(_, _, name)| name.as_str())
                .collect();
            names.sort_unstable();
            json!(names)
        };
        let prefix = query["path_prefix"].as_str().unwrap();
        let states: Map<String, Value> = rows
            .values()
            .map(|(_, state, name)| (name.clone(), Value::from(state.as_str())))
            .collect();
        let have = json!({
            "by_content_id": pick("content_id", &|value| *value == query["content_id"]),
            "by_filename": pick("filename", &|value| *value == query["filename"]),
            "by_path_prefix": pick("display_path", &|value| {
                value.as_str().is_some_and(|path| path.starts_with(prefix))
            }),
            "by_host": pick("host", &|value| *value == query["host"]),
            "states": states,
        });
        assert_eq!(have, step["expect"], "step {}", step["name"]);
    }
}
