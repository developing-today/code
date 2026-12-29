#![forbid(unsafe_code)]
//! Contract tests for `id_caps::world_caps::purity` (IDEA-0451 / IDEA-0615).
//!
//! Documents and verifies the structural purity classification (`PurityClass`,
//! `ImpurityKind`), the 6-level `PurityLevel` lattice plus fail-closed
//! `UnscopedImpure` top, `AppLevel` projection, `ProviderManifest`/`ProviderRegistry`
//! lookup consistency, and `derive_purity_level` against `WANTS_PROTOCOL.md`
//! (Refs #20792, Refs #20785, Refs #28216).

use std::collections::BTreeSet;

use id_caps::app_level::{AppLevel, InputClass};
use id_caps::used_caps::UsedCaps;
use id_caps::world_caps::{
    CLIENT_CATALOG_ENTRIES, ImpurityKind, PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY,
    PurityClass, PurityLevel, UNKNOWN_CAP_USAGE_KEY, WANTS_VERSION, derive_purity_level,
    min_purity_level_for_known_provider,
};

const ALL_LEVELS: [PurityLevel; 7] = [
    PurityLevel::L1Pure,
    PurityLevel::L2ReproducibleWithDeps,
    PurityLevel::L3JournalPure,
    PurityLevel::L4GraphContained,
    PurityLevel::L5FetchImpure,
    PurityLevel::L6GathererPipeline,
    PurityLevel::UnscopedImpure,
];

fn cap_set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|n| (*n).to_owned()).collect()
}

#[test]
fn purity_level_lattice_order_wire_names_display_and_legacy_projection() -> Result<(), String> {
    let expected: [(PurityLevel, u8, &str, bool, PurityClass); 7] = [
        (PurityLevel::L1Pure, 1, "pure", true, PurityClass::Pure),
        (
            PurityLevel::L2ReproducibleWithDeps,
            2,
            "reproducible_with_deps",
            true,
            PurityClass::Impure(ImpurityKind::AmbientRead),
        ),
        (
            PurityLevel::L3JournalPure,
            3,
            "journal_pure",
            true,
            PurityClass::Impure(ImpurityKind::Nondeterministic),
        ),
        (
            PurityLevel::L4GraphContained,
            4,
            "graph_contained",
            true,
            PurityClass::Impure(ImpurityKind::StateWrite),
        ),
        (
            PurityLevel::L5FetchImpure,
            5,
            "fetch_impure",
            true,
            PurityClass::Impure(ImpurityKind::ExternalIo),
        ),
        (
            PurityLevel::L6GathererPipeline,
            6,
            "gatherer_pipeline",
            true,
            PurityClass::Impure(ImpurityKind::CrossAppBridge),
        ),
        (
            PurityLevel::UnscopedImpure,
            7,
            "unscoped_impure",
            false,
            PurityClass::Impure(ImpurityKind::Unknown),
        ),
    ];

    for (level, ord, wire, certified, legacy) in expected {
        if level.ordinal() != ord {
            return Err(format!("{level:?} ordinal {} != {ord}", level.ordinal()));
        }
        if level.wire_name() != wire {
            return Err(format!(
                "{level:?} wire_name {} != {wire}",
                level.wire_name()
            ));
        }
        if level.to_string() != wire {
            return Err(format!("{level:?} Display {} != {wire}", level));
        }
        if PurityLevel::from_wire_name(wire) != Some(level) {
            return Err(format!(
                "from_wire_name({wire:?}) did not round-trip to {level:?}"
            ));
        }
        if level.is_certified() != certified {
            return Err(format!("{level:?} is_certified mismatch"));
        }
        if level.to_legacy_class() != legacy {
            return Err(format!(
                "{level:?} to_legacy_class {:?} != {legacy:?}",
                level.to_legacy_class()
            ));
        }
    }

    if PurityLevel::from_wire_name("impure") != Some(PurityLevel::UnscopedImpure) {
        return Err("legacy wire name \"impure\" must map to UnscopedImpure".to_owned());
    }
    if PurityLevel::from_wire_name("unknown_level").is_some() {
        return Err("unrecognized wire name must return None".to_owned());
    }
    for pair in ALL_LEVELS.windows(2) {
        if !(pair[0] < pair[1]) {
            return Err(format!("expected {:?} < {:?}", pair[0], pair[1]));
        }
    }
    Ok(())
}

