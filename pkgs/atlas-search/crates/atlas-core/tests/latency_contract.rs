#![allow(clippy::unwrap_used, clippy::expect_used)]

use atlas_core::latency::{
    LATENCY_REPORT_FORMAT, corpus_digest, partition_docs, percentile_micros,
    shard_manifest_digest, summarise,
};

#[test]
fn latency_percentiles_summary_and_deterministic_partitions() {
    assert_eq!(LATENCY_REPORT_FORMAT, "atlas-latency-report/v1");

    let samples = vec![100, 200, 300, 400, 500];
    assert!(percentile_micros(&samples, 50.0) >= 200.0);
    assert!(percentile_micros(&samples, 99.0) <= 500.0);

    let summary = summarise(&samples);
    assert_eq!(summary.count, 5);
    assert!(summary.p50_micros <= summary.p95_micros);
    assert!(summary.p95_micros <= summary.p99_micros);
    assert!((summary.max_micros - 500.0).abs() < f64::EPSILON);

    let universe: Vec<String> = (1..=6).map(|i| format!("doc-{i}")).collect();
    let part = partition_docs(&universe, 3);
    assert_eq!(part.len(), 3);
    let total: usize = part.iter().map(Vec::len).sum();
    assert_eq!(total, 6);

    let d1 = shard_manifest_digest(&part[0]);
    let d2 = shard_manifest_digest(&part[0]);
    assert_eq!(d1, d2);
    assert!(!d1.is_empty());

    let cd1 = corpus_digest(&part);
    let cd2 = corpus_digest(&part);
    assert_eq!(cd1, cd2);
}
