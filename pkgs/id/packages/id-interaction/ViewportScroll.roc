## Pure deterministic 1D viewport scroll-offset and minimal reveal arithmetic portable across CLI, desktop, web, and Android Roc UI hosts.
## Keeps scroll offsets strictly clamped to `[0, max_offset]` without underflow across deltas, item reveals, and viewport resizes.
ViewportScroll := {}.{
    State : {
        content_size : U64,
        viewport_size : U64,
        offset : U64,
    }

    ## Maximum valid scroll offset (`content_size - viewport_size`, or `0` when content fits in viewport).
    max_offset : State -> U64
    max_offset = |state| {
        if state.content_size > state.viewport_size {
            state.content_size - state.viewport_size
        } else {
            0
        }
    }

    ## Clamp `raw_offset` into `[0, max_offset]`.
    clamp_offset : U64, U64, U64 -> U64
    clamp_offset = |content_size, viewport_size, raw_offset| {
        limit = if content_size > viewport_size { content_size - viewport_size } else { 0 }
        if raw_offset > limit { limit } else { raw_offset }
    }

    ## Construct a clamped viewport scroll state.
    init : U64, U64, U64 -> State
    init = |content_size, viewport_size, raw_offset| {
        content_size: content_size,
        viewport_size: viewport_size,
        offset: clamp_offset(content_size, viewport_size, raw_offset),
    }

    ## Current clamped scroll offset.
    offset : State -> U64
    offset = |state| state.offset

    ## True when scrolled to the leading edge (`offset == 0`).
    is_at_start : State -> Bool
    is_at_start = |state| state.offset == 0

    ## True when scrolled to the trailing edge (`offset >= max_offset`).
    is_at_end : State -> Bool
    is_at_end = |state| state.offset >= max_offset(state)

    ## Scroll forward (`forward == Bool.True`) or backward (`forward == Bool.False`) by `delta`, clamping to `[0, max_offset]`.
    scroll_by : State, U64, Bool -> State
    scroll_by = |state, delta, forward| {
        raw =
            if forward {
                state.offset + delta
            } else if delta >= state.offset {
                0
            } else {
                state.offset - delta
            }
        init(state.content_size, state.viewport_size, raw)
    }

    ## Minimal scroll adjustment to bring `[item_start, item_start + item_len)` into view.
    reveal_range : State, U64, U64 -> State
    reveal_range = |state, item_start, item_len| {
        item_end = item_start + item_len
        view_end = state.offset + state.viewport_size
        target =
            if item_start < state.offset {
                item_start
            } else if item_end > view_end {
                if item_end > state.viewport_size {
                    item_end - state.viewport_size
                } else {
                    0
                }
            } else {
                state.offset
            }
        init(state.content_size, state.viewport_size, target)
    }

    ## Update content and viewport sizes while keeping `offset` clamped to the new bounds.
    resize : State, U64, U64 -> State
    resize = |state, new_content_size, new_viewport_size| {
        init(new_content_size, new_viewport_size, state.offset)
    }
}

expect {
    small = ViewportScroll.init(80, 100, 50)
    ViewportScroll.max_offset(small) == 0
        and ViewportScroll.offset(small) == 0
        and ViewportScroll.is_at_start(small) == Bool.True
        and ViewportScroll.is_at_end(small) == Bool.True
}
expect {
    s0 = ViewportScroll.init(500, 100, 50)
    s1 = ViewportScroll.scroll_by(s0, 400, Bool.True)
    s2 = ViewportScroll.scroll_by(s1, 999, Bool.False)
    s3 = ViewportScroll.reveal_range(s2, 220, 30)
    s4 = ViewportScroll.reveal_range(s3, 180, 20)
    s5 = ViewportScroll.reveal_range(s3, 40, 20)
    s6 = ViewportScroll.resize(s1, 250, 100)
    ViewportScroll.max_offset(s0) == 400
        and ViewportScroll.offset(s1) == 400
        and ViewportScroll.is_at_end(s1) == Bool.True
        and ViewportScroll.offset(s2) == 0
        and ViewportScroll.is_at_start(s2) == Bool.True
        and ViewportScroll.offset(s3) == 150
        and ViewportScroll.offset(s4) == 150
        and ViewportScroll.offset(s5) == 40
        and ViewportScroll.offset(s6) == 150
}
