//! Property-based and loopback integration tests for `id_sync::meta_client`
//! (request/response plumbing, response-size capping, error propagation, and
//! exact postcard wire decoding; Refs #4406, Refs #1617, Refs #1761).

use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use id_sync::meta_client::{
    MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, MetaRequester, capped_response_error, expect_ok,
    read_capped_response, request_over,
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

const TEST_ALPN: &[u8] = b"id-sync-audit-013253-meta-client";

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
        ".{0,48}",
        proptest::option::of(".{0,32}"),
        proptest::option::of(any::<u64>()),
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
        ".{0,48}",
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

struct MockRequester {
    forced_error: Option<String>,
}

impl MetaRequester for MockRequester {
    async fn request(&mut self, req: MetaRequest) -> Result<MetaResponse> {
        if let Some(message) = &self.forced_error {
            return Ok(MetaResponse::Error {
                message: message.clone(),
            });
        }
        match req {
            MetaRequest::Put { .. } => Ok(MetaResponse::Put { success: true }),
            MetaRequest::Get { .. } => Ok(MetaResponse::Get { hash: None }),
            MetaRequest::List => Ok(MetaResponse::List { items: Vec::new() }),
            MetaRequest::Delete { .. } => Ok(MetaResponse::Delete { success: true }),
            MetaRequest::Rename { .. } => Ok(MetaResponse::Rename { success: true }),
            MetaRequest::Copy { .. } => Ok(MetaResponse::Copy { success: true }),
            MetaRequest::Find { .. } => Ok(MetaResponse::Find {
                matches: Vec::new(),
            }),
            _ => Ok(MetaResponse::Error {
                message: String::from("unsupported in mock"),
            }),
        }
    }
}

async fn local_endpoint(alpns: Vec<Vec<u8>>) -> Result<Endpoint> {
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

fn serve_single_response(
    server: Endpoint,
    payload: Vec<u8>,
) -> tokio::task::JoinHandle<Result<()>> {
    tokio::spawn(async move {
        let Some(incoming) = server.accept().await else {
            bail!("server closed before accepting incoming connection");
        };
        let conn = incoming.await.context("accepting connection")?;
        let (mut send, mut recv) = conn.accept_bi().await.context("accepting bi stream")?;
        let _req = recv
            .read_to_end(64 * 1024)
            .await
            .context("reading meta request")?;
        send.write_all(&payload)
            .await
            .context("writing meta response payload")?;
        send.finish().context("finishing meta response stream")?;
        conn.closed().await;
        Ok(())
    })
}

proptest! {
    #[test]
    fn expect_ok_maps_error_message_verbatim_including_special_chars(message in ".*") {
        let result = expect_ok(MetaResponse::Error {
            message: message.clone(),
        });
        let Err(err) = result else {
            return Err(TestCaseError::fail("MetaResponse::Error must map to Err"));
        };
        prop_assert_eq!(err.to_string(), message);
    }

    #[test]
    fn expect_ok_preserves_list_and_find_payloads_losslessly(
        items in proptest::collection::vec(arb_list_entry(), 0..=16),
        matches in proptest::collection::vec(arb_find_match(), 0..=16),
    ) {
        let expected_list_len = items.len();
        let list_res = expect_ok(MetaResponse::List { items });
        let Ok(MetaResponse::List { items: got_items }) = list_res else {
            return Err(TestCaseError::fail("expect_ok must pass MetaResponse::List through"));
        };
        prop_assert_eq!(got_items.len(), expected_list_len);

        let expected_find_len = matches.len();
        let find_res = expect_ok(MetaResponse::Find { matches });
        let Ok(MetaResponse::Find { matches: got_matches }) = find_res else {
            return Err(TestCaseError::fail("expect_ok must pass MetaResponse::Find through"));
        };
        prop_assert_eq!(got_matches.len(), expected_find_len);
    }

    #[test]
    fn meta_request_variants_roundtrip_decode_meta_exact(
        filename in ".{0,64}",
        other_name in ".{0,64}",
        hash_bytes in any::<[u8; 32]>(),
        prefer_name in any::<bool>(),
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
            MetaRequest::List,
            MetaRequest::Delete {
                filename: filename.clone(),
            },
            MetaRequest::Rename {
                from: filename.clone(),
                to: other_name.clone(),
            },
            MetaRequest::Copy {
                from: filename.clone(),
                to: other_name,
            },
            MetaRequest::Find {
                query: filename,
                prefer_name,
            },
        ];

        for req in requests {
            let Ok(wire) = postcard::to_allocvec(&req) else {
                return Err(TestCaseError::fail("postcard::to_allocvec failed for MetaRequest"));
            };
            prop_assert!(wire.len() < MAX_RESPONSE_BYTES);
            let decoded: Result<MetaRequest> = decode_meta_exact(&wire);
            prop_assert!(decoded.is_ok(), "decode_meta_exact failed: {decoded:?}");
        }
    }

    #[test]
    fn decode_meta_exact_rejects_any_trailing_bytes_after_response(
        flag in any::<bool>(),
        deleted in any::<u32>(),
        trailing in proptest::collection::vec(any::<u8>(), 1..=32),
    ) {
        let resp = MetaResponse::DelTag {
            success: flag,
            deleted,
        };
        let Ok(mut wire) = postcard::to_allocvec(&resp) else {
            return Err(TestCaseError::fail("postcard::to_allocvec failed for MetaResponse"));
        };
        let exact: Result<MetaResponse> = decode_meta_exact(&wire);
        prop_assert!(exact.is_ok());

        wire.extend_from_slice(&trailing);
        let with_trailing: Result<MetaResponse> = decode_meta_exact(&wire);
        prop_assert!(
            with_trailing.is_err(),
            "decode_meta_exact must reject trailing bytes"
        );
    }

    #[test]
    fn mock_meta_requester_returns_ok_for_error_response_until_expect_ok(
        err_msg in ".{0,64}",
        filename in ".{0,32}",
    ) {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread().build() else {
            return Err(TestCaseError::fail("failed to build current-thread tokio runtime"));
        };
        let mut requester = MockRequester {
            forced_error: Some(err_msg.clone()),
        };
        let raw = rt.block_on(requester.request(MetaRequest::Get { filename }));
        let Ok(resp) = raw else {
            return Err(TestCaseError::fail("MetaRequester::request should return Ok(MetaResponse::Error)"));
        };
        let checked = expect_ok(resp);
        let Err(err) = checked else {
            return Err(TestCaseError::fail("expect_ok must convert MetaResponse::Error to Err"));
        };
        prop_assert_eq!(err.to_string(), err_msg);
    }
}

#[test]
fn response_cap_and_timeout_constants_and_too_long_error_contract() {
    assert_eq!(MAX_RESPONSE_BYTES, 64 * 1024 * 1024);
    assert!(MAX_RESPONSE_BYTES > 64 * 1024);
    assert!(MAX_RESPONSE_BYTES > 1024 * 1024);
    assert_eq!(META_RESPONSE_TIMEOUT, Duration::from_secs(45));

    let err = capped_response_error(ReadToEndError::TooLong);
    assert_eq!(
        err.to_string(),
        format!("response too large: exceeds the {MAX_RESPONSE_BYTES}-byte limit")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn request_over_roundtrips_response_and_rejects_trailing_garbage() -> Result<()> {
    let server = local_endpoint(vec![TEST_ALPN.to_vec()]).await?;
    let client = local_endpoint(Vec::new()).await?;

    // 1. Valid response round-trip via request_over.
    let ok_payload = postcard::to_allocvec(&MetaResponse::Put { success: true })?;
    let srv_ok = serve_single_response(server.clone(), ok_payload);
    let conn_ok = client.connect(loopback_addr(&server), TEST_ALPN).await?;
    let resp = request_over(&conn_ok, &MetaRequest::List).await?;
    conn_ok.close(0u32.into(), b"done");
    srv_ok.await??;
    assert!(matches!(
        expect_ok(resp)?,
        MetaResponse::Put { success: true }
    ));

    // 2. Trailing garbage after a valid postcard payload must fail decoding in request_over.
    let mut bad_payload = postcard::to_allocvec(&MetaResponse::Put { success: true })?;
    bad_payload.extend_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);
    let srv_bad = serve_single_response(server.clone(), bad_payload.clone());
    let conn_bad = client.connect(loopback_addr(&server), TEST_ALPN).await?;
    let err = match request_over(&conn_bad, &MetaRequest::List).await {
        Ok(unexpected) => bail!("expected trailing-byte decode error, got {unexpected:?}"),
        Err(err) => err,
    };
    conn_bad.close(0u32.into(), b"done");
    srv_bad.await??;
    assert!(err.to_string().contains("decoding meta response"));

    // 3. Raw read_capped_response reads the exact payload bytes intact.
    let srv_raw = serve_single_response(server.clone(), bad_payload.clone());
    let conn_raw = client.connect(loopback_addr(&server), TEST_ALPN).await?;
    let (mut send, mut recv) = conn_raw.open_bi().await?;
    send.write_all(&postcard::to_allocvec(&MetaRequest::List)?)
        .await?;
    send.finish()?;
    let raw_bytes = read_capped_response(&mut recv).await?;
    conn_raw.close(0u32.into(), b"done");
    srv_raw.await??;
    assert_eq!(raw_bytes, bad_payload);

    client.close().await;
    server.close().await;
    Ok(())
}
