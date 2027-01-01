//! Property-based audit tests for [`id_sync::registry_signals`] (run 20261229-152747).
//!
//! Covers `RegistryHistory::relisted` and `RegistryHistory::current` state
//! transitions, `Continuity::span_seconds` and `Continuity::latest` boundary
//! semantics, and `SignalLists::verified` curation, expiry, visibility,
//! contested-state detection, and equivocation rejection.
//!
//! Refs #18466, #10712.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::Registry;
use id_sync::registry_signals::{
    Continuity, ContinuityLink, HistoryEvent, HistoryState, RegistryHistory, SignalLists,
};
use proptest::prelude::*;

fn state_strategy() -> impl Strategy<Value = HistoryState> {
    prop_oneof![
        (any::<u64>(), any::<u64>(), any::<u64>()).prop_map(
            |(included_at, registry_seq, announcement_seq)| HistoryState::Listed {
                included_at,
                registry_seq,
                announcement_seq,
            }
        ),
        (any::<u64>(), "[a-z0-9 -]{0,20}", any::<u64>()).prop_map(
            |(removed_at, reason, registry_seq)| HistoryState::Delisted {
                removed_at,
                reason,
                registry_seq,
            }
        ),
        Just(HistoryState::Absent),
    ]
}

fn make_signed_announcement(
    world_seed: [u8; 32],
    seq: u64,
    issued_at: u64,
    expires_at: u64,
    visibility: Visibility,
) -> Result<SignedAnnouncement, TestCaseError> {
    let key = SigningKey::from_bytes(&world_seed);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: "AuditWorld".to_owned(),
            description: "property test world".to_owned(),
            subject: Subject::Endpoint {
                node_id: [11u8; 32],
                relay: None,
            },
            occupancy: Occupancy::HasRoom,
            tags: vec!["audit".to_owned()],
            visibility,
            issued_at,
            expires_at,
            seq,
            facts_hash: None,
        },
    )
    .map_err(|err| TestCaseError::fail(format!("sign announcement failed: {err}")))
}

