import kit.Commands
import kit.Panel
import shared.Portions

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

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| "${Panel.with_help(panel(model), "Try an example")}\n${game_buttons}"

stdio_view : Model -> Str
stdio_view = |model| "${Panel.text(panel(model))}\n${game_buttons}"

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 400, "Use paper, photo or ring to look up a size. ${help}", { reset: init, example, apply })

Model : {
    words : List(Str),
    message : Str,
    ok : Bool,
    game_phase : U64,
    game_round : U64,
    game_score : U64,
    game_streak : U64,
    game_lives : U64,
    game_campaign : U64,
    game_hint : Bool,
    game_has_prev : Bool,
    game_prev_phase : U64,
    game_prev_round : U64,
    game_prev_score : U64,
    game_prev_streak : U64,
    game_prev_lives : U64,
    game_prev_hint : Bool,
    game_prev_ok : Bool,
    game_prev_message : Str,
}

title = "Paper, Photo & Ring Size Reference"
app_id = "paper-size-ref"
help = "Enter paper A4, photo 4x6, or ring 7. Or play the size quiz: play, then answer 1-4."

init : U64 -> Model
init = |_seed| {
    words: [],
    message: help,
    ok: Bool.True,
    game_phase: 0,
    game_round: 0,
    game_score: 0,
    game_streak: 0,
    game_lives: 0,
    game_campaign: 0,
    game_hint: Bool.False,
    game_has_prev: Bool.False,
    game_prev_phase: 0,
    game_prev_round: 0,
    game_prev_score: 0,
    game_prev_streak: 0,
    game_prev_lives: 0,
    game_prev_hint: Bool.False,
    game_prev_ok: Bool.True,
    game_prev_message: "",
}

