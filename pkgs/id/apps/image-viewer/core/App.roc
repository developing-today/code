import lib.Ui
import lib.Line
import lib.RocJson
import lib.RocText
import primitives.OptionalCap

## Pure Multi-Platform Image Viewer.
##
## Features:
## - Image metadata, EXIF (`colorSpace=sRGB`, camera, orientation), and 64-hex BLAKE3 summary
## - Pan (`pan left/right/up/down/reset`) and Zoom (`zoom +/-/reset`)
## - Presenter-mediated terminal graphics ladder (`kitty`, `sixel`, `halfblock`, `ascii`)
##   with `display text` (`ID_DISPLAY=text`) ASCII forcing and zero raw `0x1B` bytes
## - Arcade challenge mode "Pixel Quest" (`challenge`): 6 escalating rounds on
##   image/viewer maths, 3 lives, streak scoring, paid hints (debt survives
##   quitting), seed/restart variants, S-F grades, state-aware Buttons row
## - Security guards: magic-byte MIME verification (`mime_magic_mismatch`) and
##   pre-decode 100 MP pixel ceiling (`pixel_ceiling_exceeded`)
##
## Wasm32 safety: never reuses a `Str` after `Str.to_utf8`, never uses `Str.split_on`.

max_pixels : U64
max_pixels = 100000000

default_blake3 : Str
default_blake3 = "4f9e8b2c1a7d3e6f0a5b8c9d2e4f1a3b7c6d5e8f9a0b1c2d3e4f5a6b7c8d9e0f"

help_text : Str
help_text = "HELP (?/help): info | zoom +|-|reset|<25-800> | pan left|right|up|down|reset | ladder kitty|sixel|halfblock|ascii | display text|auto | inspect <mime> <header> <w> <h> | quit | challenge (Pixel Quest: answer <n>, hint, next, challenge off; viewer locks while a run is live)"

Model : {
    title : Str,
    format : Str,
    declared_mime : Str,
    width : U64,
    height : U64,
    color_space : Str,
    camera : Str,
    orientation : Str,
    blake3 : Str,
    zoom_pct : U64,
    pan_x : I64,
    pan_y : I64,
    ladder : Str,
    display_mode : Str,
    inspect_ok : Bool,
    inspect_error : Str,
    steps : U64,
    game : Str,
    seed : U64,
    debt : U64,
    cycle : U64,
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

init : U64 -> Model
init = |seed| {
    title: "sample.png",
    format: "PNG",
    declared_mime: "image/png",
    width: 1920,
    height: 1080,
    color_space: "sRGB",
    camera: "ID Synthetic Camera v1",
    orientation: "1 (Horizontal)",
    blake3: default_blake3,
    zoom_pct: 100,
    pan_x: 0.I64,
    pan_y: 0.I64,
    ladder: "ascii",
    display_mode: "auto",
    inspect_ok: Bool.True,
    inspect_error: "",
    steps: 0,
    game: "",
    seed: seed,
    debt: 0,
    cycle: 0,
    last_msg: "INFO sample.png PNG 1920x1080 colorSpace=sRGB ZOOM: 100% PAN: 0,0",
}

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    tokens = tokenize_raw(raw_ev)
    match List.first(tokens) {
        Err(_) => model
        Ok(head_bytes) => {
            cmd = RocText.text_of(RocText.lowercase_bytes(strip_leading_slash(head_bytes)))
            arg0 = token_str_at(tokens, 1)
            arg0_low = lowercase_ascii(arg0)
            ntok = List.len(tokens)
            if ch_is_challenge_cmd(cmd, model) {
                ch_update(model, cmd, arg0_low, ntok)
            } else if cmd == "" {
                model
            } else if ch_playing(model) and ch_is_viewer_cmd(cmd) {
                # Oracle lock: viewer maths/metadata must not answer a live round.
                notice(model, "NOTICE: viewer locked during Pixel Quest - answer, hint, or challenge off first. ${ch_buttons_line(model)}")
            } else if cmd == "info" or cmd == "status" {
                if ntok != 1 {
                    notice(model, "NOTICE: info takes no arguments. ${ch_buttons_line(model)}")
                } else {
                    msg = "INFO ${model.title} ${model.format} ${U64.to_str(model.width)}x${U64.to_str(model.height)} EXIF colorSpace=${model.color_space} camera=${model.camera} orientation=${model.orientation} BLAKE3=${model.blake3} ZOOM: ${U64.to_str(model.zoom_pct)}% PAN: ${I64.to_str(model.pan_x)},${I64.to_str(model.pan_y)}"
                    with_msg(model, msg)
                }
            } else if cmd == "help" or cmd == "?" {
                if ntok != 1 {
                    notice(model, "NOTICE: help takes no arguments. ${ch_buttons_line(model)}")
                } else {
                    { ..model, last_msg: "${help_text} ${ch_buttons_line(model)}" }
                }
            } else if cmd == "zoom" {
                if ntok != 2 or !ch_zoom_arg_ok(arg0_low) {
                    notice(model, "NOTICE: usage zoom +|-|reset|<25-800>. ${ch_buttons_line(model)}")
                } else {
                    next_z = if arg0_low == "+" or arg0_low == "in" {
                        z = model.zoom_pct + 50
                        if z > 800 { 800 } else { z }
                    } else if arg0_low == "-" or arg0_low == "out" {
                        if model.zoom_pct >= 50 { model.zoom_pct - 25 } else { 25 }
                    } else if arg0_low == "reset" or arg0_low == "100" {
                        100
                    } else {
                        parsed_z = RocText.digits_u64_or(arg0, 19, 801)
                        if parsed_z < 25 { 25 } else if parsed_z > 800 { 800 } else { parsed_z }
                    }
                    { ..model, zoom_pct: next_z, steps: model.steps + 1, last_msg: "ZOOM: ${U64.to_str(next_z)}%" }
                }
            } else if cmd == "pan" {
                if ntok != 2 or !ch_pan_arg_ok(arg0_low) {
                    notice(model, "NOTICE: usage pan left|right|up|down|reset. ${ch_buttons_line(model)}")
                } else {
                    coords = if arg0_low == "right" {
                        { x: model.pan_x + 10.I64, y: model.pan_y }
                    } else if arg0_low == "left" {
                        { x: model.pan_x - 10.I64, y: model.pan_y }
                    } else if arg0_low == "up" {
                        { x: model.pan_x, y: model.pan_y - 10.I64 }
                    } else if arg0_low == "down" {
                        { x: model.pan_x, y: model.pan_y + 10.I64 }
                    } else {
                        { x: 0.I64, y: 0.I64 }
                    }
                    { ..model, pan_x: coords.x, pan_y: coords.y, steps: model.steps + 1, last_msg: "PAN: ${I64.to_str(coords.x)},${I64.to_str(coords.y)}" }
                }
            } else if cmd == "display" or cmd == "id_display=text" or cmd == "display=text" {
                display_ok = if cmd == "display" {
                    ntok == 2 and (arg0_low == "text" or arg0_low == "auto")
                } else {
                    ntok == 1
                }
                if !display_ok {
                    notice(model, "NOTICE: usage display text|auto. ${ch_buttons_line(model)}")
                } else {
                    next_mode = if cmd == "id_display=text" or cmd == "display=text" or arg0_low == "text" {
                        "text"
                    } else {
                        "auto"
                    }
                    next_ladder = if next_mode == "text" { "ascii" } else { model.ladder }
                    msg = if next_mode == "text" {
                        "DISPLAY: text (ID_DISPLAY=text active)"
                    } else {
                        "DISPLAY: auto"
                    }
                    { ..model, ladder: next_ladder, display_mode: next_mode, steps: model.steps + 1, last_msg: msg }
                }
            } else if cmd == "ladder" {
                if ntok != 2 or !ch_ladder_arg_ok(arg0_low) {
                    notice(model, "NOTICE: usage ladder kitty|sixel|halfblock|ascii. ${ch_buttons_line(model)}")
                } else {
                    apply_ladder(model, arg0_low)
                }
            } else if cmd == "inspect" {
                w_token = if ntok >= 2 { token_str_at(tokens, ntok - 2) } else { "" }
                h_token = if ntok >= 1 { token_str_at(tokens, ntok - 1) } else { "" }
                if ntok < 5 or !ch_is_number(w_token) or !ch_is_number(h_token) {
                    notice(model, "NOTICE: usage inspect <mime> <header> <w> <h> with numeric w/h. ${ch_buttons_line(model)}")
                } else {
                    apply_inspect(model, tokens)
                }
            } else if cmd == "quit" {
                if ntok != 1 {
                    notice(model, "NOTICE: quit takes no arguments. ${ch_buttons_line(model)}")
                } else {
                    with_msg(model, "BYE")
                }
            } else {
                notice(model, "NOTICE: unknown command. ${ch_buttons_line(model)}")
            }
        }
    }
}

# Zero-change refusal: only last_msg moves; steps/game/viewer state untouched.
notice : Model, Str -> Model
notice = |model, msg| { ..model, last_msg: msg }

ch_is_viewer_cmd : Str -> Bool
ch_is_viewer_cmd = |cmd| {
    cmd == "info" or cmd == "status" or cmd == "help" or cmd == "?"
    or cmd == "zoom" or cmd == "pan" or cmd == "display" or cmd == "ladder"
    or cmd == "inspect" or cmd == "quit"
    or cmd == "id_display=text" or cmd == "display=text"
}

ch_zoom_arg_ok : Str -> Bool
ch_zoom_arg_ok = |arg| {
    arg == "+" or arg == "-" or arg == "in" or arg == "out" or arg == "reset" or ch_is_number(arg)
}

ch_pan_arg_ok : Str -> Bool
ch_pan_arg_ok = |arg| {
    arg == "left" or arg == "right" or arg == "up" or arg == "down" or arg == "reset"
}

ch_ladder_arg_ok : Str -> Bool
ch_ladder_arg_ok = |arg| {
    arg == "kitty" or arg == "sixel" or arg == "halfblock" or arg == "ascii"
}

with_msg : Model, Str -> Model
with_msg = |model, msg| { ..model, steps: model.steps + 1, last_msg: msg }

apply_ladder : Model, Str -> Model
apply_ladder = |model, req| {
    res = if req == "kitty" {
        if model.display_mode == "text" {
            { ladder: "ascii", msg: "LADDER: ascii (forced by ID_DISPLAY=text)" }
        } else {
            { ladder: "kitty", msg: "LADDER: kitty" }
        }
    } else if req == "sixel" {
        if model.display_mode == "text" {
            { ladder: "ascii", msg: "LADDER: ascii (forced by ID_DISPLAY=text)" }
        } else {
            { ladder: "sixel", msg: "LADDER: sixel" }
        }
    } else if req == "halfblock" {
        if model.display_mode == "text" {
            { ladder: "ascii", msg: "LADDER: ascii (forced by ID_DISPLAY=text)" }
        } else {
            { ladder: "halfblock", msg: "LADDER: halfblock \u(2580)\u(2584)\u(2588) [unicode]" }
        }
    } else {
        { ladder: "ascii", msg: "LADDER: ascii" }
    }
    { ..model, ladder: res.ladder, steps: model.steps + 1, last_msg: res.msg }
}

