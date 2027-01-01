//! Offline-replay verification tests for `id_cli::asset_performance`.
//!
//! These deterministic, synchronous tests verify cutoff-intersection
//! monotonicity and permutation invariance, strict `MeasuredAssetCost`
//! deserialization (`deny_unknown_fields`), exact boundary/precedence rules in
//! `assess` and `diagnose`, fail-closed unmeasured primary handling, fallback
//! qualification, `choose_declared_asset` slot/shell cutoff isolation, and
//! deterministic `snake_case` receipt serialization.

use std::collections::BTreeMap;

use anyhow::Result;
use id_cli::app_manifest::{ComplexityTier, PerformanceBudget, parse_app_manifest};
use id_cli::asset_performance::{
    AssetBudgetShortfalls, AssetChoice, AssetFit, BudgetDimension, MeasuredAssetCost, assess,
    choose, choose_declared_asset, diagnose, intersect_cutoffs,
};

const BASE_BUDGET: PerformanceBudget = PerformanceBudget {
    max_blob_bytes: Some(1_000),
    max_entity_count: Some(50),
    max_audio_sources: Some(4),
    complexity_tier: Some(ComplexityTier::Medium),
};

const EXACT_LIMIT_COST: MeasuredAssetCost = MeasuredAssetCost {
    blob_bytes: Some(1_000),
    entity_count: Some(50),
    audio_sources: Some(4),
    complexity: Some(ComplexityTier::Medium),
};

fn sample_manifest_toml() -> String {
    let pack = "a".repeat(64);
    format!(
        r#"
[app]
id = "replay-fixture"
name = "Replay Fixture"
version = "0.1.0"

[program]
kind = "roc-world"
source = "program/"

[interfaces.web]
mode = "adapter"
route = "/replay-fixture"

[performance]
max_blob_bytes = 900

[assets]
default_pack = "id://blob/blake3:{pack}#classic"

[[assets.slots]]
id = "primary"
kind = "tileset_grid"
mime_allow = ["image/png"]
max_encoded_bytes = 1000
max_decoded_bytes = 4000
tile_width = 16
tile_height = 16
grid_cols = 2
grid_rows = 2

[assets.slots.performance]
max_blob_bytes = 120

[[assets.slots]]
id = "alternate"
kind = "tileset_grid"
mime_allow = ["image/png"]
max_encoded_bytes = 1000
max_decoded_bytes = 4000
tile_width = 16
tile_height = 16
grid_cols = 2
grid_rows = 2

[assets.slots.performance]
max_blob_bytes = 90

[assets.fallbacks]
primary = "alternate"
"#
    )
}

#[test]
fn offline_replay_intersect_cutoffs_is_commutative_associative_and_never_widens() {
    assert_eq!(intersect_cutoffs([]), PerformanceBudget::default());

    let app = PerformanceBudget {
        max_blob_bytes: Some(800),
        max_entity_count: None,
        max_audio_sources: Some(6),
        complexity_tier: Some(ComplexityTier::High),
    };
    let slot = PerformanceBudget {
        max_blob_bytes: Some(500),
        max_entity_count: Some(40),
        max_audio_sources: None,
        complexity_tier: Some(ComplexityTier::Medium),
    };
    let shell = PerformanceBudget {
        max_blob_bytes: None,
        max_entity_count: Some(25),
        max_audio_sources: Some(3),
        complexity_tier: Some(ComplexityTier::Low),
    };

    let expected = PerformanceBudget {
        max_blob_bytes: Some(500),
        max_entity_count: Some(25),
        max_audio_sources: Some(3),
        complexity_tier: Some(ComplexityTier::Low),
    };

    assert_eq!(intersect_cutoffs([&app, &slot, &shell]), expected);
    assert_eq!(intersect_cutoffs([&shell, &app, &slot]), expected);
    assert_eq!(intersect_cutoffs([&slot, &shell, &app]), expected);
}