example : Model -> Model
example = |model| apply(model, ["paper", "A4"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    cmd = Commands.arg(words, 0)
    if cmd == "play" {
        if List.len(words) != 1 {
            { ..model, ok: Bool.False, message: "Enter play on its own to start the quiz." }
        } else if model.game_phase == 1 {
            { ..model, ok: Bool.False, message: "Quiz already running. Answer 1-4, hint, undo, or quit." }
        } else {
            game_start(model, 1)
        }
    } else if cmd == "answer" {
        if List.len(words) != 2 {
            { ..model, ok: Bool.False, message: "Enter answer, then 1, 2, 3, or 4." }
        } else {
            game_answer(model, game_choice(Commands.arg(words, 1)))
        }
    } else if model.game_phase == 1 and (cmd == "1" or cmd == "2" or cmd == "3" or cmd == "4") {
        if List.len(words) != 1 {
            { ..model, ok: Bool.False, message: "Enter just 1, 2, 3, or 4." }
        } else {
            game_answer(model, game_choice(cmd))
        }
    } else if cmd == "hint" {
        game_hint_cmd(model, words)
    } else if cmd == "undo" {
        game_undo_cmd(model, words)
    } else if cmd == "next" {
        game_next_cmd(model, words)
    } else if cmd == "quit" {
        game_quit_cmd(model, words)
    } else if cmd == "paper" {
        apply_lookup(model, words, paper_w(Commands.arg(words, 1)))
    } else if cmd == "photo" {
        apply_lookup(model, words, photo_w(Commands.arg(words, 1)))
    } else if cmd == "ring" {
        apply_ring(model, words)
    } else {
        { ..model, ok: Bool.False, message: "Try paper A4, photo 4x6, ring 7, or play." }
    }
}

apply_lookup : Model, List(Str), U64 -> Model
apply_lookup = |model, words, width| {
    if List.len(words) != 2 {
        { ..model, ok: Bool.False, message: "Enter the command and one size name, like paper A4." }
    } else if width == 0 {
        { ..model, ok: Bool.False, message: "Unknown size. Paper: A0, A1, A2, A3, A4, A5, A6, letter, legal, tabloid. Photo: 4x6, 5x7, 8x10." }
    } else {
        { ..model, words, ok: Bool.True, message: "Size found." }
    }
}

apply_ring : Model, List(Str) -> Model
apply_ring = |model, words| {
    us = Portions.amount(Commands.arg(words, 1), 1)
    if List.len(words) != 2 {
        { ..model, ok: Bool.False, message: "Enter ring, then the US ring size, like ring 7." }
    } else if us == Portions.invalid or us % 5 != 0 or us < 30 or us > 130 {
        { ..model, ok: Bool.False, message: "Enter a US ring size from 3 to 13 in half-size steps." }
    } else {
        { ..model, words, ok: Bool.True, message: "Ring size converted." }
    }
}

## Paper dimensions in tenths of a millimetre (the ISO 216 A series and
## the North American sheet sizes at their exact inch definitions).
paper_w : Str -> U64
paper_w = |name| match name {
    "A0" => 8410
    "A1" => 5940
    "A2" => 4200
    "A3" => 2970
    "A4" => 2100
    "A5" => 1480
    "A6" => 1050
    "letter" => 2159
    "legal" => 2159
    "tabloid" => 2794
    _ => 0
}

paper_h : Str -> U64
paper_h = |name| match name {
    "A0" => 11890
    "A1" => 8410
    "A2" => 5940
    "A3" => 4200
    "A4" => 2970
    "A5" => 2100
    "A6" => 1480
    "letter" => 2794
    "legal" => 3556
    "tabloid" => 4318
    _ => 0
}

## Photo print widths in tenths of an inch.
photo_w : Str -> U64
photo_w = |name| match name {
    "4x6" => 40
    "5x7" => 50
    "8x10" => 80
    _ => 0
}

photo_h : Str -> U64
photo_h = |name| match name {
    "4x6" => 60
    "5x7" => 70
    "8x10" => 100
    _ => 0
}

lines : Model -> List(Str)
lines = |model| {
    if model.game_phase != 0 {
        List.concat(game_lines(model), utility_lines(model))
    } else {
        utility_lines(model)
    }
}

utility_lines : Model -> List(Str)
utility_lines = |model| {
    if List.is_empty(model.words) {
        []
    } else if Commands.arg(model.words, 0) == "paper" {
        paper_lines(model.words)
    } else if Commands.arg(model.words, 0) == "photo" {
        photo_lines(model.words)
    } else {
        ring_lines(model.words)
    }
}

paper_lines : List(Str) -> List(Str)
paper_lines = |words| {
    name = Commands.arg(words, 1)
    w = paper_w(name)
    h = paper_h(name)
    [
        "${name}: ${dim(w)} x ${dim(h)} mm",
        "${inch(w)} x ${inch(h)} in",
    ]
}

photo_lines : List(Str) -> List(Str)
photo_lines = |words| {
    name = Commands.arg(words, 1)
    w_in = photo_w(name)
    h_in = photo_h(name)
    [
        "Photo ${name}: ${decimal1(w_in)} x ${decimal1(h_in)} in",
        "${dim(w_in * 254 / 10)} x ${dim(h_in * 254 / 10)} mm",
    ]
}

ring_lines : List(Str) -> List(Str)
ring_lines = |words| {
    us = Portions.amount(Commands.arg(words, 1), 1)
    circ = (us * 255 + 36550) / 100
    diameter = (circ * 10000 + 15708) / 31416
    eu = (circ + 5) / 10
    [
        "US ring size ${decimal1(us)}",
        "Circumference: ${decimal1(circ)} mm",
        "Inside diameter: ${decimal1(diameter)} mm",
        "EU size: ${eu.to_str()}",
    ]
}

## Tenths of a millimetre, shown whole when exact.
dim : U64 -> Str
dim = |tenths| if tenths % 10 == 0 { (tenths / 10).to_str() } else { decimal1(tenths) }

## Hundredths of an inch from tenths of a millimetre:
## inches = mm / 25.4, computed exactly and rounded once.
inch : U64 -> Str
inch = |mm_tenths| decimal2((mm_tenths * 100 + 127) / 254)

decimal1 : U64 -> Str
decimal1 = |tenths| "${(tenths / 10).to_str()}.${(tenths % 10).to_str()}"

decimal2 : U64 -> Str
decimal2 = |hundredths| {
    part = hundredths % 100
    zero = if part < 10 { "0" } else { "" }
    "${(hundredths / 100).to_str()}.${zero}${part.to_str()}"
}

## --- Size Quiz (arcade layer; utility commands above are unchanged) ---
game_buttons = "[Play] [1] [2] [3] [4] [Hint] [Undo] [Next] [Quit]"

game_choice : Str -> U64
game_choice = |text| match text {
    "1" => 1
    "2" => 2
    "3" => 3
    "4" => 4
    _ => 0
}

game_grade : Model -> Str
game_grade = |model| {
    scale = if model.game_campaign == 0 { 1 } else { model.game_campaign }
    if model.game_score >= 1000 * scale {
        "S"
    } else if model.game_score >= 800 * scale {
        "A"
    } else if model.game_score >= 600 * scale {
        "B"
    } else if model.game_score >= 400 * scale {
        "C"
    } else {
        "D"
    }
}

game_start : Model, U64 -> Model
game_start = |model, campaign| {
    ..model,
    ok: Bool.True,
    message: "Size Quiz campaign ${campaign.to_str()}: 6 rounds, answer 1-4. Later rounds pay more.",
    game_phase: 1,
    game_round: 1,
    game_score: 0,
    game_streak: 0,
    game_lives: if campaign >= 3 { 2 } else { 3 },
    game_campaign: campaign,
    game_hint: Bool.False,
    game_has_prev: Bool.False,
    game_prev_phase: 0,
    game_prev_round: 0,
    game_prev_score: 0,
    game_prev_streak: 0,
    game_prev_lives: 0,
    game_prev_hint: Bool.False,
    game_prev_ok: Bool.True,
    game_prev_message: "",
}

game_save_prev : Model -> Model
game_save_prev = |model| {
    ..model,
    game_has_prev: Bool.True,
    game_prev_phase: model.game_phase,
    game_prev_round: model.game_round,
    game_prev_score: model.game_score,
    game_prev_streak: model.game_streak,
    game_prev_lives: model.game_lives,
    game_prev_hint: model.game_hint,
    game_prev_ok: model.ok,
    game_prev_message: model.message,
}

game_answer : Model, U64 -> Model
game_answer = |model, choice| {
    if model.game_phase != 1 {
        { ..model, ok: Bool.False, message: "No quiz running. Enter play to start, or next after a finish." }
    } else if choice == 0 {
        { ..model, ok: Bool.False, message: "Answer with 1, 2, 3, or 4." }
    } else {
        card = game_card(model.game_campaign, model.game_round)
        saved = game_save_prev(model)
        points = (100 + 25 * (model.game_round - 1)) * model.game_campaign + model.game_streak * 10
        correct = choice == card.correct
        score = if correct { model.game_score + points } else { model.game_score }
        streak = if correct { model.game_streak + 1 } else { 0 }
        lives = if correct or model.game_lives == 0 { model.game_lives } else { model.game_lives - 1 }
        feedback = if correct {
            "Correct! +${points.to_str()} points. ${card.explain}"
        } else {
            "Wrong - correct was ${card.correct.to_str()}. ${card.explain}"
        }
        moved = {
            ..saved,
            game_score: score,
            game_streak: streak,
            game_lives: lives,
        }
        if lives == 0 {
            {
                ..moved,
                ok: Bool.False,
                game_phase: 3,
                message: "${feedback} Out of lives - quiz lost. Score ${score.to_str()}, grade ${game_grade(moved)}. Enter next for a harder campaign or play to retry.",
            }
        } else if model.game_round >= 6 {
            {
                ..moved,
                ok: Bool.True,
                game_phase: 2,
                message: "${feedback} Quiz won! Score ${score.to_str()}, grade ${game_grade(moved)}. Enter next for a harder campaign.",
            }
        } else {
            danger = if lives == 1 { " Danger: only one life left!" } else { "" }
            {
                ..moved,
                ok: correct,
                game_round: model.game_round + 1,
                game_hint: Bool.False,
                message: "${feedback}${danger}",
            }
        }
    }
}

game_hint_cmd : Model, List(Str) -> Model
game_hint_cmd = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "Enter hint on its own." }
    } else if model.game_phase != 1 {
        { ..model, ok: Bool.False, message: "No quiz running. Enter play first." }
    } else if model.game_hint {
        card = game_card(model.game_campaign, model.game_round)
        { ..model, ok: Bool.False, message: "Hint already used this round: ${card.hint}" }
    } else {
        card = game_card(model.game_campaign, model.game_round)
        saved = game_save_prev(model)
        {
            ..saved,
            ok: Bool.True,
            game_hint: Bool.True,
            game_score: if model.game_score >= 30 { model.game_score - 30 } else { 0 },
            message: "Hint (-30 points): ${card.hint}",
        }
    }
}

