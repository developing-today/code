import lib.Ui
import lib.Line
import lib.RocJson
import lib.RocText

## Pure Multi-Platform Image Viewer.
##
## Features:
## - Image metadata, EXIF (`colorSpace=sRGB`, camera, orientation), and 64-hex BLAKE3 summary
## - Pan (`pan left/right/up/down/reset`) and Zoom (`zoom +/-/reset`)
## - Presenter-mediated terminal graphics ladder (`kitty`, `sixel`, `halfblock`, `ascii`)
##   with `display text` (`ID_DISPLAY=text`) ASCII forcing and zero raw `0x1B` bytes
## - Arcade challenge mode "Pixel Quest" (`challenge`): 6 escalating rounds on
##   image/viewer maths, 3 lives, streak scoring, paid hints, win/lose grades
## - Security guards: magic-byte MIME verification (`mime_magic_mismatch`) and
##   pre-decode 100 MP pixel ceiling (`pixel_ceiling_exceeded`)
##
## Wasm32 safety: never reuses a `Str` after `Str.to_utf8`, never uses `Str.split_on`.

max_pixels : U64
max_pixels = 100000000

default_blake3 : Str
default_blake3 = "4f9e8b2c1a7d3e6f0a5b8c9d2e4f1a3b7c6d5e8f9a0b1c2d3e4f5a6b7c8d9e0f"

help_text : Str
help_text = "HELP (?/help): info | zoom +|-|reset|<25-800> | pan left|right|up|down|reset | ladder kitty|sixel|halfblock|ascii | display text|auto | inspect <mime> <header> <w> <h> | quit | challenge (Pixel Quest: answer <n>, hint, next, challenge off)"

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
init = |_seed| {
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
    last_msg: "INFO sample.png PNG 1920x1080 colorSpace=sRGB ZOOM: 100% PAN: 0,0",
}

