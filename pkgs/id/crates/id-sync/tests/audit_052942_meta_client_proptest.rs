//! Property-based tests for [`id_sync::meta_client`].
//!
//! Audited target: `pkgs/id/crates/id-sync/src/meta_client.rs`.
//! Covers `expect_ok` preservation of collection-bearing `MetaResponse`
//! variants (`List`, `Find`, `GetTags`, `SearchTags`), Unicode/multiline
//! `MetaResponse::Error` propagation, `decode_meta_exact` + `expect_ok`
//! wire round-trip composition, trailing-byte rejection, the `MetaRequester`
//! trait contract distinguishing protocol errors from transport errors, and
//! `capped_response_error` / response-cap constant invariants.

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

fn arb_hash() -> impl Strategy<Value = Hash> {
    any::<[u8; 32]>().prop_map(Hash::from_bytes)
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
        arb_hash(),
        ".{0,32}",
        prop::option::of("[a-z0-9]{0,24}"),
        prop::option::of(any::<u64>()),
    )
        .prop_map(|(hash, name, origin, uploaded_at)| ListEntry {
            hash,
            name,
            origin,
            uploaded_at,
        })
}

fn arb_find_match() -> impl Strategy<Value = FindMatch> {
    (arb_hash(), ".{0,32}", arb_match_kind(), any::<bool>()).prop_map(
        |(hash, name, kind, is_hash_match)| FindMatch {
            hash,
            name,
            kind,
            is_hash_match,
        },
    )
}

fn arb_wire_tag() -> impl Strategy<Value = WireTag> {
    (
        prop::collection::vec(any::<u8>(), 0..24),
        prop::collection::vec(any::<u8>(), 0..24),
        prop::option::of(prop::collection::vec(any::<u8>(), 0..24)),
    )
        .prop_map(|(subject, key, value)| WireTag {
            subject,
            key,
            value,
        })
}

fn match_kinds_equal(left: &MatchKind, right: &MatchKind) -> bool {
    matches!(
        (left, right),
        (MatchKind::Exact, MatchKind::Exact)
            | (MatchKind::Prefix, MatchKind::Prefix)
            | (MatchKind::Contains, MatchKind::Contains)
    )
}

enum StubOutcome {
    Get(Option<Hash>),
    ProtocolError(String),
    TransportError(String),
}

struct StubRequester {
    outcome: StubOutcome,
    observed_filenames: Vec<String>,
}

impl MetaRequester for StubRequester {
    fn request(&mut self, req: MetaRequest) -> impl Future<Output = Result<MetaResponse>> {
        if let MetaRequest::Get { filename } = req {
            self.observed_filenames.push(filename);
        }
        let result = match &self.outcome {
            StubOutcome::Get(hash) => Ok(MetaResponse::Get { hash: *hash }),
            StubOutcome::ProtocolError(message) => Ok(MetaResponse::Error {
                message: message.clone(),
            }),
            StubOutcome::TransportError(message) => Err(anyhow::anyhow!("{message}")),
        };
        async move { result }
    }
}

async fn run_stub_request(
    requester: &mut StubRequester,
    filename: String,
) -> Result<MetaResponse> {
    requester.request(MetaRequest::Get { filename }).await
}

fn expect_transport_or_protocol(
    outcome: StubOutcome,
    filename: String,
) -> Result<(Result<MetaResponse>, Vec<String>)> {
    let rt = tokio::runtime::Builder::new_current_thread().build()?;
    let mut requester = StubRequester {
        outcome,
        observed_filenames: Vec::new(),
    };
    let raw = rt.block_on(run_stub_request(&mut requester, filename));
    Ok((raw, requester.observed_filenames))
}