#[test]
fn purity_level_join_satisfies_semilattice_laws() -> Result<(), String> {
    for &a in &ALL_LEVELS {
        if a.join(a) != a {
            return Err(format!("join idempotence failed for {a:?}"));
        }
        if a.join(PurityLevel::L1Pure) != a || PurityLevel::L1Pure.join(a) != a {
            return Err(format!("L1Pure identity failed for {a:?}"));
        }
        if a.join(PurityLevel::UnscopedImpure) != PurityLevel::UnscopedImpure
            || PurityLevel::UnscopedImpure.join(a) != PurityLevel::UnscopedImpure
        {
            return Err(format!("UnscopedImpure absorbing top failed for {a:?}"));
        }
        for &b in &ALL_LEVELS {
            if a.join(b) != b.join(a) {
                return Err(format!("join commutativity failed for ({a:?}, {b:?})"));
            }
            for &c in &ALL_LEVELS {
                if a.join(b).join(c) != a.join(b.join(c)) {
                    return Err(format!(
                        "join associativity failed for ({a:?}, {b:?}, {c:?})"
                    ));
                }
            }
        }
    }
    Ok(())
}

#[test]
fn from_app_level_maps_input_classes_outward_floor_and_uncertified_fail_closed()
-> Result<(), String> {
    let uncertified = AppLevel {
        classes: BTreeSet::new(),
        outward: false,
        certified: false,
    };
    if PurityLevel::from_app_level(&uncertified) != PurityLevel::UnscopedImpure {
        return Err("uncertified AppLevel must fail closed to UnscopedImpure".to_owned());
    }

    let pure_empty = AppLevel {
        classes: BTreeSet::new(),
        outward: false,
        certified: true,
    };
    if PurityLevel::from_app_level(&pure_empty) != PurityLevel::L1Pure {
        return Err("certified empty non-outward AppLevel must map to L1Pure".to_owned());
    }

    let outward_empty = AppLevel {
        classes: BTreeSet::new(),
        outward: true,
        certified: true,
    };
    if PurityLevel::from_app_level(&outward_empty) != PurityLevel::L4GraphContained {
        return Err("certified outward empty AppLevel must lift to L4GraphContained".to_owned());
    }

    let cases = [
        (
            InputClass::Declared,
            false,
            PurityLevel::L2ReproducibleWithDeps,
        ),
        (InputClass::Declared, true, PurityLevel::L4GraphContained),
        (InputClass::Journal, false, PurityLevel::L3JournalPure),
        (InputClass::Journal, true, PurityLevel::L4GraphContained),
        (
            InputClass::GraphSnapshot,
            false,
            PurityLevel::L4GraphContained,
        ),
        (
            InputClass::GraphSnapshot,
            true,
            PurityLevel::L4GraphContained,
        ),
        (
            InputClass::ExternalCaptures,
            false,
            PurityLevel::L5FetchImpure,
        ),
        (
            InputClass::ExternalCaptures,
            true,
            PurityLevel::L5FetchImpure,
        ),
        (
            InputClass::PhaseRecords,
            false,
            PurityLevel::L6GathererPipeline,
        ),
        (
            InputClass::PhaseRecords,
            true,
            PurityLevel::L6GathererPipeline,
        ),
    ];
    for (class, outward, expected) in cases {
        let level = AppLevel {
            classes: BTreeSet::from([class]),
            outward,
            certified: true,
        };
        let got = PurityLevel::from_app_level(&level);
        if got != expected {
            return Err(format!(
                "from_app_level({class:?}, outward={outward}) = {got:?}, expected {expected:?}"
            ));
        }
    }
    Ok(())
}

#[test]
fn every_production_and_client_provider_has_explicit_purity_and_unknowns_fail_closed()
-> Result<(), String> {
    for entry in PRODUCTION_CATALOG_ENTRIES
        .iter()
        .chain(CLIENT_CATALOG_ENTRIES.iter())
    {
        let purity = entry.purity();
        if purity == PurityClass::Impure(ImpurityKind::Unknown) {
            return Err(format!(
                "catalog provider {} must not fall through to ImpurityKind::Unknown",
                entry.name
            ));
        }
        let via_registry = PROVIDER_REGISTRY.purity_for_name(entry.name);
        if via_registry != purity {
            return Err(format!(
                "registry purity_for_name({}) = {via_registry:?} != manifest purity {purity:?}",
                entry.name
            ));
        }
        let level_via_registry = PROVIDER_REGISTRY.min_purity_level_for_name(entry.name);
        if level_via_registry != entry.min_purity_level() {
            return Err(format!(
                "registry min_purity_level_for_name({}) = {level_via_registry:?} != manifest {:?}",
                entry.name,
                entry.min_purity_level()
            ));
        }
    }

    for pure_name in [
        "Key",
        "Screen",
        "RocJson",
        "RocGrid",
        "RocCap",
        "RocText",
        "Term",
        "Ui",
        "Line",
        "LayoutPure",
        "Qr",
        "Pdf",
        "layout.self",
        "embed.slot",
    ] {
        let cls = PROVIDER_REGISTRY.purity_for_name(pure_name);
        if !cls.is_pure() || cls.impurity_kind().is_some() {
            return Err(format!(
                "expected {pure_name} to be PurityClass::Pure, got {cls:?}"
            ));
        }
        if PROVIDER_REGISTRY.min_purity_level_for_name(pure_name) != PurityLevel::L1Pure {
            return Err(format!("expected {pure_name} to be L1Pure"));
        }
    }

    for unknown in ["*", UNKNOWN_CAP_USAGE_KEY, "totally.unknown.cap", ""] {
        let cls = PROVIDER_REGISTRY.purity_for_name(unknown);
        if cls != PurityClass::Impure(ImpurityKind::Unknown)
            || cls.is_pure()
            || cls.impurity_kind() != Some(ImpurityKind::Unknown)
        {
            return Err(format!(
                "expected {unknown:?} to fail closed as Impure(Unknown), got {cls:?}"
            ));
        }
        if PROVIDER_REGISTRY.min_purity_level_for_name(unknown) != PurityLevel::UnscopedImpure {
            return Err(format!(
                "expected {unknown:?} to fail closed as UnscopedImpure"
            ));
        }
    }
    Ok(())
}

