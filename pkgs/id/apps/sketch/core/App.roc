import lib.Line
import lib.RocJson
import lib.Screen
import lib.Ui
import primitives.OptionalCap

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
## - Arcade quarter: copy-the-target challenge (`challenge`/`check`/`hint`/`next`
##   stdio, `ChallengeStart`/`ChallengeCheck`/`ChallengeHint`/`ChallengeNext`
##   JSON). Five escalating rounds (tolerance 25 -> 5), score/streak/lives,
##   DANGER on the last life, win/lose + grade. The canvas tool is preserved:
##   starting a challenge never clears existing strokes, and only strokes drawn
##   after the round starts count toward the target.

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
    ch_status : Str,
    ch_round : U64,
    ch_score : I64,
    ch_streak : U64,
    ch_lives : I64,
    ch_since : U64,
    ch_hint : Bool,
    ch_hints : U64,
    ch_message : Str,
    ch_grade : Str,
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
    ch_status: "idle",
    ch_round: 0,
    ch_score: 0,
    ch_streak: 0,
    ch_lives: 3,
    ch_since: 0,
    ch_hint: Bool.False,
    ch_hints: 0,
    ch_message: "type challenge to copy the target",
    ch_grade: "-",
}

stdio_init : U64 -> Model
stdio_init = |seed| init(seed)

# --- WASM / World update ---------------------------------------------------

update : Model, U64, Str -> Model
update = |model, pid, ev|
    if pid != 0 and Line.parse_line(ev).command == "geometry" {
        { ..model, stdio_reply: practice_reply(ev) }
    } else if pid == 0 {
        model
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
        } else if kind == "ChallengeStart" {
            challenge_start(model)
        } else if kind == "ChallengeCheck" {
            challenge_check(model)
        } else if kind == "ChallengeHint" {
            challenge_hint(model)
        } else if kind == "ChallengeNext" {
            challenge_next(model)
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
    match cmd.command {
        "geometry" => { ..model, stdio_reply: practice_reply(raw_line) }
        "" => model
        "quit" => { ..model, stdio_reply: "BYE" }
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
        "challenge" => challenge_start(model)
        "check" => challenge_check(model)
        "hint" => challenge_hint(model)
        "next" => challenge_next(model)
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
        _ => { ..model, stdio_reply: "ERR: unknown_command" }
    }
}

help_text : Str
help_text = "COMMANDS: geometry <round> [number or hint] | rect|line|circle|text <id> <x> <y> [label] | undo <id> | copy <new> <old> | challenge | check | hint | next | svg | list | reset | clear | help | usage | quit"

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


# --- Arcade quarter: copy-the-target challenge -----------------------------
# Targets escalate: shape cycles and placement tolerance shrinks 25 -> 5.
# Only strokes appended at/after ch_since (round start) can satisfy a target,
# so pre-challenge canvas work is preserved but cannot be replayed as a copy.

target_shape : U64 -> Str
target_shape = |round| match round {
    1 => "rect"
    2 => "circle"
    3 => "line"
    4 => "text"
    _ => "rect"
}

target_x : U64 -> I64
target_x = |round| match round {
    1 => 40
    2 => 80
    3 => 120
    4 => 160
    _ => 200
}

target_y : U64 -> I64
target_y = |round| match round {
    1 => 40
    2 => 60
    3 => 80
    4 => 100
    _ => 120
}

target_tol : U64 -> I64
target_tol = |round| match round {
    1 => 25
    2 => 20
    3 => 15
    4 => 10
    _ => 5
}

round_i64 : U64 -> I64
round_i64 = |round| match round {
    1 => 1
    2 => 2
    3 => 3
    4 => 4
    _ => 5
}

streak_i64 : U64 -> I64
streak_i64 = |n| match n {
    0 => 0
    1 => 1
    2 => 2
    3 => 3
    4 => 4
    _ => 5
}

abs_i64 : I64 -> I64
abs_i64 = |n| if n < 0 { 0 - n } else { n }

