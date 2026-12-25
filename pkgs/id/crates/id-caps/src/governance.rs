//! Governance scopes: the named governance actions a world capability
//! may carry (#18842, IDEA-0477 + IDEA-0509; vocabulary slice scoped by
//! the design record in `pkgs/id/book/design/governance-capabilities.md`).
//!
//! A [`GovernanceScopes`] set names governance *actions* — flag, hide,
//! close-report, decide-appeal, revoke, admit, expel, succeed — as
//! grantable, attenuable capability bits, in the idiom of
//! [`crate::world_scopes::WorldScopes`]. Today moderation authority is
//! the role model (`WorldActor::require_moderation` in `id-worlds`) plus
//! the single `WorldScopes::MODERATOR` bit; this module is the action
//! vocabulary that replaces the bit. It carries no behaviour beyond the
//! set arithmetic: gating a moderation path on a presented set is the
//! follow-up slice in `id-worlds`, and admit/expel/succeed journal
//! events are designed with their runtime slices.
//!
//! Two rules from the design record are encoded here, not just stated:
//!
//! - **Succession is never implied.** No action in the set implies
//!   `SUCCEED`, and [`GovernanceScopes::implied`] never adds it; a
//!   succession grant exists only where it was issued explicitly.
//! - **Attenuation only narrows.** [`GovernanceScopes::attenuate`]
//!   returns a subset of the holder's set, only when the holder carries
//!   `DELEGATE`, mirroring `WorldScopes::attenuate`.

use serde::{Deserialize, Serialize};

/// Governance action scopes granted by a world capability.
///
/// Serde round-trips the raw bits (as journaled);
/// [`GovernanceScopes::from_bits`] stays the validating boundary for
/// values a host did not read back from its own journal or
/// configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GovernanceScopes(u16);

impl GovernanceScopes {
    /// Raise a safety report against a participant or object.
    pub const FLAG: Self = Self(0b1);
    /// Suppress content from the world's views pending decision.
    pub const HIDE: Self = Self(0b10);
    /// Decide a safety report (the `ClosureDecision` of
    /// `id-worlds`' review queue: actioned, no action, duplicate).
    pub const CLOSE_REPORT: Self = Self(0b100);
    /// Decide an appeal contesting an earlier governance action.
    pub const DECIDE_APPEAL: Self = Self(0b1000);
    /// Revoke a participant's capability (the journal `Revoked` fact,
    /// surfaced as `TransparencyAction::ParticipantRevoked`).
    pub const REVOKE: Self = Self(0b1_0000);
    /// Admit a participant to the world.
    pub const ADMIT: Self = Self(0b10_0000);
    /// Remove a participant from the world. Distinct from
    /// [`Self::REVOKE`]: revoke removes a capability, expel removes
    /// the participant.
    pub const EXPEL: Self = Self(0b100_0000);
    /// Transfer world succession to a successor holder. Never implied
    /// by any other action; granted explicitly or not at all.
    pub const SUCCEED: Self = Self(0b1000_0000);
    /// Mint governance capabilities with a subset of this set.
    pub const DELEGATE: Self = Self(0b1_0000_0000);
    /// No governance actions at all: the empty set.
    pub const EMPTY: Self = Self(0);

    /// The actions the transitional `WorldScopes::MODERATOR` bit stands
    /// in for: the report/appeal/revoke neighbourhood (actions 1–5 of
    /// the design record). Membership actions (`ADMIT`, `EXPEL`) and
    /// `SUCCEED` are deliberately excluded: they are not part of the
    /// moderator role today and are issued separately.
    pub const MODERATION: Self = Self(
        Self::FLAG.0 | Self::HIDE.0 | Self::CLOSE_REPORT.0 | Self::DECIDE_APPEAL.0 | Self::REVOKE.0,
    );

    /// Every bit the type recognizes, including `DELEGATE`.
    const ALL_BITS: u16 =
        Self::MODERATION.0 | Self::ADMIT.0 | Self::EXPEL.0 | Self::SUCCEED.0 | Self::DELEGATE.0;

    /// Every recognized bit. Used as the seed for authority-aware
    /// effective-scope computation, in the pattern of
    /// `WorldScopes::all_recognized`: it grants nothing on its own —
    /// a chain intersection only ever removes bits.
    #[must_use]
    pub const fn all_recognized() -> Self {
        Self(Self::ALL_BITS)
    }

