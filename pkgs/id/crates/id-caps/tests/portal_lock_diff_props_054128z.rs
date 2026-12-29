//! Property-based tests for `portal` (#1) and `lock_diff` (#2) — run 054128z.
//!
//! Covers mutual-grant portal policy, grant-before-bounds refusal precedence,
//! fixed-window rate admission, audit record shapes, lock-set diff symmetry,
//! and probe-based widening/narrowing/mixed/neutral effect classification.

use std::collections::BTreeSet;

use id_caps::admission_lock::{AdmissionFacts, DomainLocks, LockExpr, Verb};
use id_caps::lock_diff::{LockChange, LockEffect, assess_effect, diff_locks, lock_or_pass};
use id_caps::portal::{
    MAX_PORTAL_MESSAGE_BYTES, PORTAL_DELIVER_ACTION, PORTAL_RATE_LIMIT, PORTAL_RATE_WINDOW_MS,
    PORTAL_SEND_ACTION, PortalGrantState, PortalGrants, PortalRateWindow, PortalRefusal,
    audit_for_deliver, audit_for_refusal, audit_for_send, check_portal_message,
};
use proptest::prelude::*;

fn world_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
}

fn verb_strategy() -> impl Strategy<Value = Verb> {
    prop_oneof![
        Just(Verb::Enter),
        Just(Verb::Use),
        Just(Verb::Speak),
        Just(Verb::Build),
    ]
}

fn simple_lock_strategy() -> impl Strategy<Value = LockExpr> {
    prop_oneof![
        any::<bool>().prop_map(LockExpr::Const),
        Just(LockExpr::Role("member".to_owned())),
        Just(LockExpr::Role("moderator".to_owned())),
        Just(LockExpr::Role("builder".to_owned())),
        Just(LockExpr::AllOf(vec![
            LockExpr::Role("member".to_owned()),
            LockExpr::Const(true),
        ])),
        Just(LockExpr::AnyOf(vec![
            LockExpr::Role("member".to_owned()),
            LockExpr::Role("moderator".to_owned()),
        ])),
    ]
}

fn facts_with_roles(roles: &[&str]) -> AdmissionFacts {
    let role_set: BTreeSet<String> = roles.iter().map(|r| (*r).to_owned()).collect();
    AdmissionFacts {
        roles: role_set,
        ..AdmissionFacts::default()
    }
}

