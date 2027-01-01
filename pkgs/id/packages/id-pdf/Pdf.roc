## Pure Roc PDF 1.4 Generator (Zero External Dependencies).
##
## Produces deterministic, standards-conformant PDF 1.4 documents with:
## - `%PDF-1.4\n` header
## - Catalog (`/Type /Catalog`), Pages (`/Type /Pages`), and Page objects (`/MediaBox`)
## - Standard Type 1 fonts (`/F1` Helvetica, `/F2` Helvetica-Bold, `/F3` Courier)
##   with `/WinAnsiEncoding`
## - Content streams with exact `/Length` byte counts
## - Multi-page pagination across Letter (`612x792`), A4 (`595x842`), or custom page sizes
## - High-level blocks: `Heading`, `Paragraph` (word-wrapped), `BulletList`,
##   `NumberedList`, `Table`, `Rule`, `Spacer`, `PageBreak`
## - Exact 20-byte `xref` entries (`0000000000 65535 f \n` / `<10-digit> 00000 n \n`),
##   `trailer`, exact `startxref` byte offset, and `%%EOF`
##
## Wasm32 safety: byte lengths use `Str.count_utf8_bytes` and never reuse a `Str`
## after passing it to `Str.to_utf8`.

Pdf := {}.{
    PageSize : {
        width : U32,
        height : U32,
    }

    Block := [
        Heading(U8, Str),
        Paragraph(Str),
        BulletList(List(Str)),
        NumberedList(List(Str)),
        Table({ headers : List(Str), rows : List(List(Str)) }),
        Rule,
        Spacer(U32),
        PageBreak,
    ]

    Document : {
        title : Str,
        page_size : PageSize,
        margin : U32,
        blocks : List(Block),
    }

    FlowState : {
        pages : List(List(Str)),
        current : List(Str),
        cursor_y : I64,
        page_w : I64,
        page_h : I64,
        margin : I64,
    }

    Budget : { nodes : U64, source_bytes : U64 }
    BudgetError : [NodeBudgetExceeded, TextBudgetExceeded]

    charge_node : Budget -> Try(Budget, BudgetError)
    charge_node = |limit| {
        if limit.nodes == 0 { Err(NodeBudgetExceeded) }
        else { Ok({ ..limit, nodes: limit.nodes - 1 }) }
    }

    charge_text : Budget, Str -> Try(Budget, BudgetError)
    charge_text = |limit, value| {
        bytes = Str.count_utf8_bytes(value)
        if bytes > limit.source_bytes { Err(TextBudgetExceeded) }
        else { Ok({ ..limit, source_bytes: limit.source_bytes - bytes }) }
    }

    charge_entries : Budget, List(Str) -> Try(Budget, BudgetError)
    charge_entries = |limit, entries| List.fold_until(entries, Ok(limit), |progress, value| match progress {
        Err(reason) => Break(Err(reason))
        Ok(remaining) => match charge_node(remaining) {
            Err(reason) => Break(Err(reason))
            Ok(next) => match charge_text(next, value) {
                Err(reason) => Break(Err(reason))
                Ok(rest) => Continue(Ok(rest))
            }
        }
    })

    charge_block : Budget, Block -> Try(Budget, BudgetError)
    charge_block = |limit, block| match charge_node(limit) {
        Err(reason) => Err(reason)
        Ok(next) => match block {
            Heading(_, value) | Paragraph(value) => charge_text(next, value)
            BulletList(entries) | NumberedList(entries) => charge_entries(next, entries)
            Table(tbl) => match charge_entries(next, tbl.headers) {
                Err(reason) => Err(reason)
                Ok(after_header) => List.fold_until(tbl.rows, Ok(after_header), |progress, row| match progress {
                    Err(reason) => Break(Err(reason))
                    Ok(remaining) => match charge_node(remaining) {
                        Err(reason) => Break(Err(reason))
                        Ok(after_row) => match charge_entries(after_row, row) {
                            Err(reason) => Break(Err(reason))
                            Ok(rest) => Continue(Ok(rest))
                        }
                    }
                })
            }
            _ => Ok(next)
        }
    }

    ## Standard US Letter (8.5 x 11 in = 612 x 792 pt).
    letter : PageSize
    letter = { width: 612.U32, height: 792.U32 }

    ## Standard ISO A4 (210 x 297 mm = 595 x 842 pt).
    a4 : PageSize
    a4 = { width: 595.U32, height: 842.U32 }

    default_margin : U32
    default_margin = 54.U32

    # =========================================================================
    # Document & Block Constructors
    # =========================================================================

    doc : Str, List(Block) -> Document
    doc = |title, blocks| {
        title: title,
        page_size: letter,
        margin: default_margin,
        blocks: blocks,
    }

    doc_with_size : Str, PageSize, U32, List(Block) -> Document
    doc_with_size = |title, page_size, margin, blocks| {
        title: title,
        page_size: page_size,
        margin: margin,
        blocks: blocks,
    }

    heading : U8, Str -> Block
    heading = |level, text| Heading(level, text)

    paragraph : Str -> Block
    paragraph = |text| Paragraph(text)

    bullet_list : List(Str) -> Block
    bullet_list = |items| BulletList(items)

    numbered_list : List(Str) -> Block
    numbered_list = |items| NumberedList(items)

    table : List(Str), List(List(Str)) -> Block
    table = |headers, rows| Table({ headers: headers, rows: rows })

    rule : Block
    rule = Rule

    spacer : U32 -> Block
    spacer = |pts| Spacer(pts)

    page_break : Block
    page_break = PageBreak

    # =========================================================================
    # Public Rendering APIs (`render_str` & `render_bytes`)
    # =========================================================================

    ## Refuse a document before layout when structure or UTF-8 text is
    ## oversized. This bounds source effort, not the final PDF byte size.
    render_with_budget : Document, Budget -> Try(Str, BudgetError)
    render_with_budget = |source, limit| match source_usage(source, limit) {
        Err(reason) => Err(reason)
        Ok(_) => Ok(render_str(source))
    }

    ## Count charged source nodes and UTF-8 input bytes under the same
    ## admission limits as rendering, without laying out or emitting pages.
    source_usage : Document, Budget -> Try(Budget, BudgetError)
    source_usage = |source, limit| match charge_text(limit, source.title) {
        Err(reason) => Err(reason)
        Ok(after_title) => match List.fold_until(source.blocks, Ok(after_title), |progress, block| {
            match progress {
                Err(reason) => Break(Err(reason))
                Ok(remaining) => match charge_block(remaining, block) {
                    Err(reason) => Break(Err(reason))
                    Ok(next) => Continue(Ok(next))
                }
            }
        }) {
            Err(reason) => Err(reason)
            Ok(remaining) => Ok({
                nodes: limit.nodes - remaining.nodes,
                source_bytes: limit.source_bytes - remaining.source_bytes,
            })
        }
    }

    ## Render a `Document` into a standards-conformant ASCII PDF 1.4 `Str`.
    render_str : Document -> Str
    render_str = |document| {
        layout = layout_document(document)
        assemble_pdf(layout.width, layout.height, finalize_pages(layout.flow))
    }

    ## Count final pages after applying the same source admission and layout
    ## as the renderer. This does not assemble PDF objects or streams.
    page_count_with_budget : Document, Budget -> Try(U64, BudgetError)
    page_count_with_budget = |source, limit| match source_usage(source, limit) {
        Err(reason) => Err(reason)
        Ok(_) => Ok(List.len(finalize_page_ops(layout_document(source).flow)))
    }

    RenderLimitFailure := [SourceBudgetExceeded(BudgetError), PageLimitExceeded(U64)].{}

    ## Apply source limits first, then refuse a PDF above the page ceiling
    ## before assembling streams and objects. Layout itself is still performed.
    render_with_page_limit : Document, Budget, U64 -> Try(Str, RenderLimitFailure)
    render_with_page_limit = |source, limit, maximum_pages| match source_usage(source, limit) {
        Err(reason) => Err(RenderLimitFailure.SourceBudgetExceeded(reason))
        Ok(_) => {
            layout = layout_document(source)
            pages = finalize_page_ops(layout.flow)
            page_count = List.len(pages)
            if page_count > maximum_pages { Err(RenderLimitFailure.PageLimitExceeded(page_count)) }
            else { Ok(assemble_pdf(layout.width, layout.height, List.map(pages, |ops| Str.join_with(ops, "\n")))) }
        }
    }

    PageWindowFailure := [SourceBudgetExceeded(BudgetError), InvalidWindow, Outside(U64)].{}

    ## Render a nonempty zero-based page interval [start, stop) after
    ## source admission and full layout. Rebuild object IDs for the slice.
    render_page_window : Document, Budget, U64, U64 -> Try(Str, PageWindowFailure)
    render_page_window = |source, limit, start, stop| match source_usage(source, limit) {
        Err(reason) => Err(PageWindowFailure.SourceBudgetExceeded(reason))
        Ok(_) => if start >= stop { Err(PageWindowFailure.InvalidWindow) }
            else {
                layout = layout_document(source)
                all_pages = finalize_page_ops(layout.flow)
                count = List.len(all_pages)
                if stop > count { Err(PageWindowFailure.Outside(count)) }
                else {
                    selected = List.take_first(List.drop_first(all_pages, start), stop - start)
                    Ok(assemble_pdf(layout.width, layout.height, List.map(selected, |ops| Str.join_with(ops, "\n"))))
                }
            }
    }

    PageRange := { first : U64, last : U64 }.{}
    PageRangesFailure := [InvalidRange, TooManyPages, Outside(U64)].{}

    ## Validate ordered one-based inclusive ranges from a picker and convert
    ## them into zero-based indices for render_pages. Overlaps are refused.
    indices_from_ranges : U64, List(PageRange) -> Try(List(U64), PageRangesFailure)
    indices_from_ranges = |page_count, ranges| {
        if List.is_empty(ranges) { Err(PageRangesFailure.InvalidRange) }
        else if List.len(ranges) > 64 { Err(PageRangesFailure.TooManyPages) }
        else {
            initial : Try({ last : U64, indices : List(U64) }, PageRangesFailure)
            initial = Ok({ last: 0, indices: [] })
            match List.fold_until(ranges, initial, |progress, selection| match progress {
                Err(reason) => Break(Err(reason))
                Ok(prior) => if selection.first <= prior.last or selection.last < selection.first {
                    Break(Err(PageRangesFailure.InvalidRange))
                } else if selection.last > page_count {
                    Break(Err(PageRangesFailure.Outside(page_count)))
                } else {
                    count = selection.last - selection.first + 1
                    if count > 64 - List.len(prior.indices) { Break(Err(PageRangesFailure.TooManyPages)) }
                    else {
                        indices = List.map_with_index(List.repeat(Bool.True, count), |_, i| selection.first - 1 + i)
                        Continue(Ok({ last: selection.last, indices: List.concat(prior.indices, indices) }))
                    }
                }
            }) {
                Err(reason) => Err(reason)
                Ok(result) => Ok(result.indices)
            }
        }
    }

    PageSelectionFailure := [SourceBudgetExceeded(BudgetError), InvalidSelection, Outside(U64)].{}

    ## Render 1–64 distinct, strictly increasing zero-based page indices.
    ## Validate the full source and reuse its page layout before emission.
    render_pages : Document, Budget, List(U64) -> Try(Str, PageSelectionFailure)
    render_pages = |source, limit, page_indices| match source_usage(source, limit) {
        Err(reason) => Err(PageSelectionFailure.SourceBudgetExceeded(reason))
        Ok(_) => if List.is_empty(page_indices) or List.len(page_indices) > 64 {
            Err(PageSelectionFailure.InvalidSelection)
        } else {
            increasing = List.map_with_index(page_indices, |page_index, index|
                if index == 0 { Bool.True }
                else { match List.get(page_indices, index - 1) {
                    Ok(previous) => previous < page_index
                    Err(_) => Bool.False
                } })
            if !List.all(increasing, |valid| valid) {
                Err(PageSelectionFailure.InvalidSelection)
            } else {
                layout = layout_document(source)
                all_pages = finalize_page_ops(layout.flow)
                count = List.len(all_pages)
                if List.any(page_indices, |page_index| page_index >= count) {
                    Err(PageSelectionFailure.Outside(count))
                } else {
                    selected_ops = List.map(page_indices, |page_index| List.get(all_pages, page_index) ?? [])
                    Ok(assemble_pdf(layout.width, layout.height, List.map(selected_ops, |ops| Str.join_with(ops, "\n"))))
                }
            }
        }
    }

    ## Report effective dimensions and margins without flowing any content.
    page_geometry : Document -> { width : U32, height : U32, margin : U32 }
    page_geometry = |document| {
        width = if document.page_size.width < 72.U32 { 72.U32 } else { document.page_size.width }
        height = if document.page_size.height < 72.U32 { 72.U32 } else { document.page_size.height }
        max_m = (if width < height { width } else { height }) / 3.U32
        margin = if document.margin > max_m { max_m } else { document.margin }
        { width, height, margin }
    }

    layout_document : Document -> { width : U32, height : U32, flow : FlowState }
    layout_document = |document| {
        geometry = page_geometry(document)
        raw_w = geometry.width
        raw_h = geometry.height
        page_w = U32.to_i64(raw_w)
        page_h = U32.to_i64(raw_h)
        margin = U32.to_i64(geometry.margin)

        init_flow : FlowState
        init_flow = {
            pages: [],
            current: [],
            cursor_y: page_h - margin,
            page_w: page_w,
            page_h: page_h,
            margin: margin,
        }

        flow_after_title = if document.title == "" {
            init_flow
        } else {
            layout_heading(init_flow, 1.U8, document.title)
        }

        flow_done = List.fold(document.blocks, flow_after_title, layout_block)
        { width: raw_w, height: raw_h, flow: flow_done }
    }

    ## Render a `Document` directly as raw PDF 1.4 bytes (`List(U8)`).
    render_bytes : Document -> List(U8)
    render_bytes = |document| Str.to_utf8(render_str(document))

    # =========================================================================
    # Pagination & Block Flow Engine
    # =========================================================================

    finalize_pages : FlowState -> List(Str)
    finalize_pages = |st| List.map(finalize_page_ops(st), |ops| Str.join_with(ops, "\n"))

    finalize_page_ops : FlowState -> List(List(Str))
    finalize_page_ops = |st| {
        if List.is_empty(st.pages) {
            [st.current]
        } else if List.is_empty(st.current) {
            st.pages
        } else {
            List.append(st.pages, st.current)
        }
    }

    flush_page : FlowState -> FlowState
    flush_page = |st| {
        {
            pages: List.append(st.pages, st.current),
            current: [],
            cursor_y: st.page_h - st.margin,
            page_w: st.page_w,
            page_h: st.page_h,
            margin: st.margin,
        }
    }

    ensure_space : FlowState, I64 -> FlowState
    ensure_space = |st, needed| {
        if st.cursor_y - needed >= st.margin {
            st
        } else if List.is_empty(st.current) {
            # Discard overflowing leading whitespace on an otherwise
            # empty page without emitting another blank page.
            { ..st, cursor_y: st.page_h - st.margin }
        } else {
            flush_page(st)
        }
    }

    add_op : FlowState, Str -> FlowState
    add_op = |st, op| {
        {
            pages: st.pages,
            current: List.append(st.current, op),
            cursor_y: st.cursor_y,
            page_w: st.page_w,
            page_h: st.page_h,
            margin: st.margin,
        }
    }

    advance_y : FlowState, I64 -> FlowState
    advance_y = |st, dy| {
        {
            pages: st.pages,
            current: st.current,
            cursor_y: st.cursor_y - dy,
            page_w: st.page_w,
            page_h: st.page_h,
            margin: st.margin,
        }
    }

    layout_block : FlowState, Block -> FlowState
    layout_block = |st, block| match block {
        Heading(level, text) => layout_heading(st, level, text)
        Paragraph(text) => layout_paragraph(st, text)
        BulletList(items) => layout_list(st, items, Bool.False)
        NumberedList(items) => layout_list(st, items, Bool.True)
        Table(tbl) => layout_table(st, tbl.headers, tbl.rows)
        Rule => layout_rule(st)
        Spacer(pts) => advance_y(st, U32.to_i64(pts))
        PageBreak => flush_page(st)
    }

    heading_font_size : U8 -> I64
    heading_font_size = |level| match level {
        1 => 20.I64
        2 => 16.I64
        3 => 14.I64
        4 => 12.I64
        _ => 11.I64
    }

    layout_heading : FlowState, U8, Str -> FlowState
    layout_heading = |st0, level, text| {
        size = heading_font_size(level)
        leading = size + 6.I64
        st1 = if List.is_empty(st0.current) { st0 } else { advance_y(st0, 6.I64) }
        content_w = st1.page_w - 2.I64 * st1.margin
        max_chars = estimate_max_chars(content_w, size)
        lines = wrap_text(text, max_chars)
        st2 = List.fold(lines, st1, |acc, line| {
            s = ensure_space(acc, leading)
            y = s.cursor_y - size
            op = text_op("F2", size, s.margin, y, line)
            advance_y(add_op(s, op), leading)
        })
        advance_y(st2, 4.I64)
    }

    layout_paragraph : FlowState, Str -> FlowState
    layout_paragraph = |st0, text| {
        size = 11.I64
        leading = 15.I64
        content_w = st0.page_w - 2.I64 * st0.margin
        max_chars = estimate_max_chars(content_w, size)
        lines = wrap_text(text, max_chars)
        st1 = List.fold(lines, st0, |acc, line| {
            s = ensure_space(acc, leading)
            y = s.cursor_y - size
            op = text_op("F1", size, s.margin, y, line)
            advance_y(add_op(s, op), leading)
        })
        advance_y(st1, 6.I64)
    }

    layout_list : FlowState, List(Str), Bool -> FlowState
    layout_list = |st0, items, numbered| {
        size = 11.I64
        leading = 15.I64
        indent = 16.I64
        content_w = st0.page_w - 2.I64 * st0.margin - indent
        max_chars = estimate_max_chars(content_w, size)
        st1 = List.fold_with_index(items, st0, |acc, item_text, idx| {
            marker = if numbered { "${U64.to_str(idx + 1)}." } else { "-" }
            lines = wrap_text(item_text, max_chars)
            List.fold_with_index(lines, acc, |inner, line, line_idx| {
                s = ensure_space(inner, leading)
                y = s.cursor_y - size
                s_with_marker = if line_idx == 0 {
                    add_op(s, text_op("F2", size, s.margin + 2.I64, y, marker))
                } else {
                    s
                }
                op = text_op("F1", size, s_with_marker.margin + indent, y, line)
                advance_y(add_op(s_with_marker, op), leading)
            })
        })
        advance_y(st1, 6.I64)
    }

    layout_table : FlowState, List(Str), List(List(Str)) -> FlowState
    layout_table = |st0, headers, rows| {
        col_count = List.fold(rows, List.len(headers), |best, r| {
            if List.len(r) > best { List.len(r) } else { best }
        })
        if col_count == 0 {
            st0
        } else {
            content_w = st0.page_w - 2.I64 * st0.margin
            col_w = content_w / U64.to_i64_wrap(col_count)
            row_h = 20.I64
            has_header = !List.is_empty(headers)
            pair_height = 2.I64 * row_h
            can_pair = has_header and st0.page_h - 2.I64 * st0.margin >= pair_height
            st1 = if has_header {
                # Keep the initial heading with a body row whenever a
                # full page can fit both.
                first_page = if can_pair and !List.is_empty(rows) { ensure_space(st0, pair_height) } else { st0 }
                draw_table_row(first_page, headers, col_count, col_w, row_h, Bool.True)
            } else {
                st0
            }
            st2 = List.fold(rows, st1, |acc, r| {
                ready = if can_pair and acc.cursor_y - row_h < acc.margin {
                    new_page = ensure_space(acc, pair_height)
                    draw_table_row(new_page, headers, col_count, col_w, row_h, Bool.True)
                } else {
                    acc
                }
                draw_table_row(ready, r, col_count, col_w, row_h, Bool.False)
            })
            advance_y(st2, 8.I64)
        }
    }

    draw_table_row : FlowState, List(Str), U64, I64, I64, Bool -> FlowState
    draw_table_row = |st0, cells, col_count, col_w, row_h, is_header| {
        s = ensure_space(st0, row_h)
        top_y = s.cursor_y
        bot_y = top_y - row_h
        total_w = col_w * U64.to_i64_wrap(col_count)
        font = if is_header { "F2" } else { "F1" }
        font_size = 10.I64
        max_chars = estimate_max_chars(col_w - 8.I64, font_size)

        s1 = if is_header {
            fill_op = "q 0.92 g ${I64.to_str(s.margin)} ${I64.to_str(bot_y)} ${I64.to_str(total_w)} ${I64.to_str(row_h)} re f Q"
            add_op(s, fill_op)
        } else {
            s
        }

        border_op = "q 0.5 w ${I64.to_str(s1.margin)} ${I64.to_str(bot_y)} ${I64.to_str(total_w)} ${I64.to_str(row_h)} re S Q"
        s2 = add_op(s1, border_op)

        s3 = draw_table_cells(s2, cells, 0, col_count, col_w, top_y, bot_y, font, font_size, max_chars)
        advance_y(s3, row_h)
    }

    draw_table_cells : FlowState, List(Str), U64, U64, I64, I64, I64, Str, I64, U64 -> FlowState
    draw_table_cells = |st, cells, idx, col_count, col_w, top_y, bot_y, font, font_size, max_chars| {
        if idx >= col_count {
            st
        } else {
            cell_x = st.margin + U64.to_i64_wrap(idx) * col_w
            st1 = if idx > 0 {
                div_op = "q 0.5 w ${I64.to_str(cell_x)} ${I64.to_str(bot_y)} m ${I64.to_str(cell_x)} ${I64.to_str(top_y)} l S Q"
                add_op(st, div_op)
            } else {
                st
            }
            raw_cell = List.get(cells, idx) ?? ""
            clipped = truncate_text(raw_cell, max_chars)
            text_y = bot_y + 6.I64
            st2 = add_op(st1, text_op(font, font_size, cell_x + 4.I64, text_y, clipped))
            draw_table_cells(st2, cells, idx + 1, col_count, col_w, top_y, bot_y, font, font_size, max_chars)
        }
    }

    layout_rule : FlowState -> FlowState
    layout_rule = |st0| {
        s = ensure_space(st0, 12.I64)
        y = s.cursor_y - 6.I64
        x2 = s.page_w - s.margin
        op = "q 0.6 w ${I64.to_str(s.margin)} ${I64.to_str(y)} m ${I64.to_str(x2)} ${I64.to_str(y)} l S Q"
        advance_y(add_op(s, op), 12.I64)
    }

    text_op : Str, I64, I64, I64, Str -> Str
    text_op = |font, size, x, y, text| {
        escaped = pdf_escape(text)
        "BT /${font} ${I64.to_str(size)} Tf ${I64.to_str(x)} ${I64.to_str(y)} Td (${escaped}) Tj ET"
    }

    # =========================================================================
    # PDF 1.4 Object & Exact 20-Byte Xref Assembler
    # =========================================================================

    assemble_pdf : U32, U32, List(Str) -> Str
    assemble_pdf = |page_w, page_h, page_streams| {
        page_count = List.len(page_streams)
        kid_refs = List.map_with_index(page_streams, |_, idx| {
            page_id = 6.U64 + 2.U64 * idx
            "${U64.to_str(page_id)} 0 R"
        })

        obj1 = "<< /Type /Catalog /Pages 2 0 R >>"
        obj2 = "<< /Type /Pages /Kids [${Str.join_with(kid_refs, " ")}] /Count ${U64.to_str(page_count)} >>"
        obj3 = "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
        obj4 = "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>"
        obj5 = "<< /Type /Font /Subtype /Type1 /BaseFont /Courier /Encoding /WinAnsiEncoding >>"

        base_objs = [obj1, obj2, obj3, obj4, obj5]
        page_objs = List.fold_with_index(page_streams, base_objs, |acc, stream_body, idx| {
            stream_id = 7.U64 + 2.U64 * idx
            stream_len = Str.count_utf8_bytes(stream_body)
            page_obj = "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 ${U32.to_str(page_w)} ${U32.to_str(page_h)}] /Resources << /Font << /F1 3 0 R /F2 4 0 R /F3 5 0 R >> >> /Contents ${U64.to_str(stream_id)} 0 R >>"
            stream_obj = "<< /Length ${U64.to_str(stream_len)} >>\nstream\n${stream_body}\nendstream"
            List.append(List.append(acc, page_obj), stream_obj)
        })

        header = "%PDF-1.4\n"
        header_len = Str.count_utf8_bytes(header)

        built = List.fold_with_index(page_objs, { chunks: [header], offsets: [], offset: header_len }, |acc, body, idx| {
            obj_num = idx + 1
            chunk = "${U64.to_str(obj_num)} 0 obj\n${body}\nendobj\n"
            chunk_len = Str.count_utf8_bytes(chunk)
            {
                chunks: List.append(acc.chunks, chunk),
                offsets: List.append(acc.offsets, acc.offset),
                offset: acc.offset + chunk_len,
            }
        })

        total_entries = List.len(page_objs) + 1
        xref_offset = built.offset
        xref_header = "xref\n0 ${U64.to_str(total_entries)}\n0000000000 65535 f \n"
        xref_entries = List.map(built.offsets, |off| "${pad_10_digits(off)} 00000 n \n")
        trailer = "trailer\n<< /Size ${U64.to_str(total_entries)} /Root 1 0 R >>\nstartxref\n${U64.to_str(xref_offset)}\n%%EOF\n"

        all_chunks = List.concat(
            built.chunks,
            List.concat([xref_header], List.append(xref_entries, trailer)),
        )
        Str.join_with(all_chunks, "")
    }

    ## Zero-pad a non-negative integer to exactly 10 ASCII digits for PDF xref entries.
    pad_10_digits : U64 -> Str
    pad_10_digits = |n| {
        s = U64.to_str(n)
        slen = Str.count_utf8_bytes(s)
        if slen >= 10 {
            s
        } else {
            Str.concat(Str.join_with(List.repeat("0", 10 - slen), ""), s)
        }
    }

    # =========================================================================
    # Text Normalization, PDF Literal Escaping & Word Wrapping (Wasm32-Safe)
    # =========================================================================

    ## Escape a string for PDF literal text `(...)`:
    ## - `\` -> `\\`, `(` -> `\(`, `)` -> `\)`
    ## - printable ASCII 0x20..0x7E kept verbatim
    ## - tabs normalized to spaces and control bytes stripped
    ## - supported extended WinAnsi glyphs emitted as three-digit octal
    ## - other non-ASCII UTF-8 safely mapped to `?`
    pdf_escape : Str -> Str
    pdf_escape = |text| {
        bytes = Str.to_utf8(text)
        escaped = pdf_escape_loop(bytes, 0, List.len(bytes), [])
        bytes_to_str(escaped)
    }

    pdf_escape_loop : List(U8), U64, U64, List(U8) -> List(U8)
    pdf_escape_loop = |bytes, idx, len, acc| {
        if idx >= len {
            acc
        } else {
            b = byte_at(bytes, idx)
            if b == 92 {
                pdf_escape_loop(bytes, idx + 1, len, List.append(List.append(acc, 92.U8), 92.U8))
            } else if b == 40 {
                pdf_escape_loop(bytes, idx + 1, len, List.append(List.append(acc, 92.U8), 40.U8))
            } else if b == 41 {
                pdf_escape_loop(bytes, idx + 1, len, List.append(List.append(acc, 92.U8), 41.U8))
            } else if b == 9 {
                pdf_escape_loop(bytes, idx + 1, len, List.append(acc, 32.U8))
            } else if b >= 32 and b <= 126 {
                pdf_escape_loop(bytes, idx + 1, len, List.append(acc, b))
            } else if b < 32 or b == 127 {
                pdf_escape_loop(bytes, idx + 1, len, acc)
            } else { match extended_winansi(bytes, idx) {
                Ok(glyph) => {
                    value = glyph.code
                    literal = [92, 48 + value / 64, 48 + value / 8 % 8, 48 + value % 8]
                    pdf_escape_loop(bytes, idx + glyph.width, len, List.concat(acc, literal))
                }
                Err(_) => {
                    width = fallback_width(b)
                    next = if width > 1 { List.append(acc, 63.U8) } else { acc }
                    pdf_escape_loop(bytes, idx + width, len, next)
                }
            } }
        }
    }

    estimate_max_chars : I64, I64 -> U64
    estimate_max_chars = |width_pts, font_size| {
        if width_pts <= 0.I64 or font_size <= 0.I64 {
            1
        } else {
            # Average Helvetica glyph width ~ 0.54 * font_size
            est = (width_pts * 100.I64) / (font_size * 54.I64)
            if est < 1.I64 { 1 } else { I64.to_u64_wrap(est) }
        }
    }

    wrap_text : Str, U64 -> List(Str)
    wrap_text = |text, max_chars| {
        limit = if max_chars == 0 { 1 } else { max_chars }
        bytes = normalize_text_bytes(Str.to_utf8(text))
        words = split_words(bytes, 0, List.len(bytes), [])
        if List.is_empty(words) {
            [""]
        } else {
            wrap_words_loop(words, 0, List.len(words), limit, [], [])
        }
    }

    normalize_text_bytes : List(U8) -> List(U8)
    normalize_text_bytes = |bytes| norm_loop(bytes, 0, List.len(bytes), [])

    norm_loop : List(U8), U64, U64, List(U8) -> List(U8)
    norm_loop = |bytes, idx, len, acc| {
        if idx >= len {
            acc
        } else {
            b = byte_at(bytes, idx)
            if b == 9 or b == 10 or b == 13 {
                norm_loop(bytes, idx + 1, len, List.append(acc, 32.U8))
            } else if b >= 32 and b <= 126 {
                norm_loop(bytes, idx + 1, len, List.append(acc, b))
            } else if b < 32 or b == 127 {
                norm_loop(bytes, idx + 1, len, acc)
            } else { match extended_winansi(bytes, idx) {
                Ok(glyph) => norm_loop(bytes, idx + glyph.width, len,
                    List.concat(acc, List.sublist(bytes, { start: idx, len: glyph.width })))
                Err(_) => {
                    width = fallback_width(b)
                    next = if width > 1 { List.append(acc, 63.U8) } else { acc }
                    norm_loop(bytes, idx + width, len, next)
                }
            } }
        }
    }

    split_words : List(U8), U64, U64, List(List(U8)) -> List(List(U8))
    split_words = |bytes, idx, len, acc| {
        start = skip_sp(bytes, idx, len)
        if start >= len {
            acc
        } else {
            end = find_sp(bytes, start, len)
            w = List.sublist(bytes, { start: start, len: end - start })
            split_words(bytes, end, len, List.append(acc, w))
        }
    }

    skip_sp : List(U8), U64, U64 -> U64
    skip_sp = |bytes, idx, len| {
        if idx >= len { len } else if byte_at(bytes, idx) == 32 { skip_sp(bytes, idx + 1, len) } else { idx }
    }

    find_sp : List(U8), U64, U64 -> U64
    find_sp = |bytes, idx, len| {
        if idx >= len { len } else if byte_at(bytes, idx) == 32 { idx } else { find_sp(bytes, idx + 1, len) }
    }

    wrap_words_loop : List(List(U8)), U64, U64, U64, List(U8), List(Str) -> List(Str)
    wrap_words_loop = |words, idx, len, limit, cur, acc| {
        if idx >= len {
            if List.is_empty(cur) and !List.is_empty(acc) {
                acc
            } else {
                List.append(acc, bytes_to_str(cur))
            }
        } else {
            w = List.get(words, idx) ?? []
            wlen = normalized_glyph_count(w)
            clen = normalized_glyph_count(cur)
            if wlen > limit {
                flushed = if clen > 0 { List.append(acc, bytes_to_str(cur)) } else { acc }
                parts = chunk_bytes(w, 0, List.len(w), limit, [])
                pcount = List.len(parts)
                last_part = List.get(parts, pcount - 1) ?? []
                init_parts = List.map(List.sublist(parts, { start: 0, len: pcount - 1 }), bytes_to_str)
                wrap_words_loop(words, idx + 1, len, limit, last_part, List.concat(flushed, init_parts))
            } else if clen == 0 {
                wrap_words_loop(words, idx + 1, len, limit, w, acc)
            } else if clen + 1 + wlen <= limit {
                joined = List.concat(List.append(cur, 32.U8), w)
                wrap_words_loop(words, idx + 1, len, limit, joined, acc)
            } else {
                wrap_words_loop(words, idx + 1, len, limit, w, List.append(acc, bytes_to_str(cur)))
            }
        }
    }

    chunk_bytes : List(U8), U64, U64, U64, List(List(U8)) -> List(List(U8))
    chunk_bytes = |bytes, start, len, limit, acc| {
        if start >= len {
            acc
        } else {
            end = normalized_prefix_end(bytes, start, len, limit)
            chunk_bytes(bytes, end, len, limit, List.append(acc, List.sublist(bytes, { start: start, len: end - start })))
        }
    }

    truncate_text : Str, U64 -> Str
    truncate_text = |text, max_chars| {
        bytes = normalize_text_bytes(Str.to_utf8(text))
        end = normalized_prefix_end(bytes, 0, List.len(bytes), max_chars)
        bytes_to_str(List.take_first(bytes, end))
    }

    ## Normalize to ASCII and recognized two- or three-byte WinAnsi glyphs.
    normalized_glyph_count : List(U8) -> U64
    normalized_glyph_count = |bytes| List.fold(bytes, 0.U64, |count, byte|
        if byte < 128 or byte == 195 or byte == 226 { count + 1 } else { count })

    normalized_prefix_end : List(U8), U64, U64, U64 -> U64
    normalized_prefix_end = |bytes, start, len, glyphs| {
        if start >= len or glyphs == 0 { start }
        else {
            size = match byte_at(bytes, start) {
                195 => 2
                226 => 3
                _ => 1
            }
            normalized_prefix_end(bytes, start + size, len, glyphs - 1)
        }
    }

    ## PDF Reference 1.7, Appendix D: WinAnsi (Windows code page 1252).
    extended_winansi : List(U8), U64 -> Try({ code : U8, width : U64 }, [Unsupported])
    extended_winansi = |bytes, index| match (byte_at(bytes, index), byte_at(bytes, index + 1)) {
        (195, last) => if last >= 128 and last <= 191 { Ok({ code: last + 64, width: 2 }) }
            else { Err(Unsupported) }
        (226, 128) => match byte_at(bytes, index + 2) {
            147 => Ok({ code: 150, width: 3 }) # en dash
            148 => Ok({ code: 151, width: 3 }) # em dash
            152 => Ok({ code: 145, width: 3 }) # left single quote
            153 => Ok({ code: 146, width: 3 }) # right single quote
            156 => Ok({ code: 147, width: 3 }) # left double quote
            157 => Ok({ code: 148, width: 3 }) # right double quote
            162 => Ok({ code: 149, width: 3 }) # bullet
            166 => Ok({ code: 133, width: 3 }) # ellipsis
            _ => Err(Unsupported)
        }
        _ => Err(Unsupported)
    }

    fallback_width : U8 -> U64
    fallback_width = |byte| if byte >= 192 and byte <= 223 { 2 }
        else if byte >= 224 and byte <= 239 { 3 }
        else if byte >= 240 and byte <= 247 { 4 }
        else { 1 }

    byte_at : List(U8), U64 -> U8
    byte_at = |bytes, idx| List.get(bytes, idx) ?? 0.U8

    bytes_to_str : List(U8) -> Str
    bytes_to_str = |bytes| match Str.from_utf8(bytes) {
        Ok(s) => s
        Err(_) => ""
    }

    # --- Internal verification helpers used by expect tests ---

    find_substring_offset : List(U8), List(U8), U64 -> Try(U64, [NotFound])
    find_substring_offset = |hay, needle, pos| {
        hlen = List.len(hay)
        nlen = List.len(needle)
        if nlen == 0 or pos + nlen > hlen {
            Err(NotFound)
        } else if matches_at(hay, needle, pos, 0, nlen) {
            Ok(pos)
        } else {
            find_substring_offset(hay, needle, pos + 1)
        }
    }

    matches_at : List(U8), List(U8), U64, U64, U64 -> Bool
    matches_at = |hay, needle, pos, i, nlen| {
        if i >= nlen {
            Bool.True
        } else if byte_at(hay, pos + i) == byte_at(needle, i) {
            matches_at(hay, needle, pos, i + 1, nlen)
        } else {
            Bool.False
        }
    }
}

