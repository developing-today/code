## Pure line-oriented stdio command parser and escape-free formatter.
##
## Guarantees zero `0x1B` (ESC) and zero C0/C1 control characters in all
## sanitized output, producing lines compatible with `roc-stdio`,
## `DisplayMode::Text` (`world_presentation.rs`), and `roc-web-wasm`.
##
## All byte operations avoid reusing a `Str` after `Str.to_utf8` and avoid
## positional `List.get` on `Str.split_on` results (pinned nightly wasm32 rules).

##
## ABI contract (`ABI.md`): `Line` is a pure Roc platform module (not a
## runtime capability provider) formatting UTF-8 text returned across
## `plaza_view` / `plaza_layout` and parsing UTF-8 command input.
## Exposed by `platform.roc`, `platform-pure.roc`, and `package.roc`;
## omitted from `platform-no-caps.roc` (reduced negative-test fixture).

Line := {}.{
    Param : { key : Str, value : Str }

    Command : {
        raw : Str,
        command : Str,
        is_slash : Bool,
        args : List(Str),
        params : List(Param),
    }
    ## Default and maximum widths matching `world_presentation.rs`.
    default_width : U64
    default_width = 80

    max_width : U64
    max_width = 120

    max_lines : U64
    max_lines = 1000

    ## Strip ANSI escape sequences (CSI, OSC, DCS/APC/PM/SOS, 2-byte ESC) and
    ## all C0 (0x00..0x1F), DEL (0x7F), and UTF-8 C1 (U+0080..U+009F) control
    ## bytes. Horizontal tabs (0x09) normalize to a single space (0x20).
    ## Valid multi-byte UTF-8 sequences (e.g. box drawing, halfblocks) are kept.
    sanitize : Str -> Str
    sanitize = |text| {
        bytes = Str.to_utf8(text)
        clean = sanitize_loop(bytes, 0, List.len(bytes), [])
        bytes_to_str(clean)
    }

    sanitize_loop : List(U8), U64, U64, List(U8) -> List(U8)
    sanitize_loop = |bytes, idx, len, acc| {
        if idx >= len {
            acc
        } else {
            b = byte_at(bytes, idx)
            if b == 27 {
                next_idx = skip_escape(bytes, idx + 1, len)
                sanitize_loop(bytes, next_idx, len, acc)
            } else if b == 9 {
                sanitize_loop(bytes, idx + 1, len, List.append(acc, 32))
            } else if b < 32 or b == 127 {
                sanitize_loop(bytes, idx + 1, len, acc)
            } else if b < 128 {
                sanitize_loop(bytes, idx + 1, len, List.append(acc, b))
            } else if b == 194 {
                # 0xC2: U+0080..U+009F are C1 control chars (second byte 0x80..0x9F)
                if idx + 1 < len {
                    b2 = byte_at(bytes, idx + 1)
                    if b2 >= 128 and b2 <= 159 {
                        sanitize_loop(bytes, idx + 2, len, acc)
                    } else if b2 >= 160 and b2 <= 191 {
                        sanitize_loop(bytes, idx + 2, len, List.append(List.append(acc, b), b2))
                    } else {
                        sanitize_loop(bytes, idx + 1, len, acc)
                    }
                } else {
                    sanitize_loop(bytes, idx + 1, len, acc)
                }
            } else if b >= 195 and b <= 223 {
                if idx + 1 < len {
                    b2 = byte_at(bytes, idx + 1)
                    if is_utf8_cont(b2) {
                        sanitize_loop(bytes, idx + 2, len, List.append(List.append(acc, b), b2))
                    } else {
                        sanitize_loop(bytes, idx + 1, len, acc)
                    }
                } else {
                    sanitize_loop(bytes, idx + 1, len, acc)
                }
            } else if b >= 224 and b <= 239 {
                if idx + 2 < len {
                    b2 = byte_at(bytes, idx + 1)
                    b3 = byte_at(bytes, idx + 2)
                    if is_utf8_cont(b2) and is_utf8_cont(b3) {
                        acc1 = List.append(List.append(List.append(acc, b), b2), b3)
                        sanitize_loop(bytes, idx + 3, len, acc1)
                    } else {
                        sanitize_loop(bytes, idx + 1, len, acc)
                    }
                } else {
                    sanitize_loop(bytes, idx + 1, len, acc)
                }
            } else if b >= 240 and b <= 244 {
                if idx + 3 < len {
                    b2 = byte_at(bytes, idx + 1)
                    b3 = byte_at(bytes, idx + 2)
                    b4 = byte_at(bytes, idx + 3)
                    if is_utf8_cont(b2) and is_utf8_cont(b3) and is_utf8_cont(b4) {
                        acc1 = List.append(List.append(List.append(List.append(acc, b), b2), b3), b4)
                        sanitize_loop(bytes, idx + 4, len, acc1)
                    } else {
                        sanitize_loop(bytes, idx + 1, len, acc)
                    }
                } else {
                    sanitize_loop(bytes, idx + 1, len, acc)
                }
            } else {
                sanitize_loop(bytes, idx + 1, len, acc)
            }
        }
    }

    is_utf8_cont : U8 -> Bool
    is_utf8_cont = |b| b >= 128 and b <= 191

    skip_escape : List(U8), U64, U64 -> U64
    skip_escape = |bytes, idx, len| {
        if idx >= len {
            len
        } else {
            b = byte_at(bytes, idx)
            if b == 91 {
                # CSI: ESC [ ... final byte 0x40..0x7E
                skip_csi(bytes, idx + 1, len)
            } else if b == 93 or b == 80 or b == 88 or b == 94 or b == 95 {
                # OSC (]), DCS (P), SOS (X), PM (^), APC (_): terminated by BEL (7) or ST (ESC \)
                skip_st_or_bel(bytes, idx + 1, len)
            } else if b >= 32 and b <= 47 {
                # Intermediate bytes 0x20..0x2F followed by final byte 0x30..0x7E
                skip_esc_intermediate(bytes, idx + 1, len)
            } else if b >= 48 and b <= 126 {
                # Single-byte ESC sequence (e.g., ESC c, ESC 7, ESC M)
                idx + 1
            } else {
                idx
            }
        }
    }

    skip_csi : List(U8), U64, U64 -> U64
    skip_csi = |bytes, idx, len| {
        if idx >= len {
            len
        } else {
            b = byte_at(bytes, idx)
            if b >= 64 and b <= 126 {
                idx + 1
            } else {
                skip_csi(bytes, idx + 1, len)
            }
        }
    }

    skip_st_or_bel : List(U8), U64, U64 -> U64
    skip_st_or_bel = |bytes, idx, len| {
        if idx >= len {
            len
        } else {
            b = byte_at(bytes, idx)
            if b == 7 {
                idx + 1
            } else if b == 27 and idx + 1 < len and byte_at(bytes, idx + 1) == 92 {
                idx + 2
            } else {
                skip_st_or_bel(bytes, idx + 1, len)
            }
        }
    }

    skip_esc_intermediate : List(U8), U64, U64 -> U64
    skip_esc_intermediate = |bytes, idx, len| {
        if idx >= len {
            len
        } else {
            b = byte_at(bytes, idx)
            if b >= 32 and b <= 47 {
                skip_esc_intermediate(bytes, idx + 1, len)
            } else if b >= 48 and b <= 126 {
                idx + 1
            } else {
                idx
            }
        }
    }

    ## Returns True iff `text` contains any `0x1B` (ESC) byte.
    has_escape : Str -> Bool
    has_escape = |text| List.any(Str.to_utf8(text), |b| b == 27)

    ## Returns True iff `text` contains any C0, DEL, or UTF-8 C1 control character.
    has_control : Str -> Bool
    has_control = |text| {
        bytes = Str.to_utf8(text)
        has_control_loop(bytes, 0, List.len(bytes))
    }

    has_control_loop : List(U8), U64, U64 -> Bool
    has_control_loop = |bytes, idx, len| {
        if idx >= len {
            Bool.False
        } else {
            b = byte_at(bytes, idx)
            if b < 32 or b == 127 {
                Bool.True
            } else if b == 194 and idx + 1 < len {
                b2 = byte_at(bytes, idx + 1)
                if b2 >= 128 and b2 <= 159 {
                    Bool.True
                } else {
                    has_control_loop(bytes, idx + 2, len)
                }
            } else {
                has_control_loop(bytes, idx + 1, len)
            }
        }
    }

    ## Parse one newline-delimited stdio command line.
    ##
    ## Strips trailing `\r`/`\n` and all ANSI/control bytes, tokenizes whitespace-
    ## separated words (supporting `"quoted values"`), extracts leading `/command`
    ## or bare `command`, positional `args`, and `key=value` `params`.
    parse_line : Str -> Command
    parse_line = |line| {
        bytes = Str.to_utf8(line)
        clean_bytes = sanitize_loop(bytes, 0, List.len(bytes), [])
        trimmed_bytes = trim_ascii_spaces_bytes(clean_bytes)
        raw = bytes_to_str(trimmed_bytes)
        tokens = tokenize_bytes(trimmed_bytes, 0, List.len(trimmed_bytes), [])
        match List.first(tokens) {
            Err(_) => {
                raw: raw,
                command: "",
                is_slash: Bool.False,
                args: [],
                params: [],
            }
            Ok(head_bytes) => {
                rest = if List.len(tokens) <= 1 {
                    []
                } else {
                    List.sublist(tokens, { start: 1, len: List.len(tokens) - 1 })
                }
                is_slash = List.len(head_bytes) > 0 and byte_at(head_bytes, 0) == 47
                cmd_bytes = if is_slash {
                    List.sublist(head_bytes, { start: 1, len: List.len(head_bytes) - 1 })
                } else {
                    head_bytes
                }
                command = bytes_to_str(lowercase_ascii_bytes(cmd_bytes))
                parsed_tail = List.fold(rest, { args: [], params: [] }, |acc, tok| {
                    match split_kv_bytes(tok) {
                        Ok(kv) => {
                            args: acc.args,
                            params: List.append(acc.params, {
                                key: bytes_to_str(lowercase_ascii_bytes(kv.key)),
                                value: bytes_to_str(kv.value),
                            }),
                        }
                        Err(_) => {
                            args: List.append(acc.args, bytes_to_str(tok)),
                            params: acc.params,
                        }
                    }
                })
                {
                    raw: raw,
                    command: command,
                    is_slash: is_slash,
                    args: parsed_tail.args,
                    params: parsed_tail.params,
                }
            }
        }
    }

    ## Look up a `key=value` parameter by case-insensitive key name.
    param : Command, Str -> Try(Str, [NotFound])
    param = |cmd, wanted| {
        target = bytes_to_str(lowercase_ascii_bytes(Str.to_utf8(wanted)))
        find_param(cmd.params, target, 0, List.len(cmd.params))
    }

    find_param : List(Param), Str, U64, U64 -> Try(Str, [NotFound])
    find_param = |params, target, idx, len| {
        if idx >= len {
            Err(NotFound)
        } else {
            match List.get(params, idx) {
                Ok(entry) =>
                    if entry.key == target {
                        Ok(entry.value)
                    } else {
                        find_param(params, target, idx + 1, len)
                    }
                Err(_) => Err(NotFound)
            }
        }
    }

    ## Read a positional argument by 0-based index.
    arg : Command, U64 -> Try(Str, [OutOfBounds])
    arg = |cmd, index| List.get(cmd.args, index)

    ## True when the parsed line had no command token (empty or whitespace-only).
    is_empty_command : Command -> Bool
    is_empty_command = |cmd| cmd.command == ""

    ## True when `cmd` carries a `key=value` parameter matching `wanted` (case-insensitive).
    has_param : Command, Str -> Bool
    has_param = |cmd, wanted| match param(cmd, wanted) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }

    ## Look up a `key=value` parameter or return `fallback` when absent.
    param_or : Command, Str, Str -> Str
    param_or = |cmd, wanted, fallback| match param(cmd, wanted) {
        Ok(value) => value
        Err(_) => fallback
    }

    ## Read a 0-based positional argument or return `fallback` when out of bounds.
    arg_or : Command, U64, Str -> Str
    arg_or = |cmd, index, fallback| match arg(cmd, index) {
        Ok(value) => value
        Err(_) => fallback
    }

    ## Tokenize sanitized bytes by ASCII spaces, preserving double-quoted spans
    ## (including `key="value with spaces"`).
    tokenize_bytes : List(U8), U64, U64, List(List(U8)) -> List(List(U8))
    tokenize_bytes = |bytes, idx, len, acc| {
        start = skip_spaces(bytes, idx, len)
        if start >= len {
            acc
        } else {
            tok = read_token(bytes, start, len, Bool.False, [])
            tokenize_bytes(bytes, tok.next, len, List.append(acc, tok.token))
        }
    }

    skip_spaces : List(U8), U64, U64 -> U64
    skip_spaces = |bytes, idx, len| {
        if idx >= len {
            len
        } else if byte_at(bytes, idx) == 32 {
            skip_spaces(bytes, idx + 1, len)
        } else {
            idx
        }
    }

    read_token : List(U8), U64, U64, Bool, List(U8) -> { token : List(U8), next : U64 }
    read_token = |bytes, idx, len, in_quotes, acc| {
        if idx >= len {
            { token: acc, next: len }
        } else {
            b = byte_at(bytes, idx)
            if in_quotes {
                if b == 34 {
                    read_token(bytes, idx + 1, len, Bool.False, acc)
                } else if b == 92 and idx + 1 < len {
                    next_b = byte_at(bytes, idx + 1)
                    if next_b == 34 or next_b == 92 {
                        read_token(bytes, idx + 2, len, Bool.True, List.append(acc, next_b))
                    } else {
                        read_token(bytes, idx + 1, len, Bool.True, List.append(acc, b))
                    }
                } else {
                    read_token(bytes, idx + 1, len, Bool.True, List.append(acc, b))
                }
            } else if b == 32 {
                { token: acc, next: idx }
            } else if b == 34 {
                read_token(bytes, idx + 1, len, Bool.True, acc)
            } else {
                read_token(bytes, idx + 1, len, Bool.False, List.append(acc, b))
            }
        }
    }

    split_kv_bytes : List(U8) -> Try({ key : List(U8), value : List(U8) }, [NotKv])
    split_kv_bytes = |tok| {
        len = List.len(tok)
        eq_idx = find_byte(tok, 61, 0, len)
        if eq_idx == 0 or eq_idx >= len {
            Err(NotKv)
        } else {
            key = List.sublist(tok, { start: 0, len: eq_idx })
            val = List.sublist(tok, { start: eq_idx + 1, len: len - eq_idx - 1 })
            Ok({ key: key, value: val })
        }
    }

    find_byte : List(U8), U8, U64, U64 -> U64
    find_byte = |bytes, needle, idx, len| {
        if idx >= len {
            len
        } else if byte_at(bytes, idx) == needle {
            idx
        } else {
            find_byte(bytes, needle, idx + 1, len)
        }
    }

    ## Format a single escape-free line with trailing spaces trimmed.
    format_line : Str -> Str
    format_line = |text| {
        bytes = Str.to_utf8(text)
        clean = sanitize_loop(bytes, 0, List.len(bytes), [])
        bytes_to_str(trim_end_spaces_bytes(clean))
    }

    ## Format a list of lines into a single newline-joined escape-free string.
    format_lines : List(Str) -> Str
    format_lines = |lines| Str.join_with(List.map(lines, format_line), "\n")

    ## Sanitize and truncate a single line to at most `width` Unicode scalar columns,
    ## trimming trailing ASCII spaces. Returns `""` when `width == 0`.
    truncate_line : Str, U64 -> Str
    truncate_line = |text, width| {
        if width == 0 {
            ""
        } else {
            bytes = Str.to_utf8(text)
            clean = trim_end_spaces_bytes(sanitize_loop(bytes, 0, List.len(bytes), []))
            cut = byte_offset_for_chars(clean, 0, List.len(clean), 0, width)
            bytes_to_str(trim_end_spaces_bytes(List.sublist(clean, { start: 0, len: cut })))
        }
    }

    ## Word-wrap sanitized text to at most `width` Unicode scalar columns per line.
    ## Always returns at least one line (clamping `width == 0` to `default_width`).
    wrap_line : Str, U64 -> List(Str)
    wrap_line = |text, width| {
        limit = if width == 0 { default_width } else { width }
        bytes = Str.to_utf8(text)
        clean = trim_ascii_spaces_bytes(sanitize_loop(bytes, 0, List.len(bytes), []))
        if List.is_empty(clean) {
            [""]
        } else {
            words = split_words_bytes(clean, 0, List.len(clean), [])
            wrap_words(words, 0, List.len(words), limit, "", 0, [])
        }
    }

    split_words_bytes : List(U8), U64, U64, List(List(U8)) -> List(List(U8))
    split_words_bytes = |bytes, idx, len, acc| {
        start = skip_spaces(bytes, idx, len)
        if start >= len {
            acc
        } else {
            end = find_byte(bytes, 32, start, len)
            word = List.sublist(bytes, { start: start, len: end - start })
            split_words_bytes(bytes, end, len, List.append(acc, word))
        }
    }

    wrap_words : List(List(U8)), U64, U64, U64, Str, U64, List(Str) -> List(Str)
    wrap_words = |words, idx, len, limit, current, cur_cols, acc| {
        if idx >= len {
            if cur_cols == 0 and !List.is_empty(acc) {
                acc
            } else {
                List.append(acc, current)
            }
        } else {
            word_bytes = List.get(words, idx) ?? []
            word_cols = utf8_char_count(word_bytes)
            if word_cols > limit {
                flushed = if cur_cols > 0 { List.append(acc, current) } else { acc }
                chunks = split_long_word(word_bytes, limit, [])
                chunk_count = List.len(chunks)
                if chunk_count == 0 {
                    wrap_words(words, idx + 1, len, limit, "", 0, flushed)
                } else {
                    last_chunk = List.get(chunks, chunk_count - 1) ?? []
                    init_chunks = List.map(List.sublist(chunks, { start: 0, len: chunk_count - 1 }), bytes_to_str)
                    next_acc = List.concat(flushed, init_chunks)
                    wrap_words(words, idx + 1, len, limit, bytes_to_str(last_chunk), utf8_char_count(last_chunk), next_acc)
                }
            } else if cur_cols == 0 {
                wrap_words(words, idx + 1, len, limit, bytes_to_str(word_bytes), word_cols, acc)
            } else if cur_cols + 1 + word_cols <= limit {
                joined = Str.concat(current, Str.concat(" ", bytes_to_str(word_bytes)))
                wrap_words(words, idx + 1, len, limit, joined, cur_cols + 1 + word_cols, acc)
            } else {
                wrap_words(words, idx + 1, len, limit, bytes_to_str(word_bytes), word_cols, List.append(acc, current))
            }
        }
    }

    split_long_word : List(U8), U64, List(List(U8)) -> List(List(U8))
    split_long_word = |bytes, limit, acc| {
        if List.is_empty(bytes) or limit == 0 {
            acc
        } else {
            cut = byte_offset_for_chars(bytes, 0, List.len(bytes), 0, limit)
            head = List.sublist(bytes, { start: 0, len: cut })
            rest = List.sublist(bytes, { start: cut, len: List.len(bytes) - cut })
            split_long_word(rest, limit, List.append(acc, head))
        }
    }

    byte_offset_for_chars : List(U8), U64, U64, U64, U64 -> U64
    byte_offset_for_chars = |bytes, idx, len, chars_seen, limit| {
        if idx >= len {
            len
        } else {
            b = byte_at(bytes, idx)
            is_lead = b < 128 or b >= 192
            if is_lead and chars_seen >= limit {
                idx
            } else {
                next_chars = if is_lead { chars_seen + 1 } else { chars_seen }
                byte_offset_for_chars(bytes, idx + 1, len, next_chars, limit)
            }
        }
    }

    ## Format a single `key: value` line (escape-free).
    format_kv : Str, Str -> Str
    format_kv = |key, value| {
        k = format_line(key)
        v = format_line(value)
        Str.concat(k, Str.concat(": ", v))
    }

    ## Format aligned `key : value` lines (escape-free).
    format_kv_list : List(Param) -> List(Str)
    format_kv_list = |entries| {
        cleaned = List.map(entries, |e| {
            k_raw = Str.to_utf8(e.key)
            v_raw = Str.to_utf8(e.value)
            k_bytes = trim_end_spaces_bytes(sanitize_loop(k_raw, 0, List.len(k_raw), []))
            v_bytes = trim_end_spaces_bytes(sanitize_loop(v_raw, 0, List.len(v_raw), []))
            { key: bytes_to_str(k_bytes), key_cols: utf8_char_count(k_bytes), value: bytes_to_str(v_bytes) }
        })
        max_key = List.fold(cleaned, 0, |best, e| if e.key_cols > best { e.key_cols } else { best })
        List.map(cleaned, |e| {
            pad = Str.join_with(List.repeat(" ", max_key - e.key_cols), "")
            Str.concat(e.key, Str.concat(pad, Str.concat(" : ", e.value)))
        })
    }

    ## Format an escape-free plain ASCII table with header row, separator row,
    ## and padded columns.
    format_table : List(Str), List(List(Str)) -> List(Str)
    format_table = |headers, rows| {
        clean_headers = List.map(headers, format_cell_info)
        clean_rows = List.map(rows, |row| List.map(row, format_cell_info))
        col_count = List.fold(clean_rows, List.len(clean_headers), |best, row| {
            if List.len(row) > best { List.len(row) } else { best }
        })
        if col_count == 0 {
            []
        } else {
            widths0 = List.repeat(0, col_count)
            widths1 = update_widths(widths0, clean_headers)
            widths = List.fold(clean_rows, widths1, |acc, row| update_widths(acc, row))
            header_line = format_table_row(clean_headers, widths, col_count)
            sep_line = format_table_sep(widths, col_count)
            body_lines = List.map(clean_rows, |row| format_table_row(row, widths, col_count))
            List.concat([header_line, sep_line], body_lines)
        }
    }

    format_cell_info : Str -> { text : Str, cols : U64 }
    format_cell_info = |raw| {
        bytes = Str.to_utf8(raw)
        clean = trim_end_spaces_bytes(sanitize_loop(bytes, 0, List.len(bytes), []))
        { text: bytes_to_str(clean), cols: utf8_char_count(clean) }
    }

    update_widths : List(U64), List({ text : Str, cols : U64 }) -> List(U64)
    update_widths = |widths, cells| {
        List.map_with_index(widths, |w, i| {
            c = match List.get(cells, i) {
                Ok(cell) => cell.cols
                Err(_) => 0
            }
            if c > w { c } else { w }
        })
    }

    format_table_row : List({ text : Str, cols : U64 }), List(U64), U64 -> Str
    format_table_row = |cells, widths, col_count| {
        parts = List.map_with_index(widths, |w, i| {
            cell = match List.get(cells, i) {
                Ok(c) => c
                Err(_) => { text: "", cols: 0 }
            }
            pad = if w > cell.cols { w - cell.cols } else { 0 }
            if i + 1 == col_count {
                cell.text
            } else {
                Str.concat(cell.text, Str.join_with(List.repeat(" ", pad), ""))
            }
        })
        Str.join_with(parts, " | ")
    }

    format_table_sep : List(U64), U64 -> Str
    format_table_sep = |widths, _col_count| {
        parts = List.map(widths, |w| {
            dashes = if w == 0 { 1 } else { w }
            Str.join_with(List.repeat("-", dashes), "")
        })
        Str.join_with(parts, "-+-")
    }

    ## Format an escape-free interactive line prompt.
    format_prompt : Str, Str -> Str
    format_prompt = |context, hint| {
        c = format_line(context)
        h = format_line(hint)
        if c == "" and h == "" {
            "> "
        } else if h == "" {
            Str.concat("[", Str.concat(c, "]> "))
        } else if c == "" {
            Str.concat(h, " > ")
        } else {
            Str.concat("[", Str.concat(c, Str.concat("] ", Str.concat(h, " > "))))
        }
    }

    ## Emit a `text/1` JSON surface document accepted directly by
    ## `world_presentation.rs` and `roc-web-wasm/web/runtime.mjs`:
    ## `{"kind":"text","version":1,"width":<W>,"lines":[...]}`
    ##
    ## Embedded newlines are split into individual lines, every line is
    ## sanitized (zero `0x1B` and zero C0/C1 control chars), width is clamped
    ## to `1..=120` (defaulting `0` to `80`), and line count is capped at `1000`.
    render_text_json : U64, List(Str) -> Str
    render_text_json = |width, lines| {
        clamped_w = if width == 0 {
            default_width
        } else if width > max_width {
            max_width
        } else {
            width
        }
        expanded = List.fold(lines, [], |acc, raw_line| {
            if List.len(acc) >= max_lines {
                acc
            } else {
                pieces = split_newlines_bytes(Str.to_utf8(raw_line))
                List.fold(pieces, acc, |inner, piece| {
                    if List.len(inner) >= max_lines {
                        inner
                    } else {
                        clean = trim_end_spaces_bytes(sanitize_loop(piece, 0, List.len(piece), []))
                        List.append(inner, json_quote_bytes(clean))
                    }
                })
            }
        })
        "{\"kind\":\"text\",\"version\":1,\"width\":${U64.to_str(clamped_w)},\"lines\":[${Str.join_with(expanded, ",")}]}"
    }

    ## Split raw bytes on `\n` (0x0A), stripping any preceding `\r` (0x0D).
    ## Avoids `Str.split_on` entirely for wasm32 safety.
    split_newlines_bytes : List(U8) -> List(List(U8))
    split_newlines_bytes = |bytes| split_nl_loop(bytes, 0, List.len(bytes), [], [])

    split_nl_loop : List(U8), U64, U64, List(U8), List(List(U8)) -> List(List(U8))
    split_nl_loop = |bytes, idx, len, cur, acc| {
        if idx >= len {
            List.append(acc, cur)
        } else {
            b = byte_at(bytes, idx)
            if b == 10 {
                split_nl_loop(bytes, idx + 1, len, [], List.append(acc, cur))
            } else if b == 13 {
                split_nl_loop(bytes, idx + 1, len, cur, acc)
            } else {
                split_nl_loop(bytes, idx + 1, len, List.append(cur, b), acc)
            }
        }
    }

    ## Wasm32-safe JSON string quoting (reads `Str` through `Str.to_utf8` once).
    json_quote : Str -> Str
    json_quote = |text| json_quote_bytes(Str.to_utf8(text))

    json_quote_bytes : List(U8) -> Str
    json_quote_bytes = |bytes| {
        escaped = List.fold(bytes, [34], |out, b| {
            if b == 34 {
                List.append(List.append(out, 92), 34)
            } else if b == 92 {
                List.append(List.append(out, 92), 92)
            } else if b == 8 {
                List.append(List.append(out, 92), 98)
            } else if b == 9 {
                List.append(List.append(out, 92), 116)
            } else if b == 10 {
                List.append(List.append(out, 92), 110)
            } else if b == 12 {
                List.append(List.append(out, 92), 102)
            } else if b == 13 {
                List.append(List.append(out, 92), 114)
            } else if b < 32 {
                List.concat(out, [92, 117, 48, 48, hex_nibble(b / 16), hex_nibble(b % 16)])
            } else {
                List.append(out, b)
            }
        })
        bytes_to_str(List.append(escaped, 34))
    }

    hex_nibble : U8 -> U8
    hex_nibble = |n| if n < 10 { 48 + n } else { 87 + n }

    trim_ascii_spaces_bytes : List(U8) -> List(U8)
    trim_ascii_spaces_bytes = |bytes| {
        len = List.len(bytes)
        start = skip_spaces(bytes, 0, len)
        end = trim_end_idx(bytes, len)
        if start >= end {
            []
        } else {
            List.sublist(bytes, { start: start, len: end - start })
        }
    }

    trim_end_spaces_bytes : List(U8) -> List(U8)
    trim_end_spaces_bytes = |bytes| {
        end = trim_end_idx(bytes, List.len(bytes))
        List.sublist(bytes, { start: 0, len: end })
    }

    trim_end_idx : List(U8), U64 -> U64
    trim_end_idx = |bytes, end| {
        if end == 0 {
            0
        } else if byte_at(bytes, end - 1) == 32 {
            trim_end_idx(bytes, end - 1)
        } else {
            end
        }
    }

    lowercase_ascii_bytes : List(U8) -> List(U8)
    lowercase_ascii_bytes = |bytes| List.map(bytes, |b| if b >= 65 and b <= 90 { b + 32 } else { b })

    utf8_char_count : List(U8) -> U64
    utf8_char_count = |bytes| List.count_if(bytes, |b| b < 128 or b >= 192)

    byte_at : List(U8), U64 -> U8
    byte_at = |bytes, idx| List.get(bytes, idx) ?? 0

    bytes_to_str : List(U8) -> Str
    bytes_to_str = |bytes| match Str.from_utf8(bytes) {
        Ok(s) => s
        Err(_) => ""
    }
}

