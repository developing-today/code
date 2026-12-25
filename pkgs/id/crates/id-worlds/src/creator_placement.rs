//! Featured-placement signals and the recompute tool (#16617).
//!
//! Slice 3 of the creator tooling & insight v4 breakdown (design
//! `doc/2026-11-28T23-46-00Z_design_id6311_creator_ecosystem_v4_outline.md`,
//! sections 2 and 4 questions 1, 4 and 5; parent #6311, Phase 14 plan
//! #6312). Three signals, each a documented deterministic function over
//! public registry facts (#6277) — the facts a serving operator
//! publishes about a listing, which anyone may read:
//!
//! - **Publication continuity**: the listing's channel has been listed
//!   and publishing without a long gap over a stated window.
//! - **Update recency**: how long since the channel's newest version
//!   was published.
//! - **Transparency completeness**: the operator's v3 transparency log
//!   is published for every world the listing names.
//!
//! # The recompute tool is this module's front door
//!
//! [`compute_signals`] is a pure function: same facts, same answer,
//! whoever runs it — the serving operator, the author, or any third
//! party checking the operator's work (design section 4, question 4).
//! [`verify_served`] recomputes a listing's signals and compares them
//! with the ones being served; a mismatch comes back as a
//! [`Discrepancy`] naming each signal that differs, ready to file
//! against the serving operator's queue. There is no other way to
//! obtain a signal set: nothing here reads a clock, a network, or any
//! data beyond the facts it is handed, so a served signal that this
//! function cannot reproduce is wrong by construction.
//!
//! # The lines the design draws
//!
//! - No paid placement and no payment input exists in the facts, so no
//!   signal can be bought.
//! - No global ranking: signals are per-listing facts. Nothing here
//!   compares two listings or orders them.
//! - No signal from non-public data: every input is a published fact.
//! - No coupling to review state (section 4, question 5): a listing
//!   under v3 review keeps its signals. [`ListingFacts::under_review`]
//!   is carried in the facts so a caller can see the state, and the
//!   signal functions deliberately never read it.

use serde::{Deserialize, Serialize};

use crate::program_bundle::ProgramIdentity;

/// Milliseconds in one day. All signal windows are stated in whole
/// days so a recompute never depends on sub-day clock agreement.
pub const DAY_MS: u64 = 24 * 60 * 60 * 1000;

/// The stated window publication continuity is judged over.
pub const CONTINUITY_WINDOW_DAYS: u64 = 28;

/// The longest silence between two publications, in days, that still
/// counts as continuous publication inside the window.
pub const CONTINUITY_MAX_GAP_DAYS: u64 = 7;

/// A channel published within this many days is `Fresh`.
pub const RECENCY_FRESH_DAYS: u64 = 7;

/// A channel published within this many days is at least `Recent`.
pub const RECENCY_RECENT_DAYS: u64 = 30;

/// The public facts about one listing that the signals are computed
/// from. Every field is a fact the serving operator publishes (or the
/// author can read from the registry and the operator's v3 log), so
/// anyone can assemble the same input and recompute.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListingFacts {
    /// The listed program version (D1 identity). The signals describe
    /// its channel — the author's program name — because continuity
    /// and recency are properties of the channel's publication
    /// history, not of one version.
    pub identity: ProgramIdentity,
    /// When the channel was first listed, Unix milliseconds.
    pub first_listed_at_ms: u64,
    /// Every publication time of the channel, Unix milliseconds,
    /// ascending. The last entry is the newest version's publication.
    pub publication_times_ms: Vec<u64>,
    /// The worlds the listing names for this program (the worlds its
    /// operator hosts it in), as published.
    pub worlds: Vec<String>,
    /// The worlds the operator's published v3 transparency log covers.
    pub transparency_worlds: Vec<String>,
    /// Whether the listing is currently under v3 review. Carried for
    /// the caller's information; the signals never read it (no
    /// coupling, design section 4 question 5).
    pub under_review: bool,
}

