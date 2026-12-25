//! Cross-module property-based tests coupling `lock_diff` and `owner_review`.
//!
//! Run telemetry:
//! - Active model: Gemini (runtime exposes only the generic name `Gemini`)
//! - Timestamp (UTC): 2026-12-25T22:01:12Z
//! - Timestamp (America/Chicago): 2026-12-25T16:01:12-06:00
//! - Seed: `Gemini|2026-12-25T22:01:12Z|2026-12-25T16:01:12-06:00`
//! - Refs #4403, Refs #25105

use std::collections::BTreeSet;

use id_caps::admission_lock::{AdmissionFacts, DomainLocks, LockExpr, Verb};
use id_caps::lock_diff::{LockChange, LockEffect, assess_effect, diff_locks};
use id_caps::owner_review::{
    DEFAULT_REVIEW_TTL_SECS, ReviewDecision, ReviewQueue, ReviewVerdict, short_key,
};
use proptest::prelude::*;

fn arb_verb() -> impl Strategy<Value = Verb> {
    prop_oneof![
        Just(Verb::Enter),
        Just(Verb::Use),
        Just(Verb::Speak),
    ]
}

fn arb_role_name() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("visitor".to_owned()),
        Just("builder".to_owned()),
        Just("moderator".to_owned()),
        Just("observer".to_owned()),
    ]
}

fn arb_lock_expr() -> impl Strategy<Value = LockExpr> {
    prop_oneof![
        any::<bool>().prop_map(LockExpr::Const),
        arb_role_name().prop_map(LockExpr::Role),
        arb_role_name().prop_map(LockExpr::Tag),
        prop::collection::vec(arb_role_name().prop_map(LockExpr::Role), 0..=3)
            .prop_map(LockExpr::AllOf),
        prop::collection::vec(arb_role_name().prop_map(LockExpr::Role), 0..=3)
            .prop_map(LockExpr::AnyOf),
    ]
}

fn arb_domain_locks() -> impl Strategy<Value = DomainLocks> {
    prop::collection::btree_map(arb_verb(), arb_lock_expr(), 0..=3)
}

fn arb_facts() -> impl Strategy<Value = AdmissionFacts> {
    (
        any::<[u8; 32]>(),
        prop::collection::btree_set(arb_role_name(), 0..=3),
        prop::collection::btree_set(arb_role_name(), 0..=3),
    )
        .prop_map(|(agent, roles, tags)| AdmissionFacts {
            agent,
            keys: BTreeSet::new(),
            roles,
            tags,
            members: BTreeSet::new(),
            scopes: None,
        })
}

