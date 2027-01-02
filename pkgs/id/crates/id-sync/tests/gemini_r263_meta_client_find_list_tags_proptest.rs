//! Property-based tests for `id_sync::meta_client` response framing, `expect_ok`,
//! `capped_response_error`, and `MetaRequester` contract across `List`, `Find`,
//! `FindWindow`, `GetTags`, and `SearchTags` payloads (`Refs #1617`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::future::Future;
use std::time::Duration;

use anyhow::Result;
use id_sync::meta_client::{
    MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, MetaRequester, capped_response_error, expect_ok,
};
use id_sync::protocol::{
    FindMatch, ListEntry, MatchKind, MetaRequest, MetaResponse, WireTag, decode_meta_exact,
};
use iroh::endpoint::ReadToEndError;
use iroh_blobs::Hash;
use proptest::prelude::*;

fn arb_match_kind() -> impl Strategy<Value = MatchKind> {
    prop_oneof![
        Just(MatchKind::Exact),
        Just(MatchKind::Prefix),
        Just(MatchKind::Contains),
    ]
}

fn arb_find_match() -> impl Strategy<Value = FindMatch> {
    (any::<[u8; 32]>(), ".*", arb_match_kind(), any::<bool>()).prop_map(
        |(hash_bytes, name, kind, is_hash_match)| FindMatch {
            hash: Hash::from_bytes(hash_bytes),
            name,
            kind,
            is_hash_match,
        },
    )
}

fn arb_list_entry() -> impl Strategy<Value = ListEntry> {
    (
        any::<[u8; 32]>(),
        ".*",
        prop::option::of(".*"),
        prop::option::of(any::<u64>()),
    )
        .prop_map(|(hash_bytes, name, origin, uploaded_at)| ListEntry {
            hash: Hash::from_bytes(hash_bytes),
            name,
            origin,
            uploaded_at,
        })
}

fn arb_wire_tag() -> impl Strategy<Value = WireTag> {
    (
        prop::collection::vec(any::<u8>(), 0..32),
        prop::collection::vec(any::<u8>(), 0..32),
        prop::option::of(prop::collection::vec(any::<u8>(), 0..32)),
    )
        .prop_map(|(subject, key, value)| WireTag {
            subject,
            key,
            value,
        })
}

struct MockMetaRequester {
    canned: Option<MetaResponse>,
}