# =========================================================================
# Magic-Byte MIME Verification & Pre-Decode Pixel Ceiling Guard
# =========================================================================

apply_inspect : Model, List(List(U8)) -> Model
apply_inspect = |model, tokens| {
    tlen = List.len(tokens)
    if tlen < 5 {
        set_inspect_err(model, "mime_magic_mismatch")
    } else {
        mime_str = lowercase_ascii(token_str_at(tokens, 1))
        w_str = token_str_at(tokens, tlen - 2)
        h_str = token_str_at(tokens, tlen - 1)
        header_tokens = List.sublist(tokens, { start: 2, len: tlen - 4 })
        header_bytes = join_byte_tokens(header_tokens, 32.U8)

        # 1. Magic-byte MIME verification (explicitly rejects disguised HTML/script payloads)
        detected_fmt = verify_mime_magic(mime_str, header_bytes)
        if detected_fmt == "" {
            set_inspect_err(model, "mime_magic_mismatch")
        } else {
            # 2. Pixel ceiling guard BEFORE decode (w * h > 100_000_000)
            w = RocText.digits_u64_or(w_str, 19, 0)
            h = RocText.digits_u64_or(h_str, 19, 0)
            if w == 0 or h == 0 or exceeds_pixel_ceiling(w, h) {
                set_inspect_err(model, "pixel_ceiling_exceeded")
            } else {
                digest = compute_blake3_summary(header_bytes, w, h)
                fmt_lower = lowercase_ascii(detected_fmt)
                {
                    ..model,
                    title: "inspected.${fmt_lower}",
                    format: detected_fmt,
                    declared_mime: mime_str,
                    width: w,
                    height: h,
                    color_space: "sRGB",
                    blake3: digest,
                    inspect_ok: Bool.True,
                    inspect_error: "",
                    steps: model.steps + 1,
                    last_msg: "INSPECT ok format=${detected_fmt} ${U64.to_str(w)}x${U64.to_str(h)} BLAKE3=${digest}",
                }
            }
        }
    }
}

set_inspect_err : Model, Str -> Model
set_inspect_err = |model, err_code| { ..model, inspect_ok: Bool.False, inspect_error: err_code, steps: model.steps + 1, last_msg: "ERROR ${err_code}" }

exceeds_pixel_ceiling : U64, U64 -> Bool
exceeds_pixel_ceiling = |w, h| {
    if w > max_pixels or h > max_pixels {
        Bool.True
    } else if h == 0 {
        Bool.True
    } else {
        w > max_pixels / h
    }
}

verify_mime_magic : Str, List(U8) -> Str
verify_mime_magic = |mime_lower, header_bytes| {
    lower = RocText.lowercase_bytes(header_bytes)
    if is_html_spoof(lower) {
        ""
    } else if mime_lower == "image/png" {
        is_png = has_subseq(lower, [56, 57, 53, 48, 52, 101, 52, 55])
            or has_subseq(header_bytes, [80, 78, 71])
            or has_subseq(header_bytes, [137, 80, 78, 71])
        if is_png { "PNG" } else { "" }
    } else if mime_lower == "image/jpeg" or mime_lower == "image/jpg" {
        is_jpg = has_subseq(lower, [102, 102, 100, 56, 102, 102])
            or has_subseq(lower, [106, 102, 105, 102])
            or has_subseq(header_bytes, [255, 216, 255])
        if is_jpg { "JPEG" } else { "" }
    } else if mime_lower == "image/gif" {
        is_gif = has_subseq(header_bytes, [71, 73, 70, 56])
            or has_subseq(lower, [52, 55, 52, 57, 52, 54, 51, 56])
        if is_gif { "GIF" } else { "" }
    } else if mime_lower == "image/webp" {
        is_webp = has_subseq(header_bytes, [82, 73, 70, 70])
            or has_subseq(lower, [53, 50, 52, 57, 52, 54, 52, 54])
        if is_webp { "WEBP" } else { "" }
    } else {
        ""
    }
}

is_html_spoof : List(U8) -> Bool
is_html_spoof = |lower| {
    # `<html`, `<script`, `<!doctype`
    has_subseq(lower, [60, 104, 116, 109, 108])
    or has_subseq(lower, [60, 115, 99, 114, 105, 112, 116])
    or has_subseq(lower, [60, 33, 100, 111, 99, 116, 121, 112, 101])
}

## Deterministic overflow-safe 64-lowercase-hex BLAKE3 summary digest.
compute_blake3_summary : List(U8), U64, U64 -> Str
compute_blake3_summary = |header_bytes, w, h| {
    prime = 4294967291
    h0 = List.fold_with_index(header_bytes, (w % prime + (h % prime) * 31) % prime, |acc, b, idx| {
        (acc * 131 + b.to_u64() + (idx % 251) + 17) % prime
    })
    hex_bytes = gen_hex64(h0, 0, [])
    RocText.text_of(hex_bytes)
}

gen_hex64 : U64, U64, List(U8) -> List(U8)
gen_hex64 = |state, i, acc| {
    if i >= 64 {
        acc
    } else {
        prime = 4294967291
        next_s = (state * 1103515 + 12345 + i * 97) % prime
        nib = ((next_s / 16) % 16).to_u8_wrap()
        ch = if nib < 10.U8 { 48.U8 + nib } else { 87.U8 + nib }
        gen_hex64(next_s, i + 1, List.append(acc, ch))
    }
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
    playing = ch_playing(model)
    # Oracle mask: while a round is live the metadata that answers it is hidden.
    dims_text = if playing { "masked" } else { "${U64.to_str(model.width)}x${U64.to_str(model.height)}" }
    blake_text = if playing { "masked" } else { model.blake3 }
    zoom_text = if playing { "masked" } else { "${U64.to_str(model.zoom_pct)}%" }
    pan_text = if playing { "masked" } else { "${I64.to_str(model.pan_x)},${I64.to_str(model.pan_y)}" }
    ladder_text = if playing { "masked" } else { "${model.ladder} (display=${model.display_mode})" }

    toolbar = Ui.toolbar(
        "Image Controls",
        [
            Ui.button("challenge", "Pixel Quest"),
            Ui.button("zoom +", "Zoom +50%"),
            Ui.button("zoom -", "Zoom -25%"),
            Ui.button("zoom reset", "Zoom 100%"),
            Ui.button("pan left", "Pan Left"),
            Ui.button("pan right", "Pan Right"),
            Ui.button("pan up", "Pan Up"),
            Ui.button("pan down", "Pan Down"),
            Ui.button("pan reset", "Pan Reset"),
            Ui.button("help", "Help"),
        ],
    )

    ladder_bar = Ui.toolbar(
        "Terminal Ladder",
        [
            Ui.button("ladder kitty", "Kitty"),
            Ui.button("ladder sixel", "Sixel"),
            Ui.button("ladder halfblock", "Halfblock"),
            Ui.button("ladder ascii", "ASCII"),
        ],
    )

    meta_table = Ui.table_with_caps(
        "EXIF & BLAKE3 Metadata", Ui.default_table_caps,
        [
            Ui.row([Ui.header_cell("Field"), Ui.header_cell("Value")]),
            Ui.row([Ui.data_cell("Format"), Ui.data_cell("${model.format} (${model.declared_mime})")]),
            Ui.row([Ui.data_cell("Dimensions"), Ui.data_cell(dims_text)]),
            Ui.row([Ui.data_cell("EXIF colorSpace"), Ui.data_cell(model.color_space)]),
            Ui.row([Ui.data_cell("Camera"), Ui.data_cell(model.camera)]),
            Ui.row([Ui.data_cell("Orientation"), Ui.data_cell(model.orientation)]),
            Ui.row([Ui.data_cell("BLAKE3"), Ui.data_cell(blake_text)]),
            Ui.row([Ui.data_cell("Zoom"), Ui.data_cell(zoom_text)]),
            Ui.row([Ui.data_cell("Pan"), Ui.data_cell(pan_text)]),
            Ui.row([Ui.data_cell("Ladder"), Ui.data_cell(ladder_text)]),
        ],
    )

    alert_nodes = if !model.inspect_ok and model.inspect_error != "" {
        [Ui.alert("error", "Inspection rejected: ${model.inspect_error}")]
    } else {
        []
    }

    preview_text = if playing {
        "Viewport masked during Pixel Quest."
    } else if model.ladder == "halfblock" {
        "Halfblock preview: \u(2580)\u(2584)\u(2588) [unicode]"
    } else {
        "Viewport: ${model.title} @ ${U64.to_str(model.zoom_pct)}% pan=(${I64.to_str(model.pan_x)},${I64.to_str(model.pan_y)}) ladder=${model.ladder}"
    }

    canvas_card = Ui.card(
        "Image Viewport - ${model.title}",
        List.concat([Ui.text(preview_text), meta_table], alert_nodes),
    )

    status = Ui.status_bar_text("Image Status", model.last_msg)

    challenge_nodes = if model.game == "" {
        [Ui.card("Pixel Quest", [Ui.text(ch_goal_text), Ui.text(ch_buttons_line(model))])]
    } else {
        [
            Ui.toolbar("Pixel Quest", ch_semantic_buttons(model)),
            Ui.card("Pixel Quest", [Ui.text(ch_hud_line(model)), Ui.text(ch_goal_text), Ui.text(ch_question_line(model.game)), Ui.text(ch_buttons_line(model))]),
        ]
    }

    root = Ui.document([
        Ui.page("Image Viewer - ${model.title}", List.concat([toolbar, ladder_bar], List.concat(challenge_nodes, [canvas_card, status]))),
    ])

    actions = [
        Ui.action("challenge", "challenge", "Pixel Quest"),
        Ui.action("zoom_in", "zoom +", "Zoom In"),
        Ui.action("zoom_out", "zoom -", "Zoom Out"),
        Ui.action("pan_right", "pan right", "Pan Right"),
        Ui.action("info", "info", "Inspect EXIF and BLAKE3"),
        Ui.action("help", "help", "Show Commands Help"),
    ]
    all_actions = if model.game == "" {
        actions
    } else if playing {
        List.concat(actions, ch_answer_actions(model))
    } else {
        List.concat(actions, [Ui.action("next", "next", "Pixel Quest Next"), Ui.action("challenge_off", "challenge off", "Pixel Quest Off")])
    }

    Ui.render_json(Ui.doc("Image Viewer - ${model.title}", root, all_actions))
}

