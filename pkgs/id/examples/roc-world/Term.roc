## Three-mode terminal presentation harness over Plaza ABI v1 `Screen` frames (`ABI.md`).
##
## `Alternate` transports `Screen.render_json` across `plaza_view` / `plaza_layout`
## (and `web_view` / `web_layout` under `../roc-web-wasm/ABI.md`), while `Primary`
## (`paint_primary`, `paint_primary_full`) and `Text` (`text_lines`, `diff_lines`,
## `render_diff_lines`) derive pure ANSI or plain-text frame transitions from the
## same `Screen` value (`Screen.roc`). Exposed by `platform.roc`,
## `platform-pure.roc`, and `package.roc`.
import Screen

## The three-mode terminal harness for Roc world programs (#14861).
##
## A world program's `view` produces a `Screen` frame; how that frame
## reaches the user's terminal is a presentation choice, negotiated per
## session. This module is the contract the three presenters share, so a
## game never changes when the mode does:
##
## - `Alternate` — the presenter owns an alternate screen buffer and
##   repaints it (the world SSH shell's raw mode today). Frames are the
##   `Screen.render_json` document; the presenter diffs locally.
## - `Primary` — no alternate buffer: the presenter writes each frame
##   transition into the primary screen with cursor addressing and
##   erase/rewrite, via `paint_primary`. Scrollback above the frame is
##   left alone.
## - `Text` — the low-write mode: no escape sequences at all. A frame
##   is plain text lines (`text_lines`) and a transition emits only the
##   lines that changed (`diff_lines`), so a quiet frame costs zero
##   bytes and a busy one costs a few lines. Board games (checkers and
##   chess, #14862) require this mode.
##
## Everything here is a pure function over `Screen` frames. The diff
## currency is `Screen.diff_cells`: the minimal set of cells a
## transition must write.
##
## ABI contract (`ABI.md`): `Term` is a pure Roc presentation module over
## `Screen` frames (not a runtime capability provider). Programs return
## UTF-8 text or `Screen` JSON across `plaza_view` / `plaza_layout`.
## Exposed by `platform.roc`, `platform-pure.roc`, and `package.roc`;
## omitted from `platform-no-caps.roc` (reduced negative-test fixture).
Mode := [Alternate, Primary, Text].{
    is_eq : Mode, Mode -> Bool
    is_eq = |a, b| Str.inspect(a) == Str.inspect(b)

    ## The session-negotiation name of a mode.
    name : Mode -> Str
    name = |mode| match mode {
        Alternate => "alternate"
        Primary => "primary"
        Text => "text"
    }

    ## Parse a negotiation name. Unknown names fall back to `Alternate`,
    ## the fleet's long-standing default, so a peer that asks for a mode
    ## this build does not know still gets a working session; a caller
    ## that cares can compare `name(from_name(text))` with its request.
    from_name : Str -> Mode
    from_name = |text| match text {
        "primary" => Primary
        "text" => Text
        _ => Alternate
    }

    ## Strict parser that reports whether `text` was a recognised mode name.
    try_from_name : Str -> { matched : Bool, mode : Mode }
    try_from_name = |text| match text {
        "alternate" => { matched: Bool.True, mode: Alternate }
        "primary" => { matched: Bool.True, mode: Primary }
        "text" => { matched: Bool.True, mode: Text }
        _ => { matched: Bool.False, mode: Alternate }
    }

    ## Whether this mode emits ANSI escape sequences.
    uses_ansi : Mode -> Bool
    uses_ansi = |mode| match mode {
        Alternate => Bool.True
        Primary => Bool.True
        Text => Bool.False
    }

    ## Whether this mode is the escape-free plain text presenter.
    is_text : Mode -> Bool
    is_text = |mode| match mode {
        Text => Bool.True
        _ => Bool.False
    }

    ## Whether this presentation mode emits ANSI escape sequences.
    is_ansi : Mode -> Bool
    is_ansi = |mode| match mode {
        Text => Bool.False
        _ => Bool.True
    }

    ## Whether this presentation mode owns an alternate screen buffer.
    uses_alt_screen : Mode -> Bool
    uses_alt_screen = |mode| match mode {
        Alternate => Bool.True
        _ => Bool.False
    }
}