    /// Whether this set includes the succession action.
    #[must_use]
    pub const fn is_successor(self) -> bool {
        self.contains(Self::SUCCEED)
    }

    /// Whether this set covers the whole moderation neighbourhood
    /// ([`Self::MODERATION`]).
    #[must_use]
    pub const fn is_moderator(self) -> bool {
        self.contains(Self::MODERATION)
    }

    /// Role presets for governance grants. `moderator` is the
    /// transitional role: the design record's actions 1–5, exactly
    /// [`Self::MODERATION`]. No preset carries `SUCCEED`.
    ///
    /// The names are stable; the mapping to scopes is part of the
    /// protocol.
    #[must_use]
    pub fn from_role(name: &str) -> Option<Self> {
        match name {
            "moderator" => Some(Self::MODERATION),
            _ => None,
        }
    }

    /// The names accepted by [`Self::from_role`].
    pub const ROLES: &'static [&'static str] = &["moderator"];

    /// Raw scope bits, as journaled.
    #[must_use]
    pub const fn bits(self) -> u16 {
        self.0
    }

    /// Scopes from raw bits; `None` if any bit names no action.
    #[must_use]
    pub const fn from_bits(bits: u16) -> Option<Self> {
        if bits & !Self::ALL_BITS == 0 {
            Some(Self(bits))
        } else {
            None
        }
    }

    /// Every action either set includes.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Only the actions both sets include.
    #[must_use]
    pub const fn intersect(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    /// Whether this scope set includes `required`.
    #[must_use]
    pub const fn contains(self, required: Self) -> bool {
        self.0 & required.0 == required.0
    }

    /// This set with the actions it includes by implication. No
    /// governance action implies another — in particular nothing
    /// implies [`Self::SUCCEED`] — so the implied set is the set
    /// itself. The method exists so call sites compare implied sets
    /// uniformly with `WorldScopes`.
    #[must_use]
    pub const fn implied(self) -> Self {
        self
    }

    /// The scopes a delegate of this set may hold: a subset of this
    /// set. `None` unless this set includes `DELEGATE` and `requested`
    /// is a subset. Because the requested set must be a subset,
    /// attenuation can never manufacture `SUCCEED` (or any other
    /// action) the holder does not already carry.
    #[must_use]
    pub const fn attenuate(self, requested: Self) -> Option<Self> {
        if requested.0 & !Self::ALL_BITS == 0
            && self.contains(Self::DELEGATE)
            && self.implied().contains(requested)
        {
            Some(requested)
        } else {
            None
        }
    }

    /// Actions named on the wire (`flag`, `hide`, `close_report`,
    /// `decide_appeal`, `revoke`, `admit`, `expel`, `succeed`,
    /// `delegate`), or `None` if a name is unknown.
    #[must_use]
    pub fn from_names<'a>(names: impl IntoIterator<Item = &'a str>) -> Option<Self> {
        names.into_iter().try_fold(Self(0), |scopes, name| {
            let bit = match name {
                "flag" => Self::FLAG,
                "hide" => Self::HIDE,
                "close_report" => Self::CLOSE_REPORT,
                "decide_appeal" => Self::DECIDE_APPEAL,
                "revoke" => Self::REVOKE,
                "admit" => Self::ADMIT,
                "expel" => Self::EXPEL,
                "succeed" => Self::SUCCEED,
                "delegate" => Self::DELEGATE,
                _ => return None,
            };
            Some(Self(scopes.0 | bit.0))
        })
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn moderation_preset_is_actions_one_to_five() {
        assert_eq!(
            GovernanceScopes::MODERATION,
            GovernanceScopes::FLAG
                .union(GovernanceScopes::HIDE)
                .union(GovernanceScopes::CLOSE_REPORT)
                .union(GovernanceScopes::DECIDE_APPEAL)
                .union(GovernanceScopes::REVOKE)
        );
        assert!(!GovernanceScopes::MODERATION.contains(GovernanceScopes::ADMIT));
        assert!(!GovernanceScopes::MODERATION.contains(GovernanceScopes::EXPEL));
        assert!(!GovernanceScopes::MODERATION.contains(GovernanceScopes::SUCCEED));
        assert!(GovernanceScopes::MODERATION.is_moderator());
    }

    #[test]
    fn from_bits_rejects_unknown_bits() {
        assert_eq!(
            GovernanceScopes::from_bits(0),
            Some(GovernanceScopes::EMPTY)
        );
        assert_eq!(
            GovernanceScopes::from_bits(GovernanceScopes::all_recognized().bits()),
            Some(GovernanceScopes::all_recognized())
        );
        assert_eq!(GovernanceScopes::from_bits(0b10_0000_0000), None);
        assert_eq!(GovernanceScopes::from_bits(u16::MAX), None);
    }

    #[test]
    fn attenuate_only_narrows_and_needs_delegate() {
        let holder = GovernanceScopes::MODERATION.union(GovernanceScopes::DELEGATE);
        assert_eq!(
            holder.attenuate(GovernanceScopes::FLAG),
            Some(GovernanceScopes::FLAG)
        );
        // Widening is refused: the holder does not carry these.
        assert_eq!(holder.attenuate(GovernanceScopes::EXPEL), None);
        assert_eq!(holder.attenuate(GovernanceScopes::SUCCEED), None);
        // Without DELEGATE nothing attenuates, not even a subset.
        assert_eq!(
            GovernanceScopes::MODERATION.attenuate(GovernanceScopes::FLAG),
            None
        );
    }

    #[test]
    fn succession_is_never_implied() {
        let everything_but = GovernanceScopes::from_bits(
            GovernanceScopes::all_recognized().bits() & !GovernanceScopes::SUCCEED.bits(),
        )
        .expect("all bits but SUCCEED are recognized");
        assert!(!everything_but.implied().contains(GovernanceScopes::SUCCEED));
        assert!(
            !GovernanceScopes::MODERATION
                .union(GovernanceScopes::ADMIT)
                .union(GovernanceScopes::EXPEL)
                .implied()
                .is_successor()
        );
    }

    #[test]
    fn names_and_roles_round_trip() {
        assert_eq!(
            GovernanceScopes::from_names(["flag", "close_report"]),
            Some(GovernanceScopes::FLAG.union(GovernanceScopes::CLOSE_REPORT))
        );
        assert_eq!(
            GovernanceScopes::from_names(["succeed"]),
            Some(GovernanceScopes::SUCCEED)
        );
        assert_eq!(GovernanceScopes::from_names(["wizard"]), None);
        assert_eq!(
            GovernanceScopes::from_role("moderator"),
            Some(GovernanceScopes::MODERATION)
        );
        assert_eq!(GovernanceScopes::from_role("admin"), None);
        assert_eq!(GovernanceScopes::ROLES, &["moderator"]);
    }

    #[test]
    fn serde_round_trips_the_raw_bits() {
        let scopes = GovernanceScopes::MODERATION.union(GovernanceScopes::ADMIT);
        let json = serde_json::to_string(&scopes).expect("serialize");
        assert_eq!(json, scopes.bits().to_string());
        let back: GovernanceScopes = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, scopes);
    }

    #[test]
    fn attenuate_rejects_unknown_bits_even_when_holder_deserialized_them() {
        let unknown_bit: u16 = 0b10_0000_0000;
        let holder_bits =
            GovernanceScopes::DELEGATE.bits() | GovernanceScopes::FLAG.bits() | unknown_bit;
        let holder: GovernanceScopes =
            serde_json::from_str(&holder_bits.to_string()).expect("deserialize raw bits");
        let requested_unknown: GovernanceScopes =
            serde_json::from_str(&unknown_bit.to_string()).expect("deserialize unknown bit");

        // Unknown bits cannot be minted via attenuation, even if present on the holder.
        assert_eq!(holder.attenuate(requested_unknown), None);
        assert_eq!(
            holder.attenuate(GovernanceScopes::FLAG.union(requested_unknown)),
            None
        );
        // Recognized bits held alongside DELEGATE still attenuate normally.
        assert_eq!(
            holder.attenuate(GovernanceScopes::FLAG),
            Some(GovernanceScopes::FLAG)
        );
    }

    #[test]
    fn attenuate_and_from_names_reject_negative_edge_cases() {
        assert_eq!(
            GovernanceScopes::EMPTY.attenuate(GovernanceScopes::EMPTY),
            None
        );
        assert_eq!(GovernanceScopes::from_names([""]), None);
        assert_eq!(GovernanceScopes::from_names(["FLAG"]), None);
        assert_eq!(GovernanceScopes::from_names([" flag "]), None);
    }
}
