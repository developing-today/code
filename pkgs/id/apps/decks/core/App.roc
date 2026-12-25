import lib.Ui
import lib.Line
import lib.RocJson
import lib.RocText

## Pure Multi-Platform Decks (Markdown Slide Viewer).
##
## Features:
## - Built-in 4-slide Markdown deck separated by `---` lines
## - Per-slide `# Title`, body items, and speaker notes (`Note: ...`)
## - Safe total index clamping (`goto -5` -> 0, `goto 999` -> total - 1; never `OUT_OF_RANGE`)
## - Toggleable speaker notes (`notes`) and overview grid mode (`overview` / `outline`)
## - Dynamic deck loading (`load <md>`)
##
## Wasm32 safety: never reuses a `Str` after `Str.to_utf8`, never uses `Str.split_on`.

Slide : {
    index : U64,
    title : Str,
    body : List(Str),
    speaker_notes : Str,
}

Model : {
    deck_md : Str,
    slide_index : U64,
    show_notes : Bool,
    outline_mode : Bool,
    steps : U64,
    last_msg : Str,
}

App := {}.{
    State : Model

    program : {
        init : U64 -> Model,
        update : Model, U64, Str -> Model,
        view : Model -> Str,
        layout : Model, U64, U64 -> Str,
        records : Model -> Str,
        wants : Model -> Str,
        snapshot : Model -> Str,
        restore : Str -> Model,
    }
    program = { init, update, view, layout, records, wants, snapshot, restore }

    stdio_program : {
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }
    stdio_program = {
        init: init,
        update: |m, line| update(m, 1, line),
        view: stdio_view,
    }
}

default_deck_md : Str
default_deck_md = Str.join_with(
    [
        "# ID Multiplatform Architecture",
        "- One pure Roc core compiles to roc-world, roc-web-wasm, and roc-stdio",
        "- Zero WASM host imports for deterministic execution everywhere",
        "Note: Welcome! Emphasize single-source pure Roc apps across web, server, and stdio.",
        "---",
        "# Semantic JSON v1 Surfaces",
        "- Declarative semantic trees adapt cleanly to HTML, Gopher, Gemini, Telnet, and SSH",
        "- Native HTML presentation requires zero client JavaScript",
        "Note: Walk through how Ui.render_json produces accessible views across every protocol.",
        "---",
        "# Total Snapshots and Purity",
        "- Pure apps declare zero capability requests via empty wants",
        "- Snapshot and restore round-trip identically and never trap on corrupt input",
        "Note: Demonstrate restoring arbitrary malformed input safely back to initial state.",
        "---",
        "# Viewer Ecosystem Showcase",
        "- Docs Viewer with deterministic id-pdf 1.4 export",
        "- Decks, Image Viewer terminal ladders, and Media Viewer WebVTT captions",
        "Note: Close with a quick tour of all four pure viewer apps and Q&A.",
    ],
    "\n",
)

init : U64 -> Model
init = |_seed| {
    deck_md: default_deck_md,
    slide_index: 0,
    show_notes: Bool.True,
    outline_mode: Bool.False,
    steps: 0,
    last_msg: "READY decks slide=1/4 index=0",
}

