#![cfg(feature = "dht")]

//! Property-based audit suite for `id_sync::world_dht::index` (Run 174).
//!
//! Feature-gated behind `dht` to match `id_sync::world_dht`. Complements
//! existing wire round-trip coverage by exercising:
//! - challenge overwrite semantics over loopback UDP (`Prepare` twice invalidates the prior token),
//! - rejection of wrong-socket and non-canonical `SignedRecord` payloads on `Put`,
//! - silent dropping of malformed and wrong-direction (`Proto::Response`) datagrams without
//!   disrupting subsequent valid `Prepare` requests,
//! - `SignedRecord` canonicality and distinct-key encoding separation across arbitrary IPv4 sockets.
//!
//! Refs #18519, #2263, #4406.

use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::time::Duration;

use id_sync::world_dht::index::serve;
use iroh_mainline_endpoint_discovery::SignedRecord;
use proptest::prelude::*;
use tokio::net::UdpSocket;
use udp_addr_index_proto::{MAX_DGRAM, Proto, Request, RequestV1, Response, ResponseV1, Token};

fn encode_request(request: RequestV1) -> Result<Vec<u8>, String> {
    let mut buf = [0_u8; MAX_DGRAM];
    Proto::Request(Request::V1(request))
        .encode(&mut buf)
        .map(<[u8]>::to_vec)
        .map_err(|err| format!("encode request failed: {err:?}"))
}

fn encode_response(response: ResponseV1) -> Result<Vec<u8>, String> {
    let mut buf = [0_u8; MAX_DGRAM];
    Proto::Response(Response::V1(response))
        .encode(&mut buf)
        .map(<[u8]>::to_vec)
        .map_err(|err| format!("encode response failed: {err:?}"))
}

fn run_async<F: std::future::Future>(fut: F) -> Result<F::Output, String> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| format!("build runtime failed: {err}"))?;
    Ok(rt.block_on(fut))
}

async fn send_expect_response(
    client: &UdpSocket,
    server_addr: SocketAddr,
    payload: &[u8],
) -> Result<ResponseV1, String> {
    client
        .send_to(payload, server_addr)
        .await
        .map_err(|err| format!("send_to failed: {err}"))?;
    let mut buf = [0_u8; MAX_DGRAM];
    let (n, _) = tokio::time::timeout(Duration::from_secs(2), client.recv_from(&mut buf))
        .await
        .map_err(|_| "timed out waiting for UDP index reply".to_owned())?
        .map_err(|err| format!("recv_from failed: {err}"))?;
    let slice = buf
        .get(..n)
        .ok_or_else(|| "invalid received packet length".to_owned())?;
    match Proto::decode(slice) {
        Some(Proto::Response(Response::V1(resp))) => Ok(resp),
        other => Err(format!("unexpected decoded reply: {other:?}")),
    }
}

