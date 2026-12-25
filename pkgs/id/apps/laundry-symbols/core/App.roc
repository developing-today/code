import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace
import util.WorkspaceModes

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

ViewMode : [
    Calc,
    Presets,
    History,
    Compare,
    Export([Csv, Md, Json, Graph]),
]

Model : {
    words : List(Str),
    workspace : Workspace.State,
    mode : ViewMode,
    message : Str,
    ok : Bool,
    game_on : Bool,
    game_over : Bool,
    game_won : Bool,
    game_campaign : U64,
    game_round : U64,
    game_score : U64,
    game_streak : U64,
    game_best : U64,
    game_lives : U64,
    game_correct : U64,
    game_hint_used : Bool,
    game_feedback : Str,
    game_undo : Str,
}

title = "Laundry & Fabric Care Symbol Decoder"
app_id = "laundry-symbols"
help = "Enter decode wash40 nobleach tumblelow to decode a label. Symbols: wash30, wash40, wash60, handwash, nowash, bleach, nobleach, tumblelow, tumble, notumble, ironlow, iron, ironhigh, noiron, dryclean, nodryclean."
workspace_help = "Workspace: preset save/load/del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."
game_help = "Quiz: play, answer <1-4> (or bare 1-4), hint (30 pts), undo, next (harder campaign after win/lose), quit."

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| "${Panel.with_help(panel(model), "Try an example, help, or play for the laundry quiz")}\n[Play] [1] [2] [3] [4] [Hint] [Undo] [Next] [Quit]"

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| if model.game_campaign == 0 {
    Panel.records(panel(model))
} else {
    "${Panel.records(panel(model))}\ngame:laundry-quiz campaign=${model.game_campaign.to_str()} round=${model.game_round.to_str()} score=${model.game_score.to_str()} lives=${model.game_lives.to_str()} streak=${model.game_streak.to_str()}"
}

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 400, "Use decode with one or more care symbol names. ${help} ${workspace_help} ${game_help}", { reset: init, example, apply })

init : U64 -> Model
init = |_seed| {
    words: [],
    workspace: Workspace.initial(Workspace.default_history_cap),
    mode: Calc,
    message: help,
    ok: Bool.True,
    game_on: Bool.False,
    game_over: Bool.False,
    game_won: Bool.False,
    game_campaign: 0,
    game_round: 0,
    game_score: 0,
    game_streak: 0,
    game_best: 0,
    game_lives: 0,
    game_correct: 0,
    game_hint_used: Bool.False,
    game_feedback: "",
    game_undo: "",
}

example : Model -> Model
example = |model| apply(model, ["decode", "wash40", "nobleach", "tumblelow"])

apply : Model, List(Str) -> Model
apply = |model, words| match game_command(model, words) {
    Ok(next) => next
    Err(NotGame) => match try_workspace(model, words) {
        Ok(next) => next
        Err(NotWorkspace) => apply_calc(model, words)
    }
}

apply_calc : Model, List(Str) -> Model
apply_calc = |model, words| {
    symbols = List.drop_first(words, 1)
    if Commands.arg(words, 0) != "decode" {
        { ..model, mode: Calc, ok: Bool.False, message: "Try decode wash40 nobleach tumblelow." }
    } else if List.is_empty(symbols) {
        { ..model, mode: Calc, ok: Bool.False, message: "Enter decode followed by at least one care symbol name." }
    } else if List.all(symbols, |symbol| Str.is_empty(decode(symbol)) == Bool.False) {
        input = Str.join_with(words, " ")
        summary = summary_for_words(words)
        ws1 = Workspace.commit(model.workspace, { input, summary })
        ws2 = Workspace.record_entry(ws1, "decode", input, summary)
        {
            ..model,
            words,
            workspace: ws2,
            mode: Calc,
            ok: Bool.True,
            game_on: Bool.False,
            game_over: Bool.False,
            message: "Care label decoded. The decoded label is the saved entry.",
        }
    } else {
        { ..model, mode: Calc, ok: Bool.False, message: "Unknown care symbol. Try wash40, nobleach, tumblelow, iron or dryclean." }
    }
}

load_active_fields : Model, Workspace.State, Str -> Model
load_active_fields = |model, ws, msg| {
    if Str.is_empty(ws.active.input) {
        { ..model, words: [], workspace: ws, mode: Calc, ok: Bool.True, message: msg }
    } else {
        words = Str.split_on(ws.active.input, " ")
        { ..model, words, workspace: ws, mode: Calc, ok: Bool.True, message: msg }
    }
}

