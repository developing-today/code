//! Cross-module property-based integration tests covering `login_client`,
//! `oidc_http`, and `stream_subscribe`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use proptest::prelude::*;
use serde_json::json;

use id_store::LoginHttpClient;
use id_store::id_shape::{ContentId, HashProfile};
use id_store::oidc_http::{ProviderEndpoints, discovery_url};
use id_store::signed_envelope::PayloadId;
use id_store::stream_record::{
    ChunkRecord, ChunkRecordId, NamespaceId, StreamDescriptor, StreamLifecycle, StreamState,
    TerminalKind, TerminalRecord,
};
use id_store::stream_subscribe::{
    Delivery, ResolutionView, StreamCursor, StreamSubscription, SubscribeError, SubscriberContext,
    TerminalOutcome,
};

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn append_chunk(
    lifecycle: &mut StreamLifecycle,
    records: &mut Vec<ChunkRecord>,
    key: &SigningKey,
    scope: &[u8],
    payload: &[u8],
    ts: u64,
) {
    let seq = lifecycle.chain().len() as u64;
    let prev = lifecycle.chain().last().copied();
    let payload_id = PayloadId::of(HashProfile::RawBlake3_256, payload).unwrap();
    let record = ChunkRecord::unsigned(
        lifecycle.descriptor().stream_id,
        scope.to_vec(),
        seq,
        prev,
        &payload_id,
        "application/octet-stream",
    )
    .unwrap()
    .sign(key)
    .unwrap();
    let _ = lifecycle.append_chunk(&record).unwrap();
    records.push(record);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn login_client_base_url_security_and_normalization_invariants(
        host in "[a-z]{3,12}\\.example\\.com",
        path in "[a-z0-9_-]{1,12}",
        slashes in 0usize..=3usize,
        port in 1024u16..65000u16,
    ) {
        let trailing = "/".repeat(slashes);
        let https_url = format!("https://{host}/{path}{trailing}");
        let client = LoginHttpClient::new(&https_url).unwrap();
        prop_assert_eq!(client.base_url(), format!("https://{host}/{path}"));

        // Loopback HTTP is permitted for local development/testing.
        let loopback_url = format!("http://127.0.0.1:{port}/{path}{trailing}");
        let local_client = LoginHttpClient::new(&loopback_url).unwrap();
        prop_assert_eq!(
            local_client.base_url(),
            format!("http://127.0.0.1:{port}/{path}")
        );

        // Non-loopback HTTP, query strings, and fragments are rejected.
        let insecure_http = format!("http://{host}/{path}");
        prop_assert!(LoginHttpClient::new(&insecure_http).is_err(), "assertion failed");

        let with_query = format!("https://{host}/{path}?k=v");
        prop_assert!(LoginHttpClient::new(&with_query).is_err(), "assertion failed");

        let with_frag = format!("https://{host}/{path}#frag");
        prop_assert!(LoginHttpClient::new(&with_frag).is_err(), "assertion failed");
    }

    #[test]
    fn oidc_http_discovery_url_and_provider_endpoints_parse_invariants(
        host in "[a-z]{3,12}\\.example\\.org",
        realm in "[a-z0-9_-]{1,12}",
        slashes in 0usize..=3usize,
    ) {
        let base_issuer = format!("https://{host}/realms/{realm}");
        let padded_issuer = format!("{base_issuer}{}", "/".repeat(slashes));
        prop_assert_eq!(
            discovery_url(&padded_issuer),
            format!("{base_issuer}/.well-known/openid-configuration")
        );

        let valid_doc = json!({
            "issuer": base_issuer,
            "authorization_endpoint": format!("https://{host}/auth"),
            "token_endpoint": format!("https://{host}/token"),
            "jwks_uri": format!("https://{host}/jwks"),
        })
        .to_string();

        let parsed = ProviderEndpoints::parse(&valid_doc, &base_issuer).unwrap();
        prop_assert_eq!(parsed.issuer, base_issuer);
        prop_assert_eq!(parsed.authorization_endpoint, format!("https://{host}/auth"));
        prop_assert_eq!(parsed.token_endpoint, format!("https://{host}/token"));
        prop_assert_eq!(parsed.jwks_uri, format!("https://{host}/jwks"));

        // Issuer mismatch must be rejected.
        prop_assert!(ProviderEndpoints::parse(&valid_doc, "https://other.example.org").is_err(), "assertion failed");

        // Non-loopback insecure token_endpoint or jwks_uri must be rejected.
        let bad_token = json!({
            "issuer": format!("https://{host}/realms/{realm}"),
            "authorization_endpoint": format!("https://{host}/auth"),
            "token_endpoint": format!("http://{host}/token"),
            "jwks_uri": format!("https://{host}/jwks"),
        })
        .to_string();
        prop_assert!(ProviderEndpoints::parse(&bad_token, &format!("https://{host}/realms/{realm}")).is_err(), "assertion failed");

        let bad_jwks = json!({
            "issuer": format!("https://{host}/realms/{realm}"),
            "authorization_endpoint": format!("https://{host}/auth"),
            "token_endpoint": format!("https://{host}/token"),
            "jwks_uri": format!("http://{host}/jwks"),
        })
        .to_string();
        prop_assert!(ProviderEndpoints::parse(&bad_jwks, &format!("https://{host}/realms/{realm}")).is_err(), "assertion failed");

        // Non-JSON or missing fields must be rejected.
        prop_assert!(ProviderEndpoints::parse("not-json", &format!("https://{host}/realms/{realm}")).is_err(), "assertion failed");
        prop_assert!(ProviderEndpoints::parse("{}", &format!("https://{host}/realms/{realm}")).is_err(), "assertion failed");
    }

    #[test]
    fn stream_cursor_cbor_roundtrip_and_subscriber_context_invariants(
        seq in 1u64..100_000,
        id_bytes in prop::array::uniform32(any::<u8>()),
        scope in prop::collection::vec(any::<u8>(), 1..32),
        ns_bytes in prop::array::uniform32(any::<u8>()),
    ) {
        // Genesis cursor round-trip.
        let genesis = StreamCursor::genesis();
        prop_assert_eq!(genesis.sequence(), 0);
        prop_assert_eq!(genesis.record_id(), None);
        let gen_bytes = genesis.canonical_bytes().unwrap();
        prop_assert_eq!(StreamCursor::decode(&gen_bytes).unwrap(), genesis);

        // Non-zero sequence requires a record ID; zero sequence forbids one.
        let rec_id = ChunkRecordId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, id_bytes));
        prop_assert!(StreamCursor::new(0, Some(rec_id)).is_err(), "assertion failed");
        prop_assert!(StreamCursor::new(seq, None).is_err(), "assertion failed");

        let cursor = StreamCursor::new(seq, Some(rec_id)).unwrap();
        let encoded = cursor.canonical_bytes().unwrap();
        let decoded = StreamCursor::decode(&encoded).unwrap();
        prop_assert_eq!(decoded, cursor);

        // Empty tenant scope is rejected; non-empty scope is preserved.
        let ns = NamespaceId::new(ns_bytes);
        prop_assert!(SubscriberContext::new(Vec::new(), ns).is_err(), "assertion failed");
        let ctx = SubscriberContext::new(scope.clone(), ns).unwrap();
        prop_assert_eq!(ctx.tenant_scope(), scope.as_slice());
        prop_assert_eq!(ctx.namespace_id(), ns);
    }

    #[test]
    fn stream_subscription_paging_resume_cancel_and_auth_revocation_invariants(
        chunk_count in 2usize..7usize,
        page_size in 1usize..4usize,
        creator_seed in 1u8..200u8,
        ns_byte in 1u8..250u8,
    ) {
        let key = signing_key(creator_seed);
        let ns = NamespaceId::new([ns_byte; 32]);
        let scope = b"tenant-run23".to_vec();
        let desc = StreamDescriptor::open(
            ns,
            "application/octet-stream",
            key.verifying_key().to_bytes(),
            1_700_000_000,
        )
        .unwrap();
        let mut lifecycle = StreamLifecycle::new(desc, scope.clone(), None).unwrap();
        let mut records = Vec::new();
        for i in 0..chunk_count {
            append_chunk(
                &mut lifecycle,
                &mut records,
                &key,
                &scope,
                format!("chunk-{i}").as_bytes(),
                1_700_000_001 + i as u64,
            );
        }

        let ctx = SubscriberContext::new(scope.clone(), ns).unwrap();
        let mut sub = StreamSubscription::subscribe(&lifecycle, &records, 0, ctx.clone(), true).unwrap();
        prop_assert_eq!(sub.state(), StreamState::Open);

        // Drain all chunks in paged batches; verify exact sequence order and lossless delivery.
        let mut seen_seqs = Vec::new();
        let mut mid_cursor = None;
        loop {
            let page = sub.poll(page_size, true).unwrap();
            for ev in page.events() {
                if let Delivery::Chunk { sequence, .. } = ev {
                    seen_seqs.push(*sequence);
                }
            }
            if mid_cursor.is_none() && page.next_cursor().sequence() > 0 {
                mid_cursor = Some(page.next_cursor());
            }
            if !page.truncated() {
                break;
            }
        }
        let expected: Vec<u64> = (0..chunk_count as u64).collect();
        prop_assert_eq!(seen_seqs, expected);

        // Resuming from mid_cursor delivers the exact suffix.
        let resume_from = mid_cursor.unwrap();
        let mut resumed = StreamSubscription::resume(
            &lifecycle,
            &records,
            0,
            ctx.clone(),
            true,
            resume_from,
        )
        .unwrap();
        let mut suffix_seqs = Vec::new();
        loop {
            let page = resumed.poll(page_size, true).unwrap();
            for ev in page.events() {
                if let Delivery::Chunk { sequence, .. } = ev {
                    suffix_seqs.push(*sequence);
                }
            }
            if !page.truncated() {
                break;
            }
        }
        let expected_suffix: Vec<u64> = (resume_from.sequence()..chunk_count as u64).collect();
        prop_assert_eq!(suffix_seqs, expected_suffix);

        // Cancel yields an observable Cancelled terminal page.
        resumed.cancel();
        let cancel_page = resumed.poll(page_size, true).unwrap();
        prop_assert_eq!(cancel_page.terminal(), Some(TerminalOutcome::Cancelled));

        // Finalize stream and verify completed-target resolution requires current authorization.
        let final_id = ContentId::of_bytes(HashProfile::RawBlake3_256, b"final-manifest").unwrap();
        let term = TerminalRecord::unsigned(
            TerminalKind::Completed,
            lifecycle.descriptor().stream_id,
            Some(final_id),
        )
        .unwrap()
        .sign(&key)
        .unwrap();
        lifecycle.begin_finalize().unwrap();
        lifecycle.complete(term).unwrap();

        let done_sub = StreamSubscription::subscribe(&lifecycle, &records, 0, ctx, true).unwrap();
        prop_assert_eq!(
            done_sub.resolve_target(true).unwrap(),
            ResolutionView::Completed { final_id }
        );
        prop_assert!(matches!(
            done_sub.resolve_target(false),
            Err(SubscribeError::Unauthorized)
        ), "assertion failed");
    }
}
