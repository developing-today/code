#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::cap_baseline::{
    BaselineHistoryKind, CapBaseline, ConnectVerdict, evaluate_connect,
};
use id_caps::cap_class::{
    CAP_CLASS_TABLE_VERSION, CLASS_CHAT_READ, CLASS_CHAT_WRITE, CLASS_WORLD_PRESENCE,
};

#[test]
fn evaluate_connect_handles_first_connect_and_same_release_short_circuit() {
    let set = BTreeSet::from([CLASS_CHAT_READ, CLASS_WORLD_PRESENCE]);
    let first = evaluate_connect(None, "rel-1", Some(&set));
    assert!(matches!(first, ConnectVerdict::FirstConnect { .. }));

    let baseline = CapBaseline::establish(
        "world-1",
        "rel-1",
        BTreeSet::from([
            CLASS_CHAT_READ.to_owned(),
            CLASS_WORLD_PRESENCE.to_owned(),
        ]),
        CAP_CLASS_TABLE_VERSION,
        BaselineHistoryKind::Accept,
        "2026-12-09T00:00:00Z",
    );
    assert_eq!(
        evaluate_connect(Some(&baseline), "rel-1", None),
        ConnectVerdict::SameReleaseAndTable
    );
}

#[test]
fn evaluate_connect_holds_on_expansion_and_uncomputable_inputs() {
    let baseline = CapBaseline::establish(
        "world-1",
        "rel-1",
        BTreeSet::from([CLASS_CHAT_READ.to_owned()]),
        CAP_CLASS_TABLE_VERSION,
        BaselineHistoryKind::Accept,
        "2026-12-09T00:00:00Z",
    );
    let expanded = BTreeSet::from([CLASS_CHAT_READ, CLASS_CHAT_WRITE]);
    match evaluate_connect(Some(&baseline), "rel-2", Some(&expanded)) {
        ConnectVerdict::Hold(diff) => assert!(diff.triggers()),
        other => assert!(matches!(other, ConnectVerdict::Hold(_))),
    }

    assert!(matches!(
        evaluate_connect(None, "rel-1", None),
        ConnectVerdict::Hold(_)
    ));
    assert!(matches!(
        evaluate_connect(Some(&baseline), "rel-2", None),
        ConnectVerdict::Hold(_)
    ));
}

#[test]
fn accept_minus_denied_excludes_denied_classes_and_records_history() {
    let mut baseline = CapBaseline::establish(
        "world-1",
        "rel-1",
        BTreeSet::from([CLASS_CHAT_READ.to_owned()]),
        CAP_CLASS_TABLE_VERSION,
        BaselineHistoryKind::Pin,
        "2026-12-09T00:00:00Z",
    );
    let new_set = BTreeSet::from([CLASS_CHAT_READ.to_owned(), CLASS_CHAT_WRITE.to_owned()]);
    let denied = BTreeSet::from([CLASS_CHAT_WRITE]);
    baseline.accept_minus_denied(
        "rel-2",
        new_set,
        &denied,
        CAP_CLASS_TABLE_VERSION,
        "2026-12-09T01:00:00Z",
    );
    assert!(baseline.message_set().contains(CLASS_CHAT_READ));
    assert!(!baseline.message_set().contains(CLASS_CHAT_WRITE));
    assert_eq!(baseline.history.len(), 2);
}
