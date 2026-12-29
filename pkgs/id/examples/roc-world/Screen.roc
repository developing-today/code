## Styled character-grid projection helper for Plaza ABI v1 worlds (`ABI.md`).
##
## `render_json` and `render_rows_json` emit the UTF-8 screen JSON document
## returned by `plaza_view` and `plaza_layout`:
## `{"kind":"screen","version":1,"width":<u64>,"height":<u64>,"rows":[...],"styles":[[...]]}`.
##
## Exposed by `platform.roc`, `platform-pure.roc`, `platform-no-caps.roc`,
## and `package.roc`; mirrored for non-Roc guests in `../zig-sdk/src/screen.zig`
## and `../rust-world/src/screen.rs`.
import RocGrid
Screen := {
    width : U64,
    height : U64,
    cells : List({ ch : Str, fg : U8, bg : U8, bold : Bool }),
}.{
    ## A blank screen of `width` by `height` cells, every cell a space in the default style.
    new : U64, U64 -> Screen
    new = |width, height| {
        width: width,
        height: height,
        cells: List.repeat({ ch: " ", fg: 0, bg: 0, bold: Bool.False }, width * height),
    }

    ## Half-open integer range `[start, end)`. Returns `[]` when `end <= start`
    ## instead of underflowing `U64`.
    range : U64, U64 -> List(U64)
    range = |start, end| {
        if end <= start {
            []
        } else {
            List.map_with_index(List.repeat(0, end - start), |_, i| start + i)
        }
    }

    ## Split text into one string per Unicode scalar value.
    chars : Str -> List(Str)
    chars = |text| split_chars(Str.to_utf8(text))

    split_chars : List(U8) -> List(Str)
    split_chars = |bytes| {
        split = List.fold(bytes, { done: [], current: [] }, |acc, byte| {
            if byte >= 128 and byte < 192 {
                { done: acc.done, current: List.append(acc.current, byte) }
            } else if List.is_empty(acc.current) {
                { done: acc.done, current: [byte] }
            } else {
                { done: List.append(acc.done, acc.current), current: [byte] }
            }
        })
        all = if List.is_empty(split.current) { split.done } else { List.append(split.done, split.current) }
        List.map(all, bytes_to_str)
    }

    bytes_to_str : List(U8) -> Str
    bytes_to_str = |bytes| match Str.from_utf8(bytes) {
        Ok(text) => text
        Err(_) => "?"
    }

    ## Write `text` starting at column `x` of row `y`, clipped to the screen.
    put_text : Screen, U64, U64, Str, { fg : U8, bg : U8, bold : Bool } -> Screen
    put_text = |screen, x, y, text, style| {
        List.fold(chars(text), { screen: screen, column: x }, |acc, ch| {
            column = acc.column
            next = if column < acc.screen.width and y < acc.screen.height {
                index = y * acc.screen.width + column
                cell = { ch: ch, fg: style.fg, bg: style.bg, bold: style.bold }
                match List.set(acc.screen.cells, index, cell) {
                    Ok(cells) => { width: acc.screen.width, height: acc.screen.height, cells: cells }
                    Err(_) => acc.screen
                }
            } else {
                acc.screen
            }
            { screen: next, column: column + 1 }
        }).screen
    }

    ## Replace one row's cells from `x` with `cells`, each carrying its own
    ## style, clipped to the screen. One list update per row instead of one per
    ## cell, which keeps row-oriented redraws cheap.
    put_row : Screen, U64, U64, List({ ch : Str, fg : U8, bg : U8, bold : Bool }) -> Screen
    put_row = |screen, y, x, cells| {
        if y >= screen.height {
            screen
        } else {
            List.fold_with_index(cells, { width: screen.width, height: screen.height, cells: screen.cells }, |acc, cell, offset| {
                column = x + offset
                if column < acc.width {
                    index = y * acc.width + column
                    match List.set(acc.cells, index, cell) {
                        Ok(updated) => { width: acc.width, height: acc.height, cells: updated }
                        Err(_) => acc
                    }
                } else {
                    acc
                }
            })
        }
    }

    ## Draw every cell of `grid` at (`x`, `y`) through `glyph`, with one style
    ## for the whole grid. Cells outside the screen are clipped.
    put_grid : Screen, U64, U64, RocGrid, (U8 -> Str), { fg : U8, bg : U8, bold : Bool } -> Screen
    put_grid = |screen, x, y, grid, glyph, style| {
        dims = RocGrid.dimensions(grid)
        List.fold(range(0, dims.height), screen, |acc, gy| {
            cells = List.map(range(0, dims.width), |gx| {
                { ch: glyph(RocGrid.get(grid, gx, gy, 32)), fg: style.fg, bg: style.bg, bold: style.bold }
            })
            put_row(acc, y + gy, x, cells)
        })
    }

    ## Fill the rectangle at (`x`, `y`) of size `w` by `h` with `ch` and `style`.
    ## Parses the fill glyph once and writes one clipped row slice per row.
    fill : Screen, U64, U64, U64, U64, Str, { fg : U8, bg : U8, bold : Bool } -> Screen
    fill = |screen, x, y, w, h, ch, style| {
        if w == 0 or h == 0 or x >= screen.width or y >= screen.height {
            screen
        } else {
            glyph = List.get(chars(ch), 0) ?? " "
            avail_w = screen.width - x
            avail_h = screen.height - y
            draw_w = if w < avail_w { w } else { avail_w }
            draw_h = if h < avail_h { h } else { avail_h }
            row_cells = List.repeat({ ch: glyph, fg: style.fg, bg: style.bg, bold: style.bold }, draw_w)
            List.fold(range(0, draw_h), screen, |acc, row| put_row(acc, y + row, x, row_cells))
        }
    }

    ## A horizontal line of `ch` from (`x`, `y`), `w` cells wide.
    rule : Screen, U64, U64, U64, Str, { fg : U8, bg : U8, bold : Bool } -> Screen
    rule = |screen, x, y, w, ch, style| fill(screen, x, y, w, 1, ch, style)

    ## Draw an ASCII border around the rectangle at (`x`, `y`) of size `w` by `h`,
    ## with `title` written into the top edge.
    boxed : Screen, U64, U64, U64, U64, Str -> Screen
    boxed = |screen, x, y, w, h, title| {
        plain = { fg: 0, bg: 0, bold: Bool.False }
        if w < 2 or h < 2 {
            screen
        } else {
            inner = Str.join_with(List.repeat("-", w - 2), "")
            top = put_text(screen, x, y, Str.concat("+", Str.concat(inner, "+")), plain)
            titled = put_text(top, x + 2, y, title, plain)
            sides = List.fold(range(y + 1, y + h - 1), titled, |acc, row| {
                with_left = put_text(acc, x, row, "|", plain)
                put_text(with_left, x + w - 1, row, "|", plain)
            })
            put_text(sides, x, y + h - 1, Str.concat("+", Str.concat(inner, "+")), plain)
        }
    }

    ## The screen as plain text: rows joined by newlines, styles dropped.
    render_plain : Screen -> Str
    render_plain = |screen| {
        lines = List.map(range(0, screen.height), |row| row_text(screen, row))
        Str.join_with(lines, "\n")
    }

    ## A portable, versioned screen document for SSH and browser presenters.
    ## The host validates the document and derives a bounded cell grid. Plain
    ## text views remain supported for programs that do not use this function.
    render_json : Screen -> Str
    render_json = |screen| {
        rows = List.map(range(0, screen.height), |row| json_quote(row_text(screen, row)))
        styles = List.map(range(0, screen.height), |row| row_styles_json(screen, row))
        document_json(screen.width, screen.height, Str.join_with(rows, ","), Str.join_with(styles, ","))
    }

    document_json : U64, U64, Str, Str -> Str
    document_json = |width, height, row_json, styles_json| {
        prefix = Str.concat("{\"kind\":\"screen\",\"version\":1,\"width\":", width.to_str())
        with_height = Str.concat(prefix, Str.concat(",\"height\":", height.to_str()))
        with_rows = Str.concat(with_height, Str.concat(",\"rows\":[", Str.concat(row_json, "]")))
        Str.concat(with_rows, Str.concat(",\"styles\":[", Str.concat(styles_json, "]}")))
    }

    ## The same document as `render_json`, built from whole rows instead of a
    ## cell list. Each entry of `rows` is one screen row: pieces of text with
    ## one style each, laid end to end. A row is padded with spaces to `width`
    ## columns and cut off at it; missing rows are blank and rows past
    ## `height` are dropped. A column is one Unicode scalar value, as in
    ## `chars`. Adjacent pieces with equal styles merge, and the default style
    ## (all zero) writes no span, so the output matches `render_json` for the
    ## same picture. Cost grows with the number of pieces, not the number of
    ## cells, so prefer a few long pieces per row to one piece per cell.
    render_rows_json : U64, U64, List(List({ text : Str, style : { fg : U8, bg : U8, bold : Bool } })) -> Str
    render_rows_json = |width, height, rows| {
        built = List.map(range(0, height), |row| {
            pieces = match List.get(rows, row) {
                Ok(found) => found
                Err(_) => []
            }
            build_row(width, pieces)
        })
        texts = List.map(built, |row| json_quote(row.text))
        styles = List.map(built, |row| Str.concat("[", Str.concat(Str.join_with(row.spans, ","), "]")))
        document_json(width, height, Str.join_with(texts, ","), Str.join_with(styles, ","))
    }

    ## One row of `render_rows_json`: its padded text and its style spans.
    build_row : U64, List({ text : Str, style : { fg : U8, bg : U8, bold : Bool } }) -> { text : Str, spans : List(Str) }
    build_row = |width, pieces| {
        start = { text: "", spans: [], x: 0, run_x: 0, run_len: 0, fg: 0, bg: 0, bold: Bool.False }
        done = List.fold(pieces, start, |acc, piece| {
            fitted = fit(piece.text, width - acc.x)
            style = piece.style
            if fitted.columns == 0 {
                acc
            } else if acc.run_len > 0 and style.fg == acc.fg and style.bg == acc.bg and style.bold == acc.bold {
                { text: Str.concat(acc.text, fitted.text), spans: acc.spans, x: acc.x + fitted.columns, run_x: acc.run_x, run_len: acc.run_len + fitted.columns, fg: acc.fg, bg: acc.bg, bold: acc.bold }
            } else {
                spans = close_run(acc.spans, acc.run_x, acc.run_len, acc.fg, acc.bg, acc.bold)
                { text: Str.concat(acc.text, fitted.text), spans: spans, x: acc.x + fitted.columns, run_x: acc.x, run_len: fitted.columns, fg: style.fg, bg: style.bg, bold: style.bold }
            }
        })
        padding = Str.join_with(List.repeat(" ", width - done.x), "")
        {
            text: Str.concat(done.text, padding),
            spans: close_run(done.spans, done.run_x, done.run_len, done.fg, done.bg, done.bold),
        }
    }

    ## `text` cut to at most `room` columns, with the columns it kept.
    ## The text is only read through its bytes: using a `Str` again after
    ## `Str.to_utf8` consumed it corrupts memory in the wasm backend.
    fit : Str, U64 -> { text : Str, columns : U64 }
    fit = |text, room| {
        bytes = Str.to_utf8(text)
        columns = List.count_if(bytes, |byte| byte < 128 or byte >= 192)
        if columns <= room {
            { text: bytes_to_str(bytes), columns: columns }
        } else {
            { text: Str.join_with(List.take_first(split_chars(bytes), room), ""), columns: room }
        }
    }

    ## Append the span of a finished run, unless it is empty or default-styled.
    close_run : List(Str), U64, U64, U8, U8, Bool -> List(Str)
    close_run = |spans, x, length, fg, bg, bold| {
        if length == 0 or (fg == 0 and bg == 0 and bold == Bool.False) {
            spans
        } else {
            List.append(spans, style_span_json(x, length, fg, bg, bold))
        }
    }

    ## The top or bottom edge of a box `w` columns wide: `+---+`, with `title`
    ## written over it from the third column and cut off before the corner.
    ## Use it with `render_rows_json` where `boxed` would need a cell list.
    box_edge : U64, Str -> Str
    box_edge = |w, title| {
        if w < 2 {
            ""
        } else {
            edge = chars(Str.concat("+", Str.concat(Str.join_with(List.repeat("-", w - 2), ""), "+")))
            if w < 4 or title == "" {
                Str.join_with(edge, "")
            } else {
                label = List.take_first(chars(title), w - 3)
                tail = List.drop_first(edge, 2 + List.len(label))
                Str.join_with(List.concat(List.concat(List.take_first(edge, 2), label), tail), "")
            }
        }
    }

    json_quote : Str -> Str
    json_quote = |text| {
        # Read the text only through its bytes: using `text` again after
        # `Str.to_utf8` consumed it corrupts memory in the wasm backend.
        bytes = Str.to_utf8(text)
        if List.any(bytes, |byte| byte == 34 or byte == 92 or byte < 32) {
            Str.concat("\"", Str.concat(escape_bytes(bytes), "\""))
        } else {
            Str.concat("\"", Str.concat(bytes_to_str(bytes), "\""))
        }
    }

    escape_bytes : List(U8) -> Str
    escape_bytes = |bytes| {
        escaped = List.fold(bytes, [], |out, byte| {
            next = if byte == 34 {
                [92, 34]
            } else if byte == 92 {
                [92, 92]
            } else if byte == 8 {
                [92, 98]
            } else if byte == 9 {
                [92, 116]
            } else if byte == 10 {
                [92, 110]
            } else if byte == 12 {
                [92, 102]
            } else if byte == 13 {
                [92, 114]
            } else if byte < 32 {
                [92, 117, 48, 48, hex_digit(byte / 16), hex_digit(byte % 16)]
            } else {
                [byte]
            }
            List.fold(next, out, |acc, value| List.append(acc, value))
        })
        bytes_to_str(escaped)
    }

    hex_digit : U8 -> U8
    hex_digit = |value| if value < 10 { 48 + value } else { 87 + value }

    row_styles_json : Screen, U64 -> Str
    row_styles_json = |screen, row| {
        start = row * screen.width
        cells = List.sublist(screen.cells, { start: start, len: screen.width })
        indexed = List.map_with_index(cells, |cell, column| { cell: cell, column: column })
        result = List.fold(indexed, {
            out: [],
            start: 0,
            length: 0,
            fg: 0,
            bg: 0,
            bold: Bool.False,
        }, |acc, item| {
            cell = item.cell
            same = cell.fg == acc.fg and cell.bg == acc.bg and cell.bold == acc.bold
            if acc.length == 0 {
                { out: acc.out, start: item.column, length: 1, fg: cell.fg, bg: cell.bg, bold: cell.bold }
            } else if same {
                { out: acc.out, start: acc.start, length: acc.length + 1, fg: acc.fg, bg: acc.bg, bold: acc.bold }
            } else {
                out = if acc.fg == 0 and acc.bg == 0 and acc.bold == Bool.False {
                    acc.out
                } else {
                    List.append(acc.out, style_span_json(acc.start, acc.length, acc.fg, acc.bg, acc.bold))
                }
                { out: out, start: item.column, length: 1, fg: cell.fg, bg: cell.bg, bold: cell.bold }
            }
        })
        spans = if result.length == 0 or (result.fg == 0 and result.bg == 0 and result.bold == Bool.False) {
            result.out
        } else {
            List.append(result.out, style_span_json(result.start, result.length, result.fg, result.bg, result.bold))
        }
        Str.concat("[", Str.concat(Str.join_with(spans, ","), "]"))
    }

    style_span_json : U64, U64, U8, U8, Bool -> Str
    style_span_json = |x, length, fg, bg, bold| {
        bold_json = if bold { "true" } else { "false" }
        prefix = Str.concat("{\"x\":", x.to_str())
        with_length = Str.concat(prefix, Str.concat(",\"length\":", length.to_str()))
        with_fg = Str.concat(with_length, Str.concat(",\"fg\":", fg.to_str()))
        with_bg = Str.concat(with_fg, Str.concat(",\"bg\":", bg.to_str()))
        Str.concat(with_bg, Str.concat(",\"bold\":", Str.concat(bold_json, "}")))
    }

    row_text : Screen, U64 -> Str
    row_text = |screen, row| {
        start = row * screen.width
        cells = List.sublist(screen.cells, { start: start, len: screen.width })
        Str.join_with(List.map(cells, |cell| cell.ch), "")
    }

    ## The screen as ANSI terminal output: home the cursor, then each row with
    ## SGR codes wherever the style changes. Rows end with CRLF for raw terminals.
    render_ansi : Screen -> Str
    render_ansi = |screen| {
        lines = List.map(range(0, screen.height), |row| ansi_row(screen, row))
        Str.concat("\u(1b)[H", Str.join_with(lines, "\r\n"))
    }

    ansi_row : Screen, U64 -> Str
    ansi_row = |screen, row| {
        start = row * screen.width
        cells = List.sublist(screen.cells, { start: start, len: screen.width })
        pieces = List.fold(cells, { out: "", style: "" }, |acc, cell| {
            style = sgr(cell.fg, cell.bg, cell.bold)
            if style == acc.style {
                { out: Str.concat(acc.out, cell.ch), style: acc.style }
            } else {
                { out: Str.concat(acc.out, Str.concat("\u(1b)[0m", Str.concat(style, cell.ch))), style: style }
            }
        })
        Str.concat(pieces.out, "\u(1b)[0m")
    }

    sgr : U8, U8, Bool -> Str
    sgr = |fg, bg, bold| {
        weight = if bold { "\u(1b)[1m" } else { "" }
        foreground = if fg == 0 { "" } else { "\u(1b)[38;5;${U8.to_str(fg)}m" }
        background = if bg == 0 { "" } else { "\u(1b)[48;5;${U8.to_str(bg)}m" }
        Str.concat(weight, Str.concat(foreground, background))
    }

    ## The cells of `next` that differ from `prev`, in row-major order, each
    ## with its position and its new content. This is the shared currency of
    ## the incremental presenters in `Term`: a painter writes exactly these
    ## cells and nothing else. Frames of different sizes diff as if the
    ## smaller were blank-padded to the larger, so a resize reports the
    ## cells the new geometry changes; a host that sees a size change in
    ## the diff should still prefer a full repaint.
    diff_cells : Screen, Screen -> List({ x : U64, y : U64, ch : Str, fg : U8, bg : U8, bold : Bool })
    diff_cells = |prev, next| {
        width = if prev.width > next.width { prev.width } else { next.width }
        height = if prev.height > next.height { prev.height } else { next.height }
        blank = { ch: " ", fg: 0, bg: 0, bold: Bool.False }
        List.fold(range(0, width * height), [], |acc, index| {
            x = index % width
            y = index / width
            before = cell_or(prev, x, y, blank)
            after = cell_or(next, x, y, blank)
            if before == after {
                acc
            } else {
                List.append(acc, { x: x, y: y, ch: after.ch, fg: after.fg, bg: after.bg, bold: after.bold })
            }
        })
    }

    ## The screen's size, for presenters that track frame geometry
    ## without depending on the cell list's layout.
    dimensions : Screen -> { width : U64, height : U64 }
    dimensions = |screen| { width: screen.width, height: screen.height }

    ## True when (`x`, `y`) lies strictly inside the screen's cell grid.
    in_bounds : Screen, U64, U64 -> Bool
    in_bounds = |screen, x, y| x < screen.width and y < screen.height

    ## Reset every cell to a default-styled space while preserving dimensions.
    clear : Screen -> Screen
    clear = |screen| new(screen.width, screen.height)

    cell_or : Screen, U64, U64, { ch : Str, fg : U8, bg : U8, bold : Bool } -> { ch : Str, fg : U8, bg : U8, bold : Bool }
    cell_or = |screen, x, y, fallback| {
        if x < screen.width and y < screen.height {
            match List.get(screen.cells, y * screen.width + x) {
                Ok(cell) => cell
                Err(_) => fallback
            }
        } else {
            fallback
        }
    }
}

