//! Granular operator powers (#21488, IDEA-0548), slice 2: the pure type.
//!
//! [`WorldScopes`] is the participant vocabulary (join, chat, input, ...)
//! plus two admin bits, `BUILDER` and `MODERATOR`, that each bundle several
//! operator rights. `WorldPowers` splits those rights out into a separate
//! bit set so a world admin can hand out exactly one (mute without revoke,
//! see locks without editing them) without touching the scope set that
//! journals, ceilings and the `ALL`/`GUEST` presets already reason about.
//! Design record: `doc/2026-12-09_design_id21488_admission_locks_powers.md`
//! §5.
//!
//! Rules this type encodes:
//!
//! - **Admin-issued only.** There is no `ALL` preset that a ceiling or a
//!   delegator could hand out; [`WorldPowers::all_recognized`] exists only
//!   as the seed for chain intersection, like
//!   [`WorldScopes::all_recognized`].
//! - **Back-compatible presets.** [`WorldPowers::implied_by`] maps the old
//!   bits: `BUILDER` implies `INSTALL`; `MODERATOR` implies `REVOKE`, `BOOT`
//!   and `MUTE`. Nothing that reads `is_builder()` or `is_moderator()`
//!   changes.
//! - **Attenuation only narrows.** [`WorldPowers::intersect`] is the only
//!   way two grants combine along a chain or across enclosing domains.
//!
//! Domain scoping (a power granted on a parcel applies there and below,
//! never above) is wiring for slice 3 in `id-worlds`.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::world_scopes::WorldScopes;

/// Operator powers an admin grants for a domain.
///
/// Serde round-trips the raw bits, like [`WorldScopes`];
/// [`WorldPowers::from_bits`] and [`WorldPowers::from_names`] are the
/// validating boundaries.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct WorldPowers(u16);

impl WorldPowers {
    /// Install and upgrade the domain's program. Implied by `BUILDER`.
    pub const INSTALL: Self = Self(1);
    /// Revoke a participant's capability. Implied by `MODERATOR`.
    pub const REVOKE: Self = Self(1 << 1);
    /// End a participant's current session without revoking. Implied by
    /// `MODERATOR`.
    pub const BOOT: Self = Self(1 << 2);
    /// Add and remove the reserved [`MUTED_TAG`]. Implied by `MODERATOR`.
    pub const MUTE: Self = Self(1 << 3);
    /// Add and remove any tag other than [`MUTED_TAG`].
    pub const TAG: Self = Self(1 << 4);
    /// Set and clear admission locks in the domain and below.
    pub const EDIT_LOCKS: Self = Self(1 << 5);
    /// Read lock contents and refusal traces in the domain and below.
    pub const SEE_LOCKS: Self = Self(1 << 6);
    /// Create, subdivide and merge parcels inside the domain.
    pub const ZONE: Self = Self(1 << 7);
    /// Change quota classes for roles in the domain.
    pub const QUOTA: Self = Self(1 << 8);
    /// No powers.
    pub const EMPTY: Self = Self(0);

    const ALL_BITS: u16 = (1 << 9) - 1;

