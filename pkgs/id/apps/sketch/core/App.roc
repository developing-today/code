import lib.Line
import lib.RocJson
import lib.Screen
import lib.Ui

## Vector Sketch Canvas.
##
## Features:
## - Vector shapes (`rect`, `line`, `circle`, `text`) and freehand strokes.
## - Transient draft preview (`BeginDraft`, `AppendDraftVertices`) strictly
##   excluded from `visible_strokes` and portable `snapshot`.
## - Owner-scoped undo (`UndoOwnStroke` -> tombstones while retaining geometry;
##   cross-author undo refused with `refused-author`) and redo-as-new-stroke
##   (`CopyOwnStroke` preserving `copy_of` provenance).
## - Pressure honesty: only `instrument: "stylus"` with explicit pressure records
##   pressure samples; non-stylus strokes serialize `"pressure": null`.
## - Idempotent event folding (`Redeliver` -> `already-folded`).
## - SVG (`svg_render`), Screen (`screen_render`), Semantic (`Ui.render_json`),
##   and escape-free `roc-stdio` rendering.

Point : {
    x : I64,
    y : I64,
}

Stroke : {
    id : Str,
    author : U64,
    shape : Str,
    points : List(Point),
    label : Str,
    copy_of : Str,
    has_pressure : Bool,
    pressure : I64,
    alive : Bool,
}

Model : {
    draft_active : Bool,
    draft_owner : U64,
    draft_points : List(Point),
    strokes : List(Stroke),
    folded : List(Str),
    outcome : Str,
    stdio_reply : Str,
    ch_on : Bool,
    ch_round : U64,
    ch_score : U64,
    ch_lives : U64,
    ch_tries : U64,
    ch_streak : U64,
    ch_state : Str,
    ch_msg : Str,
    ch_pick : I64,
    ch_hinted : Bool,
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
    stdio_program = { init: stdio_init, update: stdio_update, view: stdio_view }
}

init : U64 -> Model
init = |_seed| {
    draft_active: Bool.False,
    draft_owner: 0,
    draft_points: [],
    strokes: [],
    folded: [],
    outcome: "init",
    stdio_reply: "READY sketch shapes=0",
    ch_on: Bool.False,
    ch_round: 0,
    ch_score: 0,
    ch_lives: 3,
    ch_tries: 3,
    ch_streak: 0,
    ch_state: "off",
    ch_msg: "",
    ch_pick: 0,
    ch_hinted: Bool.False,
}

stdio_init : U64 -> Model
stdio_init = |seed| init(seed)

# --- WASM / World update ---------------------------------------------------

update : Model, U64, Str -> Model
update = |model, pid, ev|
    if pid == 0 {
        model
    } else if model.ch_state == "playing" {
        { ..model, outcome: "locked" }
    } else {
        match RocJson.decode(ev) {
            Err(_) => { ..model, outcome: "refused" }
            Ok(doc) => apply_json_cmd(model, pid, doc)
        }
    }

apply_json_cmd : Model, U64, RocJson -> Model
apply_json_cmd = |model, pid, doc| {
    kind = RocJson.get_string_or(doc, "kind", "")
    if kind == "BeginDraft" {
        pts = parse_draft_points(doc)
        {
            ..model,
            draft_active: Bool.True,
            draft_owner: pid,
            draft_points: pts,
            outcome: "preview-only",
        }
    } else if kind == "AppendDraftVertices" {
        more = parse_draft_points(doc)
        {
            ..model,
            draft_active: Bool.True,
            draft_owner: if model.draft_active { model.draft_owner } else { pid },
            draft_points: List.concat(model.draft_points, more),
            outcome: "preview-only",
        }
    } else if kind == "Redeliver" {
        ref_id = RocJson.get_string_or(doc, "ref", "")
        if ref_id != "" and List.any(model.folded, |e| e == ref_id) {
            { ..model, outcome: "already-folded" }
        } else {
            { ..model, outcome: "refused" }
        }
    } else {
        ev_id = RocJson.get_string_or(doc, "event", "")
        if ev_id != "" and List.any(model.folded, |e| e == ev_id) {
            { ..model, outcome: "already-folded" }
        } else if kind == "ConfirmStroke" {
            confirm_stroke(model, pid, doc, ev_id)
        } else if kind == "AddShape" {
            add_shape_cmd(model, pid, doc, ev_id)
        } else if kind == "UndoOwnStroke" {
            undo_own_stroke(model, pid, RocJson.get_string_or(doc, "id", ""), ev_id)
        } else if kind == "CopyOwnStroke" {
            copy_own_stroke(model, pid, RocJson.get_string_or(doc, "id", ""), RocJson.get_string_or(doc, "copy_of", ""), ev_id)
        } else {
            { ..model, outcome: "refused" }
        }
    }
}

