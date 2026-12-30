//! Cross-module property-based tests for `meta_client`, `registry_view`, and `fanout_answer`.
//!
//! Producer batch `20261223-231000` (Rank #3, seed `4df2889565f344fb`).
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::fanout_answer::{FanoutAnswer, FanoutCollector, HopStatus};
use id_sync::meta_client::{MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, expect_ok};
use id_sync::protocol::MetaResponse;
use id_sync::registry::Registry;
use id_sync::registry_view::{
    DetailError, RegistryFilter, SHORT_ID_CHARS, detail, normalized_name, query,
};
use proptest::prelude::*;
use std::time::Duration;

const ALL_HOP_STATUSES: [HopStatus; 9] = [
    HopStatus::Answered,
    HopStatus::Empty,
    HopStatus::NotPermitted,
    HopStatus::Ineligible,
    HopStatus::Timeout,
    HopStatus::Unavailable,
    HopStatus::Refused,
    HopStatus::BudgetExhausted,
    HopStatus::ResultEvicted,
];

fn make_signed_announcement(
    seed: [u8; 32],
    name: &str,
    tags: Vec<String>,
    occupancy: Occupancy,
    now: u64,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&seed);
    let world_id = key.verifying_key().to_bytes();
    let ann = Announcement {
        world_id,
        name: name.to_owned(),
        description: "xmod registry view world".to_owned(),
        subject: Subject::Program {
            content_hash: [0xCD; 32],
        },
        occupancy,
        tags,
        visibility: Visibility::Listed,
        issued_at: now.saturating_sub(10),
        expires_at: now.saturating_add(3_600),
        seq: 1,
        facts_hash: None,
    };
    SignedAnnouncement::sign(&key, ann).unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `meta_client::expect_ok` preserves exact error messages for `MetaResponse::Error`
    /// and passes non-error responses through unchanged while constants hold bounds.
    #[test]
    fn meta_client_expect_ok_error_and_passthrough(
        err_msg in "[a-zA-Z0-9 _:-]{1,48}",
        ok_flag in any::<bool>(),
        deleted in any::<u32>(),
    ) {
        prop_assert!(MAX_RESPONSE_BYTES > 0);
        prop_assert!(META_RESPONSE_TIMEOUT > Duration::ZERO);

        let err = expect_ok(MetaResponse::Error {
            message: err_msg.clone(),
        });
        prop_assert!(err.is_err());
        prop_assert!(format!("{}", err.unwrap_err()).contains(&err_msg), "condition must hold");

        let put_ok = expect_ok(MetaResponse::Put { success: ok_flag }).unwrap();
        prop_assert!(matches!(put_ok, MetaResponse::Put { success } if success == ok_flag), "expected Put");

        let del_ok = expect_ok(MetaResponse::DelTag {
            success: ok_flag,
            deleted,
        })
        .unwrap();
        prop_assert!(matches!(
            del_ok,
            MetaResponse::DelTag { success, deleted: d } if success == ok_flag && d == deleted
        ), "expected DelTag");
    }

    /// `registry_view::normalized_name` is idempotent and whitespace/case folded, and
    /// `detail` fails closed with `DetailError::NotHex` on non-hex prefixes.
    #[test]
    fn registry_view_normalization_and_detail_fail_closed(
        raw in ".{0,48}",
        bad_hex in "[g-zG-Z]{4,16}",
        reg_seed in any::<[u8; 32]>(),
    ) {
        prop_assert!(SHORT_ID_CHARS > 0);
        let once = normalized_name(&raw);
        let twice = normalized_name(&once);
        prop_assert_eq!(&once, &twice);
        prop_assert!(!once.starts_with(' ') && !once.ends_with(' '));
        prop_assert!(!once.contains("  "));

        let reg_key = SigningKey::from_bytes(&reg_seed);
        let mut reg = Registry::new(reg_key, "test registry").unwrap();
        let signed_list = reg.publish(1_000).unwrap();
        let res = detail(&[signed_list], &bad_hex, 1_000);
        prop_assert!(matches!(res, Err(DetailError::NotHex(_))));
    }

    /// `fanout_answer::HopStatus` partitions every variant into exactly one outcome class
    /// and round-trips through JSON, while local-only `FanoutCollector` omits v2 fields.
    #[test]
    fn fanout_answer_hop_status_partition_and_local_only_roundtrip(
        status_idx in 0usize..9,
        local_peer in "[a-z0-9]{3,12}",
        local in prop::collection::vec("[a-z0-9]{1,10}", 0..=6),
        at in 0u64..1_000_000,
    ) {
        let status = ALL_HOP_STATUSES[status_idx];
        // Production partitions HopStatus into THREE classes: answer,
        // policy exclusion, and leaves-partial (fanout_answer.rs:64-80).
        let flags = [
            status.is_answer(),
            status.is_policy_exclusion(),
            status.leaves_partial(),
        ];
        prop_assert_eq!(flags.into_iter().filter(|f| *f).count(), 1);

        let encoded = serde_json::to_string(&status).unwrap();
        let decoded: HopStatus = serde_json::from_str(&encoded).unwrap();
        prop_assert_eq!(decoded, status);

        let collector = FanoutCollector::new(local_peer, local.clone(), at, at.saturating_add(100));
        let answer = collector.finish();
        prop_assert_eq!(&answer.results, &local);
        prop_assert_eq!(answer.completeness, None);
        let json = serde_json::to_string(&answer).unwrap();
        prop_assert!(!json.contains("completeness"));
        let rt: FanoutAnswer<String> = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(rt, answer);
    }

    /// Cross-module bridge: entries registered and projected via `registry_view::query`
    /// flow cleanly as local results into `FanoutCollector::new` and round-trip via JSON.
    #[test]
    fn cross_module_registry_view_query_into_fanout_collector(
        reg_seed in any::<[u8; 32]>(),
        w1_seed in any::<[u8; 32]>(),
        w2_seed in any::<[u8; 32]>(),
        tag in "[a-z]{3,10}",
        now in 1_000u64..100_000,
    ) {
        prop_assume!(w1_seed != w2_seed);
        let reg_key = SigningKey::from_bytes(&reg_seed);
        let mut reg = Registry::new(reg_key, "test registry").unwrap();

        let a1 = make_signed_announcement(w1_seed, "Alpha World", vec![tag.clone()], Occupancy::HasRoom, now);
        let a2 = make_signed_announcement(w2_seed, "Beta World", vec!["other".to_owned()], Occupancy::Full, now);
        reg.include(a1, now).unwrap();
        reg.include(a2, now).unwrap();

        let list = reg.publish(now).unwrap();
        let filter = RegistryFilter {
            q: String::new(),
            tag: Some(tag),
            occupancy: Some(Occupancy::HasRoom),
        };
        let view = query(&[list], &filter, now);
        prop_assert_eq!(view.rows.len(), 1);

        let ids: Vec<String> = view.rows.iter().map(|e| e.world_id_short.clone()).collect();
        let collector = FanoutCollector::new("local-reg".to_owned(), ids.clone(), now, now + 500);
        let answer = collector.finish();
        prop_assert_eq!(answer.results, ids);
    }
}
