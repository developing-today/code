//! Property-based tests for `id_sync::bridge_http`.
//!
//! Exercises `HttpResponse::header` case-insensitive first-match lookup,
//! `log_poll_max` clamping and monotonicity/antitonicity across boundary
//! event and response byte caps, `BridgeHttpClient` debug key redaction,
//! `BridgeHttpClient::challenge` URL normalization and response decoding via
//! a scripted `BridgeHttp` mock, and `PullPosition` JSON round-trips.

use anyhow::{Result, anyhow};
use ed25519_dalek::SigningKey;
use futures_lite::future::block_on;
use id_sync::bridge::BridgeLimits;
use id_sync::bridge_http::{
    B02_SNAPSHOT_DEFAULT_TTL_MS, B02_SNAPSHOT_MAX_BYTES, B02_SNAPSHOT_MAX_TTL_MS, BridgeHttp,
    BridgeHttpClient, Challenge, DEFAULT_CONNECT_TIMEOUT, DEFAULT_LOG_LEASE_MS,
    DEFAULT_MAX_RESPONSE_BYTES, DEFAULT_REQUEST_TIMEOUT, HttpRequest, HttpResponse, MAX_LOG_POLL,
    PullPosition, log_poll_max,
};
use proptest::prelude::*;

struct SingleResponseHttp {
    response: Option<Result<HttpResponse>>,
    requests: Vec<HttpRequest>,
}

impl SingleResponseHttp {
    fn ok(status: u16, body: Vec<u8>) -> Self {
        Self {
            response: Some(Ok(HttpResponse {
                status,
                headers: Vec::new(),
                body,
            })),
            requests: Vec::new(),
        }
    }

    fn err(msg: &str) -> Self {
        Self {
            response: Some(Err(anyhow!("{msg}"))),
            requests: Vec::new(),
        }
    }
}

