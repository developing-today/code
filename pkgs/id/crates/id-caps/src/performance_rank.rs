//! Static Performance Rank ceilings and petname-trust-tiered client
//! safety shields (#21481, IDEA-0546).
//!
//! Worlds, embedded apps, and user-supplied asset blobs are measured
//! *statically* — before anything runs or renders — against explicit
//! Performance Rank ceilings on four dimensions: WASM memory,
//! per-tick fuel, blob download bytes, and media/frame complexity.
//! The worst dimension decides the rank, so a world that is light on
//! memory but heavy on media is a heavy world.
//!
//! A local client then enforces two policies over the rank:
//!
//! - a *minimum rank* the client is willing to show as-is, and
//! - a *safety shield* tiered by the petname trust the client holds
//!   for the peer who supplied the content: content below the
//!   client's minimum is degraded for a trusted peer, replaced with
//!   a fallback for a known one, and blocked outright for a stranger
//!   or an explicitly untrusted one. Content that meets the minimum
//!   shows as-is at every trust tier — trust changes how far below
//!   the line a client will bend, never the line itself.
//!
//! Everything here is pure and deterministic: the same measurement
//! always classifies to the same rank, and the same (rank, minimum,
//! trust) triple always yields the same shield action.
//!
//! Oracle: the ceiling table and shield table stated in this
//! module's documentation; the tests name them row by row.

use std::fmt;

use serde::{Deserialize, Serialize};

/// A static measurement of one world, app, or asset blob, taken
/// before connect or render.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PerformanceMeasurement {
    /// WASM linear memory the guest may grow to, in bytes.
    pub wasm_memory_bytes: u64,
    /// Fuel the guest may burn in one tick.
    pub per_tick_fuel: u64,
    /// Bytes a client must download for the blob, in bytes.
    pub blob_download_bytes: u64,
    /// Media/frame complexity score: the static frame-cost unit the
    /// measuring tool reports (draw calls + shader/texture weight);
    /// the unit is the measurer's, the ceilings below are in it.
    pub media_complexity: u64,
}

/// A static Performance Rank, best first. Declaration order is the
/// rank order: `Excellent` is the lightest content.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PerformanceRank {
    /// The lightest content: every dimension at the lowest ceiling.
    Excellent,
    /// Light content, one step above the floor on some dimension.
    Good,
    /// Middleweight content.
    Medium,
    /// Heavy content.
    Poor,
    /// The heaviest content: some dimension above every ceiling but
    /// the last.
    VeryPoor,
}

impl PerformanceRank {
    /// Every rank, best first.
    pub const ALL: [Self; 5] = [
        Self::Excellent,
        Self::Good,
        Self::Medium,
        Self::Poor,
        Self::VeryPoor,
    ];

    /// The rank as it is spelled in manifests and reports.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Excellent => "excellent",
            Self::Good => "good",
            Self::Medium => "medium",
            Self::Poor => "poor",
            Self::VeryPoor => "very_poor",
        }
    }
}

