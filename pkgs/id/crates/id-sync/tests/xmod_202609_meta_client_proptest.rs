#![forbid(unsafe_code)]
//! Property-based integration tests for `id_sync::meta_client`.
//!
//! Exercises `expect_ok`, `capped_response_error`, `MAX_RESPONSE_BYTES`,
//! `META_RESPONSE_TIMEOUT`, `MetaRequester` trait integration, and exact
//! postcard wire round-trips / trailing-byte rejection for `MetaRequest`
//! and `MetaResponse` payloads carried by `meta_client`.

use std::time::Duration;

use anyhow::Result;
use id_sync::meta_client::{
    MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, MetaRequester, capped_response_error, expect_ok,
};
use id_sync::protocol::{
    FindMatch, ListEntry, MatchKind, MetaRequest, MetaResponse, decode_meta_exact,
};
use iroh::endpoint::ReadToEndError;
use iroh_blobs::Hash;
use proptest::prelude::*;

#[derive(Debug)]
struct MockRequester {
    should_fail: bool,
    error_message: String,
    hash: Option<Hash>,
}

impl MetaRequester for MockRequester {
    async fn request(&mut self, req: MetaRequest) -> Result<MetaResponse> {
        if self.should_fail {
            return Ok(MetaResponse::Error {
                message: self.error_message.clone(),
            });
        }
        match req {
            MetaRequest::Get { .. } => Ok(MetaResponse::Get { hash: self.hash }),
            _ => Ok(MetaResponse::List { items: Vec::new() }),
        }
    }
}

fn arb_match_kind() -> impl Strategy<Value = MatchKind> {
    prop_oneof![
        Just(MatchKind::Exact),
        Just(MatchKind::Prefix),
        Just(MatchKind::Contains),
    ]
}

fn arb_list_entry() -> impl Strategy<Value = ListEntry> {
    (
        any::<[u8; 32]>(),
        "[a-zA-Z0-9._/-]{0,32}",
        prop::option::of("[a-z0-9-]{1,16}"),
        prop::option::of(any::<u64>()),
    )
        .prop_map(|(hash_bytes, name, origin, uploaded_at)| ListEntry {
            hash: Hash::from_bytes(hash_bytes),
            name,
            origin,
            uploaded_at,
        })
}

fn arb_find_match() -> impl Strategy<Value = FindMatch> {
    (
        any::<[u8; 32]>(),
        "[a-zA-Z0-9._/-]{0,32}",
        arb_match_kind(),
        any::<bool>(),
    )
        .prop_map(|(hash_bytes, name, kind, is_hash_match)| FindMatch {
            hash: Hash::from_bytes(hash_bytes),
            name,
            kind,
            is_hash_match,
        })
}

