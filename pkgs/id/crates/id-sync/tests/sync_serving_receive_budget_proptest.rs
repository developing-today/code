//! Cross-module property-based tests for `id_sync::serving_limits` ×
//! `id_sync::receive_budget` (#5800, #4406, #20785).
//!
//! Verifies end-to-end paged snapshot transfer invariants across sender-side
//! `plan_fetch` / `ShareServingLimits` and receiver-side `ReceiveBudget` /
//! `ReceiveHeadroomMetrics`:
//! - Any single page planned under bounded object sizes fits in a fresh
//!   receiver budget at least as large as the sender's per-fetch caps.
//! - Multi-page resume loops preserve exact object/byte conservation, prefix
//!   fidelity, and atomic pause rollback (committed cursor never advances on
//!   a denied page).
//! - `ShareServingLimits::effective` never exceeds platform ceilings.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use id_sync::serving_limits::{FetchCap, ShareServingLimits, plan_fetch};
use proptest::prelude::*;

proptest! {
    /// `ShareServingLimits::effective` always clamps every field to the
    /// platform ceiling regardless of owner-tuned overrides.
    #[test]
    fn effective_limits_never_exceed_platform_ceilings(
        owner_obj in 1_u64..=100_000,
        owner_bytes in 1_u64..=100_000_000,
        owner_rpm in 1_u32..=10_000,
        ceil_obj in 1_u64..=100_000,
        ceil_bytes in 1_u64..=100_000_000,
        ceil_rpm in 1_u32..=10_000,
        has_owner in any::<bool>(),
    ) {
        let ceiling = ShareServingLimits {
            max_objects_per_fetch: ceil_obj,
            max_bytes_per_fetch: ceil_bytes,
            max_requests_per_minute: ceil_rpm,
        };
        let owner = ShareServingLimits {
            max_objects_per_fetch: owner_obj,
            max_bytes_per_fetch: owner_bytes,
            max_requests_per_minute: owner_rpm,
        };
        let eff = ShareServingLimits::effective(has_owner.then_some(&owner), &ceiling);
        prop_assert!(eff.max_objects_per_fetch <= ceiling.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= ceiling.max_bytes_per_fetch);
        prop_assert!(eff.max_requests_per_minute <= ceiling.max_requests_per_minute);
        prop_assert!(eff.validate().is_ok());
    }

    /// Any single page planned by `plan_fetch` where each object fits within
    /// `max_bytes_per_fetch` is guaranteed accepted by a fresh `ReceiveBudget`
    /// with caps >= the sender's per-fetch caps.
    #[test]
    fn planned_page_fits_in_matching_receive_budget(
        max_objects in 1_u64..=16,
        max_bytes in 16_u64..=2048,
        sizes in prop::collection::vec(1_u64..=2048, 0..32),
        from_offset in 0_usize..=32,
    ) {
        let bounded_sizes: Vec<u64> = sizes.into_iter().map(|s| s.min(max_bytes)).collect();
        let limits = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 60,
        };
        let from = u64::try_from(from_offset).unwrap();
        let page = plan_fetch(&bounded_sizes, from, &limits);

        prop_assert_eq!(page.start, from);
        prop_assert_eq!(page.capped_by.is_some(), page.resume_from.is_some());

        let mut rx = ReceiveBudget::new(max_objects, max_bytes);
        prop_assert_eq!(rx.accept(page.objects, page.bytes), Ok(()));
        prop_assert_eq!(rx.remaining_objects() + page.objects, max_objects);
        prop_assert_eq!(rx.remaining_bytes() + page.bytes, max_bytes);
    }

    /// Running a multi-page `plan_fetch` resume loop into a constrained
    /// `ReceiveBudget` preserves conservation, exact prefix accounting, and
    /// atomic pause behavior with zero partial charges.
    #[test]
    fn paged_transfer_conservation_and_atomic_pause(
        sender_max_obj in 1_u64..=8,
        sender_max_bytes in 32_u64..=512,
        rx_max_obj in 0_u64..=24,
        rx_max_bytes in 0_u64..=2048,
        sizes in prop::collection::vec(1_u64..=256, 0..24),
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: sender_max_obj,
            max_bytes_per_fetch: sender_max_bytes,
            max_requests_per_minute: 60,
        };
        let mut rx = ReceiveBudget::new(rx_max_obj, rx_max_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();

        let mut cursor = 0_u64;
        let mut accepted_objects = 0_u64;
        let mut accepted_bytes = 0_u64;
        let mut paused: Option<ReceivePause> = None;

        while (cursor as usize) < sizes.len() {
            let page = plan_fetch(&sizes, cursor, &limits);
            prop_assert!(page.objects >= 1);
            let before = rx;
            match rx.accept_recorded(page.objects, page.bytes, &mut metrics) {
                Ok(()) => {
                    accepted_objects += page.objects;
                    accepted_bytes += page.bytes;
                    cursor = page.resume_from.unwrap_or(sizes.len() as u64);
                    if page.capped_by.is_none() {
                        prop_assert_eq!(cursor as usize, sizes.len());
                    } else {
                        prop_assert!(matches!(
                            page.capped_by,
                            Some(FetchCap::Objects | FetchCap::Bytes)
                        ));
                    }
                }
                Err(pause) => {
                    // Atomic denial: budget unchanged, cursor does not advance.
                    prop_assert_eq!(rx, before);
                    paused = Some(pause);
                    break;
                }
            }
        }

        // Conservation invariants hold whether completed or paused.
        prop_assert_eq!(accepted_objects + rx.remaining_objects(), rx_max_obj);
        prop_assert_eq!(accepted_bytes + rx.remaining_bytes(), rx_max_bytes);

        // Accepted prefix matches exact slice of object sizes.
        let committed_len = usize::try_from(cursor).unwrap();
        prop_assert_eq!(accepted_objects, cursor);
        let prefix_bytes: u64 = sizes[..committed_len].iter().copied().sum();
        prop_assert_eq!(accepted_bytes, prefix_bytes);

        if let Some(pause) = paused {
            prop_assert_eq!(metrics.total_pauses(), 1);
            prop_assert_eq!(metrics.receive_pause_count(pause), 1);
        } else {
            prop_assert_eq!(metrics.total_pauses(), 0);
            prop_assert_eq!(committed_len, sizes.len());
        }
    }
}