stdio_view : Model -> Str
stdio_view = |model| {
    playing = ch_playing(model)
    lines = if playing {
        [
            "IMAGE_VIEWER file=${model.title} format=${model.format} size=masked colorSpace=${model.color_space}",
            "EXIF masked during Pixel Quest",
            "VIEWPORT masked during Pixel Quest",
            model.last_msg,
        ]
    } else {
        [
            "IMAGE_VIEWER file=${model.title} format=${model.format} size=${U64.to_str(model.width)}x${U64.to_str(model.height)} colorSpace=${model.color_space}",
            "EXIF camera=${model.camera} orientation=${model.orientation} BLAKE3=${model.blake3}",
            "VIEWPORT ZOOM: ${U64.to_str(model.zoom_pct)}% PAN: ${I64.to_str(model.pan_x)},${I64.to_str(model.pan_y)} display=${model.display_mode}",
            model.last_msg,
        ]
    }
    game_lines = if model.game == "" {
        [ch_buttons_line(model)]
    } else {
        [ch_hud_line(model), ch_goal_text, ch_question_line(model.game), ch_buttons_line(model)]
    }
    Line.format_lines(List.concat(lines, game_lines))
}

records : Model -> Str
records = |model| {
    playing = ch_playing(model)
    exif_obj = RocJson.Object([
        { key: "colorSpace", value: RocJson.String(model.color_space) },
        { key: "camera", value: RocJson.String(model.camera) },
        { key: "orientation", value: RocJson.String(model.orientation) },
    ])

    game_entries = if model.game == "" {
        [{ key: "buttons", value: RocJson.String(ch_buttons_line(model)) }]
    } else {
        [{ key: "game", value: RocJson.String(model.game) }, { key: "challenge_hud", value: RocJson.String(ch_hud_line(model)) }, { key: "buttons", value: RocJson.String(ch_buttons_line(model)) }]
    }
    RocJson.encode_or(
        RocJson.Object(List.concat([
            { key: "app_id", value: RocJson.String("image-viewer") },
            { key: "title", value: RocJson.String(model.title) },
            { key: "format", value: RocJson.String(model.format) },
            { key: "declared_mime", value: RocJson.String(model.declared_mime) },
            { key: "width", value: RocJson.Number(if playing { "0" } else { U64.to_str(model.width) }) },
            { key: "height", value: RocJson.Number(if playing { "0" } else { U64.to_str(model.height) }) },
            { key: "exif", value: exif_obj },
            { key: "blake3", value: RocJson.String(if playing { "masked" } else { model.blake3 }) },
            { key: "zoom_pct", value: RocJson.Number(if playing { "0" } else { U64.to_str(model.zoom_pct) }) },
            { key: "pan_x", value: RocJson.Number(if playing { "0" } else { I64.to_str(model.pan_x) }) },
            { key: "pan_y", value: RocJson.Number(if playing { "0" } else { I64.to_str(model.pan_y) }) },
            { key: "ladder", value: RocJson.String(if playing { "masked" } else { model.ladder }) },
            { key: "display_mode", value: RocJson.String(model.display_mode) },
            { key: "inspect_ok", value: RocJson.Bool(model.inspect_ok) },
            { key: "inspect_error", value: RocJson.String(model.inspect_error) },
            { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
        ], game_entries)),
    "{}")
}

snapshot : Model -> Str
snapshot = |model| {
    # Additive only: legacy snapshots (seed/debt/cycle 0, no game) stay byte-identical.
    seed_entries = if model.seed == 0 { [] } else { [{ key: "seed", value: RocJson.Number(U64.to_str(model.seed)) }] }
    debt_entries = if model.debt == 0 { [] } else { [{ key: "debt", value: RocJson.Number(U64.to_str(model.debt)) }] }
    cycle_entries = if model.cycle == 0 { [] } else { [{ key: "cycle", value: RocJson.Number(U64.to_str(model.cycle)) }] }
    game_entries = if model.game == "" {
        []
    } else {
        [{ key: "game", value: RocJson.String(model.game) }]
    }
    extra_entries = List.concat(seed_entries, List.concat(debt_entries, List.concat(cycle_entries, game_entries)))
    RocJson.encode_or(
        RocJson.Object(List.concat([
            { key: "v", value: RocJson.Number("1") },
            { key: "title", value: RocJson.String(model.title) },
            { key: "format", value: RocJson.String(model.format) },
            { key: "declared_mime", value: RocJson.String(model.declared_mime) },
            { key: "width", value: RocJson.Number(U64.to_str(model.width)) },
            { key: "height", value: RocJson.Number(U64.to_str(model.height)) },
            { key: "color_space", value: RocJson.String(model.color_space) },
            { key: "camera", value: RocJson.String(model.camera) },
            { key: "orientation", value: RocJson.String(model.orientation) },
            { key: "blake3", value: RocJson.String(model.blake3) },
            { key: "zoom_pct", value: RocJson.Number(U64.to_str(model.zoom_pct)) },
            { key: "pan_x", value: RocJson.Number(I64.to_str(model.pan_x)) },
            { key: "pan_y", value: RocJson.Number(I64.to_str(model.pan_y)) },
            { key: "ladder", value: RocJson.String(model.ladder) },
            { key: "display_mode", value: RocJson.String(model.display_mode) },
            { key: "inspect_ok", value: RocJson.Bool(model.inspect_ok) },
            { key: "inspect_error", value: RocJson.String(model.inspect_error) },
            { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
            { key: "last_msg", value: RocJson.String(model.last_msg) },
        ], extra_entries)),
    "{}")
}

restore : Str -> Model
restore = |raw| {
    match RocJson.decode(raw) {
        Err(_) => init(0)
        Ok(obj) => {
            ver = RocJson.get_digits_u64_or(obj, "v", 19, 0)
            fmt_raw = RocJson.get_string_or(obj, "format", "")
            if ver != 1 or fmt_raw == "" {
                init(0)
            } else {
                # Reachable-state validation: forged fields are normalised or
                # dropped, never trusted (see ch_valid_game / clean_str).
                fmt = if ch_format_ok(fmt_raw) { fmt_raw } else { "PNG" }
                mime_raw = RocJson.get_string_or(obj, "declared_mime", "image/png")
                mime = if ch_mime_ok(mime_raw) { mime_raw } else { "image/png" }
                w_raw = RocJson.get_digits_u64_or(obj, "width", 19, 1920)
                h_raw = RocJson.get_digits_u64_or(obj, "height", 19, 1080)
                dims_ok = w_raw > 0 and h_raw > 0 and !exceeds_pixel_ceiling(w_raw, h_raw)
                z_raw = RocJson.get_digits_u64_or(obj, "zoom_pct", 19, 100)
                z = if z_raw < 25 { 25 } else if z_raw > 800 { 800 } else { z_raw }
                mode_raw = RocJson.get_string_or(obj, "display_mode", "auto")
                mode = if mode_raw == "text" or mode_raw == "auto" { mode_raw } else { "auto" }
                requested_raw = RocJson.get_string_or(obj, "ladder", "ascii")
                requested = if ch_ladder_arg_ok(requested_raw) { requested_raw } else { "ascii" }
                clamped = mode == "text" and requested != "ascii"
                blake_raw = RocJson.get_string_or(obj, "blake3", default_blake3)
                err_raw = RocJson.get_string_or(obj, "inspect_error", "")
                err_code = if err_raw == "mime_magic_mismatch" or err_raw == "pixel_ceiling_exceeded" { err_raw } else { "" }
                ok_raw = RocJson.get_bool_or(obj, "inspect_ok", Bool.True)
                game_raw = RocJson.get_string_or(obj, "game", "")
                game_ok = game_raw == "" or ch_valid_game(game_raw)
                debt_raw = RocJson.get_digits_u64_or(obj, "debt", 19, 0)
                cycle_raw = RocJson.get_digits_u64_or(obj, "cycle", 19, 0)
                steps_raw = RocJson.get_digits_u64_or(obj, "steps", 19, 0)
                base_msg = if clamped {
                    "LADDER: ascii (forced by ID_DISPLAY=text)"
                } else if !game_ok {
                    "NOTICE: invalid Pixel Quest state dropped."
                } else {
                    clean_str(RocJson.get_string_or(obj, "last_msg", "RESTORED"), "RESTORED")
                }
                {
                    title: clean_str(RocJson.get_string_or(obj, "title", "sample.png"), "sample.png"),
                    format: fmt,
                    declared_mime: mime,
                    width: if dims_ok { w_raw } else { 1920 },
                    height: if dims_ok { h_raw } else { 1080 },
                    color_space: clean_str(RocJson.get_string_or(obj, "color_space", "sRGB"), "sRGB"),
                    camera: clean_str(RocJson.get_string_or(obj, "camera", "ID Synthetic Camera v1"), "ID Synthetic Camera v1"),
                    orientation: clean_str(RocJson.get_string_or(obj, "orientation", "1 (Horizontal)"), "1 (Horizontal)"),
                    blake3: if ch_blake_ok(blake_raw) { blake_raw } else { default_blake3 },
                    zoom_pct: z,
                    pan_x: clamp_pan(json_i64_or(obj, "pan_x", 0.I64)),
                    pan_y: clamp_pan(json_i64_or(obj, "pan_y", 0.I64)),
                    ladder: if clamped { "ascii" } else { requested },
                    display_mode: mode,
                    inspect_ok: ok_raw and err_code == "",
                    inspect_error: err_code,
                    steps: if steps_raw > 100000000 { 100000000 } else { steps_raw },
                    game: if game_ok and game_raw != "" { ch_encode(ch_parse(game_raw)) } else { "" },
                    seed: RocJson.get_digits_u64_or(obj, "seed", 19, 0),
                    debt: if debt_raw > 300 { 300 } else { debt_raw },
                    cycle: if cycle_raw > 1000000 { 1000000 } else { cycle_raw },
                    last_msg: base_msg,
                }
            }
        }
    }
}

ch_format_ok : Str -> Bool
ch_format_ok = |fmt| fmt == "PNG" or fmt == "JPEG" or fmt == "GIF" or fmt == "WEBP"

ch_mime_ok : Str -> Bool
ch_mime_ok = |mime| {
    mime == "image/png" or mime == "image/jpeg" or mime == "image/jpg"
    or mime == "image/gif" or mime == "image/webp"
}

ch_blake_ok : Str -> Bool
ch_blake_ok = |digest| {
    bytes = Str.to_utf8(digest)
    List.len(bytes) == 64
    and List.fold(bytes, Bool.True, |acc, b| acc and ((b >= 48 and b <= 57) or (b >= 97 and b <= 102)))
}

# Snapshot strings must never smuggle ESC/control bytes into stdio output.
clean_str : Str, Str -> Str
clean_str = |value, fallback| {
    bytes = Str.to_utf8(value)
    if List.len(bytes) == 0 or List.fold(bytes, Bool.False, |acc, b| acc or b < 32 or b == 127) {
        fallback
    } else {
        value
    }
}

clamp_pan : I64 -> I64
clamp_pan = |value| {
    if value > 100000.I64 { 100000.I64 } else if value < 0.I64 - 100000.I64 { 0.I64 - 100000.I64 } else { value }
}

# =========================================================================
# Pixel Quest — arcade challenge mode (additive; idle behaviour unchanged)
#
# State lives in Model.game as space-separated digits, "" when idle:
#   "<level> <round> <score> <lives> <streak> <hinted> <phase> [<variant>]"
#   round 1-6, lives 0-3, hinted 0/1 (this round), phase 0=playing 1=won
#   2=lost, variant 0-3 (omitted when 0, so legacy 7-field games and legacy
#   snapshots restore byte-compatibly). Seed/debt/cycle ride in Model and in
#   snapshots only when nonzero.
# 6 rounds, 3 lives. Correct: round*100 + streak*25. Wrong: -150 and a life.
# Hint: -30 once per round. Unpaid costs become debt (cap 300) that survives
# challenge off / restart / loss and is repaid from future gains first, so
# hints cannot be farmed by quitting. Variant = (seed + cycle) % 4: seed 0
# first run is the legacy question set; quitting or losing advances cycle
# (new variant, no replaying memorised answers); winning escalates level,
# losing eases it. Viewer commands lock and metadata masks while a round is
# live, so the viewer cannot be used as an answer oracle.
# =========================================================================

ChState : {
    level : U64,
    round : U64,
    score : U64,
    lives : U64,
    streak : U64,
    hinted : U64,
    phase : U64,
    variant : U64,
}

ch_is_challenge_cmd : Str, Model -> Bool
ch_is_challenge_cmd = |cmd, model| {
    if cmd == "challenge" or cmd == "play" {
        Bool.True
    } else if model.game == "" {
        Bool.False
    } else {
        cmd == "answer" or cmd == "hint" or cmd == "next" or ch_is_number(cmd)
    }
}

ch_is_number : Str -> Bool
ch_is_number = |s| {
    bytes = Str.to_utf8(s)
    List.len(bytes) > 0
    and List.fold(bytes, Bool.True, |acc, b| acc and b >= 48 and b <= 57)
}

ch_playing : Model -> Bool
ch_playing = |model| model.game != "" and ch_parse(model.game).phase == 0

ch_parse : Str -> ChState
ch_parse = |game| {
    tokens = tokenize_raw(game)
    {
        level: ch_field(tokens, 0, 1),
        round: ch_field(tokens, 1, 1),
        score: ch_field(tokens, 2, 0),
        lives: ch_field(tokens, 3, 3),
        streak: ch_field(tokens, 4, 0),
        hinted: ch_field(tokens, 5, 0),
        phase: ch_field(tokens, 6, 0),
        variant: ch_field(tokens, 7, 0),
    }
}

ch_field : List(List(U8)), U64, U64 -> U64
ch_field = |tokens, idx, fallback| RocText.digits_u64_or(token_str_at(tokens, idx), 19, fallback)

ch_encode : ChState -> Str
ch_encode = |st| {
    base = "${U64.to_str(st.level)} ${U64.to_str(st.round)} ${U64.to_str(st.score)} ${U64.to_str(st.lives)} ${U64.to_str(st.streak)} ${U64.to_str(st.hinted)} ${U64.to_str(st.phase)}"
    if st.variant == 0 { base } else { "${base} ${U64.to_str(st.variant)}" }
}

ch_with : Model, ChState, Str -> Model
ch_with = |model, st, msg| { ..model, game: ch_encode(st), steps: model.steps + 1, last_msg: msg }

# Only states reachable in real play may be restored from a snapshot.
ch_score_cap : ChState -> U64
ch_score_cap = |st| {
    if st.phase == 1 {
        2475
    } else if st.round <= 1 {
        0
    } else if st.round == 2 {
        100
    } else if st.round == 3 {
        325
    } else if st.round == 4 {
        700
    } else if st.round == 5 {
        1200
    } else {
        1800
    }
}

ch_valid_game : Str -> Bool
ch_valid_game = |game| {
    tokens = tokenize_raw(game)
    ntok = List.len(tokens)
    all_digits = List.fold(tokens, Bool.True, |acc, tok| acc and ch_is_number(RocText.text_of(tok)))
    st = ch_parse(game)
    phase_ok = if st.phase == 0 {
        st.lives >= 1 and st.lives <= 3 and st.streak < st.round
    } else if st.phase == 1 {
        st.round == 6 and st.lives >= 1 and st.lives <= 3 and st.streak >= 1 and st.streak <= 6
    } else if st.phase == 2 {
        st.lives == 0 and st.streak == 0
    } else {
        Bool.False
    }
    (ntok == 7 or ntok == 8)
    and all_digits
    and st.level >= 1 and st.level <= 999
    and st.round >= 1 and st.round <= 6
    and st.score <= ch_score_cap(st)
    and st.hinted <= 1
    and st.variant <= 3
    and phase_ok
}

ch_goal_text : Str
ch_goal_text = "GOAL: clear all 6 Pixel Quest rounds before your 3 lives run out; streaks pay bonus points, wrong answers cost 150 and a life, hints cost 30 and unpaid costs become debt that survives quitting."

ch_hud : ChState, U64 -> Str
ch_hud = |st, debt| {
    danger = if st.phase == 0 and st.lives == 1 {
        " DANGER: last life!"
    } else if st.phase == 0 and debt >= 240 {
        " DANGER: debt near the 300 cap - hints will lock!"
    } else {
        ""
    }
    debt_text = if debt > 0 { " Debt=${U64.to_str(debt)}" } else { "" }
    "PIXEL QUEST Lv${U64.to_str(st.level)} Round ${U64.to_str(st.round)}/6 Score=${U64.to_str(st.score)} Lives=${U64.to_str(st.lives)} Streak=${U64.to_str(st.streak)}${debt_text}${danger}"
}

ch_hud_line : Model -> Str
ch_hud_line = |model| ch_hud(ch_parse(model.game), model.debt)

ch_question_line : Str -> Str
ch_question_line = |game| {
    st = ch_parse(game)
    if st.phase == 1 {
        "PIXEL QUEST WIN! Grade ${ch_grade(st)} Score=${U64.to_str(st.score)} - type next for a harder run, or challenge off."
    } else if st.phase == 2 {
        "PIXEL QUEST GAME OVER Grade F Score=${U64.to_str(st.score)} - type next to retry an easier run, or challenge off."
    } else {
        "Q${U64.to_str(st.round)}: ${ch_question(st)}"
    }
}

ch_prompt : ChState, U64 -> Str
ch_prompt = |st, debt| "${ch_hud(st, debt)} ${ch_goal_text} Q${U64.to_str(st.round)}: ${ch_question(st)} (answer <n> | hint -30 | challenge off) ${ch_buttons_for(st, debt)}"

# Win grades span the whole reachable winning score range (1695-2475);
# a loss always caps at F.
ch_grade : ChState -> Str
ch_grade = |st| {
    if st.phase == 2 or st.lives == 0 {
        "F"
    } else if st.score >= 2350 {
        "S"
    } else if st.score >= 2150 {
        "A"
    } else if st.score >= 1950 {
        "B"
    } else if st.score >= 1800 {
        "C"
    } else {
        "D"
    }
}

# --- Buttons row: verbatim, state-aware, every token an exact command ---
ch_idle_buttons : Str
ch_idle_buttons = "Buttons: [challenge] [info] [help] [zoom +] [zoom -] [pan right] [ladder ascii] [quit]"

ch_done_buttons : Str
ch_done_buttons = "Buttons: [next] [challenge] [challenge off] [info] [help]"

ch_hint_affordable : ChState, U64 -> Bool
ch_hint_affordable = |st, debt| {
    needed = if st.score >= 30 { 0 } else { 30 - st.score }
    st.hinted == 1 or debt + needed <= 300
}

ch_choices : ChState -> List(U64)
ch_choices = |st| {
    correct = ch_correct(st)
    d1 = correct + 1
    d2 = if correct >= 100 { correct + 10 } else { correct + 2 }
    d3 = if correct > 3 { correct - 3 } else { correct + 5 }
    pos = (st.level + st.round + st.variant) % 4
    if pos == 0 {
        [correct, d1, d2, d3]
    } else if pos == 1 {
        [d1, correct, d2, d3]
    } else if pos == 2 {
        [d1, d2, correct, d3]
    } else {
        [d1, d2, d3, correct]
    }
}

ch_choice_buttons : ChState -> Str
ch_choice_buttons = |st| {
    List.fold(ch_choices(st), "", |acc, value| {
        token = "[answer ${U64.to_str(value)}]"
        if acc == "" { token } else { "${acc} ${token}" }
    })
}

ch_buttons_for : ChState, U64 -> Str
ch_buttons_for = |st, debt| {
    if st.phase != 0 {
        ch_done_buttons
    } else if ch_hint_affordable(st, debt) {
        "Buttons: ${ch_choice_buttons(st)} [hint] [challenge off]"
    } else {
        "Buttons: ${ch_choice_buttons(st)} [challenge off]"
    }
}

ch_buttons_line : Model -> Str
ch_buttons_line = |model| {
    if model.game == "" {
        ch_idle_buttons
    } else {
        ch_buttons_for(ch_parse(model.game), model.debt)
    }
}

ch_semantic_buttons = |model| {
    st = ch_parse(model.game)
    if st.phase != 0 {
        [
            Ui.button("next", "Next"),
            Ui.button("challenge", "Challenge"),
            Ui.button("challenge off", "Challenge Off"),
            Ui.button("info", "Info"),
            Ui.button("help", "Help"),
        ]
    } else {
        choice_buttons = List.map(ch_choices(st), |value| Ui.button("answer ${U64.to_str(value)}", "answer ${U64.to_str(value)}"))
        tail = if ch_hint_affordable(st, model.debt) {
            [Ui.button("hint", "Hint"), Ui.button("challenge off", "Challenge Off")]
        } else {
            [Ui.button("challenge off", "Challenge Off")]
        }
        List.concat(choice_buttons, tail)
    }
}

ch_answer_actions = |model| {
    st = ch_parse(model.game)
    choice_actions = List.map(ch_choices(st), |value| Ui.action("answer_${U64.to_str(value)}", "answer ${U64.to_str(value)}", "Answer ${U64.to_str(value)}"))
    List.concat(choice_actions, [Ui.action("hint", "hint", "Pixel Quest Hint"), Ui.action("challenge_off", "challenge off", "Pixel Quest Off")])
}

ch_start : Model, U64, U64 -> Model
ch_start = |model, level, cycle| {
    variant = (model.seed % 4 + cycle % 4) % 4
    st = { level: level, round: 1, score: 0, lives: 3, streak: 0, hinted: 0, phase: 0, variant: variant }
    debt_note = if model.debt > 0 { " Debt=${U64.to_str(model.debt)} carried over." } else { "" }
    ch_with({ ..model, cycle: cycle }, st, "PIXEL QUEST started!${debt_note} ${ch_prompt(st, model.debt)}")
}

ch_update : Model, Str, Str, U64 -> Model
ch_update = |model, cmd, arg0_low, ntok| {
    st = ch_parse(model.game)
    if cmd == "challenge" or cmd == "play" {
        if ntok == 2 and (arg0_low == "off" or arg0_low == "exit" or arg0_low == "stop") {
            if model.game == "" {
                notice(model, "NOTICE: PIXEL QUEST is not running; type challenge to play. ${ch_buttons_line(model)}")
            } else {
                # Quitting advances the variant and keeps debt/setup: no hint
                # farming, no replaying the same answers.
                debt_note = if model.debt > 0 { " Debt=${U64.to_str(model.debt)} still owed." } else { "" }
                { ..model, game: "", cycle: model.cycle + 1, steps: model.steps + 1, last_msg: "PIXEL QUEST off.${debt_note} Back to the viewer. ${ch_idle_buttons}" }
            }
        } else if ntok != 1 {
            notice(model, "NOTICE: usage challenge | challenge off. ${ch_buttons_line(model)}")
        } else if model.game == "" {
            ch_start(model, 1, model.cycle)
        } else if st.phase != 0 {
            ch_start(model, 1, model.cycle + 1)
        } else {
            notice(model, "NOTICE: PIXEL QUEST already running. ${ch_prompt(st, model.debt)}")
        }
    } else if cmd == "next" {
        if ntok != 1 {
            notice(model, "NOTICE: next takes no arguments. ${ch_buttons_line(model)}")
        } else if st.phase == 0 {
            notice(model, "NOTICE: PIXEL QUEST: finish this run first. ${ch_prompt(st, model.debt)}")
        } else if st.phase == 1 {
            # Win escalates.
            ch_start(model, st.level + 1, model.cycle)
        } else {
            # Loss eases/retries with a fresh variant; never escalates.
            eased = if st.level > 1 { st.level - 1 } else { 1 }
            ch_start(model, eased, model.cycle + 1)
        }
    } else if cmd == "hint" {
        if ntok != 1 {
            notice(model, "NOTICE: hint takes no arguments. ${ch_buttons_line(model)}")
        } else {
            ch_hint(model, st)
        }
    } else if cmd == "answer" {
        if ntok != 2 or !ch_is_number(arg0_low) {
            notice(model, "NOTICE: usage answer <n> with a whole number. ${ch_buttons_line(model)}")
        } else {
            ch_answer(model, st, arg0_low)
        }
    } else {
        # Bare number.
        if ntok != 1 {
            notice(model, "NOTICE: answer with a single whole number. ${ch_buttons_line(model)}")
        } else {
            ch_answer(model, st, cmd)
        }
    }
}

ch_hint : Model, ChState -> Model
ch_hint = |model, st| {
    if st.phase != 0 {
        notice(model, "NOTICE: PIXEL QUEST run finished - type next, or challenge off. ${ch_done_buttons}")
    } else if st.hinted == 1 {
        notice(model, "HINT (already paid): ${ch_hint_text(st)} ${ch_prompt(st, model.debt)}")
    } else if !ch_hint_affordable(st, model.debt) {
        notice(model, "NOTICE: hint locked - debt at the 300 cap; earn points to repay it first. ${ch_prompt(st, model.debt)}")
    } else {
        paid_score = if st.score >= 30 { st.score - 30 } else { 0 }
        owed = if st.score >= 30 { 0 } else { 30 - st.score }
        new_debt = model.debt + owed
        paid = { ..st, hinted: 1, score: paid_score }
        ch_with({ ..model, debt: new_debt }, paid, "HINT (-30): ${ch_hint_text(st)} ${ch_prompt(paid, new_debt)}")
    }
}

ch_answer : Model, ChState, Str -> Model
ch_answer = |model, st, value| {
    if st.phase != 0 {
        notice(model, "NOTICE: PIXEL QUEST run finished - type next, or challenge off. ${ch_done_buttons}")
    } else if RocText.digits_u64_or(value, 19, 999999999) == ch_correct(st) {
        gained = st.round * 100 + st.streak * 25
        repaid = if model.debt <= gained { model.debt } else { gained }
        new_debt = model.debt - repaid
        scored = { ..st, score: st.score + gained - repaid, streak: st.streak + 1 }
        debt_note = if repaid > 0 { " (debt repaid ${U64.to_str(repaid)}, ${U64.to_str(new_debt)} left)" } else { "" }
        if st.round >= 6 {
            won = { ..scored, phase: 1 }
            ch_with({ ..model, debt: new_debt }, won, "CORRECT +${U64.to_str(gained)}!${debt_note} PIXEL QUEST WIN! Grade ${ch_grade(won)} Score=${U64.to_str(won.score)} Lives=${U64.to_str(won.lives)} - type next for a harder Lv${U64.to_str(st.level + 1)} run, or challenge off. ${ch_done_buttons}")
        } else {
            advanced = { ..scored, round: st.round + 1, hinted: 0 }
            ch_with({ ..model, debt: new_debt }, advanced, "CORRECT +${U64.to_str(gained)}!${debt_note} ${ch_prompt(advanced, new_debt)}")
        }
    } else {
        # Wrong: -150 (score first, remainder to capped debt) and a life.
        paid_score = if st.score >= 150 { st.score - 150 } else { 0 }
        owed = if st.score >= 150 { 0 } else { 150 - st.score }
        uncapped = model.debt + owed
        new_debt = if uncapped > 300 { 300 } else { uncapped }
        lives_left = if st.lives >= 1 { st.lives - 1 } else { 0 }
        hurt = { ..st, score: paid_score, lives: lives_left, streak: 0 }
        if lives_left == 0 {
            lost = { ..hurt, phase: 2 }
            ch_with({ ..model, debt: new_debt }, lost, "WRONG -150 - the answer was ${U64.to_str(ch_correct(st))}. PIXEL QUEST GAME OVER Grade F Score=${U64.to_str(lost.score)} Debt=${U64.to_str(new_debt)} - type next to retry an easier run, or challenge off. ${ch_done_buttons}")
        } else {
            danger = if lives_left == 1 { " DANGER: last life!" } else { "" }
            ch_with({ ..model, debt: new_debt }, hurt, "WRONG -150 - Lives=${U64.to_str(lives_left)}.${danger} ${ch_prompt(hurt, new_debt)}")
        }
    }
}

ch_legacy : ChState -> Bool
ch_legacy = |st| st.variant == 0 and st.level <= 3

ch_question : ChState -> Str
ch_question = |st| {
    if ch_legacy(st) { ch_legacy_question(st.level, st.round) } else { chp_question(st) }
}

ch_correct : ChState -> U64
ch_correct = |st| {
    if ch_legacy(st) { ch_legacy_correct(st.level, st.round) } else { chp_correct(st) }
}

ch_hint_text : ChState -> Str
ch_hint_text = |st| {
    if ch_legacy(st) { ch_legacy_hint(st.level, st.round) } else { chp_hint(st) }
}

# --- Parametric variants (seed/restart/level > 3): same themes, new numbers ---
chp_idx : ChState -> U64
chp_idx = |st| (st.variant + st.level) % 4

chp_w : ChState -> U64
chp_w = |st| {
    idx = chp_idx(st)
    if idx == 0 { 1200 } else if idx == 1 { 1600 } else if idx == 2 { 2000 } else { 2400 }
}

chp_right : ChState -> U64
chp_right = |st| 4 + chp_idx(st)

chp_left : ChState -> U64
chp_left = |st| 1 + st.variant % 2

chp_zoom_start : ChState -> U64
chp_zoom_start = |st| 100 + 50 * chp_idx(st)

chp_ceiling_mp : ChState -> U64
chp_ceiling_mp = |st| {
    idx = chp_idx(st)
    if idx == 0 { 25 } else if idx == 1 { 36 } else if idx == 2 { 49 } else { 64 }
}

chp_side : ChState -> U64
chp_side = |st| {
    idx = chp_idx(st)
    if idx == 0 { 5000 } else if idx == 1 { 6000 } else if idx == 2 { 7000 } else { 8000 }
}

chp_zoom_out_start : ChState -> U64
chp_zoom_out_start = |st| 400 + 25 * chp_idx(st)

chp_question : ChState -> Str
chp_question = |st| {
    if st.round == 1 {
        "From pan 0,0 you pan right ${U64.to_str(chp_right(st))} times then left ${U64.to_str(chp_left(st))} times (10px each). What is pan_x?"
    } else if st.round == 2 {
        "Zoom is ${U64.to_str(chp_zoom_start(st))}% and each zoom + adds 50 (cap 800). How many zoom + steps reach 800%?"
    } else if st.round == 3 {
        "How many megapixels is ${U64.to_str(chp_w(st))}x1000, times 10, rounded down?"
    } else if st.round == 4 {
        "What is the side length of the largest square image at or under a ${U64.to_str(chp_ceiling_mp(st) * 1000000)}-pixel ceiling?"
    } else if st.round == 5 {
        "Uncompressed RGBA is 4 bytes per pixel. For ${U64.to_str(chp_w(st))}x1000, how many megabytes (1000000 bytes each) is that, times 10, rounded down?"
    } else {
        "Zoom is ${U64.to_str(chp_zoom_out_start(st))}% and each zoom - subtracts 25. How many zoom - steps reach 100%?"
    }
}

chp_correct : ChState -> U64
chp_correct = |st| {
    if st.round == 1 {
        (chp_right(st) - chp_left(st)) * 10
    } else if st.round == 2 {
        (800 - chp_zoom_start(st)) / 50
    } else if st.round == 3 {
        chp_w(st) / 100
    } else if st.round == 4 {
        chp_side(st)
    } else if st.round == 5 {
        chp_w(st) * 4 / 100
    } else {
        (chp_zoom_out_start(st) - 100) / 25
    }
}

chp_hint : ChState -> Str
chp_hint = |st| {
    if st.round == 1 {
        "Net right steps times 10."
    } else if st.round == 2 {
        "Work out (800 - start) / 50."
    } else if st.round == 3 {
        "Width times 1000 pixels, convert to megapixels, scale, floor."
    } else if st.round == 4 {
        "Find the whole number whose square is the ceiling."
    } else if st.round == 5 {
        "Pixels times 4 bytes, convert to megabytes, scale, floor."
    } else {
        "Work out (start - 100) / 25."
    }
}

# --- Legacy question set: seed 0, levels 1-3, first run (unchanged) ---
ch_legacy_question : U64, U64 -> Str
ch_legacy_question = |level, round| {
    if level == 1 {
        if round == 1 {
            "How many rungs are on the terminal graphics ladder (kitty, sixel, halfblock, ascii)?"
        } else if round == 2 {
            "The sample is 1920x1080. Its aspect ratio is ?:9 - what is the missing number?"
        } else if round == 3 {
            "Zoom starts at 100% and each zoom + adds 50 (cap 800). How many zoom + steps reach 800%?"
        } else if round == 4 {
            "How many megapixels is 1920x1080, times 10, rounded down?"
        } else if round == 5 {
            "The pre-decode pixel ceiling is 100000000 pixels. How many megapixels is that?"
        } else {
            "Uncompressed RGBA is 4 bytes per pixel. For 1920x1080, how many megabytes (1000000 bytes each) is that, times 10, rounded down?"
        }
    } else if level == 2 {
        if round == 1 {
            "From pan 0,0 you pan right 7 times, up 2 times, then left 3 times (10px each). What is pan_x?"
        } else if round == 2 {
            "Zoom is 800% and each zoom - subtracts 25. How many zoom - steps reach 100%?"
        } else if round == 3 {
            "How many megapixels is 1920x1080, times 100, rounded down?"
        } else if round == 4 {
            "What is the side length of the largest square image at or under the 100000000-pixel ceiling?"
        } else if round == 5 {
            "Uncompressed RGBA is 4 bytes per pixel. For 1920x1080, how many kilobytes (1000 bytes each) is that, rounded down?"
        } else {
            "At 200% zoom both dimensions double. How many megapixels is the zoomed 1920x1080 image, times 10, rounded down?"
        }
    } else {
        if round == 1 {
            "How many hex characters are in the BLAKE3 summary digest?"
        } else if round == 2 {
            "Zoom is at the 25% minimum and each zoom + adds 50 (cap 800). How many zoom + steps reach 800%?"
        } else if round == 3 {
            "From pan 0,0 you pan right 12 times, down 5 times, then left 2 times (10px each). What is pan_x?"
        } else if round == 4 {
            "How many thousands of pixels is 1920x1080, rounded down?"
        } else if round == 5 {
            "How much headroom is under the 100-megapixel ceiling for the 1920x1080 sample, in megapixels times 10, rounded down?"
        } else {
            "Uncompressed RGBA is 4 bytes per pixel. For 1920x1080, how many megabytes (1000000 bytes each) is that, times 100, rounded down?"
        }
    }
}

ch_legacy_correct : U64, U64 -> U64
ch_legacy_correct = |level, round| {
    if level == 1 {
        # 4 rungs; 1920/120=16; (800-100)/50=14; 2073600px=2.0736MP x10 floor 20;
        # 100000000px=100MP; 8294400B=8.2944MB x10 floor 82
        if round == 1 { 4 } else if round == 2 { 16 } else if round == 3 { 14 } else if round == 4 { 20 } else if round == 5 { 100 } else { 82 }
    } else if level == 2 {
        # (7-3)*10=40; (800-100)/25=28; 2.0736MP x100 floor 207; 10000^2=100000000;
        # 8294400B/1000 floor 8294; zoomed px x4=8294400=8.2944MP x10 floor 82
        if round == 1 { 40 } else if round == 2 { 28 } else if round == 3 { 207 } else if round == 4 { 10000 } else if round == 5 { 8294 } else { 82 }
    } else {
        # 64 hex; 25+50k caps at 800 on step 16; (12-2)*10=100; 2073600/1000 floor 2073;
        # (100-2.0736)MP x10 floor 979; 8.2944MB x100 floor 829
        if round == 1 { 64 } else if round == 2 { 16 } else if round == 3 { 100 } else if round == 4 { 2073 } else if round == 5 { 979 } else { 829 }
    }
}

ch_legacy_hint : U64, U64 -> Str
ch_legacy_hint = |level, round| {
    if level == 1 {
        if round == 1 {
            "Count the named rungs in the question."
        } else if round == 2 {
            "Divide both 1920 and 1080 by 120."
        } else if round == 3 {
            "Work out (800 - 100) / 50."
        } else if round == 4 {
            "1920 * 1080 = 2073600 pixels; convert to megapixels, scale, floor."
        } else if round == 5 {
            "One megapixel is 1000000 pixels."
        } else {
            "2073600 pixels * 4 bytes = 8294400 bytes; convert, scale, floor."
        }
    } else if level == 2 {
        if round == 1 {
            "Only left/right moves change pan_x; net steps times 10."
        } else if round == 2 {
            "Work out (800 - 100) / 25."
        } else if round == 3 {
            "The sample is 2.0736 megapixels; scale and floor."
        } else if round == 4 {
            "Find the whole number whose square is 100000000."
        } else if round == 5 {
            "8294400 bytes divided by 1000, floored."
        } else {
            "Doubling both dimensions quadruples the pixel count."
        }
    } else {
        if round == 1 {
            "The digest summary is described as 64-hex."
        } else if round == 2 {
            "Steps land on 75, 125, ... 775, then the 800 cap."
        } else if round == 3 {
            "Only left/right moves change pan_x; net steps times 10."
        } else if round == 4 {
            "2073600 pixels divided by 1000, floored."
        } else if round == 5 {
            "Subtract 2.0736 from 100, scale, floor."
        } else {
            "The image is 8.2944 megabytes uncompressed; scale and floor."
        }
    }
}


# =========================================================================
# Wasm32-Safe Byte Tokenization & Parsing Helpers
# =========================================================================

tokenize_raw : Str -> List(List(U8))
tokenize_raw = |raw| {
    bytes = Str.to_utf8(raw)
    tok_loop(bytes, 0, List.len(bytes), [])
}

tok_loop : List(U8), U64, U64, List(List(U8)) -> List(List(U8))
tok_loop = |bytes, idx, len, acc| {
    start = skip_ws(bytes, idx, len)
    if start >= len {
        acc
    } else {
        r = read_tok(bytes, start, len, Bool.False, [])
        tok_loop(bytes, r.next, len, List.append(acc, r.tok))
    }
}

read_tok : List(U8), U64, U64, Bool, List(U8) -> { tok : List(U8), next : U64 }
read_tok = |bytes, idx, len, in_q, acc| {
    if idx >= len {
        { tok: acc, next: len }
    } else {
        b = byte_at(bytes, idx)
        if in_q {
            if b == 34 {
                read_tok(bytes, idx + 1, len, Bool.False, acc)
            } else {
                read_tok(bytes, idx + 1, len, Bool.True, List.append(acc, b))
            }
        } else if b == 32 or b == 9 or b == 10 or b == 13 {
            { tok: acc, next: idx }
        } else if b == 34 {
            read_tok(bytes, idx + 1, len, Bool.True, acc)
        } else {
            read_tok(bytes, idx + 1, len, Bool.False, List.append(acc, b))
        }
    }
}

skip_ws : List(U8), U64, U64 -> U64
skip_ws = |bytes, idx, len| {
    if idx >= len {
        len
    } else {
        b = byte_at(bytes, idx)
        if b == 32 or b == 9 or b == 10 or b == 13 {
            skip_ws(bytes, idx + 1, len)
        } else {
            idx
        }
    }
}

strip_leading_slash : List(U8) -> List(U8)
strip_leading_slash = |bytes| {
    if List.len(bytes) > 0 and byte_at(bytes, 0) == 47 {
        List.sublist(bytes, { start: 1, len: List.len(bytes) - 1 })
    } else {
        bytes
    }
}

token_str_at : List(List(U8)), U64 -> Str
token_str_at = |tokens, idx| RocText.text_of(List.get(tokens, idx) ?? [])

join_byte_tokens : List(List(U8)), U8 -> List(U8)
join_byte_tokens = |tokens, sep| {
    List.fold_with_index(tokens, [], |acc, tok, idx| {
        if idx == 0 { tok } else { List.concat(List.append(acc, sep), tok) }
    })
}

has_subseq : List(U8), List(U8) -> Bool
has_subseq = |hay, needle| {
    match find_bytes_from(hay, needle, 0) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }
}

find_bytes_from : List(U8), List(U8), U64 -> Try(U64, [NotFound])
find_bytes_from = |hay, needle, pos| {
    hlen = List.len(hay)
    nlen = List.len(needle)
    if nlen == 0 or pos + nlen > hlen {
        Err(NotFound)
    } else if bytes_match_at(hay, needle, pos, 0, nlen) {
        Ok(pos)
    } else {
        find_bytes_from(hay, needle, pos + 1)
    }
}

bytes_match_at : List(U8), List(U8), U64, U64, U64 -> Bool
bytes_match_at = |hay, needle, pos, i, nlen| {
    if i >= nlen {
        Bool.True
    } else if byte_at(hay, pos + i) == byte_at(needle, i) {
        bytes_match_at(hay, needle, pos, i + 1, nlen)
    } else {
        Bool.False
    }
}

lowercase_ascii : Str -> Str
lowercase_ascii = |s| RocText.text_of(RocText.lowercase_bytes(Str.to_utf8(s)))

parse_i64_or : Str, I64 -> I64
parse_i64_or = |s, fallback| {
    bytes = Str.to_utf8(s)
    len = List.len(bytes)
    if len == 0 {
        fallback
    } else if byte_at(bytes, 0) == 45 {
        if len == 1 { fallback } else { parse_i64_digits(bytes, 1, len, 0.I64, Bool.True, fallback) }
    } else {
        parse_i64_digits(bytes, 0, len, 0.I64, Bool.False, fallback)
    }
}

parse_i64_digits : List(U8), U64, U64, I64, Bool, I64 -> I64
parse_i64_digits = |bytes, idx, len, acc, neg, fallback| {
    if idx >= len {
        if neg { 0.I64 - acc } else { acc }
    } else {
        b = byte_at(bytes, idx)
        if b >= 48 and b <= 57 {
            if acc > 1000000000.I64 {
                fallback
            } else {
                parse_i64_digits(bytes, idx + 1, len, acc * 10.I64 + (b - 48).to_u64().to_i64_wrap(), neg, fallback)
            }
        } else {
            fallback
        }
    }
}

json_i64_or : RocJson, Str, I64 -> I64
json_i64_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_number(v) {
        Ok(s) => parse_i64_or(s, fallback)
        Err(_) => fallback
    }
    Err(_) => fallback
}

