//! Source-specific C8 report adapters.
//!
//! C4 forecast contracts are exposed by the PM aggregator as a versioned
//! JSON source. The adapter turns each contract into a stable report item
//! for the existing Atlas reports sweep; it does not add an index or store.

use std::collections::HashSet;

use serde_json::{Map, Value};

use crate::c8_profile::{C8Page, C8Source, PageKind, extract_links};
use crate::error::{Error, Result};
use crate::shards::Tier;
use crate::sweep::{CandidateFacts, OVERSIZE_BYTES};
use crate::sweep_adapters::DiscoveredItem;

const FORECAST_CONTRACT_VERSION: &str = "forecast-contract/v1";
const FORECAST_SOURCE_KIND: &str = "c4-forecast-contract";

/// Convert the PM aggregator's `/api/forecasts.json` response to reports.
///
/// Oracle: the C4 `forecast-contract/v1` source contract. A contract's
/// identity is `(type, subjectRef)`; its revision is its content address.
pub fn discover_forecast_contracts(body: &str, source_url: &str) -> Result<Vec<DiscoveredItem>> {
    let response: Value = serde_json::from_str(body)
        .map_err(|e| Error::backend(format!("C8 forecast source: invalid JSON: {e}")))?;
    if response.get("contractVersion").and_then(Value::as_str) != Some(FORECAST_CONTRACT_VERSION) {
        return Err(Error::backend(format!(
            "C8 forecast source: expected contractVersion {FORECAST_CONTRACT_VERSION}"
        )));
    }
    let contracts = response
        .get("contracts")
        .and_then(Value::as_array)
        .ok_or_else(|| Error::backend("C8 forecast source: contracts must be an array"))?;
    let observed_at = response
        .get("generatedAt")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| Error::backend("C8 forecast source: generatedAt is required"))?;
    let mut items = Vec::with_capacity(contracts.len());
    let mut source_ids = HashSet::with_capacity(contracts.len());

    for contract in contracts {
        if contract.get("contractVersion").and_then(Value::as_str)
            != Some(FORECAST_CONTRACT_VERSION)
        {
            return Err(Error::backend(
                "C8 forecast source: contract uses an unknown version",
            ));
        }
        let forecast_type = required_str(contract, "type")?;
        if !matches!(
            forecast_type,
            "epic_completion" | "quota_exhaustion" | "stall_risk"
        ) {
            return Err(Error::backend(format!(
                "C8 forecast source: unknown forecast type {forecast_type:?}"
            )));
        }
        let subject_ref = required_str(contract, "subjectRef")?;
        let as_of = required_str(contract, "asOf")?;
        let scope = required_str(contract, "scope")?;
        let _model_version = required_str(contract, "modelVersion")?;
        let source_id = format!("{FORECAST_CONTRACT_VERSION}:{forecast_type}:{subject_ref}");
        if !source_ids.insert(source_id.clone()) {
            return Err(Error::backend(format!(
                "C8 forecast source: duplicate contract identity {source_id:?}"
            )));
        }

        let canonical = canonical_json(contract);
        let record = serde_json::to_string(&canonical)
            .map_err(|e| Error::backend(format!("C8 forecast source: encoding contract: {e}")))?;
        let revision = blake3::hash(record.as_bytes()).to_hex().to_string();
        let source = C8Source::new(
            FORECAST_SOURCE_KIND,
            source_id.clone(),
            revision,
            source_url,
            observed_at,
            Some(as_of.to_owned()),
        )
        .ok_or_else(|| Error::backend("C8 forecast source: source URL must be absolute"))?;
        let page = C8Page::from_url(PageKind::Report, source_url)
            .ok_or_else(|| Error::backend("C8 forecast source: source URL must be absolute"))?;
        let links = extract_links(&record);
        let links_text = links
            .iter()
            .map(|link| {
                serde_json::to_string(link)
                    .map_err(|e| Error::backend(format!("C8 forecast source: encoding link: {e}")))
            })
            .collect::<Result<Vec<_>>>()?
            .join("\n");
        let text = format!(
            "C4 forecast report\nSource kind: {}\nSource ID: {}\nRevision: {}\nSource URL: {}\nPage kind: report\nPage path: {}\nType: {}\nSubject: {}\nScope: {}\nAs of: {}\nTyped links:\n{}\nForecast contract:\n{}",
            source.kind,
            source.id,
            source.revision,
            source.url,
            page.url_parts.path,
            forecast_type,
            subject_ref,
            scope,
            as_of,
            links_text,
            record
        );
        let content_address = blake3::hash(text.as_bytes()).to_hex().to_string();
        let bytes = text.len() as u64;
        let (text, content_address) = if bytes > OVERSIZE_BYTES {
            (String::new(), None)
        } else {
            (text, Some(content_address))
        };
        items.push(DiscoveredItem {
            facts: CandidateFacts {
                source_ref: source.id,
                bytes,
                content_address,
                // C4 quota and project forecasts are internal operational records.
                // They never enter the public/publication tiers by default.
                secret_tier: false,
                has_substance: true,
                partial_write: false,
                ..CandidateFacts::default()
            },
            text,
            sensitivity: Tier::Internal,
        });
    }
    items.sort_by(|a, b| a.facts.source_ref.cmp(&b.facts.source_ref));
    Ok(items)
}

fn required_str<'a>(value: &'a Value, field: &str) -> Result<&'a str> {
    value
        .get(field)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| Error::backend(format!("C8 forecast source: {field} is required")))
}

fn canonical_json(value: &Value) -> Value {
    match value {
        Value::Object(fields) => {
            let mut sorted: Vec<_> = fields.iter().collect();
            sorted.sort_by(|(a, _), (b, _)| a.cmp(b));
            let mut object = Map::new();
            for (key, value) in sorted {
                object.insert(key.clone(), canonical_json(value));
            }
            Value::Object(object)
        }
        Value::Array(items) => Value::Array(items.iter().map(canonical_json).collect()),
        scalar => scalar.clone(),
    }
}