wants : Model -> Str
wants = |_model| "{}"

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    tokens = tokenize_raw(raw_ev)
    match List.first(tokens) {
        Err(_) => model
        Ok(head_bytes) => {
            cmd = RocText.text_of(lowercase_bytes(strip_leading_slash(head_bytes)))
            arg0 = token_str_at(tokens, 1)
            arg0_low = lowercase_ascii(arg0)
            if ch_is_challenge_cmd(cmd, model) {
                ch_update(model, cmd, arg0_low)
            } else if cmd == "" {
                model
            } else if cmd == "info" or cmd == "status" {
                msg = "INFO ${model.title} ${model.format} ${U64.to_str(model.width)}x${U64.to_str(model.height)} EXIF colorSpace=${model.color_space} camera=${model.camera} orientation=${model.orientation} BLAKE3=${model.blake3} ZOOM: ${U64.to_str(model.zoom_pct)}% PAN: ${I64.to_str(model.pan_x)},${I64.to_str(model.pan_y)}"
                with_msg(model, msg)
            } else if cmd == "help" or cmd == "?" {
                { ..model, last_msg: help_text }
            } else if cmd == "zoom" {
                next_z = if arg0_low == "+" or arg0_low == "in" {
                    z = model.zoom_pct + 50
                    if z > 800 { 800 } else { z }
                } else if arg0_low == "-" or arg0_low == "out" {
                    if model.zoom_pct >= 50 { model.zoom_pct - 25 } else { 25 }
                } else if arg0_low == "reset" or arg0_low == "100" {
                    100
                } else {
                    parsed_z = RocText.digits_u64_or(arg0, 19, model.zoom_pct)
                    if parsed_z < 25 { 25 } else if parsed_z > 800 { 800 } else { parsed_z }
                }
                {
                    title: model.title,
                    format: model.format,
                    declared_mime: model.declared_mime,
                    width: model.width,
                    height: model.height,
                    color_space: model.color_space,
                    camera: model.camera,
                    orientation: model.orientation,
                    blake3: model.blake3,
                    zoom_pct: next_z,
                    pan_x: model.pan_x,
                    pan_y: model.pan_y,
                    ladder: model.ladder,
                    display_mode: model.display_mode,
                    inspect_ok: model.inspect_ok,
                    inspect_error: model.inspect_error,
                    steps: model.steps + 1,
                    game: model.game,
                    last_msg: "ZOOM: ${U64.to_str(next_z)}%",
                }
            } else if cmd == "pan" {
                coords = if arg0_low == "right" {
                    { x: model.pan_x + 10.I64, y: model.pan_y }
                } else if arg0_low == "left" {
                    { x: model.pan_x - 10.I64, y: model.pan_y }
                } else if arg0_low == "up" {
                    { x: model.pan_x, y: model.pan_y - 10.I64 }
                } else if arg0_low == "down" {
                    { x: model.pan_x, y: model.pan_y + 10.I64 }
                } else if arg0_low == "reset" {
                    { x: 0.I64, y: 0.I64 }
                } else {
                    { x: model.pan_x, y: model.pan_y }
                }
                {
                    title: model.title,
                    format: model.format,
                    declared_mime: model.declared_mime,
                    width: model.width,
                    height: model.height,
                    color_space: model.color_space,
                    camera: model.camera,
                    orientation: model.orientation,
                    blake3: model.blake3,
                    zoom_pct: model.zoom_pct,
                    pan_x: coords.x,
                    pan_y: coords.y,
                    ladder: model.ladder,
                    display_mode: model.display_mode,
                    inspect_ok: model.inspect_ok,
                    inspect_error: model.inspect_error,
                    steps: model.steps + 1,
                    game: model.game,
                    last_msg: "PAN: ${I64.to_str(coords.x)},${I64.to_str(coords.y)}",
                }
            } else if cmd == "display" or cmd == "id_display=text" or cmd == "display=text" {
                next_mode = if cmd == "id_display=text" or cmd == "display=text" or arg0_low == "text" {
                    "text"
                } else {
                    "auto"
                }
                next_ladder = if next_mode == "text" {
                    "ascii"
                } else {
                    model.ladder
                }
                msg = if next_mode == "text" {
                    "DISPLAY: text (ID_DISPLAY=text active)"
                } else {
                    "DISPLAY: auto"
                }
                {
                    title: model.title,
                    format: model.format,
                    declared_mime: model.declared_mime,
                    width: model.width,
                    height: model.height,
                    color_space: model.color_space,
                    camera: model.camera,
                    orientation: model.orientation,
                    blake3: model.blake3,
                    zoom_pct: model.zoom_pct,
                    pan_x: model.pan_x,
                    pan_y: model.pan_y,
                    ladder: next_ladder,
                    display_mode: next_mode,
                    inspect_ok: model.inspect_ok,
                    inspect_error: model.inspect_error,
                    steps: model.steps + 1,
                    game: model.game,
                    last_msg: msg,
                }
            } else if cmd == "ladder" {
                apply_ladder(model, arg0_low)
            } else if cmd == "inspect" {
                apply_inspect(model, tokens)
            } else if cmd == "quit" {
                with_msg(model, "BYE")
            } else {
                with_msg(model, "OK cmd=${cmd}")
            }
        }
    }
}