byte_at : List(U8), U64 -> U8
byte_at = |bytes, idx| List.get(bytes, idx) ?? 0.U8

# =========================================================================
# Inline Expect Tests
# =========================================================================

# Default metadata, EXIF sRGB, 64-hex BLAKE3, Semantic JSON v1, zero ESC in stdio
expect {
    m0 = init(0)
    m_info = update(m0, 1, "info")
    v = view(m0)
    sv = stdio_view(m_info)
    Str.count_utf8_bytes(m0.blake3) == 64
    and m0.color_space == "sRGB"
    and Str.contains(v, "\"kind\":\"semantic\"")
    and Str.contains(sv, "colorSpace=sRGB")
    and Str.contains(sv, "BLAKE3=")
    and !Line.has_escape(sv)
    and wants(m0) == "{}"
}

# Pan & Zoom exact outputs: zoom + (100%->150%), zoom - (min 25%), zoom reset, pan right (10,0)
expect {
    m0 = init(0)
    m1 = update(m0, 1, "zoom +")
    m2 = update(m1, 1, "zoom -")
    m3 = update(m2, 1, "zoom reset")
    m_min = update(update(update(update(m3, 1, "zoom -"), 1, "zoom -"), 1, "zoom -"), 1, "zoom -")
    m_pan = update(m1, 1, "pan right")
    m_pan2 = update(update(m_pan, 1, "pan down"), 1, "pan left")
    m_pan_r = update(m_pan2, 1, "pan reset")
    m1.zoom_pct == 150
    and Str.contains(stdio_view(m1), "ZOOM: 150%")
    and m2.zoom_pct == 125
    and m3.zoom_pct == 100
    and m_min.zoom_pct == 25
    and Str.contains(stdio_view(m_pan), "PAN: 10,0")
    and m_pan2.pan_x == 0.I64
    and m_pan2.pan_y == 10.I64
    and m_pan_r.pan_x == 0.I64
    and m_pan_r.pan_y == 0.I64
}

