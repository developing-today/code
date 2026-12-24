//! Pure selection for measured asset costs against an already resolved budget.
//! This module neither measures assets nor loads them. Shells remain responsible
//! for choosing an effective budget, measuring candidates and reporting the choice.

use std::collections::BTreeMap;

use crate::app_manifest::{AppManifest, ComplexityTier, PerformanceBudget};

/// Independent host observations. A missing measurement is not zero.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeasuredAssetCost {
    pub blob_bytes: Option<u64>,
    pub entity_count: Option<u32>,
    pub audio_sources: Option<u32>,
    pub complexity: Option<ComplexityTier>,
}

/// Dimension named by a selection receipt.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BudgetDimension {
    BlobBytes,
    EntityCount,
    AudioSources,
    Complexity,
}

/// A candidate's result against configured limits only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetFit {
    Fits,
    Unmeasured(BudgetDimension),
    Exceeds(BudgetDimension),
}

/// Which candidate, if any, the shell may select under this budget.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "choice", rename_all = "snake_case")]
pub enum AssetChoice {
    Primary,
    Fallback {
        primary_exceeds: BudgetDimension,
    },
    NoQualifiedAsset {
        primary: AssetFit,
        // None when the fallback is missing or was not considered.
        fallback: Option<AssetFit>,
    },
}

fn complexity_rank(tier: ComplexityTier) -> u64 {
    match tier {
        ComplexityTier::Low => 0,
        ComplexityTier::Medium => 1,
        ComplexityTier::High => 2,
    }
}

fn tightest<T: Ord>(left: Option<T>, right: Option<T>) -> Option<T> {
    match (left, right) {
        (Some(left), Some(right)) => Some(left.min(right)),
        (Some(value), None) | (None, Some(value)) => Some(value),
        (None, None) => None,
    }
}

/// Combine the limits supplied by the app, the candidate slot and the shell.
/// Each dimension keeps the tightest explicit limit; omission never widens
/// another declaration. An empty input imposes no additional cutoff.
#[must_use]
pub fn intersect_cutoffs<'a>(
    cutoffs: impl IntoIterator<Item = &'a PerformanceBudget>,
) -> PerformanceBudget {
    let mut effective = PerformanceBudget::default();
    for cutoff in cutoffs {
        effective.max_blob_bytes = tightest(effective.max_blob_bytes, cutoff.max_blob_bytes);
        effective.max_entity_count = tightest(effective.max_entity_count, cutoff.max_entity_count);
        effective.max_audio_sources =
            tightest(effective.max_audio_sources, cutoff.max_audio_sources);
        if let Some(tier) = cutoff.complexity_tier
            && effective
                .complexity_tier
                .is_none_or(|have| complexity_rank(tier) < complexity_rank(have))
        {
            effective.complexity_tier = Some(tier);
        }
    }
    effective
}

type DimensionFact = (BudgetDimension, Option<u64>, Option<u64>);

fn dimension_facts(budget: &PerformanceBudget, cost: MeasuredAssetCost) -> [DimensionFact; 4] {
    [
        (
            BudgetDimension::BlobBytes,
            budget.max_blob_bytes,
            cost.blob_bytes,
        ),
        (
            BudgetDimension::EntityCount,
            budget.max_entity_count.map(u64::from),
            cost.entity_count.map(u64::from),
        ),
        (
            BudgetDimension::AudioSources,
            budget.max_audio_sources.map(u64::from),
            cost.audio_sources.map(u64::from),
        ),
        (
            BudgetDimension::Complexity,
            budget.complexity_tier.map(complexity_rank),
            cost.complexity.map(complexity_rank),
        ),
    ]
}

/// All configured dimensions that keep a candidate from qualifying.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct AssetBudgetShortfalls {
    pub exceeds: Vec<BudgetDimension>,
    pub unmeasured: Vec<BudgetDimension>,
}