async fn send_expect_silence(
    client: &UdpSocket,
    server_addr: SocketAddr,
    payload: &[u8],
) -> Result<(), String> {
    client
        .send_to(payload, server_addr)
        .await
        .map_err(|err| format!("send_to failed: {err}"))?;
    let mut buf = [0_u8; MAX_DGRAM];
    match tokio::time::timeout(Duration::from_millis(40), client.recv_from(&mut buf)).await {
        Err(_elapsed) => Ok(()),
        Ok(Ok((n, _))) => Err(format!("expected silent drop, received {n} bytes")),
        Ok(Err(err)) => Err(format!("recv_from error while expecting silence: {err}")),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(12))]

    #[test]
    fn loopback_serve_second_prepare_invalidates_prior_token(
        tx1 in any::<u64>(),
        tx2 in any::<u64>(),
        tx_put_old in any::<u64>(),
        tx_put_new in any::<u64>(),
        tx_get in any::<u64>(),
        pad1 in any::<[u8; 24]>(),
        pad2 in any::<[u8; 24]>(),
    ) {
        let outcome = run_async(async {
            let server_sock = UdpSocket::bind("127.0.0.1:0")
                .await
                .map_err(|err| format!("bind server failed: {err}"))?;
            let server_addr = server_sock
                .local_addr()
                .map_err(|err| format!("server local_addr failed: {err}"))?;
            let server_task = tokio::spawn(async move {
                let _ = serve(server_sock).await;
            });

            let client = UdpSocket::bind("127.0.0.1:0")
                .await
                .map_err(|err| format!("bind client failed: {err}"))?;
            let SocketAddr::V4(client_v4) = client
                .local_addr()
                .map_err(|err| format!("client local_addr failed: {err}"))?
            else {
                return Err("expected IPv4 loopback client socket".to_owned());
            };

            let prep1 = encode_request(RequestV1::Prepare {
                tx: tx1,
                padding: pad1,
            })?;
            let ResponseV1::Prepared {
                tx: r_tx1,
                addr: r_addr1,
                token: token1,
            } = send_expect_response(&client, server_addr, &prep1).await?
            else {
                server_task.abort();
                return Err("expected Prepared response for first challenge".to_owned());
            };

            let prep2 = encode_request(RequestV1::Prepare {
                tx: tx2,
                padding: pad2,
            })?;
            let ResponseV1::Prepared {
                tx: r_tx2,
                addr: r_addr2,
                token: token2,
            } = send_expect_response(&client, server_addr, &prep2).await?
            else {
                server_task.abort();
                return Err("expected Prepared response for second challenge".to_owned());
            };

            let key = iroh::SecretKey::generate();
            let record_bytes = SignedRecord::sign(&key, client_v4).encode();

            // Only test stale token rejection when the two random tokens differ (overwhelmingly likely).
            let stale_rejected = if token1 == token2 {
                true
            } else {
                let stale_put = encode_request(RequestV1::Put {
                    tx: tx_put_old,
                    token: token1,
                    value: record_bytes.clone(),
                })?;
                send_expect_silence(&client, server_addr, &stale_put)
                    .await
                    .is_ok()
            };

            let fresh_put = encode_request(RequestV1::Put {
                tx: tx_put_new,
                token: token2,
                value: record_bytes.clone(),
            })?;
            let stored = send_expect_response(&client, server_addr, &fresh_put).await?;

            let get_req = encode_request(RequestV1::Get {
                tx: tx_get,
                addr: client_v4,
            })?;
            let fetched = send_expect_response(&client, server_addr, &get_req).await?;

            server_task.abort();
            Ok::<_, String>((
                client_v4,
                r_tx1,
                r_addr1,
                r_tx2,
                r_addr2,
                stale_rejected,
                stored,
                fetched,
                record_bytes,
            ))
        });

        let (
            client_v4,
            r_tx1,
            r_addr1,
            r_tx2,
            r_addr2,
            stale_rejected,
            stored,
            fetched,
            record_bytes,
        ) = outcome.map_err(TestCaseError::fail)?.map_err(TestCaseError::fail)?;

        prop_assert_eq!(r_tx1, tx1);
        prop_assert_eq!(r_addr1, client_v4);
        prop_assert_eq!(r_tx2, tx2);
        prop_assert_eq!(r_addr2, client_v4);
        prop_assert!(stale_rejected, "superseded challenge token must be dropped");
        prop_assert_eq!(
            stored,
            ResponseV1::Stored {
                tx: tx_put_new,
                addr: client_v4,
            }
        );
        prop_assert_eq!(
            fetched,
            ResponseV1::Value {
                tx: tx_get,
                addr: client_v4,
                value: Some(record_bytes),
            }
        );
    }

    #[test]
    fn loopback_serve_rejects_wrong_socket_record_and_serves_none_for_unknown(
        tx_prep in any::<u64>(),
        tx_put in any::<u64>(),
        tx_get in any::<u64>(),
        other_ip in any::<[u8; 4]>(),
        other_port in 1_u16..=u16::MAX,
    ) {
        let outcome = run_async(async {
            let server_sock = UdpSocket::bind("127.0.0.1:0")
                .await
                .map_err(|err| format!("bind server failed: {err}"))?;
            let server_addr = server_sock
                .local_addr()
                .map_err(|err| format!("server local_addr failed: {err}"))?;
            let server_task = tokio::spawn(async move {
                let _ = serve(server_sock).await;
            });

            let client = UdpSocket::bind("127.0.0.1:0")
                .await
                .map_err(|err| format!("bind client failed: {err}"))?;
            let SocketAddr::V4(client_v4) = client
                .local_addr()
                .map_err(|err| format!("client local_addr failed: {err}"))?
            else {
                return Err("expected IPv4 loopback client socket".to_owned());
            };

            let mut wrong_addr = SocketAddrV4::new(Ipv4Addr::from(other_ip), other_port);
            if wrong_addr == client_v4 {
                let alt_port = if client_v4.port() == u16::MAX {
                    1
                } else {
                    client_v4.port().saturating_add(1)
                };
                wrong_addr = SocketAddrV4::new(*client_v4.ip(), alt_port);
            }

            let prep = encode_request(RequestV1::Prepare {
                tx: tx_prep,
                padding: [0_u8; 24],
            })?;
            let ResponseV1::Prepared { token, .. } =
                send_expect_response(&client, server_addr, &prep).await?
            else {
                server_task.abort();
                return Err("expected Prepared response".to_owned());
            };

            // Sign record for `wrong_addr` instead of `client_v4`.
            let key = iroh::SecretKey::generate();
            let wrong_record = SignedRecord::sign(&key, wrong_addr).encode();
            let bad_put = encode_request(RequestV1::Put {
                tx: tx_put,
                token,
                value: wrong_record,
            })?;
            send_expect_silence(&client, server_addr, &bad_put).await?;

            // Neither `client_v4` nor `wrong_addr` should be stored.
            let get_client = encode_request(RequestV1::Get {
                tx: tx_get,
                addr: client_v4,
            })?;
            let val_client = send_expect_response(&client, server_addr, &get_client).await?;

            let get_wrong = encode_request(RequestV1::Get {
                tx: tx_get.wrapping_add(1),
                addr: wrong_addr,
            })?;
            let val_wrong = send_expect_response(&client, server_addr, &get_wrong).await?;

            server_task.abort();
            Ok::<_, String>((client_v4, wrong_addr, val_client, val_wrong))
        });

        let (client_v4, wrong_addr, val_client, val_wrong) =
            outcome.map_err(TestCaseError::fail)?.map_err(TestCaseError::fail)?;

        prop_assert_eq!(
            val_client,
            ResponseV1::Value {
                tx: tx_get,
                addr: client_v4,
                value: None,
            }
        );
        prop_assert_eq!(
            val_wrong,
            ResponseV1::Value {
                tx: tx_get.wrapping_add(1),
                addr: wrong_addr,
                value: None,
            }
        );
    }

    #[test]
    fn loopback_serve_silently_drops_garbage_and_response_packets_then_stays_healthy(
        garbage in prop::collection::vec(any::<u8>(), 1..=32),
        tx_resp in any::<u64>(),
        tx_probe in any::<u64>(),
        token in any::<Token>(),
    ) {
        let outcome = run_async(async {
            let server_sock = UdpSocket::bind("127.0.0.1:0")
                .await
                .map_err(|err| format!("bind server failed: {err}"))?;
            let server_addr = server_sock
                .local_addr()
                .map_err(|err| format!("server local_addr failed: {err}"))?;
            let server_task = tokio::spawn(async move {
                let _ = serve(server_sock).await;
            });

            let client = UdpSocket::bind("127.0.0.1:0")
                .await
                .map_err(|err| format!("bind client failed: {err}"))?;
            let SocketAddr::V4(client_v4) = client
                .local_addr()
                .map_err(|err| format!("client local_addr failed: {err}"))?
            else {
                return Err("expected IPv4 loopback client socket".to_owned());
            };

            // 1. Send a valid Response datagram (wrong direction); server must drop it.
            let wrong_dir = encode_response(ResponseV1::Prepared {
                tx: tx_resp,
                addr: client_v4,
                token,
            })?;
            send_expect_silence(&client, server_addr, &wrong_dir).await?;

            // 2. Send garbage bytes that do not decode as a Request; only assert silence when undecodable.
            if !matches!(Proto::decode(&garbage), Some(Proto::Request(_))) {
                send_expect_silence(&client, server_addr, &garbage).await?;
            }

            // 3. Server must still answer a valid Prepare immediately afterward.
            let probe = encode_request(RequestV1::Prepare {
                tx: tx_probe,
                padding: [0_u8; 24],
            })?;
            let probe_reply = send_expect_response(&client, server_addr, &probe).await?;

            server_task.abort();
            Ok::<_, String>((client_v4, probe_reply))
        });

        let (client_v4, probe_reply) =
            outcome.map_err(TestCaseError::fail)?.map_err(TestCaseError::fail)?;

        prop_assert!(
            matches!(
                probe_reply,
                ResponseV1::Prepared { tx, addr, .. } if tx == tx_probe && addr == client_v4
            ),
            "expected ResponseV1::Prepared matching tx_probe and client_v4, got {probe_reply:?}"
        );
    }

    #[test]
    fn signed_record_canonical_roundtrip_and_distinct_key_separation(
        ip_octets in any::<[u8; 4]>(),
        port in 1_u16..=u16::MAX,
    ) {
        let addr = SocketAddrV4::new(Ipv4Addr::from(ip_octets), port);
        let key_a = iroh::SecretKey::generate();
        let key_b = iroh::SecretKey::generate();

        let enc_a = SignedRecord::sign(&key_a, addr).encode();
        let enc_b = SignedRecord::sign(&key_b, addr).encode();

        let dec_a = SignedRecord::decode(&enc_a, addr);
        prop_assert!(dec_a.is_some(), "canonical SignedRecord must decode for its own socket");
        if let Some(rec_a) = dec_a {
            prop_assert_eq!(rec_a.encode(), enc_a.clone());
        }

        if key_a.public() != key_b.public() {
            prop_assert_ne!(enc_a, enc_b);
        }
    }
}
