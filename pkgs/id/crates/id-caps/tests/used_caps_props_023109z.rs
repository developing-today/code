//! Property-based tests for `id_caps::used_caps` invariants.
//!
//! Covers `#25003` certification sealing in `UsedCaps::new`, lossless JSON
//! record round-tripping (`to_record_string` / `parse_record`), purity
//! partitioning fail-closed semantics, `pair_with_declared` suppression rules,
//! and end-to-end `derive_used_caps` static/dynamic/partial/version-skew cases.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use id_caps::used_caps::{UsedCaps, UsedCapsError, derive_used_caps};
use id_caps::world_caps::{PurityLevel, UNKNOWN_CAP_USAGE_KEY};
use proptest::prelude::*;

const PLATFORM: &str = r#"platform ""
    requires {
        [Model : model] for program : {
            init : U64 -> model,
            update : model, U64, Str -> model,
            wants : model -> Str,
        }
    }
    exposes [Cap, Json]
    packages {}
    provides { "roc_init": init_for_host }

import Cap
import Json

init_for_host = |seed| Box.box((program.init)(seed))
"#;

const JSON_MOD: &str = r#"## JSON values.
Json := [Null, String(Str), Array(List(Json)), Object(List({ key : Str, value : Json }))].{
	encode : Json -> Str
	encode = |value| match value {
		String(text) => text
		_ => ""
	}
}
"#;

const CAP_MOD: &str = r#"import Json
Cap := { next : U64 }.{
	empty : Cap
	empty = { next: 0 }

	chat_request = |id| Json.Object([
		{ key: "id", value: Json.String(id) },
		{ key: "cap", value: Json.String("chat.say") },
	])

	read_request = |id| Json.Object([{ key: "id", value: Json.String(id) }, { key: "cap", value: Json.String("records.read") }])

	at_request = |id| Json.Object([{ key: "cap", value: Json.String("schedule.at") }])

	loc_request = |id| Json.Object([{ key: "cap", value: Json.String("loc.position") }])

	now_request = |id| Json.Object([{ key: "cap", value: Json.String("time.now") }])

	request = |id, cap| Json.Object([{ key: "id", value: Json.String(id) }, { key: "cap", value: Json.String(cap) }])
}
"#;

const HEADER: &str = "app [program] { pf: platform \"../pf/platform.roc\" }\n\nimport pf.Cap\nimport pf.Json\n\nprogram = { init, update, wants }\n\n";

fn roc_tree(app_body: &str) -> BTreeMap<PathBuf, String> {
    BTreeMap::from([
        (PathBuf::from("/fx/pf/platform.roc"), PLATFORM.to_owned()),
        (PathBuf::from("/fx/pf/Json.roc"), JSON_MOD.to_owned()),
        (PathBuf::from("/fx/pf/Cap.roc"), CAP_MOD.to_owned()),
        (
            PathBuf::from("/fx/app/main.roc"),
            format!("{HEADER}{app_body}"),
        ),
    ])
}

fn known_cap_strat() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("chat.say".to_owned()),
        Just("records.read".to_owned()),
        Just("schedule.at".to_owned()),
        Just("loc.position".to_owned()),
        Just("time.now".to_owned()),
    ]
}

fn used_set_strat() -> impl Strategy<Value = BTreeSet<String>> {
    proptest::collection::btree_set(
        prop_oneof![known_cap_strat(), Just(UNKNOWN_CAP_USAGE_KEY.to_owned())],
        0..=6,
    )
}

fn known_set_strat() -> impl Strategy<Value = BTreeSet<String>> {
    proptest::collection::btree_set(known_cap_strat(), 0..=5)
}

fn entry_points_strat() -> impl Strategy<Value = BTreeSet<String>> {
    proptest::collection::btree_set(
        prop_oneof![
            Just("main.init".to_owned()),
            Just("main.update".to_owned()),
            Just("main.wants".to_owned()),
        ],
        1..=3,
    )
}

