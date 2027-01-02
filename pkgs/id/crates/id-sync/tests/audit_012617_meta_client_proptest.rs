//! Property-based tests auditing `id_sync::meta_client` (`MAX_RESPONSE_BYTES`,
//! `META_RESPONSE_TIMEOUT`, `MetaRequester`, `expect_ok`,
//! `capped_response_error`, and `request_over` wire-decoding invariants).
//!
//! Producer telemetry:
//! - Model: `Gemini` (runtime exposes generic name `Gemini`)
//! - Timestamp (UTC): `2027-01-02T01:26:17Z`
//! - Timestamp (America/Chicago): `2027-01-01T19:26:17-06:00`
//! - Seed: `ce28ed97842ba3b8` (Rank `#1` of `1` `src`-unlocked, not-recently-claimed
//!   `pub` module, `pkgs/id/crates/id-sync/src/meta_client.rs`)
//! - Refs: `#1617`, `#1761`, `#4406`, `#25105`

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::future::Future;
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use anyhow::Result;
use id_sync::meta_client::{
    MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, MetaRequester, capped_response_error, expect_ok,
    request_over,
};
use id_sync::protocol::{
    FindMatch, ListEntry, MatchKind, MetaRequest, MetaResponse, decode_meta_exact,
};
use iroh::{
    EndpointAddr, RelayMode, TransportAddr,
    endpoint::{Endpoint, ReadToEndError, presets},
};
use iroh_blobs::Hash;
use proptest::prelude::*;

const TEST_ALPN: &[u8] = b"id-meta-client-audit-012617";

struct MockRequester {
    responses: Vec<MetaResponse>,
}

impl MetaRequester for MockRequester {
    fn request(&mut self, _req: MetaRequest) -> impl Future<Output = Result<MetaResponse>> {
        let next = self.responses.remove(0);
        async move { Ok(next) }
    }
}

fn match_kind_strategy() -> impl Strategy<Value = MatchKind> {
    prop_oneof![
        Just(MatchKind::Exact),
        Just(MatchKind::Prefix),
        Just(MatchKind::Contains),
    ]
}

fn error_message_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::new()),
        Just(String::from("{0} {} {:?} %s %n")),
        Just(String::from("line1\nline2\r\n\t\0end")),
        Just(String::from("unicode: café 日本語 🚀")),
        "\\PC{0,128}",
    ]
}

fn list_entry_strategy() -> impl Strategy<Value = ListEntry> {
    (
        any::<[u8; 32]>(),
        "\\PC{0,48}",
        prop::option::of("[a-z0-9]{1,24}"),
        prop::option::of(any::<u64>()),
    )
        .prop_map(|(bytes, name, origin, uploaded_at)| ListEntry {
            hash: Hash::from_bytes(bytes),
            name,
            origin,
            uploaded_at,
        })
}

fn find_match_strategy() -> impl Strategy<Value = FindMatch> {
    (
        any::<[u8; 32]>(),
        "\\PC{0,48}",
        match_kind_strategy(),
        any::<bool>(),
    )
        .prop_map(|(bytes, name, kind, is_hash_match)| FindMatch {
            hash: Hash::from_bytes(bytes),
            name,
            kind,
            is_hash_match,
        })
}

async fn loopback_endpoint(alpns: Vec<Vec<u8>>) -> Result<Endpoint> {
    Ok(Endpoint::builder(presets::Minimal)
        .alpns(alpns)
        .relay_mode(RelayMode::Disabled)
        .bind()
        .await?)
}

fn loopback_addr(ep: &Endpoint) -> EndpointAddr {
    EndpointAddr::from_parts(
        ep.id(),
        ep.bound_sockets().iter().map(|addr| {
            let ip = if addr.ip().is_unspecified() {
                Ipv4Addr::LOCALHOST.into()
            } else {
                addr.ip()
            };
            TransportAddr::Ip(SocketAddr::new(ip, addr.port()))
        }),
    )
}