/// Report every shortfall for authoring or inspection, keeping manifest field
/// order within each list. A known cost at its cutoff is not a shortfall.
#[must_use]
pub fn diagnose(budget: &PerformanceBudget, cost: MeasuredAssetCost) -> AssetBudgetShortfalls {
    let mut report = AssetBudgetShortfalls::default();
    for (dimension, limit, measured) in dimension_facts(budget, cost) {
        let Some(limit) = limit else { continue };
        match measured {
            Some(value) if value > limit => report.exceeds.push(dimension),
            Some(_) => {}
            None => report.unmeasured.push(dimension),
        }
    }
    report
}

/// Equal costs fit. Known excess takes precedence over a missing measurement;
/// in each category the first dimension is reported in manifest field order.
#[must_use]
pub fn assess(budget: &PerformanceBudget, cost: MeasuredAssetCost) -> AssetFit {
    let mut missing = None;
    for (dimension, limit, measured) in dimension_facts(budget, cost) {
        let Some(limit) = limit else { continue };
        match measured {
            Some(value) if value > limit => return AssetFit::Exceeds(dimension),
            Some(_) => {}
            None => {
                missing.get_or_insert(dimension);
            }
        }
    }
    missing.map_or(AssetFit::Fits, AssetFit::Unmeasured)
}

/// Prefer the primary candidate. Select the fallback only after definite
/// excess and only if the fallback itself fits. An unknown primary stays
/// unresolved rather than silently treating it as rejected or admitted.
#[must_use]
pub fn choose(
    budget: &PerformanceBudget,
    primary: MeasuredAssetCost,
    fallback: Option<MeasuredAssetCost>,
) -> AssetChoice {
    choose_assessed(assess(budget, primary), || {
        fallback.map(|candidate| assess(budget, candidate))
    })
}

/// Evaluate observations for a slot and its declared one-hop fallback.
/// App and shell cutoffs apply to both, but each uses its own slot cutoff.
/// No assets are fetched. Returns None for an unknown requested slot or
/// when no primary observation was supplied.
#[must_use]
pub fn choose_declared_asset(
    app: &AppManifest,
    slot: &str,
    shell_cutoff: Option<&PerformanceBudget>,
    observations: &BTreeMap<String, MeasuredAssetCost>,
) -> Option<AssetChoice> {
    let assets = app.assets.as_ref()?;
    let primary = assets.slots.iter().find(|candidate| candidate.id == slot)?;
    let cost = *observations.get(slot)?;
    let budget_for = |candidate: Option<&PerformanceBudget>| {
        intersect_cutoffs(
            [app.performance.as_ref(), candidate, shell_cutoff]
                .into_iter()
                .flatten(),
        )
    };
    let primary_fit = assess(&budget_for(primary.performance.as_ref()), cost);
    Some(choose_assessed(primary_fit, || {
        let declared = assets.fallback_for(slot)?;
        let cost = *observations.get(&declared.id)?;
        Some(assess(&budget_for(declared.performance.as_ref()), cost))
    }))
}

