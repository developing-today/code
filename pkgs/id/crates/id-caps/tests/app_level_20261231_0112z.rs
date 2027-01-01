#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_caps::app_level` purity level derivation,
//! set-based coverage, embed/integrate composition, and manifest declarations
//! (Refs #18744).

use std::collections::BTreeSet;
use std::error::Error;

use id_caps::app_level::{
    AppLevel, CapSource, DECLARED_LEVEL_UNCOVERED, DeclaredLevel, EmbedLevels, InputClass,
    LevelRefusal, check_declared, derive_level, embed_levels, integrate_levels, source_of,
};
use id_caps::used_caps::UsedCaps;
use id_caps::world_caps::{PROVIDER_REGISTRY, UNKNOWN_CAP_USAGE_KEY, WANTS_VERSION};

fn certified_used_caps(names: &[&str]) -> UsedCaps {
    let record = serde_json::json!({
        "v": WANTS_VERSION,
        "subject": "app.lane_a_purity_probe",
        "used": names,
        "certified": true,
        "entry_points": ["main.program"],
        "scope": "whole-world",
    });
    let (_subject, parsed) = UsedCaps::parse_record(&record.to_string()).unwrap();
    parsed
}

fn level_of(classes: &[InputClass], outward: bool, certified: bool) -> AppLevel {
    AppLevel {
        classes: classes.iter().copied().collect(),
        outward,
        certified,
    }
}

#[test]
fn input_class_ranks_and_cap_source_mapping_cover_all_variants() {
    let ordered = [
        InputClass::Declared,
        InputClass::Journal,
        InputClass::GraphSnapshot,
        InputClass::ExternalCaptures,
        InputClass::PhaseRecords,
    ];
    for (idx, class) in ordered.iter().enumerate() {
        assert_eq!(class.rank(), u8::try_from(idx + 1).unwrap());
    }
    for pair in ordered.windows(2) {
        assert!(pair[0] < pair[1]);
    }

    assert_eq!(CapSource::Pure.input_class(), None);
    assert_eq!(
        CapSource::WorldLocal.input_class(),
        Some(InputClass::Journal)
    );
    assert_eq!(
        CapSource::ClientDevice.input_class(),
        Some(InputClass::ExternalCaptures)
    );
    assert_eq!(
        CapSource::External.input_class(),
        Some(InputClass::ExternalCaptures)
    );
    assert_eq!(
        CapSource::OtherApp.input_class(),
        Some(InputClass::PhaseRecords)
    );
    assert_eq!(CapSource::Outward.input_class(), None);
    assert_eq!(CapSource::Unknown.input_class(), None);

    assert_eq!(source_of("RocJson"), CapSource::Pure);
    assert_eq!(source_of("kv.get"), CapSource::WorldLocal);
    assert_eq!(source_of("loc.position"), CapSource::ClientDevice);
    assert_eq!(source_of("http.fetch"), CapSource::External);
    assert_eq!(source_of("ipc.call"), CapSource::OtherApp);
    assert_eq!(source_of("notify"), CapSource::Outward);
    assert_eq!(source_of("*"), CapSource::Unknown);
    assert_eq!(source_of(UNKNOWN_CAP_USAGE_KEY), CapSource::Unknown);
    assert_eq!(source_of("unregistered.capability"), CapSource::Unknown);
}

#[test]
fn app_level_covers_is_set_based_and_uncertified_fails_closed() {
    let pure = AppLevel::pure();
    assert_eq!(pure.rank(), Some(0));
    assert!(!pure.outward);
    assert!(pure.certified);

    let uncertified = AppLevel::default();
    assert!(!uncertified.certified);
    assert_eq!(uncertified.rank(), None);

    let all_declared = level_of(
        &[
            InputClass::Declared,
            InputClass::Journal,
            InputClass::GraphSnapshot,
            InputClass::ExternalCaptures,
            InputClass::PhaseRecords,
        ],
        true,
        true,
    );
    assert!(!all_declared.covers(&uncertified));

    // Higher display rank alone does not cover a lower-rank class that was omitted.
    let phase_only = level_of(&[InputClass::PhaseRecords], false, true);
    let journal_only = level_of(&[InputClass::Journal], false, true);
    assert_eq!(phase_only.rank(), Some(5));
    assert_eq!(journal_only.rank(), Some(2));
    assert!(!phase_only.covers(&journal_only));

    // Outward effects must also be declared explicitly.
    let journal_outward = level_of(&[InputClass::Journal], true, true);
    assert!(!journal_only.covers(&journal_outward));
    assert!(journal_outward.covers(&journal_only));
    assert!(journal_outward.covers(&journal_outward));

    // Integration unions classes, ORs outward, and ANDs certification.
    let integrated = integrate_levels(&phase_only, &journal_outward);
    assert_eq!(
        integrated,
        level_of(&[InputClass::Journal, InputClass::PhaseRecords], true, true)
    );
    assert_eq!(integrated.rank(), Some(5));

    let tainted = integrate_levels(&integrated, &uncertified);
    assert!(!tainted.certified);
    assert_eq!(tainted.rank(), None);
    assert!(tainted.outward);
    assert!(tainted.classes.contains(&InputClass::Journal));
}