impl BridgeHttp for SingleResponseHttp {
    async fn request(&mut self, request: HttpRequest) -> Result<HttpResponse> {
        self.requests.push(request);
        self.response
            .take()
            .unwrap_or_else(|| Err(anyhow!("unexpected extra request")))
    }
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for &b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

#[test]
fn bridge_http_constants_are_positive_and_ordered() {
    assert!(DEFAULT_CONNECT_TIMEOUT <= DEFAULT_REQUEST_TIMEOUT);
    assert!(DEFAULT_MAX_RESPONSE_BYTES > 0);
    assert_eq!(MAX_LOG_POLL, 64);
    assert_eq!(DEFAULT_LOG_LEASE_MS, 30_000);
    assert!(B02_SNAPSHOT_DEFAULT_TTL_MS <= B02_SNAPSHOT_MAX_TTL_MS);
    assert!(B02_SNAPSHOT_MAX_BYTES > 0);
}

proptest! {
    #[test]
    fn http_response_header_is_case_insensitive_and_first_match_wins(
        target in "[a-z][a-z-]{1,12}",
        first_val in "[a-z0-9_.-]{1,16}",
        second_val in "[a-z0-9_.-]{1,16}",
        noise_val in "[a-z0-9_.-]{1,16}",
        missing in "z-missing-[a-z]{1,8}",
    ) {
        let upper = target.to_ascii_uppercase();
        let lower = target.to_ascii_lowercase();
        let resp = HttpResponse {
            status: 200,
            headers: vec![
                ("x-noise".to_owned(), noise_val),
                (upper.clone(), first_val.clone()),
                (lower.clone(), second_val),
            ],
            body: Vec::new(),
        };

        prop_assert_eq!(resp.header(&lower), Some(first_val.as_str()));
        prop_assert_eq!(resp.header(&upper), Some(first_val.as_str()));
        if !missing.eq_ignore_ascii_case(&target) && !missing.eq_ignore_ascii_case("x-noise") {
            prop_assert_eq!(resp.header(&missing), None);
        }
    }

    #[test]
    fn log_poll_max_clamps_and_respects_monotonicity_across_extremes(
        ev_a in prop_oneof![0_usize..=262_144_usize, Just(usize::MAX)],
        ev_b in prop_oneof![0_usize..=262_144_usize, Just(usize::MAX)],
        cap_a in prop_oneof![0_usize..=4_194_304_usize, Just(DEFAULT_MAX_RESPONSE_BYTES), Just(usize::MAX)],
        cap_b in prop_oneof![0_usize..=4_194_304_usize, Just(DEFAULT_MAX_RESPONSE_BYTES), Just(usize::MAX)],
    ) {
        let (ev_lo, ev_hi) = if ev_a <= ev_b { (ev_a, ev_b) } else { (ev_b, ev_a) };
        let (cap_lo, cap_hi) = if cap_a <= cap_b { (cap_a, cap_b) } else { (cap_b, cap_a) };

        let lim_lo = BridgeLimits {
            max_event_bytes: ev_lo,
            ..BridgeLimits::default()
        };
        let lim_hi = BridgeLimits {
            max_event_bytes: ev_hi,
            ..BridgeLimits::default()
        };

        let p_lo_lo = log_poll_max(&lim_lo, cap_lo);
        let p_lo_hi = log_poll_max(&lim_lo, cap_hi);
        let p_hi_lo = log_poll_max(&lim_hi, cap_lo);
        let p_hi_hi = log_poll_max(&lim_hi, cap_hi);

        for p in [p_lo_lo, p_lo_hi, p_hi_lo, p_hi_hi] {
            prop_assert!((1..=MAX_LOG_POLL).contains(&p));
        }

        // Larger response cap never reduces poll batch size.
        prop_assert!(p_lo_lo <= p_lo_hi);
        prop_assert!(p_hi_lo <= p_hi_hi);

        // Larger per-event size never increases poll batch size.
        prop_assert!(p_lo_lo >= p_hi_lo);
        prop_assert!(p_lo_hi >= p_hi_hi);
    }

    #[test]
    fn bridge_http_client_debug_redacts_secret_key_and_trims_base_slashes(
        binding in "[a-z0-9_-]{3,16}",
        host in "[a-z][a-z0-9]{1,8}\\.example",
        slashes in 0_usize..=4_usize,
        key_bytes in prop::array::uniform32(any::<u8>()),
    ) {
        let base_trimmed = format!("https://{host}");
        let base_raw = format!("{base_trimmed}{}", "/".repeat(slashes));
        let key = SigningKey::from_bytes(&key_bytes);
        let secret_hex = hex_lower(&key_bytes);

        let client = BridgeHttpClient::new(binding.clone(), key, base_raw);
        let rendered = format!("{client:?}");

        prop_assert!(rendered.contains(&binding));
        prop_assert!(rendered.contains(&base_trimmed));
        prop_assert!(!rendered.contains(&secret_hex));
    }

    #[test]
    fn bridge_http_client_challenge_shapes_get_and_handles_ok_vs_error(
        binding in "[a-z0-9_-]{3,12}",
        host in "[a-z][a-z0-9]{1,8}\\.example",
        slashes in 0_usize..=4_usize,
        nonce in "[0-9a-f]{16,32}",
        expires_at in "2026-12-25T18:[0-5][0-9]:[0-5][0-9]Z",
        err_status in prop_oneof![400_u16..=499_u16, 500_u16..=599_u16],
        key_bytes in prop::array::uniform32(any::<u8>()),
    ) {
        let base_trimmed = format!("https://{host}");
        let base_raw = format!("{base_trimmed}{}", "/".repeat(slashes));
        let client = BridgeHttpClient::new(binding, SigningKey::from_bytes(&key_bytes), base_raw);

        let payload = format!(r#"{{"nonce":"{nonce}","expires_at":"{expires_at}"}}"#);
        let mut ok_http = SingleResponseHttp::ok(200, payload.into_bytes());
        let parsed = block_on(client.challenge(&mut ok_http));
        prop_assert!(parsed.is_ok());
        if let Ok(ch) = parsed {
            prop_assert_eq!(
                ch,
                Challenge {
                    nonce: nonce.clone(),
                    expires_at: expires_at.clone(),
                }
            );
        }
        prop_assert_eq!(ok_http.requests.len(), 1);
        if let Some(req) = ok_http.requests.first() {
            prop_assert_eq!(req.method.as_str(), "GET");
            prop_assert_eq!(req.url.as_str(), format!("{base_trimmed}/v1/bridge/challenge"));
            prop_assert!(req.headers.is_empty());
            prop_assert!(req.body.is_empty());
        }

        // Non-2xx status fails.
        let mut status_http = SingleResponseHttp::ok(err_status, b"refused".to_vec());
        prop_assert!(block_on(client.challenge(&mut status_http)).is_err());

        // Malformed JSON on 200 fails.
        let mut bad_json_http = SingleResponseHttp::ok(200, b"{not-json".to_vec());
        prop_assert!(block_on(client.challenge(&mut bad_json_http)).is_err());

        // Transport error fails.
        let mut err_http = SingleResponseHttp::err("connection reset");
        prop_assert!(block_on(client.challenge(&mut err_http)).is_err());
    }

    #[test]
    fn pull_position_json_roundtrip_preserves_fields(
        author in "[0-9a-f]{64}",
        next_seq in any::<u64>(),
    ) {
        let pos = PullPosition { author, next_seq };
        let encoded = serde_json::to_string(&pos);
        prop_assert!(encoded.is_ok());
        if let Ok(json_str) = encoded {
            let decoded: std::result::Result<PullPosition, _> = serde_json::from_str(&json_str);
            prop_assert!(decoded.is_ok());
            if let Ok(roundtripped) = decoded {
                prop_assert_eq!(roundtripped, pos);
            }
        }
    }
}