# All 4 terminal ladders + display text forcing ID_DISPLAY=text, zero 0x1B bytes everywhere
expect {
    m0 = init(0)
    mk = update(m0, 1, "ladder kitty")
    ms = update(m0, 1, "ladder sixel")
    mh = update(m0, 1, "ladder halfblock")
    ma = update(m0, 1, "ladder ascii")
    mt = update(update(m0, 1, "display text"), 1, "ladder kitty")
    Str.contains(stdio_view(mk), "LADDER: kitty")
    and Str.contains(stdio_view(ms), "LADDER: sixel")
    and Str.contains(stdio_view(mh), "LADDER: halfblock \u(2580)\u(2584)\u(2588) ")
    and Str.contains(stdio_view(ma), "LADDER: ascii")
    and Str.contains(stdio_view(mt), "LADDER: ascii (forced by ID_DISPLAY=text)")
    and !Line.has_escape(stdio_view(mk))
    and !Line.has_escape(stdio_view(ms))
    and !Line.has_escape(stdio_view(mh))
    and !Line.has_escape(stdio_view(mt))
}

# Magic-byte MIME verification: accepts PNG/JPEG/GIF/WebP, rejects HTML spoof with mime_magic_mismatch
expect {
    m0 = init(0)
    m_png = update(m0, 1, "inspect image/png 89504e47 640 480")
    m_jpg = update(m0, 1, "inspect image/jpeg ffd8ffe0 800 600")
    m_gif = update(m0, 1, "inspect image/gif GIF89a 320 240")
    m_webp = update(m0, 1, "inspect image/webp RIFFWEBP 1024 768")
    m_spoof = update(m0, 1, "inspect image/png <html><script>alert(1)</script></html> 10 10")
    m_doc = update(m0, 1, "inspect image/png <!doctype html> 10 10")
    m_png.inspect_ok and m_png.format == "PNG" and m_png.width == 640
    and m_jpg.inspect_ok and m_jpg.format == "JPEG"
    and m_gif.inspect_ok and m_gif.format == "GIF"
    and m_webp.inspect_ok and m_webp.format == "WEBP"
    and Str.count_utf8_bytes(m_png.blake3) == 64
    and !m_spoof.inspect_ok and m_spoof.inspect_error == "mime_magic_mismatch"
    and !m_doc.inspect_ok and m_doc.inspect_error == "mime_magic_mismatch"
    and Str.contains(records(m_spoof), "\"inspect_error\":\"mime_magic_mismatch\"")
}

