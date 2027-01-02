//! Property-based audit suite for `id_sync::meta_client` (`Refs #4406`, `Refs #1617`).
//!
//! Run 273 (`id-sync-audit-133735-meta-client-v1`):
//! - `expect_ok` exact error-message preservation across arbitrary UTF-8 strings
//!   (including empty, whitespace, multi-line, non-ASCII, and `{}` format-like strings).
//! - `expect_ok` lossless pass-through across non-error `MetaResponse` variants.
//! - `MetaRequester` trait contract composition with `expect_ok` (protocol-level
//!   `Ok(MetaResponse::Error)` vs. transport-level `Err` propagation).
//! - Wire-level `postcard` + `decode_meta_exact` round-trip and trailing-byte
//!   rejection for `MetaRequest::Put`, `MetaRequest::PutReplacing`, and `MetaResponse`
//!   variants matching `meta_client::request_over`.
//! - `capped_response_error(ReadToEndError::TooLong)` message and cap/timeout
//!   constant invariants (`MAX_RESPONSE_BYTES`, `META_RESPONSE_TIMEOUT`).

use std::future::Future;
use std::time::Duration;

use anyhow::{Result, anyhow};
use id_sync::meta_client::{
    MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, MetaRequester, capped_response_error, expect_ok,
};
use id_sync::protocol::{MetaRequest, MetaResponse, decode_meta_exact};
use iroh::endpoint::ReadToEndError;
use iroh_blobs::Hash;
use proptest::prelude::*;

#[derive(Debug)]
struct StubRequester {
    transport_err: Option<String>,
    protocol_err: Option<String>,
    put_success: bool,
}

impl MetaRequester for StubRequester {
    fn request(&mut self, req: MetaRequest) -> impl Future<Output = Result<MetaResponse>> {
        let outcome = if let Some(msg) = &self.transport_err {
            Err(anyhow!("{msg}"))
        } else if let Some(msg) = &self.protocol_err {
            Ok(MetaResponse::Error {
                message: msg.clone(),
            })
        } else {
            match req {
                MetaRequest::Put { .. } | MetaRequest::PutReplacing { .. } => {
                    Ok(MetaResponse::Put {
                        success: self.put_success,
                    })
                }
                _ => Ok(MetaResponse::Error {
                    message: "unsupported request in stub".to_owned(),
                }),
            }
        };
        std::future::ready(outcome)
    }
}

