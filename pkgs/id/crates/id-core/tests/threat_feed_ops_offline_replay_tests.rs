//! Defensive offline-replay integration tests for `id_core::threat_feed_ops`.
//!
//! Covers deterministic replay idempotency across `Issued::{Delta, Heartbeat, Snapshot}`,
//! multi-subscriber convergence, snapshot cadence preemption under continuous queued
//! changes, refused-delta queue preservation, liveness/staleness/retirement enforcement
//! transitions, revocation reporting, moderator report ordering, and conflict isolation.
//!
//! Refs #22850, #3447

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_core::threat_feed::{Action, Entry, FeedParams, Reason, Subject};
use id_core::threat_feed_ops::{
    CadencedPublisher, Concern, Issued, conflicts, feed_report, moderator_report,
};
use id_core::threat_feed_state::{
    Applied, Caps, FeedPublisher, FeedState, LocalAction, LocalLists, MAX_UNDO, Mode, Subscription,
    Update, decide,
};

const HOUR: u64 = 3_600;
const DAY: u64 = 24 * HOUR;
const T0: u64 = 1_800_000_000;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn test_params(name: &str) -> FeedParams {
    FeedParams {
        author: [0; 32],
        name: name.to_owned(),
        protocol: 1,
        cadence_seconds: HOUR,
        retire_after_seconds: 30 * DAY,
        default_ttl_seconds: 7 * DAY,
    }
}

fn make_entry(domain: &str, action: Action) -> Entry {
    Entry {
        subject: Subject::domain(domain).unwrap(),
        action,
        reason: Reason::Phishing,
        evidence: vec!["offline-replay:fixture".to_owned()],
        exact: false,
        listed_at: T0,
        expires_at: T0 + 7 * DAY,
    }
}

fn make_state(publisher: &FeedPublisher, seed: u8) -> FeedState {
    FeedState::subscribe(
        &publisher.genesis().unwrap(),
        signing_key(seed).verifying_key().to_bytes(),
        Caps::default(),
    )
    .unwrap()
}

fn make_subscription(
    publisher: &FeedPublisher,
    seed: u8,
    rank: u32,
    mode: Mode,
    locally_revoked: bool,
) -> Subscription {
    Subscription {
        feed: publisher.feed(),
        author_key: signing_key(seed).verifying_key().to_bytes(),
        actions: BTreeMap::from([
            (Action::Block, LocalAction::Block),
            (Action::Flag, LocalAction::Flag),
        ]),
        rank,
        mode,
        locally_revoked,
    }
}

fn apply_issued(state: &mut FeedState, issued: &Issued) -> Applied {
    match issued {
        Issued::Delta(head, delta) | Issued::Heartbeat(head, delta) => {
            state.apply(Update::Delta { head, delta }).unwrap()
        }
        Issued::Snapshot(head, snapshot) => {
            state.apply(Update::Snapshot { head, snapshot }).unwrap()
        }
    }
}

#[test]
fn offline_replay_duplicate_issued_updates_are_idempotent_across_delta_heartbeat_and_snapshot() {
    let mut publisher =
        CadencedPublisher::new(signing_key(11), test_params("replay-idem"), 3).unwrap();
    let entry_a = make_entry("alpha.replay.example", Action::Block);
    let entry_b = make_entry("beta.replay.example", Action::Flag);
    let entry_a_id = entry_a.id().unwrap();

    let u1 = publisher.tick(T0).unwrap().unwrap();
    assert!(matches!(u1, Issued::Heartbeat(..)));

    publisher.queue_add(entry_a);
    let u2 = publisher.tick(T0 + 10).unwrap().unwrap();
    assert!(matches!(u2, Issued::Delta(..)));

    publisher.queue_add(entry_b);
    publisher.queue_remove(entry_a_id);
    let u3 = publisher.tick(T0 + 20).unwrap().unwrap();
    assert!(matches!(u3, Issued::Delta(..)));

    let u4 = publisher.tick(T0 + 30).unwrap().unwrap();
    assert!(matches!(u4, Issued::Snapshot(..)));

    let mut state = make_state(publisher.publisher(), 11);
    assert_eq!(apply_issued(&mut state, &u1), Applied::Advanced(1));
    assert_eq!(apply_issued(&mut state, &u2), Applied::Advanced(2));
    assert_eq!(apply_issued(&mut state, &u3), Applied::Advanced(3));
    assert_eq!(apply_issued(&mut state, &u4), Applied::Advanced(4));

    let expected_hash = state.current_set_hash();
    assert_eq!(state.entries().count(), 1);

    // Replaying already-applied or snapshot-superseded artifacts must not alter state.
    assert!(matches!(
        apply_issued(&mut state, &u1),
        Applied::AlreadyApplied | Applied::Superseded
    ));
    assert!(matches!(
        apply_issued(&mut state, &u2),
        Applied::AlreadyApplied | Applied::Superseded
    ));
    assert!(matches!(
        apply_issued(&mut state, &u3),
        Applied::AlreadyApplied | Applied::Superseded
    ));
    assert_eq!(apply_issued(&mut state, &u4), Applied::AlreadyApplied);
    assert_eq!(state.current_set_hash(), expected_hash);
    assert_eq!(state.entries().count(), 1);
}

