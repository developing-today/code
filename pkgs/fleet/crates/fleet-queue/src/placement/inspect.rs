//! Read-only session diagnostics. Never enter refresh/reconciliation or persist a mirror read.
use super::{Die, R, coordinator, remote, state_file};
use serde_json::{Value, json};

fn read_store() -> Result<Value, String> {
    match std::fs::read_to_string(state_file()) {
        Ok(text) => {
            let value: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
            if !value.get("sessions").is_some_and(Value::is_object) {
                return Err("session store has no sessions object".into());
            }
            Ok(value)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(json!({"sessions": {}})),
        Err(e) => Err(e.to_string()),
    }
}

// Only read capabilities cross this seam: no Gh, mutable store, clock, or dispatch adapter.
fn snapshot(
    handle: &str,
    store: Result<Value, String>,
    get_session: impl FnOnce(&str) -> Result<Option<Value>, String>,
    claim_status: impl FnOnce(&str) -> Result<Value, String>,
) -> Value {
    let (local, local_read_error) = match store {
        Ok(store) => (
            store.get("sessions").and_then(|s| s.get(handle)).cloned(),
            None,
        ),
        Err(error) => (None, Some(error)),
    };
    let (mirrored, session_read_error) = match get_session(handle) {
        Ok(record) => (record, None),
        Err(error) => (None, Some(error)),
    };
    let session = remote::pick_session(local, mirrored);
    let claim = session
        .as_ref()
        .and_then(|s| s.get("claim_handle"))
        .and_then(Value::as_str);
    let (coordinator, coordinator_read_error) = match claim {
        Some(handle) => match claim_status(handle) {
            Ok(response) => (Some(response), None),
            Err(error) => (None, Some(error)),
        },
        None => (None, None),
    };
    json!({
        "handle": handle,
        "session": session,
        "local_read_error": local_read_error,
        "session_read_error": session_read_error,
        "coordinator": coordinator,
        "coordinator_read_error": coordinator_read_error,
    })
}

pub(super) fn run(args: &[String]) -> R<i32> {
    // Parse the entire leaf before any reads, including remote factory creation.
    let mut handle = None;
    for arg in args {
        if arg == "--json" {
            continue;
        }
        if arg.starts_with('-') || handle.is_some() {
            return Err(Die(format!("unexpected session inspect argument: {arg}")));
        }
        handle = Some(arg.as_str());
    }
    let handle = handle.ok_or_else(|| Die("session inspect needs a HANDLE".into()))?;
    let remote = remote::session_remote();
    let coord = coordinator::coordinator();
    let out = snapshot(
        handle,
        read_store(),
        |h| remote.get(h),
        |h| coord.claim_status(h),
    );
    // Diagnostics are structured in both modes so errors/raw coordinator fields remain visible.
    println!("{}", serde_json::to_string_pretty(&out).unwrap());
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn inspect_preserves_all_claim_states_without_dispatch_or_store_mutation() {
        // Oracle: raw coordinator response equality and immutable stored-session equality.
        // A granted response must remain diagnostic, not dispatch the queued stored job.
        let stored = json!({"handle":"fp_test", "state":"queued", "claim_handle":"claim_test",
            "job":{"command":"must not execute", "ref":"original"}, "updated_at":"old"});
        let store = json!({"sessions":{"fp_test":stored}, "blacksmith_dispatches":[]});
        let before = store.clone();
        let mut cases: Vec<Result<Value, String>> = ["queued", "granted", "expired", "confirmed"]
            .into_iter()
            .map(|state| {
                Ok(json!({"ok":true,"found":true,
                "claim":{"state":state},"owner_load":{"running":7},"future_field":42}))
            })
            .collect();
        cases.push(Ok(json!({"ok":true,"found":false,"handle":"claim_test"})));
        cases.push(Err("coordinator transport unavailable".into()));
        for response in cases {
            let reads = Cell::new(0);
            let out = snapshot(
                "fp_test",
                Ok(store.clone()),
                |_| Ok(None),
                |handle| {
                    assert_eq!(handle, "claim_test");
                    reads.set(reads.get() + 1);
                    response.clone()
                },
            );
            assert_eq!(reads.get(), 1);
            assert_eq!(out["session"], stored);
            assert_eq!(store, before);
            match response {
                Ok(raw) => {
                    assert_eq!(out["coordinator"], raw);
                    assert!(out["coordinator_read_error"].is_null());
                }
                Err(error) => {
                    assert!(out["coordinator"].is_null());
                    assert_eq!(out["coordinator_read_error"], error);
                }
            }
        }
    }

    #[test]
    fn inspect_preserves_read_errors_and_skips_coordinator_without_claim() {
        // Oracle: named read failures survive; no claim means zero coordinator calls.
        let out = snapshot(
            "missing",
            Err("malformed local store".into()),
            |_| Err("mirror unavailable".into()),
            |_| panic!("no claim to read"),
        );
        assert!(out["session"].is_null());
        assert_eq!(out["local_read_error"], "malformed local store");
        assert_eq!(out["session_read_error"], "mirror unavailable");
        assert!(out["coordinator"].is_null());
        let out = snapshot(
            "fp_test",
            Ok(json!({"sessions":{"fp_test":{"state":"running"}}})),
            |_| Ok(None),
            |_| panic!("no claim to read"),
        );
        assert_eq!(out["session"]["state"], "running");
    }

    #[test]
    fn inspect_selects_newer_mirror_without_persisting_it() {
        // Oracle: shared pick_session timestamp rule, inputs unchanged.
        let local = json!({"sessions":{"fp_test":{"updated_at":"a","ref":"old"}}});
        let before = local.clone();
        let mirrored = json!({"updated_at":"z","ref":"new"});
        let out = snapshot(
            "fp_test",
            Ok(local.clone()),
            |_| Ok(Some(mirrored.clone())),
            |_| panic!("no claim to read"),
        );
        assert_eq!(out["session"], mirrored);
        assert_eq!(local, before);
    }
}