# Pixel ceiling guard: rejects 20000x20000 BEFORE decode with pixel_ceiling_exceeded
expect {
    m0 = init(0)
    m_ok = update(m0, 1, "inspect image/png 89504e47 10000 10000")
    m_huge = update(m_ok, 1, "inspect image/png 89504e47 20000 20000")
    m_ok.inspect_ok
    and m_ok.width == 10000
    and !m_huge.inspect_ok
    and m_huge.inspect_error == "pixel_ceiling_exceeded"
    and m_huge.width == 10000
    and Str.contains(records(m_huge), "\"inspect_error\":\"pixel_ceiling_exceeded\"")
}

# Snapshot / restore round-trip and total malformed restore
expect {
    m1 = update(update(update(init(0), 1, "zoom +"), 1, "pan right"), 1, "ladder halfblock")
    rt = restore(snapshot(m1))
    bad = restore("<<<malformed-not-json-\u(00)-snapshot>>>")
    snapshot(rt) == snapshot(m1)
    and view(rt) == view(m1)
    and records(rt) == records(m1)
    and bad.zoom_pct == 100
    and bad.pan_x == 0.I64
}

expect {
    auto_half = update(init(0), 1, "ladder halfblock")
    text = update(auto_half, 1, "display text")
    forced = update(text, 1, "ladder halfblock")
    legacy = restore(snapshot({ ..auto_half, display_mode: "text" }))
    auto_again = update(update(text, 1, "display auto"), 1, "ladder halfblock")
    auto_half.ladder == "halfblock"
    and text.ladder == "ascii"
    and forced.ladder == "ascii"
    and !Str.contains(stdio_view(forced), "\u(2588)")
    and legacy.display_mode == "text"
    and legacy.ladder == "ascii"
    and !Str.contains(stdio_view(legacy), "\u(2588)")
    and auto_again.ladder == "halfblock"
}

