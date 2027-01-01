//! Defensive offline-replay verification tests for `id_caps::cap_baseline`
//! (Refs #12921, #5959, #5958, #5960, #5999).
//!
//! Exercises length-framed `baseline_key` boundary collision resistance and
//! tamper detection, subsumption-aware narrowing and re-expansion holds,
//! incomparable class isolation (`fs.read.selected` vs `fs.read.arbitrary`),
//! fail-closed `CLASS_UNKNOWN` handling, full-denial empty-baseline behavior,
//! post-revoke same-release divergence between `CapBaseline::evaluate` and
//! `evaluate_connect`, full five-kind history audit trail and `BaselineStore`
//! JSON round-tripping, and multi-world store isolation/ordering.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_caps::cap_baseline::{
    BaselineHistoryKind, BaselineStore, CapBaseline, ConnectVerdict, evaluate_connect,
};
use id_caps::cap_class::{
    CAP_CLASS_TABLE_VERSION, CLASS_CHAT_READ, CLASS_CHAT_WRITE, CLASS_DEVICE_LOCATION,
    CLASS_DEVICE_MICROPHONE, CLASS_DEVICE_MICROPHONE_CAPTURE, CLASS_FS_READ_ARBITRARY,
    CLASS_FS_READ_SELECTED, CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGE, CLASS_UNKNOWN,
};
use id_caps::cap_diff::CapDiff;

const T0: &str = "2026-12-29T22:00:00Z";
const T1: &str = "2026-12-29T22:05:00Z";
const T2: &str = "2026-12-29T22:10:00Z";
const T3: &str = "2026-12-29T22:15:00Z";
const T4: &str = "2026-12-29T22:20:00Z";

fn owned_set(classes: &[&str]) -> BTreeSet<String> {
    classes.iter().copied().map(str::to_owned).collect()
}

fn ref_set<'a>(classes: &[&'a str]) -> BTreeSet<&'a str> {
    classes.iter().copied().collect()
}

#[test]
fn offline_replay_baseline_key_is_length_framed_and_detects_field_tampering() {
    // Length-framing prevents concatenation ambiguity across (world_id, release_identity)
    // and across adjacent message_set elements.
    let split_a = CapBaseline::establish(
        "world-a",
        "bc",
        owned_set(&[CLASS_CHAT_READ]),
        CAP_CLASS_TABLE_VERSION,
        BaselineHistoryKind::Accept,
        T0,
    );
    let split_b = CapBaseline::establish(
        "world-ab",
        "c",
        owned_set(&[CLASS_CHAT_READ]),
        CAP_CLASS_TABLE_VERSION,
        BaselineHistoryKind::Accept,
        T0,
    );
    assert_ne!(split_a.baseline_key, split_b.baseline_key);
    assert_eq!(split_a.baseline_key.len(), 64);
    assert!(split_a.key_is_current());
    assert!(split_b.key_is_current());

    // Tampering with any keyed field after deserialization invalidates key_is_current().
    let mut tampered_world = split_a.clone();
    tampered_world.world_id = "world-z".to_owned();
    assert!(!tampered_world.key_is_current());

    let mut tampered_release = split_a.clone();
    tampered_release.release_identity = "release-tampered".to_owned();
    assert!(!tampered_release.key_is_current());

    let mut tampered_set = split_a.clone();
    tampered_set
        .message_set
        .push(CLASS_DEVICE_LOCATION.to_owned());
    assert!(!tampered_set.key_is_current());

    let mut tampered_table = split_a.clone();
    tampered_table.table_version = CAP_CLASS_TABLE_VERSION + 1;
    assert!(!tampered_table.key_is_current());

    let mut tampered_key = split_a;
    tampered_key.baseline_key = "0".repeat(64);
    assert!(!tampered_key.key_is_current());
}