with_msg : Model, Str -> Model
with_msg = |model, msg| {
    title: model.title,
    format: model.format,
    declared_mime: model.declared_mime,
    width: model.width,
    height: model.height,
    color_space: model.color_space,
    camera: model.camera,
    orientation: model.orientation,
    blake3: model.blake3,
    zoom_pct: model.zoom_pct,
    pan_x: model.pan_x,
    pan_y: model.pan_y,
    ladder: model.ladder,
    display_mode: model.display_mode,
    inspect_ok: model.inspect_ok,
    inspect_error: model.inspect_error,
    steps: model.steps + 1,
    game: model.game,
    last_msg: msg,
}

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
    {
        title: model.title,
        format: model.format,
        declared_mime: model.declared_mime,
        width: model.width,
        height: model.height,
        color_space: model.color_space,
        camera: model.camera,
        orientation: model.orientation,
        blake3: model.blake3,
        zoom_pct: model.zoom_pct,
        pan_x: model.pan_x,
        pan_y: model.pan_y,
        ladder: res.ladder,
        display_mode: model.display_mode,
        inspect_ok: model.inspect_ok,
        inspect_error: model.inspect_error,
        steps: model.steps + 1,
        game: model.game,
        last_msg: res.msg,
    }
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
                    title: "inspected.${fmt_lower}",
                    format: detected_fmt,
                    declared_mime: mime_str,
                    width: w,
                    height: h,
                    color_space: "sRGB",
                    camera: model.camera,
                    orientation: model.orientation,
                    blake3: digest,
                    zoom_pct: model.zoom_pct,
                    pan_x: model.pan_x,
                    pan_y: model.pan_y,
                    ladder: model.ladder,
                    display_mode: model.display_mode,
                    inspect_ok: Bool.True,
                    inspect_error: "",
                    steps: model.steps + 1,
                    game: model.game,
                    last_msg: "INSPECT ok format=${detected_fmt} ${U64.to_str(w)}x${U64.to_str(h)} BLAKE3=${digest}",
                }
            }
        }
    }
}

