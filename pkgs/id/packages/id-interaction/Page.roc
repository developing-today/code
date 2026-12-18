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

}
