// ABI.md drift audit (2027-01-02T14:14:33Z, base 0126da795ae2): pure-Rust cross-module
// proptest for id_caps::world_powers x cap_baseline (WorldPowers, CapBaseline,
// BaselineStore, evaluate_connect). Contains zero C/Roc FFI or ABI symbols;
// no ABI.md drift detected. Refs #20792
//! Cross-module property-based tests for `world_powers` x `cap_baseline`.
//!
//! Covers:
//! - `WorldPowers` bitmask Boolean algebra, attenuation via `intersect`, wire name
//!   and JSON serde round-trips, `from_bits` rejection of unrecognized high bits,
//!   legacy `WorldScopes` implication (`BUILDER`, `MODERATOR`), and `power_to_change_tag`.
//! - `CapBaseline` / `BaselineStore` / `evaluate_connect` transition invariants,
//!   SHA-256 `baseline_key` integrity across all five re-baselining paths,
//!   automatic narrowing idempotence, revocation re-prompting, and JSON round-trips.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_caps::cap_baseline::{
    BaselineHistoryKind, BaselineStore, CapBaseline, ConnectVerdict, evaluate_connect,
};
use id_caps::cap_class::{
    CAP_CLASS_TABLE_VERSION, CLASS_CHAT_READ, CLASS_CHAT_WRITE, CLASS_FS_READ_ARBITRARY,
    CLASS_FS_SANDBOX, CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGE, CLASS_WORLD_RECORDS,
    CLASS_WORLD_SCHEDULE,
};
use id_caps::world_powers::{MUTED_TAG, WorldPowers, power_to_change_tag};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

const SAMPLE_CLASSES: &[&str] = &[
    CLASS_CHAT_READ,
    CLASS_CHAT_WRITE,
    CLASS_FS_SANDBOX,
    CLASS_FS_READ_ARBITRARY,
    CLASS_LAYOUT_PAGE,
    CLASS_LAYOUT_BACKGROUND,
    CLASS_WORLD_RECORDS,
    CLASS_WORLD_SCHEDULE,
];

fn arb_powers() -> impl Strategy<Value = WorldPowers> {
    (0u16..=WorldPowers::all_recognized().bits())
        .prop_map(|bits| WorldPowers::from_bits(bits).expect("recognized power bits"))
}

fn arb_class_set() -> impl Strategy<Value = BTreeSet<String>> {
    proptest::collection::btree_set(
        proptest::sample::select(SAMPLE_CLASSES).prop_map(str::to_owned),
        0..=6,
    )
}