#[test]
fn offline_replay_two_subscribers_converge_to_identical_set_hash_and_clean_reports() {
    let mut publisher =
        CadencedPublisher::new(signing_key(12), test_params("converge"), 2).unwrap();
    let e1 = make_entry("one.converge.example", Action::Block);
    let e2 = make_entry("two.converge.example", Action::Flag);
    let e1_id = e1.id().unwrap();

    publisher.queue_add(e1);
    let i1 = publisher.tick(T0).unwrap().unwrap();
    publisher.queue_add(e2);
    let i2 = publisher.tick(T0 + 5).unwrap().unwrap();
    let i3 = publisher.tick(T0 + 10).unwrap().unwrap();
    assert!(matches!(i3, Issued::Snapshot(..)));
    publisher.queue_remove(e1_id);
    let i4 = publisher.tick(T0 + 15).unwrap().unwrap();
    assert!(matches!(i4, Issued::Delta(..)));

    let transcript = [i1, i2, i3, i4];
    let mut sub_a = make_state(publisher.publisher(), 12);
    let mut sub_b = make_state(publisher.publisher(), 12);
    for item in &transcript {
        apply_issued(&mut sub_a, item);
        apply_issued(&mut sub_b, item);
    }

    assert_eq!(sub_a.current_set_hash(), sub_b.current_set_hash());
    assert_eq!(sub_a.entries().count(), 1);
    assert_eq!(sub_b.entries().count(), 1);

    let sub = make_subscription(publisher.publisher(), 12, 10, Mode::Enforce, false);
    let rep_a = feed_report(&sub, &sub_a, T0 + 20);
    let rep_b = feed_report(&sub, &sub_b, T0 + 20);
    assert_eq!(rep_a.head_seq, Some(4));
    assert_eq!(rep_b.head_seq, Some(4));
    assert_eq!(rep_a.entries, 1);
    assert_eq!(rep_b.entries, 1);
    assert!(rep_a.concerns.is_empty());
    assert!(rep_b.concerns.is_empty());
    assert!(rep_a.enforcing);
    assert!(rep_b.enforcing);
}

#[test]
fn offline_replay_continuous_queued_changes_delay_snapshot_until_idle_tick() {
    let mut publisher =
        CadencedPublisher::new(signing_key(13), test_params("starve-snap"), 2).unwrap();
    let mut state = make_state(publisher.publisher(), 13);

    // Queued changes take priority over snapshot emission in `CadencedPublisher::tick`,
    // so 4 consecutive ticks with pending adds emit 4 deltas before the first idle snapshot.
    for idx in 0..4u64 {
        let domain = format!("d{idx}.starve.example");
        publisher.queue_add(make_entry(&domain, Action::Block));
        let issued = publisher.tick(T0 + idx).unwrap().unwrap();
        assert!(matches!(issued, Issued::Delta(..)));
        assert_eq!(
            apply_issued(&mut state, &issued),
            Applied::Advanced(idx + 1)
        );
    }

    assert!(!publisher.has_pending());
    let snap = publisher.tick(T0 + 4).unwrap().unwrap();
    assert!(matches!(snap, Issued::Snapshot(..)));
    assert_eq!(apply_issued(&mut state, &snap), Applied::Advanced(5));
    assert_eq!(state.entries().count(), 4);
    assert!(publisher.tick(T0 + 5).unwrap().is_none());

    // Sanity check clamping bounds are respected for extreme snapshot_every values.
    let mut min_pub = CadencedPublisher::new(signing_key(14), test_params("min-snap"), 0).unwrap();
    min_pub.queue_add(make_entry("min.example", Action::Flag));
    assert!(matches!(min_pub.tick(T0).unwrap(), Some(Issued::Delta(..))));
    assert!(matches!(
        min_pub.tick(T0 + 1).unwrap(),
        Some(Issued::Snapshot(..))
    ));

    let max_pub =
        CadencedPublisher::new(signing_key(15), test_params("max-snap"), usize::MAX).unwrap();
    assert_eq!(max_pub.publisher().seq(), 0);
    assert!(MAX_UNDO >= 1);
}

