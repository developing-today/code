//! Contract tests binding `WANTS_PROTOCOL.md` to `id_caps::used_caps`.
//!
//! Covers:
//! - §6.1 `UsedCaps::new` analyzer-sealing (#25003) and invariant enforcement
//! - §6.2 persisted JSON record wire format (`to_record`, `to_record_string`,
//!   `parse_record`) and duplicate-key rejection (#6520)
//! - §6.3 declaration pairing (`pair_with_declared` -> `CapPairing`)
//! - Track G purity partitioning (`partition_by_purity`, `PurityPartition`)
//! - Static analyzer (`derive_used_caps`) across capability positions (a)-(d),
//!   R4 dynamic fallback, partial entry-point scoping, unreachable diagnostics,
//!   and `UsedCapsError` taxonomy
//! - `proptest!` algebraic round-trip, pairing, and purity-partition invariants

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::path::{Path, PathBuf};

use id_caps::used_caps::{CapPairing, PurityPartition, UsedCaps, UsedCapsError, derive_used_caps};
use id_caps::world_caps::{
    ImpurityKind, PROVIDER_REGISTRY, PurityLevel, UNKNOWN_CAP_USAGE_KEY, WANTS_VERSION,
};
use proptest::prelude::*;

const PLATFORM_FIXTURE: &str = r#"platform ""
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

const JSON_FIXTURE: &str = r#"## JSON values.
Json := [Null, String(Str), Array(List(Json)), Object(List({ key : Str, value : Json }))].{
	encode : Json -> Str
	encode = |value| match value {
		String(text) => text
		_ => ""
	}
}
"#;

const CAP_FIXTURE: &str = r#"import Json
Cap := { next : U64 }.{
	empty : Cap
	empty = { next: 0 }

	issue : Cap, Str -> { session : Cap, id : Str }
	issue = |session, cap| { session: session, id: cap }

	forward : Cap, Str -> { session : Cap, id : Str }
	forward = |session, cap| issue(session, cap)

	records_read_req = |id| Json.Object([
		{ key: "id", value: Json.String(id) },
		{ key: "cap", value: Json.String("records.read") },
	])

	layout_self_req = |id| Json.Object([
		{ key: "id", value: Json.String(id) },
		{ key: "cap", value: Json.String("layout.self") },
	])
}
"#;

const APP_HEADER: &str = "app [program] { pf: platform \"../pf/platform.roc\" }\n\nimport pf.Cap\nimport pf.Json\n\nprogram = { init, update, wants }\n\n";

fn fixture_tree(app_body: &str) -> BTreeMap<PathBuf, String> {
    let mut defs = app_body.to_owned();
    if !defs.ends_with('\n') {
        defs.push('\n');
    }
    if !defs.contains("\nupdate =") && !defs.starts_with("update =") {
        defs.push_str("\nupdate = |model, _pid, _ev| model\n");
    }
    if !defs.contains("\nwants =") && !defs.starts_with("wants =") {
        defs.push_str("\nwants = |_model| \"{}\"\n");
    }
    BTreeMap::from([
        (
            PathBuf::from("/fx/pf/platform.roc"),
            PLATFORM_FIXTURE.to_owned(),
        ),
        (PathBuf::from("/fx/pf/Json.roc"), JSON_FIXTURE.to_owned()),
        (PathBuf::from("/fx/pf/Cap.roc"), CAP_FIXTURE.to_owned()),
        (
            PathBuf::from("/fx/app/main.roc"),
            format!("{APP_HEADER}{defs}"),
        ),
    ])
}

fn scan_app(app_body: &str) -> Result<UsedCaps, UsedCapsError> {
    derive_used_caps(&fixture_tree(app_body), Path::new("/fx/app/main.roc"), None)
}

fn cap_set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

