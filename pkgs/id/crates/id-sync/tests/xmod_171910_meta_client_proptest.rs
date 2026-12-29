//! Property-based tests for `id_sync::meta_client` (#1617, #1761).
//!
//! Covers:
//! 1. `expect_ok` exact error-message propagation and `decode_meta_exact` trailing-byte rejection.
//! 2. `List` and `Find` payload preservation across postcard wire round-trips and `expect_ok`.
//! 3. Scalar `MetaResponse` variant preservation across wire round-trips and `expect_ok`.
//! 4. `MetaRequester` contract (`MetaResponse::Error` returned as `Ok`, converted by `expect_ok`)
//!    and exact request wire round-trip decoding.
//! 5. `capped_response_error(ReadToEndError::TooLong)` contract, cap/timeout invariants, and
//!    truncated frame rejection in `decode_meta_exact`.

#![forbid(unsafe_code)]

use std::time::Duration;

use anyhow::Result;
use id_sync::meta_client::{
    MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, MetaRequester, capped_response_error, expect_ok,
};
use id_sync::protocol::{
    FindMatch, ListEntry, MAX_REQUEST_BYTES, MatchKind, MetaRequest, MetaResponse,
    decode_meta_exact,
};
use iroh::endpoint::ReadToEndError;
use iroh_blobs::Hash;
use proptest::prelude::*;

fn require_ok<T, E: std::fmt::Debug>(res: Result<T, E>, ctx: &str) -> Result<T, TestCaseError> {
    res.map_err(|err| TestCaseError::fail(format!("{ctx}: unexpected error {err:?}")))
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
        "[a-zA-Z0-9._/-]{0,48}",
        prop::option::of("[a-z0-9]{1,32}"),
        any::<Option<u64>>(),
    )
        .prop_map(|(bytes, name, origin, uploaded_at)| ListEntry {
            hash: Hash::from_bytes(bytes),
            name,
            origin,
            uploaded_at,
        })
}

fn arb_find_match() -> impl Strategy<Value = FindMatch> {
    (
        any::<[u8; 32]>(),
        "[a-zA-Z0-9._/-]{0,48}",
        arb_match_kind(),
        any::<bool>(),
    )
        .prop_map(|(bytes, name, kind, is_hash_match)| FindMatch {
            hash: Hash::from_bytes(bytes),
            name,
            kind,
            is_hash_match,
        })
}

struct RecordingRequester {
    next_response: Option<MetaResponse>,
    wire_requests: Vec<Vec<u8>>,
}

impl RecordingRequester {
    fn new(resp: MetaResponse) -> Self {
        Self {
            next_response: Some(resp),
            wire_requests: Vec::new(),
        }
    }
}

impl MetaRequester for RecordingRequester {
    async fn request(&mut self, req: MetaRequest) -> Result<MetaResponse> {
        let encoded = postcard::to_allocvec(&req)?;
        self.wire_requests.push(encoded);
        Ok(self
            .next_response
            .take()
            .unwrap_or(MetaResponse::Put { success: false }))
    }
}