summary_for_words : List(Str) -> Str
summary_for_words = |words| Str.join_with(List.map(List.drop_first(words, 1), decode), " | ")

try_workspace : Model, List(Str) -> Try(Model, [NotWorkspace])
try_workspace = |model, words| WorkspaceModes.apply(model, words, { preset: handle_preset, pin: handle_pin, restore: load_active_fields, presets_message })

handle_preset : Model, List(Str) -> Model
handle_preset = |model, words| WorkspaceModes.preset(model, words, "Decode a care label", load_active_fields)

handle_pin : Model, List(Str) -> Model
handle_pin = |model, words| WorkspaceModes.pin(model, words, "Decode a care label")

presets_message : Workspace.State -> Str
presets_message = |ws| {
    count = List.len(Workspace.list_presets(ws))
    if count == 0 { "No presets saved." } else { "Showing ${count.to_str()} saved preset(s)." }
}

compare_lines : Workspace.State -> List(Str)
compare_lines = |ws| {
    slot_a_line = match ws.slot_a {
        Empty => "Slot A: (empty)"
        Pinned(e) => "Slot A (#${e.seq.to_str()}): ${e.input} -> ${e.summary}"
    }
    slot_b_line = match ws.slot_b {
        Empty => "Slot B: (empty)"
        Pinned(e) => "Slot B (#${e.seq.to_str()}): ${e.input} -> ${e.summary}"
    }
    match (ws.slot_a, ws.slot_b) {
        (Pinned(a), Pinned(b)) => {
            count_a = List.len(List.drop_first(Str.split_on(a.input, " "), 1))
            count_b = List.len(List.drop_first(Str.split_on(b.input, " "), 1))
            [slot_a_line, slot_b_line, "Symbols: A=${count_a.to_str()}, B=${count_b.to_str()}"]
        }
        _ => [slot_a_line, slot_b_line]
    }
}

## The ISO care-symbol table, keyed by the short names used on the
## command line. An empty string means the name is not a known symbol,
## which the caller turns into a typed error.
decode : Str -> Str
decode = |symbol| match symbol {
    "wash30" => "Machine wash cold, at most 30 degrees C."
    "wash40" => "Machine wash warm, at most 40 degrees C."
    "wash60" => "Machine wash hot, at most 60 degrees C."
    "handwash" => "Hand wash only, at most 40 degrees C."
    "nowash" => "Do not wash."
    "bleach" => "Bleaching allowed."
    "nobleach" => "Do not bleach."
    "tumblelow" => "Tumble dry on low heat."
    "tumble" => "Tumble dry on normal heat."
    "notumble" => "Do not tumble dry."
    "ironlow" => "Iron on low heat, at most 110 degrees C."
    "iron" => "Iron on medium heat, at most 150 degrees C."
    "ironhigh" => "Iron on high heat, at most 200 degrees C."
    "noiron" => "Do not iron."
    "dryclean" => "Dry clean, any solvent."
    "nodryclean" => "Do not dry clean."
    _ => ""
}