fn subject_strat() -> impl Strategy<Value = String> {
    proptest::collection::vec(prop::char::range('a', 'z'), 1..=20)
        .prop_map(|chars| chars.into_iter().collect())
}

proptest! {
    #[test]
    fn prop_used_caps_new_seals_certified_and_roundtrips_record(
        used in used_set_strat(),
        entry_points in entry_points_strat(),
        partial in any::<bool>(),
        unreachable_refs in known_set_strat(),
        subject in subject_strat(),
    ) {
        // #25003: public UsedCaps::new must always reject certified = true.
        let sealed = UsedCaps::new(
            used.clone(),
            true,
            entry_points.clone(),
            partial,
            unreachable_refs.clone(),
        );
        prop_assert!(matches!(sealed, Err(UsedCapsError::InvalidRecord(_))));

        // Uncertified construction succeeds and strips any unreachable_refs that are in used.
        let rec = UsedCaps::new(
            used.clone(),
            false,
            entry_points.clone(),
            partial,
            unreachable_refs.clone(),
        )
        .map_err(|e| TestCaseError::fail(e.to_string()))?;

        prop_assert!(!rec.certified());
        prop_assert_eq!(rec.partial(), partial);
        prop_assert_eq!(rec.used(), &used);
        prop_assert_eq!(rec.entry_points(), &entry_points);
        for name in rec.unreachable_refs() {
            prop_assert!(!rec.used().contains(name));
        }

        // Lossless JSON record round-trip.
        let serialized = rec.to_record_string(&subject);
        let (parsed_subject, parsed) =
            UsedCaps::parse_record(&serialized).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(parsed_subject, subject);
        prop_assert_eq!(parsed, rec);
    }

    #[test]
    fn prop_purity_partition_and_pairing_invariants(
        used in used_set_strat(),
        declared in known_set_strat(),
        entry_points in entry_points_strat(),
        partial in any::<bool>(),
    ) {
        let rec = UsedCaps::new(used.clone(), false, entry_points, partial, BTreeSet::new())
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let part = rec.partition_by_purity();
        // Disjoint partition of used().
        prop_assert!(part.used_pure.is_disjoint(&part.used_impure));
        let union: BTreeSet<String> = part.used_pure.union(&part.used_impure).cloned().collect();
        prop_assert_eq!(union, used.clone());
        prop_assert_eq!(part.used_pure, rec.used_pure());
        prop_assert_eq!(part.used_impure.clone(), rec.used_impure());
        for imp in &part.used_impure {
            prop_assert!(part.impurities.contains_key(imp));
        }
        if used.contains(UNKNOWN_CAP_USAGE_KEY) {
            prop_assert!(part.used_impure.contains(UNKNOWN_CAP_USAGE_KEY));
        }
        // Uncertified records fail closed on structural purity.
        prop_assert!(!part.certified);
        prop_assert!(!part.certified_pure);
        prop_assert!(!rec.is_certified_pure());
        prop_assert_eq!(part.derived_level, PurityLevel::UnscopedImpure);

        // Pairing invariants for uncertified record: over_declared suppressed to None.
        let pairing = rec.pair_with_declared(&declared);
        let expected_under: BTreeSet<String> = used
            .iter()
            .filter(|n| n.as_str() != UNKNOWN_CAP_USAGE_KEY && !declared.contains(*n))
            .cloned()
            .collect();
        prop_assert_eq!(pairing.under_declared, expected_under);
        prop_assert_eq!(pairing.unknown_use, used.contains(UNKNOWN_CAP_USAGE_KEY));
        prop_assert_eq!(pairing.over_declared, None);
        prop_assert_eq!(pairing.partial, partial);
    }

    #[test]
    fn prop_derive_used_caps_certified_and_partial_modes(
        use_chat in any::<bool>(),
        use_read in any::<bool>(),
        use_now in any::<bool>(),
        declared in known_set_strat(),
    ) {
        let mut calls = Vec::new();
        let mut expected = BTreeSet::new();
        if use_chat {
            calls.push("Cap.chat_request(\"1\")");
            expected.insert("chat.say".to_owned());
        }
        if use_read {
            calls.push("Cap.read_request(\"2\")");
            expected.insert("records.read".to_owned());
        }
        if use_now {
            calls.push("Cap.now_request(\"3\")");
            expected.insert("time.now".to_owned());
        }
        let body_expr = if calls.is_empty() {
            "Json.encode(Json.Null)".to_owned()
        } else {
            format!("Json.encode(Json.Array([{}]))", calls.join(", "))
        };
        let app = format!(
            "init = |_seed| 0\n\
             update = |m, _t, _e| m\n\
             wants = |_m| {body_expr}\n\
             dead_helper = |_| Cap.loc_request(\"dead\")\n"
        );
        let sources = roc_tree(&app);
        let entry = Path::new("/fx/app/main.roc");

        // Full scan is certified and tracks unreachable_refs separately.
        let full = derive_used_caps(&sources, entry, None)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(full.certified());
        prop_assert!(!full.partial());
        prop_assert_eq!(full.used(), &expected);
        prop_assert!(full.unreachable_refs().contains("loc.position"));

        // Certified pairing computes over_declared = declared - used.
        let pairing = full.pair_with_declared(&declared);
        let expected_over: BTreeSet<String> = declared.difference(&expected).cloned().collect();
        prop_assert_eq!(pairing.over_declared, Some(expected_over));

        // Partial scan (single entry point) is partial and uncertified.
        let partial_scan = derive_used_caps(&sources, entry, Some(&["main.init".to_owned()]))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(partial_scan.partial());
        prop_assert!(!partial_scan.certified());
        prop_assert!(partial_scan.used().is_empty());
    }
}