#[test]
fn used_caps_new_enforces_sealing_and_section_6_1_invariants() -> Result<(), Box<dyn Error>> {
    // Public constructor must refuse certified = true (#25003).
    let forged = UsedCaps::new(
        cap_set(&["chat.say"]),
        true,
        cap_set(&["main.init"]),
        false,
        BTreeSet::new(),
    );
    assert!(matches!(forged, Err(UsedCapsError::InvalidRecord(_))));

    // Empty entry_points is rejected.
    let no_entries = UsedCaps::new(
        cap_set(&["chat.say"]),
        false,
        BTreeSet::new(),
        false,
        BTreeSet::new(),
    );
    assert!(matches!(no_entries, Err(UsedCapsError::InvalidRecord(_))));

    // Unknown non-catalog name in used is rejected.
    let bad_used = UsedCaps::new(
        cap_set(&["not.a.real.cap"]),
        false,
        cap_set(&["main.init"]),
        false,
        BTreeSet::new(),
    );
    assert!(matches!(bad_used, Err(UsedCapsError::InvalidRecord(_))));

    // Unknown non-catalog name in unreachable_refs is rejected.
    let bad_unreach = UsedCaps::new(
        BTreeSet::new(),
        false,
        cap_set(&["main.init"]),
        false,
        cap_set(&["not.a.real.cap"]),
    );
    assert!(matches!(bad_unreach, Err(UsedCapsError::InvalidRecord(_))));

    // Valid uncertified record accepts `<unknown>` and strips overlap from unreachable_refs.
    let valid = UsedCaps::new(
        cap_set(&["chat.say", UNKNOWN_CAP_USAGE_KEY]),
        false,
        cap_set(&["main.init"]),
        true,
        cap_set(&["chat.say", "time.now"]),
    )?;
    assert!(!valid.certified());
    assert!(valid.partial());
    assert_eq!(valid.used(), &cap_set(&["chat.say", UNKNOWN_CAP_USAGE_KEY]));
    assert_eq!(valid.unreachable_refs(), &cap_set(&["time.now"]));
    Ok(())
}

#[test]
fn persisted_record_wire_format_round_trips_and_rejects_malformed_json()
-> Result<(), Box<dyn Error>> {
    // Analyzer-certified record round-trips through to_record_string -> parse_record.
    let certified = scan_app(
        "init = |_seed| Cap.issue(Cap.empty, \"chat.say\")\n\ndead_helper = |_x| Cap.issue(Cap.empty, \"time.now\")\n",
    )?;
    assert!(certified.certified());
    assert!(!certified.partial());

    let wire = certified.to_record("worlds/test-chat");
    assert_eq!(wire["v"], serde_json::json!(WANTS_VERSION));
    assert_eq!(wire["subject"], serde_json::json!("worlds/test-chat"));
    assert_eq!(wire["certified"], serde_json::json!(true));
    assert_eq!(wire["scope"], serde_json::json!("whole-world"));
    assert_eq!(wire["used"], serde_json::json!(["chat.say"]));
    assert_eq!(
        wire["unreachable_refs"],
        serde_json::json!(["layout.self", "records.read", "time.now"])
    );

    let wire_str = certified.to_record_string("worlds/test-chat");
    assert_eq!(wire_str, certified.to_record_string("worlds/test-chat"));
    let (subject, parsed) = UsedCaps::parse_record(&wire_str)?;
    assert_eq!(subject, "worlds/test-chat");
    assert_eq!(parsed, certified);

    // Empty unreachable_refs must be omitted from the serialized JSON object.
    let no_unreach = UsedCaps::new(
        cap_set(&["chat.say"]),
        false,
        cap_set(&["main.init"]),
        false,
        BTreeSet::new(),
    )?;
    let no_unreach_json = no_unreach.to_record("worlds/clean");
    assert!(no_unreach_json.get("unreachable_refs").is_none());

    // Duplicate keys (#6520), wrong version, invalid scope, certified+partial, and certified+<unknown> must fail.
    let bad_records = [
        r#"{"v":1,"v":1,"subject":"w","used":[],"certified":false,"entry_points":["main.init"],"scope":"whole-world"}"#,
        r#"{"v":99,"subject":"w","used":[],"certified":false,"entry_points":["main.init"],"scope":"whole-world"}"#,
        r#"{"v":1,"used":[],"certified":false,"entry_points":["main.init"],"scope":"whole-world"}"#,
        r#"{"v":1,"subject":"w","used":[],"entry_points":["main.init"],"scope":"whole-world"}"#,
        r#"{"v":1,"subject":"w","used":[],"certified":false,"entry_points":["main.init"],"scope":"custom"}"#,
        r#"{"v":1,"subject":"w","used":[],"certified":true,"entry_points":["main.init"],"scope":"partial"}"#,
        r#"{"v":1,"subject":"w","used":["<unknown>"],"certified":true,"entry_points":["main.init"],"scope":"whole-world"}"#,
        r#"{"v":1,"subject":"w","used":"chat.say","certified":false,"entry_points":["main.init"],"scope":"whole-world"}"#,
        r#"{"v":1,"subject":"w","used":[123],"certified":false,"entry_points":["main.init"],"scope":"whole-world"}"#,
    ];
    for raw in bad_records {
        assert!(
            matches!(
                UsedCaps::parse_record(raw),
                Err(UsedCapsError::InvalidRecord(_))
            ),
            "expected InvalidRecord for: {raw}"
        );
    }
    Ok(())
}