proptest! {
    #[test]
    fn prop_expect_ok_preserves_list_and_find_payloads_exactly(
        items in prop::collection::vec(arb_list_entry(), 0..8),
        matches in prop::collection::vec(arb_find_match(), 0..8),
    ) {
        let expected_list: Vec<(Hash, String, Option<String>, Option<u64>)> = items
            .iter()
            .map(|e| (e.hash, e.name.clone(), e.origin.clone(), e.uploaded_at))
            .collect();
        let Ok(list_resp) = expect_ok(MetaResponse::List { items }) else {
            return Err(TestCaseError::fail("expect_ok must accept MetaResponse::List"));
        };
        match list_resp {
            MetaResponse::List { items: got } => {
                let got_tuples: Vec<(Hash, String, Option<String>, Option<u64>)> = got
                    .into_iter()
                    .map(|e| (e.hash, e.name, e.origin, e.uploaded_at))
                    .collect();
                prop_assert_eq!(got_tuples, expected_list);
            }
            other => {
                return Err(TestCaseError::fail(format!("unexpected variant: {other:?}")));
            }
        }

        let expected_find: Vec<(Hash, String, MatchKind, bool)> = matches
            .iter()
            .map(|m| (m.hash, m.name.clone(), m.kind, m.is_hash_match))
            .collect();
        let Ok(find_resp) = expect_ok(MetaResponse::Find { matches }) else {
            return Err(TestCaseError::fail("expect_ok must accept MetaResponse::Find"));
        };
        match find_resp {
            MetaResponse::Find { matches: got } => {
                let got_tuples: Vec<(Hash, String, MatchKind, bool)> = got
                    .into_iter()
                    .map(|m| (m.hash, m.name, m.kind, m.is_hash_match))
                    .collect();
                prop_assert_eq!(got_tuples, expected_find);
            }
            other => {
                return Err(TestCaseError::fail(format!("unexpected variant: {other:?}")));
            }
        }
    }

    #[test]
    fn prop_expect_ok_error_message_roundtrip_over_postcard(
        message in ".{0,128}",
    ) {
        let resp = MetaResponse::Error {
            message: message.clone(),
        };
        let Ok(wire) = postcard::to_allocvec(&resp) else {
            return Err(TestCaseError::fail("postcard encode of MetaResponse::Error failed"));
        };
        let Ok(decoded) = decode_meta_exact::<MetaResponse>(&wire) else {
            return Err(TestCaseError::fail("decode_meta_exact failed on MetaResponse::Error"));
        };
        match expect_ok(decoded) {
            Ok(unexpected) => {
                return Err(TestCaseError::fail(format!(
                    "expect_ok must reject MetaResponse::Error, got {unexpected:?}"
                )));
            }
            Err(err) => {
                prop_assert_eq!(format!("{err}"), message);
            }
        }
    }

    #[test]
    fn prop_decode_meta_exact_roundtrips_response_and_rejects_trailing_bytes(
        hash_opt in prop::option::of(any::<[u8; 32]>()),
        flag in any::<bool>(),
        deleted in any::<u32>(),
        trailing in prop::collection::vec(any::<u8>(), 1..=16),
    ) {
        let hash = hash_opt.map(Hash::from_bytes);
        let resp = MetaResponse::Get { hash };
        let Ok(mut wire) = postcard::to_allocvec(&resp) else {
            return Err(TestCaseError::fail("postcard encode of MetaResponse::Get failed"));
        };
        let Ok(decoded) = decode_meta_exact::<MetaResponse>(&wire) else {
            return Err(TestCaseError::fail("decode_meta_exact failed on MetaResponse::Get"));
        };
        match decoded {
            MetaResponse::Get { hash: got } => prop_assert_eq!(got, hash),
            other => {
                return Err(TestCaseError::fail(format!("unexpected variant: {other:?}")));
            }
        }

        wire.extend_from_slice(&trailing);
        match decode_meta_exact::<MetaResponse>(&wire) {
            Ok(unexpected) => {
                return Err(TestCaseError::fail(format!(
                    "trailing bytes must fail decode_meta_exact, got {unexpected:?}"
                )));
            }
            Err(err) => {
                let rendered = err.to_string();
                prop_assert!(rendered.contains("trailing bytes"));
            }
        }

        let del = MetaResponse::DelTag {
            success: flag,
            deleted,
        };
        let Ok(del_wire) = postcard::to_allocvec(&del) else {
            return Err(TestCaseError::fail("postcard encode of MetaResponse::DelTag failed"));
        };
        let Ok(del_decoded) = decode_meta_exact::<MetaResponse>(&del_wire) else {
            return Err(TestCaseError::fail("decode_meta_exact failed on MetaResponse::DelTag"));
        };
        match del_decoded {
            MetaResponse::DelTag {
                success: s,
                deleted: d,
            } => {
                prop_assert_eq!(s, flag);
                prop_assert_eq!(d, deleted);
            }
            other => {
                return Err(TestCaseError::fail(format!("unexpected variant: {other:?}")));
            }
        }
    }

    #[test]
    fn prop_meta_request_postcard_roundtrip_and_trailing_rejection(
        filename in "[a-zA-Z0-9._/-]{0,48}",
        from in "[a-zA-Z0-9._/-]{0,48}",
        to in "[a-zA-Z0-9._/-]{0,48}",
        hash_bytes in any::<[u8; 32]>(),
        trailing in prop::collection::vec(any::<u8>(), 1..=16),
    ) {
        let hash = Hash::from_bytes(hash_bytes);
        let requests = [
            MetaRequest::Put {
                filename: filename.clone(),
                hash,
            },
            MetaRequest::Get {
                filename: filename.clone(),
            },
            MetaRequest::Delete { filename },
            MetaRequest::Rename {
                from: from.clone(),
                to: to.clone(),
            },
            MetaRequest::Copy { from, to },
            MetaRequest::List,
        ];

        for req in requests {
            let Ok(mut wire) = postcard::to_allocvec(&req) else {
                return Err(TestCaseError::fail("postcard encode of MetaRequest failed"));
            };
            prop_assert!(decode_meta_exact::<MetaRequest>(&wire).is_ok());

            wire.extend_from_slice(&trailing);
            match decode_meta_exact::<MetaRequest>(&wire) {
                Ok(unexpected) => {
                    return Err(TestCaseError::fail(format!(
                        "trailing bytes must fail MetaRequest decode, got {unexpected:?}"
                    )));
                }
                Err(err) => {
                    let rendered = err.to_string();
                    prop_assert!(rendered.contains("trailing bytes"));
                }
            }
        }
    }

    #[test]
    fn prop_capped_response_error_and_limit_constants(
        repeat in 1usize..=4usize,
    ) {
        prop_assert_eq!(MAX_RESPONSE_BYTES, 64 * 1024 * 1024);
        prop_assert!(MAX_RESPONSE_BYTES > 1024 * 1024);
        prop_assert_eq!(META_RESPONSE_TIMEOUT, Duration::from_secs(45));
        prop_assert!(META_RESPONSE_TIMEOUT > Duration::ZERO);

        let expected = format!(
            "response too large: exceeds the {MAX_RESPONSE_BYTES}-byte limit"
        );
        for _ in 0..repeat {
            let err = capped_response_error(ReadToEndError::TooLong);
            prop_assert_eq!(format!("{err}"), expected.as_str());
        }
    }

    #[test]
    fn prop_meta_requester_trait_dispatches_and_integrates_with_expect_ok(
        should_fail in any::<bool>(),
        error_message in "[a-zA-Z0-9 _:-]{0,64}",
        filename in "[a-zA-Z0-9._/-]{0,32}",
        hash_opt in prop::option::of(any::<[u8; 32]>()),
    ) {
        let hash = hash_opt.map(Hash::from_bytes);
        let mut client = MockRequester {
            should_fail,
            error_message: error_message.clone(),
            hash,
        };
        let Ok(rt) = tokio::runtime::Builder::new_current_thread().build() else {
            return Err(TestCaseError::fail("failed to build current-thread tokio runtime"));
        };
        let raw = rt.block_on(client.request(MetaRequest::Get { filename }));
        let Ok(resp) = raw else {
            return Err(TestCaseError::fail("mock requester returned transport error"));
        };
        if should_fail {
            match expect_ok(resp) {
                Ok(unexpected) => {
                    return Err(TestCaseError::fail(format!(
                        "expected Error propagation, got {unexpected:?}"
                    )));
                }
                Err(err) => prop_assert_eq!(format!("{err}"), error_message),
            }
        } else {
            let Ok(ok_resp) = expect_ok(resp) else {
                return Err(TestCaseError::fail("expected Ok(MetaResponse::Get)"));
            };
            match ok_resp {
                MetaResponse::Get { hash: got } => prop_assert_eq!(got, hash),
                other => {
                    return Err(TestCaseError::fail(format!("unexpected variant: {other:?}")));
                }
            }
        }
    }
}