impl fmt::Display for PerformanceRank {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The ceiling table: the highest measurement on each dimension that
/// still earns the indexed rank. A measurement earns a dimension's
/// rank when it is at or under that rank's ceiling; above the
/// `VeryPoor` ceiling the dimension is still `VeryPoor` (the rank is
/// a floor classification, not a refusal).
struct Ceilings {
    wasm_memory_bytes: [u64; 5],
    per_tick_fuel: [u64; 5],
    blob_download_bytes: [u64; 5],
    media_complexity: [u64; 5],
}

const CEILINGS: Ceilings = Ceilings {
    // 16 MiB / 64 MiB / 256 MiB / 1 GiB / 4 GiB of WASM memory.
    wasm_memory_bytes: [16 << 20, 64 << 20, 256 << 20, 1 << 30, 4 << 30],
    // Fuel units per tick.
    per_tick_fuel: [10_000, 50_000, 200_000, 1_000_000, 5_000_000],
    // 1 MiB / 8 MiB / 32 MiB / 128 MiB / 512 MiB of downloads.
    blob_download_bytes: [1 << 20, 8 << 20, 32 << 20, 128 << 20, 512 << 20],
    // Media/frame complexity score.
    media_complexity: [100, 400, 1_600, 6_400, 25_600],
};

fn rank_of(value: u64, ceilings: &[u64; 5]) -> PerformanceRank {
    for (rank, ceiling) in PerformanceRank::ALL.iter().zip(ceilings.iter()) {
        if value <= *ceiling {
            return *rank;
        }
    }
    PerformanceRank::VeryPoor
}

/// Classify a static measurement: the worst dimension decides.
#[must_use]
pub fn classify(measurement: &PerformanceMeasurement) -> PerformanceRank {
    [
        rank_of(measurement.wasm_memory_bytes, &CEILINGS.wasm_memory_bytes),
        rank_of(measurement.per_tick_fuel, &CEILINGS.per_tick_fuel),
        rank_of(
            measurement.blob_download_bytes,
            &CEILINGS.blob_download_bytes,
        ),
        rank_of(measurement.media_complexity, &CEILINGS.media_complexity),
    ]
    .into_iter()
    .max()
    .unwrap_or(PerformanceRank::Excellent)
}

/// How much petname trust the local client holds for the peer who
/// supplied the content, best first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PetnameTrust {
    /// The user personally vouches for this peer.
    Trusted,
    /// The user knows this peer but has not vouched for it.
    Known,
    /// No petname relationship: a stranger.
    Stranger,
    /// The user has marked this peer untrusted.
    Untrusted,
}

/// What the client's safety shield does with one piece of content.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShieldAction {
    /// Show the content as supplied.
    Show,
    /// Show a degraded form (lower fidelity, reduced media).
    Degrade,
    /// Replace the content with a safe fallback (poster, placeholder,
    /// text summary).
    SubstituteFallback,
    /// Do not show or fetch the content at all.
    Block,
}

/// The shield table. Content at or above the client's minimum rank
/// `Show`s at every trust tier. Below the minimum: `Trusted` peers
/// `Degrade`, `Known` peers `SubstituteFallback`, and `Stranger` or
/// `Untrusted` peers `Block`.
#[must_use]
pub fn shield_action(
    rank: PerformanceRank,
    minimum: PerformanceRank,
    trust: PetnameTrust,
) -> ShieldAction {
    if rank <= minimum {
        return ShieldAction::Show;
    }
    match trust {
        PetnameTrust::Trusted => ShieldAction::Degrade,
        PetnameTrust::Known => ShieldAction::SubstituteFallback,
        PetnameTrust::Stranger | PetnameTrust::Untrusted => ShieldAction::Block,
    }
}

/// A client's shield decision with its inputs, so a refusal or
/// degradation can be surfaced to the user with its reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShieldDecision {
    /// The content's classified rank.
    pub rank: PerformanceRank,
    /// The client's minimum rank.
    pub minimum: PerformanceRank,
    /// The trust tier the decision rested on.
    pub trust: PetnameTrust,
    /// What the shield does.
    pub action: ShieldAction,
}