wants : Model -> Str
wants = |_model| "{}"

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    parsed_ev = split_raw_command(raw_ev)
    cmd = parsed_ev.cmd
    rest_bytes = parsed_ev.rest_bytes
    if cmd == "" {
        model
    } else if cmd == "next" or cmd == "n" {
        slides = parse_deck(model.deck_md)
        total = slide_count(slides)
        next_idx = clamp_i64_index(model.slide_index.to_i64_wrap() + 1.I64, total)
        {
            deck_md: model.deck_md,
            slide_index: next_idx,
            show_notes: model.show_notes,
            outline_mode: Bool.False,
            steps: model.steps + 1,
            last_msg: "SLIDE ${U64.to_str(next_idx + 1)}/${U64.to_str(total)} index=${U64.to_str(next_idx)}",
        }
    } else if cmd == "prev" or cmd == "p" {
        slides = parse_deck(model.deck_md)
        total = slide_count(slides)
        prev_i = if model.slide_index > 0 { model.slide_index - 1 } else { 0 }
        clamped = clamp_u64_index(prev_i, total)
        {
            deck_md: model.deck_md,
            slide_index: clamped,
            show_notes: model.show_notes,
            outline_mode: Bool.False,
            steps: model.steps + 1,
            last_msg: "SLIDE ${U64.to_str(clamped + 1)}/${U64.to_str(total)} index=${U64.to_str(clamped)}",
        }
    } else if cmd == "goto" or cmd == "slide" {
        slides = parse_deck(model.deck_md)
        total = slide_count(slides)
        arg_str = Line.format_line(RocText.text_of(trim_ascii_ws(rest_bytes)))
        raw_idx = parse_i64_or(arg_str, 0.I64)
        clamped = clamp_i64_index(raw_idx, total)
        {
            deck_md: model.deck_md,
            slide_index: clamped,
            show_notes: model.show_notes,
            outline_mode: Bool.False,
            steps: model.steps + 1,
            last_msg: "SLIDE ${U64.to_str(clamped + 1)}/${U64.to_str(total)} index=${U64.to_str(clamped)}",
        }
    } else if cmd == "notes" {
        arg = lowercase_ascii(Line.format_line(RocText.text_of(trim_ascii_ws(rest_bytes))))
        next_show = if arg == "on" or arg == "show" or arg == "true" {
            Bool.True
        } else if arg == "off" or arg == "hide" or arg == "false" {
            Bool.False
        } else {
            !model.show_notes
        }
        flag_str = if next_show { "on" } else { "off" }
        {
            deck_md: model.deck_md,
            slide_index: model.slide_index,
            show_notes: next_show,
            outline_mode: model.outline_mode,
            steps: model.steps + 1,
            last_msg: "NOTES ${flag_str}",
        }
    } else if cmd == "overview" or cmd == "outline" {
        arg = lowercase_ascii(Line.format_line(RocText.text_of(trim_ascii_ws(rest_bytes))))
        next_outline = if arg == "on" or arg == "show" or arg == "true" {
            Bool.True
        } else if arg == "off" or arg == "hide" or arg == "false" {
            Bool.False
        } else {
            !model.outline_mode
        }
        mode_str = if next_outline { "on" } else { "off" }
        {
            deck_md: model.deck_md,
            slide_index: model.slide_index,
            show_notes: model.show_notes,
            outline_mode: next_outline,
            steps: model.steps + 1,
            last_msg: "OVERVIEW ${mode_str}",
        }
    } else if cmd == "load" {
        decoded = RocText.text_of(unescape_newlines_bytes(trim_end_crlf_bytes(rest_bytes)))
        new_md = if decoded == "" { default_deck_md } else { decoded }
        slides = parse_deck(new_md)
        total = slide_count(slides)
        {
            deck_md: new_md,
            slide_index: 0,
            show_notes: model.show_notes,
            outline_mode: Bool.False,
            steps: model.steps + 1,
            last_msg: "LOAD ok slides=${U64.to_str(total)}",
        }
    } else if cmd == "help" or cmd == "usage" {
        {
            deck_md: model.deck_md,
            slide_index: model.slide_index,
            show_notes: model.show_notes,
            outline_mode: model.outline_mode,
            steps: model.steps + 1,
            last_msg: help_text,
        }
    } else if cmd == "reset" or cmd == "clear" {
        init(0)
    } else if cmd == "quit" {
        {
            deck_md: model.deck_md,
            slide_index: model.slide_index,
            show_notes: model.show_notes,
            outline_mode: model.outline_mode,
            steps: model.steps + 1,
            last_msg: "BYE",
        }
    } else {
        slides = parse_deck(model.deck_md)
        total = slide_count(slides)
        clamped = clamp_u64_index(model.slide_index, total)
        {
            deck_md: model.deck_md,
            slide_index: clamped,
            show_notes: model.show_notes,
            outline_mode: model.outline_mode,
            steps: model.steps + 1,
            last_msg: "STATUS slide=${U64.to_str(clamped + 1)}/${U64.to_str(total)} index=${U64.to_str(clamped)}",
        }
    }
}

help_text : Str
help_text = "Commands: next (n) | prev (p) | goto <n> | notes [on|off] | overview [on|off] | load <md> | reset | clear | help | quit"