danger_text : Model -> Str
danger_text = |model| if model.ch_status == "playing" and model.ch_lives == 1 { " DANGER: last life!" } else { "" }

challenge_banner : Model -> Str
challenge_banner = |model|
    "CHALLENGE status=${model.ch_status} round=${U64.to_str(model.ch_round)}/5 target=${target_shape(model.ch_round)} near=${I64.to_str(target_x(model.ch_round))},${I64.to_str(target_y(model.ch_round))} tol=${I64.to_str(target_tol(model.ch_round))} score=${I64.to_str(model.ch_score)} streak=${U64.to_str(model.ch_streak)} lives=${I64.to_str(model.ch_lives)} grade=${model.ch_grade}${danger_text(model)} ${model.ch_message}"

challenge_start : Model -> Model
challenge_start = |model| {
    m1 = {
        ..model,
        ch_status: "playing",
        ch_round: 1,
        ch_score: 0,
        ch_streak: 0,
        ch_lives: 3,
        ch_since: List.len(model.strokes),
        ch_hint: Bool.False,
        ch_hints: 0,
        ch_message: "copy the target, then check (hint reveals exact spot, -25)",
        ch_grade: "-",
        outcome: "challenge",
    }
    { ..m1, stdio_reply: challenge_banner(m1) }
}

# A fresh alive stroke of the target shape whose first point is within tol.
challenge_matched : Model -> Bool
challenge_matched = |model|
    List.any(
        List.fold_with_index(model.strokes, [], |acc, s, idx| if idx >= model.ch_since and s.alive { List.append(acc, s) } else { acc }),
        |s| {
            p0 = List.get(s.points, 0) ?? { x: 0, y: 0 }
            s.shape == target_shape(model.ch_round)
            and abs_i64(p0.x - target_x(model.ch_round)) <= target_tol(model.ch_round)
            and abs_i64(p0.y - target_y(model.ch_round)) <= target_tol(model.ch_round)
        },
    )

challenge_fresh_count : Model -> U64
challenge_fresh_count = |model|
    List.len(List.fold_with_index(model.strokes, [], |acc, s, idx| if idx >= model.ch_since and s.alive { List.append(acc, s) } else { acc }))

challenge_grade : Model -> Str
challenge_grade = |model|
    if model.ch_lives >= 3 and model.ch_hints == 0 {
        "S"
    } else if model.ch_lives >= 3 {
        "A"
    } else if model.ch_lives == 2 {
        "B"
    } else if model.ch_lives == 1 {
        "C"
    } else {
        "F"
    }

challenge_check : Model -> Model
challenge_check = |model|
    if model.ch_status != "playing" {
        m1 = { ..model, outcome: "refused", ch_message: "no round in play; type challenge" }
        { ..m1, stdio_reply: "ERR: no_round ${challenge_banner(m1)}" }
    } else if challenge_matched(model) {
        gained_raw = 100 * round_i64(model.ch_round) + 10 * streak_i64(model.ch_streak) - (if model.ch_hint { 25 } else { 0 })
        gained = if gained_raw < 10 { 10 } else { gained_raw }
        won = model.ch_round >= 5
        m1 = {
            ..model,
            ch_status: if won { "won" } else { "round-won" },
            ch_score: model.ch_score + gained,
            ch_streak: model.ch_streak + 1,
            ch_message: if won { "YOU WIN! final copy nailed; type challenge to play again" } else { "copy accepted +${I64.to_str(gained)}; type next" },
            outcome: if won { "challenge-won" } else { "challenge-round-won" },
        }
        m2 = { ..m1, ch_grade: if won { challenge_grade(m1) } else { m1.ch_grade } }
        { ..m2, stdio_reply: challenge_banner(m2) }
    } else {
        lives = model.ch_lives - 1
        lost = lives <= 0
        why = if challenge_fresh_count(model) == 0 { "nothing drawn this round" } else { "no fresh ${target_shape(model.ch_round)} within tol of the target" }
        m1 = {
            ..model,
            ch_status: if lost { "lost" } else { "playing" },
            ch_lives: lives,
            ch_streak: 0,
            ch_message: if lost { "GAME OVER: ${why}; type challenge to retry" } else { "miss: ${why}; draw again and check" },
            ch_grade: if lost { "F" } else { model.ch_grade },
            outcome: if lost { "challenge-lost" } else { "challenge-miss" },
        }
        { ..m1, stdio_reply: challenge_banner(m1) }
    }

