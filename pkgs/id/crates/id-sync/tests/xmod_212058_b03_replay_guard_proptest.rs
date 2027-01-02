#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Property-based invariants for `id_sync::federation::slices::b03_replay_guard`
//! (Refs #10206, #9110, #4406).
//!
//! Strictly additive integration test suite with zero fallible-aborting helpers.
//! Covers null-ID rejection, monotonic clock regression fail-closed behavior,
//! inclusive freshness window boundaries and `u64::MAX` saturation, replay vs.
//! binding-conflict discrimination, finite-capacity saturation and pruning
//! recovery, zero-capacity guards, strict check precedence, and randomized
//! monotonic trace at-most-once / observability invariants.

use std::collections::BTreeMap;

use id_sync::federation::slices::b03_replay_guard::{
    Accepted, EventId, FreshnessWindow, LogicalTime, PayloadId, PresentedEvent, ReplayError,
    ReplayGuard,
};
use proptest::prelude::*;

fn nonzero_event_id(mut id: EventId) -> EventId {
    if id == [0u8; 32] {
        id[0] = 1;
    }
    id
}

fn distinct_event_id(base: EventId, salt: u8) -> EventId {
    let mut id = nonzero_event_id(base);
    let tweak = if salt == 0 { 1 } else { salt };
    id[0] = id[0].wrapping_add(tweak);
    if id == [0u8; 32] {
        id[1] ^= 0x5A;
    }
    id
}