game_undo_cmd : Model, List(Str) -> Model
game_undo_cmd = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "Enter undo on its own." }
    } else if !model.game_has_prev {
        { ..model, ok: Bool.False, message: "Nothing to undo." }
    } else {
        {
            ..model,
            ok: model.game_prev_ok,
            message: "Undone. ${model.game_prev_message}",
            game_phase: model.game_prev_phase,
            game_round: model.game_prev_round,
            game_score: model.game_prev_score,
            game_streak: model.game_prev_streak,
            game_lives: model.game_prev_lives,
            game_hint: model.game_prev_hint,
            game_has_prev: Bool.False,
        }
    }
}

game_next_cmd : Model, List(Str) -> Model
game_next_cmd = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "Enter next on its own." }
    } else if model.game_phase == 1 {
        { ..model, ok: Bool.False, message: "Finish or quit this quiz before next." }
    } else if model.game_phase == 2 or model.game_phase == 3 {
        game_start(model, model.game_campaign + 1)
    } else {
        { ..model, ok: Bool.False, message: "Enter play to start the first campaign." }
    }
}

game_quit_cmd : Model, List(Str) -> Model
game_quit_cmd = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "Enter quit on its own." }
    } else if model.game_phase == 0 {
        { ..model, ok: Bool.False, message: "No quiz to quit. Try paper A4." }
    } else {
        {
            ..model,
            ok: Bool.True,
            game_phase: 0,
            game_has_prev: Bool.False,
            message: "Quiz quit. Score ${model.game_score.to_str()}, grade ${game_grade(model)}. Utility still works: paper A4.",
        }
    }
}

