//! Property-based tests for `world_dev` (`Debouncer`, `declared_platform_path`)
//! and `world::actor::command` audit wave 48 (Refs #20785).

#[cfg(feature = "sandbox-exec")]
mod world_dev_props {
    use id_worlds::world_dev::{
        DEFAULT_WATCH_DEBOUNCE_MS, DEV_WORLD_ID, Debouncer, MAX_WATCH_CYCLES,
        MAX_WATCH_DEBOUNCE_MS, declared_platform_path,
    };
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn debouncer_coalesces_bursts_and_respects_quiet_window(
            window_ms in 1u64..MAX_WATCH_DEBOUNCE_MS,
            t0 in 0u64..1_000_000,
            burst_len in 1usize..16,
            step_ms in 0u64..50,
        ) {
            prop_assert!(!DEV_WORLD_ID.is_empty());
            prop_assert!(DEFAULT_WATCH_DEBOUNCE_MS <= MAX_WATCH_DEBOUNCE_MS);
            prop_assert!(MAX_WATCH_CYCLES > 0);

            let mut d = Debouncer::new(window_ms);
            prop_assert!(!d.is_pending());
            prop_assert!(!d.due(t0));
            prop_assert_eq!(d.take(), 0);
            prop_assert_eq!(d.total_coalesced(), 0);

            let mut last_t = t0;
            for i in 0..burst_len {
                last_t = t0.saturating_add(u64::try_from(i).unwrap_or(0).saturating_mul(step_ms));
                d.note_event(last_t);
            }
            prop_assert!(d.is_pending());
            prop_assert!(!d.due(last_t.saturating_add(window_ms - 1)));
            prop_assert!(d.due(last_t.saturating_add(window_ms)));

            let taken = d.take();
            prop_assert_eq!(taken, burst_len);
            prop_assert!(!d.is_pending());
            prop_assert_eq!(d.total_coalesced(), burst_len - 1);
        }

        #[test]
        fn debouncer_max_wait_bounds_starvation(
            window_ms in 10u64..5_000,
            max_wait_ms in 1u64..5_000,
            t0 in 0u64..1_000_000,
        ) {
            let mut d = Debouncer::new(window_ms);
            d.note_event(t0);
            let deadline = t0.saturating_add(max_wait_ms);
            // Continuous events cannot prevent due_with_max_wait from firing at t0 + max_wait_ms.
            d.note_event(deadline);
            prop_assert!(d.due_with_max_wait(deadline, max_wait_ms));
        }

        #[test]
        fn declared_platform_path_ignores_non_platform_headers(
            ident in "[a-z][a-z0-9_]{1,16}",
        ) {
            let plain = format!("app [{ident}] {{ pf: \"{ident}\" }}");
            let _ = declared_platform_path(&plain);
            prop_assert!(declared_platform_path("").is_none());
            prop_assert!(
                declared_platform_path(&format!("// comment {}", ident)).is_none(),
                "comment header must not declare a platform for identifier {}",
                ident,
            );
        }
    }
}