proptest! {
    #[test]
    fn portal_mutual_grant_and_size_bounds(
        from_world in world_id_strategy(),
        to_world in world_id_strategy(),
        size in 0usize..=(MAX_PORTAL_MESSAGE_BYTES + 2048),
    ) {
        prop_assume!(from_world != to_world);

        let mut sender = PortalGrants::new();
        let mut receiver = PortalGrants::new();

        // Off by default: ungranted sender is refused even if oversize.
        let ungranted = check_portal_message(&sender, &receiver, &from_world, &to_world, size);
        prop_assert_eq!(
            ungranted,
            Err(PortalRefusal::SenderNotGranted { peer: to_world.clone() })
        );

        // One-sided grant (sender only) refuses as PeerNotGranted.
        sender.grant(&to_world);
        prop_assert!(sender.allows(&to_world));
        let peer_missing = check_portal_message(&sender, &receiver, &from_world, &to_world, size);
        prop_assert_eq!(
            peer_missing,
            Err(PortalRefusal::PeerNotGranted { peer: from_world.clone() })
        );

        // Mutual grant checks size bound strictly at MAX_PORTAL_MESSAGE_BYTES.
        receiver.grant(&from_world);
        prop_assert!(receiver.allows(&from_world));
        let mutual = check_portal_message(&sender, &receiver, &from_world, &to_world, size);
        if size <= MAX_PORTAL_MESSAGE_BYTES {
            prop_assert_eq!(mutual, Ok(()));
        } else {
            prop_assert_eq!(
                mutual,
                Err(PortalRefusal::MessageTooLarge {
                    bytes: size,
                    max: MAX_PORTAL_MESSAGE_BYTES,
                })
            );
        }

        // Revoking receiver overrides size bound with PeerRevoked.
        prop_assert!(receiver.revoke(&from_world));
        prop_assert!(!receiver.revoke(&from_world));
        prop_assert_eq!(receiver.state(&from_world), Some(PortalGrantState::Revoked));
        let peer_revoked = check_portal_message(&sender, &receiver, &from_world, &to_world, size);
        prop_assert_eq!(
            peer_revoked,
            Err(PortalRefusal::PeerRevoked { peer: from_world.clone() })
        );

        // Revoking sender takes precedence over PeerRevoked.
        prop_assert!(sender.revoke(&to_world));
        let sender_revoked = check_portal_message(&sender, &receiver, &from_world, &to_world, size);
        prop_assert_eq!(
            sender_revoked,
            Err(PortalRefusal::SenderRevoked { peer: to_world.clone() })
        );

        // restore_state round-trips tombstones and removals.
        sender.restore_state(&to_world, None);
        prop_assert_eq!(sender.state(&to_world), None);
        sender.restore_state(&to_world, Some(PortalGrantState::Revoked));
        prop_assert_eq!(sender.state(&to_world), Some(PortalGrantState::Revoked));
    }

    #[test]
    fn portal_self_and_blank_worlds_always_refused(
        world in world_id_strategy(),
        size in 0usize..=MAX_PORTAL_MESSAGE_BYTES,
    ) {
        let mut grants = PortalGrants::new();
        grants.grant(&world);
        grants.grant("   ");
        prop_assert_eq!(grants.state("   "), None);

        let self_res = check_portal_message(&grants, &grants, &world, &world, size);
        prop_assert!(matches!(self_res, Err(PortalRefusal::SenderNotGranted { .. })));

        let blank_res = check_portal_message(&grants, &grants, "  ", &world, size);
        prop_assert!(matches!(blank_res, Err(PortalRefusal::SenderNotGranted { .. })));
    }

    #[test]
    fn portal_rate_window_bounds_and_rollover(
        start_ms in 0u64..=(u64::MAX - PORTAL_RATE_WINDOW_MS.saturating_mul(4)),
        extra in 1u32..=16,
    ) {
        let mut win = PortalRateWindow::new();
        prop_assert_eq!(win.admitted(), 0);

        for i in 0..PORTAL_RATE_LIMIT {
            let res = win.admit(start_ms);
            prop_assert_eq!(res, Ok(()));
            prop_assert_eq!(win.admitted(), i + 1);
        }

        // Additional attempts inside the same window are refused without changing admitted count.
        for _ in 0..extra {
            let refused = win.admit(start_ms.saturating_add(PORTAL_RATE_WINDOW_MS - 1));
            prop_assert_eq!(
                refused,
                Err(PortalRefusal::RateLimited {
                    limit: PORTAL_RATE_LIMIT,
                    window_ms: PORTAL_RATE_WINDOW_MS,
                })
            );
            prop_assert_eq!(win.admitted(), PORTAL_RATE_LIMIT);
        }

        // Exact window rollover admits again and resets count to 1.
        let rolled = win.admit(start_ms.saturating_add(PORTAL_RATE_WINDOW_MS));
        prop_assert_eq!(rolled, Ok(()));
        prop_assert_eq!(win.admitted(), 1);
    }

    #[test]
    fn portal_audit_shapes_carry_expected_fields(
        from_world in world_id_strategy(),
        to_world in world_id_strategy(),
        bytes in 0usize..=65536,
    ) {
        let send = audit_for_send(&from_world, &to_world, bytes);
        prop_assert_eq!(send.action, PORTAL_SEND_ACTION);
        prop_assert_eq!(send.outcome, "accepted");
        prop_assert_eq!(send.parameters.get("from_world").and_then(|v| v.as_str()), Some(from_world.as_str()));
        prop_assert_eq!(send.parameters.get("to_world").and_then(|v| v.as_str()), Some(to_world.as_str()));
        prop_assert_eq!(send.parameters.get("bytes").and_then(|v| v.as_u64()), Some(bytes as u64));
        prop_assert!(send.parameters.get("refusal").is_none());

        let deliver = audit_for_deliver(&from_world, &to_world, bytes);
        prop_assert_eq!(deliver.action, PORTAL_DELIVER_ACTION);
        prop_assert_eq!(deliver.outcome, "accepted");

        let refusal = PortalRefusal::MessageTooLarge {
            bytes,
            max: MAX_PORTAL_MESSAGE_BYTES,
        };
        let ref_audit = audit_for_refusal(PORTAL_SEND_ACTION, &refusal, &from_world, &to_world, bytes);
        prop_assert_eq!(ref_audit.action, PORTAL_SEND_ACTION);
        prop_assert_eq!(ref_audit.outcome, "refused");
        prop_assert_eq!(
            ref_audit.parameters.get("refusal").and_then(|v| v.as_str()),
            Some(refusal.code())
        );
    }

    #[test]
    fn lock_diff_symmetry_and_predicates(
        before_pairs in proptest::collection::vec((verb_strategy(), simple_lock_strategy()), 0..6),
        after_pairs in proptest::collection::vec((verb_strategy(), simple_lock_strategy()), 0..6),
    ) {
        let before: DomainLocks = before_pairs.into_iter().collect();
        let after: DomainLocks = after_pairs.into_iter().collect();

        // Reflexivity: diffing a lock set against itself produces no changes.
        prop_assert!(diff_locks(&before, &before).is_empty());
        prop_assert!(diff_locks(&after, &after).is_empty());

        let fwd = diff_locks(&before, &after);
        let rev = diff_locks(&after, &before);
        prop_assert_eq!(fwd.len(), rev.len());

        for (f, r) in fwd.iter().zip(rev.iter()) {
            prop_assert_eq!(f.verb(), r.verb());
            prop_assert_eq!(f.before_nodes(), r.after_nodes());
            prop_assert_eq!(f.after_nodes(), r.before_nodes());
            prop_assert_eq!(f.before_depth(), r.after_depth());
            prop_assert_eq!(f.after_depth(), r.before_depth());

            match f {
                LockChange::Added { .. } => {
                    prop_assert!(f.is_added());
                    prop_assert!(!f.is_removed());
                    prop_assert!(!f.is_changed());
                    prop_assert_eq!(f.kind_name(), "added");
                    prop_assert!(r.is_removed());
                }
                LockChange::Removed { .. } => {
                    prop_assert!(f.is_removed());
                    prop_assert_eq!(f.kind_name(), "removed");
                    prop_assert!(r.is_added());
                }
                LockChange::Changed { .. } => {
                    prop_assert!(f.is_changed());
                    prop_assert_eq!(f.kind_name(), "changed");
                    prop_assert!(r.is_changed());
                }
            }
        }
    }

    #[test]
    fn lock_effect_classification_and_lock_or_pass(
        verb in verb_strategy(),
        lock in simple_lock_strategy(),
    ) {
        let probes = vec![
            facts_with_roles(&[]),
            facts_with_roles(&["member"]),
            facts_with_roles(&["moderator"]),
            facts_with_roles(&["builder"]),
            facts_with_roles(&["member", "moderator"]),
        ];

        let empty = DomainLocks::new();
        prop_assert_eq!(lock_or_pass(&empty, verb), LockExpr::Const(true));

        let mut single = DomainLocks::new();
        single.insert(verb, lock.clone());
        prop_assert_eq!(lock_or_pass(&single, verb), lock);

        // Adding a lock over an empty (always-pass) baseline can only narrow or remain neutral.
        let eff_add = assess_effect(&empty, &single, verb, &probes);
        prop_assert!(!eff_add.is_widening());
        prop_assert!(eff_add == LockEffect::Narrows || eff_add == LockEffect::Neutral);

        // Removing a lock can only widen or remain neutral, and mirrors adding.
        let eff_rem = assess_effect(&single, &empty, verb, &probes);
        prop_assert!(!eff_rem.is_narrowing());
        if eff_add.is_narrowing() {
            prop_assert_eq!(eff_rem, LockEffect::Widens);
            prop_assert_eq!(eff_rem.as_str(), "widens");
            prop_assert_eq!(eff_add.as_str(), "narrows");
        } else {
            prop_assert_eq!(eff_rem, LockEffect::Neutral);
            prop_assert!(eff_rem.is_neutral());
            prop_assert_eq!(eff_rem.as_str(), "neutral");
        }

        // Swapping member-only to moderator-only produces Mixed over the probe set.
        let mut only_member = DomainLocks::new();
        only_member.insert(verb, LockExpr::Role("member".to_owned()));
        let mut only_mod = DomainLocks::new();
        only_mod.insert(verb, LockExpr::Role("moderator".to_owned()));
        let mixed = assess_effect(&only_member, &only_mod, verb, &probes);
        prop_assert_eq!(mixed, LockEffect::Mixed);
        prop_assert!(mixed.is_widening());
        prop_assert!(mixed.is_narrowing());
        prop_assert!(!mixed.is_neutral());
        prop_assert_eq!(mixed.as_str(), "mixed");
    }
}
