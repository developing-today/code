## Pure deterministic 1D/2D magnetic snap-to-grid calculator portable across desktop, web, Android, and terminal Roc hosts.
## Computes nearest grid lines, snap thresholds, and snapped coordinates without floating-point rounding drift.
SnapGrid := {}.{
    Config : {
        cell_size : U64,
        threshold : U64,
    }

    AxisSnap : {
        snapped : U64,
        did_snap : Bool,
        cell_index : U64,
    }

    PointSnap : {
        x : U64,
        y : U64,
        snapped_x : Bool,
        snapped_y : Bool,
    }

    ## Create a snap grid with `cell_size > 0` and `threshold <= cell_size // 2`.
    init : U64, U64 -> Try(Config, [InvalidGrid])
    init = |cell_size, threshold| {
        if cell_size == 0 or threshold > (cell_size // 2) {
            Err(InvalidGrid)
        } else {
            Ok({ cell_size: cell_size, threshold: threshold })
        }
    }

    ## Starting coordinate for a given `cell_index`.
    cell_origin : Config, U64 -> U64
    cell_origin = |config, cell_index| cell_index * config.cell_size

    ## Nearest grid line to `value` (ties round up to the upper grid line).
    nearest_line : Config, U64 -> U64
    nearest_line = |config, value| {
        if config.cell_size == 0 {
            value
        } else {
            rem = value % config.cell_size
            lower = value - rem
            if rem * 2 >= config.cell_size {
                lower + config.cell_size
            } else {
                lower
            }
        }
    }

    ## Unsigned distance from `value` to its nearest grid line.
    distance_to_line : Config, U64 -> U64
    distance_to_line = |config, value| {
        line = nearest_line(config, value)
        if line >= value { line - value } else { value - line }
    }

    ## Snap a 1D coordinate if within `config.threshold` of a grid line.
    snap_axis : Config, U64 -> AxisSnap
    snap_axis = |config, value| {
        if config.cell_size == 0 {
            { snapped: value, did_snap: Bool.False, cell_index: 0 }
        } else {
            line = nearest_line(config, value)
            dist = if line >= value { line - value } else { value - line }
            if dist <= config.threshold {
                {
                    snapped: line,
                    did_snap: Bool.True,
                    cell_index: line // config.cell_size,
                }
            } else {
                {
                    snapped: value,
                    did_snap: Bool.False,
                    cell_index: value // config.cell_size,
                }
            }
        }
    }

    ## Independently snap a 2D point `(x, y)` against the same grid configuration.
    snap_point : Config, U64, U64 -> PointSnap
    snap_point = |config, x, y| {
        sx = snap_axis(config, x)
        sy = snap_axis(config, y)
        {
            x: sx.snapped,
            y: sy.snapped,
            snapped_x: sx.did_snap,
            snapped_y: sy.did_snap,
        }
    }
}

expect SnapGrid.init(0, 2) == Err(InvalidGrid)
expect SnapGrid.init(10, 6) == Err(InvalidGrid)
expect {
    match SnapGrid.init(16, 4) {
        Ok(cfg) => {
            s_low = SnapGrid.snap_axis(cfg, 19)
            s_mid = SnapGrid.snap_axis(cfg, 24)
            s_high = SnapGrid.snap_axis(cfg, 29)
            pt = SnapGrid.snap_point(cfg, 19, 24)
            SnapGrid.cell_origin(cfg, 3) == 48
                and SnapGrid.nearest_line(cfg, 19) == 16
                and SnapGrid.nearest_line(cfg, 24) == 32
                and SnapGrid.distance_to_line(cfg, 19) == 3
                and s_low.snapped == 16
                and s_low.did_snap == Bool.True
                and s_low.cell_index == 1
                and s_mid.snapped == 24
                and s_mid.did_snap == Bool.False
                and s_mid.cell_index == 1
                and s_high.snapped == 32
                and s_high.did_snap == Bool.True
                and s_high.cell_index == 2
                and pt.x == 16
                and pt.y == 24
                and pt.snapped_x == Bool.True
                and pt.snapped_y == Bool.False
        }
        Err(_) => Bool.False
    }
}
