#![cfg(feature = "dht")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based audit tests for `id_sync::world_dht::index` (Run 176).
//!
//! Feature-gated behind `dht` to match `id_sync::world_dht`. Covers the wire
//! codec round-trips and UDP non-amplification bound (`reply.len() <= size`),
//! `SignedRecord` socket binding and tamper rejection, and end-to-end loopback
//! UDP `Prepare -> Put -> Get` challenge/single-use enforcement via
//! `id_sync::world_dht::index::serve`.
//!
//! Refs #18519, #2263, #4406.

use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::time::Duration;

use id_sync::world_dht::index::serve;
use iroh_mainline_endpoint_discovery::SignedRecord;
use proptest::prelude::*;
use tokio::net::UdpSocket;
use udp_addr_index_proto::{MAX_DGRAM, Proto, Request, RequestV1, Response, ResponseV1, Token};

fn encode_request(request: RequestV1) -> Vec<u8> {
    let mut buf = [0u8; MAX_DGRAM];
    Proto::Request(Request::V1(request))
        .encode(&mut buf)
        .unwrap()
        .to_vec()
}

fn encode_response(response: ResponseV1) -> Vec<u8> {
    let mut buf = [0u8; MAX_DGRAM];
    Proto::Response(Response::V1(response))
        .encode(&mut buf)
        .unwrap()
        .to_vec()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn proto_wire_roundtrip_and_non_amplification_bound(
        tx_prep in any::<u64>(),
        tx_put in any::<u64>(),
        tx_get in any::<u64>(),
        padding in any::<[u8; 24]>(),
        token in any::<Token>(),
        ip_octets in any::<[u8; 4]>(),
        port in 1u16..=u16::MAX,
    ) {
        let addr = SocketAddrV4::new(Ipv4Addr::from(ip_octets), port);

        let prep_req = RequestV1::Prepare {
            tx: tx_prep,
            padding,
        };
        let prep_bytes = encode_request(prep_req.clone());
        prop_assert_eq!(
            Proto::decode(&prep_bytes),
            Some(Proto::Request(Request::V1(prep_req)))
        );

        let prepared_resp = ResponseV1::Prepared {
            tx: tx_prep,
            addr,
            token,
        };
        let prepared_bytes = encode_response(prepared_resp.clone());
        prop_assert_eq!(
            Proto::decode(&prepared_bytes),
            Some(Proto::Response(Response::V1(prepared_resp)))
        );
        // serve() drops replies with reply.len() > size to prevent UDP amplification.
        prop_assert!(prepared_bytes.len() <= prep_bytes.len());

        let key = iroh::SecretKey::generate();
        let value = SignedRecord::sign(&key, addr).encode();

        let put_req = RequestV1::Put {
            tx: tx_put,
            token,
            value: value.clone(),
        };
        let put_bytes = encode_request(put_req.clone());
        prop_assert_eq!(
            Proto::decode(&put_bytes),
            Some(Proto::Request(Request::V1(put_req)))
        );

        let stored_resp = ResponseV1::Stored { tx: tx_put, addr };
        let stored_bytes = encode_response(stored_resp.clone());
        prop_assert_eq!(
            Proto::decode(&stored_bytes),
            Some(Proto::Response(Response::V1(stored_resp)))
        );
        prop_assert!(stored_bytes.len() <= put_bytes.len());

        let get_req = RequestV1::Get { tx: tx_get, addr };
        let get_bytes = encode_request(get_req.clone());
        prop_assert_eq!(
            Proto::decode(&get_bytes),
            Some(Proto::Request(Request::V1(get_req)))
        );

        let empty_val_resp = ResponseV1::Value {
            tx: tx_get,
            addr,
            value: None,
        };
        let empty_val_bytes = encode_response(empty_val_resp.clone());
        prop_assert_eq!(
            Proto::decode(&empty_val_bytes),
            Some(Proto::Response(Response::V1(empty_val_resp)))
        );
    }

    #[test]
    fn signed_record_binds_to_exact_socket_and_rejects_tamper(
        ip_a in any::<[u8; 4]>(),
        port_a in 1u16..=u16::MAX,
        ip_b in any::<[u8; 4]>(),
        port_b in 1u16..=u16::MAX,
        flip_pos in any::<usize>(),
        flip_mask in 1u8..=u8::MAX,
    ) {
        let addr_a = SocketAddrV4::new(Ipv4Addr::from(ip_a), port_a);
        let addr_b = SocketAddrV4::new(Ipv4Addr::from(ip_b), port_b);
        let key = iroh::SecretKey::generate();
        let encoded = SignedRecord::sign(&key, addr_a).encode();

        let decoded = SignedRecord::decode(&encoded, addr_a);
        prop_assert!(decoded.is_some());
        prop_assert_eq!(decoded.unwrap().encode(), encoded.clone());

        if addr_a != addr_b {
            prop_assert!(SignedRecord::decode(&encoded, addr_b).is_none());
        }

        let mut tampered = encoded;
        let idx = flip_pos % tampered.len();
        tampered[idx] ^= flip_mask;
        prop_assert!(SignedRecord::decode(&tampered, addr_a).is_none());
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(8))]

    #[test]
    fn serve_loopback_enforces_challenge_token_and_single_use_put(
        tx_prep in any::<u64>(),
        tx_put in any::<u64>(),
        tx_get in any::<u64>(),
        flip_byte in 0usize..32,
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let server_sock = UdpSocket::bind("127.0.0.1:0").await.unwrap();
            let server_addr = server_sock.local_addr().unwrap();
            let server_task = tokio::spawn(serve(server_sock));

            let client_a = UdpSocket::bind("127.0.0.1:0").await.unwrap();
            let SocketAddr::V4(client_a_v4) = client_a.local_addr().unwrap() else {
                panic!("expected IPv4 loopback socket");
            };
            let client_b = UdpSocket::bind("127.0.0.1:0").await.unwrap();

            // 1. Prepare challenge from client_a.
            let prep_bytes = encode_request(RequestV1::Prepare {
                tx: tx_prep,
                padding: [0u8; 24],
            });
            client_a.send_to(&prep_bytes, server_addr).await.unwrap();
            let mut recv_buf = [0u8; MAX_DGRAM];
            let (n, _) = tokio::time::timeout(
                Duration::from_secs(2),
                client_a.recv_from(&mut recv_buf),
            )
            .await
            .unwrap()
            .unwrap();
            let Some(Proto::Response(Response::V1(ResponseV1::Prepared {
                tx,
                addr,
                token,
            }))) = Proto::decode(&recv_buf[..n])
            else {
                prop_assert!(false, "expected Prepared response");
                server_task.abort();
                return Ok::<(), proptest::test_runner::TestCaseError>(());
            };
            prop_assert_eq!(tx, tx_prep);
            prop_assert_eq!(addr, client_a_v4);

            let key = iroh::SecretKey::generate();
            let signed_value = SignedRecord::sign(&key, client_a_v4).encode();

            // 2. Put with flipped token must be silently dropped without consuming challenge.
            let mut bad_token = token;
            let idx = flip_byte % bad_token.len();
            bad_token[idx] ^= 0x01;
            let bad_put = encode_request(RequestV1::Put {
                tx: tx_put,
                token: bad_token,
                value: signed_value.clone(),
            });
            client_a.send_to(&bad_put, server_addr).await.unwrap();
            prop_assert!(
                tokio::time::timeout(
                    Duration::from_millis(80),
                    client_a.recv_from(&mut recv_buf),
                )
                .await
                .is_err()
            );

            // 3. Put with valid token succeeds once with Stored.
            let good_put = encode_request(RequestV1::Put {
                tx: tx_put,
                token,
                value: signed_value.clone(),
            });
            client_a.send_to(&good_put, server_addr).await.unwrap();
            let (n, _) = tokio::time::timeout(
                Duration::from_secs(2),
                client_a.recv_from(&mut recv_buf),
            )
            .await
            .unwrap()
            .unwrap();
            prop_assert_eq!(
                Proto::decode(&recv_buf[..n]),
                Some(Proto::Response(Response::V1(ResponseV1::Stored {
                    tx: tx_put,
                    addr: client_a_v4,
                })))
            );

            // 4. Replaying the same Put must be dropped (single-use challenge).
            client_a.send_to(&good_put, server_addr).await.unwrap();
            prop_assert!(
                tokio::time::timeout(
                    Duration::from_millis(80),
                    client_a.recv_from(&mut recv_buf),
                )
                .await
                .is_err()
            );

            // 5. Get from client_b observes the exact stored SignedRecord bytes
            // (when reply fits within the UDP non-amplification guard).
            let get_bytes = encode_request(RequestV1::Get {
                tx: tx_get,
                addr: client_a_v4,
            });
            client_b.send_to(&get_bytes, server_addr).await.unwrap();
            let val_resp = ResponseV1::Value {
                tx: tx_get,
                addr: client_a_v4,
                value: Some(signed_value.clone()),
            };
            if encode_response(val_resp.clone()).len() <= get_bytes.len() {
                let (n, _) = tokio::time::timeout(
                    Duration::from_secs(2),
                    client_b.recv_from(&mut recv_buf),
                )
                .await
                .unwrap()
                .unwrap();
                prop_assert_eq!(
                    Proto::decode(&recv_buf[..n]),
                    Some(Proto::Response(Response::V1(val_resp)))
                );
            }

            server_task.abort();
            Ok::<(), proptest::test_runner::TestCaseError>(())
        })?;
    }
}
