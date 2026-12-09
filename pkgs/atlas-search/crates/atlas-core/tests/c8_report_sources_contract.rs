//! Contract tests for `atlas_core::c8_report_sources`.

use atlas_core::c8_report_sources::discover_forecast_contracts;

#[test]
fn discover_forecast_contracts_handles_empty_body() {
    let items = discover_forecast_contracts("", "https://example.com/report")
        .expect("empty body should not fail");
    assert!(items.is_empty());
}
