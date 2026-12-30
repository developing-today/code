//! Latency histogram arithmetic and formatting for the profile lines.

/// Merge per-world latency histograms into one. All snapshots share the
/// actor metrics' bucket bounds, so bucket counts, totals, and sums add
/// directly; percentiles read back off the merged buckets are bucket
/// upper bounds (the same approximation `HistogramSnapshot::p95_us`
/// documents), while means from `sum_us / count` are exact.
pub fn merge_histograms(
    snapshots: &[id::world::HistogramSnapshot],
) -> id::world::HistogramSnapshot {
    let mut merged = id::world::HistogramSnapshot {
        bucket_bounds_us: snapshots
            .first()
            .map(|snapshot| snapshot.bucket_bounds_us.clone())
            .unwrap_or_default(),
        ..Default::default()
    };
    for snapshot in snapshots {
        merged.count += snapshot.count;
        merged.sum_us += snapshot.sum_us;
        if merged.buckets.len() < snapshot.buckets.len() {
            merged.buckets.resize(snapshot.buckets.len(), 0);
        }
        for (index, bucket) in snapshot.buckets.iter().enumerate() {
            merged.buckets[index] += bucket;
        }
    }
    merged
}

/// Per-phase difference of two cumulative latency histograms taken from
/// the same world's metrics: the observations recorded between the two
/// snapshots. Bucket counts, totals, and sums subtract directly because
/// both snapshots share the actor metrics' bucket bounds.
pub fn delta_histogram(
    after: &id::world::HistogramSnapshot,
    before: &id::world::HistogramSnapshot,
) -> id::world::HistogramSnapshot {
    let mut delta = id::world::HistogramSnapshot {
        bucket_bounds_us: after.bucket_bounds_us.clone(),
        ..Default::default()
    };
    delta.count = after.count.saturating_sub(before.count);
    delta.sum_us = after.sum_us.saturating_sub(before.sum_us);
    delta.buckets = after
        .buckets
        .iter()
        .enumerate()
        .map(|(index, bucket)| {
            bucket.saturating_sub(before.buckets.get(index).copied().unwrap_or(0))
        })
        .collect();
    delta
}

/// Approximate percentile in microseconds from a bucketed histogram:
/// the upper bound of the first bucket holding the percentile
/// observation; the overflow bucket reports `u64::MAX`.
fn histogram_percentile_us(histogram: &id::world::HistogramSnapshot, fraction: f64) -> u64 {
    if histogram.count == 0 {
        return 0;
    }
    let target = (histogram.count as f64 * fraction).ceil() as u64;
    let mut cumulative = 0_u64;
    for (index, bucket) in histogram.buckets.iter().enumerate() {
        cumulative += bucket;
        if cumulative >= target {
            return histogram
                .bucket_bounds_us
                .get(index)
                .copied()
                .unwrap_or(u64::MAX);
        }
    }
    u64::MAX
}

/// Format one histogram percentile for a profile line. A percentile
/// landing in the overflow bucket comes back as `u64::MAX` - a
/// saturation sentinel, not a measurement - so print the word
/// `saturated` instead of the raw constant (#15094).
pub fn histogram_percentile_field(
    histogram: &id::world::HistogramSnapshot,
    fraction: f64,
) -> String {
    match histogram_percentile_us(histogram, fraction) {
        u64::MAX => "saturated".to_string(),
        value => value.to_string(),
    }
}

pub fn histogram_mean_us(histogram: &id::world::HistogramSnapshot) -> u64 {
    histogram.sum_us.checked_div(histogram.count).unwrap_or(0)
}
