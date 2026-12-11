//! World-constitution template (#21495, IDEA-0554), slice 2: the pure type.
//!
//! A world's constitution says who may decide what. The split is the
//! reserved-authority checklist of the `LambdaMOO` governance-arc design
//! (`doc/2026-11-08T12-50-00Z_design_id6004_lambdamoo_governance_arc`, §4):
//!
//! - **Reserved to the world admin:** install, ceilings, builder and
//!   moderator authority, revoking a participant, the resource envelope.
//!   A community process may *propose* one of these; it takes effect only
//!   when the admin accepts it.
//! - **Reserved to the host operator:** the server ceiling, serving
//!   policy, and whether the world runs at all. These are emergency and
//!   liability powers above the world, never a world decision.
//! - **Delegable to the community:** content rules, moderator sets,
//!   appeals, opt-in pre-approval queues, moderation libraries, quota
//!   policy, and the charter's own amendments. These take effect through
//!   the community workflow alone.
//! - **Platform invariants:** attribution, disclosed ceilings and the
//!   append-only decision log. Nobody may change them, the admin included.
//!
//! [`Charter`] carries the community's parameters (vote thresholds,
//! notice periods, appeal levels, recall, the pre-approval opt-in) and
//! [`ratify`] decides whether a [`Proposal`] takes effect. This module
//! performs no I/O; journaling the outcome and wiring it into a world's
//! governance paths is a later slice in `id-worlds`.

use std::fmt;

use serde::{Deserialize, Serialize};

/// Who holds the authority to exercise a [`Power`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Authority {
    /// The world admin. A community proposal needs admin acceptance.
    WorldAdmin,
    /// The host operator, above the world. Never a world decision.
    HostOperator,
    /// The world community, through the charter's process.
    Community,
    /// Nobody: a platform invariant.
    Invariant,
}

/// The named decisions a world constitution assigns (design §4, items
/// 1 to 18, with item 6 expressed by [`ratify`] itself).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Power {
    /// Install or replace the world program.
    InstallProgram,
    /// Set or lower the world capability ceiling, or grant outside it.
    SetCeiling,
    /// Rotate the admin token; mint or withdraw builder and moderator
    /// authority.
    MintOperators,
    /// Revoke a participant's capability tree.
    RevokeParticipant,
    /// Request or reduce the world's resource envelope.
    ResourceEnvelope,
    /// Set the server capability ceiling and runtime limits.
    ServerCeiling,
    /// Decide what the host serves, replicates or delists.
    ServingPolicy,
    /// Run, pause or stop the world (the host's emergency power).
    RunWorld,
    /// Set content rules and their parameters.
    ContentRules,
    /// Choose moderator and reviewer sets, terms and recall.
    ModeratorSets,
    /// Hear appeals of content decisions and reverse them.
    Appeals,
    /// Run the opt-in pre-approval queue for in-world submissions.
    PreApproval,
    /// Adopt, fork and parameterize moderation libraries.
    ModerationLibraries,
    /// Set quota policy within the envelope and choose its stewards.
    QuotaPolicy,
    /// Amend the charter's own parameters.
    AmendCharter,
    /// Make a participant's entity appear to act.
    Attribution,
    /// Widen a ceiling beyond what was disclosed to a user.
    WidenDisclosed,
    /// Edit or delete an entry in the decision log.
    RewriteLog,
}

impl Power {
    /// Every power, in declaration order.
    pub const ALL: [Self; 18] = [
        Self::InstallProgram,
        Self::SetCeiling,
        Self::MintOperators,
        Self::RevokeParticipant,
        Self::ResourceEnvelope,
        Self::ServerCeiling,
        Self::ServingPolicy,
        Self::RunWorld,
        Self::ContentRules,
        Self::ModeratorSets,
        Self::Appeals,
        Self::PreApproval,
        Self::ModerationLibraries,
        Self::QuotaPolicy,
        Self::AmendCharter,
        Self::Attribution,
        Self::WidenDisclosed,
        Self::RewriteLog,
    ];

