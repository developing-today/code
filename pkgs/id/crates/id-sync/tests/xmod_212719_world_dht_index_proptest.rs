//! Complementary property-based integration tests for
//! `id_sync::world_dht::index::serve` (Refs #18519, Refs #4406).
//!
//! Exercises live loopback UDP invariants not covered by existing suites:
//! - Re-issuing `Prepare` from the same UDP socket supersedes the prior
//!   challenge token without invalidating the newly issued token.
//! - Presenting a valid challenge token with an unsigned or malformed record
//!   rejects the `Put` AND consumes the single-use challenge, requiring a
//!   fresh `Prepare` to recover.
//! - Presenting a valid challenge token with a `SignedRecord` signed for a
//!   different `SocketAddrV4` fails socket binding and consumes the challenge.
//! - Per-source IPv4 rate limiting enforces the 50 requests/second cap within
//!   a single 1-second window.
//! - Oversized (`MAX_DGRAM + 1`) datagrams and `Proto::Response` frames sent
//!   to the server are silently dropped without amplification or crashing.

#![cfg(feature = "dht")]

use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::time::{Duration, Instant};

use anyhow::Result;
use id_sync::world_dht::index;
use iroh_mainline_endpoint_discovery::SignedRecord;
use proptest::prelude::*;
use tokio::net::UdpSocket;
use udp_addr_index_proto::{MAX_DGRAM, Proto, Request, RequestV1, Response, ResponseV1, Token};

fn encode_req(request: RequestV1) -> Result<Vec<u8>> {
    let mut buf = [0u8; MAX_DGRAM];
    let slice = Proto::Request(Request::V1(request))
        .encode(&mut buf)
        .map_err(|err| anyhow::anyhow!("encode request: {err:?}"))?;
    Ok(slice.to_vec())
}

fn encode_resp(response: ResponseV1) -> Result<Vec<u8>> {
    let mut buf = [0u8; MAX_DGRAM];
    let slice = Proto::Response(Response::V1(response))
        .encode(&mut buf)
        .map_err(|err| anyhow::anyhow!("encode response: {err:?}"))?;
    Ok(slice.to_vec())
}

async fn recv_optional(sock: &UdpSocket, timeout: Duration) -> Option<Vec<u8>> {
    let mut buf = [0u8; MAX_DGRAM];
    let res = tokio::time::timeout(timeout, sock.recv_from(&mut buf)).await;
    match res {
        Ok(Ok((n, _))) => buf.get(..n).map(<[u8]>::to_vec),
        _ => None,
    }
}