Term := {}.{
    ## One frame transition in primary mode, as a single ANSI byte
    ## stream a host can write verbatim: for each maximal run of changed
    ## cells in a row that share a style, a cursor address
    ## (`ESC[row;colH`, 1-based), a style reset plus the run's SGR, and
    ## the run's text. A run of default-styled spaces that reaches the
    ## row's last column is an erase-in-line (`ESC[K`) instead of
    ## literal spaces. Identical frames paint as the empty string, and
    ## no alternate-screen sequence is ever emitted. A size change
    ## between the frames diffs blank-padded (see `Screen.diff_cells`);
    ## hosts should answer a size change with `paint_primary_full`.
    paint_primary : Screen, Screen -> Str
    paint_primary = |prev, next| {
        width = Screen.dimensions(next).width
        start = { out: "", open: Bool.False, x: 0, y: 0, len: 0, text: "", spaces: Bool.True, fg: 0, bg: 0, bold: Bool.False }
        folded = List.fold(Screen.diff_cells(prev, next), start, |acc, cell| {
            extends = acc.open and cell.y == acc.y and cell.x == acc.x + acc.len and cell.fg == acc.fg and cell.bg == acc.bg and cell.bold == acc.bold
            if extends {
                { out: acc.out, open: Bool.True, x: acc.x, y: acc.y, len: acc.len + 1, text: Str.concat(acc.text, cell.ch), spaces: acc.spaces and cell.ch == " ", fg: acc.fg, bg: acc.bg, bold: acc.bold }
            } else {
                { out: Str.concat(acc.out, emit_run(acc.open, acc.x, acc.y, acc.len, acc.text, acc.spaces, acc.fg, acc.bg, acc.bold, width)), open: Bool.True, x: cell.x, y: cell.y, len: 1, text: cell.ch, spaces: cell.ch == " ", fg: cell.fg, bg: cell.bg, bold: cell.bold }
            }
        })
        out = Str.concat(folded.out, emit_run(folded.open, folded.x, folded.y, folded.len, folded.text, folded.spaces, folded.fg, folded.bg, folded.bold, width))
        if out == "" {
            ""
        } else {
            Str.concat(out, "\u(1b)[0m")
        }
    }

    ## A full primary-mode repaint: clear the screen, then paint the
    ## frame over a blank one. Hosts use this on join and on resize,
    ## and `paint_primary` for every frame after.
    paint_primary_full : Screen -> Str
    paint_primary_full = |next| {
        dims = Screen.dimensions(next)
        Str.concat("\u(1b)[2J", paint_primary(Screen.new(dims.width, dims.height), next))
    }

    ## The run fields travel as separate arguments, not as the fold's
    ## accumulator record: the pinned dialect's record annotations are
    ## closed, so a helper cannot take "the accumulator minus `out`".
    emit_run : Bool, U64, U64, U64, Str, Bool, U8, U8, Bool, U64 -> Str
    emit_run = |open, x, y, len, text, spaces, fg, bg, bold, width| {
        if !open {
            ""
        } else {
            cursor = "\u(1b)[${U64.to_str(y + 1)};${U64.to_str(x + 1)}H"
            if spaces and fg == 0 and bg == 0 and bold == Bool.False and x + len == width {
                Str.concat(cursor, "\u(1b)[K")
            } else {
                Str.concat(cursor, Str.concat("\u(1b)[0m", Str.concat(sgr(fg, bg, bold), text)))
            }
        }
    }

    sgr : U8, U8, Bool -> Str
    sgr = |fg, bg, bold| {
        weight = if bold { "\u(1b)[1m" } else { "" }
        foreground = if fg == 0 { "" } else { "\u(1b)[38;5;${U8.to_str(fg)}m" }
        background = if bg == 0 { "" } else { "\u(1b)[48;5;${U8.to_str(bg)}m" }
        Str.concat(weight, Str.concat(foreground, background))
    }

    ## A frame as text-mode lines: the plain rendering with trailing
    ## spaces removed from every row (trailing blanks carry no meaning
    ## in text mode, and dropping them is most of the write saving).
    text_lines : Screen -> List(Str)
    text_lines = |screen| List.map(Str.split_on(Screen.render_plain(screen), "\n"), trim_end)

    ## The lines a text-mode presenter emits for one transition: for
    ## every row whose text changed, its row index and new text (an
    ## empty text clears the row). `prev_lines` is the previous frame's
    ## `text_lines`; rows past either frame's height count as empty, so
    ## a shrinking frame still clears what it leaves behind.
    diff_lines : List(Str), Screen -> List({ row : U64, text : Str })
    diff_lines = |prev_lines, next| diff_walk(prev_lines, text_lines(next), 0, [])

    ## Count of rows that changed between `prev_lines` and `next`.
    diff_line_count : List(Str), Screen -> U64
    diff_line_count = |prev_lines, next| List.len(diff_lines(prev_lines, next))

    ## Whether `next` differs from `prev_lines` in text mode.
    has_changes : List(Str), Screen -> Bool
    has_changes = |prev_lines, next| !List.is_empty(diff_lines(prev_lines, next))

    ## Whether two frames produce zero cell diffs.
    is_frame_unchanged : Screen, Screen -> Bool
    is_frame_unchanged = |prev, next| List.is_empty(Screen.diff_cells(prev, next))

    ## Whether a text-mode transition emits at least one changed row.
    has_diff_lines : List(Str), Screen -> Bool
    has_diff_lines = |prev_lines, next| !List.is_empty(diff_lines(prev_lines, next))

    ## Serialize text-mode row diffs into a deterministic `<row>:<text>`
    ## newline-joined payload (`""` when no rows changed).
    render_diff_lines : List({ row : U64, text : Str }) -> Str
    render_diff_lines = |diffs| List.fold(diffs, "", |acc, entry| {
        line = "${U64.to_str(entry.row)}:${entry.text}"
        if acc == "" { line } else { Str.concat(acc, Str.concat("\n", line)) }
    })

    ## Lockstep walk of the two line lists. Positional `List.get` on a
    ## `Str.split_on` product is avoided on purpose: the pinned nightly
    ## mis-reads elements past index 1 of such lists in some module
    ## compositions (see this package's README caveat).
    diff_walk : List(Str), List(Str), U64, List({ row : U64, text : Str }) -> List({ row : U64, text : Str })
    diff_walk = |prev_lines, next_lines, row, acc| {
        if List.is_empty(prev_lines) and List.is_empty(next_lines) {
            acc
        } else {
            before = List.first(prev_lines) ?? ""
            after = List.first(next_lines) ?? ""
            next_acc = if before == after { acc } else { List.append(acc, { row: row, text: after }) }
            diff_walk(tail(prev_lines), tail(next_lines), row + 1, next_acc)
        }
    }

    tail : List(Str) -> List(Str)
    tail = |lines| if List.is_empty(lines) { [] } else { List.sublist(lines, { start: 1, len: List.len(lines) - 1 }) }

    trim_end : Str -> Str
    trim_end = |text| {
        bytes = Str.to_utf8(text)
        end = trim_end_len(bytes, List.len(bytes))
        match Str.from_utf8(List.sublist(bytes, { start: 0, len: end })) {
            Ok(trimmed) => trimmed
            Err(_) => text
        }
    }

    trim_end_len : List(U8), U64 -> U64
    trim_end_len = |bytes, end| {
        if end == 0 {
            0
        } else {
            match List.get(bytes, end - 1) {
                Ok(32) => trim_end_len(bytes, end - 1)
                _ => end
            }
        }
    }
}

