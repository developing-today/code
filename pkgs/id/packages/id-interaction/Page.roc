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
            last_page = (total - 1) / size
            page = if requested > last_page { last_page } else { requested }
            start = page * size
            end = if size > total - start { total } else { start + size }
            Ok({ page, pages: last_page + 1, start, end })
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

    ## True when the window contains zero visible rows.
    is_empty : Window -> Bool
    is_empty = |w| w.end <= w.start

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

    ## Jump directly to the first page (page 0).
    first : U64, U64 -> Try(Window, [ZeroSize])
    first = |total, size| Page.window(total, size, 0)

    ## Jump directly to the final page for `total` rows.
    last : U64, U64 -> Try(Window, [ZeroSize])
    last = |total, size| Page.window(total, size, 18446744073709551615)

    ## Return the zero-based page index containing `row`, or `Err(OutOfRange)` when `row >= total`.
    page_of : U64, U64, U64 -> Try(U64, [ZeroSize, OutOfRange])
    page_of = |total, size, row| {
        if size == 0 {
            Err(ZeroSize)
        } else if row >= total {
            Err(OutOfRange)
        } else {
            Ok(row / size)
        }
    }

    ## Step forward by `delta` pages, saturating at the final page without U64 overflow.
    advance_by : U64, U64, Window, U64 -> Try(Window, [ZeroSize])
    advance_by = |total, size, current, delta| {
        target = if current.page > 18446744073709551615 - delta { 18446744073709551615 } else { current.page + delta }
        Page.window(total, size, target)
    }

    ## Step backward by `delta` pages, saturating at page 0 without U64 underflow.
    retreat_by : U64, U64, Window, U64 -> Try(Window, [ZeroSize])
    retreat_by = |total, size, current, delta| {
        target = if current.page > delta { current.page - delta } else { 0 }
        Page.window(total, size, target)
    }

    ## Number of pages strictly following this window.
    remaining_pages : Window -> U64
    remaining_pages = |w| {
        if w.pages > 0 and w.page + 1 < w.pages { w.pages - 1 - w.page } else { 0 }
    }

    ## Number of rows in `total` strictly after this window's exclusive `end`.
    rows_after : U64, Window -> U64
    rows_after = |total, w| if total > w.end { total - w.end } else { 0 }

    ## True when this window is non-empty and positioned on the first page.
    is_first : Window -> Bool
    is_first = |w| w.pages > 0 and w.page == 0

    ## True when this window is non-empty and positioned on the final page.
    is_last : Window -> Bool
    is_last = |w| w.pages > 0 and w.page + 1 == w.pages

    ## Number of rows strictly preceding this window's inclusive `start`.
    rows_before : Window -> U64
    rows_before = |w| w.start

    ## True when all rows fit on exactly one page.
    is_single_page : Window -> Bool
    is_single_page = |w| w.pages == 1

    ## Clamp a global row index into this window's inclusive `[start, end - 1]` range.
    clamp_row : Window, U64 -> Try(U64, [EmptyWindow])
    clamp_row = |w, row| {
        if w.end <= w.start {
            Err(EmptyWindow)
        } else if row < w.start {
            Ok(w.start)
        } else if row >= w.end {
            Ok(w.end - 1)
        } else {
            Ok(row)
        }
    }

    ## Overflow-safe `0..=1000` permille progress of `(page + 1) / pages` (1000 when empty).
    page_progress_permille : Window -> U64
    page_progress_permille = |w| {
        if w.pages == 0 {
            1000
        } else {
            current = if w.page == 18446744073709551615 { w.pages } else { w.page + 1 }
            if current >= w.pages {
                1000
            } else if current <= 18446744073709551 {
                (current * 1000) / w.pages
            } else {
                raw = current / (w.pages / 1000)
                if raw > 1000 { 1000 } else { raw }
            }
        }
    }

    ## Total number of pages required for `total` rows at `size` rows per page (`0` when empty).
    page_count : U64, U64 -> Try(U64, [ZeroSize])
    page_count = |total, size| {
        if size == 0 {
            Err(ZeroSize)
        } else if total == 0 {
            Ok(0)
        } else {
            Ok(((total - 1) / size) + 1)
        }
    }

    ## Inclusive index of the final visible row in this window, or `Err(EmptyWindow)` when empty.
    last_row : Window -> Try(U64, [EmptyWindow])
    last_row = |w| if w.end <= w.start { Err(EmptyWindow) } else { Ok(w.end - 1) }

    ## True when `size > 0` and this window displays a complete page of `size` rows.
    is_full : Window, U64 -> Bool
    is_full = |w, size| size > 0 and Page.count(w) == size

    ## True when the inclusive row range `[low, high]` is non-empty and completely inside this window.
    contains_range : Window, U64, U64 -> Bool
    contains_range = |w, low, high| low <= high and low >= w.start and high < w.end

    ## Inclusive index of the first visible row in this window, or `Err(EmptyWindow)` when empty.
    first_row : Window -> Try(U64, [EmptyWindow])
    first_row = |w| if w.end <= w.start { Err(EmptyWindow) } else { Ok(w.start) }

    ## True when the inclusive row range `[low, high]` is non-empty and shares at least one row with this window.
    overlaps_range : Window, U64, U64 -> Bool
    overlaps_range = |w, low, high| w.end > w.start and low <= high and low < w.end and high >= w.start

    ## Step backward by one row within this window, clamping to `[start, end - 1]`.
    prev_row : Window, U64 -> Try(U64, [EmptyWindow])
    prev_row = |w, row| {
        if w.end <= w.start {
            Err(EmptyWindow)
        } else if row <= w.start {
            Ok(w.start)
        } else if row >= w.end {
            Ok(w.end - 1)
        } else {
            Ok(row - 1)
        }
    }

    ## Step forward by one row within this window, clamping to `[start, end - 1]`.
    next_row : Window, U64 -> Try(U64, [EmptyWindow])
    next_row = |w, row| {
        if w.end <= w.start {
            Err(EmptyWindow)
        } else if row < w.start {
            Ok(w.start)
        } else if row + 1 >= w.end {
            Ok(w.end - 1)
        } else {
            Ok(row + 1)
        }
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

expect match (Page.first(25, 10), Page.last(25, 10), Page.first(0, 10)) {
    (Ok(f), Ok(l), Ok(e)) =>
        !Page.is_empty(f)
            and f.page == 0 and f.start == 0 and f.end == 10
            and !Page.is_empty(l)
            and l.page == 2 and l.start == 20 and l.end == 25
            and Page.is_empty(e)
    _ => Bool.False
}

expect match (Page.page_of(25, 10, 0), Page.page_of(25, 10, 19), Page.page_of(25, 10, 25), Page.page_of(25, 0, 0)) {
    (Ok(0), Ok(1), Err(OutOfRange), Err(ZeroSize)) => Bool.True
    _ => Bool.False
}

expect match Page.window(55, 10, 2) {
    Ok(mid) => match (Page.advance_by(55, 10, mid, 2), Page.advance_by(55, 10, mid, 18446744073709551615), Page.retreat_by(55, 10, mid, 1), Page.retreat_by(55, 10, mid, 99)) {
        (Ok(a1), Ok(a2), Ok(r1), Ok(r2)) =>
            a1.page == 4 and a2.page == 5 and r1.page == 1 and r2.page == 0
        _ => Bool.False
    }
    Err(_) => Bool.False
}

expect match (Page.window(0, 10, 0), Page.window(25, 10, 0), Page.window(25, 10, 1), Page.window(25, 10, 2)) {
    (Ok(e), Ok(p0), Ok(p1), Ok(p2)) =>
        Page.remaining_pages(e) == 0 and Page.rows_after(0, e) == 0 and !Page.is_first(e) and !Page.is_last(e)
            and Page.remaining_pages(p0) == 2 and Page.rows_after(25, p0) == 15 and Page.is_first(p0) and !Page.is_last(p0)
            and Page.remaining_pages(p1) == 1 and Page.rows_after(25, p1) == 5 and !Page.is_first(p1) and !Page.is_last(p1)
            and Page.remaining_pages(p2) == 0 and Page.rows_after(25, p2) == 0 and !Page.is_first(p2) and Page.is_last(p2)
    _ => Bool.False
}

expect match (Page.window(0, 10, 0), Page.window(8, 10, 0), Page.window(40, 10, 1)) {
    (Ok(empty), Ok(single), Ok(mid)) =>
        Page.rows_before(empty) == 0 and !Page.is_single_page(empty) and Page.page_progress_permille(empty) == 1000
            and Page.clamp_row(empty, 0) == Err(EmptyWindow)
            and Page.rows_before(single) == 0 and Page.is_single_page(single) and Page.page_progress_permille(single) == 1000
            and Page.rows_before(mid) == 10 and !Page.is_single_page(mid) and Page.page_progress_permille(mid) == 500
            and Page.clamp_row(mid, 3) == Ok(10)
            and Page.clamp_row(mid, 14) == Ok(14)
            and Page.clamp_row(mid, 99) == Ok(19)
    _ => Bool.False
}

expect Page.page_count(0, 10) == Ok(0)
expect Page.page_count(25, 10) == Ok(3)
expect Page.page_count(20, 10) == Ok(2)
expect Page.page_count(25, 0) == Err(ZeroSize)

expect match (Page.window(0, 10, 0), Page.window(25, 10, 1), Page.window(25, 10, 2)) {
    (Ok(empty), Ok(mid), Ok(tail)) =>
        Page.last_row(empty) == Err(EmptyWindow)
            and Page.last_row(mid) == Ok(19)
            and Page.last_row(tail) == Ok(24)
            and !Page.is_full(empty, 10)
            and !Page.is_full(empty, 0)
            and Page.is_full(mid, 10)
            and !Page.is_full(tail, 10)
            and Page.contains_range(mid, 10, 19)
            and Page.contains_range(mid, 12, 12)
            and !Page.contains_range(mid, 15, 12)
            and !Page.contains_range(mid, 9, 15)
            and !Page.contains_range(mid, 15, 20)
            and !Page.contains_range(empty, 0, 0)
    _ => Bool.False
}
expect match (Page.window(0, 10, 0), Page.window(25, 10, 1), Page.window(25, 10, 2)) {
    (Ok(empty), Ok(mid), Ok(tail)) =>
        Page.first_row(empty) == Err(EmptyWindow)
            and Page.first_row(mid) == Ok(10)
            and Page.first_row(tail) == Ok(20)
            and !Page.overlaps_range(empty, 0, 5)
            and Page.overlaps_range(mid, 5, 10)
            and Page.overlaps_range(mid, 19, 30)
            and Page.overlaps_range(mid, 12, 15)
            and !Page.overlaps_range(mid, 0, 9)
            and !Page.overlaps_range(mid, 20, 25)
            and !Page.overlaps_range(mid, 15, 12)
            and Page.prev_row(empty, 0) == Err(EmptyWindow)
            and Page.prev_row(mid, 10) == Ok(10)
            and Page.prev_row(mid, 15) == Ok(14)
            and Page.prev_row(mid, 99) == Ok(19)
            and Page.next_row(empty, 0) == Err(EmptyWindow)
            and Page.next_row(mid, 3) == Ok(10)
            and Page.next_row(mid, 15) == Ok(16)
            and Page.next_row(mid, 19) == Ok(19)
            and Page.next_row(mid, 99) == Ok(19)
    _ => Bool.False
}