# --- Inline expect tests ---

# Sanitization strips ANSI CSI, OSC, 2-byte ESC, C0, DEL, and UTF-8 C1 controls
expect Line.sanitize("\u(1b)[31;1mred\u(1b)[0m text") == "red text"
expect Line.sanitize("\u(1b)]0;window title\u(07)visible") == "visible"
expect Line.sanitize("\u(1b)]8;;https://example.com\u(1b)\\link\u(1b)]8;;\u(1b)\\") == "link"
expect Line.sanitize("a\tb\u(00)c\u(7f)d\u(85)e\u(9b)f") == "a bcdef"
expect Line.sanitize("▀▄█ ok") == "▀▄█ ok"
expect !Line.has_escape(Line.sanitize("\u(1b)[2J\u(1b)[Hhello\u(1b)"))
expect !Line.has_control(Line.sanitize("\u(1b)[31mhi\r\n\t\u(07)\u(9b)"))
expect Line.has_escape("\u(1b)[31m")
expect Line.has_control("a\u(80)b")

# Command parsing: slash commands, bare commands, quoted args, key=value params, CRLF
expect {
    cmd = Line.parse_line("  /move e2 e4 mode=fast note=\"my move\"\r\n")
    cmd.is_slash
    and cmd.command == "move"
    and cmd.args == ["e2", "e4"]
    and Line.param(cmd, "mode") == Ok("fast")
    and Line.param(cmd, "NOTE") == Ok("my move")
    and Line.arg(cmd, 0) == Ok("e2")
    and Line.arg(cmd, 1) == Ok("e4")
}
expect {
    cmd = Line.parse_line("\u(1b)[31mHELP\u(1b)[0m topic=qr")
    !cmd.is_slash
    and cmd.command == "help"
    and cmd.args == []
    and Line.param(cmd, "topic") == Ok("qr")
    and !Line.has_escape(cmd.raw)
}
expect {
    cmd = Line.parse_line("   \r\n")
    cmd.command == "" and !cmd.is_slash and cmd.args == [] and cmd.params == []
}

