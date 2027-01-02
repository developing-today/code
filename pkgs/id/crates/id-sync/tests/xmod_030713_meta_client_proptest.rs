//! Property-based integration tests for `id_sync::meta_client`.
//!
//! Exercises `expect_ok` across scalar and mutation `MetaResponse` variants,
//! live loopback QUIC `request_over` round-trips and trailing-byte rejection,
//! `read_capped_response` byte-for-byte fidelity, `capped_response_error`
//! formatting, and stateful `MetaRequester` dispatch.
//!
//! Refs #1617, #1761, #4406.

#![forbid(unsafe_code)]

use std::collections::VecDeque;
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use anyhow::{Result, bail};
use id_sync::meta_client::{
    MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, MetaRequester, capped_response_error, expect_ok,
    read_capped_response, request_over,
};
use id_sync::protocol::{MetaRequest, MetaResponse, decode_meta_exact};
use iroh::endpoint::{Endpoint, ReadToEndError, presets};
use iroh::{EndpointAddr, RelayMode, TransportAddr};
use iroh_blobs::Hash;
use proptest::prelude::*;

const TEST_ALPN: &[u8] = b"id-sync-xmod-030713-meta-client";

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

#[derive(Debug)]
struct QueuedRequester {
    responses: VecDeque<MetaResponse>,
    seen: Vec<MetaRequest>,
}

impl MetaRequester for QueuedRequester {
    async fn request(&mut self, req: MetaRequest) -> Result<MetaResponse> {
        self.seen.push(req);
        match self.responses.pop_front() {
            Some(resp) => Ok(resp),
            None => bail!("empty response queue"),
        }
    }
}