# =========================================================================
# Markdown Deck Parser (`---` delimiter, `# Title`, `Note: ...`)
# =========================================================================

parse_deck : Str -> List(Slide)
parse_deck = |md| {
    lines = Line.split_newlines_bytes(Str.to_utf8(md))
    chunks = split_slide_chunks(lines)
    slides = List.map_with_index(chunks, |chunk_lines, idx| build_slide(chunk_lines, idx))
    if List.is_empty(slides) {
        [{ index: 0, title: "Untitled Slide", body: [], speaker_notes: "" }]
    } else {
        slides
    }
}

split_slide_chunks : List(List(U8)) -> List(List(List(U8)))
split_slide_chunks = |lines| {
    acc0 = List.fold(lines, { chunks: [], cur: [], fence: no_fence }, |acc, ln| {
        trimmed = trim_ascii_ws(ln)
        next_fence = advance_fence(acc.fence, trimmed)
        if acc.fence.width > 0 or next_fence.width > 0 {
            { ..acc, cur: List.append(acc.cur, trimmed), fence: next_fence }
        } else if is_slide_divider(trimmed) {
            if List.is_empty(acc.cur) {
                acc
            } else {
                { ..acc, chunks: List.append(acc.chunks, acc.cur), cur: [] }
            }
        } else if List.is_empty(trimmed) {
            acc
        } else {
            { ..acc, cur: List.append(acc.cur, trimmed) }
        }
    })
    if List.is_empty(acc0.cur) {
        if List.is_empty(acc0.chunks) { [[]] } else { acc0.chunks }
    } else {
        List.append(acc0.chunks, acc0.cur)
    }
}

Fence : { marker : U8, width : U64 }

no_fence : Fence
no_fence = { marker: 0, width: 0 }

# Accept backtick and tilde fences in the viewer's trimmed line syntax.
# Only a bare run of the same marker (at least as long) can close it.
advance_fence : Fence, List(U8) -> Fence
advance_fence = |fence, line| {
    marker = byte_at(line, 0)
    if marker != 96 and marker != 126 {
        fence
    } else {
        width = count_markers(line, marker, 0)
        valid_info = marker != 96 or List.all(List.drop_first(line, width), |b| b != 96)
        if fence.width == 0 and width >= 3 and valid_info {
            { marker: marker, width: width }
        } else if fence.width > 0 and marker == fence.marker and width >= fence.width and width == List.len(line) {
            no_fence
        } else {
            fence
        }
    }
}

count_markers : List(U8), U8, U64 -> U64
count_markers = |line, marker, width|
    if width < List.len(line) and byte_at(line, width) == marker {
        count_markers(line, marker, width + 1)
    } else {
        width
    }

is_slide_divider : List(U8) -> Bool
is_slide_divider = |trimmed| {
    len = List.len(trimmed)
    len >= 3 and List.all(trimmed, |b| b == 45)
}

build_slide : List(List(U8)), U64 -> Slide
build_slide = |chunk_lines, idx| {
    st = List.fold(chunk_lines, { title: "", body: [], notes: [], fence: no_fence }, |acc, line_bytes| {
        len = List.len(line_bytes)
        next_fence = advance_fence(acc.fence, line_bytes)
        if acc.fence.width > 0 or next_fence.width > 0 {
            ln = Line.format_line(RocText.text_of(line_bytes))
            { ..acc, body: List.append(acc.body, ln), fence: next_fence }
        } else if acc.title == "" and len >= 2 and byte_at(line_bytes, 0) == 35 and byte_at(line_bytes, 1) == 32 {
            t = Line.format_line(RocText.text_of(trim_ascii_ws(List.sublist(line_bytes, { start: 2, len: len - 2 }))))
            { ..acc, title: t }
        } else if is_note_prefix(line_bytes) {
            note_body = Line.format_line(RocText.text_of(trim_ascii_ws(List.sublist(line_bytes, { start: 5, len: len - 5 }))))
            { ..acc, notes: List.append(acc.notes, note_body) }
        } else {
            ln = Line.format_line(RocText.text_of(line_bytes))
            { ..acc, body: List.append(acc.body, ln) }
        }
    })
    final_title = if st.title == "" { "Slide ${U64.to_str(idx + 1)}" } else { st.title }
    {
        index: idx,
        title: final_title,
        body: st.body,
        speaker_notes: Str.join_with(st.notes, " "),
    }
}