lines : Model -> List(Str)
lines = |model| if model.game_on or model.game_over {
    game_lines(model)
} else {
    match model.mode {
    Calc => List.map(List.drop_first(model.words, 1), decode)
    Presets => {
        presets = Workspace.list_presets(model.workspace)
        if List.is_empty(presets) {
            ["No saved presets. Use preset save <name>."]
        } else {
            List.map(presets, |p| "${p.name}: ${p.input} -> ${p.summary}")
        }
    }
    History => {
        entries = Workspace.recent_entries(model.workspace)
        if List.is_empty(entries) {
            ["No history entries yet."]
        } else {
            List.map(entries, |e| "#${e.seq.to_str()} [${e.label}] ${e.input} -> ${e.summary}")
        }
    }
    Compare => compare_lines(model.workspace)
    Export(Csv) => Str.split_on(Workspace.to_csv(model.workspace), "\n")
    Export(Md) => Str.split_on(Workspace.to_markdown(model.workspace), "\n")
    Export(Json) => [Workspace.to_json(model.workspace)]
    Export(Graph) => {
        out = Workspace.to_graph_records(model.workspace, app_id)
        if Str.is_empty(out) { ["No graph records yet."] } else { Str.split_on(out, "\n") }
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
snapshot_body = |model| if model.game_campaign == 0 {
    Str.join_with(model.words, " ")
} else {
    undo_part = if Str.is_empty(model.game_undo) { "-" } else { model.game_undo }
    Str.join_with(["game1", Str.join_with(model.words, " "), game_mode_str(model.mode), game_bool_str(model.ok), game_encode(model), undo_part, model.message], ";")
}

restore_body : Str -> Model
restore_body = |text| if Str.starts_with(text, "game1;") {
    parts = Str.split_on(text, ";")
    words_part = List.get(parts, 1) ?? ""
    base = if Str.starts_with(words_part, "decode ") { update(init(0), 1, words_part) } else { init(0) }
    with_game = game_decode_into(base, List.get(parts, 4) ?? "")
    undo_part = List.get(parts, 5) ?? "-"
    {
        ..with_game,
        mode: game_mode_of(List.get(parts, 2) ?? "calc"),
        ok: (List.get(parts, 3) ?? "1") == "1",
        game_undo: if undo_part == "-" { "" } else { undo_part },
        message: Str.join_with(List.drop_first(parts, 6), ";"),
    }
} else if Str.starts_with(text, "decode ") {
    update(init(0), 1, text)
} else {
    init(0)
}

game_mode_str : ViewMode -> Str
game_mode_str = |mode| match mode {
    Calc => "calc"
    Presets => "presets"
    History => "history"
    Compare => "compare"
    Export(Csv) => "csv"
    Export(Md) => "md"
    Export(Json) => "json"
    Export(Graph) => "graph"
}

game_mode_of : Str -> ViewMode
game_mode_of = |text| match text {
    "presets" => Presets
    "history" => History
    "compare" => Compare
    "csv" => Export(Csv)
    "md" => Export(Md)
    "json" => Export(Json)
    "graph" => Export(Graph)
    _ => Calc
}

game_bool_str : Bool -> Str
game_bool_str = |b| if b { "1" } else { "0" }

game_parse : Str -> U64
game_parse = |text| List.fold(Str.to_utf8(text), 0, |acc, b| if b >= 48 and b <= 57 { acc * 10 + (b - 48).to_u64() } else { acc })

game_encode : Model -> Str
game_encode = |model| Str.join_with([
    game_bool_str(model.game_on),
    game_bool_str(model.game_over),
    game_bool_str(model.game_won),
    model.game_campaign.to_str(),
    model.game_round.to_str(),
    model.game_score.to_str(),
    model.game_streak.to_str(),
    model.game_best.to_str(),
    model.game_lives.to_str(),
    model.game_correct.to_str(),
    game_bool_str(model.game_hint_used),
    model.game_feedback,
], "|")

game_decode_into : Model, Str -> Model
game_decode_into = |model, text| {
    parts = Str.split_on(text, "|")
    field = |i| List.get(parts, i) ?? ""
    {
        ..model,
        game_on: field(0) == "1",
        game_over: field(1) == "1",
        game_won: field(2) == "1",
        game_campaign: game_parse(field(3)),
        game_round: game_parse(field(4)),
        game_score: game_parse(field(5)),
        game_streak: game_parse(field(6)),
        game_best: game_parse(field(7)),
        game_lives: game_parse(field(8)),
        game_correct: game_parse(field(9)),
        game_hint_used: field(10) == "1",
        game_feedback: Str.join_with(List.drop_first(parts, 11), "|"),
    }
}

## Laundry quiz: a deterministic escalating challenge over the same
## care-symbol table the decoder exposes. Campaign 1 asks symbol
## meanings (6 rounds, 3 lives), campaign 2 garment scenarios
## (7 rounds, 2 lives), campaign 3+ the hard scenario set
## (8 rounds, 1 life) with rising points per correct answer.

GameQ : { q : Str, opts : List(Str), ans : U64, hint : Str, why : Str, danger : Bool }

game_questions : List(GameQ)
game_questions = [
    { q: "What does wash40 mean?", opts: ["Machine wash cold, at most 30 C", "Machine wash warm, at most 40 C", "Machine wash hot, at most 60 C", "Hand wash only"], ans: 2, hint: "The number is the maximum water temperature.", why: "wash40 is machine wash warm, at most 40 degrees C.", danger: Bool.False },
    { q: "What does nobleach mean?", opts: ["Bleaching allowed", "Oxygen bleach only", "Do not bleach", "Bleach whites only"], ans: 3, hint: "The crossed-out triangle forbids it entirely.", why: "nobleach means do not bleach.", danger: Bool.True },
    { q: "What does tumblelow mean?", opts: ["Tumble dry on low heat", "Tumble dry on normal heat", "Do not tumble dry", "Line dry only"], ans: 1, hint: "One dot in the dryer drum is low heat.", why: "tumblelow is tumble dry on low heat.", danger: Bool.False },
    { q: "ironlow caps the iron at what temperature?", opts: ["200 C", "150 C", "110 C", "Steam only, no heat"], ans: 3, hint: "One dot on the iron is the coolest setting.", why: "ironlow is at most 110 degrees C.", danger: Bool.False },
    { q: "What does handwash require?", opts: ["Machine wash cold", "Hand wash only, at most 40 C", "Do not wash", "Dry clean instead"], ans: 2, hint: "A hand in the wash tub means no machine.", why: "handwash is hand wash only, at most 40 degrees C.", danger: Bool.False },
    { q: "What does dryclean allow?", opts: ["Dry clean, any solvent", "Water wash only", "Do not dry clean", "Steam clean only"], ans: 1, hint: "A plain circle allows any solvent.", why: "dryclean is dry clean, any solvent.", danger: Bool.False },
    { q: "Wool sweater: handwash nobleach notumble. It is stained. Best treatment?", opts: ["Bleach it, then tumble hot", "Hand wash cool, no bleach, dry flat", "Machine wash60 with bleach", "Dry clean with bleach"], ans: 2, hint: "Every symbol on that label forbids the harsh options.", why: "Hand wash cool, never bleach wool, and keep it out of the dryer.", danger: Bool.True },
    { q: "Silk blouse labelled ironlow. Which iron setting is safe?", opts: ["High, 200 C", "Medium, 150 C", "Low, at most 110 C", "Any, silk loves heat"], ans: 3, hint: "One dot is the ceiling, not a suggestion.", why: "ironlow caps at 110 degrees C, hotter scorches silk.", danger: Bool.True },
    { q: "Cotton towels: wash60 bleach tumble. Hottest allowed wash?", opts: ["30 C", "40 C", "Hand wash only", "60 C"], ans: 4, hint: "Read the number in the tub.", why: "wash60 allows machine wash hot, at most 60 degrees C.", danger: Bool.False },
    { q: "Dark denim: wash30 nobleach tumblelow. Best way to keep the colour?", opts: ["Cold wash, no bleach, low tumble", "Hot wash with bleach", "Wash60, tumble normal", "Bleach, then iron high"], ans: 1, hint: "Cold, no bleach, gentle dry preserves dye.", why: "wash30 nobleach tumblelow means cold, no bleach, low heat dry.", danger: Bool.False },
    { q: "Suit labelled nowash nodryclean. How do you clean it?", opts: ["Machine wash cold", "Dry clean, any solvent", "Neither wash nor dry clean - spot care only", "Bleach and tumble"], ans: 3, hint: "Both cleaning routes are crossed out.", why: "nowash plus nodryclean leaves only careful spot treatment.", danger: Bool.True },
    { q: "How does notumble differ from tumblelow?", opts: ["Same thing", "notumble bans the dryer entirely, tumblelow allows low heat", "notumble means normal heat", "tumblelow bans the dryer"], ans: 2, hint: "A crossed-out dryer is a ban, one dot is a limit.", why: "notumble is do not tumble dry, tumblelow allows low heat.", danger: Bool.False },
    { q: "Linen shirt labelled ironhigh. Maximum iron temperature?", opts: ["110 C", "150 C", "Do not iron", "200 C"], ans: 4, hint: "Three dots is the hottest iron.", why: "ironhigh is at most 200 degrees C.", danger: Bool.False },
    { q: "Which label allows a machine, wash30 or handwash?", opts: ["wash30 - machine wash cold", "handwash - machine on gentle", "Both ban machines", "Neither, both mean dry clean"], ans: 1, hint: "The hand in the tub is the machine ban.", why: "wash30 is a machine cycle, handwash is hand only.", danger: Bool.False },
]

game_rounds : U64 -> U64
game_rounds = |campaign| 5 + if campaign > 3 { 3 } else { campaign }

game_lives_for : U64 -> U64
game_lives_for = |campaign| if campaign <= 1 { 3 } else if campaign == 2 { 2 } else { 1 }

game_question : Model -> GameQ
game_question = |model| {
    idx = if model.game_campaign <= 1 {
        model.game_round - 1
    } else if model.game_campaign == 2 {
        5 + model.game_round
    } else {
        6 + ((model.game_round - 1 + (model.game_campaign - 3) * 3) % 8)
    }
    List.get(game_questions, idx) ?? { q: "What does wash40 mean?", opts: ["30 C", "40 C", "60 C", "Hand wash"], ans: 2, hint: "The number is the temperature.", why: "wash40 is at most 40 degrees C.", danger: Bool.False }
}

game_grade : U64, U64 -> Str
game_grade = |correct, rounds| {
    pct = if rounds == 0 { 0 } else { correct * 100 / rounds }
    if pct >= 100 { "S" } else if pct >= 80 { "A" } else if pct >= 60 { "B" } else if pct >= 40 { "C" } else { "D" }
}

game_start : Model, U64, U64 -> Model
game_start = |model, campaign, score| {
    feedback = "Campaign ${campaign.to_str()} started: ${game_rounds(campaign).to_str()} rounds, ${game_lives_for(campaign).to_str()} lives. Answer with 1-4, hint costs 30 pts."
    {
        ..model,
        ok: Bool.True,
        message: feedback,
        game_on: Bool.True,
        game_over: Bool.False,
        game_won: Bool.False,
        game_campaign: campaign,
        game_round: 1,
        game_score: score,
        game_streak: 0,
        game_best: if campaign == 1 { 0 } else { model.game_best },
        game_lives: game_lives_for(campaign),
        game_correct: 0,
        game_hint_used: Bool.False,
        game_feedback: feedback,
        game_undo: "",
    }
}

game_answer : Model, U64 -> Model
game_answer = |model, choice| {
    q = game_question(model)
    undo_str = game_encode(model)
    correct = choice == q.ans
    pts = 100 + (model.game_round - 1) * 10 + model.game_streak * 10 + (model.game_campaign - 1) * 50
    score = if correct { model.game_score + pts } else { model.game_score }
    streak = if correct { model.game_streak + 1 } else { 0 }
    lives = if correct { model.game_lives } else if model.game_lives > 0 { model.game_lives - 1 } else { 0 }
    correct_count = if correct { model.game_correct + 1 } else { model.game_correct }
    base_feedback = if correct {
        "Correct! ${q.why} +${pts.to_str()} pts."
    } else if q.danger {
        "DANGER - wrong. Correct was ${q.ans.to_str()}. ${q.why} That mistake can ruin the garment."
    } else {
        "Wrong. Correct was ${q.ans.to_str()}. ${q.why}"
    }
    rounds = game_rounds(model.game_campaign)
    if lives == 0 {
        feedback = "${base_feedback} Out of lives - campaign failed. Score ${score.to_str()}, grade F. Type next for a harder campaign, play to retry, or quit."
        { ..model, ok: Bool.True, message: feedback, game_on: Bool.False, game_over: Bool.True, game_won: Bool.False, game_score: score, game_streak: streak, game_lives: lives, game_correct: correct_count, game_feedback: feedback, game_undo: undo_str }
    } else if model.game_round >= rounds {
        feedback = "${base_feedback} Campaign complete - you win! Score ${score.to_str()}, grade ${game_grade(correct_count, rounds)}. Type next for a harder campaign, play to restart, or quit."
        { ..model, ok: Bool.True, message: feedback, game_on: Bool.False, game_over: Bool.True, game_won: Bool.True, game_score: score, game_streak: streak, game_best: if streak > model.game_best { streak } else { model.game_best }, game_lives: lives, game_correct: correct_count, game_feedback: feedback, game_undo: undo_str }
    } else {
        { ..model, ok: Bool.True, message: base_feedback, game_round: model.game_round + 1, game_score: score, game_streak: streak, game_best: if streak > model.game_best { streak } else { model.game_best }, game_lives: lives, game_correct: correct_count, game_hint_used: Bool.False, game_feedback: base_feedback, game_undo: undo_str }
    }
}

game_command : Model, List(Str) -> Try(Model, [NotGame])
game_command = |model, words| {
    cmd = Commands.arg(words, 0)
    count = List.len(words)
    if cmd == "play" and count == 1 {
        Ok(game_start(model, 1, 0))
    } else if cmd == "next" and count == 1 {
        if model.game_over {
            Ok(game_start(model, model.game_campaign + 1, model.game_score))
        } else if model.game_on {
            Ok({ ..model, ok: Bool.False, message: "Finish this campaign first - next unlocks after a win or loss." })
        } else {
            Ok({ ..model, ok: Bool.False, message: "No finished campaign. Type play to start the laundry quiz." })
        }
    } else if cmd == "quit" and count == 1 {
        if model.game_on or model.game_over {
            feedback = "Quiz closed. Final score ${model.game_score.to_str()} in campaign ${model.game_campaign.to_str()}. Decode a label any time."
            Ok({ ..model, ok: Bool.True, message: feedback, game_on: Bool.False, game_over: Bool.False, game_feedback: feedback, game_undo: "" })
        } else {
            Ok({ ..model, ok: Bool.False, message: "No quiz running. Type play to start." })
        }
    } else if cmd == "hint" and count == 1 {
        if !model.game_on {
            Ok({ ..model, ok: Bool.False, message: "No quiz running. Type play, then hint." })
        } else if model.game_hint_used {
            Ok({ ..model, ok: Bool.False, message: "Hint already used this round." })
        } else {
            q = game_question(model)
            feedback = "Hint (-30 pts): ${q.hint}"
            Ok({ ..model, ok: Bool.True, message: feedback, game_score: if model.game_score > 30 { model.game_score - 30 } else { 0 }, game_hint_used: Bool.True, game_feedback: feedback, game_undo: game_encode(model) })
        }
    } else if cmd == "undo" and count == 1 and (model.game_on or model.game_over) {
        if Str.is_empty(model.game_undo) {
            Ok({ ..model, ok: Bool.False, message: "Nothing to undo in the quiz yet." })
        } else {
            restored = game_decode_into(model, model.game_undo)
            feedback = "Undid the last quiz move. Round ${restored.game_round.to_str()}, score ${restored.game_score.to_str()}, lives ${restored.game_lives.to_str()}."
            Ok({ ..restored, ok: Bool.True, message: feedback, game_feedback: feedback, game_undo: "" })
        }
    } else if cmd == "answer" and count == 2 {
        choice = game_parse(Commands.arg(words, 1))
        if !model.game_on {
            Ok({ ..model, ok: Bool.False, message: "No quiz running. Type play first." })
        } else if choice < 1 or choice > 4 {
            Ok({ ..model, ok: Bool.False, message: "Answer with a number from 1 to 4." })
        } else {
            Ok(game_answer(model, choice))
        }
    } else if count == 1 and model.game_on and (cmd == "1" or cmd == "2" or cmd == "3" or cmd == "4") {
        Ok(game_answer(model, game_parse(cmd)))
    } else {
        Err(NotGame)
    }
}

game_lines : Model -> List(Str)
game_lines = |model| {
    header = "Laundry quiz - campaign ${model.game_campaign.to_str()} round ${model.game_round.to_str()}/${game_rounds(model.game_campaign).to_str()} score ${model.game_score.to_str()} lives ${model.game_lives.to_str()} streak ${model.game_streak.to_str()} best ${model.game_best.to_str()}"
    if model.game_over {
        [header, model.game_feedback, "Type next for a harder campaign, play to restart, or quit."]
    } else {
        q = game_question(model)
        opts = List.map_with_index(q.opts, |opt, i| "${(i + 1).to_str()}) ${opt}")
        List.concat([header, model.game_feedback, q.q], opts)
    }
}

## Oracle: the filed fixture label (wash 40, do not bleach, tumble low)
## decodes to exactly its three plain-language instructions, in order.
expect lines(example(init(0))) == ["Machine wash warm, at most 40 degrees C.", "Do not bleach.", "Tumble dry on low heat."]
expect lines(update(init(0), 1, "decode wash30 ironhigh dryclean")) == ["Machine wash cold, at most 30 degrees C.", "Iron on high heat, at most 200 degrees C.", "Dry clean, any solvent."]
expect lines(update(init(0), 1, "decode nowash")) == ["Do not wash."]
expect decode("handwash") == "Hand wash only, at most 40 degrees C."
expect decode("nodryclean") == "Do not dry clean."
expect !update(init(0), 1, "decode steamfresh").ok
expect !update(init(0), 1, "decode").ok
expect !update(init(0), 1, "wash40").ok
expect !update(init(0), 1, "decode wash40 bogus").ok
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect Str.contains(records(update(init(0), 1, "decode wash40 nobleach tumblelow")), "Do not bleach.")
expect Str.contains(view(example(init(0))), "Laundry & Fabric Care Symbol Decoder")

# Portions is imported for parity with the sibling utility apps; the
# decoder itself is a pure table lookup with no arithmetic.
expect Portions.amount("40", 0) == 40

## Workspace oracle: presets save/list/load/delete round-trip and error cases.
expect {
    m0 = example(init(0))
    m1 = update(m0, 1, "preset save shirts")
    m2 = update(m1, 1, "decode nowash nodryclean")
    m3 = update(m2, 1, "presets")
    m4 = update(m3, 1, "preset load shirts")
    m5 = update(m4, 1, "preset del shirts")
    m1.ok and
        m4.ok and
        m5.ok and
        List.any(lines(m3), |l| Str.contains(l, "shirts: decode wash40 nobleach tumblelow")) and
        lines(m4) == ["Machine wash warm, at most 40 degrees C.", "Do not bleach.", "Tumble dry on low heat."] and
        List.is_empty(Workspace.list_presets(m5.workspace)) and
        !update(m5, 1, "preset load shirts").ok
}

## Workspace oracle: history records newest-first and clear keeps presets and pins.
expect {
    m1 = update(init(0), 1, "decode wash30")
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "preset save delicates")
    m4 = update(m3, 1, "decode wash60")
    hist = update(m4, 1, "history")
    cleared = update(hist, 1, "history clear")
    entries = lines(hist)
    List.len(entries) == 2 and
        Str.starts_with(List.get(entries, 0) ?? "", "#2 ") and
        Str.starts_with(List.get(entries, 1) ?? "", "#1 ") and
        cleared.ok and
        List.is_empty(Workspace.recent_entries(cleared.workspace)) and
        List.len(Workspace.list_presets(cleared.workspace)) == 1 and
        cleared.workspace.slot_a != Empty
}

## Workspace oracle: A/B pin and compare view shows both slots and symbol counts.
expect {
    m1 = update(example(init(0)), 1, "pin a")
    m2 = update(m1, 1, "decode nowash")
    m3 = update(m2, 1, "pin b")
    cmp = update(m3, 1, "compare")
    cmp_lines = lines(cmp)
    cmp.ok and
        Workspace.has_comparison(cmp.workspace) and
        List.any(cmp_lines, |l| Str.contains(l, "Slot A")) and
        List.any(cmp_lines, |l| Str.contains(l, "Slot B")) and
        List.any(cmp_lines, |l| Str.contains(l, "Symbols: A=3, B=1"))
}

## Workspace oracle: undo/redo restores domain state cleanly without pushing history.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "decode nowash")
    m3 = update(m2, 1, "undo")
    m4 = update(m3, 1, "redo")
    m3.ok and
        m4.ok and
        lines(m3) == lines(m1) and
        lines(m4) == ["Do not wash."] and
        List.len(Workspace.recent_entries(m4.workspace)) == 2 and
        !update(init(0), 1, "undo").ok and
        !update(m1, 1, "redo").ok
}

## Workspace oracle: csv/md/json/graph exports emit expected format markers.
expect {
    m1 = update(example(init(0)), 1, "preset save daily")
    csv = Str.join_with(lines(update(m1, 1, "export csv")), "\n")
    md = Str.join_with(lines(update(m1, 1, "export md")), "\n")
    js = Str.join_with(lines(update(m1, 1, "export json")), "\n")
    gr = Str.join_with(lines(update(m1, 1, "export graph")), "\n")
    Str.starts_with(csv, "kind,seq,name_or_label,input,summary") and
        Str.contains(csv, "daily") and
        Str.starts_with(md, "# Workspace") and
        Str.contains(md, "## Presets") and
        Str.starts_with(js, "{\"schema\":\"id.utility-workspace/v1\"") and
        Str.contains(gr, "id.utility/v1:laundry-symbols:preset:daily")
}

## Workspace oracle: legacy plain-command snapshot restores identically.
expect {
    legacy = restore_body("decode wash30 iron")
    legacy.ok and
        lines(legacy) == ["Machine wash cold, at most 30 degrees C.", "Iron on medium heat, at most 150 degrees C."] and
        snapshot_body(legacy) == "decode wash30 iron" and
        restore_body("unknown legacy") == init(0)
}

## Quiz oracle: campaign 1 win playthrough (answers 2 3 1 3 2 1), 900 pts, grade S.
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "2")
    m3 = update(m2, 1, "answer 3")
    m4 = update(m3, 1, "1")
    m5 = update(m4, 1, "3")
    m6 = update(m5, 1, "2")
    m7 = update(m6, 1, "1")
    m1.game_on and
        m2.game_score == 100 and
        m7.game_over and
        m7.game_won and
        m7.game_score == 900 and
        m7.game_best == 6 and
        m7.game_lives == 3 and
        Str.contains(m7.message, "you win") and
        Str.contains(m7.message, "grade S")
}