confirm_stroke : Model, U64, RocJson, Str -> Model
confirm_stroke = |model, pid, doc, ev_id| {
    id = RocJson.get_string_or(doc, "id", "")
    if id == "" or has_stroke(model.strokes, id) {
        { ..model, outcome: "refused" }
    } else {
        instrument = RocJson.get_string_or(doc, "instrument", "")
        p_val = i64_field_or(doc, "pressure", -1)
        # Pressure honesty: only genuine stylus input with declared pressure records pressure.
        has_p = instrument == "stylus" and p_val >= 0
        shape_raw = RocJson.get_string_or(doc, "shape", "")
        shape = normalize_shape(shape_raw)
        label = RocJson.get_string_or(doc, "label", "")
        pts = if List.is_empty(model.draft_points) { [{ x: 0, y: 0 }] } else { model.draft_points }
        stroke = {
            id: id,
            author: pid,
            shape: shape,
            points: pts,
            label: label,
            copy_of: "",
            has_pressure: has_p,
            pressure: if has_p { p_val } else { 0 },
            alive: Bool.True,
        }
        {
            ..model,
            draft_active: Bool.False,
            draft_owner: 0,
            draft_points: [],
            strokes: List.append(model.strokes, stroke),
            folded: append_if_nonempty(model.folded, ev_id),
            outcome: "confirmed",
        }
    }
}

add_shape_cmd : Model, U64, RocJson, Str -> Model
add_shape_cmd = |model, pid, doc, ev_id| {
    id = RocJson.get_string_or(doc, "id", "")
    if id == "" or has_stroke(model.strokes, id) {
        { ..model, outcome: "refused" }
    } else {
        shape = normalize_shape(RocJson.get_string_or(doc, "shape", ""))
        x1 = i64_field_or(doc, "x", 0)
        y1 = i64_field_or(doc, "y", 0)
        x2 = i64_field_or(doc, "x2", x1 + 40)
        y2 = i64_field_or(doc, "y2", y1 + 30)
        label = RocJson.get_string_or(doc, "label", "")
        stroke = {
            id: id,
            author: pid,
            shape: shape,
            points: [{ x: x1, y: y1 }, { x: x2, y: y2 }],
            label: label,
            copy_of: "",
            has_pressure: Bool.False,
            pressure: 0,
            alive: Bool.True,
        }
        {
            ..model,
            strokes: List.append(model.strokes, stroke),
            folded: append_if_nonempty(model.folded, ev_id),
            outcome: "confirmed",
        }
    }
}

undo_own_stroke : Model, U64, Str, Str -> Model
undo_own_stroke = |model, pid, id, ev_id| {
    match find_stroke(model.strokes, id) {
        Err(_) => { ..model, outcome: "refused" }
        Ok(found) =>
            if !found.alive {
                { ..model, outcome: "refused" }
            } else if found.author != pid {
                { ..model, outcome: "refused-author" }
            } else {
                next_strokes = List.map(model.strokes, |s| if s.id == id { { ..s, alive: Bool.False } } else { s })
                {
                    ..model,
                    strokes: next_strokes,
                    folded: append_if_nonempty(model.folded, ev_id),
                    outcome: "undone",
                }
            }
    }
}

copy_own_stroke : Model, U64, Str, Str, Str -> Model
copy_own_stroke = |model, pid, new_id, src_id, ev_id| {
    if new_id == "" or has_stroke(model.strokes, new_id) {
        { ..model, outcome: "refused" }
    } else match find_stroke(model.strokes, src_id) {
        Err(_) => { ..model, outcome: "refused" }
        Ok(src) =>
            if src.author != pid {
                { ..model, outcome: "refused-author" }
            } else {
                copied = {
                    ..src,
                    id: new_id,
                    copy_of: src_id,
                    alive: Bool.True,
                }
                {
                    ..model,
                    strokes: List.append(model.strokes, copied),
                    folded: append_if_nonempty(model.folded, ev_id),
                    outcome: "copied",
                }
            }
    }
}

# --- Stdio update / view ---------------------------------------------------

stdio_update : Model, Str -> Model
stdio_update = |model, raw_line| {
    cmd = Line.parse_line(raw_line)
    if model.ch_state == "playing" and is_tool_cmd(cmd.command) {
        { ..model, stdio_reply: "LOCKED mid-round: answer/hint/next/challenge off" }
    } else match cmd.command {
        "" => model
        "challenge" => ch_challenge_cmd(model, cmd)
        "answer" => ch_answer_cmd(model, cmd)
        "hint" => ch_hint_cmd(model)
        "next" => ch_next_cmd(model)
        "+" => ch_pick_cmd(model, 10)
        "-" => ch_pick_cmd(model, -10)
        "pick" => ch_pick_set_cmd(model, cmd)
        "quit" =>
            if model.ch_on {
                ch_off(model)
            } else {
                { ..model, stdio_reply: "BYE" }
            }
        "rect" => add_stdio_shape(model, "rect", cmd)
        "line" => add_stdio_shape(model, "line", cmd)
        "circle" => add_stdio_shape(model, "circle", cmd)
        "text" => add_stdio_shape(model, "text", cmd)
        "undo" => {
            id = Line.arg(cmd, 0) ?? ""
            m1 = undo_own_stroke(model, 1, id, "")
            { ..m1, stdio_reply: "UNDO ${id} outcome=${m1.outcome}" }
        }
        "copy" => {
            new_id = Line.arg(cmd, 0) ?? ""
            src_id = Line.arg(cmd, 1) ?? ""
            m1 = copy_own_stroke(model, 1, new_id, src_id, "")
            { ..m1, stdio_reply: "COPY ${new_id}<-${src_id} outcome=${m1.outcome}" }
        }
        "svg" => { ..model, stdio_reply: svg_render(model) }
        "list" => {
            vis = List.keep_if(model.strokes, |s| s.alive)
            tomb = List.keep_if(model.strokes, |s| !s.alive)
            { ..model, stdio_reply: "SKETCH visible=${U64.to_str(List.len(vis))} tombstones=${U64.to_str(List.len(tomb))}" }
        }
        "reset" => init(0)
        "clear" => init(0)
        "help" => { ..model, stdio_reply: help_text }
        "usage" => { ..model, stdio_reply: help_text }
        other =>
            match I64.from_str(other) {
                Ok(n) => ch_guess(model, n)
                Err(_) => { ..model, stdio_reply: "ERR: unknown_command" }
            }
    }
}

