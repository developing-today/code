## Pure deterministic directional swipe gesture classifier portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Classifies `(start_x, start_y) -> (end_x, end_y)` transitions into `Left`, `Right`, `Up`, `Down`, or `None` using `min_distance` and off-axis `max_drift`.
SwipeGesture := {}.{
    Config : {
        min_distance : U64,
        max_drift : U64,
    }

    Direction : [None, Left, Right, Up, Down]

    ## Create a swipe classifier configuration with `min_distance > 0`.
    init : U64, U64 -> Try(Config, [InvalidConfig])
    init = |min_distance, max_drift| {
        if min_distance == 0 {
            Err(InvalidConfig)
        } else {
            Ok({
                min_distance: min_distance,
                max_drift: max_drift,
            })
        }
    }

    ## Unsigned absolute difference between two coordinates.
    abs_diff : U64, U64 -> U64
    abs_diff = |a, b| if a >= b { a - b } else { b - a }

    ## Classify a gesture from `(start_x, start_y)` to `(end_x, end_y)`.
    classify : Config, U64, U64, U64, U64 -> Direction
    classify = |cfg, start_x, start_y, end_x, end_y| {
        dx = abs_diff(start_x, end_x)
        dy = abs_diff(start_y, end_y)
        if dx >= cfg.min_distance and dy <= cfg.max_drift and dx >= dy {
            if end_x >= start_x { Right } else { Left }
        } else if dy >= cfg.min_distance and dx <= cfg.max_drift and dy > dx {
            if end_y >= start_y { Down } else { Up }
        } else {
            None
        }
    }

    ## True when the classified direction is `Left` or `Right`.
    is_horizontal : Direction -> Bool
    is_horizontal = |dir| {
        match dir {
            Left => Bool.True
            Right => Bool.True
            _ => Bool.False
        }
    }

    ## True when the classified direction is `Up` or `Down`.
    is_vertical : Direction -> Bool
    is_vertical = |dir| {
        match dir {
            Up => Bool.True
            Down => Bool.True
            _ => Bool.False
        }
    }
}

expect SwipeGesture.init(0, 20) == Err(InvalidConfig)
expect {
    match SwipeGesture.init(40, 15) {
        Ok(cfg) => {
            r = SwipeGesture.classify(cfg, 100, 100, 160, 110)
            l = SwipeGesture.classify(cfg, 100, 100, 50, 95)
            d = SwipeGesture.classify(cfg, 100, 100, 105, 160)
            u = SwipeGesture.classify(cfg, 100, 100, 90, 40)
            short = SwipeGesture.classify(cfg, 100, 100, 120, 100)
            diagonal = SwipeGesture.classify(cfg, 100, 100, 160, 140)
            r == Right
                and l == Left
                and d == Down
                and u == Up
                and short == None
                and diagonal == None
                and SwipeGesture.is_horizontal(r) == Bool.True
                and SwipeGesture.is_horizontal(d) == Bool.False
                and SwipeGesture.is_vertical(u) == Bool.True
                and SwipeGesture.is_vertical(None) == Bool.False
        }
        Err(_) => Bool.False
    }
}
