//! OpenTelemetry BatchSpanProcessor shutdown contract
//! (issue #24902). Oracles: OpenTelemetry SDK specification,
//! "Trace SDK" / BatchSpanProcessor — spans are queued up to
//! `maxQueueSize` (default 2048); when the queue is full, spans
//! are dropped (and the drop is observable, never silent). The
//! worker exports in batches of at most `maxExportBatchSize`
//! (default 512, and it MUST be less than or equal to
//! maxQueueSize). `ForceFlush` exports all currently buffered
//! spans before returning; `Shutdown` flushes everything buffered
//! and then stops the processor — spans ended after Shutdown are
//! not accepted. The documented tuning ratio
//! maxQueueSize:maxExportBatchSize = 4:1 (2048:512) is what keeps
//! a burst absorbable: the queue holds four full batches, so a
//! latency spike at the exporter drains as a bounded number of
//! exports instead of overflowing into drops.
//!
//! This module is the executable form of those rules: a
//! deterministic, transport-free model of the processor with a
//! recording exporter whose latency is simulated in export-call
//! units. No threads, no timers — tests drive exports explicitly
//! so flush/shutdown/burst behaviour is exact.

/// Configuration for the batch processor model.
#[derive(Debug, Clone, Copy)]
pub struct BatchConfig {
    pub max_queue_size: usize,
    pub max_export_batch_size: usize,
}

impl BatchConfig {
    /// OpenTelemetry SDK defaults: queue 2048, batch 512 (4:1).
    pub fn sdk_default() -> Self {
        BatchConfig {
            max_queue_size: 2048,
            max_export_batch_size: 512,
        }
    }

    /// The spec invariant: maxExportBatchSize <= maxQueueSize and
    /// both non-zero. An invalid configuration is rejected at
    /// construction, never discovered mid-burst.
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.max_queue_size == 0 {
            return Err("maxQueueSize must be positive");
        }
        if self.max_export_batch_size == 0 {
            return Err("maxExportBatchSize must be positive");
        }
        if self.max_export_batch_size > self.max_queue_size {
            return Err("maxExportBatchSize must be <= maxQueueSize");
        }
        Ok(())
    }

    /// Queue depth measured in whole export batches: how many
    /// full batches a burst can buffer before drops begin. The
    /// documented 4:1 ratio yields 4.
    pub fn buffered_batches(&self) -> usize {
        self.max_queue_size / self.max_export_batch_size.max(1)
    }
}

/// A recording exporter with simulated latency: each export call
/// "takes" `latency_units` of model time, during which the
/// processor cannot drain — the condition that turns bursts into
/// drops when the queue is undersized.
#[derive(Debug, Default)]
pub struct RecordingExporter {
    pub exported: Vec<u64>,
    pub export_calls: usize,
    pub latency_units_per_call: u64,
    pub elapsed_units: u64,
}

impl RecordingExporter {
    fn export(&mut self, batch: &[u64]) {
        self.exported.extend_from_slice(batch);
        self.export_calls += 1;
        self.elapsed_units += self.latency_units_per_call;
    }
}

/// The processor model: a bounded span queue plus lifecycle state.
#[derive(Debug)]
pub struct BatchProcessor {
    config: BatchConfig,
    queue: Vec<u64>,
    pub exporter: RecordingExporter,
    /// Spans refused because the queue was full. Drops are counted
    /// here — the spec contract is that they are never silent.
    pub dropped: usize,
    /// Spans ended after shutdown: refused, and counted apart so
    /// a lifecycle bug is distinguishable from queue pressure.
    pub refused_after_shutdown: usize,
    shutdown: bool,
}

impl BatchProcessor {
    pub fn new(config: BatchConfig) -> Result<Self, &'static str> {
        config.validate()?;
        Ok(BatchProcessor {
            config,
            queue: Vec::new(),
            exporter: RecordingExporter::default(),
            dropped: 0,
            refused_after_shutdown: 0,
            shutdown: false,
        })
    }

    /// A span ends: enqueue it, or drop it (counted) when the
    /// queue is at maxQueueSize. After shutdown, spans are refused
    /// (counted separately) and never queued.
    pub fn on_end(&mut self, span_id: u64) {
        if self.shutdown {
            self.refused_after_shutdown += 1;
            return;
        }
        if self.queue.len() >= self.config.max_queue_size {
            self.dropped += 1;
            return;
        }
        self.queue.push(span_id);
    }

    /// One worker drain: export a single batch of at most
    /// maxExportBatchSize spans. Returns the batch size.
    pub fn export_next_batch(&mut self) -> usize {
        let n = self.config.max_export_batch_size.min(self.queue.len());
        if n == 0 {
            return 0;
        }
        let batch: Vec<u64> = self.queue.drain(..n).collect();
        self.exporter.export(&batch);
        n
    }

    /// ForceFlush: export every buffered span, in batches, before
    /// returning. After it returns the queue is empty and every
    /// accepted span has reached the exporter.
    pub fn force_flush(&mut self) {
        while !self.queue.is_empty() {
            self.export_next_batch();
        }
    }

    /// Shutdown: flush everything buffered (exactly like
    /// ForceFlush), then stop accepting spans. Idempotent.
    pub fn shutdown(&mut self) {
        self.force_flush();
        self.shutdown = true;
    }

    pub fn queued(&self) -> usize {
        self.queue.len()
    }

    pub fn is_shutdown(&self) -> bool {
        self.shutdown
    }
}
