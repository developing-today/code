//! Property-based tests for [`id_sync::meta_client`] public response handling,
//! wire round-trips, and [`MetaRequester`] contracts.
//!
//! Refs #1617 #1761 #4406

use std::collections::BTreeMap;
use std::time::Duration;

use anyhow::Result;
use futures_lite::future::block_on;
use id_sync::meta_client::{
    MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, MetaRequester, capped_response_error, expect_ok,
};
use id_sync::protocol::{
    FindMatch, ListEntry, MatchKind, MetaRequest, MetaResponse, decode_meta_exact,
};
use iroh::endpoint::ReadToEndError;
use iroh_blobs::Hash;
use proptest::prelude::*;

#[derive(Debug, Default)]
struct StubRequester {
    stored: BTreeMap<String, Hash>,
    force_error: Option<String>,
}

impl MetaRequester for StubRequester {
    async fn request(&mut self, req: MetaRequest) -> Result<MetaResponse> {
        if let Some(message) = &self.force_error {
            return Ok(MetaResponse::Error {
                message: message.clone(),
            });
        }
        match req {
            MetaRequest::Put { filename, hash } => {
                self.stored.insert(filename, hash);
                Ok(MetaResponse::Put { success: true })
            }
            MetaRequest::Get { filename } => Ok(MetaResponse::Get {
                hash: self.stored.get(&filename).copied(),
            }),
            MetaRequest::Delete { filename } => Ok(MetaResponse::Delete {
                success: self.stored.remove(&filename).is_some(),
            }),
            _ => Ok(MetaResponse::Error {
                message: "unsupported stub request".to_owned(),
            }),
        }
    }
}

fn match_kind_strategy() -> impl Strategy<Value = MatchKind> {
    prop_oneof![
        Just(MatchKind::Exact),
        Just(MatchKind::Prefix),
        Just(MatchKind::Contains),
    ]
}