help_text : Str
help_text = "COMMANDS: rect|line|circle|text <id> <x> <y> [label] | undo <id> | copy <new> <old> | svg | list | reset | clear | challenge | answer <n> | hint | next | pick <n> | +/- | challenge off | help | usage | quit"

stdio_view : Model -> Str
stdio_view = |model| Line.format_line(model.stdio_reply)

add_stdio_shape : Model, Str, _ -> Model
add_stdio_shape = |model, shape, cmd| {
    id = Line.arg(cmd, 0) ?? ""
    x = parse_i64_or(Line.arg(cmd, 1) ?? "0", 0)
    y = parse_i64_or(Line.arg(cmd, 2) ?? "0", 0)
    lbl = Line.arg(cmd, 3) ?? ""
    if id == "" or has_stroke(model.strokes, id) {
        { ..model, outcome: "refused", stdio_reply: "ERR: invalid_or_duplicate_id" }
    } else {
        stroke = {
            id: id,
            author: 1,
            shape: shape,
            points: [{ x: x, y: y }, { x: x + 20, y: y + 10 }],
            label: lbl,
            copy_of: "",
            has_pressure: Bool.False,
            pressure: 0,
            alive: Bool.True,
        }
        {
            ..model,
            strokes: List.append(model.strokes, stroke),
            outcome: "confirmed",
            stdio_reply: "ADDED ${shape} id=${id} at=${I64.to_str(x)},${I64.to_str(y)}",
        }
    }
}

# --- SVG, Screen, and Semantic UI rendering --------------------------------

svg_render : Model -> Str
svg_render = |model| {
    vis = List.keep_if(model.strokes, |s| s.alive)
    elems = List.map(vis, |s| {
        p0 = List.get(s.points, 0) ?? { x: 0, y: 0 }
        p1 = List.get(s.points, 1) ?? { x: p0.x + 20, y: p0.y + 10 }
        match s.shape {
            "rect" => "<rect id=\"${Line.sanitize(s.id)}\" x=\"${I64.to_str(p0.x)}\" y=\"${I64.to_str(p0.y)}\" width=\"40\" height=\"30\"/>"
            "circle" => "<circle id=\"${Line.sanitize(s.id)}\" cx=\"${I64.to_str(p0.x)}\" cy=\"${I64.to_str(p0.y)}\" r=\"15\"/>"
            "text" => "<text id=\"${Line.sanitize(s.id)}\" x=\"${I64.to_str(p0.x)}\" y=\"${I64.to_str(p0.y)}\">${Line.sanitize(s.label)}</text>"
            _ => "<line id=\"${Line.sanitize(s.id)}\" x1=\"${I64.to_str(p0.x)}\" y1=\"${I64.to_str(p0.y)}\" x2=\"${I64.to_str(p1.x)}\" y2=\"${I64.to_str(p1.y)}\"/>"
        }
    })
    "<svg viewBox=\"0 0 400 300\">${Str.join_with(elems, "")}</svg>"
}

screen_render : Model -> Str
screen_render = |model| {
    plain = { fg: 0, bg: 0, bold: Bool.False }
    frame = Screen.boxed(Screen.new(40, 10), 0, 0, 40, 10, "sketch")
    vis = List.keep_if(model.strokes, |s| s.alive)
    drawn = List.fold_with_index(vis, frame, |scr, s, idx| {
        if idx < 6 {
            Screen.put_text(scr, 2, idx + 1, "${s.id} [${s.shape}] a=${U64.to_str(s.author)}", plain)
        } else {
            scr
        }
    })
    Screen.render_json(Screen.put_text(drawn, 2, 8, "outcome=${model.outcome}", plain))
}

