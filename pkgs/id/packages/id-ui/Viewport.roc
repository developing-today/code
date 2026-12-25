## Pure cross-platform responsive viewport breakpoints and scroll-window geometry for Android, desktop, web, and TUI Roc hosts.
## Uses Material/adaptive logical width breakpoints (`600`, `840`, `1200` dp/px) and saturating scroll math.
Viewport := {}.{
    ScrollWindow := {
        offset : U64,
        viewport_extent : U64,
        content_extent : U64,
    }.{}

    VisibleRange := {
        first_index : U64,
        last_exclusive : U64,
    }.{}

    ## Classify logical viewport width into adaptive breakpoints (`Compact < 600`, `Medium < 840`, `Expanded < 1200`, `Large >= 1200`).
    classify_width : U64 -> [Compact, Medium, Expanded, Large]
    classify_width = |width| {
        if width < 600 {
            Compact
        } else if width < 840 {
            Medium
        } else if width < 1200 {
            Expanded
        } else {
            Large
        }
    }

    ## Recommended responsive grid column count for a logical viewport width.
    columns_for_width : U64 -> U64
    columns_for_width = |width| {
        match classify_width(width) {
            Compact => 4
            Medium => 8
            Expanded => 12
            Large => 12
        }
    }

    ## Recommended logical gutter size (dp/px) for a viewport width.
    gutter_for_width : U64 -> U64
    gutter_for_width = |width| {
        match classify_width(width) {
            Compact => 12
            Medium => 16
            Expanded => 20
            Large => 24
        }
    }

    ## Maximum valid scroll offset for a viewport over `content_extent` (`0` when content fits without scrolling).
    max_scroll : U64, U64 -> U64
    max_scroll = |viewport_extent, content_extent| {
        if content_extent <= viewport_extent {
            0
        } else {
            content_extent - viewport_extent
        }
    }

    ## Clamp any proposed scroll offset into `0..max_scroll(viewport_extent, content_extent)`.
    clamp_scroll : U64, U64, U64 -> U64
    clamp_scroll = |offset, viewport_extent, content_extent| {
        limit = max_scroll(viewport_extent, content_extent)
        if offset > limit { limit } else { offset }
    }

    ## Scroll progress in basis points (`0..10_000`); returns `10_000` when content fits entirely within the viewport.
    scroll_progress_bps : ScrollWindow -> U64
    scroll_progress_bps = |win| {
        limit = max_scroll(win.viewport_extent, win.content_extent)
        if limit == 0 {
            10_000
        } else {
            clamped = clamp_scroll(win.offset, win.viewport_extent, win.content_extent)
            (clamped * 10_000) // limit
        }
    }

    ## Compute half-open `[first_index, last_exclusive)` visible item indices for uniform-height virtualized lists.
    ## Returns `{ first_index: 0, last_exclusive: 0 }` when `item_extent == 0`, `item_count == 0`, or `viewport_extent == 0`.
    visible_range : U64, U64, U64, U64 -> VisibleRange
    visible_range = |scroll_offset, viewport_extent, item_extent, item_count| {
        if item_extent == 0 || item_count == 0 || viewport_extent == 0 {
            { first_index: 0, last_exclusive: 0 }
        } else {
            first = scroll_offset // item_extent
            if first >= item_count {
                { first_index: item_count, last_exclusive: item_count }
            } else {
                end_px = scroll_offset + viewport_extent
                raw_last = ((end_px - 1) // item_extent) + 1
                last = if raw_last > item_count { item_count } else { raw_last }
                { first_index: first, last_exclusive: last }
            }
        }
    }

    ## True when the item at `index` intersects the visible viewport range.
    is_item_visible : U64, U64, U64, U64, U64 -> Bool
    is_item_visible = |index, scroll_offset, viewport_extent, item_extent, item_count| {
        range = visible_range(scroll_offset, viewport_extent, item_extent, item_count)
        index >= range.first_index && index < range.last_exclusive
    }
}

expect Viewport.classify_width(360) == Compact
expect Viewport.classify_width(600) == Medium
expect Viewport.classify_width(840) == Expanded
expect Viewport.classify_width(1440) == Large
expect Viewport.columns_for_width(400) == 4
expect Viewport.columns_for_width(720) == 8
expect Viewport.columns_for_width(1280) == 12
expect Viewport.gutter_for_width(400) == 12
expect Viewport.gutter_for_width(1280) == 24
expect Viewport.max_scroll(600, 400) == 0
expect Viewport.max_scroll(600, 1500) == 900
expect Viewport.clamp_scroll(1200, 600, 1500) == 900
expect Viewport.scroll_progress_bps({ offset: 450, viewport_extent: 600, content_extent: 1500 }) == 5_000
expect Viewport.scroll_progress_bps({ offset: 0, viewport_extent: 600, content_extent: 400 }) == 10_000
expect Viewport.visible_range(100, 250, 50, 20) == { first_index: 2, last_exclusive: 7 }
expect Viewport.visible_range(0, 200, 0, 20) == { first_index: 0, last_exclusive: 0 }
expect Viewport.is_item_visible(6, 100, 250, 50, 20) == Bool.true
expect Viewport.is_item_visible(7, 100, 250, 50, 20) == Bool.false