fn distinct_payload(mut payload: PayloadId) -> PayloadId {
    payload[0] ^= 0xFF;
    payload
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_malformed_null_event_id_rejected_without_clock_or_ledger_mutation(
        max_age in 0u64..10_000,
        max_future_skew in 0u64..1_000,
        capacity in 0usize..16,
        payload_digest in any::<PayloadId>(),
        issued_at in any::<LogicalTime>(),
        now in any::<LogicalTime>(),
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, capacity);
        let null_event = PresentedEvent {
            event_id: [0u8; 32],
            payload_digest,
            issued_at,
        };

        let res = guard.admit(null_event, now);
        prop_assert_eq!(
            res.clone(),
            Err(ReplayError::MalformedEnvelope { event_id: [0u8; 32] })
        );
        if let Err(err) = res {
            prop_assert_eq!(err.as_str(), "malformed_envelope");
            prop_assert!(!err.is_capacity_or_clock_fault());
            prop_assert!(!err.to_string().is_empty());
        }
        prop_assert_eq!(guard.highest_now(), None);
        prop_assert_eq!(guard.ledger_len(), 0);
        prop_assert!(!guard.contains(&[0u8; 32]));
    }

    #[test]
    fn prop_clock_regression_fails_closed_without_mutation(
        max_age in 10u64..5_000,
        max_future_skew in 0u64..500,
        capacity in 1usize..8,
        raw_id1 in any::<EventId>(),
        raw_id2 in any::<EventId>(),
        payload1 in any::<PayloadId>(),
        payload2 in any::<PayloadId>(),
        t1 in 1u64..50_000,
        back_step in 1u64..50_000,
        issued_at2 in any::<LogicalTime>(),
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, capacity);
        let id1 = nonzero_event_id(raw_id1);
        let id2 = nonzero_event_id(raw_id2);
        let e1 = PresentedEvent {
            event_id: id1,
            payload_digest: payload1,
            issued_at: t1,
        };
        prop_assert!(guard.admit(e1, t1).is_ok());
        prop_assert_eq!(guard.highest_now(), Some(t1));
        prop_assert_eq!(guard.ledger_len(), 1);

        let regressed_now = t1.saturating_sub(back_step);
        prop_assume!(regressed_now < t1);

        let e2 = PresentedEvent {
            event_id: id2,
            payload_digest: payload2,
            issued_at: issued_at2,
        };
        let res = guard.admit(e2, regressed_now);
        prop_assert_eq!(
            res.clone(),
            Err(ReplayError::ClockRegressed {
                highest_now: t1,
                now: regressed_now,
            })
        );
        if let Err(err) = res {
            prop_assert_eq!(err.as_str(), "clock_regressed");
            prop_assert!(err.is_capacity_or_clock_fault());
            prop_assert!(!err.to_string().is_empty());
        }
        prop_assert_eq!(guard.highest_now(), Some(t1));
        prop_assert_eq!(guard.ledger_len(), 1);
        prop_assert!(guard.contains(&id1));
    }

    #[test]
    fn prop_freshness_window_inclusive_boundaries_and_u64_max_saturation(
        max_age in 0u64..10_000,
        max_future_skew in 0u64..1_000,
        now in 10_000u64..100_000,
        raw_id in any::<EventId>(),
        payload in any::<PayloadId>(),
        max_tail in 0u64..500,
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let id_future_ok = distinct_event_id(raw_id, 1);
        let id_future_bad = distinct_event_id(raw_id, 2);
        let id_age_ok = distinct_event_id(raw_id, 3);
        let id_age_bad = distinct_event_id(raw_id, 4);
        let id_sat = distinct_event_id(raw_id, 5);

        // Inclusive upper bound on future skew.
        let mut g1 = ReplayGuard::new(window, 4);
        let at_skew = now.saturating_add(max_future_skew);
        let ok_skew = g1.admit(
            PresentedEvent {
                event_id: id_future_ok,
                payload_digest: payload,
                issued_at: at_skew,
            },
            now,
        );
        prop_assert_eq!(
            ok_skew,
            Ok(Accepted {
                event_id: id_future_ok,
                payload_digest: payload,
                issued_at: at_skew,
                fresh_until: window.fresh_until(at_skew),
            })
        );

        // One second past max_future_skew -> NotYetValid.
        let past_skew = at_skew.saturating_add(1);
        let bad_skew = g1.admit(
            PresentedEvent {
                event_id: id_future_bad,
                payload_digest: payload,
                issued_at: past_skew,
            },
            now,
        );
        prop_assert_eq!(
            bad_skew.clone(),
            Err(ReplayError::NotYetValid {
                issued_at: past_skew,
                now,
                max_future_skew,
            })
        );
        if let Err(err) = bad_skew {
            prop_assert_eq!(err.as_str(), "not_yet_valid");
            prop_assert!(!err.is_capacity_or_clock_fault());
        }

        // Inclusive upper bound on age: issued_at = now - max_age.
        let mut g2 = ReplayGuard::new(window, 4);
        let oldest_ok = now.saturating_sub(max_age);
        prop_assert_eq!(window.fresh_until(oldest_ok), now);
        let age_ok_admitted = g2
            .admit(
                PresentedEvent {
                    event_id: id_age_ok,
                    payload_digest: payload,
                    issued_at: oldest_ok,
                },
                now,
            )
            .is_ok();
        prop_assert!(age_ok_admitted);

        // One second older than max_age -> Expired.
        if oldest_ok > 0 {
            let too_old = oldest_ok.saturating_sub(1);
            let bad_old = g2.admit(
                PresentedEvent {
                    event_id: id_age_bad,
                    payload_digest: payload,
                    issued_at: too_old,
                },
                now,
            );
            prop_assert_eq!(
                bad_old.clone(),
                Err(ReplayError::Expired {
                    issued_at: too_old,
                    now,
                    max_age,
                })
            );
            if let Err(err) = bad_old {
                prop_assert_eq!(err.as_str(), "expired");
                prop_assert!(!err.is_capacity_or_clock_fault());
            }
        }

        // u64::MAX saturation in fresh_until keeps event fresh at now == u64::MAX.
        let sat_window = FreshnessWindow {
            max_age: max_tail.saturating_add(1),
            max_future_skew: 0,
        };
        let issued_near_max = u64::MAX.saturating_sub(max_tail);
        prop_assert_eq!(sat_window.fresh_until(issued_near_max), u64::MAX);
        let mut g_sat = ReplayGuard::new(sat_window, 2);
        prop_assert_eq!(
            g_sat.admit(
                PresentedEvent {
                    event_id: id_sat,
                    payload_digest: payload,
                    issued_at: issued_near_max,
                },
                u64::MAX,
            ),
            Ok(Accepted {
                event_id: id_sat,
                payload_digest: payload,
                issued_at: issued_near_max,
                fresh_until: u64::MAX,
            })
        );
    }

    #[test]
    fn prop_replay_vs_binding_conflict_and_distinct_id_same_payload(
        max_age in 5u64..2_000,
        max_future_skew in 0u64..500,
        issued_at in 1_000u64..50_000,
        advance in 0u64..2_000,
        raw_id1 in any::<EventId>(),
        salt in 1u8..=255u8,
        payload1 in any::<PayloadId>(),
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, 4);
        let id1 = nonzero_event_id(raw_id1);
        let id2 = distinct_event_id(id1, salt);
        prop_assume!(id1 != id2);

        let e1 = PresentedEvent {
            event_id: id1,
            payload_digest: payload1,
            issued_at,
        };
        prop_assert!(guard.admit(e1, issued_at).is_ok());

        let now2 = issued_at.saturating_add(advance % max_age);
        // Exact same envelope -> Replay.
        let rep = guard.admit(e1, now2);
        prop_assert_eq!(
            rep.clone(),
            Err(ReplayError::Replay {
                event_id: id1,
                first_seen_at: issued_at,
            })
        );
        if let Err(err) = rep {
            prop_assert_eq!(err.as_str(), "replay");
            prop_assert!(!err.is_capacity_or_clock_fault());
        }

        // Same ID with altered payload digest -> BindingConflict.
        let conflict_payload = guard.admit(
            PresentedEvent {
                event_id: id1,
                payload_digest: distinct_payload(payload1),
                issued_at,
            },
            now2,
        );
        prop_assert_eq!(
            conflict_payload.clone(),
            Err(ReplayError::BindingConflict {
                event_id: id1,
                first_seen_at: issued_at,
            })
        );
        if let Err(err) = conflict_payload {
            prop_assert_eq!(err.as_str(), "binding_conflict");
            prop_assert!(!err.is_capacity_or_clock_fault());
        }

        // Same ID with altered issued_at (still fresh at now2) -> BindingConflict.
        let alt_issued_at = if now2 > issued_at {
            now2
        } else {
            issued_at.saturating_sub(1)
        };
        if alt_issued_at != issued_at && now2 <= window.fresh_until(alt_issued_at) {
            let conflict_time = guard.admit(
                PresentedEvent {
                    event_id: id1,
                    payload_digest: payload1,
                    issued_at: alt_issued_at,
                },
                now2,
            );
            prop_assert_eq!(
                conflict_time,
                Err(ReplayError::BindingConflict {
                    event_id: id1,
                    first_seen_at: issued_at,
                })
            );
        }

        // Different ID carrying identical payload_digest -> accepted as new assertion.
        let e2 = PresentedEvent {
            event_id: id2,
            payload_digest: payload1,
            issued_at,
        };
        prop_assert!(guard.admit(e2, now2).is_ok());
        prop_assert_eq!(guard.ledger_len(), 2);
        prop_assert!(guard.contains(&id1));
        prop_assert!(guard.contains(&id2));
    }

    #[test]
    fn prop_capacity_saturation_preserves_live_entries_and_pruning_recovers(
        max_age in 1u64..1_000,
        max_future_skew in 0u64..200,
        capacity in 1usize..=6,
        t0 in 1_000u64..20_000,
        payload in any::<PayloadId>(),
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, capacity);

        let mut admitted_ids: Vec<EventId> = Vec::with_capacity(capacity);
        for idx in 1..=capacity {
            let mut id = [0u8; 32];
            id[0] = u8::try_from(idx).unwrap_or(1);
            let ev = PresentedEvent {
                event_id: id,
                payload_digest: payload,
                issued_at: t0,
            };
            prop_assert!(guard.admit(ev, t0).is_ok());
            admitted_ids.push(id);
        }

        prop_assert!(guard.is_saturated());
        prop_assert_eq!(guard.ledger_len(), capacity);
        prop_assert_eq!(guard.remaining_capacity(), 0);

        // New fresh event while saturated -> LedgerSaturated without evicting live entries.
        let mut overflow_id = [0u8; 32];
        overflow_id[0] = 0xFE;
        let sat = guard.admit(
            PresentedEvent {
                event_id: overflow_id,
                payload_digest: payload,
                issued_at: t0,
            },
            t0,
        );
        prop_assert_eq!(sat.clone(), Err(ReplayError::LedgerSaturated { capacity }));
        if let Err(err) = sat {
            prop_assert_eq!(err.as_str(), "ledger_saturated");
            prop_assert!(err.is_capacity_or_clock_fault());
        }
        prop_assert!(!guard.contains(&overflow_id));
        for id in &admitted_ids {
            prop_assert!(guard.contains(id));
        }

        // Advance past fresh_until: old entries prune cleanly and new event is admitted.
        let t_after = window.fresh_until(t0).saturating_add(1);
        let recovered = guard.admit(
            PresentedEvent {
                event_id: overflow_id,
                payload_digest: payload,
                issued_at: t_after,
            },
            t_after,
        );
        prop_assert!(recovered.is_ok());
        prop_assert_eq!(guard.ledger_len(), 1);
        prop_assert!(guard.contains(&overflow_id));

        // Re-presenting any pruned entry is rejected as Expired, never re-admitted.
        for id in &admitted_ids {
            prop_assert!(!guard.contains(id));
            prop_assert_eq!(
                guard.admit(
                    PresentedEvent {
                        event_id: *id,
                        payload_digest: payload,
                        issued_at: t0,
                    },
                    t_after,
                ),
                Err(ReplayError::Expired {
                    issued_at: t0,
                    now: t_after,
                    max_age,
                })
            );
        }
    }

    #[test]
    fn prop_zero_capacity_guard_never_admits_but_enforces_prior_checks(
        max_age in 1u64..500,
        max_future_skew in 0u64..100,
        now in 1_000u64..10_000,
        raw_id in any::<EventId>(),
        payload in any::<PayloadId>(),
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, 0);
        let id = nonzero_event_id(raw_id);

        prop_assert_eq!(guard.capacity(), 0);
        prop_assert_eq!(guard.remaining_capacity(), 0);
        prop_assert!(guard.is_saturated());
        prop_assert_eq!(guard.ledger_len(), 0);

        // Freshness checks run before capacity check.
        let future_ts = now.saturating_add(max_future_skew).saturating_add(1);
        prop_assert_eq!(
            guard.admit(
                PresentedEvent {
                    event_id: id,
                    payload_digest: payload,
                    issued_at: future_ts,
                },
                now,
            ),
            Err(ReplayError::NotYetValid {
                issued_at: future_ts,
                now,
                max_future_skew,
            })
        );

        let expired_ts = now.saturating_sub(max_age).saturating_sub(1);
        prop_assert_eq!(
            guard.admit(
                PresentedEvent {
                    event_id: id,
                    payload_digest: payload,
                    issued_at: expired_ts,
                },
                now,
            ),
            Err(ReplayError::Expired {
                issued_at: expired_ts,
                now,
                max_age,
            })
        );

        // Fresh event hits LedgerSaturated { capacity: 0 }.
        prop_assert_eq!(
            guard.admit(
                PresentedEvent {
                    event_id: id,
                    payload_digest: payload,
                    issued_at: now,
                },
                now,
            ),
            Err(ReplayError::LedgerSaturated { capacity: 0 })
        );
        prop_assert_eq!(guard.ledger_len(), 0);
        prop_assert_eq!(guard.highest_now(), Some(now));
    }

    #[test]
    fn prop_admit_error_precedence_order(
        max_age in 5u64..500,
        max_future_skew in 0u64..100,
        t0 in 2_000u64..20_000,
        raw_id in any::<EventId>(),
        payload in any::<PayloadId>(),
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, 1);
        let id = nonzero_event_id(raw_id);
        let ev = PresentedEvent {
            event_id: id,
            payload_digest: payload,
            issued_at: t0,
        };
        prop_assert!(guard.admit(ev, t0).is_ok());
        prop_assert!(guard.is_saturated());

        // 1. MalformedEnvelope precedes ClockRegressed.
        prop_assert_eq!(
            guard.admit(
                PresentedEvent {
                    event_id: [0u8; 32],
                    payload_digest: payload,
                    issued_at: t0,
                },
                t0.saturating_sub(1),
            ),
            Err(ReplayError::MalformedEnvelope { event_id: [0u8; 32] })
        );

        // 2. ClockRegressed precedes NotYetValid, Expired, Replay, and LedgerSaturated.
        prop_assert_eq!(
            guard.admit(ev, t0.saturating_sub(1)),
            Err(ReplayError::ClockRegressed {
                highest_now: t0,
                now: t0.saturating_sub(1),
            })
        );

        // 3. NotYetValid precedes BindingConflict and LedgerSaturated.
        let too_future = t0.saturating_add(max_future_skew).saturating_add(1);
        prop_assert_eq!(
            guard.admit(
                PresentedEvent {
                    event_id: id,
                    payload_digest: distinct_payload(payload),
                    issued_at: too_future,
                },
                t0,
            ),
            Err(ReplayError::NotYetValid {
                issued_at: too_future,
                now: t0,
                max_future_skew,
            })
        );

        // 4. Replay and BindingConflict precede LedgerSaturated when guard is full.
        prop_assert_eq!(
            guard.admit(ev, t0),
            Err(ReplayError::Replay {
                event_id: id,
                first_seen_at: t0,
            })
        );
        prop_assert_eq!(
            guard.admit(
                PresentedEvent {
                    event_id: id,
                    payload_digest: distinct_payload(payload),
                    issued_at: t0,
                },
                t0,
            ),
            Err(ReplayError::BindingConflict {
                event_id: id,
                first_seen_at: t0,
            })
        );

        // 5. Expired precedes Replay once now advances past fresh_until.
        let t_expired = window.fresh_until(t0).saturating_add(1);
        prop_assert_eq!(
            guard.admit(ev, t_expired),
            Err(ReplayError::Expired {
                issued_at: t0,
                now: t_expired,
                max_age,
            })
        );
    }

    #[test]
    fn prop_random_monotonic_trace_observability_and_at_most_once(
        max_age in 1u64..120,
        max_future_skew in 0u64..30,
        capacity in 1usize..=8,
        start_time in 1_000u64..5_000,
        steps in prop::collection::vec((0u8..10, 0u8..4, -40i64..=40i64, 0u64..40), 1..=40),
    ) {
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, capacity);
        // event_id -> fresh_until of its last admission. The guard prunes
        // an entry once it can no longer be presented fresh, so the same
        // ID may be admitted again only after that instant; while the
        // entry is live a re-presentation is Replay/BindingConflict.
        let mut ever_admitted: BTreeMap<EventId, LogicalTime> = BTreeMap::new();
        let mut now = start_time;

        for (id_tag, payload_tag, issued_offset, dt) in steps {
            now = now.saturating_add(dt);
            let event_id = [id_tag; 32];
            let payload_digest = [payload_tag; 32];
            let issued_at = if issued_offset >= 0 {
                now.saturating_add(issued_offset.unsigned_abs())
            } else {
                now.saturating_sub(issued_offset.unsigned_abs())
            };
            let ev = PresentedEvent {
                event_id,
                payload_digest,
                issued_at,
            };

            match guard.admit(ev, now) {
                Ok(acc) => {
                    prop_assert_ne!(acc.event_id, [0u8; 32]);
                    prop_assert_eq!(acc.payload_digest, payload_digest);
                    prop_assert_eq!(acc.issued_at, issued_at);
                    prop_assert_eq!(acc.fresh_until, window.fresh_until(issued_at));
                    prop_assert!(guard.contains(&acc.event_id));
                    if let Some(prior_fresh_until) =
                        ever_admitted.insert(acc.event_id, acc.fresh_until)
                    {
                        prop_assert!(
                            now > prior_fresh_until,
                            "event_id re-admitted while its prior entry was live"
                        );
                    }
                }
                Err(err) => {
                    prop_assert!(!err.as_str().is_empty());
                    prop_assert!(!err.to_string().is_empty());
                }
            }

            prop_assert_eq!(guard.window(), window);
            prop_assert_eq!(guard.capacity(), capacity);
            prop_assert!(guard.ledger_len() <= capacity);
            prop_assert_eq!(
                guard.remaining_capacity(),
                capacity.saturating_sub(guard.ledger_len())
            );
            prop_assert_eq!(guard.is_saturated(), guard.ledger_len() >= capacity);
            if id_tag != 0 {
                prop_assert_eq!(guard.highest_now(), Some(now));
            }
        }
    }
}