game_lines : Model -> List(Str)
game_lines = |model| {
    header = "Size Quiz campaign ${model.game_campaign.to_str()} - round ${model.game_round.to_str()}/6"
    status = "Score ${model.game_score.to_str()}  Streak ${model.game_streak.to_str()}  Lives ${model.game_lives.to_str()}"
    if model.game_phase == 1 {
        card = game_card(model.game_campaign, model.game_round)
        base = [
            header,
            status,
            card.question,
            "1) ${card.o1}",
            "2) ${card.o2}",
            "3) ${card.o3}",
            "4) ${card.o4}",
        ]
        with_hint = if model.game_hint { List.append(base, "Hint: ${card.hint}") } else { base }
        if model.game_lives == 1 {
            List.append(with_hint, "Danger: only one life left!")
        } else {
            with_hint
        }
    } else if model.game_phase == 2 {
        [header, status, "Quiz won! Grade ${game_grade(model)}. Enter next for a harder campaign."]
    } else {
        [header, status, "Quiz lost. Grade ${game_grade(model)}. Enter next or play to retry."]
    }
}

## Deterministic question table, drawn from this app's own size data.
## Campaign 1 answers: 1, 2, 2, 3, 4, 3. Campaign 2+: 2, 3, 3, 2, 1, 2.
game_card = |campaign, round| {
    if campaign <= 1 {
        match round {
            1 => { question: "What are A4 dimensions in mm?", o1: "210 x 297", o2: "148 x 210", o3: "297 x 420", o4: "215.9 x 279.4", correct: 1, hint: "The common office sheet outside North America.", explain: "A4 is 210 x 297 mm." }
            2 => { question: "Which is larger in area, Letter or A4?", o1: "A4", o2: "Letter", o3: "Exactly the same", o4: "Neither has an area", correct: 2, hint: "Letter is wider and shorter; multiply both.", explain: "Letter (215.9 x 279.4) beats A4 (210 x 297) on area." }
            3 => { question: "Folding A3 in half gives which size?", o1: "A2", o2: "A4", o3: "A5", o4: "Letter", correct: 2, hint: "Each A step halves the sheet.", explain: "Halving A3 gives A4." }
            4 => { question: "What are A5 dimensions in mm?", o1: "105 x 148", o2: "210 x 297", o3: "148 x 210", o4: "297 x 420", correct: 3, hint: "A5 is half of A4.", explain: "A5 is 148 x 210 mm." }
            5 => { question: "Which sheet is 297 x 420 mm?", o1: "A4", o2: "A2", o3: "Letter", o4: "A3", correct: 4, hint: "Its long side is A2's short side.", explain: "297 x 420 mm is A3." }
            _ => { question: "Which sheet fits inside A4 unfolded?", o1: "A3", o2: "Legal", o3: "A5", o4: "Tabloid", correct: 3, hint: "Only one option is smaller than A4.", explain: "A5 (148 x 210) fits inside A4." }
        }
    } else {
        match round {
            1 => { question: "What are A6 dimensions in mm?", o1: "148 x 210", o2: "105 x 148", o3: "210 x 297", o4: "74 x 105", correct: 2, hint: "A6 is half of A5.", explain: "A6 is 105 x 148 mm." }
            2 => { question: "How tall is Legal paper in mm?", o1: "279.4", o2: "431.8", o3: "355.6", o4: "297", correct: 3, hint: "Legal is 8.5 x 14 inches.", explain: "Legal is 215.9 x 355.6 mm." }
            3 => { question: "How many A6 sheets equal one A3 in area?", o1: "4", o2: "6", o3: "8", o4: "12", correct: 3, hint: "Count the halvings from A3 to A6.", explain: "Three halvings: 2 x 2 x 2 = 8 A6 sheets." }
            4 => { question: "Tabloid size in inches is what?", o1: "8.5 x 11", o2: "11 x 17", o3: "8.5 x 14", o4: "12 x 18", correct: 2, hint: "Tabloid is two Letter sheets.", explain: "Tabloid is 11 x 17 in (279.4 x 431.8 mm)." }
            5 => { question: "An 8x10 photo print in mm is about what?", o1: "203.2 x 254", o2: "101.6 x 152.4", o3: "127 x 177.8", o4: "210 x 297", correct: 1, hint: "One inch is 25.4 mm.", explain: "8x10 in is 203.2 x 254 mm." }
            _ => { question: "A0 paper has an area of about what?", o1: "0.5 square metres", o2: "1 square metre", o3: "2 square metres", o4: "4 square metres", correct: 2, hint: "841 x 1189 mm is the ISO starting point.", explain: "A0 (841 x 1189 mm) is about 1 square metre." }
        }
    }
}

