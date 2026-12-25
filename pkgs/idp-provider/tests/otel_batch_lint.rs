use idp_provider::otel_batch_lint::{BatchPipeline, OtelBatchRule, lint_batch_pipeline};

fn p(name: &str, size: u32, max: u32, order: &[&str], alert: bool) -> BatchPipeline {
    BatchPipeline {
        name: name.into(),
        send_batch_size: size,
        send_batch_max_size: max,
        processors_in_order: order.iter().map(ToString::to_string).collect(),
        metadata_cardinality_alert: alert,
    }
}

#[test]
fn compliant_pipeline_passes() {
    assert!(
        lint_batch_pipeline(&p(
            "traces",
            8192,
            16384,
            &["memory_limiter", "batch"],
            true
        ))
        .is_empty()
    );
}

#[test]
fn zero_max_size_is_flagged() {
    let f = lint_batch_pipeline(&p("traces", 8192, 0, &["memory_limiter", "batch"], true));
    assert!(f.iter().any(|x| x.rule == OtelBatchRule::MaxSizeNotSet));
}

#[test]
fn max_below_size_is_flagged() {
    let f = lint_batch_pipeline(&p("traces", 8192, 4096, &["memory_limiter", "batch"], true));
    assert!(
        f.iter()
            .any(|x| x.rule == OtelBatchRule::MaxSizeBelowBatchSize)
    );
    assert!(
        lint_batch_pipeline(&p("traces", 8192, 8192, &["memory_limiter", "batch"], true))
            .is_empty()
    );
}

#[test]
fn batch_before_memory_limiter_is_flagged() {
    let f = lint_batch_pipeline(&p(
        "traces",
        8192,
        16384,
        &["batch", "memory_limiter"],
        true,
    ));
    assert!(
        f.iter()
            .any(|x| x.rule == OtelBatchRule::MemoryLimiterNotBeforeBatch)
    );
    let f = lint_batch_pipeline(&p("traces", 8192, 16384, &["batch"], true));
    assert!(
        f.iter()
            .any(|x| x.rule == OtelBatchRule::MemoryLimiterNotBeforeBatch)
    );
}

#[test]
fn missing_cardinality_alert_is_flagged() {
    let f = lint_batch_pipeline(&p(
        "traces",
        8192,
        16384,
        &["memory_limiter", "batch"],
        false,
    ));
    assert!(
        f.iter()
            .any(|x| x.rule == OtelBatchRule::MissingMetadataCardinalityAlert)
    );
}
