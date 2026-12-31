//! Property-based tests for `id_sync::bridge_http::B02SnapshotPublisher`:
//! TTL bounds validation, default refresh-due behavior, failure non-advance,
//! and sequential publish cadence over a deterministic in-process `BridgeHttp`.

use anyhow::Result;
use ed25519_dalek::SigningKey;
use id_sync::bridge_http::{
    B02_SNAPSHOT_DEFAULT_TTL_MS, B02_SNAPSHOT_MAX_TTL_MS, B02SnapshotPublisher, BridgeHttp,
    BridgeHttpClient, HttpRequest, HttpResponse,
};
use id_sync::federation::slices::b02_key_revocation::RevocationRegistry;
use proptest::prelude::*;

struct MockBridgeHttp {
    fail_snapshot: bool,
    last_sequence: u64,
}

impl BridgeHttp for MockBridgeHttp {
    async fn request(&mut self, request: HttpRequest) -> Result<HttpResponse> {
        if request.url.ends_with("/v1/bridge/challenge") {
            let body = serde_json::to_vec(&serde_json::json!({
                "nonce": "00112233445566778899aabbccddeeff",
                "expires_at": "2099-01-01T00:00:00Z",
            }))?;
            return Ok(HttpResponse {
                status: 200,
                headers: Vec::new(),
                body,
            });
        }
        if self.fail_snapshot {
            let body = serde_json::to_vec(&serde_json::json!({
                "error": "transient_unavailable",
                "message": "simulated failure",
            }))?;
            return Ok(HttpResponse {
                status: 503,
                headers: Vec::new(),
                body,
            });
        }
        let parsed: serde_json::Value = serde_json::from_slice(&request.body)?;
        let seq = parsed["sequence"].as_u64().unwrap_or(0);
        let expires_at_ms = parsed["expires_at_ms"].as_u64().unwrap_or(0);
        let records = parsed["records"].as_array().map_or(0, Vec::len);
        self.last_sequence = seq;
        let body = serde_json::to_vec(&serde_json::json!({
            "installed": true,
            "sequence": seq,
            "records": records,
            "expires_at_ms": expires_at_ms,
        }))?;
        Ok(HttpResponse {
            status: 200,
            headers: Vec::new(),
            body,
        })
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn publisher_ttl_bounds_and_default_refresh_due(
        valid_ttl in 1u64..=B02_SNAPSHOT_MAX_TTL_MS,
        extra in 1u64..=100_000,
        now_ms in any::<u64>(),
    ) {
        prop_assert!(B02SnapshotPublisher::new(0).is_err());
        prop_assert!(B02SnapshotPublisher::new(B02_SNAPSHOT_MAX_TTL_MS + extra).is_err());

        let pub_custom = B02SnapshotPublisher::new(valid_ttl)
            .map_err(|err| TestCaseError::fail(format!("valid TTL rejected: {err}")))?;
        prop_assert_eq!(pub_custom.refresh_due_at_ms(), None);
        prop_assert!(pub_custom.refresh_due(now_ms));

        let pub_default = B02SnapshotPublisher::with_default_ttl();
        let pub_explicit = B02SnapshotPublisher::new(B02_SNAPSHOT_DEFAULT_TTL_MS)
            .map_err(|err| TestCaseError::fail(format!("default TTL rejected: {err}")))?;
        prop_assert_eq!(&pub_default, &pub_explicit);
        prop_assert!(pub_default.refresh_due(now_ms));
    }

    #[test]
    fn publisher_failure_preserves_state_and_success_advances_cadence(
        ttl_ms in 2u64..=B02_SNAPSHOT_MAX_TTL_MS,
        now_ms in 1_000u64..10_000_000_000,
        key_seed in any::<u8>(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .map_err(|err| TestCaseError::fail(format!("runtime build failed: {err}")))?;
        let client = BridgeHttpClient::new(
            "binding-audit",
            SigningKey::from_bytes(&[key_seed; 32]),
            "https://bridge.example",
        );
        let registry = RevocationRegistry::default();
        let mut publisher = B02SnapshotPublisher::new(ttl_ms)
            .map_err(|err| TestCaseError::fail(format!("publisher new failed: {err}")))?;

        // Failed publish must not advance sequence or refresh deadline.
        let mut failing_http = MockBridgeHttp {
            fail_snapshot: true,
            last_sequence: 0,
        };
        let fail_res = rt.block_on(publisher.publish(&client, &mut failing_http, &registry, now_ms));
        prop_assert!(fail_res.is_err());
        prop_assert_eq!(publisher.refresh_due_at_ms(), None);
        prop_assert!(publisher.refresh_due(now_ms));

        // First successful publish stamps sequence 1 and schedules refresh at now + ttl/2.
        let mut ok_http = MockBridgeHttp {
            fail_snapshot: false,
            last_sequence: 0,
        };
        let r1 = rt
            .block_on(publisher.publish(&client, &mut ok_http, &registry, now_ms))
            .map_err(|err| TestCaseError::fail(format!("first publish failed: {err}")))?;
        prop_assert_eq!(r1.sequence, 1);
        prop_assert_eq!(r1.expires_at_ms, now_ms + ttl_ms);
        let due1 = now_ms.saturating_add(ttl_ms / 2);
        prop_assert_eq!(publisher.refresh_due_at_ms(), Some(due1));
        prop_assert!(!publisher.refresh_due(due1 - 1));
        prop_assert!(publisher.refresh_due(due1));

        // Second successful publish stamps sequence 2 and advances refresh deadline.
        let r2 = rt
            .block_on(publisher.publish(&client, &mut ok_http, &registry, due1))
            .map_err(|err| TestCaseError::fail(format!("second publish failed: {err}")))?;
        prop_assert_eq!(r2.sequence, 2);
        prop_assert_eq!(r2.expires_at_ms, due1 + ttl_ms);
        prop_assert_eq!(
            publisher.refresh_due_at_ms(),
            Some(due1.saturating_add(ttl_ms / 2))
        );
    }
}