impl MetaRequester for MockMetaRequester {
    fn request(&mut self, _req: MetaRequest) -> impl Future<Output = Result<MetaResponse>> {
        let resp = self
            .canned
            .take()
            .ok_or_else(|| anyhow::anyhow!("mock exhausted"));
        std::future::ready(resp)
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

proptest! {
    #[test]
    fn list_response_roundtrips_through_decode_meta_exact_and_expect_ok(
        items in prop::collection::vec(arb_list_entry(), 0..16),
    ) {
        let wire = postcard::to_allocvec(&MetaResponse::List { items: items.clone() })
            .expect("postcard encode for List must succeed");
        let decoded: MetaResponse =
            decode_meta_exact(&wire).expect("decode_meta_exact must accept exact List frame");
        let passed = expect_ok(decoded).expect("List response must pass expect_ok");
        match passed {
            MetaResponse::List { items: got } => prop_assert_eq!(got, items),
            other => prop_assert!(false, "expected MetaResponse::List, got {other:?}"),
        }
    }

    #[test]
    fn find_and_find_window_roundtrip_and_pass_expect_ok(
        matches in prop::collection::vec(arb_find_match(), 0..16),
        total in any::<u64>(),
    ) {
        let find_wire = postcard::to_allocvec(&MetaResponse::Find {
            matches: matches.clone(),
        })
        .expect("postcard encode for Find must succeed");
        let find_decoded: MetaResponse =
            decode_meta_exact(&find_wire).expect("decode_meta_exact must accept exact Find frame");
        match expect_ok(find_decoded).expect("Find response must pass expect_ok") {
            MetaResponse::Find { matches: got } => {
                prop_assert_eq!(got.len(), matches.len());
                for (a, b) in got.iter().zip(matches.iter()) {
                    prop_assert_eq!(a.hash, b.hash);
                    prop_assert_eq!(&a.name, &b.name);
                    prop_assert_eq!(a.kind, b.kind);
                    prop_assert_eq!(a.is_hash_match, b.is_hash_match);
                }
            }
            other => prop_assert!(false, "expected MetaResponse::Find, got {other:?}"),
        }

        let win_wire = postcard::to_allocvec(&MetaResponse::FindWindow {
            total,
            matches: matches.clone(),
        })
        .expect("postcard encode for FindWindow must succeed");
        let win_decoded: MetaResponse = decode_meta_exact(&win_wire)
            .expect("decode_meta_exact must accept exact FindWindow frame");
        match expect_ok(win_decoded).expect("FindWindow response must pass expect_ok") {
            MetaResponse::FindWindow {
                total: got_total,
                matches: got_matches,
            } => {
                prop_assert_eq!(got_total, total);
                prop_assert_eq!(got_matches.len(), matches.len());
                for (a, b) in got_matches.iter().zip(matches.iter()) {
                    prop_assert_eq!(a.hash, b.hash);
                    prop_assert_eq!(&a.name, &b.name);
                    prop_assert_eq!(a.kind, b.kind);
                    prop_assert_eq!(a.is_hash_match, b.is_hash_match);
                }
            }
            other => prop_assert!(false, "expected MetaResponse::FindWindow, got {other:?}"),
        }
    }

    #[test]
    fn get_tags_and_search_tags_preserve_arbitrary_binary_payloads(
        tags in prop::collection::vec(arb_wire_tag(), 0..16),
    ) {
        let get_wire = postcard::to_allocvec(&MetaResponse::GetTags { tags: tags.clone() })
            .expect("postcard encode for GetTags must succeed");
        let get_decoded: MetaResponse = decode_meta_exact(&get_wire)
            .expect("decode_meta_exact must accept exact GetTags frame");
        match expect_ok(get_decoded).expect("GetTags must pass expect_ok") {
            MetaResponse::GetTags { tags: got } => prop_assert_eq!(got, tags.clone()),
            other => prop_assert!(false, "expected MetaResponse::GetTags, got {other:?}"),
        }

        let search_wire = postcard::to_allocvec(&MetaResponse::SearchTags { tags: tags.clone() })
            .expect("postcard encode for SearchTags must succeed");
        let search_decoded: MetaResponse = decode_meta_exact(&search_wire)
            .expect("decode_meta_exact must accept exact SearchTags frame");
        match expect_ok(search_decoded).expect("SearchTags must pass expect_ok") {
            MetaResponse::SearchTags { tags: got } => prop_assert_eq!(got, tags),
            other => prop_assert!(false, "expected MetaResponse::SearchTags, got {other:?}"),
        }
    }

    #[test]
    fn decode_meta_exact_rejects_trailing_bytes_on_list_and_tags_frames(
        items in prop::collection::vec(arb_list_entry(), 0..8),
        tags in prop::collection::vec(arb_wire_tag(), 0..8),
        trailing in prop::collection::vec(any::<u8>(), 1..16),
    ) {
        let mut list_wire = postcard::to_allocvec(&MetaResponse::List { items })
            .expect("postcard encode for List must succeed");
        list_wire.extend_from_slice(&trailing);
        let list_err = decode_meta_exact::<MetaResponse>(&list_wire)
            .expect_err("trailing bytes after List response must be rejected");
        prop_assert!(list_err.to_string().contains("trailing bytes"));

        let mut tags_wire = postcard::to_allocvec(&MetaResponse::GetTags { tags })
            .expect("postcard encode for GetTags must succeed");
        tags_wire.extend_from_slice(&trailing);
        let tags_err = decode_meta_exact::<MetaResponse>(&tags_wire)
            .expect_err("trailing bytes after GetTags response must be rejected");
        prop_assert!(tags_err.to_string().contains("trailing bytes"));
    }

    #[test]
    fn meta_requester_trait_preserves_error_messages_through_expect_ok(
        message in ".*",
    ) {
        let mut client = MockMetaRequester {
            canned: Some(MetaResponse::Error {
                message: message.clone(),
            }),
        };
        let raw = futures_lite::future::block_on(client.request(MetaRequest::List))
            .expect("MetaRequester returns MetaResponse::Error inside Ok");
        let err = expect_ok(raw).expect_err("expect_ok must turn MetaResponse::Error into Err");
        prop_assert_eq!(err.to_string(), message);
    }
}
