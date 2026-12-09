#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::cap_baseline::{
    BaselineHistoryKind, BaselineStore, CapBaseline, ConnectVerdict, evaluate_connect,
};
use id_caps::cap_class::{CAP_CLASS_TABLE_VERSION, CLASS_CHAT_READ, CLASS_CHAT_WRITE};

#[test]
fn establish_baseline_and_evaluate_same_release_short_circuit() {
    let set = BTreeSet::from([CLASS_CHAT_READ.to_owned()]);
    let baseline = CapBaseline::establish(
        "world-1",
        "rel-1",
        set,
        CAP_CLASS_TABLE_VERSION,
        BaselineHistoryKind::Accept,
        "2026-12-09T00:00:00Z",
    );
    assert!(baseline.key_is_current());
    assert_eq!(baseline.history.len(), 1);
    assert_eq!(
        evaluate_connect(Some(&baseline), "rel-1", None),
        ConnectVerdict::SameReleaseAndTable
    );
}

#[test]
fn evaluate_connect_handles_first_connect_and_uncomputable_fail_closed() {
    let new_set = BTreeSet::from([CLASS_CHAT_READ]);
    let first = evaluate_connect(None, "rel-1", Some(&new_set));
    assert!(matches!(first, ConnectVerdict::FirstConnect { .. }));

    let uncomputable = evaluate_connect(None, "rel-1", None);
    assert!(matches!(uncomputable, ConnectVerdict::Hold(diff) if diff.triggers()));
}

#[test]
fn baseline_store_tracks_revocation_and_narrowing() {
    let mut store = BaselineStore::new();
    let mut baseline = CapBaseline::establish(
        "world-2",
        "rel-1",
        BTreeSet::from([CLASS_CHAT_READ.to_owned(), CLASS_CHAT_WRITE.to_owned()]),
        CAP_CLASS_TABLE_VERSION,
        BaselineHistoryKind::Pin,
        "2026-12-09T00:00:00Z",
    );
    assert!(baseline.revoke_class(CLASS_CHAT_WRITE, "2026-12-09T00:01:00Z"));
    assert!(!baseline.revoke_class(CLASS_CHAT_WRITE, "2026-12-09T00:02:00Z"));
    store.insert(baseline);

    let diff = store
        .evaluate("world-2", &BTreeSet::from([CLASS_CHAT_READ, CLASS_CHAT_WRITE]))
        .unwrap();
    assert!(diff.triggers());
    assert_eq!(diff.new_classes, vec![CLASS_CHAT_WRITE]);
}
