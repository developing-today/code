#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::cap_baseline::{
    BaselineHistoryKind, BaselineStore, CapBaseline, ConnectVerdict, evaluate_connect,
};
use id_caps::cap_class::{CAP_CLASS_TABLE_VERSION, CLASS_CHAT_READ, CLASS_NET_OUT};

#[test]
fn evaluate_connect_handles_first_connect_and_same_release() {
    let classes = BTreeSet::from([CLASS_CHAT_READ]);
    let first = evaluate_connect(None, "rel-1", Some(&classes));
    assert_eq!(
        first,
        ConnectVerdict::FirstConnect {
            message_set: vec![CLASS_CHAT_READ.to_string()],
        }
    );

    let baseline = CapBaseline::establish(
        "world-1",
        "rel-1",
        BTreeSet::from([CLASS_CHAT_READ.to_string()]),
        CAP_CLASS_TABLE_VERSION,
        BaselineHistoryKind::Accept,
        "2026-12-09T00:00:00Z",
    );
    assert!(baseline.key_is_current());
    assert_eq!(
        evaluate_connect(Some(&baseline), "rel-1", Some(&classes)),
        ConnectVerdict::SameReleaseAndTable
    );
}

#[test]
fn evaluate_connect_holds_on_new_class_or_uncomputable_set() {
    let baseline = CapBaseline::establish(
        "world-1",
        "rel-1",
        BTreeSet::from([CLASS_CHAT_READ.to_string()]),
        CAP_CLASS_TABLE_VERSION,
        BaselineHistoryKind::Accept,
        "2026-12-09T00:00:00Z",
    );

    let widened = BTreeSet::from([CLASS_CHAT_READ, CLASS_NET_OUT]);
    let verdict = evaluate_connect(Some(&baseline), "rel-2", Some(&widened));
    assert!(matches!(verdict, ConnectVerdict::Hold(diff) if diff.triggers()));

    let unknown = evaluate_connect(Some(&baseline), "rel-2", None);
    assert!(matches!(unknown, ConnectVerdict::Hold(diff) if diff.triggers()));
}

#[test]
fn baseline_store_and_revoke_class_update_history() {
    let mut baseline = CapBaseline::establish(
        "world-2",
        "rel-1",
        BTreeSet::from([CLASS_CHAT_READ.to_string(), CLASS_NET_OUT.to_string()]),
        CAP_CLASS_TABLE_VERSION,
        BaselineHistoryKind::Pin,
        "2026-12-09T00:00:00Z",
    );
    assert!(baseline.revoke_class(CLASS_NET_OUT, "2026-12-09T01:00:00Z"));
    assert!(!baseline.revoke_class(CLASS_NET_OUT, "2026-12-09T01:05:00Z"));
    assert_eq!(baseline.history.len(), 2);
    assert!(baseline.key_is_current());

    let mut store = BaselineStore::new();
    store.insert(baseline);
    assert!(store.get("world-2").is_some());
    assert_eq!(store.baselines().count(), 1);
}