#[test]
fn offline_replay_refused_duplicate_delta_preserves_queue_without_advancing_seq() {
    let mut publisher =
        CadencedPublisher::new(signing_key(16), test_params("refused-dup"), 4).unwrap();
    let dup = make_entry("dup.replay.example", Action::Block);
    publisher.queue_add(dup.clone());
    publisher.queue_add(dup);

    assert!(publisher.tick(T0).is_err());
    assert!(publisher.has_pending());
    assert_eq!(publisher.publisher().seq(), 0);
    assert_eq!(publisher.heartbeat_due_at(), None);
}

#[test]
fn offline_replay_cadence_staleness_retirement_and_local_modes_toggle_enforcement() {
    let mut publisher =
        CadencedPublisher::new(signing_key(17), test_params("liveness"), 8).unwrap();
    let mut state = make_state(publisher.publisher(), 17);
    let issued = publisher.tick(T0).unwrap().unwrap();
    apply_issued(&mut state, &issued);

    let enforce_sub = make_subscription(publisher.publisher(), 17, 5, Mode::Enforce, false);
    let fresh = feed_report(&enforce_sub, &state, T0 + 10);
    assert!(fresh.concerns.is_empty());
    assert!(fresh.enforcing);

    let stale = feed_report(&enforce_sub, &state, T0 + 4 * HOUR);
    assert_eq!(stale.concerns, vec![Concern::Stale]);
    assert!(stale.enforcing);

    let retired = feed_report(&enforce_sub, &state, T0 + 31 * DAY);
    assert_eq!(retired.concerns, vec![Concern::Retired]);
    assert!(!retired.enforcing);

    let advisory_sub = make_subscription(publisher.publisher(), 17, 5, Mode::Advisory, false);
    let advisory = feed_report(&advisory_sub, &state, T0 + 10);
    assert!(advisory.concerns.is_empty());
    assert!(!advisory.enforcing);

    let local_rev_sub = make_subscription(publisher.publisher(), 17, 5, Mode::Enforce, true);
    let local_rev = feed_report(&local_rev_sub, &state, T0 + 10);
    assert!(local_rev.concerns.contains(&Concern::LocallyRevoked));
    assert!(!local_rev.enforcing);
}

#[test]
fn offline_replay_revocation_halts_enforcement_and_surfaces_revoked_concern() {
    let mut publisher = CadencedPublisher::new(signing_key(18), test_params("revoked"), 8).unwrap();
    let mut state = make_state(publisher.publisher(), 18);
    publisher.queue_add(make_entry("bad.revoked.example", Action::Block));
    let delta = publisher.tick(T0).unwrap().unwrap();
    assert_eq!(apply_issued(&mut state, &delta), Applied::Advanced(1));

    let sub = make_subscription(publisher.publisher(), 18, 10, Mode::Enforce, false);
    let before = feed_report(&sub, &state, T0 + 5);
    assert!(before.enforcing);
    assert!(before.concerns.is_empty());

    let revoke = publisher.publisher().revoke().unwrap();
    assert_eq!(
        state.apply(Update::Revoke(&revoke)).unwrap(),
        Applied::Revoked
    );

    let after = feed_report(&sub, &state, T0 + 10);
    assert!(after.concerns.contains(&Concern::Revoked));
    assert!(!after.enforcing);
    assert_eq!(after.head_seq, Some(1));
    assert_eq!(after.entries, 1);
}

