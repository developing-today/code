import kit.Commands
import kit.Panel
import lib.RocJson
import shared.Portions
import util.Workspace
import util.WorkspaceModes
import primitives.OptionalCap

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
    program = Panel.keep_status({ init, update, view, layout, records, wants, snapshot, restore })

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
    game_seed : U64,
    game_bank : U64,
    game_hints : U64,
    game_debt : U64,
}

title = "Laundry & Fabric Care Symbol Decoder"
app_id = "laundry-symbols"
help = "Enter decode wash40 nobleach tumblelow to decode a label. Symbols: wash30, wash40, wash60, handwash, nowash, bleach, nobleach, tumblelow, tumble, notumble, ironlow, iron, ironhigh, noiron, dryclean, nodryclean."
workspace_help = "Workspace: preset save/load/del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."
game_help = "Quiz: play, answer <1-4> (or bare 1-4), hint (30 pts, max 3 per campaign, debt if broke), restart (same campaign, bank kept), next (harder campaign after a win only, campaign 20 is the summit), quit (play then resumes that campaign at its bank, hints/debt kept). Quiz moves are final: no undo."

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.render(panel(model), semantic_actions(model))

stdio_view : Model -> Str
stdio_view = |model| "${Panel.text(panel(model))}\n${buttons(model)}"

action_tokens : Model -> List(Str)
action_tokens = |m| if m.game_on {
    if m.game_hint_used or m.game_hints >= 3 {
        ["1", "2", "3", "4", "restart", "quit"]
    } else {
        ["1", "2", "3", "4", "hint", "restart", "quit"]
    }
} else if m.game_over {
    if m.game_won and m.game_campaign < 20 {
        ["next", "restart", "play", "quit"]
    } else {
        ["restart", "play", "quit"]
    }
} else {
    ["decode wash40 nobleach tumblelow", "example", "play", "help"]
}

semantic_actions : Model -> List(Panel.Action)
semantic_actions = |m| List.map(action_tokens(m), |command| {
    if Str.starts_with(command, "decode ") {
        { id: "decode-example", action: command, label: "Decode sample label" }
    } else {
        { id: command, action: command, label: command }
    }
})

buttons : Model -> Str
buttons = |m| {
    labels = List.map(action_tokens(m), |label| "[${label}]")
    "Buttons: ${Str.join_with(labels, " ")}"
}

records : Model -> Str
records = |model| if model.game_campaign == 0 {
    Panel.records(panel(model))
} else {
    data = panel(model)
    summary = "game:laundry-quiz campaign=${model.game_campaign.to_str()} round=${model.game_round.to_str()} score=${model.game_score.to_str()} lives=${model.game_lives.to_str()} streak=${model.game_streak.to_str()}"
    Panel.records({ ..data, lines: List.append(data.lines, summary) })
}

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 400, "Use decode with one or more care symbol names. ${help} ${workspace_help} ${game_help}", { reset: init, example, apply })

init : U64 -> Model
init = |seed| {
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
    game_seed: seed,
    game_bank: 0,
    game_hints: 0,
    game_debt: 0,
}

example : Model -> Model
example = |model| if model.game_on or model.game_over {
    { ..model, ok: Bool.False, message: "Quiz running: the decoder example is locked until you quit, so it cannot leak an answer." }
} else {
    apply(model, ["decode", "wash40", "nobleach", "tumblelow"])
}

game_lower : Str -> Str
game_lower = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

## Case-insensitive commands/aliases canonicalised; preset names keep case.
canon_words : List(Str) -> List(Str)
canon_words = |words| {
    cmd0 = game_lower(Commands.arg(words, 0))
    cmd = match cmd0 {
        "start" => "play"
        "begin" => "play"
        "retry" => "restart"
        "exit" => "quit"
        "leave" => "quit"
        _ => cmd0
    }
    if cmd == "decode" {
        List.map(words, game_lower)
    } else if cmd == "preset" or cmd == "pin" or cmd == "export" or cmd == "history" {
        List.map_with_index(words, |w, i| if i == 0 { cmd } else if i == 1 { game_lower(w) } else { w })
    } else {
        List.map_with_index(words, |w, i| if i == 0 { cmd } else { w })
    }
}

apply : Model, List(Str) -> Model
apply = |model, raw_words| {
    words = canon_words(raw_words)
    if List.is_empty(words) {
        { ..model, ok: Bool.False, message: "Nothing entered. Type help, decode wash40 nobleach tumblelow, or play." }
    } else {
        match game_command(model, words) {
            Ok(next) => next
            Err(NotGame) => if model.game_on or model.game_over {
                { ..model, ok: Bool.False, message: "Quiz running: decoder and workspace are locked so they cannot leak answers. Answer 1-4, hint, restart, or quit." }
            } else {
                match try_workspace(model, words) {
                    Ok(next) => next
                    Err(NotWorkspace) => apply_calc(model, words)
                }
            }
        }
    }
}