    /// Who holds this power. The mapping is the constitution's fixed
    /// part: no charter parameter moves a power between authorities.
    #[must_use]
    pub const fn authority(self) -> Authority {
        match self {
            Self::InstallProgram
            | Self::SetCeiling
            | Self::MintOperators
            | Self::RevokeParticipant
            | Self::ResourceEnvelope => Authority::WorldAdmin,
            Self::ServerCeiling | Self::ServingPolicy | Self::RunWorld => Authority::HostOperator,
            Self::ContentRules
            | Self::ModeratorSets
            | Self::Appeals
            | Self::PreApproval
            | Self::ModerationLibraries
            | Self::QuotaPolicy
            | Self::AmendCharter => Authority::Community,
            Self::Attribution | Self::WidenDisclosed | Self::RewriteLog => Authority::Invariant,
        }
    }
}

/// A vote threshold: the share of eligible voters that must take part,
/// and the share of votes cast that must approve, both in percent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Threshold {
    /// Minimum turnout, percent of eligible voters (1 to 100).
    pub quorum_percent: u8,
    /// Minimum approval, percent of votes cast (51 to 100).
    pub approve_percent: u8,
}

impl Threshold {
    /// Whether `tally` meets this threshold.
    #[must_use]
    pub fn met_by(self, tally: Tally) -> bool {
        let cast = u128::from(tally.approve) + u128::from(tally.reject);
        let eligible = u128::from(tally.eligible);
        eligible > 0
            && cast <= eligible
            && cast * 100 >= eligible * u128::from(self.quorum_percent)
            && u128::from(tally.approve) * 100 >= cast * u128::from(self.approve_percent)
    }

    const fn valid(self) -> bool {
        self.quorum_percent >= 1
            && self.quorum_percent <= 100
            && self.approve_percent > 50
            && self.approve_percent <= 100
    }

    const fn at_least(self, other: Self) -> bool {
        self.quorum_percent >= other.quorum_percent && self.approve_percent >= other.approve_percent
    }
}

/// The community's parameters. Everything here is delegable (design §2);
/// nothing here can reach a reserved power or an invariant.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Charter {
    /// Threshold for ordinary delegated decisions.
    pub ordinary: Threshold,
    /// Threshold for amending this charter. Must be at least as strict
    /// as `ordinary`.
    pub amendment: Threshold,
    /// How long a proposal must be public before it can take effect.
    pub notice_ms: u64,
    /// How long after an amendment passes before it takes effect, so
    /// participants can see it coming (and leave, or appeal).
    pub amendment_delay_ms: u64,
    /// How many appeal levels a content decision may go through (1 to 5).
    pub appeal_levels: u8,
    /// How long after a decision an appeal may be filed.
    pub appeal_window_ms: u64,
    /// Moderator term length; zero means no fixed term.
    pub moderator_term_ms: u64,
    /// Threshold to recall a moderator before the term ends.
    pub recall: Threshold,
    /// Whether in-world submissions wait in a pre-approval queue. Off by
    /// default: the queue is something a world opts into.
    pub pre_approval: bool,
    /// Distinct reviewers needed to approve a queued submission (1 to 16).
    pub pre_approval_reviewers: u8,
}

/// The longest notice, delay, window or term a charter may set: one year.
pub const MAX_PERIOD_MS: u64 = 366 * 24 * 60 * 60 * 1000;
/// The most appeal levels a charter may set.
pub const MAX_APPEAL_LEVELS: u8 = 5;
/// The most reviewers a pre-approval queue may require.
pub const MAX_PRE_APPROVAL_REVIEWERS: u8 = 16;

const DAY_MS: u64 = 24 * 60 * 60 * 1000;

impl Default for Charter {
    /// A starting point a world can adopt as is: simple majority on a
    /// quarter turnout, two-thirds on half for amendments, three days'
    /// notice, a week's delay on amendments, two appeal levels within
    /// two weeks, quarterly terms, and no pre-approval queue.
    fn default() -> Self {
        Self {
            ordinary: Threshold {
                quorum_percent: 25,
                approve_percent: 51,
            },
            amendment: Threshold {
                quorum_percent: 50,
                approve_percent: 67,
            },
            notice_ms: 3 * DAY_MS,
            amendment_delay_ms: 7 * DAY_MS,
            appeal_levels: 2,
            appeal_window_ms: 14 * DAY_MS,
            moderator_term_ms: 90 * DAY_MS,
            recall: Threshold {
                quorum_percent: 25,
                approve_percent: 60,
            },
            pre_approval: false,
            pre_approval_reviewers: 1,
        }
    }
}