# Formatters: line, lines, wrapping, kv, table, prompt
expect Line.format_line("hi \u(1b)[32mok\u(1b)[0m   ") == "hi ok"
expect Line.format_lines(["a\u(1b)[0m  ", "b\tc"]) == "a\nb c"
expect Line.wrap_line("one two three four", 9) == ["one two", "three", "four"]
expect Line.wrap_line("abcdefghij", 4) == ["abcd", "efgh", "ij"]
expect Line.wrap_line("", 10) == [""]
expect Line.format_kv("status\u(1b)[0m", "ready") == "status: ready"
expect Line.format_kv_list([{ key: "a", value: "1" }, { key: "long", value: "2" }]) == ["a    : 1", "long : 2"]
expect Line.format_table(["Name", "Score"], [["Ann", "10"], ["Bob", "2"]]) == [
    "Name | Score",
    "-----+------",
    "Ann  | 10",
    "Bob  | 2",
]
expect Line.format_prompt("chess", "your move") == "[chess] your move > "
expect Line.format_prompt("", "") == "> "

# render_text_json emits exact text/1 wire JSON with zero control chars
expect Line.render_text_json(0, ["hello\u(1b)[31m", "a\nb"]) == "{\"kind\":\"text\",\"version\":1,\"width\":80,\"lines\":[\"hello\",\"a\",\"b\"]}"
expect Line.render_text_json(200, ["ok"]) == "{\"kind\":\"text\",\"version\":1,\"width\":120,\"lines\":[\"ok\"]}"
expect !Line.has_escape(Line.render_text_json(40, ["\u(1b)[1mbold\u(1b)[0m"]))
expect !Line.has_control(Line.render_text_json(40, ["\u(1b)[1mbold\u(1b)[0m\u(07)\u(9b)"]))

# Command inspection helpers and single-line truncation
expect {
    cmd = Line.parse_line("  /move e2 e4 mode=fast\r\n")
    !Line.is_empty_command(cmd)
    and Line.has_param(cmd, "MODE")
    and !Line.has_param(cmd, "missing")
    and Line.param_or(cmd, "mode", "slow") == "fast"
    and Line.param_or(cmd, "missing", "slow") == "slow"
    and Line.arg_or(cmd, 0, "none") == "e2"
    and Line.arg_or(cmd, 5, "none") == "none"
}
expect Line.is_empty_command(Line.parse_line("   \r\n"))
expect Line.truncate_line("hello world", 5) == "hello"
expect Line.truncate_line("\u(1b)[31mred\u(1b)[0m text", 5) == "red t"
expect Line.truncate_line("▀▄█ ok", 3) == "▀▄█"
expect Line.truncate_line("hello", 0) == ""
