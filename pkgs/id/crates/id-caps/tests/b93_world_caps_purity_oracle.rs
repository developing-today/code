#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use id_caps::used_caps::{UsedCaps, derive_used_caps};
use id_caps::world_caps::{
    ImpurityKind, PROVIDER_REGISTRY, PurityClass, PurityLevel, derive_purity_level,
};

#[test]
fn purity_level_lattice_order_wire_round_trip_and_join_laws() {
    let all = [
        PurityLevel::L1Pure,
        PurityLevel::L2ReproducibleWithDeps,
        PurityLevel::L3JournalPure,
        PurityLevel::L4GraphContained,
        PurityLevel::L5FetchImpure,
        PurityLevel::L6GathererPipeline,
        PurityLevel::UnscopedImpure,
    ];

    for (idx, &level) in all.iter().enumerate() {
        assert_eq!(usize::from(level.ordinal()), idx + 1);
        assert_eq!(PurityLevel::from_wire_name(level.wire_name()), Some(level));
        assert_eq!(level.join(PurityLevel::L1Pure), level);
        assert_eq!(level.join(level), level);
        assert_eq!(
            level.join(PurityLevel::UnscopedImpure),
            PurityLevel::UnscopedImpure
        );
        assert_eq!(level.is_certified(), level != PurityLevel::UnscopedImpure);
    }
    assert_eq!(
        PurityLevel::from_wire_name("impure"),
        Some(PurityLevel::UnscopedImpure)
    );
    assert_eq!(PurityLevel::from_wire_name("invalid_level"), None);
}

#[test]
fn legacy_purity_class_and_fail_closed_registry_lookup() {
    assert!(PurityLevel::L1Pure.to_legacy_class().is_pure());
    assert_eq!(PurityLevel::L1Pure.to_legacy_class().impurity_kind(), None);
    assert_eq!(
        PurityLevel::UnscopedImpure.to_legacy_class(),
        PurityClass::Impure(ImpurityKind::Unknown)
    );

    assert_eq!(
        PROVIDER_REGISTRY.purity_for_name("nonexistent.cap"),
        PurityClass::Impure(ImpurityKind::Unknown)
    );
    assert_eq!(
        PROVIDER_REGISTRY.min_purity_level_for_name("*"),
        PurityLevel::UnscopedImpure
    );
}

#[test]
fn derive_purity_level_distinguishes_certified_empty_from_uncertified_scan() {
    let sources = BTreeMap::from([
        (
            PathBuf::from("/fx/pf/platform.roc"),
            r#"platform ""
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
"#
            .to_owned(),
        ),
        (
            PathBuf::from("/fx/pf/Json.roc"),
            "Json := [Null].{\n\tencode = |_| \"\"\n}\n".to_owned(),
        ),
        (
            PathBuf::from("/fx/pf/Cap.roc"),
            "Cap := { next : U64 }.{\n\tempty = { next: 0 }\n}\n".to_owned(),
        ),
        (
            PathBuf::from("/fx/app/main.roc"),
            concat!(
                "app [program] { pf: platform \"../pf/platform.roc\" }\n\n",
                "program = { init, update, wants }\n\n",
                "init = |_seed| 0\n",
                "update = |model, _pid, _ev| model\n",
                "wants = |_model| \"{}\"\n",
            )
            .to_owned(),
        ),
    ]);
    let pure_scan = derive_used_caps(&sources, Path::new("/fx/app/main.roc"), None).unwrap();
    assert!(pure_scan.certified());
    assert_eq!(
        derive_purity_level(&pure_scan, &PROVIDER_REGISTRY),
        PurityLevel::L1Pure
    );

    let uncertified = UsedCaps::new(
        BTreeSet::new(),
        false,
        BTreeSet::from(["Main.main".to_owned()]),
        false,
        BTreeSet::new(),
    )
    .unwrap();
    assert_eq!(
        derive_purity_level(&uncertified, &PROVIDER_REGISTRY),
        PurityLevel::UnscopedImpure
    );
}
