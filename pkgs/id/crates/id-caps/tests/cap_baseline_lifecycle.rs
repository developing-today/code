#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_caps::cap_baseline::{
    BaselineHistoryKind, BaselineStore, CapBaseline, ConnectVerdict, evaluate_connect,
};
use id_caps::cap_class::{CAP_CLASS_TABLE_VERSION, CLASS_CHAT_READ, CLASS_NET_OUT};

#[test]
fn baseline_establish_evaluate_connect_and_narrow_flow() {
    let initial = BTreeSet::from([CLASS_CHAT_READ.to_owned(), CLASS_NET_OUT.to_owned()]);
    let initial_refs = BTreeSet::from([CLASS_CHAT_READ, CLASS_NET_OUT]);

    let first = evaluate_connect(None, "rel-1", Some(&initial_refs));
    assert!(matches!(first, ConnectVerdict::FirstConnect { .. }));

    let mut baseline = CapBaseline::establish(
        "world-a",
        "rel-1",
        initial,
        CAP_CLASS_TABLE_VERSION,
        BaselineHistoryKind::Accept,
        "2026-01-01T00:00:00Z",
    );
    assert!(baseline.key_is_current());
    assert_eq!(
        evaluate_connect(Some(&baseline), "rel-1", Some(&initial_refs)),
        ConnectVerdict::SameReleaseAndTable
    );

    let narrower_refs = BTreeSet::from([CLASS_CHAT_READ]);
    let verdict = evaluate_connect(Some(&baseline), "rel-2", Some(&narrower_refs));
    assert!(matches!(
        verdict,
        ConnectVerdict::Proceed { narrowed: true, .. }
    ));

    let changed = baseline.narrow(
        "rel-2",
        BTreeSet::from([CLASS_CHAT_READ.to_owned()]),
        CAP_CLASS_TABLE_VERSION,
        "2026-01-02T00:00:00Z",
    );
    assert!(changed);
    assert!(!baseline.message_set().contains(CLASS_NET_OUT));

    let hold = evaluate_connect(Some(&baseline), "rel-3", Some(&initial_refs));
    assert!(matches!(hold, ConnectVerdict::Hold(_)));
}

#[test]
fn baseline_store_revoke_and_accept_minus_denied() {
    let mut store = BaselineStore::new();
    let mut bl = CapBaseline::establish(
        "world-b",
        "rel-1",
        BTreeSet::from([CLASS_CHAT_READ.to_owned()]),
        CAP_CLASS_TABLE_VERSION,
        BaselineHistoryKind::Accept,
        "2026-01-01T00:00:00Z",
    );
    bl.accept_minus_denied(
        "rel-2",
        BTreeSet::from([CLASS_CHAT_READ.to_owned(), CLASS_NET_OUT.to_owned()]),
        &BTreeSet::from([CLASS_NET_OUT]),
        CAP_CLASS_TABLE_VERSION,
        "2026-01-02T00:00:00Z",
    );
    assert!(!bl.message_set().contains(CLASS_NET_OUT));
    assert!(bl.revoke_class(CLASS_CHAT_READ, "2026-01-03T00:00:00Z"));
    assert!(!bl.revoke_class(CLASS_CHAT_READ, "2026-01-04T00:00:00Z"));

    store.insert(bl);
    assert!(store.get("world-b").is_some());
    assert_eq!(store.baselines().count(), 1);
    let diff = store
        .evaluate("world-b", &BTreeSet::from([CLASS_CHAT_READ]))
        .unwrap();
    assert!(diff.triggers());
}