proptest! {
    #[test]
    fn expect_ok_preserves_arbitrary_error_messages_verbatim_without_format_injection(
        message in error_message_strategy(),
    ) {
        let err = expect_ok(MetaResponse::Error {
            message: message.clone(),
        })
        .expect_err("MetaResponse::Error must always convert to Err");
        prop_assert_eq!(format!("{err}"), message);
    }

    #[test]
    fn expect_ok_and_decode_meta_exact_preserve_list_and_find_payloads(
        items in prop::collection::vec(list_entry_strategy(), 0..16),
        matches in prop::collection::vec(find_match_strategy(), 0..16),
    ) {
        let list_wire = postcard::to_allocvec(&MetaResponse::List {
            items: items.clone(),
        })
        .unwrap();
        let list_decoded: MetaResponse = decode_meta_exact(&list_wire).unwrap();
        match expect_ok(list_decoded).unwrap() {
            MetaResponse::List { items: got } => {
                prop_assert_eq!(got.len(), items.len());
                for (a, b) in got.iter().zip(items.iter()) {
                    prop_assert_eq!(a.hash, b.hash);
                    prop_assert_eq!(&a.name, &b.name);
                    prop_assert_eq!(&a.origin, &b.origin);
                    prop_assert_eq!(a.uploaded_at, b.uploaded_at);
                }
            }
            other => prop_assert!(false, "expected MetaResponse::List, got {other:?}"),
        }

        let find_wire = postcard::to_allocvec(&MetaResponse::Find {
            matches: matches.clone(),
        })
        .unwrap();
        let find_decoded: MetaResponse = decode_meta_exact(&find_wire).unwrap();
        match expect_ok(find_decoded).unwrap() {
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
    }

    #[test]
    fn decode_meta_exact_rejects_trailing_garbage_after_valid_response(
        flag in any::<bool>(),
        trailing in prop::collection::vec(any::<u8>(), 1..16),
    ) {
        let mut wire = postcard::to_allocvec(&MetaResponse::Put { success: flag }).unwrap();
        wire.extend_from_slice(&trailing);
        let err = decode_meta_exact::<MetaResponse>(&wire)
            .expect_err("trailing bytes after a valid MetaResponse must be rejected");
        let rendered = format!("{err}");
        prop_assert!(rendered.contains("trailing bytes"), "got: {rendered}");
    }

    #[test]
    fn mock_meta_requester_composes_with_expect_ok_for_error_and_success(
        flag in any::<bool>(),
        message in error_message_strategy(),
    ) {
        let mut requester = MockRequester {
            responses: vec![
                MetaResponse::Put { success: flag },
                MetaResponse::Error {
                    message: message.clone(),
                },
            ],
        };

        let first = futures_lite::future::block_on(requester.request(MetaRequest::List)).unwrap();
        let put_ok = matches!(
            expect_ok(first).unwrap(),
            MetaResponse::Put { success } if success == flag
        );
        prop_assert!(put_ok, "expected MetaResponse::Put with success == flag");

        let second = futures_lite::future::block_on(requester.request(MetaRequest::List)).unwrap();
        let err = expect_ok(second)
            .expect_err("MetaRequester returns MetaResponse::Error as Ok; expect_ok turns it into Err");
        prop_assert_eq!(format!("{err}"), message);
    }
}

#[test]
fn meta_client_constants_and_too_long_error_match_contract() {
    assert_eq!(MAX_RESPONSE_BYTES, 64 * 1024 * 1024);
    assert_eq!(META_RESPONSE_TIMEOUT, Duration::from_secs(45));

    let err = capped_response_error(ReadToEndError::TooLong);
    let rendered = format!("{err}");
    assert_eq!(
        rendered,
        format!("response too large: exceeds the {MAX_RESPONSE_BYTES}-byte limit")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn request_over_rejects_trailing_bytes_and_passes_error_variant_as_ok() {
    let server = loopback_endpoint(vec![TEST_ALPN.to_vec()]).await.unwrap();
    let client = loopback_endpoint(Vec::new()).await.unwrap();

    let server_clone = server.clone();
    let serve_task = tokio::spawn(async move {
        let incoming = server_clone.accept().await.unwrap();
        let conn = incoming.await.unwrap();

        // Stream 1: valid MetaResponse::Put followed by 2 trailing garbage bytes.
        let (mut send1, mut recv1) = conn.accept_bi().await.unwrap();
        let _req1 = recv1.read_to_end(1024).await.unwrap();
        let mut bad_wire = postcard::to_allocvec(&MetaResponse::Put { success: true }).unwrap();
        bad_wire.extend_from_slice(&[0xde, 0xad]);
        send1.write_all(&bad_wire).await.unwrap();
        send1.finish().unwrap();

        // Stream 2: valid MetaResponse::Error — request_over returns Ok(Error), not Err.
        let (mut send2, mut recv2) = conn.accept_bi().await.unwrap();
        let _req2 = recv2.read_to_end(1024).await.unwrap();
        let err_wire = postcard::to_allocvec(&MetaResponse::Error {
            message: "remote-refused {detail}".to_owned(),
        })
        .unwrap();
        send2.write_all(&err_wire).await.unwrap();
        send2.finish().unwrap();

        conn.closed().await;
    });

    let conn = client
        .connect(loopback_addr(&server), TEST_ALPN)
        .await
        .unwrap();

    let decode_err = request_over(&conn, &MetaRequest::List).await.unwrap_err();
    assert!(format!("{decode_err}").contains("decoding meta response"));

    let ok_err_resp = request_over(&conn, &MetaRequest::List).await.unwrap();
    let surfaced = expect_ok(ok_err_resp).unwrap_err();
    assert_eq!(format!("{surfaced}"), "remote-refused {detail}");

    conn.close(0_u32.into(), b"done");
    serve_task.await.unwrap();
    client.close().await;
    server.close().await;
}
