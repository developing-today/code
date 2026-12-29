#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! The #32882 cross-language oracle: shared nav fixtures.
//!
//! The fixture suite under `pkgs/id/nav-worker/test/fixtures/` holds,
//! per fixture, one snapshot envelope (the `id nav-export` artifact
//! form, #34994) and a set of cases. Each case is a chain of requests
//! — an mcpx payload (`{"payload": ...}`, mapped the way
//! `pkgs/mcpx`'s adapter and the Worker both map it) or a raw wire
//! request (`{"wire": ...}`) — with the response this executor
//! produces for each.
//!
//! In verify mode (default) this test replays every case against
//! [`navigation_wire::execute`] and compares answers, so a Rust-side
//! change that alters an answer fails here until the fixtures are
//! regenerated. The TypeScript Worker asserts the same fixtures from
//! its side (test/parity.test.ts), so a port drift fails there.
//!
//! Regenerate after an intentional executor change with:
//!
//! ```bash
//! NAV_FIXTURE_GEN=1 cargo test -p id-core --test nav_fixture_parity
//! ```
//!
//! Generation resolves `{{next}}` cursor placeholders in wire
//! requests from the previous response in the chain and rewrites the
//! case files fully resolved; verify mode replays them as written.
//! The fan fixture's snapshot is also generated (a deterministic
//! 30-spoke graph with a legacy-cohort node at u64::MAX).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;

use id_core::graph::navigation::Bounds;
use id_core::graph::navigation_wire::{WireGraph, WireOp, WireRequest, execute};
use serde_json::{Value, json};

fn fixtures_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../nav-worker/test/fixtures")
}

fn generating() -> bool {
    std::env::var_os("NAV_FIXTURE_GEN").is_some()
}

/// The mcpx payload -> wire request mapping, as the adapter sends it
/// and the Worker applies it (pkgs/id/nav-worker/src/payload.ts):
/// `id` -> target, `target` -> to, `limit` -> page_size.
fn payload_to_wire(payload: &Value) -> WireRequest {
    let op = match payload["op"].as_str().expect("payload op") {
        "neighbors" => WireOp::Neighbors,
        "backlinks" => WireOp::Backlinks,
        "threads-for-object" => WireOp::ThreadsForObject,
        "history-for-object" => WireOp::HistoryForObject,
        "path" => WireOp::Path,
        other => panic!("unknown payload op {other}"),
    };
    let mut request = WireRequest::new(op, payload["id"].as_str().expect("payload id"));
    if let Some(to) = payload["target"].as_str() {
        request.to = Some(to.to_owned());
    }
    if let Some(limit) = payload["limit"].as_u64() {
        request.page_size = Some(limit as usize);
    }
    if let Some(depth) = payload["max_depth"].as_u64() {
        request.max_depth = Some(depth as usize);
    }
    request
}

fn request_of(step: &Value) -> WireRequest {
    if let Some(payload) = step.get("payload") {
        payload_to_wire(payload)
    } else if let Some(wire) = step.get("wire") {
        serde_json::from_value(wire.clone()).expect("wire request parses")
    } else {
        panic!("case step names neither payload nor wire: {step}");
    }
}