view : Model -> Str
view = |model| {
    vis = List.keep_if(model.strokes, |s| s.alive)
    tombs = List.keep_if(model.strokes, |s| !s.alive)
    header_row = Ui.row([Ui.header_cell("ID"), Ui.header_cell("Shape"), Ui.header_cell("Author"), Ui.header_cell("CopyOf"), Ui.header_cell("Pressure")])
    stroke_rows = List.map(vis, |s| {
        p_txt = if s.has_pressure { I64.to_str(s.pressure) } else { "none" }
        c_txt = if s.copy_of == "" { "-" } else { s.copy_of }
        Ui.row([
            Ui.data_cell(s.id),
            Ui.data_cell(s.shape),
            Ui.data_cell(U64.to_str(s.author)),
            Ui.data_cell(c_txt),
            Ui.data_cell(p_txt),
        ])
    })
    tomb_items = if List.is_empty(tombs) {
        [Ui.item_text("(none)")]
    } else {
        List.map(tombs, |s| Ui.item_text(s.id))
    }
    doc = Ui.doc(
        "Sketch Canvas",
        Ui.document([
            Ui.page("Sketch Canvas", [
                Ui.section("Vector Strokes", [Ui.table("Committed", List.concat([header_row], stroke_rows))]),
                Ui.section("Tombstones", [Ui.list("unordered", tomb_items)]),
                Ui.section("SVG Preview", [Ui.note(svg_render(model))]),
                Ui.section("Challenge", [
                    Ui.note(ch_hud(model)),
                    Ui.note(ch_line(model)),
                    Ui.note("[Challenge] [Hint] [Next] [Help]"),
                ]),
                Ui.status_bar_text(
                    "sketch",
                    "visible=${U64.to_str(List.len(vis))} tombstones=${U64.to_str(List.len(tombs))} outcome=${model.outcome}",
                ),
            ]),
        ]),
        [Ui.action("confirm", "confirm_stroke", "Confirm"), Ui.action("undo", "undo_own", "Undo"), Ui.action("challenge", "challenge", "Challenge"), Ui.action("hint", "hint", "Hint"), Ui.action("next", "next", "Next"), Ui.action("help", "help", "Help")],
    )
    Ui.render_json(doc)
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

# --- Records, Wants, Snapshot / Restore ------------------------------------

wants : Model -> Str
wants = |_model| "{}"

records : Model -> Str
records = |model| {
    vis = List.keep_if(model.strokes, |s| s.alive)
    tombs = List.keep_if(model.strokes, |s| !s.alive)
    vis_j = Str.join_with(List.map(vis, encode_stroke_record), ",")
    tomb_j = Str.join_with(List.map(tombs, |s| Line.json_quote(s.id)), ",")
    "{\"visible_strokes\":[${vis_j}],\"tombstones\":[${tomb_j}],\"outcome\":${Line.json_quote(model.outcome)},\"challenge\":{\"on\":${bool_j(model.ch_on)},\"goal\":\"8 geometry rounds\",\"score\":${U64.to_str(model.ch_score)},\"round\":${U64.to_str(model.ch_round)},\"streak\":${U64.to_str(model.ch_streak)},\"lives\":${U64.to_str(model.ch_lives)},\"tries\":${U64.to_str(model.ch_tries)},\"state\":${Line.json_quote(model.ch_state)}}}"
}

encode_stroke_record : Stroke -> Str
encode_stroke_record = |s| {
    pts_j = Str.join_with(List.map(s.points, |p| "[${I64.to_str(p.x)},${I64.to_str(p.y)}]"), ",")
    copy_j = if s.copy_of == "" { "null" } else { Line.json_quote(s.copy_of) }
    pres_j = if s.has_pressure { "[${I64.to_str(s.pressure)}]" } else { "null" }
    "{\"id\":${Line.json_quote(s.id)},\"author\":${U64.to_str(s.author)},\"shape\":${Line.json_quote(s.shape)},\"points\":[${pts_j}],\"copy_of\":${copy_j},\"pressure\":${pres_j}}"
}

# Transient draft is intentionally omitted from portable snapshots.
snapshot : Model -> Str
snapshot = |model| {
    strokes_j = Str.join_with(List.map(model.strokes, encode_stroke_snap), ",")
    folded_j = Str.join_with(List.map(model.folded, Line.json_quote), ",")
    ch_j = if model.ch_on {
        ",\"challenge\":{\"round\":${U64.to_str(model.ch_round)},\"score\":${U64.to_str(model.ch_score)},\"lives\":${U64.to_str(model.ch_lives)},\"tries\":${U64.to_str(model.ch_tries)},\"streak\":${U64.to_str(model.ch_streak)},\"state\":${Line.json_quote(model.ch_state)},\"msg\":${Line.json_quote(model.ch_msg)},\"pick\":${I64.to_str(model.ch_pick)},\"hinted\":${bool_j(model.ch_hinted)}}"
    } else {
        ""
    }
    "{\"v\":\"SKT1\",\"outcome\":${Line.json_quote(model.outcome)},\"folded\":[${folded_j}],\"strokes\":[${strokes_j}]${ch_j}}"
}

encode_stroke_snap : Stroke -> Str
encode_stroke_snap = |s| {
    pts_j = Str.join_with(List.map(s.points, |p| "[${I64.to_str(p.x)},${I64.to_str(p.y)}]"), ",")
    alive_j = if s.alive { "true" } else { "false" }
    has_p_j = if s.has_pressure { "true" } else { "false" }
    "{\"id\":${Line.json_quote(s.id)},\"author\":${U64.to_str(s.author)},\"shape\":${Line.json_quote(s.shape)},\"label\":${Line.json_quote(s.label)},\"copy_of\":${Line.json_quote(s.copy_of)},\"has_pressure\":${has_p_j},\"pressure\":${I64.to_str(s.pressure)},\"alive\":${alive_j},\"points\":[${pts_j}]}"
}

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Err(_) => init(0)
    Ok(doc) =>
        if RocJson.get_string_or(doc, "v", "") != "SKT1" {
            init(0)
        } else {
            strokes = List.map(RocJson.get_array_or(doc, "strokes", []), decode_stroke)
            folded = List.map(RocJson.get_array_or(doc, "folded", []), as_str_or_empty)
            ch = RocJson.get_or_null(doc, "challenge")
            ch_round = RocJson.get_number_u64_or(ch, "round", 0)
            {
                draft_active: Bool.False,
                draft_owner: 0,
                draft_points: [],
                strokes: strokes,
                folded: folded,
                outcome: RocJson.get_string_or(doc, "outcome", ""),
                stdio_reply: "READY sketch",
                ch_on: ch_round > 0,
                ch_round: ch_round,
                ch_score: RocJson.get_number_u64_or(ch, "score", 0),
                ch_lives: RocJson.get_number_u64_or(ch, "lives", 3),
                ch_tries: RocJson.get_number_u64_or(ch, "tries", 3),
                ch_streak: RocJson.get_number_u64_or(ch, "streak", 0),
                ch_state: if ch_round > 0 { RocJson.get_string_or(ch, "state", "") } else { "off" },
                ch_msg: RocJson.get_string_or(ch, "msg", ""),
                ch_pick: i64_field_or(ch, "pick", 0),
                ch_hinted: RocJson.get_bool_or(ch, "hinted", Bool.False),
            }
        }
}