#[test]
fn derive_used_caps_extracts_all_four_capability_positions() -> Result<(), Box<dyn Error>> {
    // Position (a): direct & forwarded `cap` parameter.
    // Position (b): `{ key: "cap", value: Json.String(...) }`.
    // Position (c): `{ key: "subscribe", value: Json.Array([Json.String("time.tick:1000"), Json.String("players")]) }`.
    // Position (d): serialized wants JSON document literal with `requests` + `subscribe`.
    let analyzed = scan_app(
        r#"init = |_seed| (Cap.forward(Cap.empty, "chat.say"), Cap.records_read_req("r1"))

update = |model, _pid, _ev| Json.Object([{ key: "subscribe", value: Json.Array([Json.String("time.tick:1000"), Json.String("players")]) }])

wants = |_model| "{\"v\":1,\"subscribe\":[\"time.tick:5000\"],\"requests\":[{\"id\":\"r2\",\"cap\":\"time.now\"},{\"id\":\"r3\",\"cap\":\"http.fetch\"}]}"
"#,
    )?;
    assert!(analyzed.certified());
    assert!(!analyzed.partial());
    assert_eq!(
        analyzed.used(),
        &cap_set(&[
            "chat.say",
            "http.fetch",
            "players",
            "records.read",
            "time.now",
            "time.tick",
        ])
    );
    Ok(())
}

#[test]
fn derive_used_caps_handles_r4_dynamic_partial_scope_and_errors() -> Result<(), Box<dyn Error>> {
    // R4 dynamic capability name: adds `<unknown>` and drops certification.
    let dynamic = scan_app(
        "helper = |name| Cap.issue(Cap.empty, name)\n\ninit = |_seed| helper(\"chat.say\")\n",
    )?;
    assert!(!dynamic.certified());
    assert!(dynamic.used().contains(UNKNOWN_CAP_USAGE_KEY));

    // Partial entry_points override: sets partial = true, certified = false,
    // and shifts capabilities only in unseeded `wants` into `unreachable_refs`.
    let tree = fixture_tree(
        r#"init = |_seed| Cap.issue(Cap.empty, "chat.say")

wants = |_model| "{\"v\":1,\"requests\":[{\"id\":\"r1\",\"cap\":\"time.now\"}]}"
"#,
    );
    let partial = derive_used_caps(
        &tree,
        Path::new("/fx/app/main.roc"),
        Some(&["main.init".to_owned()]),
    )?;
    assert!(partial.partial());
    assert!(!partial.certified());
    assert_eq!(partial.used(), &cap_set(&["chat.say"]));
    assert_eq!(
        partial.unreachable_refs(),
        &cap_set(&["layout.self", "records.read", "time.now"])
    );

    // VersionSkew on unknown literal in capability position.
    let skew = scan_app("init = |_seed| Cap.issue(Cap.empty, \"future.unknown.cap\")\n");
    assert!(matches!(skew, Err(UsedCapsError::VersionSkew { .. })));

    // EntryPoints error on unqualified or nonexistent entry point.
    let unqualified = derive_used_caps(
        &tree,
        Path::new("/fx/app/main.roc"),
        Some(&["init".to_owned()]),
    );
    assert!(matches!(unqualified, Err(UsedCapsError::EntryPoints(_))));

    let missing_ep = derive_used_caps(
        &tree,
        Path::new("/fx/app/main.roc"),
        Some(&["main.does_not_exist".to_owned()]),
    );
    assert!(matches!(missing_ep, Err(UsedCapsError::EntryPoints(_))));

    // Unparseable error on missing entry file.
    let missing_file = derive_used_caps(&tree, Path::new("/fx/app/missing.roc"), None);
    assert!(matches!(
        missing_file,
        Err(UsedCapsError::Unparseable { .. })
    ));
    Ok(())
}

