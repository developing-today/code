//! Property-based audit tests for `id_worlds::world::clock`.
//!
//! Verifies `ManualClock` wall-clock and monotonic lockstep advancement,
//! zero-step idempotence, `u64::MAX` wall-clock saturation via `now_ms`,
//! shared `Arc<ManualClock>` visibility through `Arc<dyn Clock>`, and
//! `SystemClock` monotonic non-decreasing behavior.

use std::sync::Arc;
use std::time::Duration;

use id_worlds::world::{Clock, ManualClock, SystemClock};
use proptest::prelude::*;

proptest! {
    #[test]
    fn manual_clock_lockstep_advancement_through_trait_object(
        epoch_ms in any::<u64>(),
        steps in prop::collection::vec(0_u64..100_000_000, 0..32),
    ) {
        let manual = Arc::new(ManualClock::new(epoch_ms));
        let dyn_clock: Arc<dyn Clock> = Arc::clone(&manual) as Arc<dyn Clock>;

        let start_instant = dyn_clock.now_instant();
        prop_assert_eq!(dyn_clock.now_ms(), epoch_ms);

        let mut total_offset: u64 = 0;
        let mut prev_ms = epoch_ms;
        let mut prev_instant = start_instant;

        for step in steps {
            manual.advance(step);
            total_offset = total_offset.saturating_add(step);

            let now_ms = dyn_clock.now_ms();
            let now_instant = dyn_clock.now_instant();

            prop_assert_eq!(now_ms, epoch_ms.saturating_add(total_offset));
            prop_assert!(now_ms >= prev_ms);
            prop_assert!(now_instant >= prev_instant);
            prop_assert_eq!(
                now_instant.duration_since(start_instant),
                Duration::from_millis(total_offset)
            );

            prev_ms = now_ms;
            prev_instant = now_instant;
        }
    }

    #[test]
    fn manual_clock_zero_advance_is_noop_and_wall_clock_saturates(
        epoch_ms in (u64::MAX - 10_000)..=u64::MAX,
        step_ms in 0_u64..100_000,
    ) {
        let clock = ManualClock::new(epoch_ms);
        let t0_ms = clock.now_ms();
        let t0_inst = clock.now_instant();

        clock.advance(0);
        prop_assert_eq!(clock.now_ms(), t0_ms);
        prop_assert_eq!(clock.now_instant(), t0_inst);

        clock.advance(step_ms);
        prop_assert_eq!(clock.now_ms(), epoch_ms.saturating_add(step_ms));
        prop_assert_eq!(
            clock.now_instant().duration_since(t0_inst),
            Duration::from_millis(step_ms)
        );
    }

    #[test]
    fn system_clock_is_monotonic_and_non_zero_wall_time(_dummy in 0_u8..4) {
        let sys = SystemClock;
        let i1 = sys.now_instant();
        let m1 = sys.now_ms();
        let i2 = sys.now_instant();

        prop_assert!(i2 >= i1);
        prop_assert!(m1 > 0);
    }
}
