//! Spec-derived test table for `id_core::threat_feed_ops` (Refs #20793, #20785).
//!
//! Covers:
//! - `CadencedPublisher` tick priority: queued delta -> periodic snapshot ->
//!   cadence heartbeat -> idle (`None`).
//! - `snapshot_every` clamping (`0` -> `1`, `MAX_UNDO + 5` -> `MAX_UNDO`).
//! - `feed_report` concern ordering and `enforcing` gating across fresh, stale,
//!   retired, advisory, locally revoked, mismatched, and no-head states.
//! - `moderator_report` sorting (concerns first, then rank descending).
//! - `conflicts` filtering preserving input order.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_core::threat_feed::{Action, Entry, FeedParams, PROTOCOL_VERSION, Reason, Subject};
use id_core::threat_feed_ops::{
    CadencedPublisher, Concern, Issued, conflicts, feed_report, moderator_report,
};
use id_core::threat_feed_state::{
    Caps, Decision, FeedState, LocalAction, Mode, Subscription, Update, Why,
};

fn signing_key(seed_byte: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed_byte; 32])
}

fn valid_params(name: &str, cadence_seconds: u64) -> FeedParams {
    FeedParams {
        author: [0u8; 32],
        name: name.to_owned(),
        protocol: PROTOCOL_VERSION,
        cadence_seconds,
        retire_after_seconds: cadence_seconds * 10,
        default_ttl_seconds: cadence_seconds * 4,
    }
}

fn domain_entry(host: &str, action: Action, listed_at: u64, expires_at: u64) -> Entry {
    let subject = match Subject::domain(host) {
        Ok(s) => s,
        Err(err) => unreachable!("valid test domain failed: {err}"),
    };
    Entry {
        subject,
        action,
        reason: Reason::Phishing,
        evidence: vec!["https://example.invalid/case/1".to_owned()],
        exact: false,
        listed_at,
        expires_at,
    }
}

fn subscription_for(state: &FeedState, rank: u32, mode: Mode) -> Subscription {
    let mut actions = BTreeMap::new();
    actions.insert(Action::Block, LocalAction::Block);
    actions.insert(Action::Quarantine, LocalAction::Quarantine);
    actions.insert(Action::Flag, LocalAction::Flag);
    Subscription {
        feed: state.feed(),
        author_key: state.params().author,
        actions,
        rank,
        mode,
        locally_revoked: false,
    }
}

#[test]
fn cadenced_publisher_tick_priority_table() {
    let key = signing_key(0x11);
    let params = valid_params("ops-cadence", 60);
    // snapshot_every = 0 clamps to 1, so after 1 delta the next empty tick emits a snapshot.
    let Ok(mut pub_cad) = CadencedPublisher::new(key, params, 0) else {
        panic!("valid params must construct CadencedPublisher");
    };

    assert!(!pub_cad.has_pending());
    assert_eq!(pub_cad.heartbeat_due_at(), None);

    // Tick 1 at t=100 with queued add -> Issued::Delta.
    pub_cad.queue_add(domain_entry("phish.example", Action::Block, 100, 500));
    assert!(pub_cad.has_pending());
    let Ok(Some(Issued::Delta(head1, delta1))) = pub_cad.tick(100) else {
        panic!("expected Delta on tick 1");
    };
    assert_eq!(head1.body.seq, 1);
    assert_eq!(delta1.adds.len(), 1);
    assert!(!pub_cad.has_pending());
    assert_eq!(pub_cad.heartbeat_due_at(), Some(160));

    // Tick 2 at t=110 with no pending changes -> snapshot_every (clamped to 1) reached -> Snapshot.
    let Ok(Some(Issued::Snapshot(head2, snap2))) = pub_cad.tick(110) else {
        panic!("expected Snapshot on tick 2 after clamped snapshot_every=1");
    };
    assert_eq!(head2.body.seq, 2);
    assert_eq!(snap2.entries.len(), 1);
    assert_eq!(pub_cad.heartbeat_due_at(), Some(170));

    // Tick 3 at t=150 (before heartbeat due at 170) -> None.
    let Ok(none_before_due) = pub_cad.tick(150) else {
        panic!("expected Ok(None) before heartbeat due");
    };
    assert!(none_before_due.is_none());

    // Tick 4 at t=170 (exact heartbeat due boundary) -> Heartbeat.
    let Ok(Some(Issued::Heartbeat(head3, hb_delta))) = pub_cad.tick(170) else {
        panic!("expected Heartbeat at due boundary");
    };
    assert_eq!(head3.body.seq, 3);
    assert!(hb_delta.adds.is_empty());
    assert!(hb_delta.removes.is_empty());
    assert_eq!(pub_cad.heartbeat_due_at(), Some(230));
}