#[test]
fn offline_replay_subsumption_narrowing_proceeds_and_re_expansion_holds() {
    let mut baseline = CapBaseline::establish(
        "world-audio",
        "rel-1",
        owned_set(&[CLASS_DEVICE_MICROPHONE_CAPTURE, CLASS_LAYOUT_BACKGROUND]),
        CAP_CLASS_TABLE_VERSION,
        BaselineHistoryKind::Accept,
        T0,
    );

    // Narrower subsumed classes are covered and marked narrowed = true.
    let narrower = ref_set(&[CLASS_DEVICE_MICROPHONE, CLASS_LAYOUT_PAGE]);
    assert_eq!(
        evaluate_connect(Some(&baseline), "rel-2", Some(&narrower)),
        ConnectVerdict::Proceed {
            message_set: vec![
                CLASS_DEVICE_MICROPHONE.to_owned(),
                CLASS_LAYOUT_PAGE.to_owned(),
            ],
            narrowed: true,
        }
    );

    // Applying narrow() records Narrow and updates the baseline key.
    assert!(baseline.narrow(
        "rel-2",
        owned_set(&[CLASS_DEVICE_MICROPHONE, CLASS_LAYOUT_PAGE]),
        CAP_CLASS_TABLE_VERSION,
        T1,
    ));
    assert!(baseline.key_is_current());
    assert_eq!(
        baseline.history.last().map(|entry| entry.kind),
        Some(BaselineHistoryKind::Narrow)
    );

    // Re-requesting the broader classes after narrowing must Hold and disclose both.
    let re_expanded = ref_set(&[CLASS_DEVICE_MICROPHONE_CAPTURE, CLASS_LAYOUT_BACKGROUND]);
    assert_eq!(
        evaluate_connect(Some(&baseline), "rel-3", Some(&re_expanded)),
        ConnectVerdict::Hold(CapDiff {
            new_classes: vec![
                CLASS_DEVICE_MICROPHONE_CAPTURE.to_owned(),
                CLASS_LAYOUT_BACKGROUND.to_owned(),
            ],
        })
    );
}

#[test]
fn offline_replay_incomparable_fs_classes_never_subsume_each_other() {
    // Per #13004 §6, fs.read.arbitrary and fs.read.selected are incomparable.
    let arbitrary_baseline = CapBaseline::establish(
        "world-fs",
        "rel-1",
        owned_set(&[CLASS_FS_READ_ARBITRARY]),
        CAP_CLASS_TABLE_VERSION,
        BaselineHistoryKind::Accept,
        T0,
    );
    assert_eq!(
        evaluate_connect(
            Some(&arbitrary_baseline),
            "rel-2",
            Some(&ref_set(&[CLASS_FS_READ_SELECTED])),
        ),
        ConnectVerdict::Hold(CapDiff {
            new_classes: vec![CLASS_FS_READ_SELECTED.to_owned()],
        })
    );

    let selected_baseline = CapBaseline::establish(
        "world-fs",
        "rel-1",
        owned_set(&[CLASS_FS_READ_SELECTED]),
        CAP_CLASS_TABLE_VERSION,
        BaselineHistoryKind::Accept,
        T0,
    );
    assert_eq!(
        evaluate_connect(
            Some(&selected_baseline),
            "rel-2",
            Some(&ref_set(&[CLASS_FS_READ_ARBITRARY])),
        ),
        ConnectVerdict::Hold(CapDiff {
            new_classes: vec![CLASS_FS_READ_ARBITRARY.to_owned()],
        })
    );
}

#[test]
fn offline_replay_unknown_class_always_holds_and_refuses_narrowing() {
    let mut baseline = CapBaseline::establish(
        "world-unknown",
        "rel-1",
        owned_set(&[CLASS_CHAT_READ, CLASS_CHAT_WRITE]),
        CAP_CLASS_TABLE_VERSION,
        BaselineHistoryKind::Accept,
        T0,
    );
    let key_before = baseline.baseline_key.clone();

    let with_unknown = ref_set(&[CLASS_CHAT_READ, CLASS_UNKNOWN]);
    assert_eq!(
        evaluate_connect(Some(&baseline), "rel-2", Some(&with_unknown)),
        ConnectVerdict::Hold(CapDiff {
            new_classes: vec![CLASS_UNKNOWN.to_owned()],
        })
    );

    // Uncovered set containing unknown must never narrow or mutate history/key.
    assert!(!baseline.narrow(
        "rel-2",
        owned_set(&[CLASS_CHAT_READ, CLASS_UNKNOWN]),
        CAP_CLASS_TABLE_VERSION,
        T1,
    ));
    assert_eq!(baseline.baseline_key, key_before);
    assert_eq!(baseline.history.len(), 1);
}