/// Why a charter or a proposal was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConstitutionError {
    /// A threshold is outside its range.
    BadThreshold {
        /// Which threshold: `ordinary`, `amendment` or `recall`.
        field: &'static str,
    },
    /// The amendment threshold is weaker than the ordinary one.
    WeakAmendment,
    /// A period is longer than [`MAX_PERIOD_MS`].
    PeriodTooLong {
        /// Which period.
        field: &'static str,
    },
    /// `appeal_levels` is outside 1 to [`MAX_APPEAL_LEVELS`].
    BadAppealLevels,
    /// `pre_approval_reviewers` is outside 1 to
    /// [`MAX_PRE_APPROVAL_REVIEWERS`].
    BadReviewerCount,
    /// An amendment proposal carried no new charter, or a non-amendment
    /// proposal carried one.
    AmendmentMismatch,
}

impl fmt::Display for ConstitutionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadThreshold { field } => write!(f, "threshold {field} is out of range"),
            Self::WeakAmendment => f.write_str("the amendment threshold is weaker than ordinary"),
            Self::PeriodTooLong { field } => write!(f, "{field} is longer than a year"),
            Self::BadAppealLevels => {
                write!(f, "appeal levels must be 1 to {MAX_APPEAL_LEVELS}")
            }
            Self::BadReviewerCount => write!(
                f,
                "pre-approval reviewers must be 1 to {MAX_PRE_APPROVAL_REVIEWERS}"
            ),
            Self::AmendmentMismatch => {
                f.write_str("only an amend_charter proposal carries a new charter")
            }
        }
    }
}

impl std::error::Error for ConstitutionError {}

impl Charter {
    /// Check every parameter against its range.
    ///
    /// # Errors
    ///
    /// The first parameter found out of range.
    pub fn validate(&self) -> Result<(), ConstitutionError> {
        for (field, threshold) in [
            ("ordinary", self.ordinary),
            ("amendment", self.amendment),
            ("recall", self.recall),
        ] {
            if !threshold.valid() {
                return Err(ConstitutionError::BadThreshold { field });
            }
        }
        if !self.amendment.at_least(self.ordinary) {
            return Err(ConstitutionError::WeakAmendment);
        }
        for (field, period) in [
            ("notice_ms", self.notice_ms),
            ("amendment_delay_ms", self.amendment_delay_ms),
            ("appeal_window_ms", self.appeal_window_ms),
            ("moderator_term_ms", self.moderator_term_ms),
        ] {
            if period > MAX_PERIOD_MS {
                return Err(ConstitutionError::PeriodTooLong { field });
            }
        }
        if self.appeal_levels == 0 || self.appeal_levels > MAX_APPEAL_LEVELS {
            return Err(ConstitutionError::BadAppealLevels);
        }
        if self.pre_approval_reviewers == 0
            || self.pre_approval_reviewers > MAX_PRE_APPROVAL_REVIEWERS
        {
            return Err(ConstitutionError::BadReviewerCount);
        }
        Ok(())
    }

    /// The threshold a proposal to exercise `power` must meet, if the
    /// community votes on it at all.
    #[must_use]
    pub const fn threshold_for(&self, power: Power) -> Threshold {
        match power {
            Power::AmendCharter => self.amendment,
            _ => self.ordinary,
        }
    }
}

/// A vote count on one proposal.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tally {
    /// Participants eligible to vote when the proposal opened.
    pub eligible: u64,
    /// Votes to approve.
    pub approve: u64,
    /// Votes to reject.
    pub reject: u64,
}

/// A community proposal to exercise one power.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Proposal {
    /// The power the proposal would exercise.
    pub power: Power,
    /// When the proposal was made public.
    pub opened_at_ms: u64,
    /// The new charter, for an [`Power::AmendCharter`] proposal only.
    pub amended: Option<Charter>,
}