/// Publication continuity over the stated window: whether the channel
/// was listed before the window opened and published at least once in
/// every [`CONTINUITY_MAX_GAP_DAYS`]-day stretch of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Continuity {
    /// The window the judgement covers, in days.
    pub window_days: u64,
    /// The channel was first listed at or before the window opened.
    pub listed_before_window: bool,
    /// The longest gap between successive publications inside the
    /// window, in whole days (window edges count as boundaries: the
    /// stretches from the window's opening to its first publication
    /// and from its last publication to `now` are gaps too).
    pub longest_gap_days: u64,
    /// Listed before the window and no gap longer than
    /// [`CONTINUITY_MAX_GAP_DAYS`].
    pub continuous: bool,
}

/// How recent the channel's newest publication is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Recency {
    /// Published within [`RECENCY_FRESH_DAYS`] days.
    Fresh,
    /// Published within [`RECENCY_RECENT_DAYS`] days.
    Recent,
    /// Not published within [`RECENCY_RECENT_DAYS`] days, or never.
    Stale,
}

/// Update recency: the newest publication's age and its class.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateRecency {
    /// Whole days from the newest publication to `now`; `None` when
    /// the channel has never published.
    pub age_days: Option<u64>,
    /// The age's class.
    pub recency: Recency,
}

/// Transparency completeness: how many of the listing's worlds the
/// operator's published v3 transparency log covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransparencyCompleteness {
    /// Worlds the listing names.
    pub worlds: u64,
    /// Of those, the worlds the published log covers.
    pub logged_worlds: u64,
    /// Every named world is covered. A listing naming no worlds is
    /// complete vacuously: there is nothing the log could omit.
    pub complete: bool,
}

/// One listing's featured-placement signals. Per-listing facts only —
/// never an ordering over listings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlacementSignals {
    /// Publication continuity over the stated window.
    pub continuity: Continuity,
    /// Update recency of the newest publication.
    pub update_recency: UpdateRecency,
    /// Transparency completeness for the listing's worlds.
    pub transparency: TransparencyCompleteness,
}

/// Whole days from `then_ms` to `now_ms`; a `then` in the future is
/// zero days old, never negative.
fn age_days(now_ms: u64, then_ms: u64) -> u64 {
    now_ms.saturating_sub(then_ms) / DAY_MS
}

/// Publication continuity, as defined on [`Continuity`]. Pure: the
/// same facts and `now` always give the same answer.
#[must_use]
pub fn publication_continuity(facts: &ListingFacts, now_ms: u64) -> Continuity {
    let window_start = now_ms.saturating_sub(CONTINUITY_WINDOW_DAYS * DAY_MS);
    let listed_before_window = facts.first_listed_at_ms <= window_start;
    // The stretches to measure: window opening → first publication in
    // the window → … → last publication in the window → now. Sort the
    // in-window timestamps so continuity is permutation-invariant even if
    // callers supply unsorted publication histories.
    let mut in_window: Vec<u64> = facts
        .publication_times_ms
        .iter()
        .copied()
        .filter(|&published_at| published_at >= window_start && published_at <= now_ms)
        .collect();
    in_window.sort_unstable();
    let mut longest_gap_days = 0_u64;
    let mut stretch_start = window_start;
    for published_at in in_window {
        longest_gap_days = longest_gap_days.max(age_days(published_at, stretch_start));
        stretch_start = published_at;
    }
    longest_gap_days = longest_gap_days.max(age_days(now_ms, stretch_start));
    Continuity {
        window_days: CONTINUITY_WINDOW_DAYS,
        listed_before_window,
        longest_gap_days,
        continuous: listed_before_window && longest_gap_days <= CONTINUITY_MAX_GAP_DAYS,
    }
}

/// Update recency, as defined on [`UpdateRecency`]. Pure.
#[must_use]
pub fn update_recency(facts: &ListingFacts, now_ms: u64) -> UpdateRecency {
    let Some(&newest) = facts.publication_times_ms.iter().max() else {
        return UpdateRecency {
            age_days: None,
            recency: Recency::Stale,
        };
    };
    let age = age_days(now_ms, newest);
    UpdateRecency {
        age_days: Some(age),
        recency: if age <= RECENCY_FRESH_DAYS {
            Recency::Fresh
        } else if age <= RECENCY_RECENT_DAYS {
            Recency::Recent
        } else {
            Recency::Stale
        },
    }
}