decode_stroke : RocJson -> Stroke
decode_stroke = |item| {
    id: RocJson.get_string_or(item, "id", ""),
    author: RocJson.get_number_u64_or(item, "author", 0),
    shape: normalize_shape(RocJson.get_string_or(item, "shape", "")),
    points: List.map(RocJson.get_array_or(item, "points", []), decode_point),
    label: RocJson.get_string_or(item, "label", ""),
    copy_of: RocJson.get_string_or(item, "copy_of", ""),
    has_pressure: RocJson.get_bool_or(item, "has_pressure", Bool.False),
    pressure: i64_field_or(item, "pressure", 0),
    alive: RocJson.get_bool_or(item, "alive", Bool.False),
}

decode_point : RocJson -> Point
decode_point = |val| match RocJson.as_array(val) {
    Ok(pair) => {
        px = match List.get(pair, 0) {
            Ok(v) => as_i64_or(v, 0)
            Err(_) => 0
        }
        py = match List.get(pair, 1) {
            Ok(v) => as_i64_or(v, 0)
            Err(_) => 0
        }
        { x: px, y: py }
    }
    Err(_) => { x: 0, y: 0 }
}

parse_draft_points : RocJson -> List(Point)
parse_draft_points = |doc| {
    at_arr = RocJson.get_array_or(doc, "at", [])
    pts_arr = RocJson.get_array_or(doc, "points", [])
    if !List.is_empty(pts_arr) {
        List.map(pts_arr, decode_point)
    } else if List.len(at_arr) >= 2 {
        [decode_point(RocJson.Array(at_arr))]
    } else {
        [{ x: i64_field_or(doc, "x", 0), y: i64_field_or(doc, "y", 0) }]
    }
}

# --- Shared helpers --------------------------------------------------------

normalize_shape : Str -> Str
normalize_shape = |s| match s {
    "rect" => "rect"
    "circle" => "circle"
    "text" => "text"
    _ => "line"
}

has_stroke : List(Stroke), Str -> Bool
has_stroke = |strokes, id| List.any(strokes, |s| s.id == id)

find_stroke : List(Stroke), Str -> Try(Stroke, [NotFound])
find_stroke = |strokes, id| match List.find_first(strokes, |s| s.id == id) {
    Ok(found) => Ok(found)
    Err(_) => Err(NotFound)
}

append_if_nonempty : List(Str), Str -> List(Str)
append_if_nonempty = |xs, s| if s == "" { xs } else { List.append(xs, s) }

as_str_or_empty : RocJson -> Str
as_str_or_empty = |val| match RocJson.as_string(val) {
    Ok(s) => s
    Err(_) => ""
}

as_i64_or : RocJson, I64 -> I64
as_i64_or = |val, fallback| match RocJson.as_number(val) {
    Ok(s) => parse_i64_or(s, fallback)
    Err(_) => fallback
}

i64_field_or : RocJson, Str, I64 -> I64
i64_field_or = |val, key, fallback| as_i64_or(RocJson.get_or_null(val, key), fallback)

parse_i64_or : Str, I64 -> I64
parse_i64_or = |s, fallback| match I64.from_str(s) {
    Ok(n) => n
    Err(_) => fallback
}


# --- Arcade challenge: geometry over this app's own shapes -----------------
# Rects default 40x30 and circles r=15 in the renderers above; rounds scale
# from small rect/line maths up to those exact defaults, then combine them.

bool_j : Bool -> Str
bool_j = |b| if b { "true" } else { "false" }

is_tool_cmd : Str -> Bool
is_tool_cmd = |c|
    c == "rect" or c == "line" or c == "circle" or c == "text" or c == "svg"
    or c == "list" or c == "undo" or c == "copy" or c == "reset" or c == "clear"