#[test]
fn pairing_and_purity_partition_follow_fail_closed_semantics() -> Result<(), Box<dyn Error>> {
    // Certified pure scan (L1Pure capability only).
    let pure_scan = scan_app("init = |_seed| Cap.layout_self_req(\"r1\")\n")?;
    let pure_part: PurityPartition = pure_scan.partition_by_purity();
    assert!(pure_part.certified);
    assert!(pure_part.certified_pure);
    assert!(pure_scan.is_certified_pure());
    assert_eq!(pure_part.derived_level, PurityLevel::L1Pure);
    assert_eq!(pure_part.used_pure, cap_set(&["layout.self"]));
    assert!(pure_part.used_impure.is_empty());
    assert!(pure_part.impurities.is_empty());

    // Certified impure scan (http.fetch -> L5FetchImpure / ExternalIo).
    let fetch_scan = scan_app(
        r#"init = |_seed| Cap.layout_self_req("r0")

wants = |_model| "{\"v\":1,\"requests\":[{\"id\":\"r1\",\"cap\":\"http.fetch\"}]}"
"#,
    )?;
    let fetch_part = fetch_scan.partition_by_purity_with(&PROVIDER_REGISTRY);
    assert!(fetch_part.certified);
    assert!(!fetch_part.certified_pure);
    assert_eq!(fetch_part.derived_level, PurityLevel::L5FetchImpure);
    assert_eq!(fetch_part.used_pure, cap_set(&["layout.self"]));
    assert_eq!(fetch_part.used_impure, cap_set(&["http.fetch"]));
    assert_eq!(
        fetch_part.impurities.get("http.fetch"),
        Some(&ImpurityKind::ExternalIo)
    );

    // Certified pairing reports both under_declared and over_declared.
    let declared = cap_set(&["layout.self", "chat.say"]);
    let certified_pair: CapPairing = fetch_scan.pair_with_declared(&declared);
    assert_eq!(certified_pair.under_declared, cap_set(&["http.fetch"]));
    assert_eq!(certified_pair.over_declared, Some(cap_set(&["chat.say"])));
    assert!(!certified_pair.unknown_use);
    assert!(!certified_pair.partial);

    // Uncertified record with `<unknown>` fails closed in purity and suppresses over_declared.
    let uncertified = UsedCaps::new(
        cap_set(&["layout.self", UNKNOWN_CAP_USAGE_KEY]),
        false,
        cap_set(&["main.init"]),
        false,
        BTreeSet::new(),
    )?;
    let uncert_part = uncertified.partition_by_purity();
    assert!(!uncert_part.certified);
    assert!(!uncert_part.certified_pure);
    assert_eq!(uncert_part.derived_level, PurityLevel::UnscopedImpure);
    assert_eq!(
        uncert_part.impurities.get(UNKNOWN_CAP_USAGE_KEY),
        Some(&ImpurityKind::Unknown)
    );

    let uncert_pair = uncertified.pair_with_declared(&declared);
    assert!(uncert_pair.under_declared.is_empty());
    assert!(uncert_pair.unknown_use);
    assert_eq!(uncert_pair.over_declared, None);
    Ok(())
}

const SAMPLE_CAPS: &[&str] = &[
    "layout.self",
    "embed.slot",
    "time.now",
    "time.tick",
    "players",
    "chat.say",
    "records.read",
    "http.fetch",
];

fn subset_strategy(include_unknown: bool) -> impl Strategy<Value = BTreeSet<String>> {
    let mut pool: Vec<&'static str> = SAMPLE_CAPS.to_vec();
    if include_unknown {
        pool.push(UNKNOWN_CAP_USAGE_KEY);
    }
    prop::collection::btree_set(prop::sample::select(pool), 0..=6)
        .prop_map(|set| set.into_iter().map(str::to_owned).collect())
}

proptest! {
    #[test]
    fn prop_uncertified_record_round_trips_and_preserves_invariants(
        used in subset_strategy(true),
        unreachable in subset_strategy(false),
        declared in subset_strategy(false),
        partial in any::<bool>(),
        subject in "[a-z][a-z0-9/_-]{1,24}",
    ) {
        let entry_points = cap_set(&["main.init"]);
        let record = UsedCaps::new(used.clone(), false, entry_points, partial, unreachable)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        // Round-trip wire fidelity.
        let encoded = record.to_record_string(&subject);
        let (decoded_subject, decoded) = UsedCaps::parse_record(&encoded)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(decoded_subject, subject);
        prop_assert_eq!(&decoded, &record);

        // Pairing invariants for uncertified records.
        let pairing = record.pair_with_declared(&declared);
        prop_assert_eq!(pairing.partial, partial);
        prop_assert_eq!(pairing.unknown_use, used.contains(UNKNOWN_CAP_USAGE_KEY));
        prop_assert_eq!(pairing.over_declared, None);
        prop_assert!(!pairing.under_declared.contains(UNKNOWN_CAP_USAGE_KEY));
        prop_assert!(pairing.under_declared.is_disjoint(&declared));

        // Purity partition invariants: disjoint cover + fail-closed uncertified level.
        let part = record.partition_by_purity();
        prop_assert!(!part.certified);
        prop_assert!(!part.certified_pure);
        prop_assert_eq!(part.derived_level, PurityLevel::UnscopedImpure);
        prop_assert!(part.used_pure.is_disjoint(&part.used_impure));
        let union: BTreeSet<String> = part.used_pure.union(&part.used_impure).cloned().collect();
        prop_assert_eq!(&union, record.used());
        let impurity_keys: BTreeSet<String> = part.impurities.keys().cloned().collect();
        prop_assert_eq!(impurity_keys, part.used_impure);
    }
}
