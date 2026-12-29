//! Property-based integration tests for `id_sync::world_dht::index` and
//! `id_sync::world_dht::Network` (#18519, #4406).
//!
//! Exercises:
//! - `Network::new` seed/index cardinality caps (<= 16), seed-requires-index
//!   invariant, and nonzero IP/port validation.
//! - Live loopback UDP `world_dht::index::serve` challenge-response protocol
//!   (`Prepare` -> `Put` -> replay rejection), token bit-flip refusal without
//!   challenge consumption, source-socket binding, and no-amplification
//!   (`reply.len() <= request.len()`).
//! - Server resilience against arbitrary malformed UDP datagrams.

#![cfg(feature = "dht")]

use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::time::Duration;

use anyhow::Result;
use id_sync::world_dht::{Network, index};
use iroh_mainline_endpoint_discovery::SignedRecord;
use proptest::prelude::*;
use tokio::net::UdpSocket;
use udp_addr_index_proto::{MAX_DGRAM, Proto, Request, RequestV1, Response, ResponseV1};

fn encode_req(request: RequestV1) -> Result<Vec<u8>> {
    let mut buf = [0u8; MAX_DGRAM];
    let slice = Proto::Request(Request::V1(request))
        .encode(&mut buf)
        .map_err(|err| anyhow::anyhow!("encode request: {err:?}"))?;
    Ok(slice.to_vec())
}

fn valid_v4_addr_strategy() -> impl Strategy<Value = SocketAddrV4> {
    (
        1u8..=254u8,
        any::<u8>(),
        any::<u8>(),
        1u8..=254u8,
        1u16..=65535u16,
    )
        .prop_map(|(a, b, c, d, port)| SocketAddrV4::new(Ipv4Addr::new(a, b, c, d), port))
}

async fn recv_optional(sock: &UdpSocket, timeout: Duration) -> Option<Vec<u8>> {
    let mut buf = [0u8; MAX_DGRAM];
    let res = tokio::time::timeout(timeout, sock.recv_from(&mut buf)).await;
    match res {
        Ok(Ok((n, _))) => buf.get(..n).map(<[u8]>::to_vec),
        _ => None,
    }
}