ch_prompt : U64 -> Str
ch_prompt = |r| match r {
    1 => "Rect 12x8: perimeter?"
    2 => "Rect 12x8: area?"
    3 => "Line (0,0)-(6,8): length?"
    4 => "Circle r=15: diameter?"
    5 => "Circle r=15, pi=3: circumference?"
    6 => "Default rect 40x30: area?"
    7 => "Line (0,0)-(30,40): length?"
    _ => "Rect 40x30 perimeter + circle r=15 diameter?"
}

ch_hint_text : U64 -> Str
ch_hint_text = |r| match r {
    1 => "perimeter = 2*(w+h)"
    2 => "area = w*h"
    3 => "3-4-5 triangle, scaled x2"
    4 => "diameter = 2*r"
    5 => "circumference = 2*pi*r, pi=3"
    6 => "area = 40*30"
    7 => "3-4-5 triangle, scaled x10"
    _ => "2*(40+30) plus 2*15"
}

ch_answer : U64 -> I64
ch_answer = |r| match r {
    1 => 2 * (12 + 8)
    2 => 12 * 8
    3 => 10
    4 => 2 * 15
    5 => 2 * 3 * 15
    6 => 40 * 30
    7 => 50
    _ => 2 * (40 + 30) + 2 * 15
}

ch_grade : U64 -> Str
ch_grade = |score|
    if score >= 1800 {
        "S"
    } else if score >= 1400 {
        "A"
    } else if score >= 900 {
        "B"
    } else {
        "C"
    }

ch_hud : Model -> Str
ch_hud = |m|
    "goal: 8 geometry rounds score=${U64.to_str(m.ch_score)} round=${U64.to_str(m.ch_round)}/8 streak=${U64.to_str(m.ch_streak)} lives=${U64.to_str(m.ch_lives)} tries=${U64.to_str(m.ch_tries)}"

ch_danger : Model -> Str
ch_danger = |m|
    if m.ch_state == "playing" and (m.ch_lives == 1 or m.ch_tries == 1) {
        " DANGER: last ${if m.ch_lives == 1 { "life" } else { "try" }}!"
    } else {
        ""
    }

ch_line : Model -> Str
ch_line = |m|
    if !m.ch_on {
        "Type challenge to play. Tool works as usual."
    } else if m.ch_state == "playing" {
        "R${U64.to_str(m.ch_round)}/8 ${ch_prompt(m.ch_round)}${ch_danger(m)}"
    } else {
        m.ch_msg
    }

ch_reply : Model -> Model
ch_reply = |m| { ..m, stdio_reply: "${ch_hud(m)} | ${ch_line(m)}" }

ch_start : Model -> Model
ch_start = |m|
    ch_reply({
        ..m,
        ch_on: Bool.True,
        ch_round: 1,
        ch_score: 0,
        ch_lives: 3,
        ch_tries: 3,
        ch_streak: 0,
        ch_state: "playing",
        ch_msg: "",
        ch_pick: 0,
        ch_hinted: Bool.False,
    })

ch_off : Model -> Model
ch_off = |m|
    {
        ..m,
        ch_on: Bool.False,
        ch_round: 0,
        ch_state: "off",
        ch_msg: "",
        stdio_reply: "CHALLENGE OFF score=${U64.to_str(m.ch_score)} tool restored",
    }

ch_challenge_cmd : Model, _ -> Model
ch_challenge_cmd = |m, cmd|
    arg = Line.arg(cmd, 0) ?? ""
    if arg == "off" or arg == "quit" {
        ch_off(m)
    } else {
        ch_start(m)
    }

ch_pick_cmd : Model, I64 -> Model
ch_pick_cmd = |m, delta|
    if m.ch_state != "playing" {
        { ..m, stdio_reply: "ERR: no active round (challenge to start)" }
    } else {
        p = m.ch_pick + delta
        { ..m, ch_pick: p, stdio_reply: "PICK ${I64.to_str(p)} (answer to submit)" }
    }

ch_pick_set_cmd : Model, _ -> Model
ch_pick_set_cmd = |m, cmd|
    match I64.from_str(Line.arg(cmd, 0) ?? "") {
        Ok(n) =>
            if m.ch_state != "playing" {
                { ..m, stdio_reply: "ERR: no active round (challenge to start)" }
            } else {
                { ..m, ch_pick: n, stdio_reply: "PICK ${I64.to_str(n)} (answer to submit)" }
            }
        Err(_) => { ..m, stdio_reply: "ERR: pick <n>" }
    }

ch_answer_cmd : Model, _ -> Model
ch_answer_cmd = |m, cmd|
    arg = Line.arg(cmd, 0) ?? ""
    if arg == "" {
        ch_guess(m, m.ch_pick)
    } else match I64.from_str(arg) {
        Ok(n) => ch_guess(m, n)
        Err(_) => { ..m, stdio_reply: "ERR: answer <n>" }
    }

