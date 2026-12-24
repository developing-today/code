#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Cross-module property-based invariants across `cap_baseline`, `cap_profile`,
//! and `cap_state`.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_baseline::{
    BaselineHistoryKind, BaselineStore, CapBaseline, ConnectVerdict, evaluate_connect,
};
use id_caps::cap_class::CAP_CLASS_TABLE_VERSION;
use id_caps::cap_expr::{CapExpr, CapRequirementsDoc};
use id_caps::cap_profile::{CapName, CapProfileError, TypedCapProfile};
use id_caps::cap_state::{CAP_STATE_KIND, CAP_STATE_VERSION, CapStateError, CapStateEvent};
use id_caps::world_caps::PRODUCTION_CATALOG_ENTRIES;
use proptest::prelude::*;

proptest! {
    #[test]
    fn proptest_cap_baseline_connect_verdict_and_key_integrity(
        world_id in "[a-z0-9_-]{1,16}",
        rel_a in "rel-[a-z0-9]{1,8}",
        rel_b in "rel-[a-z0-9]{1,8}",
        extra_class in "[a-z]{3,10}",
    ) {
        let base_set = BTreeSet::from(["records.read".to_owned()]);
        let mut baseline = CapBaseline::establish(
            &world_id,
            &rel_a,
            base_set,
            CAP_CLASS_TABLE_VERSION,
            BaselineHistoryKind::Accept,
            "2026-12-22T16:07:56Z",
        );
        prop_assert!(baseline.key_is_current());

        // Same release and current table version short-circuits even when message_set is None.
        prop_assert_eq!(
            evaluate_connect(Some(&baseline), &rel_a, None),
            ConnectVerdict::SameReleaseAndTable
        );

        // No baseline + None message_set fails closed with Hold.
        prop_assert!(matches!(
            evaluate_connect(None, &rel_a, None),
            ConnectVerdict::Hold(_)
        ));

        // Different release with None message_set fails closed with Hold.
        if rel_a != rel_b {
            prop_assert!(matches!(
                evaluate_connect(Some(&baseline), &rel_b, None),
                ConnectVerdict::Hold(_)
            ));
            // Subset (empty) proceeds with narrowed = true.
            let empty: BTreeSet<&str> = BTreeSet::new();
            prop_assert_eq!(
                evaluate_connect(Some(&baseline), &rel_b, Some(&empty)),
                ConnectVerdict::Proceed {
                    message_set: Vec::new(),
                    narrowed: true,
                }
            );
            // Adding a brand-new class triggers Hold.
            if extra_class != "records.read" {
                let widened = BTreeSet::from(["records.read", extra_class.as_str()]);
                prop_assert!(matches!(
                    evaluate_connect(Some(&baseline), &rel_b, Some(&widened)),
                    ConnectVerdict::Hold(_)
                ));
            }
        }

        // Revoking a present class updates key and returns true; second revoke returns false.
        prop_assert!(baseline.revoke_class("records.read", "2026-12-22T16:08:00Z"));
        prop_assert!(!baseline.revoke_class("records.read", "2026-12-22T16:08:01Z"));
        prop_assert!(baseline.key_is_current());

        let mut store = BaselineStore::new();
        store.insert(baseline.clone());
        prop_assert_eq!(store.get(&world_id), Some(&baseline));
    }

    #[test]
    fn proptest_cap_profile_typed_roundtrip_and_unknown_name_rejection(
        idx_a in 0usize..PRODUCTION_CATALOG_ENTRIES.len(),
        idx_b in 0usize..PRODUCTION_CATALOG_ENTRIES.len(),
        unknown_suffix in "[a-z0-9]{2,8}",
    ) {
        let name_a = PRODUCTION_CATALOG_ENTRIES[idx_a].name;
        let name_b = PRODUCTION_CATALOG_ENTRIES[idx_b].name;

        let cap_a = CapName::parse(name_a).unwrap();
        prop_assert_eq!(cap_a.as_str(), name_a);
        prop_assert_eq!(cap_a.manifest().name, name_a);

        let unknown = format!("unknown.cap.{unknown_suffix}");
        prop_assert!(matches!(
            CapName::parse(&unknown),
            Err(CapProfileError::UnknownCapability { .. })
        ), "expected Err");

        let doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::AllOf(vec![
                CapExpr::atom_with_params(name_a, BTreeMap::new()),
                CapExpr::atom_with_params(name_b, BTreeMap::new()),
            ]),
            optional: Vec::new(),
        };
        let profile = TypedCapProfile::from_doc(&doc).unwrap();
        prop_assert_eq!(profile.to_doc(), doc);
        let names: BTreeSet<&str> = profile.names().into_iter().map(CapName::as_str).collect();
        prop_assert_eq!(names, BTreeSet::from([name_a, name_b]));

        let bad_doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::atom_with_params(&unknown, BTreeMap::new()),
            optional: Vec::new(),
        };
        prop_assert!(matches!(
            TypedCapProfile::from_doc(&bad_doc),
            Err(CapProfileError::UnknownCapability { .. })
        ), "expected Err");
    }

    #[test]
    fn proptest_cap_state_event_json_roundtrip_and_kind_version_guards(
        agreement_hash in "[0-9a-f]{64}",
        cap_name in "[a-z]{3,10}\\.[a-z]{3,10}",
        bad_kind in "[a-z_]{3,12}",
        bad_version in 2u32..100u32,
    ) {
        prop_assume!(bad_kind != CAP_STATE_KIND);
        let mut granted = BTreeMap::new();
        granted.insert(cap_name.clone(), BTreeMap::new());

        let ev = CapStateEvent {
            agreement_hash,
            granted,
            kind: CAP_STATE_KIND.to_owned(),
            optional: BTreeMap::new(),
            version: CAP_STATE_VERSION,
        };
        let encoded = ev.to_json().unwrap();
        let decoded = CapStateEvent::from_json(&encoded).unwrap();
        prop_assert_eq!(decoded, ev.clone());
        prop_assert!(ev.cap_granted(&cap_name));
        prop_assert!(!ev.cap_granted("not.granted"));
        prop_assert!(!ev.optional_granted("missing-opt"));

        // Wrong kind is rejected fail-closed.
        let mut wrong_kind = ev.clone();
        wrong_kind.kind = bad_kind.clone();
        let wrong_kind_json = wrong_kind.to_json().unwrap();
        prop_assert!(matches!(
            CapStateEvent::from_json(&wrong_kind_json),
            Err(CapStateError::WrongKind(k)) if k == bad_kind
        ));

        // Unsupported version is rejected fail-closed.
        let mut wrong_ver = ev;
        wrong_ver.version = bad_version;
        let wrong_ver_json = wrong_ver.to_json().unwrap();
        prop_assert!(matches!(
            CapStateEvent::from_json(&wrong_ver_json),
            Err(CapStateError::UnsupportedVersion(v)) if v == bad_version
        ));
    }
}