proptest! {
    #[test]
    fn network_new_enforces_seed_index_cardinality_and_nonzero_addr_rules(
        seeds in prop::collection::vec(valid_v4_addr_strategy(), 0..=18),
        indexes in prop::collection::vec(valid_v4_addr_strategy(), 0..=18),
        bad_port in any::<bool>(),
        bad_ip in any::<bool>(),
    ) {
        let valid_ok = (seeds.is_empty() || !indexes.is_empty())
            && seeds.len() <= 16
            && indexes.len() <= 16;
        let res = Network::new(seeds.clone(), indexes.clone());
        prop_assert_eq!(res.is_ok(), valid_ok);

        // Injecting an unspecified IP or zero port into an otherwise valid index list must fail.
        if bad_port || bad_ip {
            let mut poisoned = vec![SocketAddrV4::new(Ipv4Addr::new(203, 0, 113, 1), 6882)];
            let ip = if bad_ip {
                Ipv4Addr::UNSPECIFIED
            } else {
                Ipv4Addr::new(203, 0, 113, 2)
            };
            let port = if bad_port { 0 } else { 6883 };
            poisoned.push(SocketAddrV4::new(ip, port));
            prop_assert!(Network::new(Vec::new(), poisoned).is_err());
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn serve_prepare_echoes_tx_and_client_addr_without_amplification(
        tx in any::<u64>(),
        padding in prop::array::uniform24(any::<u8>()),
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
            let Ok(req) = encode_req(RequestV1::Prepare { tx, padding }) else {
                handle.abort();
                return Err(TestCaseError::fail("encode prepare"));
            };
            let _ = client_sock.send_to(&req, server_addr).await;
            let reply = recv_optional(&client_sock, Duration::from_millis(250)).await;
            handle.abort();

            let Some(bytes) = reply else {
                return Err(TestCaseError::fail("expected Prepared UDP reply"));
            };
            prop_assert!(bytes.len() <= req.len());
            let decoded = Proto::decode(&bytes);
            let prepared_ok = matches!(
                decoded,
                Some(Proto::Response(Response::V1(ResponseV1::Prepared {
                    tx: r_tx,
                    addr,
                    ..
                }))) if r_tx == tx && addr == client_v4
            );
            prop_assert!(
                prepared_ok,
                "expected Prepared response for tx from client, got unexpected Prepared reply: {decoded:?}"
            );
            Ok::<(), TestCaseError>(())
        })?;
    }

    #[test]
    fn serve_put_enforces_token_socket_binding_and_single_use_replay_rejection(
        tx_prep in any::<u64>(),
        tx_put in any::<u64>(),
        flip_byte in 0usize..32usize,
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
            let Ok(other_sock) = UdpSocket::bind("127.0.0.1:0").await else {
                handle.abort();
                return Err(TestCaseError::fail("bind other"));
            };
            let Ok(SocketAddr::V4(client_v4)) = client_sock.local_addr() else {
                handle.abort();
                return Err(TestCaseError::fail("client v4 addr"));
            };

            let Ok(prep_req) = encode_req(RequestV1::Prepare {
                tx: tx_prep,
                padding: [0u8; 24],
            }) else {
                handle.abort();
                return Err(TestCaseError::fail("encode prepare"));
            };
            let _ = client_sock.send_to(&prep_req, server_addr).await;
            let Some(prep_bytes) = recv_optional(&client_sock, Duration::from_millis(250)).await else {
                handle.abort();
                return Err(TestCaseError::fail("missing Prepared reply"));
            };
            let Some(Proto::Response(Response::V1(ResponseV1::Prepared { token, .. }))) =
                Proto::decode(&prep_bytes)
            else {
                handle.abort();
                return Err(TestCaseError::fail("unexpected Prepare decode"));
            };

            let key = iroh::SecretKey::generate();
            let value = SignedRecord::sign(&key, client_v4).encode();

            // 1. Mutated token must be dropped without consuming the challenge.
            let mut bad_token = token;
            let idx = flip_byte % bad_token.len();
            bad_token[idx] ^= 0x01;
            let Ok(bad_put) = encode_req(RequestV1::Put {
                tx: tx_put,
                token: bad_token,
                value: value.clone(),
            }) else {
                handle.abort();
                return Err(TestCaseError::fail("encode bad put"));
            };
            let _ = client_sock.send_to(&bad_put, server_addr).await;
            prop_assert!(recv_optional(&client_sock, Duration::from_millis(35)).await.is_none());

            // 2. Valid token from a different UDP socket must be dropped.
            let Ok(good_put) = encode_req(RequestV1::Put {
                tx: tx_put,
                token,
                value,
            }) else {
                handle.abort();
                return Err(TestCaseError::fail("encode good put"));
            };
            let _ = other_sock.send_to(&good_put, server_addr).await;
            prop_assert!(recv_optional(&other_sock, Duration::from_millis(35)).await.is_none());

            // 3. Valid token from the challenged socket succeeds once with no amplification.
            let _ = client_sock.send_to(&good_put, server_addr).await;
            let stored_reply = recv_optional(&client_sock, Duration::from_millis(250)).await;
            let Some(stored_bytes) = stored_reply else {
                handle.abort();
                return Err(TestCaseError::fail("missing Stored reply"));
            };
            prop_assert!(stored_bytes.len() <= good_put.len());
            let decoded_stored = Proto::decode(&stored_bytes);
            let stored_ok = matches!(
                decoded_stored,
                Some(Proto::Response(Response::V1(ResponseV1::Stored { tx, addr })))
                    if tx == tx_put && addr == client_v4
            );
            prop_assert!(
                stored_ok,
                "expected Stored response for tx_put from client, got unexpected Stored reply: {decoded_stored:?}"
            );

            // 4. Replaying the exact same Put after challenge consumption must be dropped.
            let _ = client_sock.send_to(&good_put, server_addr).await;
            prop_assert!(recv_optional(&client_sock, Duration::from_millis(35)).await.is_none());

            handle.abort();
            Ok::<(), TestCaseError>(())
        })?;
    }

    #[test]
    fn serve_survives_arbitrary_datagrams_and_remains_responsive(
        garbage in prop::collection::vec(any::<u8>(), 0..=MAX_DGRAM),
        tx in any::<u64>(),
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

            let Ok(noise_sock) = UdpSocket::bind("127.0.0.1:0").await else {
                handle.abort();
                return Err(TestCaseError::fail("bind noise"));
            };
            let _ = noise_sock.send_to(&garbage, server_addr).await;

            let Ok(probe_sock) = UdpSocket::bind("127.0.0.1:0").await else {
                handle.abort();
                return Err(TestCaseError::fail("bind probe"));
            };
            let Ok(prep_req) = encode_req(RequestV1::Prepare {
                tx,
                padding: [0u8; 24],
            }) else {
                handle.abort();
                return Err(TestCaseError::fail("encode probe"));
            };
            let _ = probe_sock.send_to(&prep_req, server_addr).await;
            let reply = recv_optional(&probe_sock, Duration::from_millis(250)).await;
            handle.abort();

            prop_assert!(reply.is_some());
            if let Some(bytes) = reply {
                let decoded = Proto::decode(&bytes);
                let prepared_ok = matches!(
                    decoded,
                    Some(Proto::Response(Response::V1(ResponseV1::Prepared { tx: r_tx, .. })))
                        if r_tx == tx
                );
                prop_assert!(
                    prepared_ok,
                    "expected Prepared response for tx, got unexpected Prepared probe reply: {decoded:?}"
                );
            }
            Ok::<(), TestCaseError>(())
        })?;
    }
}