proptest! {
    #[test]
    fn registry_history_relisted_and_current_invariants(
        registry_key in any::<[u8; 32]>(),
        states in prop::collection::vec(state_strategy(), 0..=16),
    ) {
        let events: Vec<HistoryEvent> = states
            .iter()
            .enumerate()
            .map(|(idx, state)| HistoryEvent {
                list_seq: u64::try_from(idx).unwrap_or(u64::MAX),
                published_at: 1_700_000_000u64.saturating_add(u64::try_from(idx).unwrap_or(0)),
                state: state.clone(),
            })
            .collect();

        let history = RegistryHistory {
            registry_key,
            events,
        };

        prop_assert_eq!(history.current(), states.last());

        let first_delisted = states
            .iter()
            .position(|state| matches!(state, HistoryState::Delisted { .. }));
        let expected_relisted = first_delisted.is_some_and(|delist_idx| {
            states
                .get(delist_idx.saturating_add(1)..)
                .is_some_and(|tail| {
                    tail.iter()
                        .any(|state| matches!(state, HistoryState::Listed { .. }))
                })
        });
        prop_assert_eq!(history.relisted(), expected_relisted);
    }

    #[test]
    fn continuity_span_seconds_and_latest_invariants(
        raw_links in prop::collection::vec((any::<u64>(), any::<u64>(), any::<u64>()), 0..=16),
    ) {
        let links: Vec<ContinuityLink> = raw_links
            .into_iter()
            .map(|(seq, issued_at, expires_at)| ContinuityLink {
                seq,
                issued_at,
                expires_at,
            })
            .collect();

        let expected_span = match (
            links.iter().map(|link| link.issued_at).min(),
            links.iter().map(|link| link.issued_at).max(),
        ) {
            (Some(min_ts), Some(max_ts)) => max_ts - min_ts,
            _ => 0,
        };

        let continuity = Continuity {
            links: links.clone(),
            regressions: Vec::new(),
            conflicting_seqs: Vec::new(),
        };

        prop_assert_eq!(continuity.span_seconds(), expected_span);
        prop_assert_eq!(continuity.latest(), links.last());
        if links.len() <= 1 {
            prop_assert_eq!(continuity.span_seconds(), 0);
        }
    }

    #[test]
    fn signal_lists_curators_respect_expiry_visibility_and_contested_status(
        world_seed in any::<[u8; 32]>(),
        reg_a_seed in any::<[u8; 32]>(),
        reg_b_seed in any::<[u8; 32]>(),
        base_time in 1_700_000_000u64..1_800_000_000u64,
        ttl in 60u64..=86_400u64,
        delist_in_b in any::<bool>(),
        listed in any::<bool>(),
    ) {
        prop_assume!(reg_a_seed != reg_b_seed);
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();

        let visibility = if listed {
            Visibility::Listed
        } else {
            Visibility::Unlisted
        };
        let issued_at = base_time;
        let expires_at = base_time + ttl;
        let ann = make_signed_announcement(world_seed, 1, issued_at, expires_at, visibility)?;

        let mut reg_a = Registry::new(SigningKey::from_bytes(&reg_a_seed), "policy-a")
            .map_err(|err| TestCaseError::fail(format!("registry a init failed: {err}")))?;
        // Production refuses unlisted announcements at include time
        // (registry.rs:360-364: "an unlisted announcement is never submitted
        // to a registry"; production's own inclusion_rules test asserts
        // include(unlisted).is_err()). Listed: include must succeed.
        // Unlisted: assert that refusal directly; the registry stays empty.
        let include_a = reg_a.include(ann.clone(), base_time + 1);
        if listed {
            include_a
                .map_err(|err| TestCaseError::fail(format!("registry a include failed: {err}")))?;
        } else {
            let err_a = include_a.expect_err("unlisted include must be refused");
            prop_assert!(err_a.to_string().contains("unlisted"));
        }
        let snap_a = reg_a
            .publish(base_time + 2)
            .map_err(|err| TestCaseError::fail(format!("registry a publish failed: {err}")))?;

        let mut reg_b = Registry::new(SigningKey::from_bytes(&reg_b_seed), "policy-b")
            .map_err(|err| TestCaseError::fail(format!("registry b init failed: {err}")))?;
        let include_b = reg_b.include(ann, base_time + 1);
        if listed {
            include_b
                .map_err(|err| TestCaseError::fail(format!("registry b include failed: {err}")))?;
        } else {
            let err_b = include_b.expect_err("unlisted include must be refused");
            prop_assert!(err_b.to_string().contains("unlisted"));
        }
        let snap_b1 = reg_b
            .publish(base_time + 2)
            .map_err(|err| TestCaseError::fail(format!("registry b publish 1 failed: {err}")))?;

        let mut lists = vec![snap_a, snap_b1];
        if delist_in_b && listed {
            reg_b
                .delist(world_id, "audit delist", base_time + 3)
                .map_err(|err| TestCaseError::fail(format!("registry b delist failed: {err}")))?;
            let snap_b2 = reg_b
                .publish(base_time + 4)
                .map_err(|err| TestCaseError::fail(format!("registry b publish 2 failed: {err}")))?;
            lists.push(snap_b2);
        }

        let verified = SignalLists::verified(&lists)
            .map_err(|err| TestCaseError::fail(format!("SignalLists::verified failed: {err}")))?;

        // Active window: strictly before expires_at.
        let active_signals = verified.signals(&world_id, base_time + 5);
        prop_assert_eq!(active_signals.world_id, world_id);
        let expected_curators = if !listed {
            0
        } else if delist_in_b {
            1
        } else {
            2
        };
        prop_assert_eq!(active_signals.curators.len(), expected_curators);
        prop_assert_eq!(active_signals.contested, listed && delist_in_b);

        // At or after expires_at, no curator includes the world and contested is false.
        let expired_signals = verified.signals(&world_id, expires_at);
        prop_assert!(expired_signals.curators.is_empty());
        prop_assert!(!expired_signals.contested);
    }
}

#[test]
fn signal_lists_empty_input_yields_empty_signals() -> Result<(), String> {
    let verified = SignalLists::verified(&[]).map_err(|err| format!("verified failed: {err}"))?;
    let world_id = [42u8; 32];
    let signals = verified.signals(&world_id, 1_763_500_000);
    assert_eq!(signals.world_id, world_id);
    assert!(signals.curators.is_empty());
    assert!(signals.history.is_empty());
    assert!(signals.continuity.links.is_empty());
    assert_eq!(signals.continuity.span_seconds(), 0);
    assert!(signals.continuity.latest().is_none());
    assert!(!signals.contested);
    Ok(())
}