#[test]
fn used_caps_rejects_dynamic_version_skew_and_invalid_records() {
    // Dynamic capability name forces <unknown> and certified = false.
    let dyn_app = "init = |_seed| 0\n\
                   update = |m, _t, _e| m\n\
                   wants = |m| Json.encode(Cap.request(\"1\", m))\n";
    let dyn_sources = roc_tree(dyn_app);
    let dyn_res = derive_used_caps(&dyn_sources, Path::new("/fx/app/main.roc"), None);
    assert!(dyn_res.is_ok());
    if let Ok(rec) = dyn_res {
        assert!(!rec.certified());
        assert!(rec.used().contains(UNKNOWN_CAP_USAGE_KEY));
    }

    // Unknown literal capability name triggers VersionSkew.
    let skew_app = "init = |_seed| 0\n\
                    update = |m, _t, _e| m\n\
                    wants = |_m| Json.encode(Cap.request(\"1\", \"not.a.real.cap\"))\n";
    let skew_sources = roc_tree(skew_app);
    let skew_res = derive_used_caps(&skew_sources, Path::new("/fx/app/main.roc"), None);
    assert!(matches!(skew_res, Err(UsedCapsError::VersionSkew { .. })));

    // Unqualified entry_points override triggers EntryPoints error.
    let ep_res = derive_used_caps(
        &dyn_sources,
        Path::new("/fx/app/main.roc"),
        Some(&["init".to_owned()]),
    );
    assert!(matches!(ep_res, Err(UsedCapsError::EntryPoints(_))));

    // Empty entry_points or unknown cap name in UsedCaps::new triggers InvalidRecord.
    assert!(matches!(
        UsedCaps::new(
            BTreeSet::new(),
            false,
            BTreeSet::new(),
            false,
            BTreeSet::new()
        ),
        Err(UsedCapsError::InvalidRecord(_))
    ));
    assert!(matches!(
        UsedCaps::new(
            BTreeSet::from(["bogus.cap".to_owned()]),
            false,
            BTreeSet::from(["main.init".to_owned()]),
            false,
            BTreeSet::new(),
        ),
        Err(UsedCapsError::InvalidRecord(_))
    ));
    assert!(matches!(
        UsedCaps::parse_record("not-json"),
        Err(UsedCapsError::InvalidRecord(_))
    ));
}