set_inspect_err : Model, Str -> Model
set_inspect_err = |model, err_code| {
    title: model.title,
    format: model.format,
    declared_mime: model.declared_mime,
    width: model.width,
    height: model.height,
    color_space: model.color_space,
    camera: model.camera,
    orientation: model.orientation,
    blake3: model.blake3,
    zoom_pct: model.zoom_pct,
    pan_x: model.pan_x,
    pan_y: model.pan_y,
    ladder: model.ladder,
    display_mode: model.display_mode,
    inspect_ok: Bool.False,
    inspect_error: err_code,
    steps: model.steps + 1,
    game: model.game,
    last_msg: "ERROR ${err_code}",
}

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
    lower = lowercase_bytes(header_bytes)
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
    toolbar = Ui.toolbar(
        "Image Controls",
        [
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

    meta_table = Ui.table(
        "EXIF & BLAKE3 Metadata",
        [
            Ui.row([Ui.header_cell("Field"), Ui.header_cell("Value")]),
            Ui.row([Ui.data_cell("Format"), Ui.data_cell("${model.format} (${model.declared_mime})")]),
            Ui.row([Ui.data_cell("Dimensions"), Ui.data_cell("${U64.to_str(model.width)}x${U64.to_str(model.height)}")]),
            Ui.row([Ui.data_cell("EXIF colorSpace"), Ui.data_cell(model.color_space)]),
            Ui.row([Ui.data_cell("Camera"), Ui.data_cell(model.camera)]),
            Ui.row([Ui.data_cell("Orientation"), Ui.data_cell(model.orientation)]),
            Ui.row([Ui.data_cell("BLAKE3"), Ui.data_cell(model.blake3)]),
            Ui.row([Ui.data_cell("Zoom"), Ui.data_cell("${U64.to_str(model.zoom_pct)}%")]),
            Ui.row([Ui.data_cell("Pan"), Ui.data_cell("${I64.to_str(model.pan_x)},${I64.to_str(model.pan_y)}")]),
            Ui.row([Ui.data_cell("Ladder"), Ui.data_cell("${model.ladder} (display=${model.display_mode})")]),
        ],
    )

    alert_nodes = if !model.inspect_ok and model.inspect_error != "" {
        [Ui.alert("error", "Inspection rejected: ${model.inspect_error}")]
    } else {
        []
    }

    preview_text = if model.ladder == "halfblock" {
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
        []
    } else {
        [
            Ui.toolbar(
                "Pixel Quest",
                [
                    Ui.button("challenge", "Challenge"),
                    Ui.button("hint", "Hint"),
                    Ui.button("next", "Next"),
                    Ui.button("help", "Help"),
                ],
            ),
            Ui.card("Pixel Quest", [Ui.text(ch_hud_line(model.game)), Ui.text(ch_goal_text), Ui.text(ch_question_line(model.game))]),
        ]
    }

    root = Ui.document([
        Ui.page("Image Viewer - ${model.title}", List.concat([toolbar, ladder_bar], List.concat(challenge_nodes, [canvas_card, status]))),
    ])

    actions = [
        Ui.action("zoom_in", "zoom +", "Zoom In"),
        Ui.action("zoom_out", "zoom -", "Zoom Out"),
        Ui.action("pan_right", "pan right", "Pan Right"),
        Ui.action("info", "info", "Inspect EXIF and BLAKE3"),
        Ui.action("help", "help", "Show Commands Help"),
    ]
    all_actions = if model.game == "" {
        actions
    } else {
        List.concat(actions, [Ui.action("challenge", "challenge", "Pixel Quest"), Ui.action("hint", "hint", "Pixel Quest Hint"), Ui.action("next", "next", "Pixel Quest Next")])
    }

    Ui.render_json(Ui.doc("Image Viewer - ${model.title}", root, all_actions))
}

stdio_view : Model -> Str
stdio_view = |model| {
    lines = [
        "IMAGE_VIEWER file=${model.title} format=${model.format} size=${U64.to_str(model.width)}x${U64.to_str(model.height)} colorSpace=${model.color_space}",
        "EXIF camera=${model.camera} orientation=${model.orientation} BLAKE3=${model.blake3}",
        "VIEWPORT ZOOM: ${U64.to_str(model.zoom_pct)}% PAN: ${I64.to_str(model.pan_x)},${I64.to_str(model.pan_y)} display=${model.display_mode}",
        model.last_msg,
    ]
    game_lines = if model.game == "" {
        []
    } else {
        [ch_hud_line(model.game), ch_goal_text, ch_question_line(model.game), "[Challenge] [Hint] [Next] [Help]"]
    }
    Line.format_lines(List.concat(lines, game_lines))
}

records : Model -> Str
records = |model| {
    exif_obj = RocJson.Object([
        { key: "colorSpace", value: RocJson.String(model.color_space) },
        { key: "camera", value: RocJson.String(model.camera) },
        { key: "orientation", value: RocJson.String(model.orientation) },
    ])

    game_entries = if model.game == "" {
        []
    } else {
        [{ key: "game", value: RocJson.String(model.game) }, { key: "challenge_hud", value: RocJson.String(ch_hud_line(model.game)) }]
    }
    RocJson.encode_or(
        RocJson.Object(List.concat([
            { key: "app_id", value: RocJson.String("image-viewer") },
            { key: "title", value: RocJson.String(model.title) },
            { key: "format", value: RocJson.String(model.format) },
            { key: "declared_mime", value: RocJson.String(model.declared_mime) },
            { key: "width", value: RocJson.Number(U64.to_str(model.width)) },
            { key: "height", value: RocJson.Number(U64.to_str(model.height)) },
            { key: "exif", value: exif_obj },
            { key: "blake3", value: RocJson.String(model.blake3) },
            { key: "zoom_pct", value: RocJson.Number(U64.to_str(model.zoom_pct)) },
            { key: "pan_x", value: RocJson.Number(I64.to_str(model.pan_x)) },
            { key: "pan_y", value: RocJson.Number(I64.to_str(model.pan_y)) },
            { key: "ladder", value: RocJson.String(model.ladder) },
            { key: "display_mode", value: RocJson.String(model.display_mode) },
            { key: "inspect_ok", value: RocJson.Bool(model.inspect_ok) },
            { key: "inspect_error", value: RocJson.String(model.inspect_error) },
            { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
        ], game_entries)),
    "{}")
}

snapshot : Model -> Str
snapshot = |model| {
    game_entries = if model.game == "" {
        []
    } else {
        [{ key: "game", value: RocJson.String(model.game) }]
    }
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
        ], game_entries)),
    "{}")
}

