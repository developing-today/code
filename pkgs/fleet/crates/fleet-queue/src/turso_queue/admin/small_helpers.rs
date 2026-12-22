use super::super::*;

pub(super) fn blocked_deps_snapshot(row: &Value) -> Arg {
    match row.get("blocked_deps") {
        None | Some(Value::Null) => Arg::Null,
        Some(Value::String(raw)) => Arg::Text(raw.clone()),
        Some(value) => Arg::Text(value.to_string()),
    }
}

/// The follow-on fix key for a triage key: same family shape with
/// the family swapped triage -> fix. None for keys with no fix
/// counterpart (maintenance, pr families).
pub(super) fn follow_on_key(triage_key: &str) -> Option<String> {
    if triage_key.contains(":triage:") && triage_key.contains(":issue:") {
        Some(triage_key.replacen(":triage:", ":fix:", 1))
    } else {
        None
    }
}