## The world host checkpoints only when a restored probe publishes the same
## records, and the records carry the status line, so the snapshot keeps it.
snapshot : Model -> Str
snapshot = |snap_model| Panel.with_status(snapshot_body(snap_model), snap_model.message, snap_model.ok)

restore : Str -> Model
restore = |snap_text| {
    snap_parts = Panel.split_status(snap_text)
    snap_restored = restore_body(snap_parts.body)
    if snap_parts.has_status and snapshot_body(snap_restored) == snap_parts.body {
        { ..snap_restored, message: snap_parts.message, ok: snap_parts.ok }
    } else {
        snap_restored
    }
}

snapshot_body : Model -> Str
snapshot_body = |model| {
    if model.game_campaign == 0 and model.game_phase == 0 {
        Str.join_with(model.words, " ")
    } else {
        Str.join_with(
            [
                "quiz2",
                Str.join_with(model.words, " "),
                model.game_phase.to_str(),
                model.game_round.to_str(),
                model.game_score.to_str(),
                model.game_streak.to_str(),
                model.game_lives.to_str(),
                model.game_campaign.to_str(),
                game_bool_str(model.game_hint),
                game_bool_str(model.game_has_prev),
                model.game_prev_phase.to_str(),
                model.game_prev_round.to_str(),
                model.game_prev_score.to_str(),
                model.game_prev_streak.to_str(),
                model.game_prev_lives.to_str(),
                game_bool_str(model.game_prev_hint),
                game_bool_str(model.game_prev_ok),
                game_bool_str(model.ok),
                model.message,
                model.game_prev_message,
            ],
            "|",
        )
    }
}