#[test]
fn meta_client_constants_and_capped_response_error_match_contract() {
    assert_eq!(MAX_RESPONSE_BYTES, 64 * 1024 * 1024);
    assert_eq!(META_RESPONSE_TIMEOUT, Duration::from_secs(45));

    let err = capped_response_error(ReadToEndError::TooLong);
    let rendered = format!("{err}");
    assert_eq!(
        rendered,
        format!("response too large: exceeds the {MAX_RESPONSE_BYTES}-byte limit")
    );
    assert!(rendered.contains("67108864"));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_expect_ok_preserves_exact_error_message_including_braces(
        prefix in ".*",
        suffix in ".*",
        include_braces in any::<bool>(),
    ) {
        let message = if include_braces {
            format!("{prefix}{{0}}{{}}{suffix}")
        } else {
            format!("{prefix}{suffix}")
        };
        let Err(err) = expect_ok(MetaResponse::Error {
            message: message.clone(),
        }) else {
            return Err(TestCaseError::fail("expect_ok must reject MetaResponse::Error"));
        };
        prop_assert_eq!(format!("{err}"), message);
    }

    #[test]
    fn prop_expect_ok_passes_through_all_non_error_variants(
        flag in any::<bool>(),
        hash_opt in prop::option::of(any::<[u8; 32]>()),
        deleted in any::<u32>(),
        migrated in 0_usize..=100_000_usize,
    ) {
        let Ok(MetaResponse::Put { success }) = expect_ok(MetaResponse::Put { success: flag })
        else {
            return Err(TestCaseError::fail("Put variant altered"));
        };
        prop_assert_eq!(success, flag);

        let expected_hash = hash_opt.map(Hash::from_bytes);
        let Ok(MetaResponse::Get { hash }) = expect_ok(MetaResponse::Get {
            hash: expected_hash,
        }) else {
            return Err(TestCaseError::fail("Get variant altered"));
        };
        prop_assert_eq!(hash, expected_hash);

        let Ok(MetaResponse::Delete { success }) =
            expect_ok(MetaResponse::Delete { success: flag })
        else {
            return Err(TestCaseError::fail("Delete variant altered"));
        };
        prop_assert_eq!(success, flag);

        let Ok(MetaResponse::Rename { success }) =
            expect_ok(MetaResponse::Rename { success: flag })
        else {
            return Err(TestCaseError::fail("Rename variant altered"));
        };
        prop_assert_eq!(success, flag);

        let Ok(MetaResponse::Copy { success }) = expect_ok(MetaResponse::Copy { success: flag })
        else {
            return Err(TestCaseError::fail("Copy variant altered"));
        };
        prop_assert_eq!(success, flag);

        let Ok(MetaResponse::SetTag { success }) =
            expect_ok(MetaResponse::SetTag { success: flag })
        else {
            return Err(TestCaseError::fail("SetTag variant altered"));
        };
        prop_assert_eq!(success, flag);

        let Ok(MetaResponse::DelTag {
            success,
            deleted: got_deleted,
        }) = expect_ok(MetaResponse::DelTag {
            success: flag,
            deleted,
        })
        else {
            return Err(TestCaseError::fail("DelTag variant altered"));
        };
        prop_assert_eq!(success, flag);
        prop_assert_eq!(got_deleted, deleted);

        let Ok(MetaResponse::MigrateTags {
            migrated: got_migrated,
        }) = expect_ok(MetaResponse::MigrateTags { migrated })
        else {
            return Err(TestCaseError::fail("MigrateTags variant altered"));
        };
        prop_assert_eq!(got_migrated, migrated);

        let matches_ok_1 = matches!(
            expect_ok(MetaResponse::List { items: Vec::new() }),
            Ok(MetaResponse::List { items }) if items.is_empty()
            );
        prop_assert!(matches_ok_1);
        let matches_ok_2 = matches!(
            expect_ok(MetaResponse::Find { matches: Vec::new() }),
            Ok(MetaResponse::Find { matches }) if matches.is_empty()
            );
        prop_assert!(matches_ok_2);
        let matches_ok_3 = matches!(
            expect_ok(MetaResponse::GetTags { tags: Vec::new() }),
            Ok(MetaResponse::GetTags { tags }) if tags.is_empty()
            );
        prop_assert!(matches_ok_3);
        let matches_ok_4 = matches!(
            expect_ok(MetaResponse::SearchTags { tags: Vec::new() }),
            Ok(MetaResponse::SearchTags { tags }) if tags.is_empty()
            );
        prop_assert!(matches_ok_4);
        let matches_ok_5 = matches!(
            expect_ok(MetaResponse::ListPeers { peers: Vec::new() }),
            Ok(MetaResponse::ListPeers { peers }) if peers.is_empty()
            );
        prop_assert!(matches_ok_5);
    }

    #[test]
    fn prop_meta_request_put_and_put_replacing_wire_roundtrip_and_trailing_rejection(
        filename in ".{0,128}",
        hash_bytes in any::<[u8; 32]>(),
        replace in any::<bool>(),
        trailing in prop::collection::vec(any::<u8>(), 1..=8),
    ) {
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

        let Ok(encoded) = postcard::to_allocvec(&req) else {
            return Err(TestCaseError::fail("postcard::to_allocvec(MetaRequest) failed"));
        };
        prop_assert!(encoded.len() <= MAX_RESPONSE_BYTES);

        let Ok(decoded) = decode_meta_exact::<MetaRequest>(&encoded) else {
            return Err(TestCaseError::fail("decode_meta_exact(MetaRequest) failed"));
        };
        match (replace, decoded) {
            (
                true,
                MetaRequest::PutReplacing {
                    filename: got_name,
                    hash: got_hash,
                },
            )
            | (
                false,
                MetaRequest::Put {
                    filename: got_name,
                    hash: got_hash,
                },
            ) => {
                prop_assert_eq!(got_name, filename);
                prop_assert_eq!(got_hash, hash);
            }
            _ => {
                return Err(TestCaseError::fail("decoded MetaRequest variant mismatch"));
            }
        }

        let mut with_trailing = encoded;
        with_trailing.extend_from_slice(&trailing);
        prop_assert!(decode_meta_exact::<MetaRequest>(&with_trailing).is_err());
    }

    #[test]
    fn prop_meta_response_wire_decode_and_expect_ok_composition(
        message in ".{0,128}",
        flag in any::<bool>(),
        hash_opt in prop::option::of(any::<[u8; 32]>()),
        trailing in prop::collection::vec(any::<u8>(), 1..=8),
    ) {
        // Error response wire round-trip -> expect_ok yields Err with exact message.
        let err_resp = MetaResponse::Error {
            message: message.clone(),
        };
        let Ok(err_bytes) = postcard::to_allocvec(&err_resp) else {
            return Err(TestCaseError::fail("encode MetaResponse::Error failed"));
        };
        let Ok(decoded_err) = decode_meta_exact::<MetaResponse>(&err_bytes) else {
            return Err(TestCaseError::fail("decode MetaResponse::Error failed"));
        };
        let Err(surfaced) = expect_ok(decoded_err) else {
            return Err(TestCaseError::fail("expect_ok failed to reject decoded Error"));
        };
        prop_assert_eq!(format!("{surfaced}"), message);

        let mut err_with_trailing = err_bytes;
        err_with_trailing.extend_from_slice(&trailing);
        prop_assert!(decode_meta_exact::<MetaResponse>(&err_with_trailing).is_err());

        // Non-error Put and Get responses wire round-trip -> expect_ok preserves fields.
        let put_bytes = match postcard::to_allocvec(&MetaResponse::Put { success: flag }) {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("encode Put failed: {err}"))),
        };
        let Ok(decoded_put) = decode_meta_exact::<MetaResponse>(&put_bytes) else {
            return Err(TestCaseError::fail("decode Put failed"));
        };
        let Ok(MetaResponse::Put { success }) = expect_ok(decoded_put) else {
            return Err(TestCaseError::fail("expect_ok altered decoded Put"));
        };
        prop_assert_eq!(success, flag);

        let expected_hash = hash_opt.map(Hash::from_bytes);
        let get_bytes = match postcard::to_allocvec(&MetaResponse::Get {
            hash: expected_hash,
        }) {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("encode Get failed: {err}"))),
        };
        let Ok(decoded_get) = decode_meta_exact::<MetaResponse>(&get_bytes) else {
            return Err(TestCaseError::fail("decode Get failed"));
        };
        let Ok(MetaResponse::Get { hash }) = expect_ok(decoded_get) else {
            return Err(TestCaseError::fail("expect_ok altered decoded Get"));
        };
        prop_assert_eq!(hash, expected_hash);
    }

    #[test]
    fn prop_meta_requester_contract_protocol_vs_transport_errors(
        filename in "[a-z0-9._-]{1,32}",
        hash_bytes in any::<[u8; 32]>(),
        msg in ".{1,64}",
        mode in 0_u8..=2_u8,
        put_success in any::<bool>(),
    ) {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread().build() else {
            return Err(TestCaseError::fail("failed to construct tokio runtime"));
        };
        let req = MetaRequest::Put {
            filename,
            hash: Hash::from_bytes(hash_bytes),
        };

        let mut requester = match mode {
            0 => StubRequester {
                transport_err: Some(msg.clone()),
                protocol_err: None,
                put_success,
            },
            1 => StubRequester {
                transport_err: None,
                protocol_err: Some(msg.clone()),
                put_success,
            },
            _ => StubRequester {
                transport_err: None,
                protocol_err: None,
                put_success,
            },
        };

        let raw = rt.block_on(requester.request(req));
        match mode {
            0 => {
                // Transport error surfaces directly as Err from MetaRequester::request.
                let Err(err) = raw else {
                    return Err(TestCaseError::fail("expected transport Err"));
                };
                prop_assert_eq!(format!("{err}"), msg);
            }
            1 => {
                // Protocol error returns Ok(MetaResponse::Error) and converts via expect_ok.
                let Ok(resp) = raw else {
                    return Err(TestCaseError::fail("protocol error should be Ok(Error)"));
                };
                let Err(err) = expect_ok(resp) else {
                    return Err(TestCaseError::fail("expect_ok should convert protocol Error"));
                };
                prop_assert_eq!(format!("{err}"), msg);
            }
            _ => {
                let Ok(resp) = raw else {
                    return Err(TestCaseError::fail("expected Ok(Put)"));
                };
                let Ok(MetaResponse::Put { success }) = expect_ok(resp) else {
                    return Err(TestCaseError::fail("expect_ok should preserve Put"));
                };
                prop_assert_eq!(success, put_success);
            }
        }
    }
}