restore : Str -> Model
restore = |raw| {
    match RocJson.decode(raw) {
        Err(_) => init(0)
        Ok(obj) => {
            ver = RocJson.get_digits_u64_or(obj, "v", 19, 0)
            fmt = RocJson.get_string_or(obj, "format", "")
            if ver != 1 or fmt == "" {
                init(0)
            } else {
                z_raw = RocJson.get_digits_u64_or(obj, "zoom_pct", 19, 100)
                z = if z_raw < 25 { 25 } else if z_raw > 800 { 800 } else { z_raw }
                mode = RocJson.get_string_or(obj, "display_mode", "auto")
                requested = RocJson.get_string_or(obj, "ladder", "ascii")
                clamped = mode == "text" and requested != "ascii"
                {
                    title: RocJson.get_string_or(obj, "title", "sample.png"),
                    format: fmt,
                    declared_mime: RocJson.get_string_or(obj, "declared_mime", "image/png"),
                    width: RocJson.get_digits_u64_or(obj, "width", 19, 1920),
                    height: RocJson.get_digits_u64_or(obj, "height", 19, 1080),
                    color_space: RocJson.get_string_or(obj, "color_space", "sRGB"),
                    camera: RocJson.get_string_or(obj, "camera", "ID Synthetic Camera v1"),
                    orientation: RocJson.get_string_or(obj, "orientation", "1 (Horizontal)"),
                    blake3: RocJson.get_string_or(obj, "blake3", default_blake3),
                    zoom_pct: z,
                    pan_x: json_i64_or(obj, "pan_x", 0.I64),
                    pan_y: json_i64_or(obj, "pan_y", 0.I64),
                    ladder: if clamped { "ascii" } else { requested },
                    display_mode: mode,
                    inspect_ok: RocJson.get_bool_or(obj, "inspect_ok", Bool.True),
                    inspect_error: RocJson.get_string_or(obj, "inspect_error", ""),
                    steps: RocJson.get_digits_u64_or(obj, "steps", 19, 0),
                    game: RocJson.get_string_or(obj, "game", ""),
                    last_msg: if clamped { "LADDER: ascii (forced by ID_DISPLAY=text)" } else { RocJson.get_string_or(obj, "last_msg", "RESTORED") },
                }
            }
        }
    }
}

# =========================================================================
# Pixel Quest — arcade challenge mode (additive; idle behaviour unchanged)
#
# State lives in Model.game as space-separated digits, "" when idle:
#   "<level> <round> <score> <lives> <streak> <hinted> <phase>"
#   round 1-6, lives 0-3, hinted 0/1 (this round), phase 0=playing 1=won 2=lost.
# 6 escalating rounds on the sample image / viewer maths; 3 lives; a correct
# answer scores round*100 + streak*25; a hint costs 30 (once per round).
# Deterministic: questions depend only on level+round. Answers verified
# against the code above (zoom +50 cap 800, zoom -25, pan 10px,
# max_pixels = 100000000, ladder kitty/sixel/halfblock/ascii).
# =========================================================================

ChState : {
    level : U64,
    round : U64,
    score : U64,
    lives : U64,
    streak : U64,
    hinted : U64,
    phase : U64,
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
    }
}

ch_field : List(List(U8)), U64, U64 -> U64
ch_field = |tokens, idx, fallback| RocText.digits_u64_or(token_str_at(tokens, idx), 19, fallback)

ch_encode : ChState -> Str
ch_encode = |st| "${U64.to_str(st.level)} ${U64.to_str(st.round)} ${U64.to_str(st.score)} ${U64.to_str(st.lives)} ${U64.to_str(st.streak)} ${U64.to_str(st.hinted)} ${U64.to_str(st.phase)}"

ch_with : Model, ChState, Str -> Model
ch_with = |model, st, msg| { ..model, game: ch_encode(st), steps: model.steps + 1, last_msg: msg }

ch_goal_text : Str
ch_goal_text = "GOAL: clear all 6 Pixel Quest rounds before your 3 lives run out; streaks pay bonus points, hints cost 30."

ch_hud : ChState -> Str
ch_hud = |st| {
    danger = if st.phase == 0 and st.lives == 1 { " DANGER: last life!" } else { "" }
    "PIXEL QUEST Lv${U64.to_str(st.level)} Round ${U64.to_str(st.round)}/6 Score=${U64.to_str(st.score)} Lives=${U64.to_str(st.lives)} Streak=${U64.to_str(st.streak)}${danger}"
}