#[test]
fn offline_replay_full_per_class_denial_yields_empty_baseline_that_holds_all_classes() {
    let mut baseline = CapBaseline::establish(
        "world-deny",
        "rel-1",
        owned_set(&[CLASS_CHAT_READ]),
        CAP_CLASS_TABLE_VERSION,
        BaselineHistoryKind::Accept,
        T0,
    );

    // Denying every requested class records an empty accepted message set.
    baseline.accept_minus_denied(
        "rel-2",
        owned_set(&[CLASS_CHAT_READ, CLASS_CHAT_WRITE]),
        &ref_set(&[CLASS_CHAT_READ, CLASS_CHAT_WRITE, CLASS_DEVICE_LOCATION]),
        CAP_CLASS_TABLE_VERSION,
        T1,
    );
    assert!(baseline.message_set.is_empty());
    assert!(baseline.key_is_current());
    assert_eq!(baseline.history.len(), 2);
    assert_eq!(baseline.history[1].kind, BaselineHistoryKind::Accept);
    assert!(baseline.history[1].message_set.is_empty());

    // Any non-empty request on a subsequent release holds and discloses all classes.
    assert_eq!(
        evaluate_connect(
            Some(&baseline),
            "rel-3",
            Some(&ref_set(&[CLASS_CHAT_READ, CLASS_CHAT_WRITE])),
        ),
        ConnectVerdict::Hold(CapDiff {
            new_classes: vec![CLASS_CHAT_READ.to_owned(), CLASS_CHAT_WRITE.to_owned()],
        })
    );
}

#[test]
fn offline_replay_grant_page_revoke_triggers_pure_evaluate_vs_same_release_short_circuit() {
    let mut baseline = CapBaseline::establish(
        "world-revoke",
        "rel-same",
        owned_set(&[CLASS_CHAT_READ, CLASS_CHAT_WRITE]),
        CAP_CLASS_TABLE_VERSION,
        BaselineHistoryKind::Accept,
        T0,
    );
    assert!(baseline.revoke_class(CLASS_CHAT_WRITE, T1));
    assert!(baseline.key_is_current());

    // Pure comparison detects the revoked class as new and triggers.
    let requested = ref_set(&[CLASS_CHAT_READ, CLASS_CHAT_WRITE]);
    let diff = baseline.evaluate(&requested);
    assert!(diff.triggers());
    assert_eq!(diff.new_classes, vec![CLASS_CHAT_WRITE.to_owned()]);

    // On a new release, evaluate_connect holds and discloses the revoked class.
    assert_eq!(
        evaluate_connect(Some(&baseline), "rel-next", Some(&requested)),
        ConnectVerdict::Hold(CapDiff {
            new_classes: vec![CLASS_CHAT_WRITE.to_owned()],
        })
    );

    // Documents current evaluate_connect behavior: revoke_class preserves
    // release_identity and table_version, so same-release evaluate_connect
    // hits the SameReleaseAndTable short-circuit before calling evaluate().
    assert_eq!(
        evaluate_connect(Some(&baseline), "rel-same", Some(&requested)),
        ConnectVerdict::SameReleaseAndTable
    );
}