#[test]
fn offline_replay_measured_asset_cost_serde_rejects_unknown_fields_and_keeps_none_distinct()
-> Result<()> {
    let partial: MeasuredAssetCost = serde_json::from_str(r#"{"blob_bytes": 256}"#)?;
    assert_eq!(partial.blob_bytes, Some(256));
    assert_eq!(partial.entity_count, None);
    assert_eq!(partial.audio_sources, None);
    assert_eq!(partial.complexity, None);

    let unknown =
        serde_json::from_str::<MeasuredAssetCost>(r#"{"blob_bytes": 256, "extra_field": 1}"#);
    assert!(unknown.is_err());
    Ok(())
}

#[test]
fn offline_replay_assess_and_diagnose_exact_cutoff_boundaries_and_precedence() {
    assert_eq!(assess(&BASE_BUDGET, EXACT_LIMIT_COST), AssetFit::Fits);
    assert_eq!(
        diagnose(&BASE_BUDGET, EXACT_LIMIT_COST),
        AssetBudgetShortfalls::default()
    );

    let mixed = MeasuredAssetCost {
        blob_bytes: None,
        entity_count: Some(51),
        audio_sources: None,
        complexity: Some(ComplexityTier::High),
    };
    // Known excess takes precedence over earlier unmeasured fields.
    assert_eq!(
        assess(&BASE_BUDGET, mixed),
        AssetFit::Exceeds(BudgetDimension::EntityCount)
    );
    assert_eq!(
        diagnose(&BASE_BUDGET, mixed),
        AssetBudgetShortfalls {
            exceeds: vec![BudgetDimension::EntityCount, BudgetDimension::Complexity],
            unmeasured: vec![BudgetDimension::BlobBytes, BudgetDimension::AudioSources],
        }
    );
}

#[test]
fn offline_replay_choose_unmeasured_primary_never_falls_back_or_admits() {
    for (dim, primary) in [
        (
            BudgetDimension::BlobBytes,
            MeasuredAssetCost {
                blob_bytes: None,
                ..EXACT_LIMIT_COST
            },
        ),
        (
            BudgetDimension::EntityCount,
            MeasuredAssetCost {
                entity_count: None,
                ..EXACT_LIMIT_COST
            },
        ),
        (
            BudgetDimension::AudioSources,
            MeasuredAssetCost {
                audio_sources: None,
                ..EXACT_LIMIT_COST
            },
        ),
        (
            BudgetDimension::Complexity,
            MeasuredAssetCost {
                complexity: None,
                ..EXACT_LIMIT_COST
            },
        ),
    ] {
        assert_eq!(
            choose(&BASE_BUDGET, primary, Some(EXACT_LIMIT_COST)),
            AssetChoice::NoQualifiedAsset {
                primary: AssetFit::Unmeasured(dim),
                fallback: None,
            }
        );
    }
}

#[test]
fn offline_replay_choose_exceeded_primary_selects_fitting_fallback_and_rejects_bad_fallback() {
    let oversized_primary = MeasuredAssetCost {
        audio_sources: Some(5),
        ..EXACT_LIMIT_COST
    };
    assert_eq!(
        choose(&BASE_BUDGET, oversized_primary, Some(EXACT_LIMIT_COST)),
        AssetChoice::Fallback {
            primary_exceeds: BudgetDimension::AudioSources,
        }
    );

    let unmeasured_fallback = MeasuredAssetCost {
        complexity: None,
        ..EXACT_LIMIT_COST
    };
    assert_eq!(
        choose(&BASE_BUDGET, oversized_primary, Some(unmeasured_fallback)),
        AssetChoice::NoQualifiedAsset {
            primary: AssetFit::Exceeds(BudgetDimension::AudioSources),
            fallback: Some(AssetFit::Unmeasured(BudgetDimension::Complexity)),
        }
    );

    let oversized_fallback = MeasuredAssetCost {
        complexity: Some(ComplexityTier::High),
        ..EXACT_LIMIT_COST
    };
    assert_eq!(
        choose(&BASE_BUDGET, oversized_primary, Some(oversized_fallback)),
        AssetChoice::NoQualifiedAsset {
            primary: AssetFit::Exceeds(BudgetDimension::AudioSources),
            fallback: Some(AssetFit::Exceeds(BudgetDimension::Complexity)),
        }
    );

    assert_eq!(
        choose(&BASE_BUDGET, oversized_primary, None),
        AssetChoice::NoQualifiedAsset {
            primary: AssetFit::Exceeds(BudgetDimension::AudioSources),
            fallback: None,
        }
    );
}

#[test]
fn offline_replay_choose_declared_asset_unknown_slot_and_missing_primary_observation() -> Result<()>
{
    let app = parse_app_manifest(&sample_manifest_toml(), "replay-fixture")?;
    let empty = BTreeMap::new();

    assert_eq!(
        choose_declared_asset(&app, "nonexistent", None, &empty),
        None
    );
    assert_eq!(choose_declared_asset(&app, "primary", None, &empty), None);
    Ok(())
}

#[test]
fn offline_replay_choose_declared_asset_applies_independent_slot_and_shell_cutoffs() -> Result<()> {
    let app = parse_app_manifest(&sample_manifest_toml(), "replay-fixture")?;
    let cost = |blob_bytes| MeasuredAssetCost {
        blob_bytes: Some(blob_bytes),
        ..MeasuredAssetCost::default()
    };

    let mut observations = BTreeMap::from([
        ("primary".to_owned(), cost(121)),
        ("alternate".to_owned(), cost(91)),
    ]);
    assert_eq!(
        choose_declared_asset(&app, "primary", None, &observations),
        Some(AssetChoice::NoQualifiedAsset {
            primary: AssetFit::Exceeds(BudgetDimension::BlobBytes),
            fallback: Some(AssetFit::Exceeds(BudgetDimension::BlobBytes)),
        })
    );

    observations.insert("alternate".to_owned(), cost(90));
    assert_eq!(
        choose_declared_asset(&app, "primary", None, &observations),
        Some(AssetChoice::Fallback {
            primary_exceeds: BudgetDimension::BlobBytes,
        })
    );

    let tighter_shell = PerformanceBudget {
        max_blob_bytes: Some(80),
        ..PerformanceBudget::default()
    };
    assert_eq!(
        choose_declared_asset(&app, "primary", Some(&tighter_shell), &observations),
        Some(AssetChoice::NoQualifiedAsset {
            primary: AssetFit::Exceeds(BudgetDimension::BlobBytes),
            fallback: Some(AssetFit::Exceeds(BudgetDimension::BlobBytes)),
        })
    );
    Ok(())
}

#[test]
fn offline_replay_receipt_serialization_is_deterministic_snake_case() -> Result<()> {
    let primary_json = serde_json::to_string(&AssetChoice::Primary)?;
    assert_eq!(primary_json, r#"{"choice":"primary"}"#);

    let fallback_json = serde_json::to_string(&AssetChoice::Fallback {
        primary_exceeds: BudgetDimension::BlobBytes,
    })?;
    assert_eq!(
        fallback_json,
        r#"{"choice":"fallback","primary_exceeds":"blob_bytes"}"#
    );

    let refused = AssetChoice::NoQualifiedAsset {
        primary: AssetFit::Unmeasured(BudgetDimension::EntityCount),
        fallback: None,
    };
    assert_eq!(
        serde_json::to_string(&refused)?,
        serde_json::to_string(&refused)?
    );
    Ok(())
}