restore_body : Str -> Model
restore_body = |text| {
    if Str.starts_with(text, "quiz2|") {
        game_restore(text)
    } else if Str.starts_with(text, "paper ") or Str.starts_with(text, "photo ") or Str.starts_with(text, "ring ") {
        update(init(0), 1, text)
    } else {
        init(0)
    }
}

game_bool_str : Bool -> Str
game_bool_str = |value| if value { "1" } else { "0" }

game_part : List(Str), U64 -> Str
game_part = |parts, index| List.get(parts, index) ?? ""

game_num : Str -> U64
game_num = |text| List.fold(Str.to_utf8(text), 0, |acc, byte| if byte >= 48 and byte <= 57 { acc * 10 + (byte - 48).to_u64() } else { acc })

game_restore : Str -> Model
game_restore = |text| {
    parts = Str.split_on(text, "|")
    words_text = game_part(parts, 1)
    {
        words: if words_text == "" { [] } else { Str.split_on(words_text, " ") },
        message: game_part(parts, 18),
        ok: game_part(parts, 17) == "1",
        game_phase: game_num(game_part(parts, 2)),
        game_round: game_num(game_part(parts, 3)),
        game_score: game_num(game_part(parts, 4)),
        game_streak: game_num(game_part(parts, 5)),
        game_lives: game_num(game_part(parts, 6)),
        game_campaign: game_num(game_part(parts, 7)),
        game_hint: game_part(parts, 8) == "1",
        game_has_prev: game_part(parts, 9) == "1",
        game_prev_phase: game_num(game_part(parts, 10)),
        game_prev_round: game_num(game_part(parts, 11)),
        game_prev_score: game_num(game_part(parts, 12)),
        game_prev_streak: game_num(game_part(parts, 13)),
        game_prev_lives: game_num(game_part(parts, 14)),
        game_prev_hint: game_part(parts, 15) == "1",
        game_prev_ok: game_part(parts, 16) == "1",
        game_prev_message: game_part(parts, 19),
    }
}

## Oracles: the filed fixtures — A4 is 210 x 297 mm (8.27 x 11.69 in)
## and US ring size 7 is 54.4 mm in circumference (EU 54, 17.3 mm
## inside diameter). Letter is exactly 8.50 x 11.00 in by definition.
expect lines(example(init(0))) == ["A4: 210 x 297 mm", "8.27 x 11.69 in"]
expect lines(update(init(0), 1, "paper letter")) == ["letter: 215.9 x 279.4 mm", "8.50 x 11.00 in"]
expect lines(update(init(0), 1, "paper A3")) == ["A3: 297 x 420 mm", "11.69 x 16.54 in"]
expect lines(update(init(0), 1, "photo 4x6")) == ["Photo 4x6: 4.0 x 6.0 in", "101.6 x 152.4 mm"]
expect lines(update(init(0), 1, "photo 8x10")) == ["Photo 8x10: 8.0 x 10.0 in", "203.2 x 254 mm"]
expect lines(update(init(0), 1, "ring 7")) == ["US ring size 7.0", "Circumference: 54.4 mm", "Inside diameter: 17.3 mm", "EU size: 54"]
expect lines(update(init(0), 1, "ring 5")) == ["US ring size 5.0", "Circumference: 49.3 mm", "Inside diameter: 15.7 mm", "EU size: 49"]
expect !update(init(0), 1, "paper A7").ok
expect !update(init(0), 1, "photo 6x8").ok
expect !update(init(0), 1, "ring 7.3").ok
expect !update(init(0), 1, "ring 20").ok
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect restore_body(snapshot_body(update(init(0), 1, "ring 7"))) == update(init(0), 1, "ring 7")
expect Str.contains(records(update(init(0), 1, "paper A4")), "8.27 x 11.69 in")
expect Str.contains(view(example(init(0))), "Paper, Photo & Ring Size Reference")

