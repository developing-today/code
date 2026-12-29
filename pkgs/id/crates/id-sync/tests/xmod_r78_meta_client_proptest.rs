#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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

struct StubRequester {
    response: Option<MetaResponse>,
    recorded_wire: Vec<Vec<u8>>,
}

impl StubRequester {
    fn new(response: MetaResponse) -> Self {
        Self {
            response: Some(response),
            recorded_wire: Vec::new(),
        }
    }
}

impl MetaRequester for StubRequester {
    async fn request(&mut self, req: MetaRequest) -> Result<MetaResponse> {
        let encoded = postcard::to_allocvec(&req)?;
        self.recorded_wire.push(encoded);
        Ok(self
            .response
            .take()
            .unwrap_or(MetaResponse::Put { success: true }))
    }
}

#[test]
fn test_meta_client_constants_and_too_long_error() {
    assert_eq!(MAX_RESPONSE_BYTES, 64 * 1024 * 1024);
    assert_eq!(META_RESPONSE_TIMEOUT, Duration::from_secs(45));

    let err = capped_response_error(ReadToEndError::TooLong);
    assert_eq!(
        format!("{err}"),
        format!("response too large: exceeds the {MAX_RESPONSE_BYTES}-byte limit")
    );
}

proptest! {
    /// `expect_ok` always converts `MetaResponse::Error` into `Err` carrying the
    /// exact message string without altering or truncating it.
    #[test]
    fn prop_expect_ok_propagates_exact_error_message(message in ".{0,256}") {
        let err = expect_ok(MetaResponse::Error {
            message: message.clone(),
        })
        .expect_err("MetaResponse::Error must return Err");
        prop_assert_eq!(format!("{err}"), message);
    }

    /// `expect_ok` passes every non-error `MetaResponse` variant through
    /// unchanged.
    #[test]
    fn prop_expect_ok_preserves_non_error_variants(
        flag in any::<bool>(),
        hash_opt in prop::option::of(any::<[u8; 32]>()),
        deleted in any::<u32>(),
        migrated in any::<usize>(),
        warning in prop::option::of(".{0,64}"),
        item_name in "[a-z0-9_.-]{1,32}",
    ) {
        let hash = hash_opt.map(Hash::from_bytes);
        prop_assert!(matches!(
            expect_ok(MetaResponse::Put { success: flag }).unwrap(),
            MetaResponse::Put { success } if success == flag
        ), "meta response round-trips");
        prop_assert!(matches!(
            expect_ok(MetaResponse::Get { hash }).unwrap(),
            MetaResponse::Get { hash: got } if got == hash
        ), "meta response round-trips");
        prop_assert!(matches!(
            expect_ok(MetaResponse::Delete { success: flag }).unwrap(),
            MetaResponse::Delete { success } if success == flag
        ), "meta response round-trips");
        prop_assert!(matches!(
            expect_ok(MetaResponse::Rename { success: flag }).unwrap(),
            MetaResponse::Rename { success } if success == flag
        ), "meta response round-trips");
        prop_assert!(matches!(
            expect_ok(MetaResponse::Copy { success: flag }).unwrap(),
            MetaResponse::Copy { success } if success == flag
        ), "meta response round-trips");
        prop_assert!(matches!(
            expect_ok(MetaResponse::SetTag { success: flag }).unwrap(),
            MetaResponse::SetTag { success } if success == flag
        ), "meta response round-trips");
        prop_assert!(matches!(
            expect_ok(MetaResponse::DelTag { success: flag, deleted }).unwrap(),
            MetaResponse::DelTag { success, deleted: got } if success == flag && got == deleted
        ), "meta response round-trips");
        prop_assert!(matches!(
            expect_ok(MetaResponse::MigrateTags { migrated }).unwrap(),
            MetaResponse::MigrateTags { migrated: got } if got == migrated
        ), "meta response round-trips");
        prop_assert!(matches!(
            expect_ok(MetaResponse::Published { warning: warning.clone() }).unwrap(),
            MetaResponse::Published { warning: got } if got == warning
        ), "meta response round-trips");
        prop_assert!(matches!(
            expect_ok(MetaResponse::Unpublished { success: flag }).unwrap(),
            MetaResponse::Unpublished { success } if success == flag
        ), "meta response round-trips");

        let entry_hash = Hash::from_bytes(hash_opt.unwrap_or([3_u8; 32]));
        let list_resp = expect_ok(MetaResponse::List {
            items: vec![ListEntry {
                hash: entry_hash,
                name: item_name.clone(),
                origin: None,
                uploaded_at: None,
            }],
        })
        .unwrap();
        prop_assert!(matches!(
            list_resp,
            MetaResponse::List { items } if items.len() == 1 && items[0].name == item_name
        ), "meta response round-trips");

        let find_resp = expect_ok(MetaResponse::Find {
            matches: vec![FindMatch {
                hash: entry_hash,
                name: item_name.clone(),
                kind: MatchKind::Contains,
                is_hash_match: flag,
            }],
        })
        .unwrap();
        prop_assert!(matches!(
            find_resp,
            MetaResponse::Find { matches }
                if matches.len() == 1
                    && matches[0].name == item_name
                    && matches[0].is_hash_match == flag
        ), "meta response round-trips");
    }

    /// Any `MetaRequester` implementation composes cleanly with `expect_ok` and
    /// preserves exact postcard request encoding for `Put` and `PutReplacing`.
    #[test]
    fn prop_meta_requester_roundtrips_put_requests_and_composes_with_expect_ok(
        filename in "[a-z0-9/_.-]{1,64}",
        hash_bytes in any::<[u8; 32]>(),
        replace in any::<bool>(),
        fail_msg in prop::option::of(".{1,64}"),
    ) {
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

        let response = match &fail_msg {
            Some(message) => MetaResponse::Error {
                message: message.clone(),
            },
            None => MetaResponse::Put { success: true },
        };
        let mut requester = StubRequester::new(response);
        let raw_resp = futures_lite::future::block_on(requester.request(req)).unwrap();

        prop_assert_eq!(requester.recorded_wire.len(), 1);
        let decoded: MetaRequest = decode_meta_exact(&requester.recorded_wire[0]).unwrap();
        match (replace, decoded) {
            (false, MetaRequest::Put { filename: got_name, hash: got_hash })
            | (true, MetaRequest::PutReplacing { filename: got_name, hash: got_hash }) => {
                prop_assert_eq!(got_name, filename);
                prop_assert_eq!(got_hash, hash);
            }
            (want_replace, other) => {
                prop_assert!(false, "replace={want_replace} decoded unexpected variant {other:?}");
            }
        }

        match fail_msg {
            Some(expected) => {
                let err = expect_ok(raw_resp).expect_err("Error response must fail expect_ok");
                prop_assert_eq!(format!("{err}"), expected);
            }
            None => {
                prop_assert!(matches!(
                    expect_ok(raw_resp).unwrap(),
                    MetaResponse::Put { success: true }
                ), "meta response round-trips");
            }
        }
    }
}