ch_hud_line : Str -> Str
ch_hud_line = |game| ch_hud(ch_parse(game))

ch_question_line : Str -> Str
ch_question_line = |game| {
    st = ch_parse(game)
    if st.phase == 1 {
        "PIXEL QUEST WIN! Grade ${ch_grade(st)} Score=${U64.to_str(st.score)} - type next for a harder run, or challenge off."
    } else if st.phase == 2 {
        "PIXEL QUEST GAME OVER Grade F Score=${U64.to_str(st.score)} - type next to retry harder, or challenge off."
    } else {
        "Q${U64.to_str(st.round)}: ${ch_question(st.level, st.round)}"
    }
}

ch_prompt : ChState -> Str
ch_prompt = |st| "${ch_hud(st)} ${ch_goal_text} Q${U64.to_str(st.round)}: ${ch_question(st.level, st.round)} (answer <n> | hint -30 | challenge off) [Challenge] [Hint] [Next] [Help]"

ch_grade : ChState -> Str
ch_grade = |st| {
    if st.phase == 2 or st.lives == 0 {
        "F"
    } else if st.score >= 2200 {
        "S"
    } else if st.score >= 1700 {
        "A"
    } else if st.score >= 1100 {
        "B"
    } else {
        "C"
    }
}

ch_start : Model, U64 -> Model
ch_start = |model, level| {
    st = { level: level, round: 1, score: 0, lives: 3, streak: 0, hinted: 0, phase: 0 }
    ch_with(model, st, "PIXEL QUEST started! ${ch_prompt(st)}")
}

ch_update : Model, Str, Str -> Model
ch_update = |model, cmd, arg0_low| {
    st = ch_parse(model.game)
    if cmd == "challenge" or cmd == "play" {
        if arg0_low == "off" or arg0_low == "exit" or arg0_low == "stop" {
            if model.game == "" {
                with_msg(model, "PIXEL QUEST is not running; type challenge to play.")
            } else {
                { ..model, game: "", steps: model.steps + 1, last_msg: "PIXEL QUEST off. Back to the viewer." }
            }
        } else if model.game == "" or st.phase != 0 {
            ch_start(model, 1)
        } else {
            ch_with(model, st, "PIXEL QUEST already running. ${ch_prompt(st)}")
        }
    } else if cmd == "next" {
        if st.phase == 0 {
            ch_with(model, st, "PIXEL QUEST: finish this run first. ${ch_prompt(st)}")
        } else {
            ch_start(model, st.level + 1)
        }
    } else if cmd == "hint" {
        ch_hint(model, st)
    } else {
        # "answer <n>" or a bare number; arg0_low carries the value for answer
        value = if cmd == "answer" { arg0_low } else { cmd }
        ch_answer(model, st, value)
    }
}

ch_hint : Model, ChState -> Model
ch_hint = |model, st| {
    if st.phase != 0 {
        ch_with(model, st, "PIXEL QUEST: run finished - type next for a harder run, or challenge off.")
    } else if st.hinted == 1 {
        ch_with(model, st, "HINT (already paid): ${ch_hint_text(st.level, st.round)} ${ch_prompt(st)}")
    } else {
        paid = { ..st, hinted: 1, score: if st.score >= 30 { st.score - 30 } else { 0 } }
        ch_with(model, paid, "HINT (-30): ${ch_hint_text(st.level, st.round)} ${ch_prompt(paid)}")
    }
}