ch_guess : Model, I64 -> Model
ch_guess = |m, guess|
    if m.ch_state != "playing" {
        { ..m, stdio_reply: "ERR: no active round (challenge/next)" }
    } else if guess == ch_answer(m.ch_round) {
        pts = 100 + 25 * (m.ch_round - 1) + 10 * (m.ch_tries - 1) + 20 * m.ch_streak
        m1 = { ..m, ch_score: m.ch_score + pts, ch_streak: m.ch_streak + 1 }
        if m.ch_round >= 8 {
            msg = "*** YOU WIN! score=${U64.to_str(m1.ch_score)} grade ${ch_grade(m1.ch_score)} ***"
            ch_reply({ ..m1, ch_state: "won", ch_msg: msg })
        } else {
            msg = "CORRECT +${U64.to_str(pts)}! next = harder round."
            ch_reply({ ..m1, ch_state: "won-round", ch_msg: msg })
        }
    } else {
        dir = if guess > ch_answer(m.ch_round) { "too high" } else { "too low" }
        tries = m.ch_tries - 1
        if tries > 0 {
            m1 = { ..m, ch_tries: tries, ch_streak: 0, ch_msg: "WRONG: ${dir}." }
            ch_reply(m1)
        } else {
            lives = m.ch_lives - 1
            if lives == 0 {
                msg = "*** GAME OVER round ${U64.to_str(m.ch_round)} score=${U64.to_str(m.ch_score)} grade ${ch_grade(m.ch_score)} ***"
                ch_reply({ ..m, ch_tries: 0, ch_lives: 0, ch_streak: 0, ch_state: "lost", ch_msg: msg })
            } else {
                msg = "OUT OF TRIES (${dir}). next = retry round."
                m1 = { ..m, ch_tries: 0, ch_lives: lives, ch_streak: 0, ch_state: "lost-round", ch_msg: msg }
                { ..m1, stdio_reply: "${ch_hud(m1)} | ${msg}${if lives == 1 { " DANGER: last life!" } else { "" }}" }
            }
        }
    }

ch_hint_cmd : Model -> Model
ch_hint_cmd = |m|
    if m.ch_state != "playing" {
        { ..m, stdio_reply: "ERR: no active round (challenge to start)" }
    } else if m.ch_hinted {
        { ..m, stdio_reply: "HINT (paid): ${ch_hint_text(m.ch_round)}" }
    } else {
        cost = if m.ch_score >= 30 { 30 } else { m.ch_score }
        m1 = { ..m, ch_score: m.ch_score - cost, ch_hinted: Bool.True }
        { ..m1, stdio_reply: "HINT -${U64.to_str(cost)}: ${ch_hint_text(m.ch_round)} score=${U64.to_str(m1.ch_score)}" }
    }

ch_next_cmd : Model -> Model
ch_next_cmd = |m|
    if m.ch_state == "won-round" {
        ch_reply({ ..m, ch_round: m.ch_round + 1, ch_tries: 3, ch_pick: 0, ch_hinted: Bool.False, ch_state: "playing", ch_msg: "" })
    } else if m.ch_state == "lost-round" {
        ch_reply({ ..m, ch_tries: 3, ch_pick: 0, ch_hinted: Bool.False, ch_state: "playing", ch_msg: "" })
    } else if m.ch_state == "won" or m.ch_state == "lost" {
        ch_start(m)
    } else if m.ch_state == "playing" {
        { ..m, stdio_reply: "ERR: finish this round first (answer/hint)" }
    } else {
        ch_start(m)
    }

# --- Expect tests ----------------------------------------------------------

expect {
    m0 = update(init(1), 1, "{\"kind\":\"BeginDraft\",\"x\":10,\"y\":20}")
    m1 = update(m0, 1, "{\"kind\":\"AppendDraftVertices\",\"x\":15,\"y\":25}")
    m2 = update(m1, 1, "{\"kind\":\"ConfirmStroke\",\"id\":\"A.1\",\"event\":\"add1\",\"instrument\":\"mouse\"}")
    m3 = update(m2, 1, "{\"kind\":\"UndoOwnStroke\",\"id\":\"A.1\",\"event\":\"u1\"}")
    m4 = update(m3, 1, "{\"kind\":\"Redeliver\",\"ref\":\"u1\"}")
    m5 = update(m4, 1, "{\"kind\":\"CopyOwnStroke\",\"id\":\"A.2\",\"copy_of\":\"A.1\",\"event\":\"copy1\"}")
    m0.outcome == "preview-only"
    and List.is_empty(m1.strokes)
    and m2.outcome == "confirmed"
    and m3.outcome == "undone"
    and m4.outcome == "already-folded"
    and m5.outcome == "copied"
    and List.len(List.keep_if(m5.strokes, |s| s.alive)) == 1
}

expect {
    m0 = update(init(1), 1, "{\"kind\":\"BeginDraft\",\"x\":5,\"y\":6}")
    m1 = update(m0, 1, "{\"kind\":\"ConfirmStroke\",\"id\":\"A.1\",\"event\":\"add1\",\"instrument\":\"stylus\",\"pressure\":750}")
    m2 = update(m1, 2, "{\"kind\":\"UndoOwnStroke\",\"id\":\"A.1\",\"event\":\"steal-u1\"}")
    m2.outcome == "refused-author"
    and List.len(List.keep_if(m2.strokes, |s| s.alive)) == 1
    and Str.contains(records(m2), "\"pressure\":[750]")
}

expect {
    m0 = stdio_update(stdio_init(0), "rect r1 10 20")
    m1 = stdio_update(m0, "circle c1 50 60")
    m2 = stdio_update(m1, "text t1 5 5 Hello")
    svg = svg_render(m2)
    scr = screen_render(m2)
    Str.contains(svg, "<rect") and Str.contains(svg, "<circle") and Str.contains(svg, "<text") and Str.contains(scr, "\"kind\":\"screen\"")
}