/// Transparency completeness, as defined on
/// [`TransparencyCompleteness`]. Pure.
#[must_use]
pub fn transparency_completeness(facts: &ListingFacts) -> TransparencyCompleteness {
    let worlds = u64::try_from(facts.worlds.len()).unwrap_or(u64::MAX);
    let logged = u64::try_from(
        facts
            .worlds
            .iter()
            .filter(|world| facts.transparency_worlds.contains(world))
            .count(),
    )
    .unwrap_or(u64::MAX);
    TransparencyCompleteness {
        worlds,
        logged_worlds: logged,
        complete: logged == worlds,
    }
}

/// All three signals for one listing. This is the recompute tool:
/// anyone holding the public facts and the current time reproduces
/// exactly the signals a serving operator may show.
#[must_use]
pub fn compute_signals(facts: &ListingFacts, now_ms: u64) -> PlacementSignals {
    PlacementSignals {
        continuity: publication_continuity(facts, now_ms),
        update_recency: update_recency(facts, now_ms),
        transparency: transparency_completeness(facts),
    }
}

/// Which signal a served value disagrees on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignalKind {
    /// Publication continuity.
    Continuity,
    /// Update recency.
    UpdateRecency,
    /// Transparency completeness.
    Transparency,
}

/// A served signal set that does not reproduce from the public facts:
/// the discrepancy an author files against the serving operator's
/// queue (design section 4, question 4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Discrepancy {
    /// The listing whose served signals are wrong.
    pub identity: ProgramIdentity,
    /// The signals that differ, in definition order.
    pub mismatched: Vec<SignalKind>,
    /// The signals as served.
    pub served: PlacementSignals,
    /// The signals as recomputed from the public facts.
    pub recomputed: PlacementSignals,
}