## Quiz oracle: three wrong answers lose all lives, with a DANGER warning on nobleach.
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "1")
    m3 = update(m2, 1, "1")
    m4 = update(m3, 1, "2")
    m2.game_lives == 2 and
        Str.contains(m3.message, "DANGER") and
        m4.game_over and
        !m4.game_won and
        m4.game_lives == 0 and
        Str.contains(m4.message, "grade F") and
        update(m4, 1, "next").game_campaign == 2
}

## Quiz oracle: hint costs 30 pts once per round.
expect {
    m1 = update(update(init(0), 1, "play"), 1, "2")
    m2 = update(m1, 1, "hint")
    m3 = update(m2, 1, "hint")
    m2.ok and
        m2.game_score == 70 and
        Str.contains(m2.message, "Hint (-30 pts)") and
        !m3.ok and
        m3.game_score == 70
}

## Quiz oracle: undo restores score/round and lives, then is exhausted.
expect {
    m1 = update(update(init(0), 1, "play"), 1, "2")
    m2 = update(m1, 1, "undo")
    m3 = update(update(init(0), 1, "play"), 1, "1")
    m4 = update(m3, 1, "undo")
    m2.game_round == 1 and
        m2.game_score == 0 and
        m2.game_streak == 0 and
        !update(m2, 1, "undo").ok and
        m4.game_lives == 3 and
        m4.game_round == 1
}