challenge_hint : Model -> Model
challenge_hint = |model|
    if model.ch_status != "playing" {
        m1 = { ..model, outcome: "refused", ch_message: "no round in play; type challenge" }
        { ..m1, stdio_reply: "ERR: no_round ${challenge_banner(m1)}" }
    } else if model.ch_hint {
        { ..model, stdio_reply: "HINT already used: draw ${target_shape(model.ch_round)} at exactly ${I64.to_str(target_x(model.ch_round))},${I64.to_str(target_y(model.ch_round))} ${challenge_banner(model)}" }
    } else {
        m1 = {
            ..model,
            ch_hint: Bool.True,
            ch_hints: model.ch_hints + 1,
            ch_message: "hint: draw ${target_shape(model.ch_round)} at exactly ${I64.to_str(target_x(model.ch_round))},${I64.to_str(target_y(model.ch_round))} (-25 on this round)",
            outcome: "challenge-hint",
        }
        { ..m1, stdio_reply: challenge_banner(m1) }
    }

challenge_next : Model -> Model
challenge_next = |model|
    if model.ch_status != "round-won" {
        m1 = { ..model, outcome: "refused", ch_message: "next needs a cleared round first" }
        { ..m1, stdio_reply: "ERR: next_refused ${challenge_banner(m1)}" }
    } else {
        m1 = {
            ..model,
            ch_status: "playing",
            ch_round: model.ch_round + 1,
            ch_since: List.len(model.strokes),
            ch_hint: Bool.False,
            ch_message: "new target: copy it, then check",
            outcome: "challenge",
        }
        { ..m1, stdio_reply: challenge_banner(m1) }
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
                Ui.section("Vector Strokes", [Ui.table_with_caps("Committed", Ui.default_table_caps, List.concat([header_row], stroke_rows))]),
                Ui.section("Tombstones", [Ui.list("unordered", tomb_items)]),
                Ui.section("Challenge", [Ui.note(challenge_banner(model))]),
                Ui.section("Geometry", [Ui.note(practice_view(model))]),
                Ui.section("Buttons", [Ui.note("Buttons: [challenge] [check] [hint] [next] [rect] [line] [circle] [text] [undo] [copy] [svg] [list] [reset]")]),
                Ui.section("SVG Preview", [Ui.note(svg_render(model))]),
                Ui.status_bar_text(
                    "sketch",
                    "visible=${U64.to_str(List.len(vis))} tombstones=${U64.to_str(List.len(tombs))} outcome=${model.outcome} challenge=${model.ch_status} round=${U64.to_str(model.ch_round)}/5 score=${I64.to_str(model.ch_score)} streak=${U64.to_str(model.ch_streak)} lives=${I64.to_str(model.ch_lives)} grade=${model.ch_grade}${danger_text(model)}",
                ),
            ]),
        ]),
        [
            Ui.action("geometry", "geometry", "geometry"),
            Ui.action("challenge", "challenge", "Challenge"),
            Ui.action("check", "check", "Check"),
            Ui.action("hint", "hint", "Hint"),
            Ui.action("next", "next", "Next"),
            Ui.action("rect", "rect", "Rect"),
            Ui.action("line", "line", "Line"),
            Ui.action("circle", "circle", "Circle"),
            Ui.action("text", "text", "Text"),
            Ui.action("confirm", "confirm_stroke", "Confirm"),
            Ui.action("undo", "undo_own", "Undo"),
            Ui.action("copy", "copy", "Copy"),
            Ui.action("svg", "svg", "SVG"),
            Ui.action("list", "list", "List"),
            Ui.action("reset", "reset", "Reset"),
        ],
    )
    Ui.render_json(doc)
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

