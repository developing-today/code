## Pure deterministic tumbling/sliding window bucketing portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Maps monotonic `U64` timestamps or counters onto aligned window buckets with explicit origin, width, and step size.
WindowStep := {}.{
    Config : {
        origin : U64,
        width : U64,
        step : U64,
    }

    ## Create a window step configuration (`width > 0`, `step > 0`, `step <= width`).
    init : U64, U64, U64 -> Try(Config, [InvalidConfig])
    init = |origin, width, step| {
        if width == 0 or step == 0 or step > width {
            Err(InvalidConfig)
        } else {
            Ok({
                origin: origin,
                width: width,
                step: step,
            })
        }
    }

    ## True when the window is strictly tumbling (`step == width`, no overlap).
    is_tumbling : Config -> Bool
    is_tumbling = |cfg| cfg.step == cfg.width

    ## Bucket index containing `point` relative to `origin` (points before `origin` clamp to 0).
    bucket_index : Config, U64 -> U64
    bucket_index = |cfg, point| {
        if point <= cfg.origin {
            0
        } else {
            (point - cfg.origin) // cfg.step
        }
    }

    ## Inclusive start of bucket `index`.
    bucket_start : Config, U64 -> U64
    bucket_start = |cfg, index| cfg.origin + (index * cfg.step)

    ## Exclusive end of bucket `index`.
    bucket_end : Config, U64 -> U64
    bucket_end = |cfg, index| bucket_start(cfg, index) + cfg.width

    ## True when `point` falls inside `[bucket_start(index), bucket_end(index))`.
    contains_in_bucket : Config, U64, U64 -> Bool
    contains_in_bucket = |cfg, index, point| {
        start = bucket_start(cfg, index)
        end = start + cfg.width
        point >= start and point < end
    }

    ## True when two points map to the same primary bucket index.
    is_same_bucket : Config, U64, U64 -> Bool
    is_same_bucket = |cfg, a, b| bucket_index(cfg, a) == bucket_index(cfg, b)
}

expect WindowStep.init(0, 0, 10) == Err(InvalidConfig)
expect WindowStep.init(0, 10, 0) == Err(InvalidConfig)
expect WindowStep.init(0, 10, 20) == Err(InvalidConfig)
expect {
    match WindowStep.init(100, 60, 30) {
        Ok(cfg) => {
            WindowStep.is_tumbling(cfg) == Bool.False
                and WindowStep.bucket_index(cfg, 50) == 0
                and WindowStep.bucket_index(cfg, 100) == 0
                and WindowStep.bucket_index(cfg, 129) == 0
                and WindowStep.bucket_index(cfg, 130) == 1
                and WindowStep.bucket_start(cfg, 1) == 130
                and WindowStep.bucket_end(cfg, 1) == 190
                and WindowStep.contains_in_bucket(cfg, 1, 130) == Bool.True
                and WindowStep.contains_in_bucket(cfg, 1, 189) == Bool.True
                and WindowStep.contains_in_bucket(cfg, 1, 190) == Bool.False
                and WindowStep.is_same_bucket(cfg, 130, 159) == Bool.True
                and WindowStep.is_same_bucket(cfg, 130, 160) == Bool.False
        }
        Err(_) => Bool.False
    }
}
expect {
    match WindowStep.init(0, 50, 50) {
        Ok(cfg) => WindowStep.is_tumbling(cfg) == Bool.True and WindowStep.bucket_end(cfg, 2) == 150
        Err(_) => Bool.False
    }
}
