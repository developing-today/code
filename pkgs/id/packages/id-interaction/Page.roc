## Compute zero-based page windows for bounded and virtualized lists.
Page := {}.{
    Window := { page : U64, pages : U64, start : U64, end : U64 }.{
        is_eq : Window, Window -> Bool
        is_eq = |a, b| a.page == b.page and a.pages == b.pages and a.start == b.start and a.end == b.end
    }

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

    ## Number of rows currently visible in the window.
    count : Window -> U64
    count = |w| if w.end >= w.start { w.end - w.start } else { 0 }

    ## Whether a preceding page exists before this window.
    has_prev : Window -> Bool
    has_prev = |w| w.page > 0

    ## Whether another page exists after this window.
    has_next : Window -> Bool
    has_next = |w| w.pages > 0 and w.page + 1 < w.pages

    ## Whether a zero-based row index falls inside this window.
    contains : Window, U64 -> Bool
    contains = |w, row| row >= w.start and row < w.end

    ## Return Bool.True when the window spans zero rows.
    is_empty : Window -> Bool
    is_empty = |w| w.pages == 0 or w.end <= w.start

    ## Advance by one page, clamping to the last page when already at the end.
    next_page : U64, U64, Window -> Try(Window, [ZeroSize])
    next_page = |total, size, w| {
        target = if w.page < 18446744073709551615 { w.page + 1 } else { w.page }
        Page.window(total, size, target)
    }

    ## Step back by one page, clamping at page zero.
    prev_page : U64, U64, Window -> Try(Window, [ZeroSize])
    prev_page = |total, size, w| {
        target = if w.page > 0 { w.page - 1 } else { 0 }
        Page.window(total, size, target)
    }
}

expect match Page.window(0, 10, 0) {
    Ok(w) => Page.count(w) == 0 and !Page.has_prev(w) and !Page.has_next(w) and !Page.contains(w, 0)
    Err(_) => Bool.False
}

expect match Page.window(25, 10, 1) {
    Ok(w) => Page.count(w) == 10 and Page.has_prev(w) and Page.has_next(w) and Page.contains(w, 10) and !Page.contains(w, 20)
    Err(_) => Bool.False
}

expect match Page.window(25, 10, 99) {
    Ok(w) => w.page == 2 and Page.count(w) == 5 and Page.has_prev(w) and !Page.has_next(w)
    Err(_) => Bool.False
}

expect match Page.window(0, 10, 0) {
    Ok(w) => Page.is_empty(w) == Bool.True
    Err(_) => Bool.False
}

expect match Page.window(25, 10, 1) {
    Ok(w) => match Page.next_page(25, 10, w) {
        Ok(n) => Page.is_empty(n) == Bool.False and n.page == 2 and Page.count(n) == 5 and !Page.has_next(n)
        Err(_) => Bool.False
    }
    Err(_) => Bool.False
}

expect match Page.window(25, 10, 0) {
    Ok(w) => match Page.prev_page(25, 10, w) {
        Ok(prev) => prev.page == 0 and !Page.has_prev(prev)
        Err(_) => Bool.False
    }
    Err(_) => Bool.False
}
