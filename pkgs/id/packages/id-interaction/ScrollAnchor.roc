## Pure deterministic scroll viewport and item-reveal anchor calculator portable across CLI, desktop, web, and Android Roc hosts.
## Uses integer pixel/row units and basis points (`0..10_000`) for cross-platform parity.
ScrollAnchor := {}.{
    State : {
        viewport : U64,
        content : U64,
        offset : U64,
    }

    ## Create a scroll anchor with `viewport > 0`, clamping initial `offset` to `max_offset`.
    init : U64, U64, U64 -> Try(State, [InvalidViewport])
    init = |viewport, content, offset| {
        if viewport == 0 {
            Err(InvalidViewport)
        } else {
            max_off = if content > viewport { content - viewport } else { 0 }
            clamped = if offset > max_off { max_off } else { offset }
            Ok({ viewport: viewport, content: content, offset: clamped })
        }
    }

    ## Maximum valid scroll offset (`0` when content fits in viewport).
    max_offset : State -> U64
    max_offset = |state| {
        if state.content > state.viewport { state.content - state.viewport } else { 0 }
    }

    ## Move to `target` offset, clamped to `[0, max_offset]`.
    scroll_to : State, U64 -> State
    scroll_to = |state, target| {
        max_off = max_offset(state)
        clamped = if target > max_off { max_off } else { target }
        { viewport: state.viewport, content: state.content, offset: clamped }
    }

    ## Scroll down by `delta` units (clamped to `max_offset`).
    scroll_down : State, U64 -> State
    scroll_down = |state, delta| scroll_to(state, state.offset + delta)

    ## Scroll up by `delta` units (saturating at `0`).
    scroll_up : State, U64 -> State
    scroll_up = |state, delta| {
        next = if delta >= state.offset { 0 } else { state.offset - delta }
        { viewport: state.viewport, content: state.content, offset: next }
    }

    ## True when scrolled to the top (`offset == 0`).
    is_at_top : State -> Bool
    is_at_top = |state| state.offset == 0

    ## True when scrolled to the bottom (`offset == max_offset`).
    is_at_bottom : State -> Bool
    is_at_bottom = |state| state.offset >= max_offset(state)

    ## True when within `threshold` units of the bottom (useful for chat/log auto-follow).
    is_near_bottom : State, U64 -> Bool
    is_near_bottom = |state, threshold| {
        max_off = max_offset(state)
        if max_off <= threshold { Bool.True } else { state.offset >= max_off - threshold }
    }

    ## Minimal scroll adjustment to bring `[item_start, item_start + item_size)` into view.
    reveal_item : State, U64, U64 -> State
    reveal_item = |state, item_start, item_size| {
        item_end = item_start + item_size
        view_end = state.offset + state.viewport
        if item_start < state.offset {
            scroll_to(state, item_start)
        } else if item_end > view_end {
            target = if item_end > state.viewport { item_end - state.viewport } else { 0 }
            scroll_to(state, target)
        } else {
            state
        }
    }

    ## Scroll progress in integer basis points (`0..10_000`; `10_000` when content fits without scrolling).
    progress_bps : State -> U64
    progress_bps = |state| {
        max_off = max_offset(state)
        if max_off == 0 {
            10_000
        } else {
            (state.offset * 10_000) // max_off
        }
    }
}

expect ScrollAnchor.init(0, 500, 0) == Err(InvalidViewport)
expect ScrollAnchor.init(100, 500, 999) == Ok({ viewport: 100, content: 500, offset: 400 })
expect ScrollAnchor.max_offset({ viewport: 100, content: 60, offset: 0 }) == 0
expect ScrollAnchor.progress_bps({ viewport: 100, content: 60, offset: 0 }) == 10_000
expect ScrollAnchor.progress_bps({ viewport: 100, content: 500, offset: 200 }) == 5_000
expect ScrollAnchor.is_at_top({ viewport: 100, content: 500, offset: 0 }) == Bool.True
expect ScrollAnchor.is_at_bottom({ viewport: 100, content: 500, offset: 400 }) == Bool.True
expect ScrollAnchor.is_near_bottom({ viewport: 100, content: 500, offset: 380 }, 20) == Bool.True
expect ScrollAnchor.is_near_bottom({ viewport: 100, content: 500, offset: 379 }, 20) == Bool.False
expect ScrollAnchor.scroll_down({ viewport: 100, content: 500, offset: 350 }, 100).offset == 400
expect ScrollAnchor.scroll_up({ viewport: 100, content: 500, offset: 30 }, 100).offset == 0
expect ScrollAnchor.reveal_item({ viewport: 100, content: 500, offset: 100 }, 120, 40).offset == 100
expect ScrollAnchor.reveal_item({ viewport: 100, content: 500, offset: 100 }, 220, 30).offset == 150
expect ScrollAnchor.reveal_item({ viewport: 100, content: 500, offset: 200 }, 40, 20).offset == 40
