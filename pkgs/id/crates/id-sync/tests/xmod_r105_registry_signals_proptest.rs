//! Property-based tests for `id_sync::registry_signals` (Run 105).
//!
//! Covers `RegistryHistory::relisted`/`current` state-machine invariants,
//! `Continuity::span_seconds`/`latest` overflow-free boundary behavior, and
//! `SignalLists::verified`/`signals` permutation invariance, `contested` flag
//! equivalence, and announcement text-insensitivity.
//!
//! Refs #4406, #18466

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::Registry;
use id_sync::registry_signals::{
    Continuity, ContinuityLink, HistoryEvent, HistoryState, RegistryHistory, SignalLists,
};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_763_600_000;

fn arb_history_state() -> impl Strategy<Value = HistoryState> {
    prop_oneof![
        (any::<u64>(), any::<u64>(), any::<u64>()).prop_map(
            |(included_at, registry_seq, announcement_seq)| HistoryState::Listed {
                included_at,
                registry_seq,
                announcement_seq,
            }
        ),
        (any::<u64>(), "[a-z0-9 _-]{0,32}", any::<u64>()).prop_map(
            |(removed_at, reason, registry_seq)| HistoryState::Delisted {
                removed_at,
                reason,
                registry_seq,
            }
        ),
        Just(HistoryState::Absent),
    ]
}

fn arb_history_event() -> impl Strategy<Value = HistoryEvent> {
    (any::<u64>(), any::<u64>(), arb_history_state()).prop_map(|(list_seq, published_at, state)| {
        HistoryEvent {
            list_seq,
            published_at,
            state,
        }
    })
}

fn arb_continuity_link() -> impl Strategy<Value = ContinuityLink> {
    (any::<u64>(), any::<u64>(), any::<u64>()).prop_map(|(seq, issued_at, expires_at)| {
        ContinuityLink {
            seq,
            issued_at,
            expires_at,
        }
    })
}

fn sign_announcement(
    world_seed: u8,
    seq: u64,
    issued_at: u64,
    expires_at: u64,
    name: String,
    description: String,
    tags: Vec<String>,
) -> Result<SignedAnnouncement, TestCaseError> {
    let key = SigningKey::from_bytes(&[world_seed; 32]);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name,
            description,
            subject: Subject::Endpoint {
                node_id: [world_seed; 32],
                relay: None,
            },
            occupancy: Occupancy::HasRoom,
            tags,
            visibility: Visibility::Listed,
            issued_at,
            expires_at,
            seq,
            facts_hash: None,
        },
    )
    .map_err(|err| TestCaseError::fail(format!("failed to sign announcement: {err}")))
}

