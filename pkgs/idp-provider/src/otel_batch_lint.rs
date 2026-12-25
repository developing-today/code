//! OpenTelemetry Collector batchprocessor policy lint
//! (issue #25427).
//!
//! Oracles: the batchprocessor's `send_batch_max_size` defaults
//! to 0, which disables the cap — batches are then bounded only
//! by `send_batch_size` triggers and timeout flushes of whatever
//! accumulated, and a max size below `send_batch_size` can never
//! be honoured as configured. Placement matters too: batching
//! must run after `memory_limiter` (so the limiter sees raw
//! volume and can refuse load before batches form) — a pipeline
//! with no memory_limiter, or with batch first, defeats it.
//! Finally, `otelcol_processor_batch_metadata_cardinality`
//! is the only signal that metadata keys are exploding batch
//! cardinality; without an alert on it the explosion is silent.

/// One Collector pipeline, reduced to the policy fields.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BatchPipeline {
    pub name: String,
    /// `send_batch_size` of the batchprocessor.
    pub send_batch_size: u32,
    /// `send_batch_max_size`; 0 is the unset default (no cap).
    pub send_batch_max_size: u32,
    /// Processor names in pipeline order.
    pub processors_in_order: Vec<String>,
    /// Whether an alert watches
    /// `otelcol_processor_batch_metadata_cardinality`.
    pub metadata_cardinality_alert: bool,
}

/// The policy rules, one per acceptance criterion.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OtelBatchRule {
    /// `send_batch_max_size` is 0 / unset; the cap is disabled.
    MaxSizeNotSet,
    /// `send_batch_max_size` is below `send_batch_size`.
    MaxSizeBelowBatchSize,
    /// No `memory_limiter` runs before the batchprocessor.
    MemoryLimiterNotBeforeBatch,
    /// No alert on the batch metadata-cardinality metric.
    MissingMetadataCardinalityAlert,
}

/// One policy violation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OtelBatchFinding {
    pub rule: OtelBatchRule,
    pub detail: String,
}

/// Lint one pipeline.
#[must_use]
pub fn lint_batch_pipeline(p: &BatchPipeline) -> Vec<OtelBatchFinding> {
    let mut out = Vec::new();
    if p.send_batch_max_size == 0 {
        out.push(OtelBatchFinding {
            rule: OtelBatchRule::MaxSizeNotSet,
            detail: format!(
                "{}: send_batch_max_size is 0/unset; the batch size cap is disabled",
                p.name
            ),
        });
    } else if p.send_batch_max_size < p.send_batch_size {
        out.push(OtelBatchFinding {
            rule: OtelBatchRule::MaxSizeBelowBatchSize,
            detail: format!(
                "{}: send_batch_max_size {} is below send_batch_size {}",
                p.name, p.send_batch_max_size, p.send_batch_size
            ),
        });
    }
    let batch_at = p.processors_in_order.iter().position(|x| x == "batch");
    let limiter_at = p
        .processors_in_order
        .iter()
        .position(|x| x == "memory_limiter");
    let limiter_before_batch = matches!((limiter_at, batch_at), (Some(l), Some(b)) if l < b);
    if batch_at.is_some() && !limiter_before_batch {
        out.push(OtelBatchFinding {
            rule: OtelBatchRule::MemoryLimiterNotBeforeBatch,
            detail: format!(
                "{}: memory_limiter does not run before batch; load is batched before it can be refused",
                p.name
            ),
        });
    }
    if !p.metadata_cardinality_alert {
        out.push(OtelBatchFinding {
            rule: OtelBatchRule::MissingMetadataCardinalityAlert,
            detail: format!(
                "{}: no alert on otelcol_processor_batch_metadata_cardinality; metadata-key cardinality explosions are silent",
                p.name
            ),
        });
    }
    out
}

/// Lint a pipeline set.
#[must_use]
pub fn lint_batch_pipelines(ps: &[BatchPipeline]) -> Vec<OtelBatchFinding> {
    ps.iter().flat_map(lint_batch_pipeline).collect()
}
