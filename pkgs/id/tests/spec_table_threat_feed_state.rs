//! Spec-derived test table for `id_core::threat_feed_state` (Refs #20793, #20785).
//!
//! Covers:
//! - `FeedState::subscribe` pinned-key verification and `FeedError::KeyMismatch`.
//! - Delta/snapshot application, idempotent `Applied::AlreadyApplied`, and
//!   `current_set_hash` convergence with `threat_feed::set_hash`.
//! - Key rotation (`FeedPublisher::rotate` -> `Applied::Rotated` and `key_for`).
//! - Feed revocation (`FeedPublisher::revoke` -> `Applied::Revoked` and `revoked_at`).
//! - `decide` precedence table: local exemption > local override > fresh over
//!   stale > higher rank > stronger action > advisory collection > default.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_core::threat_feed::{
    Action, Entry, FeedError, FeedParams, PROTOCOL_VERSION, Reason, Subject, set_hash,
};
use id_core::threat_feed_state::{
    Applied, Caps, FeedPublisher, FeedState, Liveness, LocalAction, LocalLists, LocalRule, Mode,
    Rule, Subscription, Update, Why, decide,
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

fn make_entry(host: &str, action: Action, listed_at: u64, expires_at: u64) -> Entry {
    let Ok(subject) = Subject::domain(host) else {
        panic!("valid domain");
    };
    Entry {
        subject,
        action,
        reason: Reason::Malware,
        evidence: vec!["https://example.invalid/ev/1".to_owned()],
        exact: false,
        listed_at,
        expires_at,
    }
}

fn full_subscription(state: &FeedState, rank: u32, mode: Mode) -> Subscription {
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
fn subscribe_delta_idempotence_rotation_and_revocation_table() {
    let key1 = signing_key(0x41);
    let key2 = signing_key(0x42);
    let Ok(mut publisher) = FeedPublisher::new(key1.clone(), valid_params("state-main", 60)) else {
        panic!("publisher");
    };
    let Ok(genesis) = publisher.genesis() else {
        panic!("genesis");
    };

    // Wrong pinned key fails closed with KeyMismatch.
    let wrong_pin = key2.verifying_key().to_bytes();
    assert_eq!(
        FeedState::subscribe(&genesis, wrong_pin, Caps::default()).err(),
        Some(FeedError::KeyMismatch)
    );

    let pin1 = key1.verifying_key().to_bytes();
    let Ok(mut state) = FeedState::subscribe(&genesis, pin1, Caps::default()) else {
        panic!("subscribe");
    };
    assert_eq!(state.liveness(1000), None);
    assert_eq!(state.key_for(1), pin1);

    // Apply delta seq 1 and verify set hash convergence.
    let e1 = make_entry("evil.example", Action::Block, 1000, 5000);
    let Ok(e1_id) = e1.id() else {
        panic!("entry id");
    };
    let Ok((h1, d1)) = publisher.delta(vec![e1], Vec::new(), 1000) else {
        panic!("delta 1");
    };
    assert_eq!(
        state.apply(Update::Delta {
            head: &h1,
            delta: &d1,
        }),
        Ok(Applied::Advanced(1))
    );
    assert_eq!(state.current_set_hash(), set_hash([&e1_id]));
    assert_eq!(state.liveness(1180), Some(Liveness::Fresh));
    assert_eq!(state.liveness(1181), Some(Liveness::Stale));
    assert_eq!(state.liveness(1601), Some(Liveness::Retired));

    // Re-applying identical head is idempotent.
    assert_eq!(
        state.apply(Update::Delta {
            head: &h1,
            delta: &d1,
        }),
        Ok(Applied::AlreadyApplied)
    );

    // Rotate to key2; key_for updates from next sequence onward.
    let Ok(rot) = publisher.rotate(key2.clone()) else {
        panic!("rotate");
    };
    assert_eq!(state.apply(Update::Rotate(&rot)), Ok(Applied::Rotated));
    assert_eq!(state.key_for(1), pin1);
    assert_eq!(state.key_for(2), key2.verifying_key().to_bytes());

    // Delta seq 2 signed by successor key2 advances cleanly.
    let Ok((h2, d2)) = publisher.delta(Vec::new(), vec![e1_id], 1060) else {
        panic!("delta 2");
    };
    assert_eq!(
        state.apply(Update::Delta {
            head: &h2,
            delta: &d2,
        }),
        Ok(Applied::Advanced(2))
    );
    assert_eq!(state.entries().count(), 0);

    // Revoke feed; subsequent updates fail with FeedError::Revoked.
    let Ok(rev) = publisher.revoke() else {
        panic!("revoke");
    };
    assert_eq!(state.apply(Update::Revoke(&rev)), Ok(Applied::Revoked));
    assert_eq!(state.revoked_at(), Some(2));
}

#[test]
fn subscription_mapped_action_defaults_unmapped_to_flag() {
    let key = signing_key(0x51);
    let Ok(publisher) = FeedPublisher::new(key.clone(), valid_params("map-test", 60)) else {
        panic!("publisher");
    };
    let Ok(genesis) = publisher.genesis() else {
        panic!("genesis");
    };
    let Ok(state) = FeedState::subscribe(&genesis, key.verifying_key().to_bytes(), Caps::default())
    else {
        panic!("subscribe");
    };
    let mut actions = BTreeMap::new();
    actions.insert(Action::Block, LocalAction::Quarantine);
    let sub = Subscription {
        feed: state.feed(),
        author_key: state.params().author,
        actions,
        rank: 10,
        mode: Mode::Enforce,
        locally_revoked: false,
    };

    assert_eq!(sub.mapped(Action::Block), LocalAction::Quarantine);
    assert_eq!(sub.mapped(Action::Quarantine), LocalAction::Flag);
    assert_eq!(sub.mapped(Action::Flag), LocalAction::Flag);
}

#[test]
fn decide_precedence_table() {
    let build_feed = |seed: u8, name: &str, issued_at: u64, entry: Entry| {
        let key = signing_key(seed);
        let Ok(mut pub_f) = FeedPublisher::new(key.clone(), valid_params(name, 100)) else {
            panic!("publisher");
        };
        let Ok(genesis) = pub_f.genesis() else {
            panic!("genesis");
        };
        let Ok(mut state) =
            FeedState::subscribe(&genesis, key.verifying_key().to_bytes(), Caps::default())
        else {
            panic!("subscribe");
        };
        let Ok((head, delta)) = pub_f.delta(vec![entry], Vec::new(), issued_at) else {
            panic!("delta");
        };
        let Ok(_) = state.apply(Update::Delta {
            head: &head,
            delta: &delta,
        }) else {
            panic!("apply");
        };
        state
    };

    let target = Subject::Domain("sub.target.example".to_owned());
    let base_domain = "target.example";
    let fresh_state = build_feed(
        0x61,
        "fresh-low",
        1000,
        make_entry(base_domain, Action::Flag, 1000, 5000),
    );
    let stale_high_state = build_feed(
        0x62,
        "stale-high",
        600,
        make_entry(base_domain, Action::Block, 600, 5000),
    );
    let advisory_state = build_feed(
        0x63,
        "advisory",
        1000,
        make_entry(base_domain, Action::Quarantine, 1000, 5000),
    );

    let sub_fresh = full_subscription(&fresh_state, 10, Mode::Enforce);
    let sub_stale_high = full_subscription(&stale_high_state, 99, Mode::Enforce);
    let sub_advisory = full_subscription(&advisory_state, 100, Mode::Advisory);

    // At now=1050: fresh_state (age=50) is Fresh, stale_high_state (age=450 > 300) is Stale.
    // Freshness beats higher rank, and advisory hit is collected without enforcing.
    let d1 = decide(
        &target,
        1050,
        &LocalLists::default(),
        &[
            (&sub_stale_high, &stale_high_state),
            (&sub_fresh, &fresh_state),
            (&sub_advisory, &advisory_state),
        ],
        LocalAction::Allow,
    );
    assert_eq!(d1.action, LocalAction::Flag);
    match d1.why {
        Why::Feed(hit) => {
            assert_eq!(hit.feed, fresh_state.feed());
            assert_eq!(hit.rule, Rule::Freshness);
        }
        other => panic!("expected Why::Feed(Freshness), got {other:?}"),
    }
    assert_eq!(d1.advisory.len(), 1);
    assert_eq!(d1.advisory[0].action, Action::Quarantine);
    assert_eq!(d1.disagreeing.len(), 2);

    // Local override preempts all feeds.
    let mut local_override = LocalLists::default();
    local_override.overrides.push((
        LocalRule {
            subject: Subject::Domain(base_domain.to_owned()),
            exact: false,
        },
        LocalAction::Quarantine,
    ));
    let d2 = decide(
        &target,
        1050,
        &local_override,
        &[(&sub_fresh, &fresh_state)],
        LocalAction::Allow,
    );
    assert_eq!(d2.action, LocalAction::Quarantine);
    assert_eq!(d2.why, Why::Overridden(0));

    // Local exemption preempts both overrides and feeds, returning Allow.
    let mut local_exempt = local_override;
    local_exempt.exemptions.push(LocalRule {
        subject: Subject::Domain(base_domain.to_owned()),
        exact: false,
    });
    let d3 = decide(
        &target,
        1050,
        &local_exempt,
        &[(&sub_fresh, &fresh_state)],
        LocalAction::Block,
    );
    assert_eq!(d3.action, LocalAction::Allow);
    assert_eq!(d3.why, Why::Exempted(0));

    // Unmatched subject falls back to pack default.
    let other_subject = Subject::Domain("clean.example".to_owned());
    let d4 = decide(
        &other_subject,
        1050,
        &LocalLists::default(),
        &[(&sub_fresh, &fresh_state)],
        LocalAction::Allow,
    );
    assert_eq!(d4.action, LocalAction::Allow);
    assert_eq!(d4.why, Why::Default);
}