    /// Every power with its stable wire name, in bit order.
    pub const NAMED: [(&'static str, Self); 9] = [
        ("install", Self::INSTALL),
        ("revoke", Self::REVOKE),
        ("boot", Self::BOOT),
        ("mute", Self::MUTE),
        ("tag", Self::TAG),
        ("edit_locks", Self::EDIT_LOCKS),
        ("see_locks", Self::SEE_LOCKS),
        ("zone", Self::ZONE),
        ("quota", Self::QUOTA),
    ];

    /// Every recognized power. Only a seed for chain intersection: it is
    /// never a preset that a ceiling or delegator hands out.
    #[must_use]
    pub const fn all_recognized() -> Self {
        Self(Self::ALL_BITS)
    }

    /// Raw bits, as journaled.
    #[must_use]
    pub const fn bits(self) -> u16 {
        self.0
    }

    /// Powers from raw bits; `None` if any bit names no power.
    #[must_use]
    pub const fn from_bits(bits: u16) -> Option<Self> {
        if bits & !Self::ALL_BITS == 0 {
            Some(Self(bits))
        } else {
            None
        }
    }

    /// Whether no power is set.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Number of individual powers set.
    #[must_use]
    pub const fn count(self) -> u32 {
        self.0.count_ones()
    }

    /// Every power either set includes.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Only the powers both sets include: the attenuation rule.
    #[must_use]
    pub const fn intersect(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    /// The powers in this set that are not in `other`.
    #[must_use]
    pub const fn difference(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    /// Whether this set includes every power in `required`.
    #[must_use]
    pub const fn contains(self, required: Self) -> bool {
        self.0 & required.0 == required.0
    }

    /// The powers the legacy admin scope bits carry: `BUILDER` gives
    /// `INSTALL`; `MODERATOR` gives `REVOKE`, `BOOT` and `MUTE`. Participant
    /// scopes give nothing.
    #[must_use]
    pub const fn implied_by(scopes: WorldScopes) -> Self {
        let mut bits = 0;
        if scopes.is_builder() {
            bits |= Self::INSTALL.0;
        }
        if scopes.is_moderator() {
            bits |= Self::REVOKE.0 | Self::BOOT.0 | Self::MUTE.0;
        }
        Self(bits)
    }

    /// Effective powers for a holder of `scopes` that was also granted
    /// `granted` directly: the union of the two sources. Attenuation along
    /// a chain is applied by the caller with [`Self::intersect`] on each
    /// source before this union.
    #[must_use]
    pub const fn effective(scopes: WorldScopes, granted: Self) -> Self {
        Self::implied_by(scopes).union(granted)
    }

    /// Single power named on the wire, or `None` if the name is unknown.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::NAMED
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, p)| *p)
    }

    /// Powers named on the wire, or `None` if a name is unknown.
    #[must_use]
    pub fn from_names<'a>(names: impl IntoIterator<Item = &'a str>) -> Option<Self> {
        names.into_iter().try_fold(Self::EMPTY, |acc, name| {
            Self::from_name(name).map(|p| acc.union(p))
        })
    }

    /// The wire names of the powers in this set, in bit order.
    pub fn names(self) -> impl Iterator<Item = &'static str> {
        Self::NAMED
            .into_iter()
            .filter(move |(_, p)| self.contains(*p))
            .map(|(n, _)| n)
    }
}

impl fmt::Display for WorldPowers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut first = true;
        for name in self.names() {
            if !first {
                f.write_str(",")?;
            }
            f.write_str(name)?;
            first = false;
        }
        Ok(())
    }
}

/// `skip_serializing_if` helper: serde passes a reference.
#[allow(clippy::trivially_copy_pass_by_ref)]
pub(crate) const fn powers_are_empty(powers: &WorldPowers) -> bool {
    powers.is_empty()
}

/// The reserved tag only [`WorldPowers::MUTE`] may add or remove. A
/// `speak` lock usually reads `{ not = { tag = "muted" } }`.
pub const MUTED_TAG: &str = "muted";