#[test]
fn offline_replay_all_five_history_kinds_audit_trail_and_store_json_roundtrip() {
    let mut baseline = CapBaseline::establish(
        "world-history",
        "rel-1",
        owned_set(&[CLASS_CHAT_READ, CLASS_CHAT_WRITE]),
        CAP_CLASS_TABLE_VERSION,
        BaselineHistoryKind::Pin,
        T0,
    );
    assert!(baseline.narrow(
        "rel-2",
        owned_set(&[CLASS_CHAT_READ]),
        CAP_CLASS_TABLE_VERSION,
        T1,
    ));
    baseline.accept(
        "rel-3",
        owned_set(&[CLASS_CHAT_READ, CLASS_DEVICE_LOCATION]),
        CAP_CLASS_TABLE_VERSION,
        T2,
    );
    assert!(baseline.revoke_class(CLASS_DEVICE_LOCATION, T3));
    baseline.yolo_auto_accept(
        "rel-4",
        owned_set(&[CLASS_CHAT_READ, CLASS_DEVICE_LOCATION]),
        CAP_CLASS_TABLE_VERSION,
        T4,
    );

    let kinds: Vec<BaselineHistoryKind> = baseline.history.iter().map(|e| e.kind).collect();
    assert_eq!(
        kinds,
        vec![
            BaselineHistoryKind::Pin,
            BaselineHistoryKind::Narrow,
            BaselineHistoryKind::Accept,
            BaselineHistoryKind::GrantPageEdit,
            BaselineHistoryKind::YoloAutoAccept,
        ]
    );
    let timestamps: Vec<&str> = baseline.history.iter().map(|e| e.at.as_str()).collect();
    assert_eq!(timestamps, vec![T0, T1, T2, T3, T4]);
    assert!(baseline.key_is_current());

    let serialized = serde_json::to_value(&baseline).expect("serialize CapBaseline");
    assert_eq!(serialized["history"][0]["kind"], "pin");
    assert_eq!(serialized["history"][1]["kind"], "narrow");
    assert_eq!(serialized["history"][2]["kind"], "accept");
    assert_eq!(serialized["history"][3]["kind"], "grant-page-edit");
    assert_eq!(serialized["history"][4]["kind"], "yolo-auto-accept");

    let mut store = BaselineStore::new();
    store.insert(baseline);
    let store_json = serde_json::to_string(&store).expect("serialize BaselineStore");
    let round_tripped: BaselineStore =
        serde_json::from_str(&store_json).expect("deserialize BaselineStore");
    assert_eq!(round_tripped, store);
    assert!(
        round_tripped
            .get("world-history")
            .expect("world-history present")
            .key_is_current()
    );
}

#[test]
fn offline_replay_baseline_store_world_isolation_deterministic_order_and_overwrite() {
    let mut store = BaselineStore::new();
    for (world_id, class) in [
        ("world-c", CLASS_DEVICE_LOCATION),
        ("world-a", CLASS_CHAT_READ),
        ("world-b", CLASS_CHAT_WRITE),
    ] {
        store.insert(CapBaseline::establish(
            world_id,
            "rel-1",
            owned_set(&[class]),
            CAP_CLASS_TABLE_VERSION,
            BaselineHistoryKind::Accept,
            T0,
        ));
    }

    // Listing order is deterministic BTreeMap world_id order.
    let ids: Vec<&str> = store.baselines().map(|b| b.world_id.as_str()).collect();
    assert_eq!(ids, vec!["world-a", "world-b", "world-c"]);

    // Mutating one world does not alter sibling worlds.
    assert!(
        store
            .get_mut("world-a")
            .expect("world-a present")
            .revoke_class(CLASS_CHAT_READ, T1)
    );
    assert!(
        store
            .evaluate("world-a", &ref_set(&[CLASS_CHAT_READ]))
            .expect("world-a diff")
            .triggers()
    );
    assert!(
        !store
            .evaluate("world-b", &ref_set(&[CLASS_CHAT_WRITE]))
            .expect("world-b diff")
            .triggers()
    );
    assert!(
        store
            .evaluate("world-missing", &ref_set(&[CLASS_CHAT_READ]))
            .is_none()
    );

    // Inserting a new baseline for an existing world replaces the prior record.
    store.insert(CapBaseline::establish(
        "world-a",
        "rel-2",
        owned_set(&[CLASS_CHAT_READ, CLASS_CHAT_WRITE]),
        CAP_CLASS_TABLE_VERSION,
        BaselineHistoryKind::Pin,
        T2,
    ));
    let replaced = store.get("world-a").expect("world-a replaced");
    assert_eq!(replaced.release_identity, "rel-2");
    assert_eq!(replaced.history.len(), 1);
    assert_eq!(replaced.history[0].kind, BaselineHistoryKind::Pin);
    assert!(replaced.key_is_current());
}