apply_calc : Model, List(Str) -> Model
apply_calc = |model, words| {
    symbols = List.drop_first(words, 1)
    if Commands.arg(words, 0) != "decode" {
        { ..model, ok: Bool.False, message: "Unknown command. Try decode wash40 nobleach tumblelow, play, example, or help. Nothing was changed." }
    } else if List.is_empty(symbols) {
        { ..model, ok: Bool.False, message: "Enter decode followed by at least one care symbol name." }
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
        { ..model, ok: Bool.False, message: "Unknown care symbol in that label. Known: wash30 wash40 wash60 handwash nowash bleach nobleach tumblelow tumble notumble ironlow iron ironhigh noiron dryclean nodryclean. Previous label kept." }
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

snapshot : Model -> Str
snapshot = |model| if model.game_campaign == 0 {
    Str.join_with(model.words, " ")
} else {
    Str.join_with(["game2", Str.join_with(model.words, " "), game_mode_str(model.mode), game_bool_str(model.ok), game_encode(model), "-", model.message], ";")
}

restore : Str -> Model
restore = |text| if Str.starts_with(text, "game1;") or Str.starts_with(text, "game2;") {
    # Feedback and messages can both contain semicolons. Split at the
    # game2 separator first, keeping the old layout for legacy saves.
    is_new = Str.starts_with(text, "game2;")
    sections = if is_new { Str.split_on(text, ";-;") } else { [text] }
    parts = Str.split_on(List.get(sections, 0) ?? "", ";")
    separated = List.len(sections) > 1
    encoded = if separated { Str.join_with(List.drop_first(parts, 4), ";") } else { List.get(parts, 4) ?? "" }
    words_part = List.get(parts, 1) ?? ""
    base = if Str.starts_with(words_part, "decode ") { update(init(0), 1, words_part) } else { init(0) }
    with_game = game_decode_into(base, encoded, is_new)
    {
        ..with_game,
        mode: game_mode_of(List.get(parts, 2) ?? "calc"),
        ok: (List.get(parts, 3) ?? "1") == "1",
        game_undo: "",
        message: if separated { Str.join_with(List.drop_first(sections, 1), ";-;") } else { Str.join_with(List.drop_first(parts, 6), ";") },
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
game_parse = |text| List.fold(Str.to_utf8(text), 0, |acc, b| if b >= 48 and b <= 57 and acc <= 1000000 { acc * 10 + (b - 48).to_u64() } else { acc })

game_clamp : U64, U64 -> U64
game_clamp = |value, cap| if value > cap { cap } else { value }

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
    model.game_seed.to_str(),
    model.game_bank.to_str(),
    model.game_hints.to_str(),
    model.game_debt.to_str(),
    model.game_feedback,
], "|")

## Forged snapshots are projected onto reachable states: answered
## rounds, misses, lives, win/loss, bank, score, hints and debt must
## all agree with each other, for game1 and game2 alike (a legacy
## prefix is not a bypass). Legacy game1 has no seed/bank/hints/debt
## fields: seed defaults 0, bank defaults to its score (then capped
## like any bank), hints floor at the recorded hint-used flag.
game_cumulative_max : U64 -> U64
game_cumulative_max = |n| if n == 0 { 0 } else if n == 1 { 900 } else { 200 * n * n + 1160 * n - 750 }

game_decode_into : Model, Str, Bool -> Model
game_decode_into = |model, text, is_new| {
    parts = Str.split_on(text, "|")
    field = |i| List.get(parts, i) ?? ""
    campaign = game_clamp(game_parse(field(3)), 20)
    feedback = Str.join_with(List.drop_first(parts, if is_new { 15 } else { 11 }), "|")
    # A host seed spans the full U64 range. Only quiz counters use the bounded parser.
    seed = if is_new { U64.from_str(field(11)) ?? 0 } else { 0 }
    if campaign == 0 {
        { ..model, game_on: Bool.False, game_over: Bool.False, game_won: Bool.False, game_campaign: 0, game_round: 0, game_score: 0, game_streak: 0, game_best: 0, game_lives: 0, game_correct: 0, game_hint_used: Bool.False, game_seed: seed, game_bank: 0, game_hints: 0, game_debt: 0, game_feedback: feedback, game_undo: "" }
    } else {
        rounds = game_rounds(campaign)
        max_lives = game_lives_for(campaign)
        round_raw = game_clamp(if game_parse(field(4)) == 0 { 1 } else { game_parse(field(4)) }, rounds)
        on_raw = field(0) == "1"
        over_raw = field(1) == "1"
        won_flag = field(2) == "1"
        answered0 = if on_raw { round_raw - 1 } else if over_raw or won_flag or game_parse(field(8)) == 0 { round_raw } else { round_raw - 1 }
        correct = game_clamp(game_parse(field(9)), answered0)
        answered = if answered0 - correct > max_lives { correct + max_lives } else { answered0 }
        lives = max_lives - (answered - correct)
        won = (won_flag or over_raw) and answered == rounds and lives > 0
        on = on_raw and lives > 0 and answered < rounds and !won
        over = !on and ((over_raw and (won or lives == 0)) or (on_raw and lives == 0))
        round = if on or (!over and !won and lives > 0) { answered + 1 } else { answered }
        hints0 = game_clamp(if is_new { game_parse(field(13)) } else if field(10) == "1" { 1 } else { 0 }, 3)
        # Only advancing a round clears a hint. Quit and the final
        # answer keep it, with at least one hint spent.
        hint_used = field(10) == "1" and (on or hints0 > 0)
        hints = if hint_used and hints0 == 0 { 1 } else { hints0 }
        debt = game_clamp(if is_new { game_parse(field(14)) } else { 0 }, 30 * hints)
        bank0 = game_clamp(if is_new { game_parse(field(12)) } else { game_parse(field(5)) }, game_cumulative_max(campaign - 1))
        # Exact max gross earnings for `correct` correct answers among
        # `answered` rounds: latest consecutive corrects maximise both
        # round and streak bonuses, giving correct * (base + 10 *
        # (last - 1)); a fatal miss (lives 0) must be the final round,
        # so corrects end one round earlier. Hint payments and debt
        # repayment only lower the score below bank + this bound.
        last_correct_round = if lives == 0 and answered > 0 { answered - 1 } else { answered }
        max_gain = if correct == 0 or last_correct_round == 0 { 0 } else { correct * (100 + (campaign - 1) * 50 + 10 * (last_correct_round - 1)) }
        score = game_clamp(game_parse(field(5)), bank0 + max_gain)
        bank = if bank0 > score + 30 * hints { score + 30 * hints } else { bank0 }
        streak = game_clamp(game_parse(field(6)), correct)
        # A game2 restart resets correct answers but retains the best
        # streak. No earlier campaign or attempt had more rounds.
        best0 = game_clamp(game_parse(field(7)), if !is_new and campaign == 1 { correct } else { rounds })
        best = if best0 < streak { streak } else { best0 }
        {
            ..model,
            game_on: on,
            game_over: over,
            game_won: won,
            game_campaign: campaign,
            game_round: round,
            game_score: score,
            game_streak: streak,
            game_best: best,
            game_lives: lives,
            game_correct: correct,
            game_hint_used: hint_used,
            game_seed: seed,
            game_bank: bank,
            game_hints: hints,
            game_debt: debt,
            game_feedback: feedback,
            game_undo: "",
        }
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
    { q: "White cotton sheets: wash60 bleach ironhigh, but one sheet says nobleach. Bleach the whole load?", opts: ["Yes, bleach everything", "No - split the load, the nobleach sheet must not be bleached", "Bleach only at 60 C", "ironhigh cancels nobleach"], ans: 2, hint: "One crossed-out triangle in the load wins.", why: "nobleach on any item forbids bleach for that item; split the load.", danger: Bool.True },
    { q: "Delicate dress: nodryclean noiron handwash. It is creased after hand washing. Safe fix?", opts: ["Iron high, 200 C", "Dry clean it", "Hang it and let creases fall out - no iron, no dry cleaning", "Tumble dry on normal heat"], ans: 3, hint: "Both the iron and the circle are crossed out.", why: "noiron and nodryclean leave gentle hanging as the safe option.", danger: Bool.True },
]

game_rounds : U64 -> U64
game_rounds = |campaign| 5 + if campaign > 3 { 3 } else { campaign }

game_lives_for : U64 -> U64
game_lives_for = |campaign| if campaign <= 1 { 3 } else if campaign == 2 { 2 } else { 1 }

## Seed permutes the question order (coprime stride) and rotates the
## option order differently each round, so a seed is a different
## variant, not decoration. Seed 0 is the original order throughout.
game_question : Model -> GameQ
game_question = |model| {
    round = if model.game_round == 0 { 1 } else { model.game_round }
    seed = model.game_seed
    idx = if model.game_campaign <= 1 {
        stride = if seed % 2 == 0 { 1 } else { 5 }
        (seed % 6 + (round - 1) * stride) % 6
    } else if model.game_campaign == 2 {
        6 + (seed % 7 + (round - 1) * (1 + seed % 6)) % 7
    } else {
        stride = match seed % 4 {
            0 => 1
            1 => 3
            2 => 7
            _ => 9
        }
        6 + (seed % 10 + (model.game_campaign - 3) * 3 + (round - 1) * stride) % 10
    }
    q = List.get(game_questions, idx) ?? { q: "What does wash40 mean?", opts: ["30 C", "40 C", "60 C", "Hand wash"], ans: 2, hint: "The number is the temperature.", why: "wash40 is at most 40 degrees C.", danger: Bool.False }
    rot = ((seed % 4) * ((round + 1) % 4)) % 4
    if rot == 0 {
        q
    } else {
        { ..q, opts: List.map_with_index(q.opts, |_opt, i| List.get(q.opts, (i + rot) % 4) ?? ""), ans: (q.ans + 3 - rot) % 4 + 1 }
    }
}

game_grade : U64, U64, U64 -> Str
game_grade = |correct, rounds, hints| {
    raw = if rounds == 0 { 0 } else { correct * 100 / rounds }
    pct = if raw > hints * 12 { raw - hints * 12 } else { 0 }
    if raw >= 100 and hints == 0 { "S" } else if pct >= 85 { "A" } else if pct >= 70 { "B" } else if pct >= 55 { "C" } else if pct >= 40 { "D" } else if pct >= 20 { "E" } else { "F" }
}

game_start : Model, U64, U64, U64 -> Model
game_start = |model, campaign, score, debt| {
    feedback = "Campaign ${campaign.to_str()} started: ${game_rounds(campaign).to_str()} rounds, ${game_lives_for(campaign).to_str()} lives. Answer with 1-4, hint costs 30 pts (max 3, debt if broke)."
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
        game_bank: score,
        game_hints: 0,
        game_debt: debt,
    }
}

## Restart the same campaign: seed, bank, best, hints spent and hint
## debt are preserved, so restarting cannot refund hints or farm score.
game_restart : Model -> Model
game_restart = |model| {
    started = game_start(model, model.game_campaign, model.game_bank, model.game_debt)
    feedback = "Campaign ${model.game_campaign.to_str()} restarted at your banked ${model.game_bank.to_str()} pts. Hints used (${model.game_hints.to_str()}/3) and debt (${model.game_debt.to_str()} pts) carry over."
    { ..started, game_hints: model.game_hints, game_best: model.game_best, message: feedback, game_feedback: feedback }
}

game_answer : Model, U64 -> Model
game_answer = |model, choice| {
    q = game_question(model)
    correct = choice == q.ans
    pts = 100 + (model.game_round - 1) * 10 + model.game_streak * 10 + (model.game_campaign - 1) * 50
    debt_paid = if correct and model.game_debt < pts { model.game_debt } else if correct { pts } else { 0 }
    debt = model.game_debt - debt_paid
    score = if correct { model.game_score + pts - debt_paid } else { model.game_score }
    streak = if correct { model.game_streak + 1 } else { 0 }
    lives = if correct { model.game_lives } else if model.game_lives > 0 { model.game_lives - 1 } else { 0 }
    correct_count = if correct { model.game_correct + 1 } else { model.game_correct }
    debt_text = if debt_paid > 0 { " (${debt_paid.to_str()} pts repaid hint debt)" } else { "" }
    base_feedback = if correct {
        "Correct! ${q.why} +${(pts - debt_paid).to_str()} pts${debt_text}."
    } else if q.danger {
        "DANGER - wrong. Correct was ${q.ans.to_str()}. ${q.why} That mistake can ruin the garment."
    } else {
        "Wrong. Correct was ${q.ans.to_str()}. ${q.why}"
    }
    rounds = game_rounds(model.game_campaign)
    if lives == 0 {
        feedback = "${base_feedback} Out of lives - campaign failed. Score ${score.to_str()}, grade F. Type restart to retry this campaign at your bank, play for a new run, or quit. next unlocks only after a win."
        { ..model, ok: Bool.True, message: feedback, game_on: Bool.False, game_over: Bool.True, game_won: Bool.False, game_score: score, game_streak: streak, game_best: if streak > model.game_best { streak } else { model.game_best }, game_lives: lives, game_correct: correct_count, game_feedback: feedback, game_undo: "", game_debt: debt }
    } else if model.game_round >= rounds {
        feedback = "${base_feedback} Campaign complete - you win! Score ${score.to_str()}, grade ${game_grade(correct_count, rounds, model.game_hints)}. Type next for a harder campaign, play to restart, or quit."
        { ..model, ok: Bool.True, message: feedback, game_on: Bool.False, game_over: Bool.True, game_won: Bool.True, game_score: score, game_streak: streak, game_best: if streak > model.game_best { streak } else { model.game_best }, game_lives: lives, game_correct: correct_count, game_feedback: feedback, game_undo: "", game_debt: debt }
    } else {
        { ..model, ok: Bool.True, message: base_feedback, game_round: model.game_round + 1, game_score: score, game_streak: streak, game_best: if streak > model.game_best { streak } else { model.game_best }, game_lives: lives, game_correct: correct_count, game_hint_used: Bool.False, game_feedback: base_feedback, game_undo: "", game_debt: debt }
    }
}

game_notice : Model, Str -> Try(Model, [NotGame])
game_notice = |model, message| Ok({ ..model, ok: Bool.False, message })

game_choice : Str -> U64
game_choice = |text| match game_lower(text) {
    "1" => 1
    "a" => 1
    "2" => 2
    "b" => 2
    "3" => 3
    "c" => 3
    "4" => 4
    "d" => 4
    _ => 0
}

game_command : Model, List(Str) -> Try(Model, [NotGame])
game_command = |model, words| {
    cmd = Commands.arg(words, 0)
    count = List.len(words)
    if cmd == "play" {
        if count != 1 {
            game_notice(model, "play takes no arguments. Type play to start. Nothing was changed.")
        } else if model.game_on {
            game_notice(model, "Quiz already running in campaign ${model.game_campaign.to_str()}. Answer 1-4, restart this campaign, or quit. Nothing was changed.")
        } else if model.game_campaign > 0 and !model.game_over and !model.game_won and model.game_lives > 0 {
            Ok(game_restart(model))
        } else {
            Ok(game_start(model, 1, 0, 0))
        }
    } else if cmd == "restart" {
        if count != 1 {
            game_notice(model, "restart takes no arguments. Nothing was changed.")
        } else if model.game_on or model.game_over {
            Ok(game_restart(model))
        } else {
            game_notice(model, "No campaign to restart. Type play to start the laundry quiz.")
        }
    } else if cmd == "next" {
        if count != 1 {
            game_notice(model, "next takes no arguments. Nothing was changed.")
        } else if model.game_over and model.game_won and model.game_campaign >= 20 {
            game_notice(model, "Campaign 20 is the summit - you are champion. Type restart to replay it at your bank, play for a new run, or quit.")
        } else if model.game_over and model.game_won {
            Ok(game_start(model, model.game_campaign + 1, model.game_score, model.game_debt))
        } else if model.game_over {
            game_notice(model, "next unlocks only after a win. Type restart to retry campaign ${model.game_campaign.to_str()} at your bank, or play for a new run.")
        } else if model.game_on {
            game_notice(model, "Finish this campaign first - next unlocks after a win.")
        } else {
            game_notice(model, "No finished campaign. Type play to start the laundry quiz.")
        }
    } else if cmd == "quit" {
        if count != 1 {
            game_notice(model, "quit takes no arguments. Nothing was changed.")
        } else if model.game_on or model.game_over {
            feedback = "Quiz closed. Final score ${model.game_score.to_str()} in campaign ${model.game_campaign.to_str()}. Decode a label any time."
            Ok({ ..model, ok: Bool.True, message: feedback, game_on: Bool.False, game_over: Bool.False, game_feedback: feedback, game_undo: "" })
        } else {
            game_notice(model, "No quiz running. Type play to start.")
        }
    } else if cmd == "hint" {
        if count != 1 {
            game_notice(model, "hint takes no arguments. Nothing was changed and no hint was spent.")
        } else if !model.game_on {
            game_notice(model, "No quiz running. Type play, then hint.")
        } else if model.game_hint_used {
            game_notice(model, "Hint already used this round. Answer 1-4.")
        } else if model.game_hints >= 3 {
            game_notice(model, "Hint cap reached: 3 hints per campaign. Answer 1-4 on your own.")
        } else {
            q = game_question(model)
            paid = if model.game_score >= 30 { 30 } else { model.game_score }
            owed = 30 - paid
            owed_text = if owed > 0 { ", ${owed.to_str()} pts as debt against future points" } else { "" }
            feedback = "Hint (-30 pts)${owed_text} (${(model.game_hints + 1).to_str()}/3): ${q.hint}"
            Ok({ ..model, ok: Bool.True, message: feedback, game_score: model.game_score - paid, game_debt: model.game_debt + owed, game_hints: model.game_hints + 1, game_hint_used: Bool.True, game_feedback: feedback, game_undo: "" })
        }
    } else if cmd == "undo" and (model.game_on or model.game_over) {
        game_notice(model, "Quiz moves are final - undo cannot take back an answer or refund a hint. Answer 1-4, restart, or quit.")
    } else if cmd == "answer" {
        if count != 2 {
            game_notice(model, "Answer with exactly one choice: answer 1, answer 2, answer 3 or answer 4. No turn was used.")
        } else if !model.game_on {
            game_notice(model, "No quiz running. Type play first.")
        } else {
            choice = game_choice(Commands.arg(words, 1))
            if choice < 1 or choice > 4 {
                game_notice(model, "Answer with a number from 1 to 4 (or a-d). No turn, life or point was used.")
            } else {
                Ok(game_answer(model, choice))
            }
        }
    } else if count == 1 and (cmd == "1" or cmd == "2" or cmd == "3" or cmd == "4" or cmd == "a" or cmd == "b" or cmd == "c" or cmd == "d" or cmd == "0" or cmd == "5" or cmd == "6" or cmd == "7" or cmd == "8" or cmd == "9") {
        if model.game_on {
            choice = game_choice(cmd)
            if choice < 1 or choice > 4 {
                game_notice(model, "Choices run 1 to 4 (or a-d). No turn, life or point was used.")
            } else {
                Ok(game_answer(model, choice))
            }
        } else {
            game_notice(model, "No quiz running, so that choice does nothing. Type play to start.")
        }
    } else {
        Err(NotGame)
    }
}

game_lines : Model -> List(Str)
game_lines = |model| {
    header = "Laundry quiz - campaign ${model.game_campaign.to_str()} round ${model.game_round.to_str()}/${game_rounds(model.game_campaign).to_str()} score ${model.game_score.to_str()} lives ${model.game_lives.to_str()} streak ${model.game_streak.to_str()} best ${model.game_best.to_str()} hints ${model.game_hints.to_str()}/3 debt ${model.game_debt.to_str()}"
    goal = "GOAL: finish all ${game_rounds(model.game_campaign).to_str()} rounds with a life left to win campaign ${model.game_campaign.to_str()} and unlock the harder next campaign."
    if model.game_over {
        danger = "DANGER: running out of lives ends the campaign with grade F; bleach, hot irons and forbidden cleaning can ruin a garment."
        tail = if model.game_won { "Type next for a harder campaign, restart to replay this one at your bank, play for a new run, or quit." } else { "Type restart to retry this campaign at your bank, play for a new run, or quit. next unlocks only after a win." }
        [header, goal, danger, model.game_feedback, tail]
    } else {
        q = game_question(model)
        danger = if q.danger {
            "DANGER: this symbol can ruin a garment if you get it wrong, and a wrong answer costs a life."
        } else {
            "DANGER: a wrong answer costs a life; bleach, hot irons and forbidden cleaning are the garment-killers."
        }
        opts = List.map_with_index(q.opts, |opt, i| "${(i + 1).to_str()}) ${opt}")
        List.concat([header, goal, danger, model.game_feedback, q.q], opts)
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
expect restore(snapshot(example(init(0)))) == example(init(0))
expect Str.contains(records(update(init(0), 1, "decode wash40 nobleach tumblelow")), "Do not bleach.")
semantic_document_ok : Model -> Bool
semantic_document_ok = |m| {
    rendered = view(m)
    match RocJson.decode(rendered) {
        Ok(doc) => RocJson.get_string_or(doc, "kind", "") == "semantic" and !Str.contains(rendered, "Buttons:")
        Err(_) => Bool.False
    }
}

expect semantic_document_ok(init(0))
expect semantic_document_ok(example(init(0)))
expect semantic_document_ok(update(init(0), 1, "play"))
expect action_tokens(update(init(0), 1, "play")) == ["1", "2", "3", "4", "hint", "restart", "quit"]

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
    legacy = restore("decode wash30 iron")
    legacy.ok and
        lines(legacy) == ["Machine wash cold, at most 30 degrees C.", "Iron on medium heat, at most 150 degrees C."] and
        snapshot(legacy) == "decode wash30 iron" and
        restore("unknown legacy") == init(0)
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
        !update(m4, 1, "next").ok and
        update(m4, 1, "restart").game_campaign == 1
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

## Quiz oracle: quiz moves are final - undo cannot resurrect a life or refund a hint.
expect {
    m1 = update(update(init(0), 1, "play"), 1, "1")
    m2 = update(m1, 1, "undo")
    m3 = update(update(init(0), 1, "play"), 1, "hint")
    m4 = update(m3, 1, "undo")
    !m2.ok and
        m2.game_lives == 2 and
        m2.game_round == 2 and
        !m4.ok and
        m4.game_hints == 1 and
        m4.game_debt == 30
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
    Str.starts_with(snapshot(m3), "game2;") and
        restore(snapshot(m3)) == m3 and
        Str.contains(records(m3), "game:laundry-quiz campaign=1")
}

## Catalog replay: preserve the exact clock seed, save bytes and next question.
expect {
    saved = "game2;;compare;1;1|0|0|1|2|0|0|0|2|0|0|1766560007919|0|0|0|Wrong. Correct was 1. ironlow is at most 110 degrees C.;-;Wrong. Correct was 1. ironlow is at most 110 degrees C."
    resumed = restore(saved)
    played = update(update(init(1766560007919), 1, "play"), 1, "d")
    snapshot(resumed) == saved and
        resumed.game_seed == played.game_seed and
        game_question(resumed) == game_question(played)
}

## Seed bounds are independent of score and campaign bounds.
expect {
    largest = update(init(18446744073709551615), 1, "play")
    overflow = restore("game2;;calc;1;1|0|0|1|1|0|0|0|3|0|0|18446744073709551616|0|0|0|start;-;start")
    restore(snapshot(largest)) == largest and overflow.game_seed == 0
}

## The cotton-sheet answer contains a semicolon in both feedback and message.
expect {
    answered = update(game_start(init(8), 3, 0, 0), 1, "2")
    Str.contains(answered.game_feedback, "; split the load.") and
        restore(snapshot(answered)) == answered
}

## The first campaign can restart with a better streak than this attempt.
expect {
    first = update(update(init(1766560007919), 1, "play"), 1, "1")
    again = update(first, 1, "restart")
    blocked = update(update(again, 1, "d"), 1, "undo")
    again.game_best == 1 and again.game_correct == 0 and
        restore(snapshot(again)) == again and
        !blocked.ok and blocked.game_best == 1 and blocked.game_streak == 0 and
        restore(snapshot(blocked)) == blocked
}

## Hints and debt survive quitting, a refused restart and a resumed attempt.
expect {
    first = update(update(init(1766560007919), 1, "play"), 1, "1")
    h1 = update(update(first, 1, "restart"), 1, "hint")
    h2 = update(update(h1, 1, "restart"), 1, "hint")
    closed = update(update(h2, 1, "quit"), 1, "restart")
    resumed = update(restore(snapshot(closed)), 1, "play")
    !closed.ok and closed.game_hint_used and closed.game_best == 1 and
        closed.game_hints == 2 and closed.game_debt == 60 and
        restore(snapshot(closed)) == closed and
        !resumed.game_hint_used and resumed.game_hints == 2 and
        update(resumed, 1, "1").game_score == 40
}

## Finishing on a hinted question retains the flag even after quit.
expect {
    start = update(init(0), 1, "play")
    last = List.fold(["2", "3", "1", "3", "2", "hint"], start, |m, cmd| update(m, 1, cmd))
    won = update(last, 1, "1")
    lost = List.fold(["1", "1", "hint", "2"], start, |m, cmd| update(m, 1, cmd))
    won.game_won and won.game_score == 870 and won.game_hint_used and
        lost.game_over and lost.game_lives == 0 and lost.game_debt == 30 and lost.game_hint_used and
        List.all([won, lost, update(won, 1, "quit"), update(lost, 1, "quit")], |m| restore(snapshot(m)) == m)
}

## Historical best is bounded by the actual campaign. Inactive hints need a spend.
expect {
    capped = restore("game2;;calc;1;0|0|0|1|1|0|9|99|3|0|1|0|0|0|90|closed;-;closed")
    legacy = restore("game1;;calc;1;1|0|0|1|2|100|1|99|3|1|0|ok;-;ok")
    capped.game_best == 6 and capped.game_streak == 0 and !capped.game_hint_used and
        capped.game_debt == 0 and legacy.game_best == 1
}

## Quiz oracle: legacy snapshots restore with the game off.
expect {
    legacy = restore("decode wash30 iron")
    legacy.game_campaign == 0 and
        !legacy.game_on and
        snapshot(legacy) == "decode wash30 iron"
}

## Quiz oracle: state-aware verbatim button rows, GOAL/DANGER lines, question options.
expect {
    m1 = update(init(0), 1, "play")
    Str.contains(stdio_view(init(0)), "Buttons: [decode wash40 nobleach tumblelow] [example] [play] [help]") and
        Str.contains(stdio_view(m1), "Buttons: [1] [2] [3] [4] [hint] [restart] [quit]") and
        Str.contains(stdio_view(update(m1, 1, "hint")), "Buttons: [1] [2] [3] [4] [restart] [quit]") and
        List.any(lines(m1), |l| Str.starts_with(l, "GOAL:")) and
        List.any(lines(m1), |l| Str.starts_with(l, "DANGER:")) and
        List.any(lines(m1), |l| Str.contains(l, "What does wash40 mean?")) and
        List.any(lines(m1), |l| Str.contains(l, "2) Machine wash warm"))
}

## Quiz oracle: button-only path wins campaign 1, then [next] escalates harder.
expect {
    m1 = update(init(0), 1, "play")
    won = update(update(update(update(update(update(m1, 1, "2"), 1, "3"), 1, "1"), 1, "3"), 1, "2"), 1, "1")
    c2 = update(won, 1, "next")
    Str.contains(stdio_view(won), "Buttons: [next] [restart] [play] [quit]") and
        c2.game_campaign == 2 and
        c2.game_lives == 2 and
        game_rounds(c2.game_campaign) == 7
}

## Quiz oracle: invalid inputs explain themselves and consume no turn, life or point.
expect {
    m1 = update(init(0), 1, "play")
    bad1 = update(m1, 1, "answer 9")
    bad2 = update(m1, 1, "5")
    bad3 = update(m1, 1, "answer")
    bad4 = update(m1, 1, "play extra")
    bad5 = update(m1, 1, "frobnicate")
    bad6 = update(init(0), 1, "")
    !bad1.ok and !bad2.ok and !bad3.ok and !bad4.ok and !bad5.ok and !bad6.ok and
        bad1.game_round == 1 and bad2.game_round == 1 and bad3.game_round == 1 and
        bad1.game_lives == 3 and bad1.game_score == 0 and
        Str.contains(bad1.message, "No turn") and
        Str.contains(bad5.message, "locked")
}

## Quiz oracle: hint at zero score is debt, repaid from the next correct answer; cap is 3.
expect {
    m1 = update(update(init(0), 1, "play"), 1, "hint")
    m2 = update(m1, 1, "2")
    h1 = update(update(init(0), 1, "play"), 1, "hint")
    h2 = update(update(h1, 1, "2"), 1, "hint")
    h3 = update(update(h2, 1, "3"), 1, "hint")
    h4 = update(update(h3, 1, "1"), 1, "hint")
    m1.game_score == 0 and
        m1.game_debt == 30 and
        m2.game_score == 70 and
        m2.game_debt == 0 and
        !h4.ok and
        h4.game_hints == 3 and
        Str.contains(h4.message, "Hint cap")
}

## Quiz oracle: decoder, example and workspace cannot leak answers mid-quiz.
expect {
    m1 = update(init(0), 1, "play")
    d = update(m1, 1, "decode wash40")
    e = update(m1, 1, "example")
    w = update(m1, 1, "history")
    !d.ok and !e.ok and !w.ok and
        d.game_round == 1 and
        List.any(lines(d), |l| Str.contains(l, "What does wash40 mean?"))
}

## Quiz oracle: restart preserves bank, hints and debt; case/aliases canonicalise.
expect {
    m1 = update(update(init(0), 1, "PLAY"), 1, "Hint")
    m2 = update(m1, 1, "ANSWER B")
    m3 = update(m2, 1, "restart")
    m2.game_score == 70 and
        m3.game_round == 1 and
        m3.game_score == 0 and
        m3.game_hints == 1 and
        lines(update(init(0), 1, "DECODE WASH40")) == ["Machine wash warm, at most 40 degrees C."]
}

## Quiz oracle: seed rotates the variant (question and option order).
expect {
    a = update(init(0), 1, "play")
    b = update(init(1), 1, "play")
    lines(a) != lines(b) and
        List.any(lines(b), |l| Str.contains(l, "nobleach"))
}

## Quiz oracle: forged snapshots clamp to reachable states, legacy game1 still restores.
expect {
    forged = restore("game2;decode wash40;calc;1;1|0|1|999|0|999999|99|99|99|99|1|7|999999|99|90|forged;-;hi")
    legacy = restore("game1;decode wash30;calc;1;1|0|0|1|2|100|1|1|3|1|0|feedback;-;msg")
    forged.game_campaign == 20 and
        forged.game_round >= 1 and
        forged.game_lives <= 1 and
        forged.game_correct <= 8 and
        forged.game_hints == 3 and
        forged.game_bank <= forged.game_score and
        legacy.game_on and
        legacy.game_round == 2 and
        legacy.game_seed == 0 and
        legacy.game_bank == 0
}

## Quiz oracle: seed 1 is a different variant and still winnable to completion.
expect {
    m1 = update(init(1), 1, "play")
    won = update(update(update(update(update(update(m1, 1, "1"), 1, "3"), 1, "1"), 1, "1"), 1, "1"), 1, "2")
    won.game_over and
        won.game_won and
        won.game_score == 900 and
        Str.contains(won.message, "grade S")
}

## Quiz oracle: win escalates through campaigns 2 and 3 to completion, snapshot exact.
expect {
    c1 = update(update(update(update(update(update(update(init(0), 1, "play"), 1, "2"), 1, "3"), 1, "1"), 1, "3"), 1, "2"), 1, "1")
    c2start = update(c1, 1, "next")
    c2 = update(update(update(update(update(update(update(c2start, 1, "2"), 1, "3"), 1, "4"), 1, "1"), 1, "3"), 1, "2"), 1, "4")
    c3start = update(c2, 1, "next")
    c3 = update(update(update(update(update(update(update(update(c3start, 1, "2"), 1, "3"), 1, "4"), 1, "1"), 1, "3"), 1, "2"), 1, "4"), 1, "1")
    c2.game_won and
        c2.game_score == 2370 and
        c3start.game_campaign == 3 and
        c3start.game_lives == 1 and
        c3.game_won and
        c3.game_score == 4530 and
        Str.contains(c3.message, "grade S") and
        restore(snapshot(c3)) == c3 and
        game_cumulative_max(2) == 2370 and
        game_cumulative_max(3) == 4530
}

## Quiz oracle: every grade S-E is reachable on a win (hints cost bands), F is the loss grade.
expect game_grade(6, 6, 0) == "S" and game_grade(6, 6, 1) == "A" and game_grade(5, 6, 0) == "B" and game_grade(4, 6, 0) == "C" and game_grade(4, 6, 1) == "D" and game_grade(4, 6, 3) == "E" and game_grade(0, 6, 0) == "F"

## Quiz oracle: button-only path also loses to completion, then [restart] retries.
expect {
    m1 = update(init(0), 1, "play")
    lost = update(update(update(m1, 1, "1"), 1, "1"), 1, "2")
    again = update(lost, 1, "restart")
    lost.game_over and
        !lost.game_won and
        Str.contains(stdio_view(lost), "Buttons: [restart] [play] [quit]") and
        again.game_on and
        again.game_campaign == 1 and
        again.game_lives == 3 and
        again.game_round == 1
}

## Quiz oracle: quit then play resumes at the bank with hints/debt kept; a fresh
## run after a loss clears debt and hints instead of carrying them forever.
expect {
    h = update(update(init(0), 1, "play"), 1, "hint")
    resumed = update(update(h, 1, "quit"), 1, "play")
    lost = update(update(update(h, 1, "1"), 1, "1"), 1, "2")
    fresh = update(lost, 1, "play")
    resumed.game_on and
        resumed.game_round == 1 and
        resumed.game_hints == 1 and
        resumed.game_debt == 30 and
        update(resumed, 1, "2").game_score == 70 and
        lost.game_over and
        !lost.game_won and
        fresh.game_on and
        fresh.game_campaign == 1 and
        fresh.game_score == 0 and
        fresh.game_hints == 0 and
        fresh.game_debt == 0
}

## Quiz oracle: junk answer tokens and extra args are zero-change refusals, and
## an unknown decoder command does not flip the workspace view mode.
expect {
    m1 = update(init(0), 1, "play")
    bad1 = update(m1, 1, "answer 1x")
    bad2 = update(m1, 1, "answer 01")
    bad3 = update(m1, 1, "1 extra")
    presets = update(example(init(0)), 1, "presets")
    junk = update(presets, 1, "frobnicate")
    !bad1.ok and !bad2.ok and !bad3.ok and
        bad1.game_round == 1 and bad2.game_round == 1 and bad3.game_round == 1 and
        bad1.game_lives == 3 and bad3.game_score == 0 and
        !junk.ok and
        lines(junk) == lines(presets)
}

## Quiz oracle: forged win/score/bank/correct/debt project onto reachable states.
expect {
    fake_win = restore("game2;decode wash40;calc;1;0|1|1|1|1|0|0|0|3|0|0|0|0|0|0|fake;-;msg")
    rich = restore("game2;decode wash40;calc;1;1|0|0|1|2|99999|1|1|3|1|0|0|99999|0|90|fake;-;msg")
    fake_legacy = restore("game1;decode wash40;calc;1;0|1|1|1|1|99999|0|0|3|0|0|fake;-;msg")
    !fake_win.game_won and
        !update(fake_win, 1, "next").ok and
        rich.game_bank == 0 and
        rich.game_score == 100 and
        rich.game_debt == 0 and
        rich.game_correct == 1 and
        !fake_legacy.game_won and
        fake_legacy.game_bank == 0 and
        fake_legacy.game_score == 0
}

## Quiz oracle: campaign 20 is the summit - next is refused and leaves the button row.
expect {
    champ = restore("game2;decode wash40;calc;1;0|1|1|20|8|93490|8|8|1|8|0|0|93490|0|0|champ;-;msg")
    champ.game_won and
        champ.game_campaign == 20 and
        !update(champ, 1, "next").ok and
        Str.contains(stdio_view(champ), "Buttons: [restart] [play] [quit]")
}
