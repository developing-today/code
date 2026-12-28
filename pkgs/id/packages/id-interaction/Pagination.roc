## Platform-neutral 1-indexed pagination state and UI pager-bar window helpers.
Pagination := {}.{
    ## Create a validated pagination state (`page_size > 0`), clamping `page` into `1..=total_pages`.
    new : U64, U64, U64 -> Try({ total_items : U64, page_size : U64, page : U64 }, [InvalidPageSize])
    new = |total_items, page_size, requested_page| {
        if page_size == 0 {
            Err(InvalidPageSize)
        } else {
            pages = compute_total_pages(total_items, page_size)
            clamped = clamp_page(requested_page, pages)
            Ok({ total_items: total_items, page_size: page_size, page: clamped })
        }
    }

    ## Total number of pages (always at least 1 so empty collections render page 1 cleanly).
    total_pages : { total_items : U64, page_size : U64, page : U64 } -> U64
    total_pages = |p| compute_total_pages(p.total_items, p.page_size)

    ## Zero-based item offset for the current page.
    offset : { total_items : U64, page_size : U64, page : U64 } -> U64
    offset = |p| {
        if p.page <= 1 {
            0
        } else {
            (p.page - 1) * p.page_size
        }
    }

    ## Number of items visible on the current page.
    item_count_on_page : { total_items : U64, page_size : U64, page : U64 } -> U64
    item_count_on_page = |p| {
        start = offset(p)
        if start >= p.total_items {
            0
        } else {
            remaining = p.total_items - start
            if remaining < p.page_size {
                remaining
            } else {
                p.page_size
            }
        }
    }

    ## True when a previous page exists.
    has_prev : { total_items : U64, page_size : U64, page : U64 } -> Bool
    has_prev = |p| p.page > 1

    ## True when a next page exists.
    has_next : { total_items : U64, page_size : U64, page : U64 } -> Bool
    has_next = |p| p.page < total_pages(p)

    ## Move to a specific 1-indexed page, clamped to `1..=total_pages`.
    go_to_page : { total_items : U64, page_size : U64, page : U64 }, U64 -> { total_items : U64, page_size : U64, page : U64 }
    go_to_page = |p, target| {
        pages = total_pages(p)
        { total_items: p.total_items, page_size: p.page_size, page: clamp_page(target, pages) }
    }

    ## Advance by one page if possible.
    next_page : { total_items : U64, page_size : U64, page : U64 } -> { total_items : U64, page_size : U64, page : U64 }
    next_page = |p| go_to_page(p, p.page + 1)

    ## Step back by one page if possible.
    prev_page : { total_items : U64, page_size : U64, page : U64 } -> { total_items : U64, page_size : U64, page : U64 }
    prev_page = |p| {
        if p.page <= 1 {
            go_to_page(p, 1)
        } else {
            go_to_page(p, p.page - 1)
        }
    }

    ## Update `total_items` while keeping `page` clamped within valid bounds.
    with_total_items : { total_items : U64, page_size : U64, page : U64 }, U64 -> { total_items : U64, page_size : U64, page : U64 }
    with_total_items = |p, next_total| {
        pages = compute_total_pages(next_total, p.page_size)
        { total_items: next_total, page_size: p.page_size, page: clamp_page(p.page, pages) }
    }

    ## Compute an inclusive `{ start_page, end_page }` pager window of up to `max_buttons` centered on `page`.
    page_window : { total_items : U64, page_size : U64, page : U64 }, U64 -> { start_page : U64, end_page : U64 }
    page_window = |p, max_buttons| {
        pages = total_pages(p)
        width = if max_buttons == 0 {
            1
        } else if max_buttons > pages {
            pages
        } else {
            max_buttons
        }
        half = width / 2
        tentative_start = if p.page > half { p.page - half } else { 1 }
        max_start = pages - width + 1
        start = if tentative_start > max_start { max_start } else { tentative_start }
        { start_page: start, end_page: start + width - 1 }
    }
}

compute_total_pages : U64, U64 -> U64
compute_total_pages = |total_items, page_size| {
    if total_items == 0 or page_size == 0 {
        1
    } else {
        ((total_items - 1) / page_size) + 1
    }
}

clamp_page : U64, U64 -> U64
clamp_page = |requested, pages| {
    if requested < 1 {
        1
    } else if requested > pages {
        pages
    } else {
        requested
    }
}

expect Pagination.new(100, 0, 1) == Err(InvalidPageSize)
expect Pagination.new(0, 20, 5) == Ok({ total_items: 0, page_size: 20, page: 1 })
expect {
    match Pagination.new(95, 20, 3) {
        Err(_) => Bool.False
        Ok(p) => {
            last = Pagination.go_to_page(p, 99)
            shrunk = Pagination.with_total_items(last, 30)
            Pagination.total_pages(p) == 5
                and Pagination.offset(p) == 40
                and Pagination.item_count_on_page(p) == 20
                and Pagination.item_count_on_page(last) == 15
                and Pagination.has_prev(p) == Bool.True
                and Pagination.has_next(last) == Bool.False
                and Pagination.prev_page(p).page == 2
                and Pagination.next_page(p).page == 4
                and shrunk.page == 2
                and Pagination.page_window(p, 3) == { start_page: 2, end_page: 4 }
                and Pagination.page_window(last, 3) == { start_page: 3, end_page: 5 }
        }
    }
}