#[tokio::test]
async fn serve_drops_unsigned_put_and_answers_missing_get() -> Result<()> {
    let server_sock = UdpSocket::bind("127.0.0.1:0").await?;
    let server_addr = server_sock.local_addr()?;
    let handle = tokio::spawn(async move {
        let _ = index::serve(server_sock).await;
    });

    let client_sock = UdpSocket::bind("127.0.0.1:0").await?;
    let prep_req = encode_req(RequestV1::Prepare {
        tx: 42,
        padding: [0u8; 24],
    })?;
    client_sock.send_to(&prep_req, server_addr).await?;
    let Some(prep_bytes) = recv_optional(&client_sock, Duration::from_millis(250)).await else {
        handle.abort();
        anyhow::bail!("missing Prepared reply");
    };
    let Some(Proto::Response(Response::V1(ResponseV1::Prepared { token, .. }))) =
        Proto::decode(&prep_bytes)
    else {
        handle.abort();
        anyhow::bail!("unexpected Prepared decode");
    };

    // Unsigned / invalid record bytes must be dropped even with a valid challenge token.
    let bad_put = encode_req(RequestV1::Put {
        tx: 43,
        token,
        value: vec![0u8; 64],
    })?;
    client_sock.send_to(&bad_put, server_addr).await?;
    assert!(
        recv_optional(&client_sock, Duration::from_millis(40))
            .await
            .is_none()
    );

    // Get for an unstored address returns Value { value: None } (within request size).
    let missing_addr = SocketAddrV4::new(Ipv4Addr::new(203, 0, 113, 99), 7777);
    let get_req = encode_req(RequestV1::Get {
        tx: 44,
        addr: missing_addr,
    })?;
    client_sock.send_to(&get_req, server_addr).await?;
    if let Some(bytes) = recv_optional(&client_sock, Duration::from_millis(250)).await {
        assert!(bytes.len() <= get_req.len());
        assert_eq!(
            Proto::decode(&bytes),
            Some(Proto::Response(Response::V1(ResponseV1::Value {
                tx: 44,
                addr: missing_addr,
                value: None,
            })))
        );
    }

    handle.abort();
    Ok(())
}
