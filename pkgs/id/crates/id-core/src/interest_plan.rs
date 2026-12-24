//! Interest management and replication-tier planning (#21542,
//! IDEA-0586/0549/0587).
//!
//! This issue consolidates the two-plane ECS work: a fast authoritative
//! simulation plane decoupled from disk/graph writes (the persistence
//! leg landed as group commit in #21626), hybrid spatial+graph interest
//! management, zone/instance handoff, and 60/10/1 Hz delta replication.
//! This module is the pure planner at the centre of the interest leg:
//! it decides, for one observer, how often each entity is replicated
//! and when an entity changes zone — as data the presenter and the
//! transport can consume, with no I/O, no ECS and no sockets here.
//!
//! ## Tiers
//!
//! An entity's base tier comes from its squared distance to the
//! observer: within [`NEAR_D2`] it replicates at 60 Hz, within
//! [`MID_D2`] at 10 Hz, within [`FAR_D2`] at 1 Hz, and beyond that it
//! is out of interest. Graph distance caps the spatial tier, because a
//! nearby avatar in an unrelated part of the graph is not urgent:
//! more than [`GRAPH_CAP_HOPS`] hops away caps the tier at 1 Hz, and
//! more than [`GRAPH_OUT_HOPS`] hops away is out of interest.
//!
//! ## Hysteresis
//!
//! An entity hovering on a tier boundary must not flap between rates
//! every tick. [`Planner`] remembers the last tier per entity: moving
//! to a *faster* tier requires the entity to be at most
//! [`HYSTERESIS_PERCENT`] percent of the faster tier's distance bound
//! (it must come properly inside the band), while moving to a *slower*
//! tier happens as soon as the raw tier says so. Entities the planner
//! has never seen take their raw tier.
//!
//! ## Handoff
//!
//! [`handoff_events`] compares the zone of each entity in two
//! snapshots and emits one [`Handoff`] per entity whose zone changed —
//! the trigger for the cross-zone session/cap handoff, as data only.
//! Entities that appear or disappear are not handoffs.

use std::collections::BTreeMap;
use std::fmt;

/// Squared distance bound for the 60 Hz tier (32 units).
pub const NEAR_D2: i64 = 32 * 32;
/// Squared distance bound for the 10 Hz tier (96 units).
pub const MID_D2: i64 = 96 * 96;
/// Squared distance bound for the 1 Hz tier (256 units).
pub const FAR_D2: i64 = 256 * 256;
/// Graph hops beyond which the spatial tier is capped at 1 Hz.
pub const GRAPH_CAP_HOPS: u32 = 2;
/// Graph hops beyond which an entity is out of interest.
pub const GRAPH_OUT_HOPS: u32 = 4;
/// Percentage of a tier's distance bound an entity must be inside
/// before the planner upgrades it to that faster tier.
pub const HYSTERESIS_PERCENT: i64 = 81;

/// A position in zone space. Units are the world's own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pos {
    /// East-west coordinate.
    pub x: i64,
    /// North-south coordinate.
    pub y: i64,
}

impl Pos {
    /// Squared distance to `other` (no overflow for world-scale
    /// coordinates: differences are clamped to ±2^20 first).
    #[must_use]
    pub fn dist2(self, other: Self) -> i64 {
        let clamp = |d: i64| d.clamp(-(1 << 20), 1 << 20);
        let dx = clamp(self.x - other.x);
        let dy = clamp(self.y - other.y);
        dx * dx + dy * dy
    }
}

/// A replication rate tier, fastest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tier {
    /// 60 Hz: near, fully simulated for this observer.
    Hz60,
    /// 10 Hz: mid-range deltas.
    Hz10,
    /// 1 Hz: far, coarse deltas.
    Hz1,
    /// Out of interest: not replicated.
    Out,
}

impl Tier {
    /// Updates per second for this tier (0 when out of interest).
    #[must_use]
    pub const fn hz(self) -> u32 {
        match self {
            Self::Hz60 => 60,
            Self::Hz10 => 10,
            Self::Hz1 => 1,
            Self::Out => 0,
        }
    }

    /// The squared-distance bound of this tier.
    const fn bound(self) -> i64 {
        match self {
            Self::Hz60 => NEAR_D2,
            Self::Hz10 => MID_D2,
            Self::Hz1 => FAR_D2,
            Self::Out => i64::MAX,
        }
    }
}

impl fmt::Display for Tier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} Hz", self.hz())
    }
}

/// One observed entity in a planner snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntityObs {
    /// The entity id.
    pub id: u64,
    /// The zone that currently owns the entity.
    pub zone: String,
    /// The entity's position.
    pub pos: Pos,
    /// Graph distance from the observer, in hops.
    pub graph_hops: u32,
}

/// The raw tier for one observation, before hysteresis.
#[must_use]
pub fn raw_tier(observer: Pos, e: &EntityObs) -> Tier {
    if e.graph_hops > GRAPH_OUT_HOPS {
        return Tier::Out;
    }
    let d2 = observer.dist2(e.pos);
    let spatial = if d2 <= NEAR_D2 {
        Tier::Hz60
    } else if d2 <= MID_D2 {
        Tier::Hz10
    } else if d2 <= FAR_D2 {
        Tier::Hz1
    } else {
        Tier::Out
    };
    if e.graph_hops > GRAPH_CAP_HOPS && spatial < Tier::Hz1 {
        return Tier::Hz1;
    }
    spatial
}

/// A stateful planner that applies hysteresis across ticks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Planner {
    last: BTreeMap<u64, Tier>,
}