expect Screen.chars("ab") == ["a", "b"]
expect Screen.chars("h\u(e9)") == ["h", "\u(e9)"]
expect Screen.range(2, 5) == [2, 3, 4]
expect Screen.render_plain(Screen.put_text(Screen.new(4, 2), 1, 0, "hi", { fg: 0, bg: 0, bold: Bool.False })) == " hi \n    "
expect Screen.render_plain(Screen.put_text(Screen.new(3, 1), 2, 0, "abc", { fg: 0, bg: 0, bold: Bool.False })) == "  a"
expect Screen.render_plain(Screen.boxed(Screen.new(6, 3), 0, 0, 6, 3, "t")) == "+-t--+\n|    |\n+----+"
expect Screen.render_json(Screen.put_text(Screen.new(2, 1), 0, 0, "ok", { fg: 0, bg: 0, bold: Bool.False })) == "{\"kind\":\"screen\",\"version\":1,\"width\":2,\"height\":1,\"rows\":[\"ok\"],\"styles\":[[]]}"
expect Screen.render_json(Screen.put_text(Screen.new(3, 1), 0, 0, "abc", { fg: 196, bg: 0, bold: Bool.True })) == "{\"kind\":\"screen\",\"version\":1,\"width\":3,\"height\":1,\"rows\":[\"abc\"],\"styles\":[[{\"x\":0,\"length\":3,\"fg\":196,\"bg\":0,\"bold\":true}]]}"
expect Screen.json_quote("a\"\\\n") == "\"a\\\"\\\\\\n\""
expect Screen.render_rows_json(4, 1, [[{ text: "ab", style: { fg: 0, bg: 0, bold: Bool.False } }]]) == "{\"kind\":\"screen\",\"version\":1,\"width\":4,\"height\":1,\"rows\":[\"ab  \"],\"styles\":[[]]}"
expect Screen.render_rows_json(3, 2, [[{ text: "a", style: { fg: 196, bg: 0, bold: Bool.True } }, { text: "bc", style: { fg: 196, bg: 0, bold: Bool.True } }]]) == "{\"kind\":\"screen\",\"version\":1,\"width\":3,\"height\":2,\"rows\":[\"abc\",\"   \"],\"styles\":[[{\"x\":0,\"length\":3,\"fg\":196,\"bg\":0,\"bold\":true}],[]]}"
expect Screen.render_rows_json(3, 1, [[{ text: "a\"", style: { fg: 0, bg: 0, bold: Bool.False } }, { text: "xyz", style: { fg: 2, bg: 0, bold: Bool.False } }]]) == "{\"kind\":\"screen\",\"version\":1,\"width\":3,\"height\":1,\"rows\":[\"a\\\"x\"],\"styles\":[[{\"x\":2,\"length\":1,\"fg\":2,\"bg\":0,\"bold\":false}]]}"
expect Screen.box_edge(8, "ti") == "+-ti---+"
expect Screen.box_edge(6, "toolong") == "+-too+"
expect Screen.box_edge(4, "") == "+--+"
expect Screen.dimensions(Screen.new(4, 2)) == { width: 4, height: 2 }
expect Screen.diff_cells(Screen.new(2, 1), Screen.new(2, 1)) == []
expect Screen.diff_cells(Screen.new(3, 1), Screen.put_text(Screen.new(3, 1), 1, 0, "x", { fg: 0, bg: 0, bold: Bool.False })) == [{ x: 1, y: 0, ch: "x", fg: 0, bg: 0, bold: Bool.False }]
expect Screen.diff_cells(Screen.put_text(Screen.new(2, 1), 0, 0, "ab", { fg: 0, bg: 0, bold: Bool.False }), Screen.new(2, 1)) == [{ x: 0, y: 0, ch: " ", fg: 0, bg: 0, bold: Bool.False }, { x: 1, y: 0, ch: " ", fg: 0, bg: 0, bold: Bool.False }]
expect Screen.diff_cells(Screen.new(2, 1), Screen.put_text(Screen.new(2, 1), 0, 0, "a", { fg: 196, bg: 0, bold: Bool.True })) == [{ x: 0, y: 0, ch: "a", fg: 196, bg: 0, bold: Bool.True }]
expect Screen.range(5, 2) == []
expect Screen.range(3, 3) == []
expect Screen.in_bounds(Screen.new(4, 2), 3, 1)
expect !Screen.in_bounds(Screen.new(4, 2), 4, 1)
expect !Screen.in_bounds(Screen.new(4, 2), 0, 2)
expect Screen.render_plain(Screen.fill(Screen.new(4, 2), 1, 0, 2, 2, "#", { fg: 0, bg: 0, bold: Bool.False })) == " ## \n ## "
expect Screen.render_plain(Screen.fill(Screen.new(3, 2), 2, 1, 5, 5, "XY", { fg: 0, bg: 0, bold: Bool.False })) == "   \n  X"
expect Screen.render_plain(Screen.fill(Screen.new(3, 1), 0, 0, 2, 1, "", { fg: 0, bg: 0, bold: Bool.False })) == "   "
expect Screen.render_plain(Screen.clear(Screen.put_text(Screen.new(3, 1), 0, 0, "abc", { fg: 0, bg: 0, bold: Bool.False }))) == "   "
