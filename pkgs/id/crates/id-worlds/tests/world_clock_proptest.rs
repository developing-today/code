//! Property-based tests for `id_worlds::world::clock` (`Clock`, `ManualClock`, `SystemClock`).

use std::sync::Arc;
use std::time::Duration;

use id_worlds::world::{Clock, ManualClock, SystemClock};
use proptest::prelude::*;

proptest! {
    #[test]
    fn manual_clock_starts_at_exact_epoch_and_accumulates_safely(
        epoch_ms in any::<u64>(),
        steps in proptest::collection::vec(0_u64..1_000_000_000_u64, 0..32),
    ) {
        let clock = ManualClock::new(epoch_ms);
        prop_assert_eq!(clock.now_ms(), epoch_ms);
        let base_instant = clock.now_instant();

        let mut total_offset: u64 = 0;
        let mut prev_ms = clock.now_ms();
        let mut prev_instant = base_instant;

        for step in steps {
            clock.advance(step);
            total_offset = total_offset.saturating_add(step);

            let cur_ms = clock.now_ms();
            let cur_instant = clock.now_instant();

            prop_assert_eq!(cur_ms, epoch_ms.saturating_add(total_offset));
            prop_assert!(cur_ms >= prev_ms);
            prop_assert!(cur_instant >= prev_instant);
            prop_assert_eq!(
                cur_instant.saturating_duration_since(base_instant),
                Duration::from_millis(total_offset)
            );

            prev_ms = cur_ms;
            prev_instant = cur_instant;
        }
    }

    #[test]
    fn manual_clock_now_ms_saturates_without_wrapping_on_extreme_advances(
        epoch_ms in any::<u64>(),
        step_a in any::<u64>(),
        step_b in any::<u64>(),
    ) {
        let clock = ManualClock::new(epoch_ms);
        clock.advance(step_a);
        let after_a = clock.now_ms();
        prop_assert_eq!(after_a, epoch_ms.saturating_add(step_a));

        clock.advance(step_b);
        let after_b = clock.now_ms();
        let expected_offset = step_a.saturating_add(step_b);
        prop_assert_eq!(after_b, epoch_ms.saturating_add(expected_offset));
        prop_assert!(after_b >= after_a);
    }

    #[test]
    fn manual_clock_shared_via_arc_dyn_clock_observes_advances(
        epoch_ms in 0_u64..10_000_000_000_000_u64,
        step_a in 0_u64..10_000_000_u64,
        step_b in 0_u64..10_000_000_u64,
    ) {
        let manual = Arc::new(ManualClock::new(epoch_ms));
        let dyn_clock: Arc<dyn Clock> = Arc::clone(&manual) as Arc<dyn Clock>;

        let t0 = dyn_clock.now_instant();
        prop_assert_eq!(dyn_clock.now_ms(), epoch_ms);

        manual.advance(step_a);
        let t1 = dyn_clock.now_instant();
        prop_assert_eq!(dyn_clock.now_ms(), epoch_ms.saturating_add(step_a));
        prop_assert_eq!(t1.saturating_duration_since(t0), Duration::from_millis(step_a));

        manual.advance(step_b);
        let t2 = dyn_clock.now_instant();
        let total = step_a.saturating_add(step_b);
        prop_assert_eq!(dyn_clock.now_ms(), epoch_ms.saturating_add(total));
        prop_assert_eq!(t2.saturating_duration_since(t0), Duration::from_millis(total));
    }

    #[test]
    fn system_clock_is_monotonic_and_positive(
        _sample in 0_u8..16_u8,
    ) {
        let sys = SystemClock;
        let t0 = sys.now_instant();
        let ms0 = sys.now_ms();
        let t1 = sys.now_instant();
        prop_assert!(ms0 > 0);
        prop_assert!(t1 >= t0);
    }
}
