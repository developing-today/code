#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::cap_baseline::{
    BaselineHistoryKind, BaselineStore, CapBaseline, ConnectVerdict, evaluate_connect,
};
use id_caps::cap_class::{
    CAP_CLASS_TABLE_VERSION, CLASS_CHAT_READ, CLASS_CHAT_WRITE, CLASS_NET_OUT, CLASS_UNKNOWN,
};

fn owned_set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn ref_set<'a>(items: &[&'a str]) -> BTreeSet<&'a str> {
    items.iter().copied().collect()
}

#[test]
fn evaluate_connect_handles_first_connect_same_release_and_uncomputable() -> Result<(), String> {
    let set = ref_set(&[CLASS_CHAT_READ]);
    match evaluate_connect(None, "rel-1", Some(&set)) {
        ConnectVerdict::FirstConnect { message_set } => {
            assert_eq!(message_set, vec![CLASS_CHAT_READ.to_owned()]);
        }
        other => return Err(format!("unexpected verdict: {other:?}")),
    }

    match evaluate_connect(None, "rel-1", None) {
        ConnectVerdict::Hold(diff) => assert_eq!(diff.new_classes, vec![CLASS_UNKNOWN.to_owned()]),
        other => return Err(format!("expected fail-closed Hold, got {other:?}")),
    }

    let baseline = CapBaseline::establish(
        "world-1",
        "rel-1",
        owned_set(&[CLASS_CHAT_READ]),
        CAP_CLASS_TABLE_VERSION,
        BaselineHistoryKind::Accept,
        "2026-12-09T00:00:00Z",
    );
    assert!(baseline.key_is_current());
    assert_eq!(
        evaluate_connect(Some(&baseline), "rel-1", None),
        ConnectVerdict::SameReleaseAndTable
    );

    Ok(())
}

#[test]
fn baseline_narrow_accept_minus_denied_and_revoke_update_key_and_history() {
    let mut baseline = CapBaseline::establish(
        "world-1",
        "rel-1",
        owned_set(&[CLASS_CHAT_READ, CLASS_CHAT_WRITE]),
        CAP_CLASS_TABLE_VERSION,
        BaselineHistoryKind::Accept,
        "2026-12-09T00:00:00Z",
    );
    let initial_key = baseline.baseline_key.clone();

    assert!(baseline.narrow(
        "rel-2",
        owned_set(&[CLASS_CHAT_READ]),
        CAP_CLASS_TABLE_VERSION,
        "2026-12-09T01:00:00Z",
    ));
    assert!(baseline.key_is_current());
    assert_ne!(baseline.baseline_key, initial_key);
    assert_eq!(baseline.history.len(), 2);

    let denied = ref_set(&[CLASS_NET_OUT]);
    baseline.accept_minus_denied(
        "rel-3",
        owned_set(&[CLASS_CHAT_READ, CLASS_NET_OUT]),
        &denied,
        CAP_CLASS_TABLE_VERSION,
        "2026-12-09T02:00:00Z",
    );
    assert!(!baseline.message_set().contains(CLASS_NET_OUT));
    assert!(baseline.revoke_class(CLASS_CHAT_READ, "2026-12-09T03:00:00Z"));
    assert!(baseline.message_set().is_empty());
    assert!(baseline.key_is_current());
}

#[test]
fn baseline_store_evaluates_new_classes_against_saved_world_baseline() {
    let mut store = BaselineStore::new();
    let baseline = CapBaseline::establish(
        "world-x",
        "rel-1",
        owned_set(&[CLASS_CHAT_READ]),
        CAP_CLASS_TABLE_VERSION,
        BaselineHistoryKind::Pin,
        "2026-12-09T00:00:00Z",
    );
    store.insert(baseline);

    let expanded = ref_set(&[CLASS_CHAT_READ, CLASS_NET_OUT]);
    let diff = store.evaluate("world-x", &expanded).unwrap();
    assert!(diff.triggers());
    assert_eq!(diff.new_classes, vec![CLASS_NET_OUT.to_owned()]);
    assert!(store.evaluate("missing-world", &expanded).is_none());
}