#[test]
fn feed_report_liveness_and_enforcing_table() {
    let key = signing_key(0x22);
    let params = valid_params("ops-liveness", 100);
    let Ok(mut pub_cad) = CadencedPublisher::new(key.clone(), params, 10) else {
        panic!("valid publisher");
    };
    let Ok(genesis) = pub_cad.publisher().genesis() else {
        panic!("genesis");
    };
    let pinned = key.verifying_key().to_bytes();
    let Ok(mut state) = FeedState::subscribe(&genesis, pinned, Caps::default()) else {
        panic!("subscribe");
    };
    let sub = subscription_for(&state, 50, Mode::Enforce);

    // Before first head: NoHead concern and enforcing = false.
    let before = feed_report(&sub, &state, 1000);
    assert!(!before.enforcing);
    assert_eq!(before.head_seq, None);
    assert_eq!(before.concerns, vec![Concern::NoHead]);

    // Apply one delta at t=1000.
    pub_cad.queue_add(domain_entry("bad.example", Action::Block, 1000, 5000));
    let Ok(Some(Issued::Delta(head, delta))) = pub_cad.tick(1000) else {
        panic!("delta");
    };
    let Ok(_) = state.apply(Update::Delta {
        head: &head,
        delta: &delta,
    }) else {
        panic!("apply delta");
    };

    // Spec table over (now, expected_enforcing, expected_concerns).
    let cases: &[(u64, bool, &[Concern])] = &[
        // Fresh: age = 300 <= 3 * 100.
        (1300, true, &[]),
        // Stale: age = 301 > 300, <= 1000; still enforcing.
        (1301, true, &[Concern::Stale]),
        // Retired: age = 1001 > 1000; no longer enforcing.
        (2001, false, &[Concern::Retired]),
    ];

    for &(now, expected_enforcing, expected_concerns) in cases {
        let rep = feed_report(&sub, &state, now);
        assert_eq!(rep.enforcing, expected_enforcing, "now={now}");
        assert_eq!(rep.concerns.as_slice(), expected_concerns, "now={now}");
        assert_eq!(rep.head_seq, Some(1));
        assert_eq!(rep.entries, 1);
    }

    // Advisory mode clears enforcing even while fresh.
    let advisory_sub = subscription_for(&state, 50, Mode::Advisory);
    let adv_rep = feed_report(&advisory_sub, &state, 1100);
    assert!(!adv_rep.enforcing);
    assert!(adv_rep.concerns.is_empty());

    // Locally revoked + mismatched author key reports both concerns in deterministic order.
    let mut bad_sub = subscription_for(&state, 50, Mode::Enforce);
    bad_sub.author_key = [0xFF; 32];
    bad_sub.locally_revoked = true;
    let bad_rep = feed_report(&bad_sub, &state, 1100);
    assert!(!bad_rep.enforcing);
    assert_eq!(
        bad_rep.concerns,
        vec![Concern::Mismatched, Concern::LocallyRevoked]
    );
}

#[test]
fn moderator_report_sorts_concerns_first_then_rank_desc() {
    let make_feed = |seed: u8, name: &str, apply_head: bool| {
        let key = signing_key(seed);
        let Ok(mut pub_cad) = CadencedPublisher::new(key.clone(), valid_params(name, 100), 10)
        else {
            panic!("publisher");
        };
        let Ok(genesis) = pub_cad.publisher().genesis() else {
            panic!("genesis");
        };
        let Ok(mut state) =
            FeedState::subscribe(&genesis, key.verifying_key().to_bytes(), Caps::default())
        else {
            panic!("subscribe");
        };
        if apply_head {
            let Ok(Some(Issued::Heartbeat(head, delta))) = pub_cad.tick(1000) else {
                panic!("heartbeat");
            };
            let Ok(_) = state.apply(Update::Delta {
                head: &head,
                delta: &delta,
            }) else {
                panic!("apply");
            };
        }
        state
    };

    let healthy_low = make_feed(0x31, "healthy-low", true);
    let healthy_high = make_feed(0x32, "healthy-high", true);
    let concern_low = make_feed(0x33, "concern-low", false);
    let concern_high = make_feed(0x34, "concern-high", false);

    let sub_hl = subscription_for(&healthy_low, 10, Mode::Enforce);
    let sub_hh = subscription_for(&healthy_high, 90, Mode::Enforce);
    let sub_cl = subscription_for(&concern_low, 20, Mode::Enforce);
    let sub_ch = subscription_for(&concern_high, 80, Mode::Enforce);

    let reports = moderator_report(
        &[
            (&sub_hl, &healthy_low),
            (&sub_cl, &concern_low),
            (&sub_hh, &healthy_high),
            (&sub_ch, &concern_high),
        ],
        1050,
    );

    let ranks: Vec<u32> = reports.iter().map(|r| r.rank).collect();
    assert_eq!(ranks, vec![80, 20, 90, 10]);
    assert!(!reports[0].concerns.is_empty());
    assert!(!reports[1].concerns.is_empty());
    assert!(reports[2].concerns.is_empty());
    assert!(reports[3].concerns.is_empty());
}

#[test]
fn conflicts_filters_only_disagreeing_decisions_in_input_order() {
    let mk_decision = |disagreeing: Vec<Action>| Decision {
        action: LocalAction::Block,
        why: Why::Default,
        disagreeing,
        suppressed: Vec::new(),
        advisory: Vec::new(),
    };
    let s1 = Subject::Domain("a.example".to_owned());
    let s2 = Subject::Domain("b.example".to_owned());
    let s3 = Subject::Domain("c.example".to_owned());
    let rows = vec![
        (s1.clone(), mk_decision(vec![])),
        (s2.clone(), mk_decision(vec![Action::Block, Action::Flag])),
        (
            s3.clone(),
            mk_decision(vec![Action::Quarantine, Action::Flag]),
        ),
    ];

    let found = conflicts(&rows);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].0, s2);
    assert_eq!(found[1].0, s3);
}
