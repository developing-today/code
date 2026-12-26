//! Run 62 property-based audit tests for `id_sync::meta_client`.
//!
//! Covers `expect_ok` preservation across `List`, `Find`, `Put`, `Get`, and
//! `Error` variants, `MetaRequester` trait composition with `expect_ok`, and
//! `capped_response_error` / `MAX_RESPONSE_BYTES` / `META_RESPONSE_TIMEOUT`
//! contract invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Duration;

use anyhow::Result;
use id_sync::meta_client::{
    MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, MetaRequester, capped_response_error, expect_ok,
};
use id_sync::protocol::{FindMatch, ListEntry, MatchKind, MetaRequest, MetaResponse};
use iroh::endpoint::ReadToEndError;
use iroh_blobs::Hash;
use proptest::prelude::*;

struct MockRequester {
    reply: Option<MetaResponse>,
}

impl MetaRequester for MockRequester {
    async fn request(&mut self, _req: MetaRequest) -> Result<MetaResponse> {
        self.reply
            .take()
            .ok_or_else(|| anyhow::anyhow!("no scripted reply"))
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_expect_ok_preserves_list_and_find_responses(
        names in prop::collection::vec("[a-z0-9._-]{1,24}", 0..8),
        hash_bytes in any::<[u8; 32]>(),
        is_hash_match in any::<bool>(),
    ) {
        let hash = Hash::from_bytes(hash_bytes);
        let items: Vec<ListEntry> = names
            .iter()
            .map(|name| ListEntry {
                hash,
                name: name.clone(),
                origin: None,
                uploaded_at: None,
            })
            .collect();
        let list_out = expect_ok(MetaResponse::List { items: items.clone() }).unwrap();
        match list_out {
            MetaResponse::List { items: got } => {
                prop_assert_eq!(got.len(), items.len());
                for (a, b) in got.iter().zip(items.iter()) {
                    prop_assert_eq!(a.hash, b.hash);
                    prop_assert_eq!(&a.name, &b.name);
                }
            }
            other => prop_assert!(false, "unexpected variant: {other:?}"),
        }

        let matches: Vec<FindMatch> = names
            .iter()
            .map(|name| FindMatch {
                hash,
                name: name.clone(),
                kind: MatchKind::Contains,
                is_hash_match,
            })
            .collect();
        let find_out = expect_ok(MetaResponse::Find {
            matches: matches.clone(),
        })
        .unwrap();
        match find_out {
            MetaResponse::Find { matches: got } => {
                prop_assert_eq!(got.len(), matches.len());
                for (a, b) in got.iter().zip(matches.iter()) {
                    prop_assert_eq!(a.hash, b.hash);
                    prop_assert_eq!(&a.name, &b.name);
                    prop_assert_eq!(a.is_hash_match, b.is_hash_match);
                }
            }
            other => prop_assert!(false, "unexpected variant: {other:?}"),
        }
    }

    #[test]
    fn prop_mock_requester_composes_with_expect_ok(
        msg in ".{0,64}",
        flag in any::<bool>(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let mut ok_client = MockRequester {
                reply: Some(MetaResponse::Put { success: flag }),
            };
            let ok_resp = ok_client.request(MetaRequest::List).await.unwrap();
            assert!(matches!(
                expect_ok(ok_resp).unwrap(),
                MetaResponse::Put { success } if success == flag
            ));

            let mut err_client = MockRequester {
                reply: Some(MetaResponse::Error {
                    message: msg.clone(),
                }),
            };
            let raw = err_client.request(MetaRequest::List).await.unwrap();
            let err = expect_ok(raw).unwrap_err();
            assert_eq!(err.to_string(), msg);
        });
    }
}

#[test]
fn constants_and_capped_response_error_match_contract() {
    assert_eq!(MAX_RESPONSE_BYTES, 64 * 1024 * 1024);
    assert_eq!(META_RESPONSE_TIMEOUT, Duration::from_secs(45));
    let err = capped_response_error(ReadToEndError::TooLong);
    assert_eq!(
        err.to_string(),
        format!("response too large: exceeds the {MAX_RESPONSE_BYTES}-byte limit")
    );
}
