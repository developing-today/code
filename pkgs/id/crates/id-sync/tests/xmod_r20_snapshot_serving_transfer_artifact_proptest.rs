//! Cross-module property-based tests for `snapshot_serving`, `transfer`, and `artifact`
//! (Refs #2087, #2128, #4406, #4973, #4975, #5800, #5802, #10146).

use id_sync::artifact::{
    LEGACY_PROFILE, ProfileError, RecordProfile, record_profile, signed_bytes,
};
use id_sync::serving_limits::{OwnerAggregateLimits, ShareServingLimits};
use id_sync::snapshot_serving::{SnapshotReadContext, SnapshotServing};
use proptest::prelude::*;

proptest! {
    #[test]
    fn snapshot_serving_partitions_snapshot_exactly(
        snapshot in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..64), 1..24),
        max_objects in 1u64..8,
        now_ms in 1_000u64..1_000_000,
    ) {
        let mut ceilings = ShareServingLimits::v1_defaults();
        ceilings.max_objects_per_fetch = max_objects;
        let mut serving = SnapshotServing::new(OwnerAggregateLimits { max_objects_per_window: u64::MAX, max_bytes_per_window: u64::MAX, window_ms: 60_000, max_concurrent_fetches: 1024 }, ceilings);

        let ctx = SnapshotReadContext {
            owner: "owner-r20",
            share: "share-r20",
            reader: "reader-r20",
            owner_tuned_limits: None,
            now_ms,
        };

        let mut reassembled: Vec<Vec<u8>> = Vec::new();
        let mut from = 0u64;
        let mut pages = 0usize;
        loop {
            let page = serving
                .serve_page(&ctx, &snapshot, from)
                .map_err(|err| TestCaseError::fail(format!("serve_page succeeds within generous default rate limits: {err:?}")))?;
            prop_assert_eq!(page.fetch.start, from);
            prop_assert_eq!(page.objects.len() as u64, page.fetch.objects);
            reassembled.extend(page.objects.iter().cloned());
            pages += 1;
            match page.fetch.resume_from {
                Some(next) => {
                    prop_assert!(page.fetch.capped_by.is_some());
                    prop_assert!(next > from);
                    from = next;
                }
                None => {
                    prop_assert!(page.fetch.capped_by.is_none());
                    break;
                }
            }
            prop_assert!(pages <= snapshot.len() + 1);
        }

        prop_assert_eq!(reassembled, snapshot);
        serving.begin_owner_fetch("owner-r20").map_err(|err| TestCaseError::fail(format!("begin_owner_fetch succeeds: {err:?}")))?;
        serving.end_owner_fetch("owner-r20");
        serving.prune(now_ms.saturating_add(1_000_000));
    }

    #[test]
    fn artifact_record_profile_first_byte_dispatch(
        first in any::<u8>(),
        tail in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        prop_assert_eq!(record_profile(&[]), Err(ProfileError::Empty));

        let mut buf = Vec::with_capacity(1 + tail.len());
        buf.push(first);
        buf.extend_from_slice(&tail);

        let res = record_profile(&buf);
        match first {
            b'{' => prop_assert_eq!(res, Ok(RecordProfile::LegacyArtifactJson)),
            0xa0..=0xbb => prop_assert_eq!(res, Ok(RecordProfile::SignedEnvelopeCbor)),
            other => prop_assert_eq!(res, Err(ProfileError::Unrecognized(other))),
        }
    }

    #[test]
    fn artifact_signed_bytes_determinism_and_after_omission(
        author in "[0-9a-f]{64}",
        seq in 1u64..100_000,
        prev in "[0-9a-f]{0,64}",
        kind in "[a-z_]{1,16}",
        after_items in prop::collection::vec("[0-9a-f]{64}", 0..4),
    ) {
        prop_assert_eq!(LEGACY_PROFILE, "id-artifact-serde-json/v1");
        let body = serde_json::json!({ "ok": true, "seq": seq });
        let b1 = signed_bytes(&author, seq, &prev, &kind, &body, &after_items)
            .map_err(|err| TestCaseError::fail(format!("signed_bytes succeeds: {err:?}")))?;
        let b2 = signed_bytes(&author, seq, &prev, &kind, &body, &after_items)
            .map_err(|err| TestCaseError::fail(format!("signed_bytes is deterministic: {err:?}")))?;
        prop_assert_eq!(b1.clone(), b2);

        let parsed: serde_json::Value = serde_json::from_slice(&b1)?;
        if after_items.is_empty() {
            prop_assert!(parsed.get("after").is_none());
        } else {
            prop_assert!(parsed.get("after").is_some());
        }
    }
}