proptest! {
    /// Identical domain lock sets produce an empty diff and a neutral effect
    /// across arbitrary admission probes.
    #[test]
    fn diff_locks_reflexive_and_neutral(
        locks in arb_domain_locks(),
        verb in arb_verb(),
        probes in prop::collection::vec(arb_facts(), 0..=6),
    ) {
        let changes = diff_locks(&locks, &locks);
        prop_assert!(changes.is_empty());

        let effect = assess_effect(&locks, &locks, verb, &probes);
        prop_assert_eq!(effect, LockEffect::Neutral);
        prop_assert!(effect.is_neutral());
        prop_assert!(!effect.is_widening());
        prop_assert!(!effect.is_narrowing());
        prop_assert_eq!(effect.as_str(), "neutral");
    }

    /// Reversing `before` and `after` swaps `Added` <-> `Removed`, swaps
    /// `before_*` <-> `after_*` metrics on `Changed`, and swaps
    /// `Widens` <-> `Narrows` in `assess_effect`.
    #[test]
    fn diff_locks_and_assess_effect_dual_symmetry(
        before in arb_domain_locks(),
        after in arb_domain_locks(),
        verb in arb_verb(),
        probes in prop::collection::vec(arb_facts(), 1..=6),
    ) {
        let fwd = diff_locks(&before, &after);
        let rev = diff_locks(&after, &before);
        prop_assert_eq!(fwd.len(), rev.len());

        for (f, r) in fwd.iter().zip(rev.iter()) {
            prop_assert_eq!(f.verb(), r.verb());
            prop_assert_eq!(f.before_nodes(), r.after_nodes());
            prop_assert_eq!(f.after_nodes(), r.before_nodes());
            prop_assert_eq!(f.before_depth(), r.after_depth());
            prop_assert_eq!(f.after_depth(), r.before_depth());
            match (f, r) {
                (LockChange::Added { .. }, LockChange::Removed { .. }) => {
                    prop_assert!(f.is_added() && r.is_removed());
                    prop_assert_eq!(f.kind_name(), "added");
                    prop_assert_eq!(r.kind_name(), "removed");
                }
                (LockChange::Removed { .. }, LockChange::Added { .. }) => {
                    prop_assert!(f.is_removed() && r.is_added());
                }
                (LockChange::Changed { .. }, LockChange::Changed { .. }) => {
                    prop_assert!(f.is_changed() && r.is_changed());
                    prop_assert_eq!(f.kind_name(), "changed");
                }
                _ => prop_assert!(false, "mismatched forward/reverse lock change variants"),
            }
        }

        let fwd_eff = assess_effect(&before, &after, verb, &probes);
        let rev_eff = assess_effect(&after, &before, verb, &probes);
        let expected_rev = match fwd_eff {
            LockEffect::Widens => LockEffect::Narrows,
            LockEffect::Narrows => LockEffect::Widens,
            LockEffect::Mixed => LockEffect::Mixed,
            LockEffect::Neutral => LockEffect::Neutral,
        };
        prop_assert_eq!(rev_eff, expected_rev);
    }

    /// Adding a `Const(false)` lock to an unlocked verb can never widen,
    /// while removing it can never narrow; `short_key` produces an exact
    /// 8-character lowercase hex prefix of every probe agent's key.
    #[test]
    fn const_false_narrows_and_short_key_format_invariant(
        verb in arb_verb(),
        probes in prop::collection::vec(arb_facts(), 1..=5),
        ttl in 1u64..=DEFAULT_REVIEW_TTL_SECS,
        now in 0u64..=10_000_000u64,
    ) {
        let empty = DomainLocks::new();
        let mut locked = DomainLocks::new();
        locked.insert(verb, LockExpr::Const(false));

        let add_eff = assess_effect(&empty, &locked, verb, &probes);
        prop_assert_eq!(add_eff, LockEffect::Narrows);
        prop_assert!(add_eff.is_narrowing());
        prop_assert!(!add_eff.is_widening());

        let rem_eff = assess_effect(&locked, &empty, verb, &probes);
        prop_assert_eq!(rem_eff, LockEffect::Widens);
        prop_assert!(rem_eff.is_widening());
        prop_assert!(!rem_eff.is_narrowing());

        for probe in &probes {
            let prefix = short_key(&probe.agent);
            prop_assert_eq!(prefix.len(), 8);
            prop_assert!(prefix.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        }

        let mut queue = ReviewQueue::new(ttl);
        prop_assert!(queue.pending().is_empty());
        prop_assert!(queue.resolutions().is_empty());
        prop_assert!(queue.expire(now).is_empty());
        prop_assert!(queue.request(1).is_none());
        prop_assert!(queue.deny(1, "owner", now).is_err());
    }

    /// `ReviewVerdict` and `ReviewDecision` JSON round-trips preserve exact
    /// variant tags and fields.
    #[test]
    fn owner_review_verdict_and_decision_json_roundtrip(
        request_id in any::<u64>(),
        executed in any::<bool>(),
        approver in "[a-z][a-z0-9_-]{0,15}",
        code in "[a-z][a-z0-9_]{0,15}",
        detail in "[a-zA-Z0-9 _.-]{0,32}",
    ) {
        let verdicts = [
            ReviewVerdict::Executed,
            ReviewVerdict::OwnerApproved {
                request_id,
                approver,
            },
            ReviewVerdict::Refused { code, detail },
        ];
        for v in verdicts {
            let encoded = serde_json::to_string(&v);
            prop_assert!(encoded.is_ok());
            if let Ok(json) = encoded {
                let decoded: Result<ReviewVerdict, _> = serde_json::from_str(&json);
                prop_assert_eq!(decoded.ok(), Some(v));
            }
        }

        let decisions = [
            ReviewDecision::Approved { executed },
            ReviewDecision::Denied,
            ReviewDecision::Expired,
        ];
        for d in decisions {
            let encoded = serde_json::to_string(&d);
            prop_assert!(encoded.is_ok());
            if let Ok(json) = encoded {
                let decoded: Result<ReviewDecision, _> = serde_json::from_str(&json);
                prop_assert_eq!(decoded.ok(), Some(d));
            }
        }
    }
}
