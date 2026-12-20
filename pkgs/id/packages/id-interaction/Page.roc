## Compute zero-based page windows for bounded and virtualized lists.
Page := {}.{
    Window := { page : U64, pages : U64, start : U64, end : U64 }.{}

    ## Clamp stale page requests after deletion. The end offset is exclusive.
    window : U64, U64, U64 -> Try(Window, [ZeroSize])
    window = |total, size, requested| {
        if size == 0 {
            Err(ZeroSize)
        } else if total == 0 {
            Ok({ page: 0, pages: 0, start: 0, end: 0 })
        } else {
            last = (total - 1) / size
            page = if requested > last { last } else { requested }
            start = page * size
            end = if size > total - start { total } else { start + size }
            Ok({ page, pages: last + 1, start, end })
        }
    }

    ## Reveal a focused row, clamping a stale row to the final page.
    reveal : U64, U64, U64 -> Try(Window, [ZeroSize])
    reveal = |total, size, row| {
        if size == 0 { Err(ZeroSize) } else { Page.window(total, size, row / size) }
    }
    ## Resize a previously displayed window. Prefer focus only when it
    ## was already visible and still exists; otherwise anchor its first row.
    reflow : U64, U64, Window, [NoFocus, At(U64)] -> Try(Window, [ZeroSize])
    reflow = |total, size, prior, focus| {
        row_to_keep = match focus {
            NoFocus => prior.start
            At(row) => if row >= prior.start and row < prior.end and row < total { row } else { prior.start }
        }
        reveal(total, size, row_to_keep)
    }

    ## Whether the window has no pages (total == 0).
    is_empty : Window -> Bool
    is_empty = |view| view.pages == 0

    ## Number of visible rows in this window.
    count : Window -> U64
    count = |view| if view.end > view.start { view.end - view.start } else { 0 }

    ## Whether an earlier page exists before this window.
    has_previous : Window -> Bool
    has_previous = |view| view.pages > 0 and view.page > 0

    ## Whether a later page exists after this window.
    has_next : Window -> Bool
    has_next = |view| view.pages > 0 and view.page + 1 < view.pages

    ## Whether a zero-based row index falls inside this window.
    contains : Window, U64 -> Bool
    contains = |view, row| row >= view.start and row < view.end

    ## Step from a current window toward First, Previous, Next, or Last page,
    ## saturating cleanly at both bounds without U64 underflow or overflow.
    step : U64, U64, Window, [First, Previous, Next, Last] -> Try(Window, [ZeroSize])
    step = |total, size, current, direction| {
        if size == 0 {
            Err(ZeroSize)
        } else if total == 0 {
            Ok({ page: 0, pages: 0, start: 0, end: 0 })
        } else {
            last = (total - 1) / size
            target = match direction {
                First => 0
                Previous => if current.page > 0 { current.page - 1 } else { 0 }
                Next => if current.page < last { current.page + 1 } else { last }
                Last => last
            }
            Page.window(total, size, target)
        }
    }
}