/// Classify a measurement and decide the shield action in one step.
#[must_use]
pub fn shield_decision(
    measurement: &PerformanceMeasurement,
    minimum: PerformanceRank,
    trust: PetnameTrust,
) -> ShieldDecision {
    let rank = classify(measurement);
    ShieldDecision {
        rank,
        minimum,
        trust,
        action: shield_action(rank, minimum, trust),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    const LIGHT: PerformanceMeasurement = PerformanceMeasurement {
        wasm_memory_bytes: 8 << 20,
        per_tick_fuel: 5_000,
        blob_download_bytes: 512 << 10,
        media_complexity: 50,
    };

    #[test]
    fn light_content_is_excellent() {
        assert_eq!(classify(&LIGHT), PerformanceRank::Excellent);
    }

    #[test]
    fn ceiling_boundaries_are_inclusive() {
        // Exactly at the Good memory ceiling (64 MiB) is still Good;
        // one byte over is Medium. Oracle: the ceiling table above.
        let at = PerformanceMeasurement {
            wasm_memory_bytes: 64 << 20,
            ..LIGHT
        };
        assert_eq!(classify(&at), PerformanceRank::Good);
        let over = PerformanceMeasurement {
            wasm_memory_bytes: (64 << 20) + 1,
            ..LIGHT
        };
        assert_eq!(classify(&over), PerformanceRank::Medium);
    }

    #[test]
    fn the_worst_dimension_decides() {
        // Excellent everywhere except a VeryPoor media score.
        let heavy_media = PerformanceMeasurement {
            media_complexity: 25_600,
            ..LIGHT
        };
        assert_eq!(classify(&heavy_media), PerformanceRank::VeryPoor);
        // Above every ceiling the rank stays VeryPoor, never wraps.
        let enormous = PerformanceMeasurement {
            wasm_memory_bytes: u64::MAX,
            per_tick_fuel: u64::MAX,
            blob_download_bytes: u64::MAX,
            media_complexity: u64::MAX,
        };
        assert_eq!(classify(&enormous), PerformanceRank::VeryPoor);
    }

    #[test]
    fn each_dimension_alone_can_set_the_rank() {
        // Oracle: the ceiling table. One dimension at the Poor
        // ceiling with the rest at the floor classifies Poor.
        let cases = [
            PerformanceMeasurement {
                wasm_memory_bytes: 1 << 30,
                ..LIGHT
            },
            PerformanceMeasurement {
                per_tick_fuel: 1_000_000,
                ..LIGHT
            },
            PerformanceMeasurement {
                blob_download_bytes: 128 << 20,
                ..LIGHT
            },
            PerformanceMeasurement {
                media_complexity: 6_400,
                ..LIGHT
            },
        ];
        for measurement in cases {
            assert_eq!(classify(&measurement), PerformanceRank::Poor);
        }
    }

    #[test]
    fn content_meeting_the_minimum_shows_at_every_trust_tier() {
        for trust in [
            PetnameTrust::Trusted,
            PetnameTrust::Known,
            PetnameTrust::Stranger,
            PetnameTrust::Untrusted,
        ] {
            assert_eq!(
                shield_action(PerformanceRank::Good, PerformanceRank::Good, trust),
                ShieldAction::Show
            );
            assert_eq!(
                shield_action(PerformanceRank::Excellent, PerformanceRank::Good, trust),
                ShieldAction::Show
            );
        }
    }

    #[test]
    fn below_the_minimum_the_shield_follows_the_trust_table() {
        // Oracle: the shield table in this module's documentation.
        let rank = PerformanceRank::Poor;
        let minimum = PerformanceRank::Medium;
        assert_eq!(
            shield_action(rank, minimum, PetnameTrust::Trusted),
            ShieldAction::Degrade
        );
        assert_eq!(
            shield_action(rank, minimum, PetnameTrust::Known),
            ShieldAction::SubstituteFallback
        );
        assert_eq!(
            shield_action(rank, minimum, PetnameTrust::Stranger),
            ShieldAction::Block
        );
        assert_eq!(
            shield_action(rank, minimum, PetnameTrust::Untrusted),
            ShieldAction::Block
        );
    }

    #[test]
    fn shield_decision_reports_its_inputs() {
        let decision = shield_decision(&LIGHT, PerformanceRank::Medium, PetnameTrust::Stranger);
        assert_eq!(decision.rank, PerformanceRank::Excellent);
        assert_eq!(decision.action, ShieldAction::Show);
        let heavy = PerformanceMeasurement {
            media_complexity: 6_400,
            ..LIGHT
        };
        let decision = shield_decision(&heavy, PerformanceRank::Medium, PetnameTrust::Known);
        assert_eq!(decision.rank, PerformanceRank::Poor);
        assert_eq!(decision.action, ShieldAction::SubstituteFallback);
    }

    #[test]
    fn serde_rejects_unknown_fields_on_performance_measurement() {
        let mut val = serde_json::to_value(LIGHT).unwrap();
        val.as_object_mut()
            .unwrap()
            .insert("shield_bypass".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<PerformanceMeasurement>(val).is_err());
    }
}