/// What [`ratify`] decided.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The proposal takes effect at `effective_at_ms`.
    Effective {
        /// When it takes effect (now, or after the amendment delay).
        effective_at_ms: u64,
    },
    /// The vote passed, but the power is the admin's: it takes effect
    /// only when the admin accepts it, as its own logged entry.
    AwaitsAdmin,
    /// The notice period has not run yet.
    NoticePending {
        /// When the proposal may first take effect.
        until_ms: u64,
    },
    /// The vote did not meet the threshold.
    NotPassed,
    /// The power is the host operator's; no world process decides it.
    HostOnly,
    /// The power is a platform invariant; nobody decides it.
    Forbidden,
}

/// Decide whether `proposal` takes effect under `charter`, given its
/// `tally` at `now_ms`.
///
/// Invariants and host powers are refused before any vote counts. A
/// reserved power that passes the ordinary threshold only reaches the
/// admin. A charter amendment must itself be a valid charter, passes on
/// the amendment threshold, and takes effect after the amendment delay of
/// the charter in force (not of the new one), so a vote cannot shorten its
/// own delay.
///
/// # Errors
///
/// The charter in force's own error when it is out of range (its fields are
/// public, so a hand-built charter is checked here rather than trusted),
/// [`ConstitutionError::AmendmentMismatch`] when the proposal's power and
/// its `amended` field disagree, or the new charter's own error when it is
/// out of range.
pub fn ratify(
    charter: &Charter,
    proposal: &Proposal,
    tally: Tally,
    now_ms: u64,
) -> Result<Outcome, ConstitutionError> {
    charter.validate()?;
    let amends = proposal.power == Power::AmendCharter;
    match (&proposal.amended, amends) {
        (Some(next), true) => next.validate()?,
        (None, false) => {}
        _ => return Err(ConstitutionError::AmendmentMismatch),
    }
    match proposal.power.authority() {
        Authority::Invariant => return Ok(Outcome::Forbidden),
        Authority::HostOperator => return Ok(Outcome::HostOnly),
        Authority::WorldAdmin | Authority::Community => {}
    }
    let until_ms = proposal.opened_at_ms.saturating_add(charter.notice_ms);
    if now_ms < until_ms {
        return Ok(Outcome::NoticePending { until_ms });
    }
    if !charter.threshold_for(proposal.power).met_by(tally) {
        return Ok(Outcome::NotPassed);
    }
    Ok(match proposal.power.authority() {
        Authority::WorldAdmin => Outcome::AwaitsAdmin,
        _ if amends => Outcome::Effective {
            effective_at_ms: now_ms.saturating_add(charter.amendment_delay_ms),
        },
        _ => Outcome::Effective {
            effective_at_ms: now_ms,
        },
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const fn tally(eligible: u64, approve: u64, reject: u64) -> Tally {
        Tally {
            eligible,
            approve,
            reject,
        }
    }

    fn proposal(power: Power) -> Proposal {
        Proposal {
            power,
            opened_at_ms: 0,
            amended: None,
        }
    }

    const LATER: u64 = 4 * DAY_MS;

    #[test]
    fn every_power_has_exactly_the_design_authority() {
        let count = |a| Power::ALL.iter().filter(|p| p.authority() == a).count();
        assert_eq!(count(Authority::WorldAdmin), 5);
        assert_eq!(count(Authority::HostOperator), 3);
        assert_eq!(count(Authority::Community), 7);
        assert_eq!(count(Authority::Invariant), 3);
    }

    #[test]
    fn the_default_charter_is_valid_and_opts_out_of_pre_approval() {
        let charter = Charter::default();
        assert_eq!(charter.validate(), Ok(()));
        assert!(!charter.pre_approval);
    }

    #[test]
    fn validation_refuses_each_out_of_range_parameter() {
        let bad = |edit: fn(&mut Charter)| {
            let mut c = Charter::default();
            edit(&mut c);
            c.validate().unwrap_err()
        };
        assert_eq!(
            bad(|c| c.ordinary.approve_percent = 50),
            ConstitutionError::BadThreshold { field: "ordinary" }
        );
        assert_eq!(
            bad(|c| c.recall.quorum_percent = 0),
            ConstitutionError::BadThreshold { field: "recall" }
        );
        assert_eq!(
            bad(|c| c.amendment.quorum_percent = 10),
            ConstitutionError::WeakAmendment
        );
        assert_eq!(
            bad(|c| c.notice_ms = MAX_PERIOD_MS + 1),
            ConstitutionError::PeriodTooLong { field: "notice_ms" }
        );
        assert_eq!(
            bad(|c| c.appeal_levels = 0),
            ConstitutionError::BadAppealLevels
        );
        assert_eq!(
            bad(|c| c.pre_approval_reviewers = 17),
            ConstitutionError::BadReviewerCount
        );
    }

    #[test]
    fn thresholds_need_both_quorum_and_approval() {
        let t = Threshold {
            quorum_percent: 50,
            approve_percent: 60,
        };
        assert!(t.met_by(tally(10, 3, 2)));
        assert!(!t.met_by(tally(10, 3, 1)), "turnout 40% is under quorum");
        assert!(!t.met_by(tally(10, 5, 5)), "50% approval is under 60%");
        assert!(!t.met_by(tally(0, 0, 0)), "nobody eligible");
        assert!(!t.met_by(tally(3, 3, 3)), "more votes than voters");
        assert!(t.met_by(tally(u64::MAX, u64::MAX, 0)), "no overflow");
    }

    #[test]
    fn invariants_and_host_powers_are_refused_before_any_vote() {
        let c = Charter::default();
        let unanimous = tally(10, 10, 0);
        for power in [Power::Attribution, Power::WidenDisclosed, Power::RewriteLog] {
            assert_eq!(
                ratify(&c, &proposal(power), unanimous, LATER),
                Ok(Outcome::Forbidden)
            );
        }
        for power in [Power::ServerCeiling, Power::ServingPolicy, Power::RunWorld] {
            assert_eq!(
                ratify(&c, &proposal(power), unanimous, LATER),
                Ok(Outcome::HostOnly)
            );
        }
    }

    #[test]
    fn a_passed_vote_on_a_reserved_power_only_reaches_the_admin() {
        let c = Charter::default();
        for power in [
            Power::InstallProgram,
            Power::SetCeiling,
            Power::MintOperators,
            Power::RevokeParticipant,
            Power::ResourceEnvelope,
        ] {
            assert_eq!(
                ratify(&c, &proposal(power), tally(10, 10, 0), LATER),
                Ok(Outcome::AwaitsAdmin)
            );
        }
    }

    #[test]
    fn delegated_powers_take_effect_through_the_vote_alone() {
        let c = Charter::default();
        let p = proposal(Power::ContentRules);
        assert_eq!(
            ratify(&c, &p, tally(10, 2, 1), LATER),
            Ok(Outcome::Effective {
                effective_at_ms: LATER
            })
        );
        assert_eq!(
            ratify(&c, &p, tally(10, 1, 1), LATER),
            Ok(Outcome::NotPassed)
        );
        assert_eq!(
            ratify(&c, &p, tally(10, 2, 1), DAY_MS),
            Ok(Outcome::NoticePending {
                until_ms: 3 * DAY_MS
            })
        );
    }

    #[test]
    fn amendments_use_the_stricter_threshold_and_the_old_delay() {
        let c = Charter::default();
        let next = Charter {
            amendment_delay_ms: 0,
            pre_approval: true,
            ..Charter::default()
        };
        let p = Proposal {
            power: Power::AmendCharter,
            opened_at_ms: 0,
            amended: Some(next),
        };
        assert_eq!(
            ratify(&c, &p, tally(10, 3, 2), LATER),
            Ok(Outcome::NotPassed),
            "a simple majority is not enough"
        );
        assert_eq!(
            ratify(&c, &p, tally(10, 5, 2), LATER),
            Ok(Outcome::Effective {
                effective_at_ms: LATER + 7 * DAY_MS
            }),
            "the delay in force applies, not the new zero"
        );
    }

    #[test]
    fn an_amendment_must_carry_a_valid_charter_and_nothing_else_may() {
        let c = Charter::default();
        let bad = Charter {
            appeal_levels: 9,
            ..Charter::default()
        };
        let amend = |amended| Proposal {
            power: Power::AmendCharter,
            opened_at_ms: 0,
            amended,
        };
        assert_eq!(
            ratify(&c, &amend(Some(bad)), tally(10, 10, 0), LATER),
            Err(ConstitutionError::BadAppealLevels)
        );
        assert_eq!(
            ratify(&c, &amend(None), tally(10, 10, 0), LATER),
            Err(ConstitutionError::AmendmentMismatch)
        );
        let smuggled = Proposal {
            power: Power::ContentRules,
            opened_at_ms: 0,
            amended: Some(Charter::default()),
        };
        assert_eq!(
            ratify(&c, &smuggled, tally(10, 10, 0), LATER),
            Err(ConstitutionError::AmendmentMismatch)
        );
    }

    #[test]
    fn charters_round_trip_and_refuse_unknown_fields() {
        let c = Charter::default();
        let text = serde_json::to_string(&c).unwrap();
        assert_eq!(serde_json::from_str::<Charter>(&text).unwrap(), c);
        let extra = text.replacen('{', r#"{"admin_free":true,"#, 1);
        assert!(serde_json::from_str::<Charter>(&extra).is_err());
        assert_eq!(
            serde_json::to_string(&Power::AmendCharter).unwrap(),
            r#""amend_charter""#
        );
    }

    #[test]
    fn an_out_of_range_charter_in_force_never_ratifies() {
        let charter = Charter {
            ordinary: Threshold {
                quorum_percent: 0,
                approve_percent: 51,
            },
            ..Charter::default()
        };
        let proposal = Proposal {
            power: Power::ContentRules,
            opened_at_ms: 0,
            amended: None,
        };
        assert_eq!(
            ratify(&charter, &proposal, tally(10, 0, 0), LATER),
            Err(ConstitutionError::BadThreshold { field: "ordinary" })
        );
    }

    /// Reference oracle for `Threshold::met_by`, written as exact rational
    /// comparisons rather than the scaled integer form.
    fn reference_met(t: Threshold, eligible: u64, approve: u64, reject: u64) -> bool {
        let cast = u128::from(approve) + u128::from(reject);
        let eligible = u128::from(eligible);
        if eligible == 0 || cast > eligible {
            return false;
        }
        let turnout_ok = cast * 100 >= eligible * u128::from(t.quorum_percent);
        let share_ok = if cast == 0 {
            t.approve_percent == 0
        } else {
            u128::from(approve) * 100 >= cast * u128::from(t.approve_percent)
        };
        turnout_ok && share_ok
    }

    fn any_valid_threshold() -> impl Strategy<Value = Threshold> {
        (1u8..=100, 51u8..=100).prop_map(|(quorum_percent, approve_percent)| Threshold {
            quorum_percent,
            approve_percent,
        })
    }

    fn any_tally() -> impl Strategy<Value = Tally> {
        (0u64..=1_000)
            .prop_flat_map(|eligible| (Just(eligible), 0..=eligible))
            .prop_flat_map(|(eligible, cast)| (Just(eligible), Just(cast), 0..=cast))
            .prop_map(|(eligible, cast, approve)| tally(eligible, approve, cast - approve))
    }

    proptest! {
        #[test]
        fn met_by_matches_the_reference(t in any_valid_threshold(), v in any_tally()) {
            prop_assert_eq!(t.met_by(v), reference_met(t, v.eligible, v.approve, v.reject));
        }

        #[test]
        fn a_stricter_threshold_never_passes_what_a_weaker_one_refuses(
            weak in any_valid_threshold(),
            strict in any_valid_threshold(),
            v in any_tally(),
        ) {
            prop_assume!(strict.at_least(weak));
            prop_assert!(!strict.met_by(v) || weak.met_by(v));
        }

        #[test]
        fn a_valid_amendment_threshold_never_passes_what_ordinary_refuses(
            ordinary in any_valid_threshold(),
            amendment in any_valid_threshold(),
            v in any_tally(),
        ) {
            let charter = Charter { ordinary, amendment, ..Charter::default() };
            prop_assume!(charter.validate().is_ok());
            prop_assert!(!amendment.met_by(v) || ordinary.met_by(v));
        }
    }
}
