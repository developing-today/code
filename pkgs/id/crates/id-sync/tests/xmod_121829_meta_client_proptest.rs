#![forbid(unsafe_code)]
//! Integration property-based tests for `id_sync::meta_client`
//! (run `121829`, `ListEntry` metadata preservation, Unicode error propagation,
//! postcard round-trip equivalence through `expect_ok`, stateful `MetaRequester`
//! FIFO pipelines, and cap/timeout constants).

use std::collections::VecDeque;
use std::future::Future;
use std::time::Duration;

use anyhow::Result;
use id_sync::meta_client::{
    MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, MetaRequester, capped_response_error, expect_ok,
};
use id_sync::protocol::{ListEntry, MetaRequest, MetaResponse, decode_meta_exact};
use iroh::endpoint::ReadToEndError;
use iroh_blobs::Hash;
use proptest::collection::vec;
use proptest::prelude::*;

struct QueueRequester {
    responses: VecDeque<MetaResponse>,
}

impl MetaRequester for QueueRequester {
    fn request(&mut self, _req: MetaRequest) -> impl Future<Output = Result<MetaResponse>> {
        let next = self.responses.pop_front();
        async move {
            match next {
                Some(resp) => Ok(resp),
                None => Err(anyhow::anyhow!("queue exhausted")),
            }
        }
    }
}

fn roundtrip_via_postcard(resp: &MetaResponse) -> Result<MetaResponse, TestCaseError> {
    let wire = postcard::to_allocvec(resp)
        .map_err(|_| TestCaseError::fail("postcard encode must succeed"))?;
    decode_meta_exact(&wire)
        .map_err(|_| TestCaseError::fail("decode_meta_exact must decode encoded MetaResponse"))
}

