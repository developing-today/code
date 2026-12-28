#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_sync::federation::slices::b03_replay_guard::{
    Binding, EventId, FreshnessWindow, LogicalTime, PresentedEvent, ReplayError, ReplayGuard,
};
use proptest::prelude::*;

fn event_id_from_tag(tag: u8) -> EventId {
    [tag; 32]
}

#[derive(Debug, Clone)]
struct Step {
    id_tag: u8,
    payload_tag: u8,
    issued_offset: i16,
    now_delta: i16,
}

fn step_strategy() -> impl Strategy<Value = Step> {
    (
        0u8..=8u8,
        0u8..=4u8,
        -40i16..=40i16,
        -5i16..=25i16,
    )
        .prop_map(|(id_tag, payload_tag, issued_offset, now_delta)| Step {
            id_tag,
            payload_tag,
            issued_offset,
            now_delta,
        })
}

proptest! {
    #[test]
    fn freshness_window_fresh_until_saturates(
        max_age in any::<u64>(),
        max_future_skew in any::<u64>(),
        issued_at in any::<u64>(),
    ) {
        let win = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        prop_assert_eq!(win.fresh_until(issued_at), issued_at.saturating_add(max_age));
    }

    #[test]
    fn malformed_zero_event_id_never_mutates_clock_or_ledger(
        max_age in 0u64..1_000u64,
        max_future_skew in 0u64..100u64,
        capacity in 0usize..16usize,
        payload_digest in any::<[u8; 32]>(),
        issued_at in any::<u64>(),
        now in any::<u64>(),
    ) {
        let win = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(win, capacity);
        let event = PresentedEvent {
            event_id: [0u8; 32],
            payload_digest,
            issued_at,
        };
        let err = guard.admit(event, now).unwrap_err();
        prop_assert_eq!(err.clone(), ReplayError::MalformedEnvelope { event_id: [0u8; 32] });
        prop_assert_eq!(err.as_str(), "malformed_envelope");
        prop_assert!(!err.is_capacity_or_clock_fault());
        prop_assert_eq!(guard.highest_now(), None);
        prop_assert_eq!(guard.ledger_len(), 0);
        prop_assert_eq!(guard.capacity(), capacity);
        prop_assert_eq!(guard.remaining_capacity(), capacity);
    }

    #[test]
    fn replay_guard_state_machine_matches_reference_model(
        max_age in 1u64..=30u64,
        max_future_skew in 0u64..=10u64,
        capacity in 0usize..=5usize,
        steps in proptest::collection::vec(step_strategy(), 1..60),
    ) {
        let win = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(win, capacity);
        let mut model_ledger: BTreeMap<EventId, Binding> = BTreeMap::new();
        let mut model_highest_now: Option<LogicalTime> = None;
        let mut cursor_now: i64 = 1_000;

        for step in steps {
            cursor_now = (cursor_now + i64::from(step.now_delta)).max(100);
            let now = u64::try_from(cursor_now).unwrap();
            let issued_at = u64::try_from((cursor_now + i64::from(step.issued_offset)).max(0)).unwrap();
            let event = PresentedEvent {
                event_id: event_id_from_tag(step.id_tag),
                payload_digest: [step.payload_tag; 32],
                issued_at,
            };

            let got = guard.admit(event, now);

            let expected = if event.event_id == [0u8; 32] {
                Err(ReplayError::MalformedEnvelope {
                    event_id: event.event_id,
                })
            } else if let Some(highest) = model_highest_now.filter(|&h| now < h) {
                Err(ReplayError::ClockRegressed {
                    highest_now: highest,
                    now,
                })
            } else {
                model_highest_now = Some(now);
                model_ledger.retain(|_, b| now <= win.fresh_until(b.issued_at));

                if event.issued_at > now.saturating_add(win.max_future_skew) {
                    Err(ReplayError::NotYetValid {
                        issued_at: event.issued_at,
                        now,
                        max_future_skew: win.max_future_skew,
                    })
                } else if now > win.fresh_until(event.issued_at) {
                    Err(ReplayError::Expired {
                        issued_at: event.issued_at,
                        now,
                        max_age: win.max_age,
                    })
                } else if let Some(prior) = model_ledger.get(&event.event_id) {
                    if *prior != event.binding() {
                        Err(ReplayError::BindingConflict {
                            event_id: event.event_id,
                            first_seen_at: prior.issued_at,
                        })
                    } else {
                        Err(ReplayError::Replay {
                            event_id: event.event_id,
                            first_seen_at: prior.issued_at,
                        })
                    }
                } else if model_ledger.len() >= capacity {
                    Err(ReplayError::LedgerSaturated { capacity })
                } else {
                    model_ledger.insert(event.event_id, event.binding());
                    Ok(id_sync::federation::slices::b03_replay_guard::Accepted {
                        event_id: event.event_id,
                        payload_digest: event.payload_digest,
                        issued_at: event.issued_at,
                        fresh_until: win.fresh_until(event.issued_at),
                    })
                }
            };

            prop_assert_eq!(&got, &expected);
            if let Err(err) = &got {
                prop_assert!(!err.as_str().is_empty());
                prop_assert!(!err.to_string().is_empty());
                let expected_fault = matches!(
                    err,
                    ReplayError::LedgerSaturated { .. } | ReplayError::ClockRegressed { .. }
                );
                prop_assert_eq!(err.is_capacity_or_clock_fault(), expected_fault);
            }

            prop_assert_eq!(guard.window(), win);
            prop_assert_eq!(guard.highest_now(), model_highest_now);
            prop_assert_eq!(guard.ledger_len(), model_ledger.len());
            prop_assert_eq!(guard.remaining_capacity(), capacity.saturating_sub(model_ledger.len()));
            prop_assert_eq!(guard.is_saturated(), model_ledger.len() >= capacity);
            for tag in 1u8..=8u8 {
                let id = event_id_from_tag(tag);
                prop_assert_eq!(guard.contains(&id), model_ledger.contains_key(&id));
            }
        }
    }
}