#[test]
fn offline_replay_moderator_report_ranks_concerns_first_then_descending_rank() {
    let mut healthy = CadencedPublisher::new(signing_key(19), test_params("healthy"), 8).unwrap();
    let mut stale = CadencedPublisher::new(signing_key(20), test_params("stale"), 8).unwrap();
    let unborn_pub = CadencedPublisher::new(signing_key(21), test_params("unborn"), 8).unwrap();

    let mut healthy_state = make_state(healthy.publisher(), 19);
    let mut stale_state = make_state(stale.publisher(), 20);
    let unborn_state = make_state(unborn_pub.publisher(), 21);

    apply_issued(
        &mut healthy_state,
        &healthy.tick(T0 + 4 * HOUR).unwrap().unwrap(),
    );
    apply_issued(&mut stale_state, &stale.tick(T0).unwrap().unwrap());

    let healthy_sub = make_subscription(healthy.publisher(), 19, 100, Mode::Enforce, false);
    let stale_sub = make_subscription(stale.publisher(), 20, 1, Mode::Enforce, false);
    let unborn_sub = make_subscription(unborn_pub.publisher(), 21, 50, Mode::Enforce, false);

    let reports = moderator_report(
        &[
            (&healthy_sub, &healthy_state),
            (&stale_sub, &stale_state),
            (&unborn_sub, &unborn_state),
        ],
        T0 + 4 * HOUR,
    );

    assert_eq!(reports.len(), 3);
    assert_eq!(reports[0].feed, unborn_pub.publisher().feed());
    assert_eq!(reports[0].rank, 50);
    assert!(reports[0].concerns.contains(&Concern::NoHead));
    assert!(!reports[0].enforcing);

    assert_eq!(reports[1].feed, stale.publisher().feed());
    assert_eq!(reports[1].rank, 1);
    assert_eq!(reports[1].concerns, vec![Concern::Stale]);

    assert_eq!(reports[2].feed, healthy.publisher().feed());
    assert_eq!(reports[2].rank, 100);
    assert!(reports[2].concerns.is_empty());
    assert!(reports[2].enforcing);

    // Mismatched author key must flag Concern::Mismatched and disable enforcement.
    let wrong_key_sub = make_subscription(stale.publisher(), 19, 99, Mode::Enforce, false);
    let mismatch = feed_report(&wrong_key_sub, &stale_state, T0 + 10);
    assert!(mismatch.concerns.contains(&Concern::Mismatched));
    assert!(!mismatch.enforcing);
}

#[test]
fn offline_replay_conflicts_preserves_order_and_isolates_disagreeing_subjects() {
    let mut feed_a = CadencedPublisher::new(signing_key(22), test_params("feed-a"), 8).unwrap();
    let mut feed_b = CadencedPublisher::new(signing_key(23), test_params("feed-b"), 8).unwrap();
    let mut state_a = make_state(feed_a.publisher(), 22);
    let mut state_b = make_state(feed_b.publisher(), 23);

    feed_a.queue_add(make_entry("alpha.conflict.example", Action::Block));
    feed_a.queue_add(make_entry("beta.conflict.example", Action::Flag));
    feed_a.queue_add(make_entry("agree.conflict.example", Action::Block));

    feed_b.queue_add(make_entry("alpha.conflict.example", Action::Flag));
    feed_b.queue_add(make_entry("beta.conflict.example", Action::Block));
    feed_b.queue_add(make_entry("agree.conflict.example", Action::Block));

    apply_issued(&mut state_a, &feed_a.tick(T0).unwrap().unwrap());
    apply_issued(&mut state_b, &feed_b.tick(T0).unwrap().unwrap());

    let sub_a = make_subscription(feed_a.publisher(), 22, 1, Mode::Enforce, false);
    let sub_b = make_subscription(feed_b.publisher(), 23, 1, Mode::Enforce, false);
    let feeds = [(&sub_a, &state_a), (&sub_b, &state_b)];

    let alpha = Subject::domain("alpha.conflict.example").unwrap();
    let agree = Subject::domain("agree.conflict.example").unwrap();
    let beta = Subject::domain("beta.conflict.example").unwrap();
    let quiet = Subject::domain("quiet.conflict.example").unwrap();

    let decisions = vec![
        (
            alpha.clone(),
            decide(
                &alpha,
                T0,
                &LocalLists::default(),
                &feeds,
                LocalAction::Allow,
            ),
        ),
        (
            agree.clone(),
            decide(
                &agree,
                T0,
                &LocalLists::default(),
                &feeds,
                LocalAction::Allow,
            ),
        ),
        (
            beta.clone(),
            decide(
                &beta,
                T0,
                &LocalLists::default(),
                &feeds,
                LocalAction::Allow,
            ),
        ),
        (
            quiet.clone(),
            decide(
                &quiet,
                T0,
                &LocalLists::default(),
                &feeds,
                LocalAction::Allow,
            ),
        ),
    ];

    let found = conflicts(&decisions);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].0, alpha);
    assert_eq!(found[1].0, beta);
}