expect Mode.name(Alternate) == "alternate"
expect Mode.name(Primary) == "primary"
expect Mode.name(Text) == "text"
expect Mode.from_name("primary") == Primary
expect Mode.from_name("text") == Text
expect Mode.from_name("alternate") == Alternate
expect Mode.from_name("carrier-pigeon") == Alternate
expect Term.text_lines(Screen.put_text(Screen.new(4, 2), 1, 0, "hi", { fg: 0, bg: 0, bold: Bool.False })) == [" hi", ""]
expect Term.diff_lines([" hi", ""], Screen.put_text(Screen.new(4, 2), 1, 0, "hi", { fg: 0, bg: 0, bold: Bool.False })) == []
expect Term.diff_lines([" hi", ""], Screen.put_text(Screen.put_text(Screen.new(4, 2), 1, 0, "hi", { fg: 0, bg: 0, bold: Bool.False }), 1, 1, "yo", { fg: 0, bg: 0, bold: Bool.False })) == [{ row: 1, text: " yo" }]
expect Term.diff_lines(["a", "b"], Screen.new(1, 1)) == [{ row: 0, text: "" }, { row: 1, text: "" }]
expect Term.paint_primary(Screen.new(3, 1), Screen.new(3, 1)) == ""
expect Term.paint_primary(Screen.new(3, 1), Screen.put_text(Screen.new(3, 1), 1, 0, "x", { fg: 0, bg: 0, bold: Bool.False })) == "\u(1b)[1;2H\u(1b)[0mx\u(1b)[0m"
expect Term.paint_primary(Screen.put_text(Screen.new(3, 1), 0, 0, "abc", { fg: 0, bg: 0, bold: Bool.False }), Screen.new(3, 1)) == "\u(1b)[1;1H\u(1b)[K\u(1b)[0m"
expect Term.paint_primary(Screen.new(2, 1), Screen.put_text(Screen.new(2, 1), 0, 0, "a", { fg: 196, bg: 0, bold: Bool.True })) == "\u(1b)[1;1H\u(1b)[0m\u(1b)[1m\u(1b)[38;5;196ma\u(1b)[0m"
expect Term.paint_primary_full(Screen.put_text(Screen.new(2, 1), 0, 0, "a", { fg: 0, bg: 0, bold: Bool.False })) == "\u(1b)[2J\u(1b)[1;1H\u(1b)[0ma\u(1b)[0m"
expect Mode.try_from_name("alternate").matched and Mode.try_from_name("alternate").mode == Alternate
expect Mode.try_from_name("primary").matched and Mode.try_from_name("primary").mode == Primary
expect Mode.try_from_name("text").matched and Mode.try_from_name("text").mode == Text
expect !Mode.try_from_name("carrier-pigeon").matched and Mode.try_from_name("carrier-pigeon").mode == Alternate
expect Mode.uses_ansi(Alternate) == Bool.True
expect Mode.uses_ansi(Primary) == Bool.True
expect Mode.uses_ansi(Text) == Bool.False
expect Mode.is_text(Text) == Bool.True
expect Mode.is_text(Primary) == Bool.False
expect Term.diff_line_count([" hi", ""], Screen.put_text(Screen.new(4, 2), 1, 0, "hi", { fg: 0, bg: 0, bold: Bool.False })) == 0
expect Term.has_changes([" hi", ""], Screen.put_text(Screen.new(4, 2), 1, 0, "hi", { fg: 0, bg: 0, bold: Bool.False })) == Bool.False
expect Term.diff_line_count(["a", "b"], Screen.new(1, 1)) == 2
expect Term.has_changes(["a", "b"], Screen.new(1, 1)) == Bool.True

expect Mode.is_ansi(Alternate) and Mode.is_ansi(Primary) and !Mode.is_ansi(Text)
expect Mode.uses_alt_screen(Alternate) and !Mode.uses_alt_screen(Primary) and !Mode.uses_alt_screen(Text)
expect Mode.try_from_name("primary").matched and Mode.try_from_name("primary").mode == Primary
expect !Mode.try_from_name("carrier-pigeon").matched and Mode.try_from_name("carrier-pigeon").mode == Alternate
expect Term.is_frame_unchanged(Screen.new(3, 2), Screen.new(3, 2))
expect !Term.is_frame_unchanged(Screen.new(3, 2), Screen.put_text(Screen.new(3, 2), 0, 0, "a", { fg: 0, bg: 0, bold: Bool.False }))
expect !Term.has_diff_lines([" hi", ""], Screen.put_text(Screen.new(4, 2), 1, 0, "hi", { fg: 0, bg: 0, bold: Bool.False }))
expect Term.has_diff_lines([" hi", ""], Screen.new(4, 2))
expect Term.render_diff_lines([]) == ""
expect Term.render_diff_lines([{ row: 0, text: "top" }, { row: 2, text: "" }]) == "0:top\n2:"