/// Recompute a listing's signals and compare them with the served
/// ones. `Ok(())` when the served set is exactly reproducible; the
/// [`Discrepancy`] otherwise.
///
/// # Errors
///
/// Returns [`Discrepancy`] naming every signal whose served value does
/// not match the deterministic recomputation from `facts` at `now_ms`.
pub fn verify_served(
    served: &PlacementSignals,
    facts: &ListingFacts,
    now_ms: u64,
) -> Result<(), Discrepancy> {
    let recomputed = compute_signals(facts, now_ms);
    if *served == recomputed {
        return Ok(());
    }
    let mut mismatched = Vec::new();
    if served.continuity != recomputed.continuity {
        mismatched.push(SignalKind::Continuity);
    }
    if served.update_recency != recomputed.update_recency {
        mismatched.push(SignalKind::UpdateRecency);
    }
    if served.transparency != recomputed.transparency {
        mismatched.push(SignalKind::Transparency);
    }
    Err(Discrepancy {
        identity: facts.identity.clone(),
        mismatched,
        served: *served,
        recomputed,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    const NOW: u64 = 1_795_000_000_000;

    fn days(n: u64) -> u64 {
        n * DAY_MS
    }

    /// The hand-computed fixture (the named oracle for the signal
    /// tests): a channel first listed 60 days ago, publishing at 60,
    /// 53, 46, 39, 32, 25, 18, 11 and 4 days before `NOW` — a steady
    /// 7-day cadence — naming two worlds, both covered by the
    /// operator's transparency log.
    ///
    /// By hand, at `NOW`: the 28-day continuity window opens 28 days
    /// ago; the channel was listed before it; publications inside the
    /// window fall at 25, 18, 11 and 4 days ago, so the stretches are
    /// 3 (opening → 25d), 7, 7, 7 and 4 (4d → now) days — longest gap
    /// 7, continuous. The newest publication is 4 days old: Fresh.
    /// Transparency: 2 of 2 worlds logged: complete.
    fn fixture() -> ListingFacts {
        ListingFacts {
            identity: ProgramIdentity {
                author: "aa".repeat(32),
                name: "quiz".to_owned(),
                version: 9,
                content_hash: "bb".repeat(32),
            },
            first_listed_at_ms: NOW - days(60),
            publication_times_ms: [60, 53, 46, 39, 32, 25, 18, 11, 4]
                .iter()
                .map(|&d| NOW - days(d))
                .collect(),
            worlds: vec!["quiz-hall".to_owned(), "chat-den".to_owned()],
            transparency_worlds: vec!["quiz-hall".to_owned(), "chat-den".to_owned()],
            under_review: false,
        }
    }

    #[test]
    fn signals_match_the_hand_computed_fixture() {
        // Oracle: the fixture counted by hand in its doc comment.
        let signals = compute_signals(&fixture(), NOW);
        assert_eq!(
            signals.continuity,
            Continuity {
                window_days: 28,
                listed_before_window: true,
                longest_gap_days: 7,
                continuous: true,
            }
        );
        assert_eq!(
            signals.update_recency,
            UpdateRecency {
                age_days: Some(4),
                recency: Recency::Fresh,
            }
        );
        assert_eq!(
            signals.transparency,
            TransparencyCompleteness {
                worlds: 2,
                logged_worlds: 2,
                complete: true,
            }
        );
    }

    #[test]
    fn a_gap_longer_than_the_max_breaks_continuity() {
        // Same channel, but silent from 25 days ago until 4 days ago:
        // one 21-day stretch inside the window.
        let mut facts = fixture();
        facts.publication_times_ms = [60, 53, 46, 39, 32, 25, 4]
            .iter()
            .map(|&d| NOW - days(d))
            .collect();
        let continuity = publication_continuity(&facts, NOW);
        assert!(continuity.listed_before_window);
        assert_eq!(continuity.longest_gap_days, 21);
        assert!(!continuity.continuous);
    }

    #[test]
    fn a_channel_listed_inside_the_window_is_not_continuous() {
        // First listed 10 days ago: whatever it published since, it
        // was not listed and publishing across the whole window.
        let mut facts = fixture();
        facts.first_listed_at_ms = NOW - days(10);
        facts.publication_times_ms = vec![NOW - days(9), NOW - days(2)];
        let continuity = publication_continuity(&facts, NOW);
        assert!(!continuity.listed_before_window);
        assert!(!continuity.continuous);
    }

    #[test]
    fn recency_classes_follow_the_stated_day_bounds() {
        let mut facts = fixture();
        facts.publication_times_ms = vec![NOW - days(7)];
        assert_eq!(update_recency(&facts, NOW).recency, Recency::Fresh);
        facts.publication_times_ms = vec![NOW - days(8)];
        assert_eq!(update_recency(&facts, NOW).recency, Recency::Recent);
        facts.publication_times_ms = vec![NOW - days(30)];
        assert_eq!(update_recency(&facts, NOW).recency, Recency::Recent);
        facts.publication_times_ms = vec![NOW - days(31)];
        assert_eq!(update_recency(&facts, NOW).recency, Recency::Stale);
        facts.publication_times_ms = Vec::new();
        assert_eq!(
            update_recency(&facts, NOW),
            UpdateRecency {
                age_days: None,
                recency: Recency::Stale,
            }
        );
    }

    #[test]
    fn transparency_counts_only_the_listings_own_worlds() {
        let mut facts = fixture();
        // The log covers one of the listing's worlds, plus a world the
        // listing does not name — the extra coverage counts for
        // nothing here.
        facts.transparency_worlds = vec!["quiz-hall".to_owned(), "elsewhere".to_owned()];
        assert_eq!(
            transparency_completeness(&facts),
            TransparencyCompleteness {
                worlds: 2,
                logged_worlds: 1,
                complete: false,
            }
        );
        // A listing naming no worlds is complete vacuously.
        facts.worlds = Vec::new();
        assert_eq!(
            transparency_completeness(&facts),
            TransparencyCompleteness {
                worlds: 0,
                logged_worlds: 0,
                complete: true,
            }
        );
    }

    #[test]
    fn recompute_reproduces_a_served_listings_signals_exactly() {
        // Acceptance: the recompute tool reproduces a served listing's
        // signals exactly on fixtures. The served set here is the
        // hand-computed oracle from the fixture test, not this
        // module's own output, so the comparison is independent.
        let served = PlacementSignals {
            continuity: Continuity {
                window_days: 28,
                listed_before_window: true,
                longest_gap_days: 7,
                continuous: true,
            },
            update_recency: UpdateRecency {
                age_days: Some(4),
                recency: Recency::Fresh,
            },
            transparency: TransparencyCompleteness {
                worlds: 2,
                logged_worlds: 2,
                complete: true,
            },
        };
        assert_eq!(verify_served(&served, &fixture(), NOW), Ok(()));
    }

    #[test]
    fn a_served_signal_that_does_not_reproduce_is_a_named_discrepancy() {
        // The operator serves the listing as Fresh when its newest
        // publication is 40 days old: the discrepancy names update
        // recency, and only it.
        let mut facts = fixture();
        facts.publication_times_ms = vec![NOW - days(40)];
        let mut served = compute_signals(&facts, NOW);
        served.update_recency = UpdateRecency {
            age_days: Some(1),
            recency: Recency::Fresh,
        };
        let discrepancy = verify_served(&served, &facts, NOW).unwrap_err();
        assert_eq!(discrepancy.mismatched, vec![SignalKind::UpdateRecency]);
        assert_eq!(discrepancy.identity, facts.identity);
        assert_eq!(
            discrepancy.recomputed.update_recency.recency,
            Recency::Stale
        );
    }

    #[test]
    fn a_listing_under_review_keeps_its_signals() {
        // Acceptance (§4-Q5): no coupling — review state is not an
        // input, so the same facts with the flag set give byte-equal
        // signals.
        let mut reviewed = fixture();
        reviewed.under_review = true;
        assert_eq!(
            compute_signals(&reviewed, NOW),
            compute_signals(&fixture(), NOW)
        );
    }

    proptest! {
        #[test]
        fn prop_signals_are_deterministic_and_independent_of_under_review(
            first_listed_at_ms in any::<u64>(),
            mut pub_times in proptest::collection::vec(any::<u64>(), 0..24),
            worlds in proptest::collection::vec("[a-z0-9-]{1,12}", 0..10),
            transparency_worlds in proptest::collection::vec("[a-z0-9-]{1,12}", 0..10),
            now_ms in any::<u64>(),
        ) {
            pub_times.sort_unstable();
            let mut facts = fixture();
            facts.first_listed_at_ms = first_listed_at_ms;
            facts.publication_times_ms = pub_times;
            facts.worlds = worlds;
            facts.transparency_worlds = transparency_worlds;
            facts.under_review = false;

            let s_false = compute_signals(&facts, now_ms);
            facts.under_review = true;
            let s_true = compute_signals(&facts, now_ms);

            prop_assert_eq!(s_false, s_true);
            prop_assert_eq!(verify_served(&s_false, &facts, now_ms), Ok(()));

            let wire_facts = serde_json::to_string(&facts).unwrap();
            let round_facts: ListingFacts = serde_json::from_str(&wire_facts).unwrap();
            prop_assert_eq!(round_facts, facts);

            let wire_signals = serde_json::to_string(&s_false).unwrap();
            let round_signals: PlacementSignals = serde_json::from_str(&wire_signals).unwrap();
            prop_assert_eq!(round_signals, s_false);
        }

        #[test]
        fn prop_continuity_and_recency_respect_window_and_threshold_invariants(
            first_listed_at_ms in any::<u64>(),
            mut pub_times in proptest::collection::vec(any::<u64>(), 0..24),
            now_ms in any::<u64>(),
        ) {
            pub_times.sort_unstable();
            let mut facts = fixture();
            facts.first_listed_at_ms = first_listed_at_ms;
            facts.publication_times_ms = pub_times.clone();

            let cont = publication_continuity(&facts, now_ms);
            prop_assert_eq!(cont.window_days, CONTINUITY_WINDOW_DAYS);
            prop_assert!(cont.longest_gap_days <= CONTINUITY_WINDOW_DAYS);
            prop_assert_eq!(
                cont.continuous,
                cont.listed_before_window && cont.longest_gap_days <= CONTINUITY_MAX_GAP_DAYS
            );

            let rec = update_recency(&facts, now_ms);
            match rec.age_days {
                None => {
                    prop_assert!(pub_times.is_empty());
                    prop_assert_eq!(rec.recency, Recency::Stale);
                }
                Some(age) => {
                    prop_assert!(!pub_times.is_empty());
                    let expected = if age <= RECENCY_FRESH_DAYS {
                        Recency::Fresh
                    } else if age <= RECENCY_RECENT_DAYS {
                        Recency::Recent
                    } else {
                        Recency::Stale
                    };
                    prop_assert_eq!(rec.recency, expected);
                }
            }
        }

        #[test]
        fn prop_transparency_bounds_and_extra_logged_worlds_invariance(
            worlds in proptest::collection::vec("[a-z]{1,8}", 0..12),
            transparency_worlds in proptest::collection::vec("[a-z]{1,8}", 0..12),
            extra_worlds in proptest::collection::vec("[0-9]{1,8}", 0..8),
        ) {
            let mut facts = fixture();
            facts.worlds = worlds;
            facts.transparency_worlds = transparency_worlds;

            let tc = transparency_completeness(&facts);
            prop_assert!(tc.logged_worlds <= tc.worlds);
            prop_assert_eq!(tc.complete, tc.logged_worlds == tc.worlds);

            facts.transparency_worlds.extend(extra_worlds);
            prop_assert_eq!(transparency_completeness(&facts), tc);
        }

        #[test]
        fn prop_verify_served_reports_exact_mismatched_subset_in_order(
            flip_cont in any::<bool>(),
            flip_rec in any::<bool>(),
            flip_trans in any::<bool>(),
        ) {
            let facts = fixture();
            let exact = compute_signals(&facts, NOW);
            let mut served = exact;
            let mut expected = Vec::new();
            if flip_cont {
                served.continuity.continuous = !served.continuity.continuous;
                expected.push(SignalKind::Continuity);
            }
            if flip_rec {
                served.update_recency.recency = Recency::Stale;
                expected.push(SignalKind::UpdateRecency);
            }
            if flip_trans {
                served.transparency.complete = !served.transparency.complete;
                expected.push(SignalKind::Transparency);
            }

            let result = verify_served(&served, &facts, NOW);
            if expected.is_empty() {
                prop_assert_eq!(result, Ok(()));
            } else {
                let err = result.unwrap_err();
                prop_assert_eq!(&err.mismatched, &expected);
                prop_assert_eq!(&err.recomputed, &exact);
                prop_assert_eq!(&err.served, &served);
                let json = serde_json::to_string(&err).unwrap();
                let round: Discrepancy = serde_json::from_str(&json).unwrap();
                prop_assert_eq!(round, err);
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptest_invariants {
    use super::*;
    use proptest::prelude::*;

    fn world_name_strategy() -> impl Strategy<Value = String> {
        "[a-z][a-z0-9-]{0,10}"
    }

    fn facts_strategy() -> impl Strategy<Value = ListingFacts> {
        (
            any::<u64>(),
            prop::collection::vec(any::<u64>(), 0..=12),
            prop::collection::vec(world_name_strategy(), 0..=6),
            prop::collection::vec(world_name_strategy(), 0..=6),
            any::<bool>(),
        )
            .prop_map(
                |(
                    first_listed_at_ms,
                    publication_times_ms,
                    worlds,
                    transparency_worlds,
                    under_review,
                )| {
                    ListingFacts {
                        identity: ProgramIdentity {
                            author: "aa".repeat(32),
                            name: "quiz".to_owned(),
                            version: 1,
                            content_hash: "bb".repeat(32),
                        },
                        first_listed_at_ms,
                        publication_times_ms,
                        worlds,
                        transparency_worlds,
                        under_review,
                    }
                },
            )
    }

    proptest! {
        #[test]
        fn compute_signals_is_invariant_to_under_review_and_timestamp_order(
            facts in facts_strategy(),
            now_ms in any::<u64>(),
        ) {
            let base = compute_signals(&facts, now_ms);

            let mut flipped = facts.clone();
            flipped.under_review = !facts.under_review;
            prop_assert_eq!(compute_signals(&flipped, now_ms), base);

            let mut reversed = facts;
            reversed.publication_times_ms.reverse();
            prop_assert_eq!(compute_signals(&reversed, now_ms), base);
        }

        #[test]
        fn verify_served_accepts_recomputed_and_names_exact_mismatches(
            facts in facts_strategy(),
            now_ms in any::<u64>(),
            flip_cont in any::<bool>(),
            flip_rec in any::<bool>(),
            flip_trans in any::<bool>(),
        ) {
            let recomputed = compute_signals(&facts, now_ms);
            prop_assert_eq!(verify_served(&recomputed, &facts, now_ms), Ok(()));

            if !(flip_cont || flip_rec || flip_trans) {
                return Ok(());
            }

            let mut served = recomputed;
            let mut expected = Vec::new();
            if flip_cont {
                served.continuity.continuous = !served.continuity.continuous;
                expected.push(SignalKind::Continuity);
            }
            if flip_rec {
                served.update_recency.recency = match served.update_recency.recency {
                    Recency::Fresh => Recency::Stale,
                    Recency::Recent | Recency::Stale => Recency::Fresh,
                };
                expected.push(SignalKind::UpdateRecency);
            }
            if flip_trans {
                served.transparency.complete = !served.transparency.complete;
                expected.push(SignalKind::Transparency);
            }

            let discrepancy = verify_served(&served, &facts, now_ms).unwrap_err();
            prop_assert_eq!(discrepancy.mismatched, expected);
            prop_assert_eq!(discrepancy.served, served);
            prop_assert_eq!(discrepancy.recomputed, recomputed);
        }

        #[test]
        fn update_recency_thresholds_and_future_saturation(
            now_days in 100_u64..=10_000,
            age_days_val in 0_u64..=90,
        ) {
            let now_ms = now_days * DAY_MS;
            let mut facts = ListingFacts {
                identity: ProgramIdentity {
                    author: "aa".repeat(32),
                    name: "quiz".to_owned(),
                    version: 1,
                    content_hash: "bb".repeat(32),
                },
                first_listed_at_ms: 0,
                publication_times_ms: vec![now_ms - age_days_val * DAY_MS],
                worlds: Vec::new(),
                transparency_worlds: Vec::new(),
                under_review: false,
            };
            let rec = update_recency(&facts, now_ms);
            prop_assert_eq!(rec.age_days, Some(age_days_val));
            let expected_class = if age_days_val <= RECENCY_FRESH_DAYS {
                Recency::Fresh
            } else if age_days_val <= RECENCY_RECENT_DAYS {
                Recency::Recent
            } else {
                Recency::Stale
            };
            prop_assert_eq!(rec.recency, expected_class);

            // Future publication saturates to 0 days old (Fresh).
            facts.publication_times_ms = vec![now_ms.saturating_add(age_days_val * DAY_MS)];
            let future_rec = update_recency(&facts, now_ms);
            prop_assert_eq!(future_rec.age_days, Some(0));
            prop_assert_eq!(future_rec.recency, Recency::Fresh);
        }

        #[test]
        fn transparency_completeness_bounds_and_extra_world_invariance(
            mut facts in facts_strategy(),
            extra in world_name_strategy(),
        ) {
            let base = transparency_completeness(&facts);
            prop_assert!(base.logged_worlds <= base.worlds);
            prop_assert_eq!(base.complete, base.logged_worlds == base.worlds);

            if !facts.worlds.contains(&extra) {
                facts.transparency_worlds.push(extra);
                prop_assert_eq!(transparency_completeness(&facts), base);
            }
        }
    }
}