proptest! {
    /// `RegistryHistory::relisted` is true iff a `Delisted` event strictly
    /// precedes a `Listed` event, and `current` always matches the final state.
    #[test]
    fn prop_registry_history_relisted_and_current(
        registry_key in any::<[u8; 32]>(),
        events in prop::collection::vec(arb_history_event(), 0..=24),
    ) {
        let history = RegistryHistory {
            registry_key,
            events: events.clone(),
        };
        let expected_relisted = events.iter().enumerate().any(|(i, ev)| {
            matches!(ev.state, HistoryState::Delisted { .. })
                && events[i + 1..]
                    .iter()
                    .any(|later| matches!(later.state, HistoryState::Listed { .. }))
        });
        prop_assert_eq!(history.relisted(), expected_relisted);
        prop_assert_eq!(history.current(), events.last().map(|ev| &ev.state));
    }

    /// `Continuity::span_seconds` equals `max(issued_at) - min(issued_at)` (or
    /// `0` when fewer than two links exist), handles `0`/`u64::MAX` cleanly,
    /// is invariant under link reversal, and `latest()` returns the last link.
    #[test]
    fn prop_continuity_span_seconds_and_latest(
        links in prop::collection::vec(arb_continuity_link(), 0..=24),
    ) {
        let continuity = Continuity {
            links: links.clone(),
            regressions: Vec::new(),
            conflicting_seqs: Vec::new(),
        };
        let expected_span = match (
            links.iter().map(|l| l.issued_at).min(),
            links.iter().map(|l| l.issued_at).max(),
        ) {
            (Some(min_t), Some(max_t)) => max_t - min_t,
            _ => 0,
        };
        prop_assert_eq!(continuity.span_seconds(), expected_span);
        if links.len() < 2 {
            prop_assert_eq!(continuity.span_seconds(), 0);
        }
        prop_assert_eq!(continuity.latest(), links.last());

        let mut reversed_links = links;
        reversed_links.reverse();
        let reversed = Continuity {
            links: reversed_links,
            regressions: Vec::new(),
            conflicting_seqs: Vec::new(),
        };
        prop_assert_eq!(reversed.span_seconds(), expected_span);
    }

    /// `SignalLists::signals` is invariant under snapshot ordering, marks a
    /// world `contested` iff one curator lists it while another's newest
    /// snapshot delists it, and is insensitive to announcement marketing text.
    #[test]
    fn prop_signals_permutation_contested_and_text_insensitivity(
        seq in 1_u64..=100,
        ttl in 600_u64..=86_400,
        alt_name in "[A-Za-z0-9 ]{1,24}",
        alt_desc in "[A-Za-z0-9 !?]{0,40}",
        delist_second in any::<bool>(),
    ) {
        let world_seed = 42_u8;
        let world_id = SigningKey::from_bytes(&[world_seed; 32])
            .verifying_key()
            .to_bytes();

        let ann_a = sign_announcement(
            world_seed,
            seq,
            BASE_NOW - 120,
            BASE_NOW + ttl,
            "world-alpha".to_owned(),
            "plain description".to_owned(),
            vec!["a".to_owned()],
        )?;
        let ann_b = sign_announcement(
            world_seed,
            seq,
            BASE_NOW - 120,
            BASE_NOW + ttl,
            alt_name,
            alt_desc,
            vec!["most-popular-10000-joins".to_owned()],
        )?;

        let Ok(mut reg1) = Registry::new(SigningKey::from_bytes(&[1_u8; 32]), "open-a") else {
            return Err(TestCaseError::fail("Registry::new failed for reg1"));
        };
        let Ok(mut reg2) = Registry::new(SigningKey::from_bytes(&[2_u8; 32]), "open-b") else {
            return Err(TestCaseError::fail("Registry::new failed for reg2"));
        };

        if reg1.include(ann_a.clone(), BASE_NOW - 60).is_err() {
            return Err(TestCaseError::fail("reg1.include failed"));
        }
        let Ok(s1) = reg1.publish(BASE_NOW) else {
            return Err(TestCaseError::fail("reg1.publish failed"));
        };

        if reg2.include(ann_a, BASE_NOW - 60).is_err() {
            return Err(TestCaseError::fail("reg2.include failed"));
        }
        let Ok(s2_listed) = reg2.publish(BASE_NOW) else {
            return Err(TestCaseError::fail("reg2.publish listed failed"));
        };

        let mut lists_fwd = vec![s1.clone(), s2_listed.clone()];
        if delist_second {
            if reg2.delist(world_id, "policy", BASE_NOW + 10).is_err() {
                return Err(TestCaseError::fail("reg2.delist failed"));
            }
            let Ok(s2_delisted) = reg2.publish(BASE_NOW + 20) else {
                return Err(TestCaseError::fail("reg2.publish delisted failed"));
            };
            lists_fwd.push(s2_delisted);
        }

        let mut lists_rev = lists_fwd.clone();
        lists_rev.reverse();

        let Ok(v_fwd) = SignalLists::verified(&lists_fwd) else {
            return Err(TestCaseError::fail("SignalLists::verified forward failed"));
        };
        let Ok(v_rev) = SignalLists::verified(&lists_rev) else {
            return Err(TestCaseError::fail("SignalLists::verified reverse failed"));
        };

        let sig_fwd = v_fwd.signals(&world_id, BASE_NOW + 30);
        let sig_rev = v_rev.signals(&world_id, BASE_NOW + 30);
        prop_assert_eq!(&sig_fwd, &sig_rev);
        prop_assert_eq!(sig_fwd.contested, delist_second);
        prop_assert_eq!(sig_fwd.curators.len(), if delist_second { 1 } else { 2 });

        // Compare single-registry signals with different announcement text.
        let Ok(mut reg_text) = Registry::new(SigningKey::from_bytes(&[1_u8; 32]), "open-a") else {
            return Err(TestCaseError::fail("Registry::new failed for reg_text"));
        };
        if reg_text.include(ann_b, BASE_NOW - 60).is_err() {
            return Err(TestCaseError::fail("reg_text.include failed"));
        }
        let Ok(s1_text) = reg_text.publish(BASE_NOW) else {
            return Err(TestCaseError::fail("reg_text.publish failed"));
        };
        let Ok(v_orig) = SignalLists::verified(std::slice::from_ref(&s1)) else {
            return Err(TestCaseError::fail("SignalLists::verified orig failed"));
        };
        let Ok(v_text) = SignalLists::verified(std::slice::from_ref(&s1_text)) else {
            return Err(TestCaseError::fail("SignalLists::verified text failed"));
        };
        prop_assert_eq!(
            v_orig.signals(&world_id, BASE_NOW + 30),
            v_text.signals(&world_id, BASE_NOW + 30)
        );
    }
}