/// The deterministic fan fixture: a hub note with thirty referencing
/// spokes, a handful of outgoing references, an author, a shared post,
/// and one legacy-cohort version stamped at u64::MAX. Written in the
/// envelope form `id nav-export` produces (#34994).
fn fan_snapshot() -> Value {
    let mut nodes = vec![
        json!({"id": "alice", "kind": "actor", "created_at": 1}),
        json!({"id": "post", "kind": "post", "created_at": 50}),
        json!({"id": "hub", "kind": "note", "created_at": 100}),
        json!({"id": "legacy-v", "kind": "version", "created_at": u64::MAX}),
    ];
    let mut edges = vec![
        json!({"kind": "authored-by", "from": "hub", "to": "alice", "created_at": 100}),
        json!({"kind": "shared-as", "from": "hub", "to": "post", "created_at": 90}),
        json!({"kind": "edited-as", "from": "hub", "to": "legacy-v", "created_at": u64::MAX}),
    ];
    for i in 0..30 {
        let spoke = format!("s{i:02}");
        nodes.push(json!({"id": spoke, "kind": "note", "created_at": 101 + i}));
        edges
            .push(json!({"kind": "references", "from": spoke, "to": "hub", "created_at": 200 + i}));
    }
    for i in 0..5 {
        edges.push(json!({"kind": "references", "from": "hub", "to": format!("s{i:02}"), "created_at": 300 + i}));
    }
    json!({
        "snapshot_version": 1,
        "exported_at": 1_767_225_600_u64,
        "graph": {"nodes": nodes, "edges": edges, "hidden": []},
    })
}

fn run_fixture(name: &str) {
    let dir = fixtures_root().join(name);
    let snapshot_path = dir.join("snapshot.json");
    let cases_path = dir.join("cases.json");
    if name == "fan-fixture" && generating() {
        let text = serde_json::to_string_pretty(&fan_snapshot()).unwrap();
        std::fs::write(&snapshot_path, format!("{text}\n")).unwrap();
    }
    let envelope: Value =
        serde_json::from_str(&std::fs::read_to_string(&snapshot_path).unwrap()).unwrap();
    assert_eq!(envelope["snapshot_version"], json!(1), "fixture {name}");
    let wire: WireGraph =
        serde_json::from_value(envelope["graph"].clone()).expect("fixture graph parses");
    let graph = wire.build().unwrap();
    let can_see = |id: &id_core::graph::navigation::NodeId| wire.can_see(id);
    let bounds = Bounds::default();

    let mut cases: Value =
        serde_json::from_str(&std::fs::read_to_string(&cases_path).unwrap()).unwrap();
    for case in cases.as_array_mut().expect("cases is an array") {
        let case_name = case["name"].as_str().unwrap_or("<unnamed>").to_owned();
        let requests = case["requests"].as_array().expect("case requests").clone();
        let mut responses = Vec::new();
        let mut previous_next: Option<String> = None;
        for step in &requests {
            let mut wire_step = step.clone();
            if generating()
                && let Some(cursor) = wire_step
                    .pointer_mut("/wire/cursor")
                    .filter(|cursor| cursor.as_str() == Some("{{next}}"))
            {
                *cursor = Value::String(
                    previous_next
                        .clone()
                        .expect("{{next}} follows a response with a next cursor"),
                );
            }
            let request = request_of(&wire_step);
            let answer = execute(&graph, &request, &can_see, &bounds);
            let answer_json: Value =
                serde_json::from_str(&id_core::graph::navigation_wire::to_json(&answer)).unwrap();
            previous_next = answer_json["next"].as_str().map(str::to_owned);
            responses.push(answer_json);
            if generating() {
                // Keep the resolved step so the file records the exact
                // request that produced the response.
                let steps = case["requests"].as_array_mut().expect("case requests");
                let index = responses.len() - 1;
                steps[index] = wire_step;
            }
        }
        if generating() {
            case["responses"] = Value::Array(responses);
        } else {
            assert_eq!(
                case["responses"],
                Value::Array(responses),
                "fixture {name} case {case_name}: the Rust executor's answers differ from the recorded ones (regenerate with NAV_FIXTURE_GEN=1 if the change is intended)"
            );
        }
    }
    if generating() {
        let text = serde_json::to_string_pretty(&cases).unwrap();
        std::fs::write(&cases_path, format!("{text}\n")).unwrap();
    }
}

#[test]
fn nav_fixtures_match_the_rust_executor() {
    for fixture in ["wire-fixture", "anchor-fixture", "fan-fixture"] {
        run_fixture(fixture);
    }
}