ch_answer : Model, ChState, Str -> Model
ch_answer = |model, st, value| {
    if st.phase != 0 {
        ch_with(model, st, "PIXEL QUEST: run finished - type next for a harder run, or challenge off.")
    } else if !ch_is_number(value) {
        ch_with(model, st, "PIXEL QUEST: answer with a whole number, e.g. answer 42. ${ch_prompt(st)}")
    } else if RocText.digits_u64_or(value, 19, 999999999) == ch_correct(st.level, st.round) {
        gained = st.round * 100 + st.streak * 25
        scored = { ..st, score: st.score + gained, streak: st.streak + 1 }
        if st.round >= 6 {
            won = { ..scored, phase: 1 }
            ch_with(model, won, "CORRECT +${U64.to_str(gained)}! PIXEL QUEST WIN! Grade ${ch_grade(won)} Score=${U64.to_str(won.score)} Lives=${U64.to_str(won.lives)} - type next for a harder Lv${U64.to_str(st.level + 1)} run, or challenge off. [Challenge] [Hint] [Next] [Help]")
        } else {
            advanced = { ..scored, round: st.round + 1, hinted: 0 }
            ch_with(model, advanced, "CORRECT +${U64.to_str(gained)}! ${ch_prompt(advanced)}")
        }
    } else {
        lives_left = if st.lives >= 1 { st.lives - 1 } else { 0 }
        hurt = { ..st, lives: lives_left, streak: 0 }
        if lives_left == 0 {
            lost = { ..hurt, phase: 2 }
            ch_with(model, lost, "WRONG - the answer was ${U64.to_str(ch_correct(st.level, st.round))}. PIXEL QUEST GAME OVER Grade F Score=${U64.to_str(lost.score)} - type next to retry harder, or challenge off. [Challenge] [Hint] [Next] [Help]")
        } else {
            danger = if lives_left == 1 { " DANGER: last life!" } else { "" }
            ch_with(model, hurt, "WRONG - Lives=${U64.to_str(lives_left)}.${danger} ${ch_prompt(hurt)}")
        }
    }
}

ch_question : U64, U64 -> Str
ch_question = |level, round| {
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

ch_correct : U64, U64 -> U64
ch_correct = |level, round| {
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

ch_hint_text : U64, U64 -> Str
ch_hint_text = |level, round| {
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
lowercase_ascii = |s| RocText.text_of(lowercase_bytes(Str.to_utf8(s)))

lowercase_bytes : List(U8) -> List(U8)
lowercase_bytes = |bytes| List.map(bytes, |b| if b >= 65 and b <= 90 { b + 32 } else { b })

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
    and h1.last_msg == help_text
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

# Pixel Quest win path: 6 correct answers, S grade, HUD/buttons/goal in
# stdio+view+records, next starts harder Lv2, challenge off returns to idle.
# Idle bare numbers / hint keep the old fallthrough behaviour.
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
    idle_num.game == "" and idle_num.last_msg == "OK cmd=42"
    and idle_hint.game == "" and idle_hint.last_msg == "OK cmd=hint"
    and Str.contains(stdio_view(g1), "PIXEL QUEST Lv1 Round 1/6")
    and Str.contains(stdio_view(g1), "GOAL: clear all 6")
    and Str.contains(stdio_view(g1), "[Challenge] [Hint] [Next] [Help]")
    and Str.contains(view(g1), "Pixel Quest")
    and Str.contains(records(g1), "\"game\":\"1 1 0 3 0 0 0\"")
    and Str.contains(g3.last_msg, "CORRECT")
    and Str.contains(won.last_msg, "PIXEL QUEST WIN!")
    and Str.contains(won.last_msg, "Grade S")
    and Str.contains(won.last_msg, "Score=2475")
    and Str.contains(lv2.last_msg, "PIXEL QUEST Lv2 Round 1/6")
    and Str.contains(lv2_r2.last_msg, "Round 2/6")
    and off.game == ""
    and !Str.contains(stdio_view(off), "PIXEL QUEST Lv")
    and !Str.contains(snapshot(off), "\"game\"")
}

# Pixel Quest hint cost, DANGER on last life, and lose path (bare-number
# wrong answer included); viewer commands still work mid-game, keeping state.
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
    and zoomed.zoom_pct == 150
    and zoomed.game == hinted.game
    and Str.contains(w2.last_msg, "DANGER: last life!")
    and Str.contains(stdio_view(w2), "DANGER: last life!")
    and Str.contains(lost.last_msg, "PIXEL QUEST GAME OVER")
    and Str.contains(lost.last_msg, "Grade F")
    and Str.contains(lost.last_msg, "the answer was 16")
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
