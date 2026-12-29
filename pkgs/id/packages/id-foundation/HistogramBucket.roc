## Pure deterministic linear histogram bucket index and range arithmetic portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Maps unsigned samples to `0..bucket_count-1` with a dedicated overflow bucket at `bucket_count` so telemetry histograms match across targets.
HistogramBucket := {}.{
    Config : {
        base : U64,
        width : U64,
        bucket_count : U64,
    }

    ## Create a linear histogram configuration with `width > 0` and `bucket_count > 0`.
    init : U64, U64, U64 -> Try(Config, [InvalidConfig])
    init = |base, width, bucket_count| {
        if width == 0 or bucket_count == 0 {
            Err(InvalidConfig)
        } else {
            Ok({
                base: base,
                width: width,
                bucket_count: bucket_count,
            })
        }
    }

    ## Index of the catch-all overflow bucket (`bucket_count`).
    overflow_bucket : Config -> U64
    overflow_bucket = |config| config.bucket_count

    ## Bucket index for `value` (`0` when below `base`, `bucket_count` when at or above `base + width * bucket_count`).
    bucket_for : Config, U64 -> U64
    bucket_for = |config, value| {
        if value < config.base {
            0
        } else {
            idx = (value - config.base) // config.width
            if idx >= config.bucket_count { config.bucket_count } else { idx }
        }
    }

    ## True when `value` falls into the overflow bucket.
    is_overflow : Config, U64 -> Bool
    is_overflow = |config, value| bucket_for(config, value) >= config.bucket_count

    ## Inclusive lower bound for `bucket` (`0..bucket_count-1`), or `Err(OutOfRange)`.
    bucket_start : Config, U64 -> Try(U64, [OutOfRange])
    bucket_start = |config, bucket| {
        if bucket >= config.bucket_count {
            Err(OutOfRange)
        } else {
            Ok(config.base + (bucket * config.width))
        }
    }

    ## Exclusive upper bound for `bucket` (`0..bucket_count-1`), or `Err(OutOfRange)`.
    bucket_end : Config, U64 -> Try(U64, [OutOfRange])
    bucket_end = |config, bucket| {
        if bucket >= config.bucket_count {
            Err(OutOfRange)
        } else {
            Ok(config.base + ((bucket + 1) * config.width))
        }
    }
}

expect HistogramBucket.init(0, 0, 4) == Err(InvalidConfig)
expect HistogramBucket.init(0, 10, 0) == Err(InvalidConfig)
expect {
    match HistogramBucket.init(100, 50, 4) {
        Ok(cfg) => {
            HistogramBucket.overflow_bucket(cfg) == 4
                and HistogramBucket.bucket_for(cfg, 80) == 0
                and HistogramBucket.bucket_for(cfg, 100) == 0
                and HistogramBucket.bucket_for(cfg, 149) == 0
                and HistogramBucket.bucket_for(cfg, 150) == 1
                and HistogramBucket.bucket_for(cfg, 299) == 3
                and HistogramBucket.bucket_for(cfg, 300) == 4
                and HistogramBucket.is_overflow(cfg, 299) == Bool.False
                and HistogramBucket.is_overflow(cfg, 300) == Bool.True
                and HistogramBucket.bucket_start(cfg, 2) == Ok(200)
                and HistogramBucket.bucket_end(cfg, 2) == Ok(250)
                and HistogramBucket.bucket_start(cfg, 4) == Err(OutOfRange)
                and HistogramBucket.bucket_end(cfg, 4) == Err(OutOfRange)
        }
        Err(_) => Bool.False
    }
}
