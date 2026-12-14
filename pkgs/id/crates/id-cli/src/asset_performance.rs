//! Pure selection for measured asset costs against an already resolved budget.
//! This module neither measures assets nor loads them. Shells remain responsible
//! for choosing an effective budget, measuring candidates and reporting the choice.

use crate::app_manifest::{ComplexityTier, PerformanceBudget};

/// Independent host observations. A missing measurement is not zero.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MeasuredAssetCost {
    pub blob_bytes: Option<u64>,
    pub entity_count: Option<u32>,
    pub audio_sources: Option<u32>,
    pub complexity: Option<ComplexityTier>,
}

/// Dimension named by a selection receipt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BudgetDimension {
    BlobBytes,
    EntityCount,
    AudioSources,
    Complexity,
}

/// A candidate's result against configured limits only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetFit {
    Fits,
    Unmeasured(BudgetDimension),
    Exceeds(BudgetDimension),
}

/// Which candidate, if any, the shell may select under this budget.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetChoice {
    Primary,
    Fallback { primary_exceeds: BudgetDimension },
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

/// Equal costs fit. Known excess takes precedence over a missing measurement;
/// in each category the first dimension is reported in manifest field order.
#[must_use]
pub fn assess(budget: &PerformanceBudget, cost: MeasuredAssetCost) -> AssetFit {
    let dimensions = [
        (BudgetDimension::BlobBytes, budget.max_blob_bytes, cost.blob_bytes),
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
    ];
    let mut missing = None;
    for (dimension, limit, measured) in dimensions {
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
    let primary = assess(budget, primary);
    match primary {
        AssetFit::Fits => AssetChoice::Primary,
        AssetFit::Exceeds(primary_exceeds) => {
            let fallback = fallback.map(|candidate| assess(budget, candidate));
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
    fn asset_performance_equal_cost_keeps_primary_and_absent_limits_are_unbounded() {
        assert_eq!(choose(&CUTOFF, LIMIT, Some(LIMIT)), AssetChoice::Primary);
        assert_eq!(
            choose(&PerformanceBudget::default(), MeasuredAssetCost::default(), None),
            AssetChoice::Primary
        );
    }

    #[test]
    fn asset_performance_each_exceeded_dimension_selects_a_verified_fallback() {
        for (dimension, primary) in [
            (BudgetDimension::BlobBytes, MeasuredAssetCost { blob_bytes: Some(101), ..LIMIT }),
            (BudgetDimension::EntityCount, MeasuredAssetCost { entity_count: Some(11), ..LIMIT }),
            (BudgetDimension::AudioSources, MeasuredAssetCost { audio_sources: Some(3), ..LIMIT }),
            (BudgetDimension::Complexity, MeasuredAssetCost { complexity: Some(ComplexityTier::High), ..LIMIT }),
        ] {
            assert_eq!(
                choose(&CUTOFF, primary, Some(LIMIT)),
                AssetChoice::Fallback { primary_exceeds: dimension }
            );
        }
    }

    #[test]
    fn asset_performance_does_not_select_unmeasured_or_over_budget_candidates() {
        let unmeasured = MeasuredAssetCost { blob_bytes: None, ..LIMIT };
        let oversized = MeasuredAssetCost { blob_bytes: Some(101), ..LIMIT };
        assert_eq!(
            choose(&CUTOFF, unmeasured, Some(LIMIT)),
            AssetChoice::NoQualifiedAsset {
                primary: AssetFit::Unmeasured(BudgetDimension::BlobBytes),
                fallback: None,
            }
        );
        for (fallback, result) in [
            (Some(unmeasured), Some(AssetFit::Unmeasured(BudgetDimension::BlobBytes))),
            (Some(oversized), Some(AssetFit::Exceeds(BudgetDimension::BlobBytes))),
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
            assess(&CUTOFF, MeasuredAssetCost { entity_count: Some(11), ..unmeasured }),
            AssetFit::Exceeds(BudgetDimension::EntityCount)
        );
    }
}
