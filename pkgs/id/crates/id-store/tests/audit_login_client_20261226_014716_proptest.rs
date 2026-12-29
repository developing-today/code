//! Property-based audit tests for `id_store::LoginHttpClient` (`login_client.rs`).
//!
//! Validates base URL security gating (`https` or loopback `http`, no query or
//! fragment, trailing slash trimming, `Debug` formatting), HTTP status error
//! mapping and control-character scrubbing on `400` reasons, `403` detail
//! suppression, redirect refusal, CBOR media-type enforcement, declared
//! `Content-Length` cap rejection, and client-side refusal of unwired
//! `LoginRequest::Enrol` requests before any network I/O.

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ed25519_dalek::SigningKey;
use id_core::login_binding::{
    AuthAccount, AuthenticatedAccount, BindingStatement, CustodyProfile, SignedBinding,
};
use id_store::LoginHttpClient;
use id_store::login_authorizer::LoginRequest;
use id_store::login_wire::{CONTENT_TYPE, MAX_BODY_BYTES};
use proptest::prelude::*;

fn spawn_oneshot_stub(
    status: u16,
    media: String,
    declared_len: Option<usize>,
    body: Vec<u8>,
) -> std::io::Result<(String, Arc<AtomicUsize>)> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let base = format!("http://{}", listener.local_addr()?);
    let hits = Arc::new(AtomicUsize::new(0));
    let thread_hits = Arc::clone(&hits);
    std::thread::spawn(move || {
        if let Ok((stream, _)) = listener.accept() {
            thread_hits.fetch_add(1, Ordering::SeqCst);
            let Ok(mut writer) = stream.try_clone() else {
                return;
            };
            let mut reader = BufReader::new(stream);
            let mut req_line = String::new();
            if reader.read_line(&mut req_line).is_err() {
                return;
            }
            let mut content_len = 0usize;
            loop {
                let mut header = String::new();
                if reader.read_line(&mut header).is_err() {
                    return;
                }
                let trimmed = header.trim_end();
                if trimmed.is_empty() {
                    break;
                }
                if let Some((name, value)) = trimmed.split_once(':')
                    && name.eq_ignore_ascii_case("content-length")
                {
                    content_len = value.trim().parse().unwrap_or(0);
                }
            }
            if content_len > 0 && content_len <= MAX_BODY_BYTES {
                let mut req_body = vec![0u8; content_len];
                let _ = reader.read_exact(&mut req_body);
            }
            let wire_len = declared_len.unwrap_or(body.len());
            let mut reply = format!(
                "HTTP/1.1 {status} X\r\nContent-Type: {media}\r\nContent-Length: {wire_len}\r\nConnection: close\r\n\r\n"
            )
            .into_bytes();
            reply.extend_from_slice(&body);
            let _ = writer.write_all(&reply);
        }
    });
    Ok((base, hits))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn prop_new_accepts_https_and_loopback_http_and_trims_trailing_slashes(
        host in "[a-z][a-z0-9-]{0,12}\\.[a-z]{2,6}",
        path in "(/[a-z0-9_-]{1,8}){0,3}",
        slashes in 0usize..=5,
        loopback_idx in 0usize..3,
        port in 1024u16..=65000,
    ) {
        let suffix = "/".repeat(slashes);
        let https_url = format!("https://{host}{path}{suffix}");
        let client_res = LoginHttpClient::new(&https_url);
        prop_assert!(client_res.is_ok());
        if let Ok(client) = client_res {
            let expected = https_url.trim_end_matches('/');
            prop_assert_eq!(client.base_url(), expected);
            prop_assert!(!client.base_url().ends_with('/'));
            let dbg = format!("{client:?}");
            prop_assert!(dbg.contains("LoginHttpClient"));
            prop_assert!(dbg.contains(expected));
        }

        let loopback_host = match loopback_idx {
            0 => "localhost",
            1 => "127.0.0.1",
            _ => "[::1]",
        };
        let http_url = format!("http://{loopback_host}:{port}{path}{suffix}");
        let local_res = LoginHttpClient::new(&http_url);
        prop_assert!(local_res.is_ok());
        if let Ok(client) = local_res {
            prop_assert_eq!(client.base_url(), http_url.trim_end_matches('/'));
        }
    }

    #[test]
    fn prop_new_rejects_insecure_schemes_remote_http_queries_and_fragments(
        remote_host in "[a-z][a-z0-9-]{0,10}\\.[a-z]{2,5}",
        scheme_idx in 0usize..4,
        token in "[a-z0-9]{1,10}",
    ) {
        // Remote plain HTTP is always rejected.
        let remote_http = format!("http://{remote_host}");
        prop_assert!(LoginHttpClient::new(&remote_http).is_err());

        // Non-HTTP(S) schemes are rejected even on localhost.
        let bad_scheme = match scheme_idx {
            0 => "ftp",
            1 => "ws",
            2 => "file",
            _ => "gopher",
        };
        let bad_url = format!("{bad_scheme}://localhost:8080/{token}");
        prop_assert!(LoginHttpClient::new(&bad_url).is_err());

        // Bare https:// without host is rejected.
        prop_assert!(LoginHttpClient::new("https://").is_err());

        // Queries and fragments are rejected on otherwise valid HTTPS and loopback URLs.
        prop_assert!(LoginHttpClient::new(&format!("https://{remote_host}/api?k={token}")).is_err(), "expected the asserted condition to hold");
        prop_assert!(LoginHttpClient::new(&format!("https://{remote_host}/api#{token}")).is_err(), "expected the asserted condition to hold");
        prop_assert!(LoginHttpClient::new(&format!("http://127.0.0.1:8080/api?k={token}")).is_err(), "expected the asserted condition to hold");
        prop_assert!(LoginHttpClient::new(&format!("http://127.0.0.1:8080/api#{token}")).is_err(), "expected the asserted condition to hold");
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(10))]

    #[test]
    fn prop_call_maps_http_error_statuses_and_scrubs_400_control_chars(
        printable in "[a-zA-Z0-9 _-]{1,32}",
        secret in "[a-zA-Z0-9 _-]{1,32}",
        unmapped_code in prop_oneof![301u16..=308, 500u16..=504],
    ) {
        let Ok(account) = AuthAccount::opaque("alice") else {
            prop_assert!(false, "valid opaque account must construct");
            return Ok(());
        };
        let read_req = LoginRequest::Read { account };

        // 400: control characters must be stripped from the server reason.
        let noisy_reason = format!("\x00\x07{printable}\x1b\n\r");
        let Ok((base_400, _)) = spawn_oneshot_stub(
            400,
            "text/plain".to_owned(),
            None,
            noisy_reason.into_bytes(),
        ) else {
            prop_assert!(false, "stub bind must succeed");
            return Ok(());
        };
        if let Ok(client) = LoginHttpClient::new(&base_400) {
            let err_res = client.call(&read_req);
            prop_assert!(err_res.is_err());
            if let Err(err) = err_res {
                let msg = err.to_string();
                prop_assert!(msg.starts_with("login server rejected the request: "));
                prop_assert!(!msg.chars().any(char::is_control));
            }
        } else {
            prop_assert!(false, "loopback client must construct");
        }

        // 403: server detail must never leak.
        let Ok((base_403, _)) = spawn_oneshot_stub(
            403,
            "text/plain".to_owned(),
            None,
            secret.into_bytes(),
        ) else {
            prop_assert!(false, "stub bind must succeed");
            return Ok(());
        };
        if let Ok(client) = LoginHttpClient::new(&base_403) {
            let err_res = client.call(&read_req);
            prop_assert!(err_res.is_err());
            if let Err(err) = err_res {
                prop_assert_eq!(err.to_string(), "login refused");
            }
        } else {
            prop_assert!(false, "loopback client must construct");
        }

        // Redirects (3xx) and 5xx are not followed and report the status code.
        let Ok((base_other, _)) = spawn_oneshot_stub(
            unmapped_code,
            "text/plain".to_owned(),
            None,
            Vec::new(),
        ) else {
            prop_assert!(false, "stub bind must succeed");
            return Ok(());
        };
        if let Ok(client) = LoginHttpClient::new(&base_other) {
            let err_res = client.call(&read_req);
            prop_assert!(err_res.is_err());
            if let Err(err) = err_res {
                prop_assert_eq!(err.to_string(), format!("login server answered {unmapped_code}"));
            }
        } else {
            prop_assert!(false, "loopback client must construct");
        }
    }

    #[test]
    fn prop_call_rejects_non_cbor_media_types_and_oversized_content_length(
        media_idx in 0usize..4,
        extra_bytes in 1usize..=4096,
    ) {
        let Ok(account) = AuthAccount::opaque("alice") else {
            prop_assert!(false, "valid opaque account must construct");
            return Ok(());
        };
        let read_req = LoginRequest::Read { account };

        let bad_media = match media_idx {
            0 => "application/json",
            1 => "text/plain",
            2 => "application/octet-stream",
            _ => "text/html",
        };
        let Ok((base_media, _)) = spawn_oneshot_stub(
            200,
            bad_media.to_owned(),
            None,
            b"{}".to_vec(),
        ) else {
            prop_assert!(false, "stub bind must succeed");
            return Ok(());
        };
        if let Ok(client) = LoginHttpClient::new(&base_media) {
            let err_res = client.call(&read_req);
            prop_assert!(err_res.is_err());
            if let Err(err) = err_res {
                prop_assert!(err.to_string().contains("CBOR media type"));
            }
        } else {
            prop_assert!(false, "loopback client must construct");
        }

        // Declared Content-Length above MAX_BODY_BYTES must be rejected immediately.
        let oversized = MAX_BODY_BYTES.saturating_add(extra_bytes);
        let Ok((base_big, _)) = spawn_oneshot_stub(
            200,
            CONTENT_TYPE.to_owned(),
            Some(oversized),
            Vec::new(),
        ) else {
            prop_assert!(false, "stub bind must succeed");
            return Ok(());
        };
        if let Ok(client) = LoginHttpClient::new(&base_big) {
            let err_res = client.call(&read_req);
            prop_assert!(err_res.is_err());
            if let Err(err) = err_res {
                prop_assert!(err.to_string().contains("too large"));
            }
        } else {
            prop_assert!(false, "loopback client must construct");
        }
    }

    #[test]
    fn prop_call_refuses_client_asserted_enrol_without_network_io(
        user in "[a-z][a-z0-9_-]{0,12}",
        seed in any::<u8>(),
    ) {
        let Ok(account) = AuthAccount::opaque(&user) else {
            prop_assert!(false, "valid opaque account must construct");
            return Ok(());
        };
        let key = SigningKey::from_bytes(&[seed; 32]);
        let statement = BindingStatement {
            id_public_key: key.verifying_key().to_bytes(),
            account: account.clone(),
            custody: CustodyProfile::UserHeld,
            recovery_commitment: [seed; 32],
            generation: 1,
            prev: None,
        };
        let Ok(signed) = SignedBinding::enrol(statement, &key) else {
            prop_assert!(false, "enrol signing must succeed");
            return Ok(());
        };
        let enrol = LoginRequest::Enrol {
            session: AuthenticatedAccount::from_verified_login(account),
            signed,
        };

        let Ok((base, hits)) = spawn_oneshot_stub(
            200,
            CONTENT_TYPE.to_owned(),
            None,
            Vec::new(),
        ) else {
            prop_assert!(false, "stub bind must succeed");
            return Ok(());
        };
        if let Ok(client) = LoginHttpClient::new(&base) {
            prop_assert!(client.call(&enrol).is_err());
            prop_assert_eq!(hits.load(Ordering::SeqCst), 0);
        } else {
            prop_assert!(false, "loopback client must construct");
        }
    }
}