/// The power needed to add or remove `tag`: [`WorldPowers::MUTE`] for
/// [`MUTED_TAG`], [`WorldPowers::TAG`] for any other.
#[must_use]
pub fn power_to_change_tag(tag: &str) -> WorldPowers {
    if tag == MUTED_TAG {
        WorldPowers::MUTE
    } else {
        WorldPowers::TAG
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn bits_are_distinct_and_cover_all_recognized() {
        let mut seen = 0u16;
        for (_, p) in WorldPowers::NAMED {
            assert_eq!(p.bits().count_ones(), 1);
            assert_eq!(seen & p.bits(), 0, "{p:?} overlaps");
            seen |= p.bits();
        }
        assert_eq!(seen, WorldPowers::all_recognized().bits());
    }

    #[test]
    fn from_bits_refuses_unknown_bits() {
        assert_eq!(WorldPowers::from_bits(0), Some(WorldPowers::EMPTY));
        assert_eq!(
            WorldPowers::from_bits(WorldPowers::all_recognized().bits()),
            Some(WorldPowers::all_recognized())
        );
        assert_eq!(WorldPowers::from_bits(1 << 9), None);
        assert_eq!(WorldPowers::from_bits(u16::MAX), None);
    }

    #[test]
    fn legacy_presets_keep_their_meaning() {
        assert_eq!(
            WorldPowers::implied_by(WorldScopes::ALL),
            WorldPowers::EMPTY
        );
        assert_eq!(
            WorldPowers::implied_by(WorldScopes::from_role("builder").unwrap()),
            WorldPowers::INSTALL
        );
        let moderator = WorldPowers::implied_by(WorldScopes::from_role("moderator").unwrap());
        assert_eq!(
            moderator,
            WorldPowers::REVOKE
                .union(WorldPowers::BOOT)
                .union(WorldPowers::MUTE)
        );
        assert!(!moderator.contains(WorldPowers::EDIT_LOCKS));
        assert!(!moderator.contains(WorldPowers::TAG));
    }

    #[test]
    fn effective_unions_both_sources_and_intersect_narrows() {
        let builder = WorldScopes::from_role("builder").unwrap();
        let eff = WorldPowers::effective(builder, WorldPowers::SEE_LOCKS);
        assert!(eff.contains(WorldPowers::INSTALL.union(WorldPowers::SEE_LOCKS)));
        let narrowed = eff.intersect(WorldPowers::SEE_LOCKS.union(WorldPowers::ZONE));
        assert_eq!(narrowed, WorldPowers::SEE_LOCKS);
        assert_eq!(
            WorldPowers::all_recognized().intersect(WorldPowers::QUOTA),
            WorldPowers::QUOTA
        );
    }

    #[test]
    fn names_round_trip() {
        let set = WorldPowers::from_names(["mute", "see_locks", "quota"]).unwrap();
        assert_eq!(
            set.names().collect::<Vec<_>>(),
            ["mute", "see_locks", "quota"]
        );
        assert_eq!(set.to_string(), "mute,see_locks,quota");
        assert_eq!(WorldPowers::EMPTY.to_string(), "");
        assert_eq!(WorldPowers::from_names(["mute", "root"]), None);
        assert_eq!(
            WorldPowers::from_names(std::iter::empty()),
            Some(WorldPowers::EMPTY)
        );
        for (name, p) in WorldPowers::NAMED {
            assert_eq!(WorldPowers::from_names([name]), Some(p));
        }
    }

    #[test]
    fn serde_round_trips_raw_bits() {
        let set = WorldPowers::EDIT_LOCKS.union(WorldPowers::SEE_LOCKS);
        let json = serde_json::to_string(&set).unwrap();
        assert_eq!(json, "96");
        assert_eq!(serde_json::from_str::<WorldPowers>(&json).unwrap(), set);
    }

    #[test]
    fn muting_needs_mute_and_other_tags_need_tag() {
        assert_eq!(power_to_change_tag(MUTED_TAG), WorldPowers::MUTE);
        assert_eq!(power_to_change_tag("suspended"), WorldPowers::TAG);
    }

    #[test]
    fn difference_count_and_from_name_helpers() {
        let all = WorldPowers::all_recognized();
        assert_eq!(WorldPowers::EMPTY.count(), 0);
        assert_eq!(all.count(), WorldPowers::NAMED.len() as u32);

        let mod_powers = WorldPowers::REVOKE
            .union(WorldPowers::BOOT)
            .union(WorldPowers::MUTE);
        assert_eq!(mod_powers.count(), 3);
        assert_eq!(
            mod_powers.difference(WorldPowers::BOOT),
            WorldPowers::REVOKE.union(WorldPowers::MUTE)
        );
        assert_eq!(
            WorldPowers::from_name("see_locks"),
            Some(WorldPowers::SEE_LOCKS)
        );
        assert_eq!(WorldPowers::from_name("superadmin"), None);
    }
}