fn choose_assessed(primary: AssetFit, fallback: impl FnOnce() -> Option<AssetFit>) -> AssetChoice {
    match primary {
        AssetFit::Fits => AssetChoice::Primary,
        AssetFit::Exceeds(primary_exceeds) => {
            let fallback = fallback();
            if fallback == Some(AssetFit::Fits) {
                AssetChoice::Fallback { primary_exceeds }
            } else {
                AssetChoice::NoQualifiedAsset { primary, fallback }
            }
        }
        AssetFit::Unmeasured(_) => AssetChoice::NoQualifiedAsset {
            primary,
            fallback: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CUTOFF: PerformanceBudget = PerformanceBudget {
        max_blob_bytes: Some(100),
        max_entity_count: Some(10),
        max_audio_sources: Some(2),
        complexity_tier: Some(ComplexityTier::Medium),
    };

    const LIMIT: MeasuredAssetCost = MeasuredAssetCost {
        blob_bytes: Some(100),
        entity_count: Some(10),
        audio_sources: Some(2),
        complexity: Some(ComplexityTier::Medium),
    };

    #[test]
    fn all_budget_shortfalls_keep_manifest_order_without_changing_selection() {
        use BudgetDimension::{AudioSources, BlobBytes, Complexity, EntityCount};
        let cost = MeasuredAssetCost {
            blob_bytes: None,
            entity_count: Some(11),
            audio_sources: None,
            complexity: Some(ComplexityTier::High),
        };
        assert_eq!(
            diagnose(&CUTOFF, cost),
            AssetBudgetShortfalls {
                exceeds: vec![EntityCount, Complexity],
                unmeasured: vec![BlobBytes, AudioSources],
            }
        );
        assert_eq!(assess(&CUTOFF, cost), AssetFit::Exceeds(EntityCount));
        assert_eq!(
            choose(&CUTOFF, cost, Some(LIMIT)),
            AssetChoice::Fallback {
                primary_exceeds: EntityCount,
            }
        );
        assert_eq!(diagnose(&CUTOFF, LIMIT), AssetBudgetShortfalls::default());
        assert_eq!(
            diagnose(&PerformanceBudget::default(), cost),
            AssetBudgetShortfalls::default()
        );
    }

    #[test]
    fn test_declared_fallback_uses_its_own_budget_and_observation() -> anyhow::Result<()> {
        use crate::app_manifest::parse_app_manifest;
        let pack = "a".repeat(64);
        let source = format!(
            r#"
[app]
id = "tic-tac-toe"
name = "Tic Tac Toe"
version = "0.1.0"

[program]
kind = "roc-world"
source = "program/"

[interfaces.web]
mode = "adapter"
route = "/tic-tac-toe"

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
        );
        let app = parse_app_manifest(&source, "tic-tac-toe")?;
        let cost = |blob_bytes| MeasuredAssetCost {
            blob_bytes: Some(blob_bytes),
            ..MeasuredAssetCost::default()
        };
        let mut observations = BTreeMap::from([
            ("primary".to_owned(), cost(121)),
            ("undeclared".to_owned(), cost(1)),
        ]);
        let refused = |fallback| {
            Some(AssetChoice::NoQualifiedAsset {
                primary: AssetFit::Exceeds(BudgetDimension::BlobBytes),
                fallback,
            })
        };
        assert_eq!(
            choose_declared_asset(&app, "primary", None, &observations),
            refused(None)
        );
        observations.insert("alternate".to_owned(), cost(100));
        let too_large = refused(Some(AssetFit::Exceeds(BudgetDimension::BlobBytes)));
        assert_eq!(
            choose_declared_asset(&app, "primary", None, &observations),
            too_large
        );
        observations.insert("alternate".to_owned(), cost(90));
        assert_eq!(
            choose_declared_asset(&app, "primary", None, &observations),
            Some(AssetChoice::Fallback {
                primary_exceeds: BudgetDimension::BlobBytes
            }),
        );
        let shell = PerformanceBudget {
            max_blob_bytes: Some(89),
            ..PerformanceBudget::default()
        };
        assert_eq!(
            choose_declared_asset(&app, "primary", Some(&shell), &observations),
            too_large,
        );
        assert_eq!(
            choose_declared_asset(&app, "undeclared", None, &observations),
            None
        );

        // The alternate still has a valid measurement, but it cannot
        // substitute for missing evidence about the primary slot.
        observations.remove("primary");
        assert_eq!(
            choose_declared_asset(&app, "primary", None, &observations),
            None
        );
        observations.insert("primary".to_owned(), MeasuredAssetCost::default());
        assert_eq!(
            choose_declared_asset(&app, "primary", None, &observations),
            Some(AssetChoice::NoQualifiedAsset {
                primary: AssetFit::Unmeasured(BudgetDimension::BlobBytes),
                fallback: None,
            })
        );
        observations.insert("primary".to_owned(), cost(120));
        assert_eq!(
            choose_declared_asset(&app, "primary", None, &observations),
            Some(AssetChoice::Primary)
        );
        Ok(())
    }

    #[test]
    fn asset_performance_intersects_app_slot_and_shell_cutoffs_before_selection() {
        let app = PerformanceBudget {
            max_blob_bytes: Some(1000),
            max_audio_sources: Some(6),
            ..PerformanceBudget::default()
        };
        let slot = PerformanceBudget {
            max_blob_bytes: Some(200),
            max_entity_count: Some(50),
            complexity_tier: Some(ComplexityTier::Medium),
            ..PerformanceBudget::default()
        };
        let shell = PerformanceBudget {
            max_entity_count: Some(80),
            max_audio_sources: Some(2),
            complexity_tier: Some(ComplexityTier::Low),
            ..PerformanceBudget::default()
        };
        let effective = intersect_cutoffs([&app, &slot, &shell]);
        assert_eq!(
            effective,
            PerformanceBudget {
                max_blob_bytes: Some(200),
                max_entity_count: Some(50),
                max_audio_sources: Some(2),
                complexity_tier: Some(ComplexityTier::Low),
            }
        );
        assert_eq!(intersect_cutoffs([&shell, &slot, &app]), effective);
        assert_eq!(
            intersect_cutoffs(std::iter::empty::<&PerformanceBudget>()),
            PerformanceBudget::default()
        );

        let fallback = MeasuredAssetCost {
            blob_bytes: Some(200),
            entity_count: Some(50),
            audio_sources: Some(2),
            complexity: Some(ComplexityTier::Low),
        };
        let primary = MeasuredAssetCost {
            blob_bytes: Some(201),
            ..fallback
        };
        assert_eq!(
            choose(&effective, primary, Some(fallback)),
            AssetChoice::Fallback {
                primary_exceeds: BudgetDimension::BlobBytes
            }
        );
    }

    #[test]
    fn asset_performance_equal_cost_keeps_primary_and_absent_limits_are_unbounded() {
        assert_eq!(choose(&CUTOFF, LIMIT, Some(LIMIT)), AssetChoice::Primary);
        assert_eq!(
            choose(
                &PerformanceBudget::default(),
                MeasuredAssetCost::default(),
                None
            ),
            AssetChoice::Primary
        );
    }

    #[test]
    fn asset_performance_each_exceeded_dimension_selects_a_verified_fallback() {
        for (dimension, primary) in [
            (
                BudgetDimension::BlobBytes,
                MeasuredAssetCost {
                    blob_bytes: Some(101),
                    ..LIMIT
                },
            ),
            (
                BudgetDimension::EntityCount,
                MeasuredAssetCost {
                    entity_count: Some(11),
                    ..LIMIT
                },
            ),
            (
                BudgetDimension::AudioSources,
                MeasuredAssetCost {
                    audio_sources: Some(3),
                    ..LIMIT
                },
            ),
            (
                BudgetDimension::Complexity,
                MeasuredAssetCost {
                    complexity: Some(ComplexityTier::High),
                    ..LIMIT
                },
            ),
        ] {
            assert_eq!(
                choose(&CUTOFF, primary, Some(LIMIT)),
                AssetChoice::Fallback {
                    primary_exceeds: dimension
                }
            );
        }
    }

    #[test]
    fn asset_performance_does_not_select_unmeasured_or_over_budget_candidates() {
        let unmeasured = MeasuredAssetCost {
            blob_bytes: None,
            ..LIMIT
        };
        let oversized = MeasuredAssetCost {
            blob_bytes: Some(101),
            ..LIMIT
        };
        assert_eq!(
            choose(&CUTOFF, unmeasured, Some(LIMIT)),
            AssetChoice::NoQualifiedAsset {
                primary: AssetFit::Unmeasured(BudgetDimension::BlobBytes),
                fallback: None,
            }
        );
        for (fallback, result) in [
            (
                Some(unmeasured),
                Some(AssetFit::Unmeasured(BudgetDimension::BlobBytes)),
            ),
            (
                Some(oversized),
                Some(AssetFit::Exceeds(BudgetDimension::BlobBytes)),
            ),
            (None, None),
        ] {
            assert_eq!(
                choose(&CUTOFF, oversized, fallback),
                AssetChoice::NoQualifiedAsset {
                    primary: AssetFit::Exceeds(BudgetDimension::BlobBytes),
                    fallback: result,
                }
            );
        }
        assert_eq!(
            assess(
                &CUTOFF,
                MeasuredAssetCost {
                    entity_count: Some(11),
                    ..unmeasured
                }
            ),
            AssetFit::Exceeds(BudgetDimension::EntityCount)
        );
    }
}