fn build_runtime() -> Result<tokio::runtime::Runtime, TestCaseError> {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|err| TestCaseError::fail(format!("tokio runtime build failed: {err}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_expect_ok_preserves_scalar_and_mutation_variants(
        flag in any::<bool>(),
        hash_opt in prop::option::of(any::<[u8; 32]>()),
        deleted in any::<u32>(),
        migrated in any::<usize>(),
        warning in prop::option::of("[a-zA-Z0-9 _.-]{0,48}"),
        err_msg in "[a-zA-Z0-9 _:.-]{0,64}",
    ) {
        let hash = hash_opt.map(Hash::from_bytes);

        let put_ok = expect_ok(MetaResponse::Put { success: flag })
            .map_err(|err| TestCaseError::fail(format!("Put failed: {err}")))?;
        let put_ok_matches = matches!(put_ok, MetaResponse::Put { success } if success == flag);
        prop_assert!(put_ok_matches);

        let get_ok = expect_ok(MetaResponse::Get { hash })
            .map_err(|err| TestCaseError::fail(format!("Get failed: {err}")))?;
        let get_ok_matches = matches!(get_ok, MetaResponse::Get { hash: got } if got == hash);
        prop_assert!(get_ok_matches);

        let del_ok = expect_ok(MetaResponse::Delete { success: flag })
            .map_err(|err| TestCaseError::fail(format!("Delete failed: {err}")))?;
        let del_ok_matches = matches!(del_ok, MetaResponse::Delete { success } if success == flag);
        prop_assert!(del_ok_matches);

        let ren_ok = expect_ok(MetaResponse::Rename { success: flag })
            .map_err(|err| TestCaseError::fail(format!("Rename failed: {err}")))?;
        let ren_ok_matches = matches!(ren_ok, MetaResponse::Rename { success } if success == flag);
        prop_assert!(ren_ok_matches);

        let copy_ok = expect_ok(MetaResponse::Copy { success: flag })
            .map_err(|err| TestCaseError::fail(format!("Copy failed: {err}")))?;
        let copy_ok_matches = matches!(copy_ok, MetaResponse::Copy { success } if success == flag);
        prop_assert!(copy_ok_matches);

        let set_tag_ok = expect_ok(MetaResponse::SetTag { success: flag })
            .map_err(|err| TestCaseError::fail(format!("SetTag failed: {err}")))?;
        let set_tag_ok_matches = matches!(set_tag_ok, MetaResponse::SetTag { success } if success == flag);
        prop_assert!(set_tag_ok_matches);

        let del_tag_ok = expect_ok(MetaResponse::DelTag { success: flag, deleted })
            .map_err(|err| TestCaseError::fail(format!("DelTag failed: {err}")))?;
        let del_tag_ok_matches = matches!(
            del_tag_ok,
            MetaResponse::DelTag { success, deleted: d } if success == flag && d == deleted
        );
        prop_assert!(del_tag_ok_matches);

        let mig_ok = expect_ok(MetaResponse::MigrateTags { migrated })
            .map_err(|err| TestCaseError::fail(format!("MigrateTags failed: {err}")))?;
        let mig_ok_matches = matches!(mig_ok, MetaResponse::MigrateTags { migrated: m } if m == migrated);
        prop_assert!(mig_ok_matches);

        let pub_ok = expect_ok(MetaResponse::Published { warning: warning.clone() })
            .map_err(|err| TestCaseError::fail(format!("Published failed: {err}")))?;
        let pub_ok_matches = matches!(pub_ok, MetaResponse::Published { warning: w } if w == warning);
        prop_assert!(pub_ok_matches);

        let unpub_ok = expect_ok(MetaResponse::Unpublished { success: flag })
            .map_err(|err| TestCaseError::fail(format!("Unpublished failed: {err}")))?;
        let unpub_ok_matches = matches!(unpub_ok, MetaResponse::Unpublished { success } if success == flag);
        prop_assert!(unpub_ok_matches);

        let err_res = expect_ok(MetaResponse::Error { message: err_msg.clone() });
        let actual_err = match err_res {
            Err(err) => err,
            Ok(_) => return Err(TestCaseError::fail("MetaResponse::Error must map to Err")),
        };
        prop_assert_eq!(format!("{actual_err}"), err_msg);
    }

    #[test]
    fn prop_capped_response_error_and_queued_requester_contract(
        items in prop::collection::vec((any::<bool>(), "[a-z0-9 _-]{1,24}"), 0..=12),
    ) {
        prop_assert_eq!(MAX_RESPONSE_BYTES, 64 * 1024 * 1024);
        prop_assert_eq!(META_RESPONSE_TIMEOUT, Duration::from_secs(45));

        let too_long = capped_response_error(ReadToEndError::TooLong);
        prop_assert_eq!(
            format!("{too_long}"),
            format!("response too large: exceeds the {MAX_RESPONSE_BYTES}-byte limit")
        );

        let responses: VecDeque<MetaResponse> = items
            .iter()
            .map(|(is_ok, msg)| {
                if *is_ok {
                    MetaResponse::Put { success: true }
                } else {
                    MetaResponse::Error {
                        message: msg.clone(),
                    }
                }
            })
            .collect();
        let mut requester = QueuedRequester {
            responses,
            seen: Vec::new(),
        };

        let rt = build_runtime()?;
        rt.block_on(async {
            for (is_ok, msg) in &items {
                let raw = requester
                    .request(MetaRequest::List)
                    .await
                    .map_err(|err| TestCaseError::fail(format!("request failed: {err}")))?;
                match (is_ok, expect_ok(raw)) {
                    (true, Ok(MetaResponse::Put { success: true })) => {}
                    (false, Err(err)) => prop_assert_eq!(format!("{err}"), msg.as_str()),
                    _ => return Err(TestCaseError::fail("unexpected expect_ok partition")),
                }
            }
            prop_assert_eq!(requester.seen.len(), items.len());
            Ok(())
        })?;
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(6))]

    #[test]
    fn prop_request_over_loopback_roundtrips_put_variants(
        filename in "[a-zA-Z0-9._/-]{1,48}",
        hash_bytes in any::<[u8; 32]>(),
        replace in any::<bool>(),
        success in any::<bool>(),
    ) {
        let rt = build_runtime()?;
        let hash = Hash::from_bytes(hash_bytes);
        let req = if replace {
            MetaRequest::PutReplacing {
                filename: filename.clone(),
                hash,
            }
        } else {
            MetaRequest::Put {
                filename: filename.clone(),
                hash,
            }
        };
        let reply = MetaResponse::Put { success };
        let reply_bytes = postcard::to_allocvec(&reply)
            .map_err(|err| TestCaseError::fail(format!("postcard encode failed: {err}")))?;

        rt.block_on(async {
            let server = loopback_endpoint(vec![TEST_ALPN.to_vec()])
                .await
                .map_err(|err| TestCaseError::fail(format!("server bind failed: {err}")))?;
            let client = loopback_endpoint(Vec::new())
                .await
                .map_err(|err| TestCaseError::fail(format!("client bind failed: {err}")))?;

            let srv = server.clone();
            let handle = tokio::spawn(async move {
                let incoming = srv
                    .accept()
                    .await
                    .ok_or_else(|| anyhow::anyhow!("missing incoming"))?;
                let conn = incoming.await?;
                let (mut send, mut recv) = conn.accept_bi().await?;
                let req_bytes = recv.read_to_end(64 * 1024).await?;
                send.write_all(&reply_bytes).await?;
                send.finish()?;
                conn.closed().await;
                Ok::<Vec<u8>, anyhow::Error>(req_bytes)
            });

            let conn = client
                .connect(loopback_addr(&server), TEST_ALPN)
                .await
                .map_err(|err| TestCaseError::fail(format!("connect failed: {err}")))?;
            let got = request_over(&conn, &req)
                .await
                .map_err(|err| TestCaseError::fail(format!("request_over failed: {err}")))?;
            conn.close(0u32.into(), b"done");

            let received_bytes = handle
                .await
                .map_err(|err| TestCaseError::fail(format!("server join failed: {err}")))?
                .map_err(|err| TestCaseError::fail(format!("server task failed: {err}")))?;
            client.close().await;
            server.close().await;

            let decoded_req: MetaRequest = decode_meta_exact(&received_bytes)
                .map_err(|err| TestCaseError::fail(format!("decode_meta_exact failed: {err}")))?;
            match (replace, decoded_req) {
                (false, MetaRequest::Put { filename: f, hash: h }) => {
                    prop_assert_eq!(f, filename);
                    prop_assert_eq!(h, hash);
                }
                (true, MetaRequest::PutReplacing { filename: f, hash: h }) => {
                    prop_assert_eq!(f, filename);
                    prop_assert_eq!(h, hash);
                }
                _ => return Err(TestCaseError::fail("mismatched decoded MetaRequest variant")),
            }
            let got_matches = matches!(got, MetaResponse::Put { success: s } if s == success);
            prop_assert!(got_matches);
            Ok(())
        })?;
    }

    #[test]
    fn prop_request_over_rejects_trailing_bytes_on_wire(
        success in any::<bool>(),
        trailing in prop::collection::vec(any::<u8>(), 1..=8),
    ) {
        let rt = build_runtime()?;
        let mut wire = postcard::to_allocvec(&MetaResponse::Put { success })
            .map_err(|err| TestCaseError::fail(format!("postcard encode failed: {err}")))?;
        wire.extend_from_slice(&trailing);

        rt.block_on(async {
            let server = loopback_endpoint(vec![TEST_ALPN.to_vec()])
                .await
                .map_err(|err| TestCaseError::fail(format!("server bind failed: {err}")))?;
            let client = loopback_endpoint(Vec::new())
                .await
                .map_err(|err| TestCaseError::fail(format!("client bind failed: {err}")))?;

            let srv = server.clone();
            let handle = tokio::spawn(async move {
                let incoming = srv
                    .accept()
                    .await
                    .ok_or_else(|| anyhow::anyhow!("missing incoming"))?;
                let conn = incoming.await?;
                let (mut send, mut recv) = conn.accept_bi().await?;
                let _req = recv.read_to_end(64 * 1024).await?;
                send.write_all(&wire).await?;
                send.finish()?;
                conn.closed().await;
                Ok::<(), anyhow::Error>(())
            });

            let conn = client
                .connect(loopback_addr(&server), TEST_ALPN)
                .await
                .map_err(|err| TestCaseError::fail(format!("connect failed: {err}")))?;
            let res = request_over(&conn, &MetaRequest::List).await;
            conn.close(0u32.into(), b"done");

            let _ = handle.await;
            client.close().await;
            server.close().await;

            let err = match res {
                Err(err) => err,
                Ok(_) => return Err(TestCaseError::fail("trailing wire bytes must fail decode")),
            };
            let err_text = format!("{err}");
            prop_assert!(err_text.contains("decoding meta response"));
            Ok(())
        })?;
    }

    #[test]
    fn prop_read_capped_response_returns_exact_payload(
        payload in prop::collection::vec(any::<u8>(), 0..=2048),
    ) {
        let rt = build_runtime()?;
        let expected = payload.clone();

        rt.block_on(async {
            let server = loopback_endpoint(vec![TEST_ALPN.to_vec()])
                .await
                .map_err(|err| TestCaseError::fail(format!("server bind failed: {err}")))?;
            let client = loopback_endpoint(Vec::new())
                .await
                .map_err(|err| TestCaseError::fail(format!("client bind failed: {err}")))?;

            let srv = server.clone();
            let handle = tokio::spawn(async move {
                let incoming = srv
                    .accept()
                    .await
                    .ok_or_else(|| anyhow::anyhow!("missing incoming"))?;
                let conn = incoming.await?;
                let (mut send, mut recv) = conn.accept_bi().await?;
                let _req = recv.read_to_end(1024).await?;
                send.write_all(&payload).await?;
                send.finish()?;
                conn.closed().await;
                Ok::<(), anyhow::Error>(())
            });

            let conn = client
                .connect(loopback_addr(&server), TEST_ALPN)
                .await
                .map_err(|err| TestCaseError::fail(format!("connect failed: {err}")))?;
            let (mut send, mut recv) = conn
                .open_bi()
                .await
                .map_err(|err| TestCaseError::fail(format!("open_bi failed: {err}")))?;
            send.write_all(b"ping")
                .await
                .map_err(|err| TestCaseError::fail(format!("write_all failed: {err}")))?;
            send.finish()
                .map_err(|err| TestCaseError::fail(format!("finish failed: {err}")))?;
            let got = read_capped_response(&mut recv)
                .await
                .map_err(|err| TestCaseError::fail(format!("read_capped_response failed: {err}")))?;
            conn.close(0u32.into(), b"done");

            let _ = handle.await;
            client.close().await;
            server.close().await;

            prop_assert_eq!(got, expected);
            Ok(())
        })?;
    }
}
