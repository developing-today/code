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

    ## Step backward by one page, clamping at the first page and current total.
    prev : U64, U64, Window -> Try(Window, [ZeroSize])
    prev = |total, size, current| {
        target = if current.page == 0 { 0 } else { current.page - 1 }
        Page.window(total, size, target)
    }

    ## Step forward by one page, clamping at the final page and current total.
    next : U64, U64, Window -> Try(Window, [ZeroSize])
    next = |total, size, current| {
        target = if current.page == 18446744073709551615 { current.page } else { current.page + 1 }
        Page.window(total, size, target)
    }

    ## Convert a zero-based global row index to its offset within this window.
    local_index : Window, U64 -> Try(U64, [OutOfWindow])
    local_index = |w, row| {
        if Page.contains(w, row) { Ok(row - w.start) } else { Err(OutOfWindow) }
    }

    ## Convert a zero-based offset within this window back to its global row index.
    global_index : Window, U64 -> Try(U64, [OutOfWindow])
    global_index = |w, offset| {
        if offset < Page.count(w) { Ok(w.start + offset) } else { Err(OutOfWindow) }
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

expect match Page.window(25, 10, 1) {
    Ok(mid) => match (Page.prev(25, 10, mid), Page.next(25, 10, mid)) {
        (Ok(first), Ok(last)) =>
            first.page == 0 and first.start == 0 and first.end == 10 and
            last.page == 2 and last.start == 20 and last.end == 25 and
            (match Page.prev(25, 10, first) { Ok(got__) => got__.page == first.page and got__.start == first.start and got__.end == first.end, _ => Bool.False }) and
            (match Page.next(25, 10, last) { Ok(got__) => got__.page == last.page and got__.start == last.start and got__.end == last.end, _ => Bool.False }) and
            (match Page.local_index(mid, 10) { Ok(got__) => got__ == 0, _ => Bool.False }) and
            (match Page.local_index(mid, 19) { Ok(got__) => got__ == 9, _ => Bool.False }) and
            (match Page.local_index(mid, 20) { Err(OutOfWindow) => Bool.True, _ => Bool.False }) and
            (match Page.global_index(mid, 0) { Ok(got__) => got__ == 10, _ => Bool.False }) and
            (match Page.global_index(mid, 9) { Ok(got__) => got__ == 19, _ => Bool.False }) and
            (match Page.global_index(mid, 10) { Err(OutOfWindow) => Bool.True, _ => Bool.False })
        _ => Bool.False
    }
    Err(_) => Bool.False
}

expect match Page.window(0, 10, 0) {
    Ok(empty) =>
        (match Page.local_index(empty, 0) { Err(OutOfWindow) => Bool.True, _ => Bool.False }) and
        (match Page.global_index(empty, 0) { Err(OutOfWindow) => Bool.True, _ => Bool.False }) and
        (match Page.prev(0, 0, empty) { Err(ZeroSize) => Bool.True, _ => Bool.False }) and
        (match Page.next(0, 0, empty) { Err(ZeroSize) => Bool.True, _ => Bool.False })
    Err(_) => Bool.False
}