proptest! {
    #[test]
    fn expect_ok_preserves_collection_variants_verbatim(
        items in prop::collection::vec(arb_list_entry(), 0..8),
        matches in prop::collection::vec(arb_find_match(), 0..8),
        tags in prop::collection::vec(arb_wire_tag(), 0..8),
    ) {
        match expect_ok(MetaResponse::List { items: items.clone() }) {
            Ok(MetaResponse::List { items: got }) => prop_assert_eq!(got, items),
            Ok(other) => prop_assert!(false, "expected List, got {other:?}"),
            Err(err) => prop_assert!(false, "List must pass expect_ok: {err:#}"),
        }

        match expect_ok(MetaResponse::Find { matches: matches.clone() }) {
            Ok(MetaResponse::Find { matches: got }) => {
                prop_assert_eq!(got.len(), matches.len());
                for (lhs, rhs) in got.iter().zip(matches.iter()) {
                    prop_assert_eq!(lhs.hash, rhs.hash);
                    prop_assert_eq!(&lhs.name, &rhs.name);
                    prop_assert!(match_kinds_equal(&lhs.kind, &rhs.kind));
                    prop_assert_eq!(lhs.is_hash_match, rhs.is_hash_match);
                }
            }
            Ok(other) => prop_assert!(false, "expected Find, got {other:?}"),
            Err(err) => prop_assert!(false, "Find must pass expect_ok: {err:#}"),
        }

        match expect_ok(MetaResponse::GetTags { tags: tags.clone() }) {
            Ok(MetaResponse::GetTags { tags: got }) => prop_assert_eq!(got, tags.clone()),
            Ok(other) => prop_assert!(false, "expected GetTags, got {other:?}"),
            Err(err) => prop_assert!(false, "GetTags must pass expect_ok: {err:#}"),
        }

        match expect_ok(MetaResponse::SearchTags { tags: tags.clone() }) {
            Ok(MetaResponse::SearchTags { tags: got }) => prop_assert_eq!(got, tags),
            Ok(other) => prop_assert!(false, "expected SearchTags, got {other:?}"),
            Err(err) => prop_assert!(false, "SearchTags must pass expect_ok: {err:#}"),
        }
    }

    #[test]
    fn expect_ok_propagates_arbitrary_unicode_error_messages(
        message in "(.|\n){0,96}",
    ) {
        match expect_ok(MetaResponse::Error {
            message: message.clone(),
        }) {
            Ok(resp) => prop_assert!(false, "MetaResponse::Error must map to Err, got {resp:?}"),
            Err(err) => {
                let rendered = format!("{err}");
                prop_assert_eq!(rendered, message);
            }
        }
    }

    #[test]
    fn wire_roundtrip_composed_with_expect_ok_preserves_list_and_tags(
        items in prop::collection::vec(arb_list_entry(), 0..6),
        tags in prop::collection::vec(arb_wire_tag(), 0..6),
        err_msg in ".{0,64}",
    ) {
        let list_wire = match postcard::to_allocvec(&MetaResponse::List {
            items: items.clone(),
        }) {
            Ok(bytes) => bytes,
            Err(err) => {
                prop_assert!(false, "postcard encode List failed: {err}");
                return Ok(());
            }
        };
        match decode_meta_exact::<MetaResponse>(&list_wire).and_then(expect_ok) {
            Ok(MetaResponse::List { items: got }) => prop_assert_eq!(got, items),
            Ok(other) => prop_assert!(false, "expected List after wire round-trip, got {other:?}"),
            Err(err) => prop_assert!(false, "wire List round-trip failed: {err:#}"),
        }

        let tags_wire = match postcard::to_allocvec(&MetaResponse::GetTags {
            tags: tags.clone(),
        }) {
            Ok(bytes) => bytes,
            Err(err) => {
                prop_assert!(false, "postcard encode GetTags failed: {err}");
                return Ok(());
            }
        };
        match decode_meta_exact::<MetaResponse>(&tags_wire).and_then(expect_ok) {
            Ok(MetaResponse::GetTags { tags: got }) => prop_assert_eq!(got, tags),
            Ok(other) => {
                prop_assert!(false, "expected GetTags after wire round-trip, got {other:?}");
            }
            Err(err) => prop_assert!(false, "wire GetTags round-trip failed: {err:#}"),
        }

        let err_wire = match postcard::to_allocvec(&MetaResponse::Error {
            message: err_msg.clone(),
        }) {
            Ok(bytes) => bytes,
            Err(err) => {
                prop_assert!(false, "postcard encode Error failed: {err}");
                return Ok(());
            }
        };
        match decode_meta_exact::<MetaResponse>(&err_wire).and_then(expect_ok) {
            Ok(resp) => prop_assert!(false, "wire Error must fail expect_ok, got {resp:?}"),
            Err(err) => prop_assert_eq!(format!("{err}"), err_msg),
        }
    }

    #[test]
    fn wire_decode_rejects_trailing_bytes_before_expect_ok(
        items in prop::collection::vec(arb_list_entry(), 0..4),
        trailing in prop::collection::vec(any::<u8>(), 1..16),
    ) {
        let mut wire = match postcard::to_allocvec(&MetaResponse::List { items }) {
            Ok(bytes) => bytes,
            Err(err) => {
                prop_assert!(false, "postcard encode List failed: {err}");
                return Ok(());
            }
        };
        wire.extend_from_slice(&trailing);
        prop_assert!(decode_meta_exact::<MetaResponse>(&wire).is_err());
    }

    #[test]
    fn meta_requester_trait_distinguishes_protocol_errors_from_transport_errors(
        filename in "[a-zA-Z0-9._/-]{1,32}",
        hash_opt in prop::option::of(arb_hash()),
        proto_msg in ".{0,48}",
        transport_msg in ".{1,48}",
    ) {
        match expect_transport_or_protocol(StubOutcome::Get(hash_opt), filename.clone()) {
            Ok((Ok(resp), seen)) => {
                prop_assert_eq!(seen, vec![filename.clone()]);
                match expect_ok(resp) {
                    Ok(MetaResponse::Get { hash }) => prop_assert_eq!(hash, hash_opt),
                    Ok(other) => prop_assert!(false, "expected Get, got {other:?}"),
                    Err(err) => prop_assert!(false, "Get must pass expect_ok: {err:#}"),
                }
            }
            Ok((Err(err), _)) => prop_assert!(false, "StubOutcome::Get failed: {err:#}"),
            Err(err) => prop_assert!(false, "runtime error: {err:#}"),
        }

        match expect_transport_or_protocol(
            StubOutcome::ProtocolError(proto_msg.clone()),
            filename.clone(),
        ) {
            Ok((Ok(resp), seen)) => {
                prop_assert_eq!(seen, vec![filename.clone()]);
                match expect_ok(resp) {
                    Ok(other) => prop_assert!(false, "protocol error must fail expect_ok: {other:?}"),
                    Err(err) => prop_assert_eq!(format!("{err}"), proto_msg),
                }
            }
            Ok((Err(err), _)) => {
                prop_assert!(
                    false,
                    "MetaRequester must return Ok(MetaResponse::Error) before expect_ok: {err:#}"
                );
            }
            Err(err) => prop_assert!(false, "runtime error: {err:#}"),
        }

        match expect_transport_or_protocol(
            StubOutcome::TransportError(transport_msg.clone()),
            filename.clone(),
        ) {
            Ok((Err(err), seen)) => {
                prop_assert_eq!(seen, vec![filename]);
                prop_assert_eq!(format!("{err}"), transport_msg);
            }
            Ok((Ok(resp), _)) => {
                prop_assert!(false, "transport error must propagate as Err, got {resp:?}");
            }
            Err(err) => prop_assert!(false, "runtime error: {err:#}"),
        }
    }
}

#[test]
fn capped_response_error_names_limit_and_constants_match_contract() {
    assert_eq!(MAX_RESPONSE_BYTES, 64 * 1024 * 1024);
    assert_eq!(META_RESPONSE_TIMEOUT, Duration::from_secs(45));

    let err = capped_response_error(ReadToEndError::TooLong);
    let rendered = format!("{err}");
    assert!(
        rendered.contains("response too large"),
        "missing user-facing prefix: {rendered}"
    );
    let limit_str = format!("{MAX_RESPONSE_BYTES}");
    assert!(
        rendered.contains(&limit_str),
        "missing byte limit {limit_str}: {rendered}"
    );
}
