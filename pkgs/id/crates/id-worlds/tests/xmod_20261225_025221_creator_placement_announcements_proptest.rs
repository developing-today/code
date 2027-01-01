//! Property-based tests for `creator_placement` and `creator_announcements`
//! (`Refs #20785`).
//!
//! Covers pure featured-placement signal invariants (review-state independence,
//! permutation invariance, recency/transparency bounds, deterministic
//! discrepancy reporting) and scheduled announcement lifecycle invariants
//! (content-addressed IDs, idempotent scheduling, late-firing classification,
//! delivery retry transitions, and cancel guards).

use std::collections::BTreeSet;

use id_worlds::creator_announcements::{
    Announcement, AnnouncementDelivery, AnnouncementError, AnnouncementLog, AnnouncementState,
    AnnouncementSubject, EvaluationOutcome, NoDelivery, ON_TIME_GRACE_MS, PublishedSubjects,
};
use id_worlds::creator_placement::{
    CONTINUITY_WINDOW_DAYS, DAY_MS, ListingFacts, PlacementSignals, RECENCY_FRESH_DAYS,
    RECENCY_RECENT_DAYS, Recency, SignalKind, compute_signals, publication_continuity,
    transparency_completeness, update_recency, verify_served,
};
use id_worlds::program_bundle::ProgramIdentity;
use proptest::prelude::*;

#[derive(Debug, Default)]
struct StaticSubjects {
    worlds: BTreeSet<String>,
}

impl StaticSubjects {
    fn with_world(world_id: &str) -> Self {
        let mut worlds = BTreeSet::new();
        worlds.insert(world_id.to_owned());
        Self { worlds }
    }
}

impl PublishedSubjects for StaticSubjects {
    fn is_published(&self, subject: &AnnouncementSubject) -> bool {
        self.worlds.contains(subject.world_id())
    }
}

#[derive(Debug, Default)]
struct AcceptAllDelivery {
    delivered_ids: Vec<String>,
}

impl AnnouncementDelivery for AcceptAllDelivery {
    fn deliver(&mut self, id: &str, _announcement: &Announcement) -> Result<(), String> {
        self.delivered_ids.push(id.to_owned());
        Ok(())
    }
}

fn sample_identity(version: u64) -> ProgramIdentity {
    ProgramIdentity {
        author: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_owned(),
        name: "world-app".to_owned(),
        version,
        content_hash: "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210".to_owned(),
    }
}