impl Planner {
    /// A planner with no memory.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Plan one tick: the tier for every observed entity, sorted by
    /// entity id. Entities no longer observed are forgotten.
    pub fn plan(&mut self, observer: Pos, entities: &[EntityObs]) -> Vec<(u64, Tier)> {
        let mut out = Vec::with_capacity(entities.len());
        let mut next = BTreeMap::new();
        for e in entities {
            let raw = raw_tier(observer, e);
            let tier = match self.last.get(&e.id) {
                None => raw,
                Some(&prev) if raw >= prev => raw,
                Some(&prev) => {
                    // Faster tier wanted: require the entity to be
                    // properly inside the faster tier's band.
                    let d2 = observer.dist2(e.pos);
                    if d2 * 100 <= raw.bound() * HYSTERESIS_PERCENT {
                        raw
                    } else {
                        prev
                    }
                }
            };
            next.insert(e.id, tier);
            out.push((e.id, tier));
        }
        out.sort_unstable_by_key(|(id, _)| *id);
        self.last = next;
        out
    }
}

/// One zone handoff: an entity moved from one owning zone to another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Handoff {
    /// The entity id.
    pub id: u64,
    /// The zone that owned the entity before.
    pub from: String,
    /// The zone that owns the entity now.
    pub to: String,
}

/// The handoffs between two snapshots, sorted by entity id.
///
/// `before` maps entity id to its previous zone; `after` is the new
/// snapshot. Entities present in only one snapshot are not handoffs.
#[must_use]
pub fn handoff_events(before: &BTreeMap<u64, String>, after: &[EntityObs]) -> Vec<Handoff> {
    let mut out: Vec<Handoff> = after
        .iter()
        .filter_map(|e| match before.get(&e.id) {
            Some(prev) if *prev != e.zone => Some(Handoff {
                id: e.id,
                from: prev.clone(),
                to: e.zone.clone(),
            }),
            _ => None,
        })
        .collect();
    out.sort_unstable_by_key(|h| h.id);
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn obs(id: u64, x: i64, hops: u32) -> EntityObs {
        EntityObs {
            id,
            zone: "z0".into(),
            pos: Pos { x, y: 0 },
            graph_hops: hops,
        }
    }

    const ORIGIN: Pos = Pos { x: 0, y: 0 };

    #[test]
    fn raw_tiers_follow_distance_bands() {
        assert_eq!(raw_tier(ORIGIN, &obs(1, 10, 0)), Tier::Hz60);
        assert_eq!(raw_tier(ORIGIN, &obs(1, 32, 0)), Tier::Hz60);
        assert_eq!(raw_tier(ORIGIN, &obs(1, 33, 0)), Tier::Hz10);
        assert_eq!(raw_tier(ORIGIN, &obs(1, 96, 0)), Tier::Hz10);
        assert_eq!(raw_tier(ORIGIN, &obs(1, 200, 0)), Tier::Hz1);
        assert_eq!(raw_tier(ORIGIN, &obs(1, 300, 0)), Tier::Out);
        assert_eq!(Tier::Hz60.hz(), 60);
        assert_eq!(Tier::Out.hz(), 0);
    }

    #[test]
    fn graph_distance_caps_and_excludes() {
        assert_eq!(raw_tier(ORIGIN, &obs(1, 10, 3)), Tier::Hz1);
        assert_eq!(raw_tier(ORIGIN, &obs(1, 10, 4)), Tier::Hz1);
        assert_eq!(raw_tier(ORIGIN, &obs(1, 10, 5)), Tier::Out);
        // The cap never *raises* a far entity.
        assert_eq!(raw_tier(ORIGIN, &obs(1, 200, 3)), Tier::Hz1);
        assert_eq!(raw_tier(ORIGIN, &obs(1, 300, 3)), Tier::Out);
    }

    #[test]
    fn hysteresis_blocks_boundary_flapping_but_not_real_approach() {
        let mut p = Planner::new();
        // Settle in the 10 Hz band, just inside the 60 Hz boundary.
        let plan = p.plan(ORIGIN, &[obs(1, 40, 0)]);
        assert_eq!(plan, vec![(1, Tier::Hz10)]);
        // Crossing just inside 32 (d2 = 31^2 = 961 <= 1024) is not
        // enough: 961 * 100 > 1024 * 81, so the tier holds.
        let plan = p.plan(ORIGIN, &[obs(1, 31, 0)]);
        assert_eq!(plan, vec![(1, Tier::Hz10)]);
        // Coming properly inside (28^2 = 784; 78400 <= 82944) upgrades.
        let plan = p.plan(ORIGIN, &[obs(1, 28, 0)]);
        assert_eq!(plan, vec![(1, Tier::Hz60)]);
        // Moving out downgrades immediately.
        let plan = p.plan(ORIGIN, &[obs(1, 40, 0)]);
        assert_eq!(plan, vec![(1, Tier::Hz10)]);
        // Forgotten once unobserved.
        let plan = p.plan(ORIGIN, &[]);
        assert_eq!(plan, [] as [(u64, crate::interest_plan::Tier); 0]);
        let plan = p.plan(ORIGIN, &[obs(1, 31, 0)]);
        assert_eq!(plan, vec![(1, Tier::Hz60)]);
    }

    #[test]
    fn handoffs_report_zone_changes_only() {
        let mut before = BTreeMap::new();
        before.insert(1u64, "z0".to_owned());
        before.insert(2u64, "z0".to_owned());
        before.insert(3u64, "z9".to_owned());
        let mut moved = obs(2, 0, 0);
        moved.zone = "z1".into();
        let after = vec![obs(1, 0, 0), moved, obs(4, 0, 0)];
        let h = handoff_events(&before, &after);
        assert_eq!(
            h,
            vec![Handoff {
                id: 2,
                from: "z0".into(),
                to: "z1".into(),
            }]
        );
    }
}