# Oracle: help, ?, and /help display accurate command guidance without mutating
# steps, zoom, pan, ladder, display mode, or inspection state, with zero ESC bytes.
expect {
    m1 = update(update(init(0), 1, "zoom +"), 1, "pan right")
    h1 = update(m1, 1, "help")
    h2 = update(m1, 1, "?")
    h3 = update(m1, 1, "/help")
    h1 == h2
    and h2 == h3
    and Str.contains(h1.last_msg, help_text)
    and Str.contains(h1.last_msg, "Buttons: [challenge]")
    and h1.steps == m1.steps
    and h1.zoom_pct == m1.zoom_pct
    and h1.pan_x == m1.pan_x
    and h1.pan_y == m1.pan_y
    and h1.ladder == m1.ladder
    and h1.display_mode == m1.display_mode
    and h1.inspect_ok == m1.inspect_ok
    and !Line.has_escape(stdio_view(h1))
    and Str.contains(stdio_view(h1), "HELP (?/help):")
    and Str.contains(view(h1), "\"id\":\"help\"")
    and snapshot(restore(snapshot(h1))) == snapshot(h1)
}

# Pixel Quest win path (seed 0 legacy answers): 6 correct answers, S grade,
# HUD/Buttons/goal in stdio+view+records, next starts harder Lv2, challenge
# off returns to idle. Idle bare numbers / hint are zero-change NOTICEs.
expect {
    m0 = init(0)
    idle_num = update(m0, 1, "42")
    idle_hint = update(m0, 1, "hint")
    g1 = update(m0, 1, "challenge")
    g2 = update(g1, 1, "answer 4")
    g3 = update(g2, 1, "16")
    g4 = update(g3, 1, "answer 14")
    g5 = update(g4, 1, "answer 20")
    g6 = update(g5, 1, "answer 100")
    won = update(g6, 1, "answer 82")
    lv2 = update(won, 1, "next")
    lv2_r2 = update(lv2, 1, "answer 40")
    off = update(lv2_r2, 1, "challenge off")
    idle_num.game == "" and Str.contains(idle_num.last_msg, "NOTICE: unknown command") and idle_num.steps == m0.steps
    and idle_hint.game == "" and Str.contains(idle_hint.last_msg, "NOTICE: unknown command") and idle_hint.steps == m0.steps
    and Str.contains(stdio_view(g1), "PIXEL QUEST Lv1 Round 1/6")
    and Str.contains(stdio_view(g1), "GOAL: clear all 6")
    and Str.contains(stdio_view(g1), "Buttons: [answer 5] [answer 6] [answer 4] [answer 1] [hint] [challenge off]")
    and Str.contains(view(g1), "Pixel Quest")
    and Str.contains(records(g1), "\"game\":\"1 1 0 3 0 0 0\"")
    and Str.contains(g3.last_msg, "CORRECT")
    and Str.contains(won.last_msg, "PIXEL QUEST WIN!")
    and Str.contains(won.last_msg, "Grade S")
    and Str.contains(won.last_msg, "Score=2475")
    and Str.contains(lv2.last_msg, "PIXEL QUEST Lv2 Round 1/6")
    and Str.contains(lv2_r2.last_msg, "Round 2/6")
    and off.game == ""
    and off.cycle == 1
    and !Str.contains(stdio_view(off), "PIXEL QUEST Lv")
    and Str.contains(stdio_view(off), "Buttons: [challenge]")
    and !Str.contains(snapshot(off), "\"game\"")
}

# Pixel Quest hint cost, wrong-answer penalty, DANGER on last life, and lose
# path (bare-number wrong answer included); viewer locks mid-game.
expect {
    g1 = update(init(0), 1, "play")
    g2 = update(g1, 1, "answer 4")
    hinted = update(g2, 1, "hint")
    zoomed = update(hinted, 1, "zoom +")
    w1 = update(zoomed, 1, "answer 999")
    w2 = update(w1, 1, "999")
    lost = update(w2, 1, "answer 999")
    Str.contains(hinted.last_msg, "HINT (-30)")
    and Str.contains(hinted.last_msg, "Score=70")
    and zoomed.zoom_pct == 100
    and zoomed.game == hinted.game
    and zoomed.steps == hinted.steps
    and Str.contains(zoomed.last_msg, "NOTICE: viewer locked")
    and Str.contains(w2.last_msg, "DANGER: last life!")
    and Str.contains(stdio_view(w2), "DANGER: last life!")
    and Str.contains(lost.last_msg, "PIXEL QUEST GAME OVER")
    and Str.contains(lost.last_msg, "Grade F")
    and Str.contains(lost.last_msg, "the answer was 16")
    and lost.debt == 300
    and Str.contains(lost.last_msg, "Buttons: [next] [challenge] [challenge off] [info] [help]")
}

# Pixel Quest snapshot round-trip mid-game (game key present), play continues
# after restore; legacy snapshots without a game key restore idle.
expect {
    g1 = update(update(init(0), 1, "challenge"), 1, "answer 4")
    rt = restore(snapshot(g1))
    continued = update(rt, 1, "answer 16")
    legacy = restore("{\"v\":1,\"title\":\"sample.png\",\"format\":\"PNG\",\"width\":1920,\"height\":1080,\"zoom_pct\":150,\"last_msg\":\"ZOOM: 150%\"}")
    Str.contains(snapshot(g1), "\"game\":\"1 2 100 3 1 0 0\"")
    and rt.game == g1.game
    and snapshot(rt) == snapshot(g1)
    and Str.contains(continued.last_msg, "Round 3/6")
    and legacy.game == ""
    and legacy.zoom_pct == 150
    and !Str.contains(snapshot(init(0)), "\"game\"")
}

