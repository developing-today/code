## Pure column-budget line-wrapping metrics for deterministic CLI, TUI, and canvas text layout.
LineWrap := {}.{
    Step : {
        wrapped : Bool,
        column : U64,
    }

    ## True when a span of `len` columns fits within a positive `width` budget.
    fits_width : U64, U64 -> Bool
    fits_width = |len, width| width > 0 and len <= width

    ## Clamp a cursor column into `[0, width]`.
    clamp_column : U64, U64 -> U64
    clamp_column = |col, width| if col > width { width } else { col }

    ## Remaining columns available on the current line after `col`.
    remaining_columns : U64, U64 -> U64
    remaining_columns = |col, width| if col >= width { 0 } else { width - col }

    ## Number of wrapped lines needed to display `len` columns at `width` columns per line.
    line_count_for_len : U64, U64 -> Try(U64, [ZeroWidth])
    line_count_for_len = |len, width| {
        if width == 0 {
            Err(ZeroWidth)
        } else if len == 0 {
            Ok(1)
        } else {
            Ok((len + width - 1) / width)
        }
    }

    ## True when a word of `word_len` columns can be placed on the current line
    ## starting at `col` (including a single space separator when `col > 0`).
    can_append_word : U64, U64, U64 -> Bool
    can_append_word = |col, word_len, width| {
        if width == 0 {
            Bool.False
        } else if col == 0 {
            word_len <= width
        } else {
            col + 1 + word_len <= width
        }
    }

    ## Advance line column state when placing a word of `word_len` into a line of `width`.
    next_column_after_word : U64, U64, U64 -> Try(Step, [ZeroWidth])
    next_column_after_word = |col, word_len, width| {
        if width == 0 {
            Err(ZeroWidth)
        } else if col == 0 {
            Ok({ wrapped: Bool.False, column: clamp_column(word_len, width) })
        } else if col + 1 + word_len <= width {
            Ok({ wrapped: Bool.False, column: col + 1 + word_len })
        } else {
            Ok({ wrapped: Bool.True, column: clamp_column(word_len, width) })
        }
    }

    ## Number of trailing pad spaces needed to fill a line of `width` from `col`.
    pad_columns : U64, U64 -> U64
    pad_columns = |col, width| remaining_columns(col, width)
}

expect LineWrap.fits_width(10, 10) == Bool.True
expect LineWrap.fits_width(11, 10) == Bool.False
expect LineWrap.fits_width(0, 0) == Bool.False
expect LineWrap.clamp_column(15, 10) == 10
expect LineWrap.remaining_columns(4, 10) == 6
expect LineWrap.remaining_columns(12, 10) == 0
expect LineWrap.line_count_for_len(0, 80) == Ok(1)
expect LineWrap.line_count_for_len(80, 80) == Ok(1)
expect LineWrap.line_count_for_len(81, 80) == Ok(2)
expect LineWrap.line_count_for_len(10, 0) == Err(ZeroWidth)
expect LineWrap.can_append_word(0, 5, 10) == Bool.True
expect LineWrap.can_append_word(5, 4, 10) == Bool.True
expect LineWrap.can_append_word(5, 5, 10) == Bool.False
expect LineWrap.next_column_after_word(5, 4, 10) == Ok({ wrapped: Bool.False, column: 10 })
expect LineWrap.next_column_after_word(5, 5, 10) == Ok({ wrapped: Bool.True, column: 5 })
expect LineWrap.next_column_after_word(0, 12, 10) == Ok({ wrapped: Bool.False, column: 10 })
expect LineWrap.next_column_after_word(0, 4, 0) == Err(ZeroWidth)
expect LineWrap.pad_columns(7, 10) == 3