proptest! {
    #[test]
    fn placement_signals_independent_of_under_review_and_publication_order(
        now_days in 40_u64..400_u64,
        first_listed_days in 0_u64..400_u64,
        pub_days in prop::collection::vec(0_u64..420_u64, 0..16),
        world_ids in prop::collection::vec("[a-z]{1,6}", 0..8),
        logged_ids in prop::collection::vec("[a-z]{1,6}", 0..8),
        under_review in any::<bool>(),
    ) {
        let now_ms = now_days.saturating_mul(DAY_MS);
        let pub_times: Vec<u64> = pub_days.iter().map(|&d| d.saturating_mul(DAY_MS)).collect();
        let mut reversed_times = pub_times.clone();
        reversed_times.reverse();

        let facts_a = ListingFacts {
            identity: sample_identity(1),
            first_listed_at_ms: first_listed_days.saturating_mul(DAY_MS),
            publication_times_ms: pub_times,
            worlds: world_ids.clone(),
            transparency_worlds: logged_ids.clone(),
            under_review,
        };
        let facts_b = ListingFacts {
            publication_times_ms: reversed_times,
            under_review: !under_review,
            ..facts_a.clone()
        };

        let signals_a = compute_signals(&facts_a, now_ms);
        let signals_b = compute_signals(&facts_b, now_ms);

        prop_assert_eq!(signals_a, signals_b);
        prop_assert_eq!(signals_a.continuity.window_days, CONTINUITY_WINDOW_DAYS);
        prop_assert_eq!(verify_served(&signals_a, &facts_a, now_ms), Ok(()));
    }

    #[test]
    fn placement_recency_and_transparency_boundaries(
        now_days in 100_u64..500_u64,
        age_days_opt in prop::option::of(0_u64..90_u64),
        future_offset_days in 1_u64..30_u64,
        worlds in prop::collection::vec("[a-z]{1,5}", 0..10),
        logged in prop::collection::vec("[a-z]{1,5}", 0..10),
    ) {
        let now_ms = now_days.saturating_mul(DAY_MS);
        let pub_times = match age_days_opt {
            Some(age) => vec![now_ms.saturating_sub(age.saturating_mul(DAY_MS))],
            None => Vec::new(),
        };
        let facts = ListingFacts {
            identity: sample_identity(2),
            first_listed_at_ms: 0,
            publication_times_ms: pub_times,
            worlds: worlds.clone(),
            transparency_worlds: logged,
            under_review: false,
        };

        let rec = update_recency(&facts, now_ms);
        match age_days_opt {
            None => {
                prop_assert_eq!(rec.age_days, None);
                prop_assert_eq!(rec.recency, Recency::Stale);
            }
            Some(age) => {
                prop_assert_eq!(rec.age_days, Some(age));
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

        // Future publication timestamp saturates age to 0 days (Fresh).
        let future_facts = ListingFacts {
            publication_times_ms: vec![now_ms.saturating_add(future_offset_days.saturating_mul(DAY_MS))],
            ..facts.clone()
        };
        let future_rec = update_recency(&future_facts, now_ms);
        prop_assert_eq!(future_rec.age_days, Some(0));
        prop_assert_eq!(future_rec.recency, Recency::Fresh);

        // Transparency completeness bounds and vacuous completeness for empty worlds.
        let trans = transparency_completeness(&facts);
        prop_assert_eq!(trans.worlds, u64::try_from(worlds.len()).unwrap_or(u64::MAX));
        prop_assert!(trans.logged_worlds <= trans.worlds);
        prop_assert_eq!(trans.complete, trans.logged_worlds == trans.worlds);
        if worlds.is_empty() {
            prop_assert!(trans.complete);
        }
    }

    #[test]
    fn placement_verify_served_reports_mismatched_signals_in_definition_order(
        flip_continuity in any::<bool>(),
        flip_recency in any::<bool>(),
        flip_transparency in any::<bool>(),
    ) {
        prop_assume!(flip_continuity || flip_recency || flip_transparency);

        let now_ms = 60_u64.saturating_mul(DAY_MS);
        let facts = ListingFacts {
            identity: sample_identity(3),
            first_listed_at_ms: 0,
            publication_times_ms: vec![now_ms.saturating_sub(2_u64.saturating_mul(DAY_MS))],
            worlds: vec!["w1".to_owned()],
            transparency_worlds: vec!["w1".to_owned()],
            under_review: false,
        };
        let recomputed = compute_signals(&facts, now_ms);
        let mut served: PlacementSignals = recomputed;
        let mut expected = Vec::new();

        if flip_continuity {
            served.continuity.continuous = !served.continuity.continuous;
            expected.push(SignalKind::Continuity);
        }
        if flip_recency {
            served.update_recency.recency = match served.update_recency.recency {
                Recency::Fresh => Recency::Stale,
                Recency::Recent | Recency::Stale => Recency::Fresh,
            };
            expected.push(SignalKind::UpdateRecency);
        }
        if flip_transparency {
            served.transparency.complete = !served.transparency.complete;
            expected.push(SignalKind::Transparency);
        }

        let err = match verify_served(&served, &facts, now_ms) {
            Ok(()) => return Err(TestCaseError::fail("expected discrepancy")),
            Err(d) => d,
        };
        prop_assert_eq!(err.identity, facts.identity.clone());
        prop_assert_eq!(err.mismatched, expected);
        prop_assert_eq!(err.served, served);
        prop_assert_eq!(err.recomputed, recomputed);
        prop_assert_eq!(publication_continuity(&facts, now_ms), recomputed.continuity);
    }

    #[test]
    fn announcement_schedule_idempotent_and_late_delivery_lifecycle(
        world_id in "[a-z0-9-]{1,16}",
        message in "[A-Za-z0-9 .,!?]{1,64}",
        scheduled_at_ms in 1_000_u64..1_000_000_u64,
        lead_ms in 1_u64..100_000_u64,
        late_delta_ms in 0_u64..(ON_TIME_GRACE_MS.saturating_mul(3)),
    ) {
        let due_at_ms = scheduled_at_ms.saturating_add(lead_ms);
        let subjects = StaticSubjects::with_world(&world_id);
        let subject = AnnouncementSubject::World { world_id };

        let mut log = AnnouncementLog::new();
        // All-space notices fail validation before publication or delivery.
        let blank = " ".repeat(message.len());
        let rejected = log.schedule(
            subject.clone(),
            &blank,
            due_at_ms,
            &subjects,
            scheduled_at_ms,
            None,
        );
        prop_assert!(matches!(
            rejected,
            Err(AnnouncementError::Malformed(reason)) if reason == "the notice text is empty"
        ));
        prop_assert!(log.is_empty());
        prop_assert!(log.lines().is_empty());
        let message = if message.trim().is_empty() { "notice".to_owned() } else { message };

        let id_first = match log.schedule(
            subject.clone(),
            &message,
            due_at_ms,
            &subjects,
            scheduled_at_ms,
            None,
        ) {
            Ok(id) => id,
            Err(err) => return Err(TestCaseError::fail(format!("first schedule failed: {err}"))),
        };
        let id_second = match log.schedule(
            subject,
            &message,
            due_at_ms,
            &subjects,
            scheduled_at_ms,
            None,
        ) {
            Ok(id) => id,
            Err(err) => return Err(TestCaseError::fail(format!("second schedule failed: {err}"))),
        };

        prop_assert_eq!(&id_first, &id_second);
        prop_assert_eq!(log.len(), 1);
        prop_assert_eq!(log.lines().len(), 1);

        // Evaluating before due_at_ms leaves announcement scheduled.
        let mut no_delivery = NoDelivery;
        let early_outcomes = match log.evaluate(
            due_at_ms.saturating_sub(1),
            &subjects,
            &mut no_delivery,
            None,
        ) {
            Ok(outcomes) => outcomes,
            Err(err) => return Err(TestCaseError::fail(format!("early evaluate failed: {err}"))),
        };
        prop_assert!(early_outcomes.is_empty());
        let entry_before = match log.get(&id_first) {
            Some(entry) => entry,
            None => return Err(TestCaseError::fail("missing scheduled entry")),
        };
        prop_assert_eq!(&entry_before.state, &AnnouncementState::Scheduled);

        // Evaluating at due_at_ms + late_delta_ms with NoDelivery fires as pending.
        let fire_at_ms = due_at_ms.saturating_add(late_delta_ms);
        let fire_outcomes = match log.evaluate(fire_at_ms, &subjects, &mut no_delivery, None) {
            Ok(outcomes) => outcomes,
            Err(err) => return Err(TestCaseError::fail(format!("fire evaluate failed: {err}"))),
        };
        prop_assert_eq!(fire_outcomes.len(), 1);
        match &fire_outcomes[0] {
            EvaluationOutcome::FiredDeliveryPending { id, late_by_ms, .. } => {
                prop_assert_eq!(id, &id_first);
                prop_assert_eq!(*late_by_ms, late_delta_ms);
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected FiredDeliveryPending, got {other:?}"
                )));
            }
        }
        let entry_pending = match log.get(&id_first) {
            Some(entry) => entry,
            None => return Err(TestCaseError::fail("missing pending entry")),
        };
        prop_assert_eq!(entry_pending.state.is_late(), late_delta_ms > ON_TIME_GRACE_MS);

        // Cancelling a fired announcement must fail with NotScheduled.
        let cancel_res = log.cancel(&id_first, fire_at_ms, None);
        prop_assert!(matches!(cancel_res, Err(AnnouncementError::NotScheduled { .. })), "assertion failed");

        // Re-evaluating with an accepting delivery channel delivers the pending notice.
        let mut accepting = AcceptAllDelivery::default();
        let deliver_outcomes = match log.evaluate(
            fire_at_ms.saturating_add(1),
            &subjects,
            &mut accepting,
            None,
        ) {
            Ok(outcomes) => outcomes,
            Err(err) => return Err(TestCaseError::fail(format!("deliver evaluate failed: {err}"))),
        };
        prop_assert_eq!(
            deliver_outcomes,
            vec![EvaluationOutcome::Delivered { id: id_first.clone() }]
        );
        prop_assert_eq!(accepting.delivered_ids, vec![id_first]);
    }
}