## Quiz oracle: next is refused mid-game, then starts harder campaign 2 after a win.
expect {
    m1 = update(init(0), 1, "play")
    refused = update(m1, 1, "next")
    won = update(update(update(update(update(update(m1, 1, "2"), 1, "3"), 1, "1"), 1, "3"), 1, "2"), 1, "1")
    c2 = update(won, 1, "next")
    !refused.ok and
        refused.game_round == 1 and
        c2.game_on and
        c2.game_campaign == 2 and
        c2.game_round == 1 and
        c2.game_lives == 2 and
        c2.game_score == 900 and
        List.any(lines(c2), |l| Str.contains(l, "round 1/7")) and
        update(c2, 1, "2").game_score == 1050
}

## Quiz oracle: quit returns to the decoder, bare numbers and workspace undo behave.
expect {
    m1 = update(update(init(0), 1, "play"), 1, "2")
    m2 = update(m1, 1, "quit")
    m3 = update(m2, 1, "decode wash30")
    m4 = update(m3, 1, "decode nowash")
    m5 = update(m4, 1, "undo")
    !m2.game_on and
        lines(m3) == ["Machine wash cold, at most 30 degrees C."] and
        lines(m5) == ["Machine wash cold, at most 30 degrees C."] and
        !update(init(0), 1, "1").ok and
        !update(init(0), 1, "hint").ok and
        !update(init(0), 1, "next").ok and
        !update(m1, 1, "answer 9").ok
}

## Quiz oracle: snapshot round-trips mid-game exactly, records carry game state.
expect {
    m1 = update(example(init(0)), 1, "play")
    m2 = update(m1, 1, "2")
    m3 = update(m2, 1, "hint")
    Str.starts_with(snapshot_body(m3), "game1;") and
        restore_body(snapshot_body(m3)) == m3 and
        Str.contains(records(m3), "game:laundry-quiz campaign=1")
}

## Quiz oracle: legacy snapshots restore with the game off.
expect {
    legacy = restore_body("decode wash30 iron")
    legacy.game_campaign == 0 and
        !legacy.game_on and
        snapshot_body(legacy) == "decode wash30 iron"
}

## Quiz oracle: button row in view and question with options in lines.
expect {
    m1 = update(init(0), 1, "play")
    Str.contains(view(m1), "[Play] [1] [2] [3] [4] [Hint] [Undo] [Next] [Quit]") and
        Str.contains(view(init(0)), "[Play] [1] [2] [3] [4] [Hint] [Undo] [Next] [Quit]") and
        List.any(lines(m1), |l| Str.contains(l, "What does wash40 mean?")) and
        List.any(lines(m1), |l| Str.contains(l, "2) Machine wash warm"))
}