is_note_prefix : List(U8) -> Bool
is_note_prefix = |bytes| {
    if List.len(bytes) < 5 {
        Bool.False
    } else {
        lower5 = lowercase_bytes(List.sublist(bytes, { start: 0, len: 5 }))
        byte_at(lower5, 0) == 110
        and byte_at(lower5, 1) == 111
        and byte_at(lower5, 2) == 116
        and byte_at(lower5, 3) == 101
        and byte_at(lower5, 4) == 58
    }
}

slide_count : List(Slide) -> U64
slide_count = |slides| {
    n = List.len(slides)
    if n == 0 { 1 } else { n }
}

clamp_u64_index : U64, U64 -> U64
clamp_u64_index = |idx, total| {
    if total == 0 {
        0
    } else if idx >= total {
        total - 1
    } else {
        idx
    }
}

clamp_i64_index : I64, U64 -> U64
clamp_i64_index = |idx, total| {
    if total == 0 or idx <= 0.I64 {
        0
    } else {
        u = idx.to_u64_wrap()
        if u >= total { total - 1 } else { u }
    }
}

active_slide : List(Slide), U64 -> Slide
active_slide = |slides, idx| {
    clamped = clamp_u64_index(idx, slide_count(slides))
    List.get(slides, clamped) ?? { index: 0, title: "Untitled Slide", body: [], speaker_notes: "" }
}

# =========================================================================
# Semantic JSON v1 (`view` / `layout`), `stdio_view`, `records`, `snapshot`/`restore`
# =========================================================================

view : Model -> Str
view = |model| render_semantic(model, 120, 40)

layout : Model, U64, U64 -> Str
layout = |model, w, h| render_semantic(model, w, h)

render_semantic : Model, U64, U64 -> Str
render_semantic = |model, _w, _h| {
    slides = parse_deck(model.deck_md)
    total = slide_count(slides)
    clamped = clamp_u64_index(model.slide_index, total)
    cur = active_slide(slides, clamped)

    toolbar = Ui.toolbar(
        "Deck Controls",
        [
            Ui.button("prev", "Prev Slide"),
            Ui.button("next", "Next Slide"),
            Ui.button("notes", if model.show_notes { "Hide Notes" } else { "Show Notes" }),
            Ui.button("overview", if model.outline_mode { "Slide View" } else { "Overview Grid" }),
        ],
    )

    overview_items = List.map(slides, |s| {
        marker = if s.index == clamped { "*" } else { " " }
        Ui.item([
            Ui.link_action(
                "#slide-${U64.to_str(s.index)}",
                "${marker} ${U64.to_str(s.index + 1)}. ${s.title}",
                "goto ${U64.to_str(s.index)}",
            ),
        ])
    })
    overview_panel = Ui.nav("Overview Grid", [Ui.list("ordered", overview_items)])

    main_panel = if model.outline_mode {
        grid_cards = List.map(slides, |s| {
            badge = if s.index == clamped { " [active]" } else { "" }
            Ui.card(
                "Slide ${U64.to_str(s.index + 1)}${badge}: ${s.title}",
                [
                    Ui.text(if s.speaker_notes == "" { "(no speaker notes)" } else { s.speaker_notes }),
                    Ui.button("goto ${U64.to_str(s.index)}", "Open Slide ${U64.to_str(s.index + 1)}"),
                ],
            )
        })
        Ui.section("Overview Grid (${U64.to_str(total)} Slides)", grid_cards)
    } else {
        body_nodes = List.map(cur.body, |line| Ui.text(line))
        notes_nodes = if model.show_notes and cur.speaker_notes != "" {
            [Ui.section("Speaker Notes", [Ui.note(cur.speaker_notes)])]
        } else {
            []
        }
        slide_card = Ui.card(
            "Slide ${U64.to_str(clamped + 1)} of ${U64.to_str(total)} - ${cur.title}",
            List.concat([Ui.heading(1.U8, cur.title)], List.concat(body_nodes, notes_nodes)),
        )
        Ui.split("h", [28.U16, 72.U16], [overview_panel, slide_card])
    }

    notes_flag = if model.show_notes { "on" } else { "off" }
    mode_flag = if model.outline_mode { "overview" } else { "slide" }
    status = Ui.status_bar_text(
        "Deck Status",
        "Slide ${U64.to_str(clamped + 1)}/${U64.to_str(total)} (index=${U64.to_str(clamped)}) | notes=${notes_flag} | mode=${mode_flag} | ${model.last_msg}",
    )

    root = Ui.document([
        Ui.page("Decks - ${cur.title}", [toolbar, main_panel, Ui.text(help_text), status]),
    ])

    actions = [
        Ui.action("prev", "prev", "Previous Slide"),
        Ui.action("next", "next", "Next Slide"),
        Ui.action("notes", "notes", "Toggle Speaker Notes"),
        Ui.action("overview", "overview", "Toggle Overview Grid"),
        Ui.action("reset", "reset", "Reset Deck"),
        Ui.action("help", "help", "Show Help"),
    ]

    Ui.render_json(Ui.doc("Decks - ${cur.title}", root, actions))
}