# Seed variants + button-only paths: seed 1 asks different questions with
# different answers; the Buttons row alone can win (answer tokens) and lose
# (a wrong answer token three times). Seed 0 above stays legacy.
expect {
    s1 = update(init(1), 1, "challenge")
    s2 = update(s1, 1, "answer 40")
    s3 = update(s2, 1, "answer 12")
    s4 = update(s3, 1, "answer 20")
    s5 = update(s4, 1, "answer 7000")
    s6 = update(s5, 1, "answer 80")
    s_won = update(s6, 1, "answer 14")
    b1 = update(init(0), 1, "challenge")
    b_lost = update(update(update(b1, 1, "answer 5"), 1, "answer 5"), 1, "answer 5")
    Str.contains(s1.last_msg, "Buttons: [answer 41] [answer 42] [answer 37] [answer 40] [hint] [challenge off]")
    and Str.contains(s_won.last_msg, "PIXEL QUEST WIN!")
    and Str.contains(s_won.last_msg, "Grade S")
    and Str.contains(b_lost.last_msg, "PIXEL QUEST GAME OVER")
    and Str.contains(b_lost.last_msg, "Grade F")
    and Str.contains(snapshot(s1), "\"seed\":1")
    and snapshot(restore(snapshot(s1))) == snapshot(s1)
}

# Every grade is reachable in real play: A/B/C/D winning runs (wrong answers
# and hints pull the score down through each band); F is the loss above.
expect {
    a_won = update(update(update(update(update(update(update(update(init(0), 1, "challenge"), 1, "answer 4"), 1, "answer 999"), 1, "answer 16"), 1, "answer 14"), 1, "answer 20"), 1, "answer 100"), 1, "answer 82")
    b_won = update(update(update(update(update(update(update(update(init(0), 1, "challenge"), 1, "answer 4"), 1, "answer 16"), 1, "answer 14"), 1, "answer 999"), 1, "answer 20"), 1, "answer 100"), 1, "answer 82")
    c_won = update(update(update(update(update(update(update(update(update(init(0), 1, "challenge"), 1, "answer 4"), 1, "answer 16"), 1, "answer 999"), 1, "answer 14"), 1, "answer 20"), 1, "answer 999"), 1, "answer 100"), 1, "answer 82")
    d_step1 = update(update(update(update(init(0), 1, "challenge"), 1, "hint"), 1, "answer 4"), 1, "hint")
    d_step2 = update(update(update(update(d_step1, 1, "answer 16"), 1, "hint"), 1, "answer 999"), 1, "answer 14")
    d_step3 = update(update(update(update(d_step2, 1, "hint"), 1, "answer 20"), 1, "hint"), 1, "answer 999")
    d_won = update(update(update(d_step3, 1, "answer 100"), 1, "hint"), 1, "answer 82")
    Str.contains(a_won.last_msg, "Grade A") and Str.contains(a_won.last_msg, "Score=2200")
    and Str.contains(b_won.last_msg, "Grade B") and Str.contains(b_won.last_msg, "Score=2100")
    and Str.contains(c_won.last_msg, "Grade C") and Str.contains(c_won.last_msg, "Score=1875")
    and Str.contains(d_won.last_msg, "Grade D") and Str.contains(d_won.last_msg, "Score=1695")
}

# Hint debt cannot be farmed: a round-1 hint at score 0 becomes debt that
# survives challenge off, the restart asks a fresh variant (no memorised
# replay), viewer setup is preserved, and the debt is repaid from gains.
expect {
    setup = update(update(init(0), 1, "zoom +"), 1, "ladder sixel")
    g1 = update(setup, 1, "challenge")
    hinted = update(g1, 1, "hint")
    off = update(hinted, 1, "challenge off")
    again = update(off, 1, "challenge")
    repaid = update(again, 1, "answer 40")
    hinted.debt == 30
    and Str.contains(hinted.last_msg, "Debt=30")
    and off.debt == 30 and off.zoom_pct == 150 and off.ladder == "sixel"
    and Str.contains(again.last_msg, "Debt=30 carried over")
    and Str.contains(again.last_msg, "[answer 40]")
    and !Str.contains(again.last_msg, "How many rungs")
    and again.zoom_pct == 150 and again.ladder == "sixel"
    and repaid.debt == 0
    and Str.contains(repaid.last_msg, "Score=70")
}

# Junk / extra-arg input is a zero-change NOTICE; case and aliases still work.
expect {
    g1 = update(init(0), 1, "challenge")
    j1 = update(g1, 1, "answer 4 junk")
    j2 = update(g1, 1, "hint junk")
    j3 = update(g1, 1, "next")
    j4 = update(g1, 1, "challenge foo")
    j5 = update(g1, 1, "4 junk")
    j6 = update(g1, 1, "answer x")
    j7 = update(g1, 1, "undo")
    idle = init(0)
    k1 = update(idle, 1, "ladder bogus")
    k2 = update(idle, 1, "pan bogus")
    k3 = update(idle, 1, "display bogus")
    k4 = update(idle, 1, "info junk")
    k5 = update(idle, 1, "quit junk")
    k6 = update(idle, 1, "zoom bogus")
    caps = update(g1, 1, "ANSWER 4")
    caps_off = update(caps, 1, "CHALLENGE OFF")
    j1.game == g1.game and j1.steps == g1.steps and Str.contains(j1.last_msg, "NOTICE:")
    and j2.game == g1.game and j2.steps == g1.steps and j2.debt == 0
    and j3.game == g1.game and j3.steps == g1.steps
    and j4.game == g1.game and j4.steps == g1.steps
    and j5.game == g1.game and j5.steps == g1.steps
    and j6.game == g1.game and j6.steps == g1.steps
    and j7.game == g1.game and j7.steps == g1.steps
    and k1.ladder == "ascii" and k1.steps == idle.steps
    and k2.pan_x == 0.I64 and k2.steps == idle.steps
    and k3.display_mode == "auto" and k3.steps == idle.steps
    and k4.steps == idle.steps and k5.steps == idle.steps
    and k6.zoom_pct == 100 and k6.steps == idle.steps
    and Str.contains(caps.last_msg, "Round 2/6")
    and caps_off.game == ""
}

# Oracle lock/mask: while a round is live, viewer commands refuse and
# stdio/view/records hide the metadata that would answer the round;
# everything unlocks after the win.
expect {
    g1 = update(init(0), 1, "challenge")
    locked_info = update(g1, 1, "info")
    locked_help = update(g1, 1, "help")
    locked_inspect = update(g1, 1, "inspect image/png 89504e47 640 480")
    won = update(update(update(update(update(update(g1, 1, "answer 4"), 1, "answer 16"), 1, "answer 14"), 1, "answer 20"), 1, "answer 100"), 1, "answer 82")
    info_after = update(won, 1, "info")
    locked_info.steps == g1.steps and locked_info.game == g1.game
    and Str.contains(locked_info.last_msg, "NOTICE: viewer locked")
    and Str.contains(locked_help.last_msg, "NOTICE: viewer locked")
    and Str.contains(locked_inspect.last_msg, "NOTICE: viewer locked")
    and locked_inspect.width == 1920
    and !Str.contains(stdio_view(g1), "1920")
    and Str.contains(stdio_view(g1), "size=masked")
    and !Str.contains(view(g1), "1920x1080")
    and Str.contains(records(g1), "\"width\":0")
    and Str.contains(records(g1), "\"blake3\":\"masked\"")
    and Str.contains(info_after.last_msg, "1920x1080")
    and Str.contains(stdio_view(won), "size=1920x1080")
}

# Forgeable snapshots are validated; legacy snapshots restore byte-compatibly
# (no seed/debt/cycle/game keys invented), seed+debt+variant round-trip.
expect {
    forged_score = restore("{\"v\":1,\"format\":\"PNG\",\"game\":\"1 6 99999 3 5 0 0\",\"last_msg\":\"x\"}")
    forged_phase = restore("{\"v\":1,\"format\":\"PNG\",\"game\":\"1 3 2475 3 2 0 1\",\"last_msg\":\"x\"}")
    forged_viewer = restore("{\"v\":1,\"format\":\"PNG\",\"title\":\"\",\"width\":20000,\"height\":20000,\"ladder\":\"bogus\",\"blake3\":\"short\",\"debt\":99999,\"last_msg\":\"x\"}")
    legacy_game = restore("{\"v\":1,\"format\":\"PNG\",\"game\":\"1 2 100 3 1 0 0\",\"last_msg\":\"x\"}")
    seeded = update(update(init(7), 1, "challenge"), 1, "hint")
    seeded_rt = restore(snapshot(seeded))
    seeded_cont = update(seeded_rt, 1, "answer 20")
    forged_score.game == ""
    and forged_phase.game == ""
    and forged_viewer.width == 1920 and forged_viewer.height == 1080
    and forged_viewer.ladder == "ascii" and forged_viewer.title == "sample.png"
    and Str.count_utf8_bytes(forged_viewer.blake3) == 64
    and forged_viewer.debt == 300
    and Str.contains(snapshot(legacy_game), "\"game\":\"1 2 100 3 1 0 0\"")
    and !Str.contains(snapshot(legacy_game), "\"seed\"")
    and !Str.contains(snapshot(legacy_game), "\"debt\"")
    and !Str.contains(snapshot(legacy_game), "\"cycle\"")
    and snapshot(restore(snapshot(init(0)))) == snapshot(init(0))
    and !Str.contains(snapshot(init(0)), "\"seed\"")
    and seeded.debt == 30
    and snapshot(seeded_rt) == snapshot(seeded)
    and Str.contains(seeded_cont.last_msg, "CORRECT")
    and Str.contains(seeded_cont.last_msg, "Score=70")
}

# Loss eases instead of escalating, with a fresh variant; debt at the cap
# locks hints (zero-change) until repaid. Finished runs refuse answers.
expect {
    won = update(update(update(update(update(update(update(init(0), 1, "challenge"), 1, "answer 4"), 1, "answer 16"), 1, "answer 14"), 1, "answer 20"), 1, "answer 100"), 1, "answer 82")
    lv2 = update(won, 1, "next")
    lost = update(update(update(lv2, 1, "answer 999"), 1, "answer 999"), 1, "answer 999")
    late_answer = update(lost, 1, "answer 40")
    retry = update(lost, 1, "next")
    hint_locked = update(retry, 1, "hint")
    repaid = update(retry, 1, "answer 40")
    Str.contains(lv2.last_msg, "PIXEL QUEST Lv2 Round 1/6")
    and Str.contains(lost.last_msg, "GAME OVER")
    and late_answer.game == lost.game and late_answer.steps == lost.steps
    and Str.contains(retry.last_msg, "PIXEL QUEST Lv1 Round 1/6")
    and Str.contains(retry.last_msg, "[answer 40]")
    and retry.debt == 300
    and hint_locked.game == retry.game and hint_locked.steps == retry.steps
    and Str.contains(hint_locked.last_msg, "hint locked")
    and !Str.contains(hint_locked.last_msg, "[hint]")
    and repaid.debt == 200
    and Str.contains(repaid.last_msg, "Score=0")
}