# --- Inline expect tests ---

# PDF literal escaping handles \, (, ), and control/non-ASCII safely
expect Pdf.pdf_escape("a\\b(c)d") == "a\\\\b\\(c\\)d"
expect Pdf.pdf_escape("ok\u(1b)text\tend") == "oktext end"
expect Pdf.pad_10_digits(9) == "0000000009"
expect Pdf.pad_10_digits(123456) == "0000123456"

# Complete PDF 1.4 structural, xref byte-offset, startxref, and /Length verification
expect {
    d = Pdf.doc("Report (v1)", [
        Pdf.heading(2, "Overview"),
        Pdf.paragraph("Pure Roc PDF 1.4 generator with exact xref byte offsets and backslash \\ escaping."),
        Pdf.bullet_list(["First bullet", "Second bullet"]),
        Pdf.numbered_list(["Step one", "Step two"]),
        Pdf.rule,
        Pdf.table(["Item", "Qty"], [["Apples", "4"], ["Pears", "12"]]),
        Pdf.spacer(10.U32),
        Pdf.page_break,
        Pdf.heading(2, "Page Two"),
        Pdf.paragraph("Second page content."),
    ])
    pdf = Pdf.render_str(d)
    bytes = Str.to_utf8(pdf)

    # Check exact positions of objects 1..9 and xref in raw bytes!
    has_header = Pdf.find_substring_offset(bytes, Str.to_utf8("%PDF-1.4\n"), 0) == Ok(0)
    off1 = Pdf.find_substring_offset(bytes, Str.to_utf8("1 0 obj\n"), 0)
    off2 = Pdf.find_substring_offset(bytes, Str.to_utf8("2 0 obj\n"), 0)
    off3 = Pdf.find_substring_offset(bytes, Str.to_utf8("3 0 obj\n"), 0)
    off6 = Pdf.find_substring_offset(bytes, Str.to_utf8("6 0 obj\n"), 0)
    off7 = Pdf.find_substring_offset(bytes, Str.to_utf8("7 0 obj\n"), 0)
    off8 = Pdf.find_substring_offset(bytes, Str.to_utf8("8 0 obj\n"), 0)
    off9 = Pdf.find_substring_offset(bytes, Str.to_utf8("9 0 obj\n"), 0)
    xref_off = Pdf.find_substring_offset(bytes, Str.to_utf8("xref\n0 10\n"), 0)

    offsets_match = match (off1, off2, off3, off6, off7, off8, off9, xref_off) {
        (Ok(o1), Ok(o2), Ok(o3), Ok(o6), Ok(o7), Ok(o8), Ok(o9), Ok(xo)) => {
            s_check = |off| Pdf.find_substring_offset(bytes, Str.to_utf8("${Pdf.pad_10_digits(off)} 00000 n \n"), xo) != Err(NotFound)
            s_check(o1)
            and s_check(o2)
            and s_check(o3)
            and s_check(o6)
            and s_check(o7)
            and s_check(o8)
            and s_check(o9)
            and Pdf.find_substring_offset(bytes, Str.to_utf8("startxref\n${U64.to_str(xo)}\n%%EOF\n"), xo) != Err(NotFound)
        }
        _ => Bool.False
    }

    # Verify /Count 2 (2 pages), exact 20-byte free entry, and exact stream /Length on obj 7!
    stream_len_ok = match off7 {
        Ok(o7) => {
            st_start = Pdf.find_substring_offset(bytes, Str.to_utf8("stream\n"), o7)
            st_end = Pdf.find_substring_offset(bytes, Str.to_utf8("\nendstream"), o7)
            match (st_start, st_end) {
                (Ok(ss), Ok(se)) => {
                    actual_len = se - (ss + 7)
                    Pdf.find_substring_offset(bytes, Str.to_utf8("<< /Length ${U64.to_str(actual_len)} >>"), o7) == Ok(o7 + 8)
                }
                _ => Bool.False
            }
        }
        Err(_) => Bool.False
    }

    has_header
    and offsets_match
    and stream_len_ok
    and Pdf.find_substring_offset(bytes, Str.to_utf8("/Count 2 >>"), 0) != Err(NotFound)
    and Pdf.find_substring_offset(bytes, Str.to_utf8("0000000000 65535 f \n"), 0) != Err(NotFound)
    and Pdf.find_substring_offset(bytes, Str.to_utf8("(Report \\(v1\\)) Tj"), 0) != Err(NotFound)
    and Pdf.find_substring_offset(bytes, Str.to_utf8("\\\\ escaping."), 0) != Err(NotFound)
}

# A4 size and automatic multi-page overflow pagination
expect {
    many = List.repeat(Pdf.paragraph("Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut labore et dolore magna aliqua."), 30)
    d = Pdf.doc_with_size("Overflow", Pdf.a4, 54.U32, many)
    pdf = Pdf.render_str(d)
    Str.contains(pdf, "/MediaBox [0 0 595 842]")
    and (Str.contains(pdf, "/Count 2 >>") or Str.contains(pdf, "/Count 3 >>"))
    and Str.ends_with(pdf, "%%EOF\n")
}

# render_bytes matches render_str byte-for-byte and empty doc still yields valid 1-page PDF
expect {
    empty = Pdf.doc("", [])
    raw = Pdf.render_bytes(empty)
    s = Pdf.render_str(empty)
    List.len(raw) == Str.count_utf8_bytes(s) and Str.contains(s, "/Count 1 >>")
}

expect Pdf.wrap_text("ééé", 2) == ["éé", "é"]
expect Pdf.truncate_text("éÿ", 1) == "é"

expect Pdf.wrap_text("“…”", 2) == ["“…", "”"]
expect Pdf.truncate_text("“é", 1) == "“"