proptest! {
    #[test]
    fn prop_world_powers_algebra_and_encoding_round_trips(
        a in arb_powers(),
        b in arb_powers(),
        bad_hi in 1u16..=0x7Fu16,
    ) {
        // Bit and wire-name round-trips.
        prop_assert_eq!(WorldPowers::from_bits(a.bits()), Some(a));
        let names: Vec<&str> = a.names().collect();
        prop_assert_eq!(names.len() as u32, a.count());
        prop_assert_eq!(WorldPowers::from_names(names.iter().copied()), Some(a));

        // Display round-trips through comma-separated names.
        let rendered = a.to_string();
        if a.is_empty() {
            prop_assert!(rendered.is_empty());
        } else {
            let parsed = WorldPowers::from_names(rendered.split(','));
            prop_assert_eq!(parsed, Some(a));
        }

        // JSON serde round-trip.
        let json = serde_json::to_string(&a).expect("serialize WorldPowers");
        let decoded: WorldPowers = serde_json::from_str(&json).expect("deserialize WorldPowers");
        prop_assert_eq!(decoded, a);

        // Attenuation and Boolean algebra laws.
        let inter = a.intersect(b);
        prop_assert_eq!(inter, b.intersect(a));
        prop_assert_eq!(a.intersect(a), a);
        prop_assert!(inter.count() <= a.count().min(b.count()));
        prop_assert!(a.contains(inter));
        prop_assert!(b.contains(inter));
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert!(a.union(b).contains(a));
        prop_assert_eq!(a.difference(b).intersect(b), WorldPowers::EMPTY);
        prop_assert_eq!(a.difference(b).union(inter), a);

        // Unrecognized high bits (bits 9..15) must be rejected fail-closed.
        let invalid_bits = a.bits() | (bad_hi << 9);
        prop_assert_eq!(WorldPowers::from_bits(invalid_bits), None);
    }

    #[test]
    fn prop_world_powers_tag_routing_and_legacy_implication(
        tag in "[a-z0-9_-]{1,20}",
        granted in arb_powers(),
    ) {
        if tag == MUTED_TAG {
            prop_assert_eq!(power_to_change_tag(&tag), WorldPowers::MUTE);
        } else {
            prop_assert_eq!(power_to_change_tag(&tag), WorldPowers::TAG);
        }

        let builder_eff = WorldPowers::effective(WorldScopes::BUILDER, granted);
        prop_assert!(builder_eff.contains(WorldPowers::INSTALL));
        prop_assert!(builder_eff.contains(granted));

        let mod_eff = WorldPowers::effective(WorldScopes::MODERATOR, granted);
        prop_assert!(mod_eff.contains(WorldPowers::REVOKE));
        prop_assert!(mod_eff.contains(WorldPowers::BOOT));
        prop_assert!(mod_eff.contains(WorldPowers::MUTE));
        prop_assert!(mod_eff.contains(granted));
    }

    #[test]
    fn prop_cap_baseline_transitions_key_integrity_and_store_round_trip(
        world_id in "[a-z][a-z0-9_-]{1,16}",
        rel1 in "rel-[0-9a-f]{6}",
        rel2 in "rel-[0-9a-f]{6}",
        initial in arb_class_set(),
        extra in arb_class_set(),
    ) {
        let mut baseline = CapBaseline::establish(
            &world_id,
            &rel1,
            initial.clone(),
            CAP_CLASS_TABLE_VERSION,
            BaselineHistoryKind::Accept,
            "2026-12-25T15:00:00Z",
        );
        prop_assert!(baseline.key_is_current());
        prop_assert_eq!(baseline.history.len(), 1);

        // evaluate_connect short-circuits on same release + shipped table version.
        prop_assert_eq!(
            evaluate_connect(Some(&baseline), &rel1, None),
            ConnectVerdict::SameReleaseAndTable
        );

        // Uncomputable connect on a different release fails closed with unknown.
        let different_rel = format!("{rel2}-next");
        if different_rel != rel1 {
            match evaluate_connect(Some(&baseline), &different_rel, None) {
                ConnectVerdict::Hold(diff) => prop_assert!(diff.has_unknown()),
                other => prop_assert!(false, "expected Hold(unknown), got {other:?}"),
            }
        }

        // Narrowing to the same set is a no-op; narrowing to a strict subset mutates & records.
        prop_assert!(!baseline.narrow(
            &different_rel,
            initial.clone(),
            CAP_CLASS_TABLE_VERSION,
            "2026-12-25T15:01:00Z",
        ));
        prop_assert_eq!(baseline.history.len(), 1);

        if let Some(first_class) = initial.iter().next().cloned() {
            let mut narrower = initial.clone();
            narrower.remove(&first_class);
            let changed = baseline.narrow(
                &different_rel,
                narrower,
                CAP_CLASS_TABLE_VERSION,
                "2026-12-25T15:02:00Z",
            );
            prop_assert!(changed);
            prop_assert!(baseline.key_is_current());
            prop_assert_eq!(baseline.history.last().map(|h| h.kind), Some(BaselineHistoryKind::Narrow));
        }

        // accept_minus_denied excludes every denied class and keeps baseline_key current.
        let mut union_set: BTreeSet<String> = initial.union(&extra).cloned().collect();
        union_set.insert(CLASS_WORLD_SCHEDULE.to_owned());
        let denied = BTreeSet::from([CLASS_WORLD_SCHEDULE]);
        baseline.accept_minus_denied(
            &different_rel,
            union_set,
            &denied,
            CAP_CLASS_TABLE_VERSION,
            "2026-12-25T15:03:00Z",
        );
        prop_assert!(baseline.key_is_current());
        prop_assert!(!baseline.message_set().contains(CLASS_WORLD_SCHEDULE));

        // Store insert & JSON serde round-trip.
        let mut store = BaselineStore::new();
        store.insert(baseline.clone());
        let json = serde_json::to_string(&store).expect("serialize BaselineStore");
        let parsed: BaselineStore = serde_json::from_str(&json).expect("deserialize BaselineStore");
        prop_assert_eq!(parsed.get(&world_id), Some(&baseline));
    }
}

#[test]
fn cap_baseline_revoke_triggers_and_first_connect_paths() {
    let empty_set: BTreeSet<&str> = BTreeSet::from([CLASS_CHAT_READ]);
    assert_eq!(
        evaluate_connect(None, "rel-1", Some(&empty_set)),
        ConnectVerdict::FirstConnect {
            message_set: vec![CLASS_CHAT_READ.to_owned()],
        }
    );
    match evaluate_connect(None, "rel-1", None) {
        ConnectVerdict::Hold(diff) => assert!(diff.has_unknown()),
        other => panic!("expected Hold(unknown), got {other:?}"),
    }

    let mut b = CapBaseline::establish(
        "world-a",
        "rel-1",
        BTreeSet::from([CLASS_CHAT_READ.to_owned(), CLASS_WORLD_RECORDS.to_owned()]),
        CAP_CLASS_TABLE_VERSION,
        BaselineHistoryKind::Pin,
        "2026-12-25T15:00:00Z",
    );
    assert!(b.revoke_class(CLASS_CHAT_READ, "2026-12-25T15:05:00Z"));
    assert!(!b.revoke_class(CLASS_CHAT_READ, "2026-12-25T15:06:00Z"));
    assert!(b.key_is_current());
    let diff = b.evaluate(&BTreeSet::from([CLASS_CHAT_READ]));
    assert!(diff.triggers());
    assert!(diff.contains(CLASS_CHAT_READ));
}
