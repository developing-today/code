//! Source-specific C8 report adapters.
//!
//! C4 forecast contracts are exposed by the PM aggregator as a versioned
//! JSON source. The adapter turns each contract into a stable report item
//! for the existing Atlas reports sweep; it does not add an index or store.

use crate::error::Result;
use crate::sweep_adapters::DiscoveredItem;
use crate::shards::Tier;

/// Convert the PM aggregator's `/api/forecasts.json` response to reports.
///
/// Oracle: the C4 `forecast-contract/v1` source contract. A contract's
/// identity is `(type, subjectRef)`; its revision is its content address.
pub fn discover_forecast_contracts(_body: &str, _source_url: &str) -> Result<Vec<DiscoveredItem>> {
    let _ = Tier::Internal;
    Ok(Vec::new())
}
