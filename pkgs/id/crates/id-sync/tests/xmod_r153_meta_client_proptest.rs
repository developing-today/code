//! Property-based tests for `id_sync::meta_client` (Run 153, Refs #1617).
//!
//! Covers `expect_ok` error propagation and variant preservation,
//! `capped_response_error` limit reporting, `MetaRequester` trait dispatch
//! over exact postcard wire encoding (`decode_meta_exact`), trailing-byte
//! refusal, and public cap/timeout constants.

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

struct LoopbackWireRequester {
    canned: MetaResponse,
    last_wire_req: Vec<u8>,
}

impl MetaRequester for LoopbackWireRequester {
    async fn request(&mut self, req: MetaRequest) -> Result<MetaResponse> {
        let encoded = postcard::to_allocvec(&req)?;
        let _decoded: MetaRequest = decode_meta_exact(&encoded)?;
        self.last_wire_req = encoded;
        let resp_bytes = postcard::to_allocvec(&self.canned)?;
        decode_meta_exact(&resp_bytes)
    }
}

fn arb_match_kind() -> impl Strategy<Value = MatchKind> {
    prop_oneof![
        Just(MatchKind::Exact),
        Just(MatchKind::Prefix),
        Just(MatchKind::Contains),
    ]
}

proptest! {
    #[test]
    fn prop_expect_ok_maps_error_preserving_exact_message(message in ".*") {
        let res = expect_ok(MetaResponse::Error {
            message: message.clone(),
        });
        match res {
            Err(err) => prop_assert_eq!(err.to_string(), message),
            Ok(other) => {
                return Err(TestCaseError::fail(format!(
                    "expected Err for MetaResponse::Error, got Ok({other:?})"
                )));
            }
        }
    }

    #[test]
    fn prop_expect_ok_preserves_non_error_variants(
        flag in any::<bool>(),
        hash_opt in prop::option::of(any::<[u8; 32]>()),
        deleted in any::<u32>(),
        migrated in any::<usize>(),
        warning in prop::option::of(".*"),
        item_name in "[a-z0-9_.-]{1,24}",
        match_kind in arb_match_kind(),
        is_hash_match in any::<bool>(),
    ) {
        let hash = hash_opt.map(Hash::from_bytes);

        prop_assert!(matches!(
            expect_ok(MetaResponse::Put { success: flag }),
            Ok(MetaResponse::Put { success }) if success == flag
        ), "expected Ok");
        prop_assert!(matches!(
            expect_ok(MetaResponse::Get { hash }),
            Ok(MetaResponse::Get { hash: got }) if got == hash
        ), "expected Ok");
        prop_assert!(matches!(
            expect_ok(MetaResponse::Delete { success: flag }),
            Ok(MetaResponse::Delete { success }) if success == flag
        ), "expected Ok");
        prop_assert!(matches!(
            expect_ok(MetaResponse::Rename { success: flag }),
            Ok(MetaResponse::Rename { success }) if success == flag
        ), "expected Ok");
        prop_assert!(matches!(
            expect_ok(MetaResponse::Copy { success: flag }),
            Ok(MetaResponse::Copy { success }) if success == flag
        ), "expected Ok");
        prop_assert!(matches!(
            expect_ok(MetaResponse::SetTag { success: flag }),
            Ok(MetaResponse::SetTag { success }) if success == flag
        ), "expected Ok");
        prop_assert!(matches!(
            expect_ok(MetaResponse::DelTag { success: flag, deleted }),
            Ok(MetaResponse::DelTag { success, deleted: d }) if success == flag && d == deleted
        ), "expected deleted");
        prop_assert!(matches!(
            expect_ok(MetaResponse::MigrateTags { migrated }),
            Ok(MetaResponse::MigrateTags { migrated: m }) if m == migrated
        ), "expected Ok");
        prop_assert!(matches!(
            expect_ok(MetaResponse::Published { warning: warning.clone() }),
            Ok(MetaResponse::Published { warning: w }) if w == warning
        ), "expected Ok");
        prop_assert!(matches!(
            expect_ok(MetaResponse::Unpublished { success: flag }),
            Ok(MetaResponse::Unpublished { success }) if success == flag
        ), "expected Ok");

        let find_resp = MetaResponse::Find {
            matches: vec![FindMatch {
                hash: Hash::from_bytes([5; 32]),
                name: item_name.clone(),
                kind: match_kind,
                is_hash_match,
            }],
        };
        prop_assert!(matches!(
            expect_ok(find_resp),
            Ok(MetaResponse::Find { matches }) if matches.len() == 1 && matches[0].name == item_name
        ), "expected Ok");

        let list_resp = MetaResponse::List {
            items: vec![ListEntry {
                hash: Hash::from_bytes([6; 32]),
                name: item_name.clone(),
                origin: None,
                uploaded_at: None,
            }],
        };
        prop_assert!(matches!(
            expect_ok(list_resp),
            Ok(MetaResponse::List { items }) if items.len() == 1 && items[0].name == item_name
        ), "expected Ok");
    }

    #[test]
    fn prop_meta_requester_and_decode_meta_exact_roundtrip(
        filename in "[a-zA-Z0-9_./-]{0,64}",
        hash_bytes in any::<[u8; 32]>(),
        replace in any::<bool>(),
        success in any::<bool>(),
        trailing in proptest::collection::vec(any::<u8>(), 1..=16),
    ) {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread().build() else {
            return Err(TestCaseError::fail("failed to build current-thread tokio runtime"));
        };
        let hash = Hash::from_bytes(hash_bytes);
        let req = if replace {
            MetaRequest::PutReplacing {
                filename: filename.clone(),
                hash,
            }
        } else {
            MetaRequest::Put {
                filename: filename.clone(),
                hash,
            }
        };

        let mut requester = LoopbackWireRequester {
            canned: MetaResponse::Put { success },
            last_wire_req: Vec::new(),
        };

        let res = rt.block_on(async { requester.request(req).await });
        prop_assert!(matches!(res, Ok(MetaResponse::Put { success: s }) if s == success), "expected Ok");

        let Ok(decoded_req) = decode_meta_exact::<MetaRequest>(&requester.last_wire_req) else {
            return Err(TestCaseError::fail("recorded wire request must decode cleanly"));
        };
        match (replace, decoded_req) {
            (false, MetaRequest::Put { filename: f, hash: h }) => {
                prop_assert_eq!(f, filename);
                prop_assert_eq!(h, hash);
            }
            (true, MetaRequest::PutReplacing { filename: f, hash: h }) => {
                prop_assert_eq!(f, filename);
                prop_assert_eq!(h, hash);
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "unexpected decoded request variant: {other:?}"
                )));
            }
        }

        // Trailing bytes on wire must be rejected by decode_meta_exact.
        let mut padded = requester.last_wire_req;
        padded.extend_from_slice(&trailing);
        prop_assert!(decode_meta_exact::<MetaRequest>(&padded).is_err());
    }
}

#[test]
fn capped_response_error_names_exact_limit_and_constants_hold() {
    assert_eq!(MAX_RESPONSE_BYTES, 64 * 1024 * 1024);
    assert_eq!(META_RESPONSE_TIMEOUT, Duration::from_secs(45));
    let err = capped_response_error(ReadToEndError::TooLong);
    let rendered = err.to_string();
    assert!(rendered.contains(&MAX_RESPONSE_BYTES.to_string()));
    assert!(rendered.contains("response too large"));
}