# --- Records, Wants, Snapshot / Restore ------------------------------------

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

records : Model -> Str
records = |model| {
    vis = List.keep_if(model.strokes, |s| s.alive)
    tombs = List.keep_if(model.strokes, |s| !s.alive)
    vis_j = Str.join_with(List.map(vis, encode_stroke_record), ",")
    tomb_j = Str.join_with(List.map(tombs, |s| Line.json_quote(s.id)), ",")
    "{\"visible_strokes\":[${vis_j}],\"tombstones\":[${tomb_j}],\"outcome\":${Line.json_quote(model.outcome)},\"challenge\":{\"status\":${Line.json_quote(model.ch_status)},\"round\":${U64.to_str(model.ch_round)},\"score\":${I64.to_str(model.ch_score)},\"streak\":${U64.to_str(model.ch_streak)},\"lives\":${I64.to_str(model.ch_lives)},\"grade\":${Line.json_quote(model.ch_grade)},\"danger\":${if model.ch_status == "playing" and model.ch_lives == 1 { "true" } else { "false" }}}}"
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
    ch_j = "{\"status\":${Line.json_quote(model.ch_status)},\"round\":${U64.to_str(model.ch_round)},\"score\":${I64.to_str(model.ch_score)},\"streak\":${U64.to_str(model.ch_streak)},\"lives\":${I64.to_str(model.ch_lives)},\"since\":${U64.to_str(model.ch_since)},\"hint\":${if model.ch_hint { "true" } else { "false" }},\"hints\":${U64.to_str(model.ch_hints)},\"message\":${Line.json_quote(model.ch_message)},\"grade\":${Line.json_quote(model.ch_grade)}}"
    "{\"v\":\"SKT1\",\"outcome\":${Line.json_quote(model.outcome)},\"folded\":[${folded_j}],\"strokes\":[${strokes_j}],\"ch\":${ch_j}}"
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
            ch = RocJson.get_or_null(doc, "ch")
            ch_status = RocJson.get_string_or(ch, "status", "")
            {
                draft_active: Bool.False,
                draft_owner: 0,
                draft_points: [],
                strokes: strokes,
                folded: folded,
                outcome: RocJson.get_string_or(doc, "outcome", ""),
                stdio_reply: "READY sketch",
                ch_status: if ch_status == "" { "idle" } else { ch_status },
                ch_round: RocJson.get_number_u64_or(ch, "round", 0),
                ch_score: i64_field_or(ch, "score", 0),
                ch_streak: RocJson.get_number_u64_or(ch, "streak", 0),
                ch_lives: i64_field_or(ch, "lives", 3),
                ch_since: RocJson.get_number_u64_or(ch, "since", 0),
                ch_hint: RocJson.get_bool_or(ch, "hint", Bool.False),
                ch_hints: RocJson.get_number_u64_or(ch, "hints", 0),
                ch_message: RocJson.get_string_or(ch, "message", ""),
                ch_grade: if RocJson.get_string_or(ch, "grade", "") == "" { "-" } else { RocJson.get_string_or(ch, "grade", "") },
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

# Challenge win playthrough: copy all five escalating targets to completion.
expect {
    m0 = stdio_update(init(0), "challenge")
    m1 = stdio_update(stdio_update(m0, "rect w1 40 40"), "check")
    m2 = stdio_update(m1, "next")
    m3 = stdio_update(stdio_update(m2, "circle w2 80 60"), "check")
    m4 = stdio_update(m3, "next")
    m5 = stdio_update(stdio_update(m4, "line w3 120 80"), "check")
    m6 = stdio_update(m5, "next")
    m7 = stdio_update(stdio_update(m6, "text w4 160 100 Hi"), "check")
    m8 = stdio_update(m7, "next")
    m9 = stdio_update(stdio_update(m8, "rect w5 200 120"), "check")
    m0.ch_status == "playing" and m1.ch_status == "round-won" and m2.ch_round == 2
    and m9.ch_status == "won" and m9.ch_grade == "S" and m9.ch_streak == 5
    and m9.ch_lives == 3 and m9.ch_score == 1600
    and Str.contains(stdio_view(m9), "YOU WIN")
    and Str.contains(stdio_view(stdio_update(m9, "next")), "ERR:")
}

# Challenge lose playthrough: three empty checks burn lives, DANGER at one.
expect {
    m0 = stdio_update(init(0), "challenge")
    m1 = stdio_update(m0, "check")
    m2 = stdio_update(m1, "check")
    m3 = stdio_update(m2, "check")
    m1.ch_lives == 2 and m2.ch_lives == 1
    and Str.contains(stdio_view(m2), "DANGER")
    and Str.contains(view(m2), "DANGER")
    and m3.ch_status == "lost" and m3.ch_grade == "F" and m3.ch_lives == 0
    and Str.contains(stdio_view(m3), "GAME OVER")
    and stdio_update(m3, "challenge").ch_status == "playing"
}

# Hint reveals the exact spot at a score cost; wrong shape misses, then copy lands.
expect {
    m0 = stdio_update(init(0), "challenge")
    m1 = stdio_update(m0, "hint")
    m2 = stdio_update(stdio_update(m1, "circle wrong 40 40"), "check")
    m3 = stdio_update(stdio_update(m2, "rect right 40 40"), "check")
    Str.contains(stdio_view(m1), "exactly 40,40")
    and m2.ch_lives == 2 and m2.ch_streak == 0 and m2.ch_status == "playing"
    and m3.ch_status == "round-won" and m3.ch_score == 75
    and stdio_update(m3, "next").ch_round == 2
}

# Snapshot round-trips challenge state; legacy SKT1 (no ch) restores idle.
expect {
    m0 = stdio_update(stdio_update(stdio_update(init(0), "challenge"), "rect s1 40 40"), "check")
    restored = restore(snapshot(m0))
    legacy = restore("{\"v\":\"SKT1\",\"outcome\":\"confirmed\",\"folded\":[],\"strokes\":[]}")
    restored.ch_status == "round-won" and restored.ch_score == m0.ch_score
    and restored.ch_round == 1 and restored.ch_lives == 3
    and List.len(restored.strokes) == 1
    and legacy.ch_status == "idle" and legacy.ch_lives == 3 and legacy.outcome == "confirmed"
}

# Tool preserved: pre-challenge strokes survive and cannot satisfy a target;
# declared button row + actions are present in the semantic view.
expect {
    m0 = stdio_update(init(0), "rect pre 40 40")
    m1 = stdio_update(m0, "challenge")
    m2 = stdio_update(m1, "check")
    v = view(m1)
    List.len(List.keep_if(m2.strokes, |s| s.alive)) == 1
    and m2.ch_lives == 2
    and Str.contains(v, "[challenge]") and Str.contains(v, "[check]")
    and Str.contains(v, "[hint]") and Str.contains(v, "[next]")
    and Str.contains(records(m1), "\"challenge\"")
}

# JSON challenge events drive the same engine as stdio.
expect {
    m0 = update(init(1), 7, "{\"kind\":\"ChallengeStart\"}")
    m1 = update(m0, 7, "{\"kind\":\"AddShape\",\"id\":\"j1\",\"shape\":\"rect\",\"x\":40,\"y\":40}")
    m2 = update(m1, 7, "{\"kind\":\"ChallengeCheck\"}")
    m3 = update(m2, 7, "{\"kind\":\"ChallengeNext\"}")
    m4 = update(m3, 7, "{\"kind\":\"ChallengeHint\"}")
    m0.ch_status == "playing" and m2.ch_status == "round-won"
    and m3.ch_round == 2 and m4.ch_hint
    and Str.contains(stdio_view(m4), "exactly 80,60")
}

practice_prompt : U64 -> Str
practice_prompt = |r| match r {
    1 => "Rect 12x8: perimeter?"
    2 => "Rect 12x8: area?"
    3 => "Line (0,0)-(6,8): length?"
    4 => "Circle r=15: diameter?"
    5 => "Circle r=15, pi=3: circumference?"
    6 => "Default rect 40x30: area?"
    7 => "Line (0,0)-(30,40): length?"
    _ => "Rect 40x30 perimeter + circle r=15 diameter?"
}

practice_hint : U64 -> Str
practice_hint = |r| match r {
    1 => "perimeter = 2*(w+h)"
    2 => "area = w*h"
    3 => "3-4-5 triangle, scaled x2"
    4 => "diameter = 2*r"
    5 => "circumference = 2*pi*r, pi=3"
    6 => "area = 40*30"
    7 => "3-4-5 triangle, scaled x10"
    _ => "2*(40+30) plus 2*15"
}

practice_answer : U64 -> U64
practice_answer = |r| match r {
    1 => 2 * (12 + 8)
    2 => 12 * 8
    3 => 10
    4 => 2 * 15
    5 => 2 * 3 * 15
    6 => 40 * 30
    7 => 50
    _ => 2 * (40 + 30) + 2 * 15
}


practice_reply : Str -> Str
practice_reply = |line| {
    parsed = Line.parse_line(line)
    choice = Line.arg(parsed, 1) ?? ""
    match U64.from_str(Line.arg(parsed, 0) ?? "1") {
        Ok(q) if q >= 1 and q <= 8 and (Line.arg(parsed, 2) ?? "") == "" => {
            prompt = "Practice ${q.to_str()}/8  ${practice_prompt(q)}"
            if choice == "" { "${prompt}  Try geometry ${q.to_str()} <answer> or geometry ${q.to_str()} hint" }
            else if choice == "hint" { "${prompt}  Hint: ${practice_hint(q)}" }
            else {
                match U64.from_str(choice) {
                    Ok(guess) if guess == practice_answer(q) =>
                        if q == 8 { "Practice correct! Final question. Replay with geometry 1" }
                        else { "Practice correct! Next: geometry ${(q + 1).to_str()}" }
                    Ok(guess) => if guess < practice_answer(q) { "${prompt}  Too low" } else { "${prompt}  Too high" }
                    Err(_) => "Practice needs a number or hint"
                }
            }
        }
        _ => "Practice usage: geometry 1-8 [number or hint]"
    }
}

practice_view : Model -> Str
practice_view = |model|
    if Str.starts_with(model.stdio_reply, "Practice ") { model.stdio_reply } else { "Practice: geometry 1-8 [number or hint]" }

expect {
    before = init(0)
    after = update(before, 1, "geometry 1 hint")
    Str.contains(view(after), "Hint:") and Str.contains(stdio_view(stdio_update(before, "geometry 0")), "usage")
    and Str.contains(practice_reply("geometry 1 0"), "Too low")
    and Str.contains(practice_reply("geometry 1 999"), "Too high")
    and after.strokes == before.strokes and after.ch_status == before.ch_status
}
expect Str.contains(practice_reply("geometry 1 40"), "correct!")
expect Str.contains(practice_reply("geometry 2 96"), "correct!")
expect Str.contains(practice_reply("geometry 3 10"), "correct!")
expect Str.contains(practice_reply("geometry 4 30"), "correct!")
expect Str.contains(practice_reply("geometry 5 90"), "correct!")
expect Str.contains(practice_reply("geometry 6 1200"), "correct!")
expect Str.contains(practice_reply("geometry 7 50"), "correct!")
expect Str.contains(practice_reply("geometry 8 170"), "correct!")