#[test]
fn embed_levels_keeps_host_and_slot_certification_isolated() {
    let host = AppLevel::pure();
    let slot_journal = level_of(&[InputClass::Journal], false, true);
    let slot_uncertified = level_of(&[InputClass::ExternalCaptures], true, false);
    let slot_phase = level_of(&[InputClass::PhaseRecords], false, true);

    let embedded: EmbedLevels = embed_levels(
        host.clone(),
        vec![slot_journal.clone(), slot_uncertified, slot_phase.clone()],
    );
    assert_eq!(embedded.host, host);
    assert_eq!(
        embedded.rank_vector(),
        vec![Some(0), Some(2), None, Some(5)]
    );
    assert!(!embedded.all_certified());

    let all_clean = embed_levels(host, vec![slot_journal, slot_phase]);
    assert_eq!(all_clean.rank_vector(), vec![Some(0), Some(2), Some(5)]);
    assert!(all_clean.all_certified());
}

#[test]
fn declared_level_toml_and_check_declared_refusal_diagnostics() {
    let empty: DeclaredLevel = toml::from_str("").unwrap();
    assert_eq!(empty.as_level(), AppLevel::pure());
    assert!(check_declared(&empty, &AppLevel::pure()).is_ok());

    let parsed: DeclaredLevel = toml::from_str(
        r#"
classes = ["journal", "external_captures"]
outward = true
"#,
    )
    .unwrap();
    assert!(check_declared(&parsed, &level_of(&[InputClass::Journal], true, true)).is_ok());

    let unknown_field: Result<DeclaredLevel, _> = toml::from_str(
        "extra = 1
",
    );
    assert!(unknown_field.is_err());

    let derived_missing = level_of(
        &[InputClass::Journal, InputClass::PhaseRecords],
        true,
        false,
    );
    let declared_narrow = DeclaredLevel {
        classes: BTreeSet::from([InputClass::Journal]),
        outward: false,
    };
    let refusal: LevelRefusal = check_declared(&declared_narrow, &derived_missing).unwrap_err();
    assert_eq!(refusal.code, DECLARED_LEVEL_UNCOVERED);
    assert!(refusal.uncertified);
    assert_eq!(refusal.missing, BTreeSet::from([InputClass::PhaseRecords]));
    assert!(refusal.missing_outward);

    let rendered = refusal.to_string();
    assert!(rendered.starts_with("declared_level_uncovered:"));
    assert!(rendered.contains("uncertified"));
    assert!(rendered.contains("phase_records"));
    assert!(rendered.contains("undeclared outward effects"));

    let err_obj: &dyn Error = &refusal;
    assert!(err_obj.source().is_none());
}

#[test]
fn derive_level_handles_certified_persisted_and_uncertified_records() {
    let pure_used = certified_used_caps(&["RocJson", "Screen", "Ui"]);
    let pure_derived = derive_level(&pure_used, &PROVIDER_REGISTRY);
    assert_eq!(pure_derived, AppLevel::pure());
    assert_eq!(pure_derived.rank(), Some(0));

    let mixed_used =
        certified_used_caps(&["RocJson", "kv.get", "loc.position", "ipc.call", "notify"]);
    let mixed_derived = derive_level(&mixed_used, &PROVIDER_REGISTRY);
    assert!(mixed_derived.certified);
    assert!(mixed_derived.outward);
    assert_eq!(
        mixed_derived.classes,
        BTreeSet::from([
            InputClass::Journal,
            InputClass::ExternalCaptures,
            InputClass::PhaseRecords,
        ])
    );
    assert_eq!(mixed_derived.rank(), Some(5));

    // Uncertified UsedCaps via public constructor keeps classes but fails closed.
    let uncertified_used = UsedCaps::new(
        BTreeSet::from(["kv.get".to_owned(), "notify".to_owned()]),
        false,
        BTreeSet::from(["main.program".to_owned()]),
        false,
        BTreeSet::new(),
    )
    .unwrap();
    let uncertified_derived = derive_level(&uncertified_used, &PROVIDER_REGISTRY);
    assert!(!uncertified_derived.certified);
    assert!(uncertified_derived.outward);
    assert_eq!(
        uncertified_derived.classes,
        BTreeSet::from([InputClass::Journal])
    );
    assert_eq!(uncertified_derived.rank(), None);

    let declared = DeclaredLevel {
        classes: BTreeSet::from([InputClass::Journal]),
        outward: true,
    };
    let refusal = check_declared(&declared, &uncertified_derived).unwrap_err();
    assert!(refusal.uncertified);
    assert!(refusal.missing.is_empty());
    assert!(!refusal.missing_outward);

    // Unknown capability usage key clears certification even if record was marked certified.
    let unknown_used = UsedCaps::new(
        BTreeSet::from([UNKNOWN_CAP_USAGE_KEY.to_owned()]),
        false,
        BTreeSet::from(["main.program".to_owned()]),
        false,
        BTreeSet::new(),
    )
    .unwrap();
    let unknown_derived = derive_level(&unknown_used, &PROVIDER_REGISTRY);
    assert!(!unknown_derived.certified);
    assert_eq!(unknown_derived.rank(), None);
}