expect {
    m0 = update(init(1), 1, "{\"kind\":\"BeginDraft\",\"x\":1,\"y\":2}")
    restored = restore(snapshot(m0))
    !restored.draft_active and restore("bad").outcome == "init"
}

# Interactive help/usage enumerate real commands, reset/clear return init(0), invalid command reports error.
expect {
    m1 = stdio_update(stdio_update(init(0), "rect r1 10 20"), "circle c1 50 60")
    helped = stdio_update(m1, "help")
    used = stdio_update(m1, "usage")
    bad = stdio_update(m1, "bogus")
    Str.starts_with(stdio_view(helped), "COMMANDS:")
    and Str.contains(stdio_view(helped), "rect|line|circle|text")
    and Str.contains(stdio_view(helped), "reset")
    and Str.contains(stdio_view(helped), "clear")
    and stdio_view(used) == stdio_view(helped)
    and List.len(helped.strokes) == 2
    and stdio_update(m1, "reset") == init(0)
    and stdio_update(m1, "clear") == init(0)
    and Str.starts_with(stdio_view(bad), "ERR:")
}

# Challenge: full winning run (answers derived from the shapes' own maths).
expect {
    a = stdio_update(init(0), "challenge")
    b = stdio_update(a, "answer 40")
    c = stdio_update(stdio_update(b, "next"), "answer 96")
    d = stdio_update(stdio_update(c, "next"), "answer 10")
    e = stdio_update(stdio_update(d, "next"), "answer 30")
    f = stdio_update(stdio_update(e, "next"), "answer 90")
    g = stdio_update(stdio_update(f, "next"), "answer 1200")
    h = stdio_update(stdio_update(g, "next"), "answer 50")
    w = stdio_update(stdio_update(h, "next"), "answer 170")
    a.ch_state == "playing" and b.ch_state == "won-round"
    and w.ch_state == "won" and w.ch_score == 2220 and w.ch_streak == 8
    and Str.contains(w.stdio_reply, "YOU WIN") and Str.contains(w.stdio_reply, "grade S")
    and Str.contains(view(w), "[Challenge] [Hint] [Next] [Help]")
    and Str.contains(records(w), "\"score\":2220")
}

# Challenge: losing run burns 3 lives, DANGER on the last, next retries.
expect {
    a = stdio_update(init(0), "challenge")
    b = stdio_update(stdio_update(stdio_update(a, "answer 1"), "answer 2"), "answer 3")
    c = stdio_update(b, "next")
    d = stdio_update(stdio_update(stdio_update(c, "answer 1"), "answer 2"), "answer 3")
    e = stdio_update(d, "next")
    f = stdio_update(stdio_update(stdio_update(e, "answer 1"), "answer 2"), "answer 3")
    b.ch_state == "lost-round" and b.ch_lives == 2 and c.ch_round == 1 and c.ch_tries == 3
    and d.ch_lives == 1 and Str.contains(d.stdio_reply, "DANGER")
    and f.ch_state == "lost" and Str.contains(f.stdio_reply, "GAME OVER")
}

# Challenge: hint costs 30 once; next escalates; next mid-round refused.
expect {
    a = stdio_update(init(0), "challenge")
    refused = stdio_update(a, "next")
    b = stdio_update(a, "answer 40")
    c = stdio_update(b, "next")
    h1 = stdio_update(c, "hint")
    h2 = stdio_update(h1, "hint")
    refused.ch_round == 1 and c.ch_round == 2
    and Str.contains(c.stdio_reply, "area")
    and b.ch_score == 120 and h1.ch_score == 90 and h2.ch_score == 90
}

# Challenge: too-high/low, bare number, +/- pick, tool locked mid-round.
expect {
    a = stdio_update(stdio_update(init(0), "rect r1 10 20"), "challenge")
    locked = stdio_update(a, "svg")
    hi = stdio_update(a, "answer 999")
    lo = stdio_update(hi, "1")
    p = stdio_update(stdio_update(stdio_update(stdio_update(lo, "+"), "+"), "+"), "+")
    ok = stdio_update(p, "answer")
    List.len(locked.strokes) == 1 and Str.contains(locked.stdio_reply, "LOCKED")
    and Str.contains(hi.stdio_reply, "too high") and Str.contains(lo.stdio_reply, "too low")
    and p.ch_pick == 40 and ok.ch_state == "won-round"
    and stdio_update(ok, "challenge off").ch_on == Bool.False
    and List.len(stdio_update(ok, "quit").strokes) == 1
}

# Challenge: snapshot round-trip, legacy restore off, idle byte-identical.
expect {
    a = stdio_update(stdio_update(init(0), "challenge"), "answer 40")
    r = restore(snapshot(a))
    legacy = restore("{\"v\":\"SKT1\",\"outcome\":\"init\",\"folded\":[],\"strokes\":[]}")
    r.ch_on and r.ch_round == 1 and r.ch_score == 120 and r.ch_state == "won-round"
    and !legacy.ch_on and legacy.ch_state == "off"
    and snapshot(init(0)) == "{\"v\":\"SKT1\",\"outcome\":\"init\",\"folded\":[],\"strokes\":[]}"
}