proptest! {
    #[test]
    fn expect_ok_error_propagation_and_passthrough_oracle(
        error_msg in ".{0,64}",
        flag in any::<bool>(),
        hash_opt in prop::option::of(any::<[u8; 32]>()),
        deleted in any::<u32>(),
        migrated in any::<usize>(),
        warning in prop::option::of(".{0,32}"),
    ) {
        match expect_ok(MetaResponse::Error {
            message: error_msg.clone(),
        }) {
            Ok(other) => prop_assert!(false, "expected Err, got {other:?}"),
            Err(err) => prop_assert_eq!(err.to_string(), error_msg),
        }

        let hash = hash_opt.map(Hash::from_bytes);

        match expect_ok(MetaResponse::Put { success: flag }) {
            Ok(MetaResponse::Put { success }) => prop_assert_eq!(success, flag),
            other => prop_assert!(false, "unexpected Put outcome: {other:?}"),
        }
        match expect_ok(MetaResponse::Get { hash }) {
            Ok(MetaResponse::Get { hash: got }) => prop_assert_eq!(got, hash),
            other => prop_assert!(false, "unexpected Get outcome: {other:?}"),
        }
        match expect_ok(MetaResponse::Delete { success: flag }) {
            Ok(MetaResponse::Delete { success }) => prop_assert_eq!(success, flag),
            other => prop_assert!(false, "unexpected Delete outcome: {other:?}"),
        }
        match expect_ok(MetaResponse::Rename { success: flag }) {
            Ok(MetaResponse::Rename { success }) => prop_assert_eq!(success, flag),
            other => prop_assert!(false, "unexpected Rename outcome: {other:?}"),
        }
        match expect_ok(MetaResponse::Copy { success: flag }) {
            Ok(MetaResponse::Copy { success }) => prop_assert_eq!(success, flag),
            other => prop_assert!(false, "unexpected Copy outcome: {other:?}"),
        }
        match expect_ok(MetaResponse::SetTag { success: flag }) {
            Ok(MetaResponse::SetTag { success }) => prop_assert_eq!(success, flag),
            other => prop_assert!(false, "unexpected SetTag outcome: {other:?}"),
        }
        match expect_ok(MetaResponse::DelTag { success: flag, deleted }) {
            Ok(MetaResponse::DelTag { success, deleted: d }) => {
                prop_assert_eq!(success, flag);
                prop_assert_eq!(d, deleted);
            }
            other => prop_assert!(false, "unexpected DelTag outcome: {other:?}"),
        }
        match expect_ok(MetaResponse::MigrateTags { migrated }) {
            Ok(MetaResponse::MigrateTags { migrated: m }) => prop_assert_eq!(m, migrated),
            other => prop_assert!(false, "unexpected MigrateTags outcome: {other:?}"),
        }
        match expect_ok(MetaResponse::Published {
            warning: warning.clone(),
        }) {
            Ok(MetaResponse::Published { warning: w }) => prop_assert_eq!(w, warning),
            other => prop_assert!(false, "unexpected Published outcome: {other:?}"),
        }
        match expect_ok(MetaResponse::Unpublished { success: flag }) {
            Ok(MetaResponse::Unpublished { success }) => prop_assert_eq!(success, flag),
            other => prop_assert!(false, "unexpected Unpublished outcome: {other:?}"),
        }
    }

    #[test]
    fn meta_response_list_and_find_postcard_roundtrip_and_expect_ok(
        list_raw in prop::collection::vec(
            (any::<[u8; 32]>(), "[a-z0-9_.-]{1,24}", prop::option::of(any::<u64>())),
            0..=16,
        ),
        find_raw in prop::collection::vec(
            (
                any::<[u8; 32]>(),
                "[a-z0-9_.-]{1,24}",
                match_kind_strategy(),
                any::<bool>(),
            ),
            0..=16,
        ),
    ) {
        let items: Vec<ListEntry> = list_raw
            .into_iter()
            .map(|(h, name, uploaded_at)| ListEntry {
                hash: Hash::from_bytes(h),
                name,
                origin: None,
                uploaded_at,
            })
            .collect();
        let list_wire = match postcard::to_allocvec(&MetaResponse::List {
            items: items.clone(),
        }) {
            Ok(buf) => buf,
            Err(err) => {
                prop_assert!(false, "postcard encode List failed: {err}");
                return Ok(());
            }
        };
        prop_assert!(list_wire.len() <= MAX_RESPONSE_BYTES);
        let list_decoded: MetaResponse = match decode_meta_exact(&list_wire) {
            Ok(resp) => resp,
            Err(err) => {
                prop_assert!(false, "decode_meta_exact List failed: {err}");
                return Ok(());
            }
        };
        match expect_ok(list_decoded) {
            Ok(MetaResponse::List { items: got }) => {
                prop_assert_eq!(got.len(), items.len());
                for (g, e) in got.iter().zip(items.iter()) {
                    prop_assert_eq!(g.hash, e.hash);
                    prop_assert_eq!(&g.name, &e.name);
                    prop_assert_eq!(&g.origin, &e.origin);
                    prop_assert_eq!(g.uploaded_at, e.uploaded_at);
                }
            }
            other => prop_assert!(false, "unexpected decoded List: {other:?}"),
        }

        let matches: Vec<FindMatch> = find_raw
            .into_iter()
            .map(|(h, name, kind, is_hash_match)| FindMatch {
                hash: Hash::from_bytes(h),
                name,
                kind,
                is_hash_match,
            })
            .collect();
        let find_wire = match postcard::to_allocvec(&MetaResponse::Find {
            matches: matches.clone(),
        }) {
            Ok(buf) => buf,
            Err(err) => {
                prop_assert!(false, "postcard encode Find failed: {err}");
                return Ok(());
            }
        };
        prop_assert!(find_wire.len() <= MAX_RESPONSE_BYTES);
        let find_decoded: MetaResponse = match decode_meta_exact(&find_wire) {
            Ok(resp) => resp,
            Err(err) => {
                prop_assert!(false, "decode_meta_exact Find failed: {err}");
                return Ok(());
            }
        };
        match expect_ok(find_decoded) {
            Ok(MetaResponse::Find { matches: got }) => {
                prop_assert_eq!(got.len(), matches.len());
                for (g, e) in got.iter().zip(matches.iter()) {
                    prop_assert_eq!(g.hash, e.hash);
                    prop_assert_eq!(&g.name, &e.name);
                    prop_assert_eq!(g.kind, e.kind);
                    prop_assert_eq!(g.is_hash_match, e.is_hash_match);
                }
            }
            other => prop_assert!(false, "unexpected decoded Find: {other:?}"),
        }
    }

    #[test]
    fn meta_requester_trait_stub_roundtrips_put_get_delete_and_error(
        filename in "[a-z0-9_.-]{1,24}",
        hash_bytes in any::<[u8; 32]>(),
        err_text in ".{1,48}",
    ) {
        let hash = Hash::from_bytes(hash_bytes);
        let mut client = StubRequester::default();

        let put_resp = block_on(client.request(MetaRequest::Put {
            filename: filename.clone(),
            hash,
        }));
        match put_resp.and_then(expect_ok) {
            Ok(MetaResponse::Put { success }) => prop_assert!(success),
            other => prop_assert!(false, "expected Put success, got {other:?}"),
        }

        let get_resp = block_on(client.request(MetaRequest::Get {
            filename: filename.clone(),
        }));
        match get_resp.and_then(expect_ok) {
            Ok(MetaResponse::Get { hash: got }) => prop_assert_eq!(got, Some(hash)),
            other => prop_assert!(false, "expected Get Some(hash), got {other:?}"),
        }

        let del_resp = block_on(client.request(MetaRequest::Delete {
            filename: filename.clone(),
        }));
        match del_resp.and_then(expect_ok) {
            Ok(MetaResponse::Delete { success }) => prop_assert!(success),
            other => prop_assert!(false, "expected Delete success, got {other:?}"),
        }

        let get_after = block_on(client.request(MetaRequest::Get {
            filename: filename.clone(),
        }));
        match get_after.and_then(expect_ok) {
            Ok(MetaResponse::Get { hash: got }) => prop_assert_eq!(got, None),
            other => prop_assert!(false, "expected Get None after delete, got {other:?}"),
        }

        client.force_error = Some(err_text.clone());
        let forced = block_on(client.request(MetaRequest::Get { filename }));
        match forced.and_then(expect_ok) {
            Ok(other) => prop_assert!(false, "expected Err from forced Error, got {other:?}"),
            Err(err) => prop_assert_eq!(err.to_string(), err_text),
        }
    }
}

#[test]
fn meta_client_constants_and_capped_response_error_contract() {
    assert_eq!(MAX_RESPONSE_BYTES, 64 * 1024 * 1024);
    assert_eq!(META_RESPONSE_TIMEOUT, Duration::from_secs(45));

    let err = capped_response_error(ReadToEndError::TooLong);
    assert_eq!(
        err.to_string(),
        format!("response too large: exceeds the {MAX_RESPONSE_BYTES}-byte limit")
    );
}
