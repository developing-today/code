#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Integration property-based tests for `id_sync::meta_client`
//! (run `082533`, `MetaRequester` composition, rich `MetaResponse` pass-through, and error determinism).

use std::future::Future;

use anyhow::Result;
use id_sync::meta_client::{
    MAX_RESPONSE_BYTES, MetaRequester, capped_response_error, expect_ok,
};
use id_sync::protocol::{FindMatch, MatchKind, MetaRequest, MetaResponse};
use iroh::endpoint::ReadToEndError;
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::collection::vec;
use proptest::prelude::*;

struct StubRequester {
    canned: Option<MetaResponse>,
}

impl MetaRequester for StubRequester {
    fn request(&mut self, _req: MetaRequest) -> impl Future<Output = Result<MetaResponse>> {
        let resp = self.canned.take();
        async move {
            match resp {
                Some(r) => Ok(r),
                None => Err(anyhow::anyhow!("no canned response")),
            }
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

proptest! {
    #[test]
    fn expect_ok_preserves_get_with_arbitrary_blob_hash(
        payload in vec(any::<u8>(), 0..128),
    ) {
        let expected = Hash::new(&payload);
        let res = expect_ok(MetaResponse::Get {
            hash: Some(expected),
        });
        let preserved = matches!(
            res,
            Ok(MetaResponse::Get { hash: Some(actual) }) if actual == expected
        );
        prop_assert!(preserved);
    }

    #[test]
    fn expect_ok_preserves_whoami_fields_verbatim(
        key_bytes in any::<[u8; 32]>(),
        version in "[0-9a-zA-Z._+-]{0,24}",
        can_write in any::<bool>(),
        open_writes in any::<bool>(),
    ) {
        let node_id = SecretKey::from_bytes(&key_bytes).public();
        let res = expect_ok(MetaResponse::Whoami {
            node_id,
            version: version.clone(),
            can_write,
            open_writes,
        });
        let preserved = matches!(
            res,
            Ok(MetaResponse::Whoami {
                node_id: actual_id,
                version: actual_ver,
                can_write: actual_cw,
                open_writes: actual_ow,
            }) if actual_id == node_id
                && actual_ver == version
                && actual_cw == can_write
                && actual_ow == open_writes
        );
        prop_assert!(preserved);
    }

    #[test]
    fn expect_ok_preserves_find_matches_order_and_fields(
        items in vec(("[a-z0-9._-]{1,20}", arb_match_kind(), any::<bool>()), 0..12),
    ) {
        let matches: Vec<FindMatch> = items
            .iter()
            .map(|(name, kind, is_hash_match)| FindMatch {
                hash: Hash::new(name.as_bytes()),
                name: name.clone(),
                kind: *kind,
                is_hash_match: *is_hash_match,
            })
            .collect();
        let expected_len = matches.len();
        let res = expect_ok(MetaResponse::Find { matches });
        match res {
            Ok(MetaResponse::Find { matches: out }) => {
                prop_assert_eq!(out.len(), expected_len);
                for (actual, (name, _kind, is_hash_match)) in out.iter().zip(items.iter()) {
                    prop_assert_eq!(actual.name.as_str(), name.as_str());
                    prop_assert_eq!(actual.hash, Hash::new(name.as_bytes()));
                    prop_assert_eq!(actual.is_hash_match, *is_hash_match);
                }
            }
            _ => prop_assert!(false, "expected Ok(MetaResponse::Find)"),
        }
    }

    #[test]
    fn meta_requester_trait_stub_composes_with_expect_ok(
        is_ok_variant in any::<bool>(),
        success in any::<bool>(),
        message in "[^\x00]{1,64}",
    ) {
        let canned = if is_ok_variant {
            MetaResponse::Put { success }
        } else {
            MetaResponse::Error {
                message: message.clone(),
            }
        };
        let mut stub = StubRequester {
            canned: Some(canned),
        };
        let raw = futures_lite::future::block_on(stub.request(MetaRequest::List));
        match raw {
            Err(_) => prop_assert!(false, "stub requester must return Ok(MetaResponse)"),
            Ok(resp) => {
                let checked = expect_ok(resp);
                if is_ok_variant {
                    let preserved = matches!(
                        checked,
                        Ok(MetaResponse::Put { success: s }) if s == success
                    );
                    prop_assert!(preserved);
                } else {
                    match checked {
                        Ok(_) => prop_assert!(false, "Error variant must fail expect_ok"),
                        Err(err) => prop_assert_eq!(format!("{err}"), message),
                    }
                }
            }
        }
    }

    #[test]
    fn capped_response_error_is_deterministic_and_names_limit(
        _seed in any::<u8>(),
    ) {
        let a = capped_response_error(ReadToEndError::TooLong).to_string();
        let b = capped_response_error(ReadToEndError::TooLong).to_string();
        let limit_str = format!("{MAX_RESPONSE_BYTES}");
        prop_assert_eq!(&a, &b);
        prop_assert!(!a.is_empty());
        prop_assert!(a.contains(limit_str.as_str()));
        prop_assert!(!a.contains("stream too long"));
    }
}
