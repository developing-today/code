## Superseded by id-interaction Pagination (#32030); new code should import that instead.
## Pure deterministic offset/page pagination arithmetic portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Uses 1-based page numbers with saturating bounds so callers never underflow or compute invalid slice indices.
Pagination := {}.{
    PageSpec : {
        page : U64,
        per_page : U64,
        total_items : U64,
    }

    SliceBounds : {
        start : U64,
        end : U64,
        count : U64,
    }

    ## Construct a validated pagination spec (`page >= 1`, `per_page >= 1`), clamping `page` to the last valid page.
    init : U64, U64, U64 -> Try(PageSpec, [InvalidPage, InvalidPerPage])
    init = |page, per_page, total_items| {
        if page == 0 {
            Err(InvalidPage)
        } else if per_page == 0 {
            Err(InvalidPerPage)
        } else {
            clamped = clamp_page(page, per_page, total_items)
            Ok({ page: clamped, per_page: per_page, total_items: total_items })
        }
    }

    ## Total number of pages (`>= 1` even when `total_items == 0`, returning `0` only if `per_page == 0`).
    total_pages : U64, U64 -> U64
    total_pages = |total_items, per_page| {
        if per_page == 0 {
            0
        } else if total_items == 0 {
            1
        } else {
            ((total_items - 1) // per_page) + 1
        }
    }

    ## Clamp any requested 1-based page number into `1..total_pages(total_items, per_page)`.
    clamp_page : U64, U64, U64 -> U64
    clamp_page = |page, per_page, total_items| {
        pages = total_pages(total_items, per_page)
        if pages == 0 {
            1
        } else if page == 0 {
            1
        } else if page > pages {
            pages
        } else {
            page
        }
    }

    ## Zero-based item offset of the current page.
    offset : PageSpec -> U64
    offset = |spec| {
        if spec.page <= 1 {
            0
        } else {
            (spec.page - 1) * spec.per_page
        }
    }

    ## Half-open `[start, end)` item slice bounds for the current page, clamped to `total_items`.
    slice_bounds : PageSpec -> SliceBounds
    slice_bounds = |spec| {
        start = offset(spec)
        if start >= spec.total_items {
            { start: spec.total_items, end: spec.total_items, count: 0 }
        } else {
            remaining = spec.total_items - start
            count = if remaining < spec.per_page { remaining } else { spec.per_page }
            { start: start, end: start + count, count: count }
        }
    }

    ## True when a previous page exists (`page > 1`).
    has_prev : PageSpec -> Bool
    has_prev = |spec| spec.page > 1

    ## True when a next page exists (`page < total_pages`).
    has_next : PageSpec -> Bool
    has_next = |spec| spec.page < total_pages(spec.total_items, spec.per_page)

    ## Advance by one page, saturating at the last page.
    next_page : PageSpec -> PageSpec
    next_page = |spec| {
        if has_next(spec) {
            { page: spec.page + 1, per_page: spec.per_page, total_items: spec.total_items }
        } else {
            spec
        }
    }

    ## Move back by one page, saturating at page 1.
    prev_page : PageSpec -> PageSpec
    prev_page = |spec| {
        if has_prev(spec) {
            { page: spec.page - 1, per_page: spec.per_page, total_items: spec.total_items }
        } else {
            spec
        }
    }

    ## Format a compact human-readable indicator (e.g. `"Page 2 of 5"`).
    format_summary : PageSpec -> Str
    format_summary = |spec| {
        pages = total_pages(spec.total_items, spec.per_page)
        Str.join_with(["Page", spec.page.to_str(), "of", pages.to_str()], " ")
    }
}

expect Pagination.total_pages(0, 10) == 1
expect Pagination.total_pages(1, 10) == 1
expect Pagination.total_pages(10, 10) == 1
expect Pagination.total_pages(11, 10) == 2
expect Pagination.total_pages(25, 0) == 0
expect Pagination.init(0, 10, 50) == Err(InvalidPage)
expect Pagination.init(1, 0, 50) == Err(InvalidPerPage)
expect Pagination.init(9, 10, 25) == Ok({ page: 3, per_page: 10, total_items: 25 })
expect Pagination.offset({ page: 1, per_page: 20, total_items: 55 }) == 0
expect Pagination.offset({ page: 3, per_page: 20, total_items: 55 }) == 40
expect Pagination.slice_bounds({ page: 3, per_page: 20, total_items: 55 }) == { start: 40, end: 55, count: 15 }
expect Pagination.slice_bounds({ page: 1, per_page: 10, total_items: 0 }) == { start: 0, end: 0, count: 0 }
expect Pagination.has_prev({ page: 1, per_page: 10, total_items: 25 }) == Bool.False
expect Pagination.has_next({ page: 1, per_page: 10, total_items: 25 }) == Bool.True
expect Pagination.next_page({ page: 3, per_page: 10, total_items: 25 }) == { page: 3, per_page: 10, total_items: 25 }
expect Pagination.prev_page({ page: 2, per_page: 10, total_items: 25 }) == { page: 1, per_page: 10, total_items: 25 }
expect Pagination.format_summary({ page: 2, per_page: 10, total_items: 42 }) == "Page 2 of 5"