async fn prepare_token(
    client_sock: &UdpSocket,
    server_addr: SocketAddr,
    tx: u64,
    padding: [u8; 24],
) -> std::result::Result<(Token, usize, usize), TestCaseError> {
    let Ok(req) = encode_req(RequestV1::Prepare { tx, padding }) else {
        return Err(TestCaseError::fail("encode prepare"));
    };
    if client_sock.send_to(&req, server_addr).await.is_err() {
        return Err(TestCaseError::fail("send prepare"));
    }
    let Some(bytes) = recv_optional(client_sock, Duration::from_millis(250)).await else {
        return Err(TestCaseError::fail("missing Prepared reply"));
    };
    let Some(Proto::Response(Response::V1(ResponseV1::Prepared {
        tx: r_tx,
        token,
        ..
    }))) = Proto::decode(&bytes)
    else {
        return Err(TestCaseError::fail("unexpected Prepared decode"));
    };
    prop_assert_eq!(r_tx, tx);
    prop_assert!(bytes.len() <= req.len());
    Ok((token, req.len(), bytes.len()))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(10))]

    #[test]
    fn prop_serve_prepare_supersedes_previous_token_for_same_socket(
        tx1 in any::<u64>(),
        tx2 in any::<u64>(),
        tx_put in any::<u64>(),
        pad1 in prop::array::uniform24(any::<u8>()),
        pad2 in prop::array::uniform24(any::<u8>()),
    ) {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return Err(TestCaseError::fail("failed to build tokio runtime"));
        };
        rt.block_on(async {
            let Ok(server_sock) = UdpSocket::bind("127.0.0.1:0").await else {
                return Err(TestCaseError::fail("bind server"));
            };
            let Ok(server_addr) = server_sock.local_addr() else {
                return Err(TestCaseError::fail("server local_addr"));
            };
            let handle = tokio::spawn(async move {
                let _ = index::serve(server_sock).await;
            });

            let Ok(client_sock) = UdpSocket::bind("127.0.0.1:0").await else {
                handle.abort();
                return Err(TestCaseError::fail("bind client"));
            };
            let Ok(SocketAddr::V4(client_v4)) = client_sock.local_addr() else {
                handle.abort();
                return Err(TestCaseError::fail("client v4 addr"));
            };

            let (token1, _, _) = match prepare_token(&client_sock, server_addr, tx1, pad1).await {
                Ok(v) => v,
                Err(err) => {
                    handle.abort();
                    return Err(err);
                }
            };
            let (token2, _, _) = match prepare_token(&client_sock, server_addr, tx2, pad2).await {
                Ok(v) => v,
                Err(err) => {
                    handle.abort();
                    return Err(err);
                }
            };

            let key = iroh::SecretKey::generate();
            let value = SignedRecord::sign(&key, client_v4).encode();

            if token1 != token2 {
                let Ok(stale_put) = encode_req(RequestV1::Put {
                    tx: tx_put,
                    token: token1,
                    value: value.clone(),
                }) else {
                    handle.abort();
                    return Err(TestCaseError::fail("encode stale put"));
                };
                let _ = client_sock.send_to(&stale_put, server_addr).await;
                prop_assert!(
                    recv_optional(&client_sock, Duration::from_millis(35))
                        .await
                        .is_none()
                );
            }

            let Ok(fresh_put) = encode_req(RequestV1::Put {
                tx: tx_put,
                token: token2,
                value,
            }) else {
                handle.abort();
                return Err(TestCaseError::fail("encode fresh put"));
            };
            let _ = client_sock.send_to(&fresh_put, server_addr).await;
            let reply = recv_optional(&client_sock, Duration::from_millis(250)).await;
            handle.abort();

            let Some(bytes) = reply else {
                return Err(TestCaseError::fail("expected Stored reply for latest token"));
            };
            prop_assert!(bytes.len() <= fresh_put.len());
            let decoded = Proto::decode(&bytes);
            let stored_ok = matches!(
                decoded,
                Some(Proto::Response(Response::V1(ResponseV1::Stored { tx, addr })))
                    if tx == tx_put && addr == client_v4
            );
            prop_assert!(stored_ok, "expected Stored reply, got {decoded:?}");
            Ok::<(), TestCaseError>(())
        })?;
    }

    #[test]
    fn prop_serve_invalid_record_consumes_valid_challenge_token(
        tx_prep1 in any::<u64>(),
        tx_prep2 in any::<u64>(),
        tx_bad in any::<u64>(),
        tx_good in any::<u64>(),
        bad_payload in prop::collection::vec(any::<u8>(), 1..=96),
    ) {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return Err(TestCaseError::fail("failed to build tokio runtime"));
        };
        rt.block_on(async {
            let Ok(server_sock) = UdpSocket::bind("127.0.0.1:0").await else {
                return Err(TestCaseError::fail("bind server"));
            };
            let Ok(server_addr) = server_sock.local_addr() else {
                return Err(TestCaseError::fail("server local_addr"));
            };
            let handle = tokio::spawn(async move {
                let _ = index::serve(server_sock).await;
            });

            let Ok(client_sock) = UdpSocket::bind("127.0.0.1:0").await else {
                handle.abort();
                return Err(TestCaseError::fail("bind client"));
            };
            let Ok(SocketAddr::V4(client_v4)) = client_sock.local_addr() else {
                handle.abort();
                return Err(TestCaseError::fail("client v4 addr"));
            };

            let (token1, _, _) =
                match prepare_token(&client_sock, server_addr, tx_prep1, [0u8; 24]).await {
                    Ok(v) => v,
                    Err(err) => {
                        handle.abort();
                        return Err(err);
                    }
                };

            // Skip any astronomically unlikely random payload that decodes as a valid record.
            if SignedRecord::decode(&bad_payload, client_v4).is_some() {
                handle.abort();
                return Ok::<(), TestCaseError>(());
            }

            let Ok(bad_put) = encode_req(RequestV1::Put {
                tx: tx_bad,
                token: token1,
                value: bad_payload,
            }) else {
                handle.abort();
                return Err(TestCaseError::fail("encode bad put"));
            };
            let _ = client_sock.send_to(&bad_put, server_addr).await;
            prop_assert!(
                recv_optional(&client_sock, Duration::from_millis(35))
                    .await
                    .is_none()
            );

            // Because token1 was valid, the challenge was consumed before record decoding failed.
            let key = iroh::SecretKey::generate();
            let valid_value = SignedRecord::sign(&key, client_v4).encode();
            let Ok(reused_put) = encode_req(RequestV1::Put {
                tx: tx_good,
                token: token1,
                value: valid_value.clone(),
            }) else {
                handle.abort();
                return Err(TestCaseError::fail("encode reused put"));
            };
            let _ = client_sock.send_to(&reused_put, server_addr).await;
            prop_assert!(
                recv_optional(&client_sock, Duration::from_millis(35))
                    .await
                    .is_none()
            );

            // A fresh Prepare recovers cleanly and accepts the valid signed record.
            let (token2, _, _) =
                match prepare_token(&client_sock, server_addr, tx_prep2, [1u8; 24]).await {
                    Ok(v) => v,
                    Err(err) => {
                        handle.abort();
                        return Err(err);
                    }
                };
            let Ok(recovered_put) = encode_req(RequestV1::Put {
                tx: tx_good,
                token: token2,
                value: valid_value,
            }) else {
                handle.abort();
                return Err(TestCaseError::fail("encode recovered put"));
            };
            let _ = client_sock.send_to(&recovered_put, server_addr).await;
            let reply = recv_optional(&client_sock, Duration::from_millis(250)).await;
            handle.abort();

            let Some(bytes) = reply else {
                return Err(TestCaseError::fail("expected Stored reply after recovery"));
            };
            prop_assert!(bytes.len() <= recovered_put.len());
            let decoded = Proto::decode(&bytes);
            let stored_ok = matches!(
                decoded,
                Some(Proto::Response(Response::V1(ResponseV1::Stored { tx, addr })))
                    if tx == tx_good && addr == client_v4
            );
            prop_assert!(stored_ok, "expected Stored reply, got {decoded:?}");
            Ok::<(), TestCaseError>(())
        })?;
    }

    #[test]
    fn prop_serve_wrong_socket_signed_record_rejected_and_consumes_challenge(
        tx_prep in any::<u64>(),
        tx_put in any::<u64>(),
        other_last_octet in 2u8..=254u8,
        other_port in 1024u16..=65000u16,
    ) {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return Err(TestCaseError::fail("failed to build tokio runtime"));
        };
        rt.block_on(async {
            let Ok(server_sock) = UdpSocket::bind("127.0.0.1:0").await else {
                return Err(TestCaseError::fail("bind server"));
            };
            let Ok(server_addr) = server_sock.local_addr() else {
                return Err(TestCaseError::fail("server local_addr"));
            };
            let handle = tokio::spawn(async move {
                let _ = index::serve(server_sock).await;
            });

            let Ok(client_sock) = UdpSocket::bind("127.0.0.1:0").await else {
                handle.abort();
                return Err(TestCaseError::fail("bind client"));
            };
            let Ok(SocketAddr::V4(client_v4)) = client_sock.local_addr() else {
                handle.abort();
                return Err(TestCaseError::fail("client v4 addr"));
            };

            let (token, _, _) =
                match prepare_token(&client_sock, server_addr, tx_prep, [0u8; 24]).await {
                    Ok(v) => v,
                    Err(err) => {
                        handle.abort();
                        return Err(err);
                    }
                };

            let wrong_addr = SocketAddrV4::new(Ipv4Addr::new(127, 0, 0, other_last_octet), other_port);
            let key = iroh::SecretKey::generate();
            let wrong_record = SignedRecord::sign(&key, wrong_addr).encode();
            let Ok(wrong_put) = encode_req(RequestV1::Put {
                tx: tx_put,
                token,
                value: wrong_record,
            }) else {
                handle.abort();
                return Err(TestCaseError::fail("encode wrong-socket put"));
            };
            let _ = client_sock.send_to(&wrong_put, server_addr).await;
            prop_assert!(
                recv_optional(&client_sock, Duration::from_millis(35))
                    .await
                    .is_none()
            );

            // Reusing the same token with the real client socket must also be dropped.
            let right_record = SignedRecord::sign(&key, client_v4).encode();
            let Ok(right_put) = encode_req(RequestV1::Put {
                tx: tx_put,
                token,
                value: right_record,
            }) else {
                handle.abort();
                return Err(TestCaseError::fail("encode right-socket put"));
            };
            let _ = client_sock.send_to(&right_put, server_addr).await;
            let reply = recv_optional(&client_sock, Duration::from_millis(35)).await;
            handle.abort();
            prop_assert!(reply.is_none());
            Ok::<(), TestCaseError>(())
        })?;
    }

    #[test]
    fn prop_serve_per_ip_rate_limit_enforces_50_req_per_sec_cap(
        base_tx in any::<u64>(),
    ) {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return Err(TestCaseError::fail("failed to build tokio runtime"));
        };
        rt.block_on(async {
            let Ok(server_sock) = UdpSocket::bind("127.0.0.1:0").await else {
                return Err(TestCaseError::fail("bind server"));
            };
            let Ok(server_addr) = server_sock.local_addr() else {
                return Err(TestCaseError::fail("server local_addr"));
            };
            let handle = tokio::spawn(async move {
                let _ = index::serve(server_sock).await;
            });

            let Ok(client_sock) = UdpSocket::bind("127.0.0.1:0").await else {
                handle.abort();
                return Err(TestCaseError::fail("bind client"));
            };

            let started = Instant::now();
            for i in 0u64..50u64 {
                if let Err(err) =
                    prepare_token(&client_sock, server_addr, base_tx.wrapping_add(i), [0u8; 24])
                        .await
                {
                    handle.abort();
                    return Err(err);
                }
            }

            // Only assert the 51st drop when all 50 requests finished well inside the 1s window.
            if started.elapsed() < Duration::from_millis(800) {
                let Ok(req51) = encode_req(RequestV1::Prepare {
                    tx: base_tx.wrapping_add(50),
                    padding: [0u8; 24],
                }) else {
                    handle.abort();
                    return Err(TestCaseError::fail("encode 51st prepare"));
                };
                let _ = client_sock.send_to(&req51, server_addr).await;
                let reply51 = recv_optional(&client_sock, Duration::from_millis(40)).await;
                handle.abort();
                prop_assert!(reply51.is_none());
            } else {
                handle.abort();
            }
            Ok::<(), TestCaseError>(())
        })?;
    }

    #[test]
    fn prop_serve_oversized_and_response_datagrams_never_amplify_or_crash(
        fill_byte in any::<u8>(),
        resp_tx in any::<u64>(),
        probe_tx in any::<u64>(),
    ) {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return Err(TestCaseError::fail("failed to build tokio runtime"));
        };
        rt.block_on(async {
            let Ok(server_sock) = UdpSocket::bind("127.0.0.1:0").await else {
                return Err(TestCaseError::fail("bind server"));
            };
            let Ok(server_addr) = server_sock.local_addr() else {
                return Err(TestCaseError::fail("server local_addr"));
            };
            let handle = tokio::spawn(async move {
                let _ = index::serve(server_sock).await;
            });

            let Ok(client_sock) = UdpSocket::bind("127.0.0.1:0").await else {
                handle.abort();
                return Err(TestCaseError::fail("bind client"));
            };
            let Ok(SocketAddr::V4(client_v4)) = client_sock.local_addr() else {
                handle.abort();
                return Err(TestCaseError::fail("client v4 addr"));
            };

            // 1. Oversized (MAX_DGRAM + 1) datagram must be dropped silently.
            let oversized = vec![fill_byte; MAX_DGRAM + 1];
            let _ = client_sock.send_to(&oversized, server_addr).await;
            prop_assert!(
                recv_optional(&client_sock, Duration::from_millis(30))
                    .await
                    .is_none()
            );

            // 2. A valid Proto::Response frame sent to the server must be dropped silently.
            let Ok(resp_frame) = encode_resp(ResponseV1::Stored {
                tx: resp_tx,
                addr: client_v4,
            }) else {
                handle.abort();
                return Err(TestCaseError::fail("encode response frame"));
            };
            let _ = client_sock.send_to(&resp_frame, server_addr).await;
            prop_assert!(
                recv_optional(&client_sock, Duration::from_millis(30))
                    .await
                    .is_none()
            );

            // 3. Server remains healthy and answers a valid Prepare without amplification.
            let res = prepare_token(&client_sock, server_addr, probe_tx, [0u8; 24]).await;
            handle.abort();
            prop_assert!(res.is_ok());
            Ok::<(), TestCaseError>(())
        })?;
    }
}