#[test]
fn derive_purity_level_joins_certified_used_caps_and_fails_closed_when_uncertified()
-> Result<(), String> {
    let cases: [(&[&str], bool, PurityLevel); 7] = [
        (&[], true, PurityLevel::L1Pure),
        (&["Screen", "layout.self"], true, PurityLevel::L1Pure),
        (&["Screen", "time.now"], true, PurityLevel::L3JournalPure),
        (&["time.now", "kv.set"], true, PurityLevel::L4GraphContained),
        (&["kv.set", "http.fetch"], true, PurityLevel::L5FetchImpure),
        (
            &["http.fetch", "loc.position"],
            true,
            PurityLevel::UnscopedImpure,
        ),
        (&[], false, PurityLevel::UnscopedImpure),
    ];

    for (caps, certified, expected) in cases {
        // Current contract (#25003, used_caps.rs): the public
        // `UsedCaps::new` refuses `certified = true` outright — certified
        // records are sealed by the analyzer — and every record needs at
        // least one entry point. Certified cases are therefore restored
        // through the public persisted-record boundary
        // (`UsedCaps::parse_record`, the pattern used by
        // `factory_discreetness_offline_replay` / `purity_proptest`);
        // the uncertified case uses `UsedCaps::new` with an entry point.
        let used = if certified {
            let used_json: Vec<String> = caps.iter().map(|s| format!("\"{s}\"")).collect();
            let text = format!(
                "{{\"v\":{WANTS_VERSION},\"subject\":\"worlds/purity-contract\",\"used\":[{}],\"certified\":true,\"entry_points\":[\"main.init\"],\"scope\":\"whole-world\"}}",
                used_json.join(",")
            );
            let (_subject, record) = UsedCaps::parse_record(&text)
                .map_err(|err| format!("UsedCaps::parse_record failed for {caps:?}: {err}"))?;
            record
        } else {
            UsedCaps::new(
                cap_set(caps),
                false,
                cap_set(&["main.init"]),
                true,
                BTreeSet::new(),
            )
            .map_err(|err| format!("UsedCaps::new failed for {caps:?}: {err}"))?
        };
        let got = derive_purity_level(&used, &PROVIDER_REGISTRY);
        if got != expected {
            return Err(format!(
                "derive_purity_level({caps:?}, certified={certified}) = {got:?}, expected {expected:?}"
            ));
        }
    }
    Ok(())
}

#[test]
fn min_purity_level_for_known_provider_matches_registry_and_unscoped_sensors() -> Result<(), String>
{
    for entry in PRODUCTION_CATALOG_ENTRIES
        .iter()
        .chain(CLIENT_CATALOG_ENTRIES.iter())
    {
        let direct = min_purity_level_for_known_provider(entry.name);
        let reg = PROVIDER_REGISTRY.min_purity_level_for_name(entry.name);
        if direct != reg {
            return Err(format!(
                "min_purity_level_for_known_provider({}) = {direct:?} != registry {reg:?}",
                entry.name
            ));
        }
    }

    for unscoped in [
        "loc.position",
        "loc.watch",
        "speech.transcribe",
        "speech.capture",
        "net.connect",
        "http.request",
        "ws.connect",
        "exec.python",
    ] {
        let lvl = min_purity_level_for_known_provider(unscoped);
        if lvl != PurityLevel::UnscopedImpure {
            return Err(format!(
                "expected {unscoped} to require UnscopedImpure, got {lvl:?}"
            ));
        }
    }

    if min_purity_level_for_known_provider("http.fetch") != PurityLevel::L5FetchImpure {
        return Err("http.fetch must map to L5FetchImpure".to_owned());
    }
    if min_purity_level_for_known_provider("layout.inspect.background")
        != PurityLevel::L4GraphContained
    {
        return Err("layout.inspect.background must map to L4GraphContained".to_owned());
    }
    Ok(())
}
