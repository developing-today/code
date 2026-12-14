//! Shutdown and burst tests for the BatchSpanProcessor model
//! (issue #24902). Oracles: OpenTelemetry Trace SDK spec —
//! ForceFlush and Shutdown each export all buffered spans before
//! returning; a full queue drops spans and the drops are counted,
//! never silent; maxExportBatchSize <= maxQueueSize; the SDK
//! defaults (2048/512) give a 4:1 queue-to-batch ratio.

use idp_provider::otel_batch::*;

fn small_config() -> BatchConfig {
    BatchConfig {
        max_queue_size: 16,
        max_export_batch_size: 4,
    }
}

#[test]
fn force_flush_exports_everything_buffered() {
    let mut p = BatchProcessor::new(small_config()).unwrap();
    for id in 0..13 {
        p.on_end(id);
    }
    assert_eq!(p.queued(), 13);
    p.force_flush();
    assert_eq!(p.queued(), 0);
    assert_eq!(p.exporter.exported, (0..13).collect::<Vec<u64>>());
    // 13 spans at batch size 4 => 4 export calls (4+4+4+1).
    assert_eq!(p.exporter.export_calls, 4);
    assert_eq!(p.dropped, 0);
}

#[test]
fn shutdown_flushes_then_refuses_new_spans() {
    let mut p = BatchProcessor::new(small_config()).unwrap();
    for id in 0..6 {
        p.on_end(id);
    }
    p.shutdown();
    assert!(p.is_shutdown());
    assert_eq!(p.exporter.exported, (0..6).collect::<Vec<u64>>());
    assert_eq!(p.queued(), 0);
    // Spans ended after shutdown are refused and counted apart
    // from queue-pressure drops.
    p.on_end(99);
    assert_eq!(p.refused_after_shutdown, 1);
    assert_eq!(p.dropped, 0);
    assert_eq!(p.exporter.exported.len(), 6);
    // Shutdown is idempotent.
    p.shutdown();
    assert_eq!(p.exporter.exported.len(), 6);
}

#[test]
fn burst_drops_are_counted_never_silent() {
    let mut p = BatchProcessor::new(small_config()).unwrap();
    // Exporter under a latency spike: no drain happens while the
    // burst arrives.
    p.exporter.latency_units_per_call = 50;
    for id in 0..20 {
        p.on_end(id);
    }
    // Queue holds 16; the remaining 4 are dropped — and counted.
    assert_eq!(p.queued(), 16);
    assert_eq!(p.dropped, 4);
    // When the spike clears, everything queued still flushes.
    p.force_flush();
    assert_eq!(p.exporter.exported.len(), 16);
    assert_eq!(p.exporter.export_calls, 4);
}

#[test]
fn documented_ratio_absorbs_a_four_batch_burst() {
    let cfg = BatchConfig::sdk_default();
    assert_eq!(cfg.buffered_batches(), 4);
    let mut p = BatchProcessor::new(cfg).unwrap();
    // A burst of exactly the queue capacity under exporter
    // latency: zero drops at the documented 4:1 ratio.
    for id in 0..2048u64 {
        p.on_end(id);
    }
    assert_eq!(p.dropped, 0);
    p.shutdown();
    assert_eq!(p.exporter.exported.len(), 2048);
    assert_eq!(p.exporter.export_calls, 4);
}

#[test]
fn invalid_configs_are_rejected() {
    assert!(
        BatchProcessor::new(BatchConfig {
            max_queue_size: 0,
            max_export_batch_size: 1,
        })
        .is_err()
    );
    assert!(
        BatchProcessor::new(BatchConfig {
            max_queue_size: 8,
            max_export_batch_size: 0,
        })
        .is_err()
    );
    // maxExportBatchSize must not exceed maxQueueSize (OTel spec).
    assert!(
        BatchProcessor::new(BatchConfig {
            max_queue_size: 4,
            max_export_batch_size: 8,
        })
        .is_err()
    );
}

#[test]
fn batches_never_exceed_max_export_batch_size() {
    let mut p = BatchProcessor::new(small_config()).unwrap();
    for id in 0..16 {
        p.on_end(id);
    }
    assert_eq!(p.export_next_batch(), 4);
    assert_eq!(p.export_next_batch(), 4);
    assert_eq!(p.queued(), 8);
    p.force_flush();
    assert_eq!(p.exporter.export_calls, 4);
    assert_eq!(p.exporter.exported.len(), 16);
}