proptest! {
    #[test]
    fn expect_ok_preserves_list_entries_order_and_metadata(
        entries in vec(
            (
                any::<[u8; 32]>(),
                "[a-zA-Z0-9._/-]{1,24}",
                prop::option::of("[0-9a-f]{8,16}"),
                prop::option::of(any::<u64>()),
            ),
            0..16,
        ),
    ) {
        let items: Vec<ListEntry> = entries
            .iter()
            .map(|(hash_bytes, name, origin, uploaded_at)| ListEntry {
                hash: Hash::from_bytes(*hash_bytes),
                name: name.clone(),
                origin: origin.clone(),
                uploaded_at: *uploaded_at,
            })
            .collect();

        let resp = match expect_ok(MetaResponse::List { items }) {
            Ok(MetaResponse::List { items }) => items,
            _ => return Err(TestCaseError::fail("expect_ok must pass MetaResponse::List through")),
        };

        prop_assert_eq!(resp.len(), entries.len());
        for (actual, (hash_bytes, name, origin, uploaded_at)) in resp.iter().zip(entries.iter()) {
            prop_assert_eq!(actual.hash, Hash::from_bytes(*hash_bytes));
            prop_assert_eq!(actual.name.as_str(), name.as_str());
            prop_assert_eq!(&actual.origin, origin);
            prop_assert_eq!(actual.uploaded_at, *uploaded_at);
        }
    }

    #[test]
    fn expect_ok_preserves_error_message_with_unicode_and_whitespace(
        prefix in "[a-zA-Z0-9 _-]{0,16}",
        sep in prop_oneof![Just(""), Just("\n"), Just("\t"), Just(" \u{00e9} ")],
        suffix in "[a-zA-Z0-9 .,:;/-]{0,16}",
    ) {
        let message = format!("{prefix}{sep}{suffix}");
        let err = match expect_ok(MetaResponse::Error {
            message: message.clone(),
        }) {
            Err(e) => e,
            Ok(_) => return Err(TestCaseError::fail("MetaResponse::Error must map to Err")),
        };
        prop_assert_eq!(format!("{err}"), message);
    }

    #[test]
    fn expect_ok_preserves_postcard_roundtrip_equivalence(
        flag in any::<bool>(),
        hash_opt in prop::option::of(any::<[u8; 32]>()),
        deleted in any::<u32>(),
        migrated in 0_usize..=1_000_000_usize,
        warning in prop::option::of("[a-zA-Z0-9 _-]{0,24}"),
    ) {
        let hash = hash_opt.map(Hash::from_bytes);

        let put_rt = roundtrip_via_postcard(&MetaResponse::Put { success: flag })?;
        let matches_ok_1 = matches!(
            expect_ok(put_rt),
            Ok(MetaResponse::Put { success }) if success == flag
            );
        prop_assert!(matches_ok_1);

        let get_rt = roundtrip_via_postcard(&MetaResponse::Get { hash })?;
        let matches_ok_2 = matches!(
            expect_ok(get_rt),
            Ok(MetaResponse::Get { hash: got }) if got == hash
            );
        prop_assert!(matches_ok_2);

        let del_tag_rt = roundtrip_via_postcard(&MetaResponse::DelTag {
            success: flag,
            deleted,
        })?;
        let matches_ok_3 = matches!(
            expect_ok(del_tag_rt),
            Ok(MetaResponse::DelTag {
                success,
                deleted: d,
            }) if success == flag && d == deleted
            );
        prop_assert!(matches_ok_3);

        let migrate_rt = roundtrip_via_postcard(&MetaResponse::MigrateTags { migrated })?;
        let matches_ok_4 = matches!(
            expect_ok(migrate_rt),
            Ok(MetaResponse::MigrateTags { migrated: m }) if m == migrated
            );
        prop_assert!(matches_ok_4);

        let pub_rt = roundtrip_via_postcard(&MetaResponse::Published {
            warning: warning.clone(),
        })?;
        let matches_ok_5 = matches!(
            expect_ok(pub_rt),
            Ok(MetaResponse::Published { warning: w }) if w == warning
            );
        prop_assert!(matches_ok_5);

        let unpub_rt = roundtrip_via_postcard(&MetaResponse::Unpublished { success: flag })?;
        let matches_ok_6 = matches!(
            expect_ok(unpub_rt),
            Ok(MetaResponse::Unpublished { success }) if success == flag
            );
        prop_assert!(matches_ok_6);
    }

    #[test]
    fn meta_requester_sequential_multi_request_pipeline_preserves_order(
        steps in vec((any::<bool>(), "[a-z0-9_-]{1,16}"), 1..12),
    ) {
        let queue: VecDeque<MetaResponse> = steps
            .iter()
            .map(|(ok, label)| {
                if *ok {
                    MetaResponse::Published {
                        warning: Some(label.clone()),
                    }
                } else {
                    MetaResponse::Error {
                        message: label.clone(),
                    }
                }
            })
            .collect();
        let mut requester = QueueRequester { responses: queue };

        for (ok, label) in &steps {
            let raw = futures_lite::future::block_on(requester.request(MetaRequest::List))
                .map_err(|_| TestCaseError::fail("queued requester must yield a response"))?;
            let checked = expect_ok(raw);
            if *ok {
                let matched = matches!(
                    checked,
                    Ok(MetaResponse::Published { warning: Some(ref w) }) if w == label
                );
                prop_assert!(matched);
            } else {
                match checked {
                    Ok(_) => return Err(TestCaseError::fail("Error response must fail expect_ok")),
                    Err(err) => prop_assert_eq!(format!("{err}"), label.as_str()),
                }
            }
        }

        let exhausted = futures_lite::future::block_on(requester.request(MetaRequest::List));
        prop_assert!(exhausted.is_err());
    }

    #[test]
    fn meta_client_constants_and_capped_error_invariants(
        extra_bytes in 1_usize..=1024_usize,
    ) {
        prop_assert_eq!(MAX_RESPONSE_BYTES, 64 * 1024 * 1024);
        prop_assert!(MAX_RESPONSE_BYTES > 64 * 1024);
        prop_assert!(MAX_RESPONSE_BYTES > 1024 * 1024);
        prop_assert!(MAX_RESPONSE_BYTES.saturating_add(extra_bytes) > MAX_RESPONSE_BYTES);
        prop_assert_eq!(META_RESPONSE_TIMEOUT, Duration::from_secs(45));
        prop_assert!(!META_RESPONSE_TIMEOUT.is_zero());

        let rendered = format!("{}", capped_response_error(ReadToEndError::TooLong));
        let limit_text = format!("{MAX_RESPONSE_BYTES}");
        prop_assert!(rendered.contains(limit_text.as_str()));
        prop_assert!(!rendered.contains("stream too long"));
    }
}