stdio_view : Model -> Str
stdio_view = |model| {
    slides = parse_deck(model.deck_md)
    total = slide_count(slides)
    clamped = clamp_u64_index(model.slide_index, total)
    cur = active_slide(slides, clamped)
    notes_flag = if model.show_notes { "on" } else { "off" }
    mode_flag = if model.outline_mode { "overview" } else { "slide" }

    header = [
        "DECKS slide=${U64.to_str(clamped + 1)}/${U64.to_str(total)} clamped_index=${U64.to_str(clamped)} notes=${notes_flag} mode=${mode_flag}",
        "TITLE: ${cur.title}",
    ]

    content_lines = if model.outline_mode {
        List.map(slides, |s| {
            mark = if s.index == clamped { "*" } else { " " }
            "  ${mark} [${U64.to_str(s.index)}] ${s.title}"
        })
    } else {
        body_lines = List.map(cur.body, |ln| "  ${ln}")
        note_lines = if model.show_notes and cur.speaker_notes != "" {
            ["NOTE: ${cur.speaker_notes}"]
        } else {
            []
        }
        List.concat(body_lines, note_lines)
    }

    Line.format_lines(List.concat(header, List.append(content_lines, model.last_msg)))
}

records : Model -> Str
records = |model| {
    slides = parse_deck(model.deck_md)
    total = slide_count(slides)
    clamped = clamp_u64_index(model.slide_index, total)
    cur = active_slide(slides, clamped)

    overview_json = List.map(slides, |s| {
        RocJson.Object([
            { key: "index", value: RocJson.Number(U64.to_str(s.index)) },
            { key: "title", value: RocJson.String(s.title) },
            { key: "active", value: RocJson.Bool(s.index == clamped) },
            { key: "has_notes", value: RocJson.Bool(s.speaker_notes != "") },
        ])
    })

    body_json = List.map(cur.body, |ln| RocJson.String(ln))

    RocJson.encode_or(
        RocJson.Object([
            { key: "app_id", value: RocJson.String("decks") },
            { key: "clamped_index", value: RocJson.Number(U64.to_str(clamped)) },
            { key: "total_slides", value: RocJson.Number(U64.to_str(total)) },
            { key: "title", value: RocJson.String(cur.title) },
            { key: "body", value: RocJson.Array(body_json) },
            { key: "speaker_notes", value: RocJson.String(cur.speaker_notes) },
            { key: "show_notes", value: RocJson.Bool(model.show_notes) },
            { key: "outline_mode", value: RocJson.Bool(model.outline_mode) },
            { key: "overview", value: RocJson.Array(overview_json) },
            { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
        ]),
    "{}")
}

snapshot : Model -> Str
snapshot = |model| {
    RocJson.encode_or(
        RocJson.Object([
            { key: "v", value: RocJson.Number("1") },
            { key: "deck_md", value: RocJson.String(model.deck_md) },
            { key: "slide_index", value: RocJson.Number(U64.to_str(model.slide_index)) },
            { key: "show_notes", value: RocJson.Bool(model.show_notes) },
            { key: "outline_mode", value: RocJson.Bool(model.outline_mode) },
            { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
            { key: "last_msg", value: RocJson.String(model.last_msg) },
        ]),
    "{}")
}

restore : Str -> Model
restore = |raw| {
    match RocJson.decode(raw) {
        Err(_) => init(0)
        Ok(obj) => {
            ver = json_u64_or(obj, "v", 0)
            md = RocJson.get_string_or(obj, "deck_md", "")
            if ver != 1 or md == "" {
                init(0)
            } else {
                slides = parse_deck(md)
                total = slide_count(slides)
                idx = clamp_u64_index(json_u64_or(obj, "slide_index", 0), total)
                {
                    deck_md: md,
                    slide_index: idx,
                    show_notes: RocJson.get_bool_or(obj, "show_notes", Bool.True),
                    outline_mode: RocJson.get_bool_or(obj, "outline_mode", Bool.False),
                    steps: json_u64_or(obj, "steps", 0),
                    last_msg: RocJson.get_string_or(obj, "last_msg", "RESTORED"),
                }
            }
        }
    }
}

# =========================================================================
# Wasm32-Safe Byte, Signed Integer & JSON Helpers
# =========================================================================

split_raw_command : Str -> { cmd : Str, rest_bytes : List(U8) }
split_raw_command = |raw| {
    bytes = Str.to_utf8(raw)
    len = List.len(bytes)
    start = skip_ascii_ws(bytes, 0, len)
    if start >= len {
        { cmd: "", rest_bytes: [] }
    } else {
        end_cmd = find_ascii_ws(bytes, start, len)
        cmd_raw = List.sublist(bytes, { start: start, len: end_cmd - start })
        cmd_clean = if List.len(cmd_raw) > 0 and byte_at(cmd_raw, 0) == 47 {
            List.sublist(cmd_raw, { start: 1, len: List.len(cmd_raw) - 1 })
        } else {
            cmd_raw
        }
        cmd = RocText.text_of(lowercase_bytes(cmd_clean))
        rest_start = if end_cmd < len and (byte_at(bytes, end_cmd) == 32 or byte_at(bytes, end_cmd) == 9) {
            end_cmd + 1
        } else {
            end_cmd
        }
        rest = if rest_start >= len {
            []
        } else {
            List.sublist(bytes, { start: rest_start, len: len - rest_start })
        }
        { cmd: cmd, rest_bytes: rest }
    }
}

unescape_newlines_bytes : List(U8) -> List(U8)
unescape_newlines_bytes = |bytes| unescape_nl_loop(bytes, 0, List.len(bytes), [])

unescape_nl_loop : List(U8), U64, U64, List(U8) -> List(U8)
unescape_nl_loop = |bytes, idx, len, acc| {
    if idx >= len {
        acc
    } else {
        b = byte_at(bytes, idx)
        if b == 92 and idx + 1 < len and byte_at(bytes, idx + 1) == 110 {
            unescape_nl_loop(bytes, idx + 2, len, List.append(acc, 10.U8))
        } else {
            unescape_nl_loop(bytes, idx + 1, len, List.append(acc, b))
        }
    }
}

skip_ascii_ws : List(U8), U64, U64 -> U64
skip_ascii_ws = |bytes, idx, len| {
    if idx >= len {
        len
    } else {
        b = byte_at(bytes, idx)
        if b == 32 or b == 9 or b == 10 or b == 13 {
            skip_ascii_ws(bytes, idx + 1, len)
        } else {
            idx
        }
    }
}

find_ascii_ws : List(U8), U64, U64 -> U64
find_ascii_ws = |bytes, idx, len| {
    if idx >= len {
        len
    } else {
        b = byte_at(bytes, idx)
        if b == 32 or b == 9 or b == 10 or b == 13 {
            idx
        } else {
            find_ascii_ws(bytes, idx + 1, len)
        }
    }
}

trim_ascii_ws : List(U8) -> List(U8)
trim_ascii_ws = |bytes| {
    len = List.len(bytes)
    start = skip_ascii_ws(bytes, 0, len)
    end = trim_end_ws(bytes, len)
    if start >= end {
        []
    } else {
        List.sublist(bytes, { start: start, len: end - start })
    }
}

trim_end_ws : List(U8), U64 -> U64
trim_end_ws = |bytes, end| {
    if end == 0 {
        0
    } else {
        b = byte_at(bytes, end - 1)
        if b == 32 or b == 9 or b == 10 or b == 13 {
            trim_end_ws(bytes, end - 1)
        } else {
            end
        }
    }
}

trim_end_crlf_bytes : List(U8) -> List(U8)
trim_end_crlf_bytes = |bytes| {
    end = trim_end_crlf(bytes, List.len(bytes))
    List.sublist(bytes, { start: 0, len: end })
}

trim_end_crlf : List(U8), U64 -> U64
trim_end_crlf = |bytes, end| {
    if end == 0 {
        0
    } else {
        b = byte_at(bytes, end - 1)
        if b == 10 or b == 13 {
            trim_end_crlf(bytes, end - 1)
        } else {
            end
        }
    }
}

lowercase_ascii : Str -> Str
lowercase_ascii = |s| RocText.text_of(lowercase_bytes(Str.to_utf8(s)))

lowercase_bytes : List(U8) -> List(U8)
lowercase_bytes = |bytes| List.map(bytes, |b| if b >= 65 and b <= 90 { b + 32 } else { b })

parse_i64_or : Str, I64 -> I64
parse_i64_or = |s, fallback| {
    bytes = trim_ascii_ws(Str.to_utf8(s))
    len = List.len(bytes)
    if len == 0 {
        fallback
    } else {
        b0 = byte_at(bytes, 0)
        if b0 == 45 {
            if len == 1 {
                fallback
            } else {
                parse_i64_digits(bytes, 1, len, 0.I64, Bool.True, fallback)
            }
        } else if b0 == 43 {
            if len == 1 {
                fallback
            } else {
                parse_i64_digits(bytes, 1, len, 0.I64, Bool.False, fallback)
            }
        } else {
            parse_i64_digits(bytes, 0, len, 0.I64, Bool.False, fallback)
        }
    }
}

parse_i64_digits : List(U8), U64, U64, I64, Bool, I64 -> I64
parse_i64_digits = |bytes, idx, len, acc, neg, fallback| {
    if idx >= len {
        if neg { 0.I64 - acc } else { acc }
    } else {
        b = byte_at(bytes, idx)
        if b >= 48 and b <= 57 {
            next_acc = if acc > 1000000000.I64 {
                1000000000.I64
            } else {
                acc * 10.I64 + (b - 48).to_u64().to_i64_wrap()
            }
            parse_i64_digits(bytes, idx + 1, len, next_acc, neg, fallback)
        } else {
            fallback
        }
    }
}

json_u64_or : RocJson, Str, U64 -> U64
json_u64_or = |obj, key, fallback| RocJson.get_digits_u64_or(obj, key, 19, fallback)

byte_at : List(U8), U64 -> U8
byte_at = |bytes, idx| List.get(bytes, idx) ?? 0.U8

# =========================================================================
# Inline Expect Tests
# =========================================================================

# Default 4-slide deck splits on --- cleanly and renders Semantic JSON v1 without OUT_OF_RANGE or ESC
expect {
    m0 = init(0)
    slides = parse_deck(m0.deck_md)
    v = view(m0)
    sv = stdio_view(m0)
    rec = records(m0)
    List.len(slides) == 4
    and Str.contains(v, "\"kind\":\"semantic\"")
    and !Str.contains(v, "OUT_OF_RANGE")
    and !Line.has_escape(sv)
    and Str.contains(rec, "\"clamped_index\":0")
    and Str.contains(rec, "\"total_slides\":4")
    and Str.contains(rec, "\"overview\":[")
    and wants(m0) == "{}"
}

# Navigation next / prev advances and retreats slide content cleanly
expect {
    m0 = init(0)
    m1 = update(m0, 1, "next")
    m2 = update(m1, 1, "next")
    m3 = update(m2, 1, "prev")
    m1.slide_index == 1
    and m2.slide_index == 2
    and m3.slide_index == 1
    and Str.contains(records(m1), "\"title\":\"Semantic JSON v1 Surfaces\"")
}

# Safe index clamping: goto -5 clamps to 0, goto 999 clamps to total - 1, NEVER OUT_OF_RANGE
expect {
    m0 = init(0)
    m_neg = update(m0, 1, "goto -5")
    m_over = update(m0, 1, "goto 999")
    m_neg.slide_index == 0
    and m_over.slide_index == 3
    and Str.contains(records(m_neg), "\"clamped_index\":0")
    and Str.contains(records(m_over), "\"clamped_index\":3")
    and !Str.contains(view(m_neg), "OUT_OF_RANGE")
    and !Str.contains(view(m_over), "OUT_OF_RANGE")
    and !Str.contains(stdio_view(m_neg), "OUT_OF_RANGE")
    and !Str.contains(stdio_view(m_over), "OUT_OF_RANGE")
}

# Speaker notes toggle and overview / outline mode
expect {
    m0 = init(0)
    m_hide = update(m0, 1, "notes")
    m_show = update(m_hide, 1, "notes")
    m_ov = update(m_show, 1, "overview")
    m_out = update(m_ov, 1, "outline")
    !m_hide.show_notes
    and m_show.show_notes
    and m_ov.outline_mode
    and !m_out.outline_mode
    and Str.contains(records(m_ov), "\"outline_mode\":true")
    and Str.contains(records(m_show), "\"speaker_notes\":")
    and Str.contains(stdio_view(m_show), "NOTE:")
}

# Custom load splits on --- lines and clamps correctly
expect {
    m0 = init(0)
    m1 = update(m0, 1, "load # Alpha\\nFirst point\\nNote: Alpha note\\n---\\n# Beta\\nSecond point\\nNote: Beta note")
    m2 = update(m1, 1, "goto 50")
    slides = parse_deck(m1.deck_md)
    List.len(slides) == 2
    and m2.slide_index == 1
    and Str.contains(records(m2), "\"title\":\"Beta\"")
    and Str.contains(records(m2), "\"speaker_notes\":\"Beta note\"")
}

# Snapshot / restore round-trip and total malformed restore
expect {
    m1 = update(update(update(init(0), 1, "goto 2"), 1, "notes"), 1, "overview")
    rt = restore(snapshot(m1))
    bad = restore("<<<malformed-not-json-\u(00)-snapshot>>>")
    snapshot(rt) == snapshot(m1)
    and view(rt) == view(m1)
    and records(rt) == records(m1)
    and bad.slide_index == 0
    and bad.show_notes
    and !bad.outline_mode
}

# Markdown source examples are body text, not separators or slide metadata.
expect {
    md = Str.join_with(["````md", "# literal code", "Note: literal code", "```", "~~~", "---", "````", "# Actual start", "Note: actual speaker", "```inline```", "---", "# Second", "~~~text", "---", "~~~", "---", "# Last"], "\\n")
    loaded = update(init(0), 1, "load ${md}")
    slides = parse_deck(loaded.deck_md)
    first = active_slide(slides, 0)
    second = active_slide(slides, 1)
    last = active_slide(slides, 2)
    List.len(slides) == 3
    and first.title == "Actual start"
    and first.speaker_notes == "actual speaker"
    and List.any(first.body, |line| line == "# literal code")
    and List.any(first.body, |line| line == "Note: literal code")
    and List.any(first.body, |line| line == "---")
    and List.any(first.body, |line| line == "```inline```")
    and second.title == "Second"
    and List.any(second.body, |line| line == "---")
    and last.title == "Last"
}

# UX conformance oracle: help/usage preserve deck state without leaking across mutations; reset/clear restore default deck; semantic view exposes help and reset.
expect {
    m_mod = update(update(update(init(0), 1, "load # Custom\\nBody"), 1, "notes off"), 1, "overview on")
    m_help = update(m_mod, 1, "help")
    m_usage = update(m_mod, 1, "usage")
    m_after = update(m_help, 1, "next")
    m_reset = update(m_mod, 1, "reset")
    m_clear = update(m_mod, 1, "clear")
    m_help.last_msg == help_text
    and m_usage.last_msg == help_text
    and m_help.deck_md == m_mod.deck_md
    and !m_help.show_notes
    and m_help.outline_mode
    and !Str.contains(m_after.last_msg, "Commands:")
    and m_reset.deck_md == default_deck_md
    and m_reset.slide_index == 0
    and m_reset.show_notes
    and !m_reset.outline_mode
    and m_clear.deck_md == default_deck_md
    and Str.contains(view(init(0)), "\"id\":\"reset\"")
    and Str.contains(view(init(0)), "\"id\":\"help\"")
}