## Quiz oracles. Campaign 1 answers: 1, 2, 2, 3, 4, 3 (score 1125, grade S).
## Campaign 2 answers: 2, 3, 3, 2, 1, 2.
expect {
    won = update(update(update(update(update(update(update(init(0), 1, "play"), 1, "answer 1"), 1, "2"), 1, "answer 2"), 1, "3"), 1, "answer 4"), 1, "3")
    won.game_phase == 2 and won.game_score == 1125 and Str.contains(won.message, "Quiz won!")
}
expect {
    lost = update(update(update(update(init(0), 1, "play"), 1, "answer 2"), 1, "answer 1"), 1, "answer 1")
    lost.game_phase == 3 and lost.game_lives == 0 and Str.contains(lost.message, "quiz lost")
}
expect {
    hinted = update(update(init(0), 1, "play"), 1, "hint")
    hinted.game_hint and hinted.game_score == 0 and Str.contains(hinted.message, "Hint (-30 points)")
}
expect {
    scored = update(update(update(init(0), 1, "play"), 1, "answer 1"), 1, "hint")
    scored.game_score == 70 and Str.contains(Str.join_with(lines(scored), "\n"), "Hint:")
}
expect {
    undone = update(update(update(init(0), 1, "play"), 1, "answer 1"), 1, "undo")
    undone.game_round == 1 and undone.game_score == 0 and undone.game_phase == 1
}
expect {
    mid = update(init(0), 1, "play")
    refused = update(mid, 1, "next")
    !refused.ok and refused.game_campaign == 1 and refused.game_phase == 1
}
expect {
    won = update(update(update(update(update(update(update(init(0), 1, "play"), 1, "1"), 1, "2"), 1, "2"), 1, "3"), 1, "4"), 1, "3")
    harder = update(won, 1, "next")
    harder.game_campaign == 2 and harder.game_phase == 1 and harder.game_round == 1
}
expect {
    quit = update(update(init(0), 1, "play"), 1, "quit")
    back = update(quit, 1, "paper A4")
    quit.game_phase == 0 and lines(back) == ["A4: 210 x 297 mm", "8.27 x 11.69 in"]
}
expect {
    mid = update(update(update(init(0), 1, "paper A4"), 1, "play"), 1, "answer 1")
    restore_body(snapshot_body(mid)) == mid
}
expect restore_body("paper A4").game_phase == 0 and lines(restore_body("paper A4")) == ["A4: 210 x 297 mm", "8.27 x 11.69 in"]
expect Str.contains(view(update(init(0), 1, "play")), "[Play] [1] [2] [3] [4] [Hint] [Undo] [Next] [Quit]")
expect {
    bare = update(update(init(0), 1, "play"), 1, "1")
    bare.game_round == 2 and bare.game_score == 100 and bare.game_streak == 1
}
expect {
    danger = update(update(update(init(0), 1, "play"), 1, "answer 2"), 1, "answer 1")
    danger.game_lives == 1 and Str.contains(danger.message, "Danger")
}
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "1")
    m3 = update(m2, 1, "2")
    m4 = update(m3, 1, "2")
    m5 = update(m4, 1, "3")
    m6 = update(m5, 1, "4")
    m7 = update(m6, 1, "3")
    m8 = update(m7, 1, "next")
    m9 = update(m8, 1, "2")
    m10 = update(m9, 1, "3")
    m11 = update(m10, 1, "3")
    m12 = update(m11, 1, "2")
    m13 = update(m12, 1, "1")
    m14 = update(m13, 1, "2")
    m14.game_phase == 2 and m14.game_campaign == 2
}
