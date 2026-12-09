#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::cap_baseline::{
    BaselineHistoryKind, BaselineStore, CapBaseline, ConnectVerdict, evaluate_connect,
};
use id_caps::cap_class::{CAP_CLASS_TABLE_VERSION, CLASS_CHAT_READ, CLASS_NET_OUT};

#[test]
fn first_connect_without_baseline_returns_first_connect_verdict() {
    let msgs = BTreeSet::from([CLASS_CHAT_READ]);
    let verdict = evaluate_connect(None, "rel-1", Some(&msgs));
    match verdict {
        ConnectVerdict::FirstConnect { message_set } => {
            assert_eq!(message_set, vec![CLASS_CHAT_READ.to_owned()]);
        }
        other => assert_eq!(format!("{other:?}"), "FirstConnect"),
    }
}

#[test]
fn same_release_and_table_short_circuits_and_widening_holds() {
    let initial = BTreeSet::from([CLASS_CHAT_READ.to_owned()]);
    let baseline = CapBaseline::establish(
        "world-a",
        "rel-1",
        initial,
        CAP_CLASS_TABLE_VERSION,
        BaselineHistoryKind::Accept,
        "2026-12-09T00:00:00Z",
    );
    assert!(baseline.key_is_current());

    let same = BTreeSet::from([CLASS_CHAT_READ]);
    assert_eq!(
        evaluate_connect(Some(&baseline), "rel-1", Some(&same)),
        ConnectVerdict::SameReleaseAndTable
    );

    let widened = BTreeSet::from([CLASS_CHAT_READ, CLASS_NET_OUT]);
    match evaluate_connect(Some(&baseline), "rel-2", Some(&widened)) {
        ConnectVerdict::Hold(diff) => {
            assert!(diff.triggers());
            assert!(diff.new_classes.iter().any(|c| c == CLASS_NET_OUT));
        }
        other => assert_eq!(format!("{other:?}"), "Hold"),
    }
}

#[test]
fn store_tracks_revocation_and_narrowing() {
    let mut store = BaselineStore::new();
    let mut baseline = CapBaseline::establish(
        "world-b",
        "rel-1",
        BTreeSet::from([CLASS_CHAT_READ.to_owned(), CLASS_NET_OUT.to_owned()]),
        CAP_CLASS_TABLE_VERSION,
        BaselineHistoryKind::Accept,
        "2026-12-09T00:00:00Z",
    );
    assert!(baseline.revoke_class(CLASS_NET_OUT, "2026-12-09T01:00:00Z"));
    assert!(!baseline.revoke_class(CLASS_NET_OUT, "2026-12-09T01:01:00Z"));
    assert!(!baseline.message_set().contains(CLASS_NET_OUT));

    store.insert(baseline);
    let diff = store
        .evaluate("world-b", &BTreeSet::from([CLASS_CHAT_READ, CLASS_NET_OUT]))
        .expect("baseline must be stored");
    assert!(diff.triggers());
    assert_eq!(store.baselines().count(), 1);
}