proptest! {
    #[test]
    fn prop_expect_ok_error_message_and_trailing_bytes_decode_rejection(
        message in ".{0,256}",
        trailing in prop::collection::vec(any::<u8>(), 1..16),
    ) {
        let resp = MetaResponse::Error {
            message: message.clone(),
        };
        let wire = require_ok(postcard::to_allocvec(&resp), "encode Error")?;
        let decoded: MetaResponse = require_ok(decode_meta_exact(&wire), "decode Error")?;

        let err = match expect_ok(decoded) {
            Err(e) => e,
            Ok(other) => {
                return Err(TestCaseError::fail(format!(
                    "expected Err for MetaResponse::Error, got Ok({other:?})"
                )));
            }
        };
        prop_assert_eq!(err.to_string(), message);

        let mut with_trailing = wire;
        with_trailing.extend_from_slice(&trailing);
        prop_assert!(
            decode_meta_exact::<MetaResponse>(&with_trailing).is_err(),
            "decode_meta_exact must reject non-empty trailing bytes"
        );
    }

    #[test]
    fn prop_expect_ok_preserves_list_and_find_payloads_through_wire_roundtrip(
        items in prop::collection::vec(arb_list_entry(), 0..24),
        matches in prop::collection::vec(arb_find_match(), 0..24),
    ) {
        let list_wire = require_ok(
            postcard::to_allocvec(&MetaResponse::List {
                items: items.clone(),
            }),
            "encode List",
        )?;
        prop_assert!(list_wire.len() < MAX_RESPONSE_BYTES);
        let decoded_list: MetaResponse =
            require_ok(decode_meta_exact(&list_wire), "decode List")?;
        let ok_list = require_ok(expect_ok(decoded_list), "expect_ok List")?;
        match ok_list {
            MetaResponse::List { items: got } => {
                prop_assert_eq!(got.len(), items.len());
                for (g, e) in got.iter().zip(items.iter()) {
                    prop_assert_eq!(g.hash, e.hash);
                    prop_assert_eq!(&g.name, &e.name);
                    prop_assert_eq!(&g.origin, &e.origin);
                    prop_assert_eq!(g.uploaded_at, e.uploaded_at);
                }
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected MetaResponse::List, got {other:?}"
                )));
            }
        }

        let find_wire = require_ok(
            postcard::to_allocvec(&MetaResponse::Find {
                matches: matches.clone(),
            }),
            "encode Find",
        )?;
        prop_assert!(find_wire.len() < MAX_RESPONSE_BYTES);
        let decoded_find: MetaResponse =
            require_ok(decode_meta_exact(&find_wire), "decode Find")?;
        let ok_find = require_ok(expect_ok(decoded_find), "expect_ok Find")?;
        match ok_find {
            MetaResponse::Find { matches: got } => {
                prop_assert_eq!(got.len(), matches.len());
                for (g, e) in got.iter().zip(matches.iter()) {
                    prop_assert_eq!(g.hash, e.hash);
                    prop_assert_eq!(&g.name, &e.name);
                    prop_assert_eq!(g.kind, e.kind);
                    prop_assert_eq!(g.is_hash_match, e.is_hash_match);
                }
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected MetaResponse::Find, got {other:?}"
                )));
            }
        }
    }

    #[test]
    fn prop_expect_ok_preserves_all_scalar_variants_and_roundtrips(
        flag in any::<bool>(),
        hash_opt in prop::option::of(any::<[u8; 32]>()),
        deleted in any::<u32>(),
        migrated in any::<usize>(),
        warning in prop::option::of(".{0,64}"),
    ) {
        let hash = hash_opt.map(Hash::from_bytes);

        let variants = vec![
            MetaResponse::Put { success: flag },
            MetaResponse::Get { hash },
            MetaResponse::Delete { success: flag },
            MetaResponse::Rename { success: flag },
            MetaResponse::Copy { success: flag },
            MetaResponse::SetTag { success: flag },
            MetaResponse::DelTag {
                success: flag,
                deleted,
            },
            MetaResponse::MigrateTags { migrated },
            MetaResponse::Published {
                warning: warning.clone(),
            },
            MetaResponse::Unpublished { success: flag },
        ];

        for variant in variants {
            let wire = require_ok(postcard::to_allocvec(&variant), "encode scalar variant")?;
            let decoded: MetaResponse =
                require_ok(decode_meta_exact(&wire), "decode scalar variant")?;
            let ok_resp = require_ok(expect_ok(decoded), "expect_ok scalar variant")?;
            match ok_resp {
                MetaResponse::Put { success }
                | MetaResponse::Delete { success }
                | MetaResponse::Rename { success }
                | MetaResponse::Copy { success }
                | MetaResponse::SetTag { success }
                | MetaResponse::Unpublished { success } => prop_assert_eq!(success, flag),
                MetaResponse::Get { hash: got } => prop_assert_eq!(got, hash),
                MetaResponse::DelTag {
                    success,
                    deleted: got_deleted,
                } => {
                    prop_assert_eq!(success, flag);
                    prop_assert_eq!(got_deleted, deleted);
                }
                MetaResponse::MigrateTags {
                    migrated: got_migrated,
                } => prop_assert_eq!(got_migrated, migrated),
                MetaResponse::Published {
                    warning: got_warning,
                } => prop_assert_eq!(got_warning, warning.clone()),
                other => {
                    return Err(TestCaseError::fail(format!(
                        "unexpected variant after roundtrip: {other:?}"
                    )));
                }
            }
        }
    }

    #[test]
    fn prop_meta_requester_trait_preserves_request_wire_bytes_and_handles_error_vs_ok(
        filename in "[a-zA-Z0-9._/-]{1,64}",
        hash_bytes in any::<[u8; 32]>(),
        replace in any::<bool>(),
        err_msg in ".{1,128}",
    ) {
        let rt = require_ok(
            tokio::runtime::Builder::new_current_thread().build(),
            "build current_thread runtime",
        )?;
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

        let mut stub = RecordingRequester::new(MetaResponse::Error {
            message: err_msg.clone(),
        });
        let raw_resp = require_ok(rt.block_on(stub.request(req)), "MetaRequester::request")?;

        // Per MetaRequester contract, MetaResponse::Error is returned as Ok(...)
        // and only converted to Err by expect_ok.
        let converted = match expect_ok(raw_resp) {
            Err(e) => e,
            Ok(other) => {
                return Err(TestCaseError::fail(format!(
                    "expected expect_ok to fail on Error, got Ok({other:?})"
                )));
            }
        };
        prop_assert_eq!(converted.to_string(), err_msg);

        prop_assert_eq!(stub.wire_requests.len(), 1);
        let decoded_req: MetaRequest =
            require_ok(decode_meta_exact(&stub.wire_requests[0]), "decode recorded request")?;
        match (replace, decoded_req) {
            (true, MetaRequest::PutReplacing { filename: f, hash: h })
            | (false, MetaRequest::Put { filename: f, hash: h }) => {
                prop_assert_eq!(f, filename);
                prop_assert_eq!(h, hash);
            }
            (r, other) => {
                return Err(TestCaseError::fail(format!(
                    "replace={r} decoded unexpected MetaRequest: {other:?}"
                )));
            }
        }
    }

    #[test]
    fn prop_capped_response_error_and_truncated_list_frame_rejection(
        items in prop::collection::vec(arb_list_entry(), 1..12),
        cut_ratio in 0usize..100usize,
    ) {
        prop_assert!(MAX_RESPONSE_BYTES > MAX_REQUEST_BYTES);
        prop_assert!(META_RESPONSE_TIMEOUT > Duration::ZERO);

        let too_long_msg = capped_response_error(ReadToEndError::TooLong).to_string();
        prop_assert_eq!(
            too_long_msg,
            format!("response too large: exceeds the {MAX_RESPONSE_BYTES}-byte limit")
        );

        let wire = require_ok(
            postcard::to_allocvec(&MetaResponse::List { items }),
            "encode non-empty List",
        )?;
        prop_assert!(!wire.is_empty());

        // Any strict prefix (0..wire.len()) of a non-empty List frame must fail decoding.
        let cut = cut_ratio % wire.len();
        prop_assert!(
            decode_meta_exact::<MetaResponse>(&wire[..cut]).is_err(),
            "truncated prefix of length {cut} out of {} must fail decoding",
            wire.len()
        );
    }
}
