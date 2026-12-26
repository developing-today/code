## Pure deterministic resizable split-pane layout state portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Tracks split proportions in basis points (`0..=10_000`), enforces min/max drag bounds, and computes exact primary/secondary pixel widths.
SplitPane := {}.{
    State : {
        ratio_bps : U64,
        min_bps : U64,
        max_bps : U64,
        collapsed : Bool,
    }

    ## Clamp `value` into `[lo, hi]`.
    clamp_u64 : U64, U64, U64 -> U64
    clamp_u64 = |value, lo, hi| {
        if value < lo {
            lo
        } else if value > hi {
            hi
        } else {
            value
        }
    }

    ## Create a split pane with `min_bps <= max_bps <= 10_000`, clamping `initial_bps` into `[min_bps, max_bps]`.
    init : U64, U64, U64 -> Try(State, [InvalidBounds])
    init = |initial_bps, min_bps, max_bps| {
        if max_bps > 10_000 {
            Err(InvalidBounds)
        } else if min_bps > max_bps {
            Err(InvalidBounds)
        } else {
            clamped = clamp_u64(initial_bps, min_bps, max_bps)
            Ok({ ratio_bps: clamped, min_bps: min_bps, max_bps: max_bps, collapsed: Bool.False })
        }
    }

    ## Set the split ratio (clamped to `[min_bps, max_bps]`) and expand if currently collapsed.
    set_ratio : State, U64 -> State
    set_ratio = |state, target_bps| {
        clamped = clamp_u64(target_bps, state.min_bps, state.max_bps)
        { ratio_bps: clamped, min_bps: state.min_bps, max_bps: state.max_bps, collapsed: Bool.False }
    }

    ## Nudge the split ratio upward by `delta_bps`, clamped to `max_bps`.
    grow : State, U64 -> State
    grow = |state, delta_bps| set_ratio(state, state.ratio_bps + delta_bps)

    ## Nudge the split ratio downward by `delta_bps`, clamped to `min_bps` without underflow.
    shrink : State, U64 -> State
    shrink = |state, delta_bps| {
        next = if delta_bps >= state.ratio_bps { 0 } else { state.ratio_bps - delta_bps }
        set_ratio(state, next)
    }

    ## Toggle collapsed state while preserving the stored `ratio_bps` for restore.
    toggle_collapsed : State -> State
    toggle_collapsed = |state| {
        next_collapsed = if state.collapsed == Bool.True { Bool.False } else { Bool.True }
        { ratio_bps: state.ratio_bps, min_bps: state.min_bps, max_bps: state.max_bps, collapsed: next_collapsed }
    }

    ## Effective primary ratio in basis points (`0` when collapsed).
    effective_ratio_bps : State -> U64
    effective_ratio_bps = |state| {
        if state.collapsed == Bool.True { 0 } else { state.ratio_bps }
    }

    ## Primary pane size in pixels/cells for `total_px` minus `divider_px`.
    primary_px : State, U64, U64 -> U64
    primary_px = |state, total_px, divider_px| {
        usable = if divider_px >= total_px { 0 } else { total_px - divider_px }
        (usable * effective_ratio_bps(state)) // 10_000
    }

    ## Secondary pane size in pixels/cells (remainder after primary and divider).
    secondary_px : State, U64, U64 -> U64
    secondary_px = |state, total_px, divider_px| {
        usable = if divider_px >= total_px { 0 } else { total_px - divider_px }
        p = primary_px(state, total_px, divider_px)
        if p >= usable { 0 } else { usable - p }
    }
}

expect SplitPane.init(5_000, 6_000, 4_000) == Err(InvalidBounds)
expect SplitPane.init(5_000, 2_000, 10_001) == Err(InvalidBounds)
expect SplitPane.init(1_000, 2_000, 8_000) == Ok({ ratio_bps: 2_000, min_bps: 2_000, max_bps: 8_000, collapsed: Bool.False })
expect SplitPane.grow({ ratio_bps: 7_500, min_bps: 2_000, max_bps: 8_000, collapsed: Bool.False }, 1_000) == { ratio_bps: 8_000, min_bps: 2_000, max_bps: 8_000, collapsed: Bool.False }
expect SplitPane.shrink({ ratio_bps: 2_500, min_bps: 2_000, max_bps: 8_000, collapsed: Bool.False }, 5_000) == { ratio_bps: 2_000, min_bps: 2_000, max_bps: 8_000, collapsed: Bool.False }
expect SplitPane.toggle_collapsed({ ratio_bps: 4_000, min_bps: 2_000, max_bps: 8_000, collapsed: Bool.False }) == { ratio_bps: 4_000, min_bps: 2_000, max_bps: 8_000, collapsed: Bool.True }
expect SplitPane.primary_px({ ratio_bps: 4_000, min_bps: 2_000, max_bps: 8_000, collapsed: Bool.False }, 1_004, 4) == 400
expect SplitPane.secondary_px({ ratio_bps: 4_000, min_bps: 2_000, max_bps: 8_000, collapsed: Bool.False }, 1_004, 4) == 600
expect SplitPane.primary_px({ ratio_bps: 4_000, min_bps: 2_000, max_bps: 8_000, collapsed: Bool.True }, 1_004, 4) == 0
expect SplitPane.secondary_px({ ratio_bps: 4_000, min_bps: 2_000, max_bps: 8_000, collapsed: Bool.True }, 1_004, 4) == 1_000
