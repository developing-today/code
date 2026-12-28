//! Cross-module property-based tests for `id_caps::cap_state` and
//! `id_caps::cap_diff`.
//!
//! Verifies canonical `CapStateEvent` JSON round-trips and fail-closed
//! deserialization guards alongside `cap_diff` subsumption poset invariants,
//! maximalisation idempotence, and fail-closed `uncomputable_diff`.
//!
//! Refs #4403, #25105.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_class::{
    CLASS_DEVICE_MICROPHONE, CLASS_DEVICE_MICROPHONE_CAPTURE, CLASS_FS_READ_ARBITRARY,
    CLASS_FS_SANDBOX, CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGE, CLASS_LAYOUT_PAGES,
    CLASS_NET_OUT, CLASS_NONE, CLASS_UNKNOWN,
};
use id_caps::cap_diff::{compare, covered_by, maximal_classes, subsumes, uncomputable_diff};
use id_caps::cap_state::{
    CAP_STATE_KIND, CAP_STATE_VERSION, CapStateError, CapStateEvent, CapStateOptional,
};
use id_caps::cap_expr::ShortfallReason;
use proptest::prelude::*;

const KNOWN_CLASSES: [&str; 10] = [
    CLASS_NONE,
    CLASS_UNKNOWN,
    CLASS_FS_SANDBOX,
    CLASS_FS_READ_ARBITRARY,
    CLASS_DEVICE_MICROPHONE,
    CLASS_DEVICE_MICROPHONE_CAPTURE,
    CLASS_LAYOUT_PAGE,
    CLASS_LAYOUT_PAGES,
    CLASS_LAYOUT_BACKGROUND,
    CLASS_NET_OUT,
];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn cap_state_json_roundtrip_and_cap_diff_reflexive_silent(
        hash_hex in "[0-9a-f]{16,64}",
        cap_names in prop::collection::btree_set("[a-z]{2,8}\\.[a-z]{2,8}", 0..6),
        opt_granted in any::<bool>(),
        class_mask in 0_u16..1024_u16,
    ) {
        let mut granted = BTreeMap::new();
        for name in &cap_names {
            granted.insert(name.clone(), BTreeMap::new());
        }
        let mut optional = BTreeMap::new();
        optional.insert(
            "opt.clause".to_owned(),
            CapStateOptional {
                granted: opt_granted,
                reason: if opt_granted {
                    None
                } else {
                    Some(ShortfallReason::UnknownCapability)
                },
                degrade_note: if opt_granted {
                    None
                } else {
                    Some("runs without optional clause".to_owned())
                },
            },
        );

        let event = CapStateEvent {
            agreement_hash: hash_hex,
            granted,
            kind: CAP_STATE_KIND.to_owned(),
            optional,
            version: CAP_STATE_VERSION,
        };

        let Ok(json) = event.to_json() else {
            return Err(TestCaseError::fail("CapStateEvent::to_json must succeed"));
        };
        let Ok(parsed) = CapStateEvent::from_json(&json) else {
            return Err(TestCaseError::fail("CapStateEvent::from_json must parse canonical output"));
        };
        prop_assert_eq!(&parsed, &event);
        prop_assert_eq!(parsed.granted_count(), cap_names.len());
        prop_assert_eq!(parsed.optional_count(), 1);
        prop_assert_eq!(parsed.optional_granted("opt.clause"), opt_granted);
        for name in &cap_names {
            prop_assert!(parsed.cap_granted(name));
        }

        // Build a subset of KNOWN_CLASSES from class_mask and verify cap_diff invariants.
        let mut set: BTreeSet<&str> = BTreeSet::new();
        for (bit, &cls) in KNOWN_CLASSES.iter().enumerate() {
            if (class_mask & (1_u16 << bit)) != 0 {
                set.insert(cls);
            }
        }
        let max_once = maximal_classes(&set);
        let max_twice = maximal_classes(&max_once);
        prop_assert_eq!(&max_once, &max_twice);

        // Comparing any set against itself (or its maximalised form) is always silent.
        let self_diff = compare(&max_once, &max_once);
        prop_assert!(self_diff.is_silent());
        prop_assert!(!self_diff.triggers());
        prop_assert_eq!(self_diff.len(), 0);

        let sub_diff = compare(&max_once, &set);
        prop_assert!(sub_diff.is_silent());
    }

    #[test]
    fn cap_diff_subsumption_poset_and_uncomputable_fail_closed(
        host_label in "[a-z0-9]{1,12}",
        tld in "[a-z]{2,6}",
        class_idx in 0_usize..KNOWN_CLASSES.len(),
    ) {
        let cls = KNOWN_CLASSES[class_idx];
        // Reflexivity and bottom element CLASS_NONE.
        prop_assert!(subsumes(cls, cls));
        prop_assert!(subsumes(cls, CLASS_NONE));

        // Explicit hierarchy edges.
        prop_assert!(subsumes(CLASS_FS_READ_ARBITRARY, CLASS_FS_SANDBOX));
        prop_assert!(!subsumes(CLASS_FS_SANDBOX, CLASS_FS_READ_ARBITRARY));
        prop_assert!(subsumes(CLASS_DEVICE_MICROPHONE_CAPTURE, CLASS_DEVICE_MICROPHONE));
        prop_assert!(!subsumes(CLASS_DEVICE_MICROPHONE, CLASS_DEVICE_MICROPHONE_CAPTURE));
        prop_assert!(subsumes(CLASS_LAYOUT_PAGES, CLASS_LAYOUT_PAGE));
        prop_assert!(subsumes(CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGES));
        prop_assert!(subsumes(CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGE));

        // CLASS_NET_OUT covers valid net.host.<host> but rejects wildcards or whitespace.
        let narrow_host = format!("net.host.{host_label}.{tld}");
        prop_assert!(subsumes(CLASS_NET_OUT, &narrow_host));
        prop_assert!(!subsumes(&narrow_host, CLASS_NET_OUT));
        prop_assert!(!subsumes(CLASS_NET_OUT, "net.host.*"));
        prop_assert!(!subsumes(CLASS_NET_OUT, "net.host.bad host"));
        prop_assert!(!subsumes(CLASS_NET_OUT, "net.host."));

        // CLASS_UNKNOWN is isolated: only subsumes itself and CLASS_NONE.
        if cls != CLASS_UNKNOWN && cls != CLASS_NONE {
            prop_assert!(!subsumes(CLASS_UNKNOWN, cls));
            prop_assert!(!subsumes(cls, CLASS_UNKNOWN));
        }

        // Fail-closed uncomputable diff always triggers with unknown.
        let uncomp = uncomputable_diff();
        prop_assert!(uncomp.triggers());
        prop_assert!(!uncomp.is_silent());
        prop_assert!(uncomp.has_unknown());
        prop_assert_eq!(uncomp.len(), 1);

        let mut net_baseline = BTreeSet::new();
        net_baseline.insert(CLASS_NET_OUT);
        prop_assert!(covered_by(&net_baseline, &narrow_host));
        prop_assert!(!covered_by(&net_baseline, CLASS_UNKNOWN));
    }

    #[test]
    fn cap_state_from_json_rejects_wrong_kind_version_and_invariant_violations(
        bad_kind in "[a-z]{3,10}",
        bad_version in 2_u32..100_u32,
        hash_hex in "[0-9a-f]{16,32}",
    ) {
        prop_assume!(bad_kind != CAP_STATE_KIND);

        let wrong_kind = CapStateEvent {
            agreement_hash: hash_hex.clone(),
            granted: BTreeMap::new(),
            kind: bad_kind.clone(),
            optional: BTreeMap::new(),
            version: CAP_STATE_VERSION,
        };
        let Ok(wrong_kind_json) = wrong_kind.to_json() else {
            return Err(TestCaseError::fail("serialization must succeed"));
        };
        prop_assert!(matches!(
            CapStateEvent::from_json(&wrong_kind_json),
            Err(CapStateError::WrongKind(k)) if k == bad_kind
        ));

        let wrong_ver = CapStateEvent {
            agreement_hash: hash_hex.clone(),
            granted: BTreeMap::new(),
            kind: CAP_STATE_KIND.to_owned(),
            optional: BTreeMap::new(),
            version: bad_version,
        };
        let Ok(wrong_ver_json) = wrong_ver.to_json() else {
            return Err(TestCaseError::fail("serialization must succeed"));
        };
        prop_assert!(matches!(
            CapStateEvent::from_json(&wrong_ver_json),
            Err(CapStateError::UnsupportedVersion(v)) if v == bad_version
        ));

        // Empty agreement_hash is refused.
        let empty_hash = CapStateEvent {
            agreement_hash: "   ".to_owned(),
            granted: BTreeMap::new(),
            kind: CAP_STATE_KIND.to_owned(),
            optional: BTreeMap::new(),
            version: CAP_STATE_VERSION,
        };
        let Ok(empty_hash_json) = empty_hash.to_json() else {
            return Err(TestCaseError::fail("serialization must succeed"));
        };
        prop_assert!(matches!(
            CapStateEvent::from_json(&empty_hash_json),
            Err(CapStateError::Json(_))
        ));

        // Granted optional clause with a degrade_note or reason is refused.
        let mut bad_opt = BTreeMap::new();
        bad_opt.insert(
            "opt.bad".to_owned(),
            CapStateOptional {
                granted: true,
                reason: Some(ShortfallReason::UnknownCapability),
                degrade_note: None,
            },
        );
        let invalid_opt_event = CapStateEvent {
            agreement_hash: hash_hex,
            granted: BTreeMap::new(),
            kind: CAP_STATE_KIND.to_owned(),
            optional: bad_opt,
            version: CAP_STATE_VERSION,
        };
        let Ok(invalid_opt_json) = invalid_opt_event.to_json() else {
            return Err(TestCaseError::fail("serialization must succeed"));
        };
        prop_assert!(matches!(
            CapStateEvent::from_json(&invalid_opt_json),
            Err(CapStateError::Json(_))
        ));
    }
}
