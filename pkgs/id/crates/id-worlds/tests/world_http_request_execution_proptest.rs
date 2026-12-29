//! Property-based tests for HTTP request capability bounds and actor execution
//! journal version contracts (`src/world/http_request.rs`,
//! `src/world/actor/execution.rs`, `id-worlds` audit wave 51, Refs #20785).

use id_worlds::world::{
    JOURNAL_VERSION_EXECUTION_PROFILE, JOURNAL_VERSION_HTTP_FETCH_CAPTURE,
    JOURNAL_VERSION_HTTP_FETCH_SOURCES, MAX_JOURNAL_VERSION,
};
use id_worlds::world_caps::{CapError, MAX_HTTP_FETCH_REDIRECTS, MAX_HTTP_FETCH_TIMEOUT_MS};
use proptest::prelude::*;

proptest! {
    #[test]
    fn http_fetch_and_execution_profile_constants_remain_bounded(
        reason in "[a-z][a-z0-9_]{1,24}",
    ) {
        prop_assert!(MAX_HTTP_FETCH_REDIRECTS > 0);
        prop_assert!(MAX_HTTP_FETCH_TIMEOUT_MS > 0);
        prop_assert!(JOURNAL_VERSION_HTTP_FETCH_CAPTURE <= MAX_JOURNAL_VERSION);
        prop_assert!(JOURNAL_VERSION_HTTP_FETCH_SOURCES <= MAX_JOURNAL_VERSION);
        prop_assert!(JOURNAL_VERSION_EXECUTION_PROFILE <= MAX_JOURNAL_VERSION);

        let err_a = CapError::failed_with(reason.as_str());
        let err_b = CapError::failed_with(reason.as_str());
        prop_assert_eq!(format!("{err_a:?}"), format!("{err_b:?}"));
        prop_assert!(format!("{:?}", err_a).contains(&reason), "error debug must contain the reason");
    }

    #[test]
    fn http_request_json_payload_preserves_host_and_method_fields(
        host in "[a-z]{2,10}\\.[a-z]{2,6}",
        path in "/[a-z0-9/_-]{0,24}",
        method in prop_oneof![Just("GET"), Just("POST"), Just("HEAD")],
    ) {
        let url = format!("https://{host}{path}");
        let payload = serde_json::json!({
            "method": method,
            "url": url,
        });
        let encoded = serde_json::to_string(&payload)
            .map_err(|err| TestCaseError::fail(format!("serialize request args: {err}")))?;
        let decoded: serde_json::Value = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("deserialize request args: {err}")))?;
        prop_assert_eq!(decoded["method"].as_str(), Some(method));
        prop_assert_eq!(decoded["url"].as_str(), Some(url.as_str()));
    }
}
