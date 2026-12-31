import lib.RocNum
import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace
import util.WorkspaceModes
import lib.RocText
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

RentParams : {
    income : U64,
    pct : U64,
    deposit_months : U64,
    fees : U64,
    saving : U64,
}

## Done is only produced when restoring a pre-arcade challenge snapshot
## (round-at-a-time play); new play ends in Won or Lost.
ChPhase : [Idle, Active, Won, Lost, Done]

ChKind : [Ceiling, MoveIn, Months]

Model : {
    income : U64,
    pct : U64,
    deposit_months : U64,
    fees : U64,
    saving : U64,
    workspace : Workspace.State,
    ch_set : U64,
    ch_round : U64,
    ch_score : U64,
    ch_lives : U64,
    ch_streak : U64,
    ch_wins : U64,
    ch_banked : U64,
    ch_hints : U64,
    ch_debt : U64,
    ch_seed : U64,
    ch_phase : ChPhase,
    mode : ViewMode,
    message : Str,
    ok : Bool,
}

title = "Rent Affordability"
app_id = "rent-affordability"
help = "Enter yearly income in dollars, the rent rule percent, deposit months, fees in dollars and monthly saving in dollars. Try rent 60000 30 1 200 400. Challenge game: challenge, answer <amount> or a bare amount, hint (-30 pts, max 3 per set, unpaid cost becomes debt that quit/restart cannot refund), next after a win/loss, quit/off, reset keeps your setup. Five rounds, 3 lives; the calculator and workspace are locked mid-round so they cannot answer for you."
workspace_help = "Workspace: preset save/load/del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

view : Model -> Str
view = |model| layout(model, 80, 24)

## Declared verbatim, state-aware button row: every token shown is an
## exact command that works typed as-is in the text box, the
## default-controls deck and the Quake terminal. (Bracketed/capitalised
## spellings also canonicalise, but are never shown as labels.)
buttons : Model -> Str
buttons = |model| if model.ch_phase == Active {
    if model.ch_hints >= 3 { "Buttons: help quit reset" } else { "Buttons: hint help quit reset" }
} else if model.ch_phase == Idle {
    "Buttons: challenge example help reset"
} else {
    "Buttons: next challenge help quit reset"
}

panel : Model -> Panel.Data
panel = |model| {
    invite = if model.ch_phase == Idle {
        tab = if model.ch_debt == 0 and model.ch_hints == 0 {
            ""
        } else {
            " Tab carried in: ${model.ch_hints.to_str()}/3 hints used, ${model.ch_debt.to_str()} debt."
        }
        ["GOAL: type challenge for 5 escalating rent rounds, 3 lives, exact answers.${tab}"]
    } else {
        []
    }
    rows = List.concat(lines(model), List.append(invite, buttons(model)))
    { app_id, title, lines: rows, message: model.message, ok: model.ok }
}

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example or help (presets, history, compare, undo/redo, export)")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

## Typed commands are case/bracket-insensitive on the verb (and on the
## sub-verb of challenge/preset/pin/export/history), so every Buttons
## label works exactly as typed; canonicalisation happens before
## dispatch, so snapshots only ever carry the canonical form. Preset
## names keep their case. Unknown verbs and extra words are loud
## ERRORs, never silent, and never cost a life or points.
canonical_word : Str -> Str
canonical_word = |word| {
    kept = List.keep_if(Str.to_utf8(word), |b| b != 91 and b != 93)
    lowered = List.map(kept, |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    match Str.from_utf8(lowered) {
        Ok(text) => text
        Err(_) => ""
    }
}

canonical_verb : Str -> Str
canonical_verb = |word| {
    verb = canonical_word(word)
    if verb == "?" { "help" } else { verb }
}

canonical_words : List(Str) -> List(Str)
canonical_words = |words| {
    verb = canonical_verb(Commands.arg(words, 0))
    sub_verb = verb == "challenge" or verb == "preset" or verb == "pin" or verb == "export" or verb == "history"
    List.map_with_index(words, |word, index|
        if index == 0 { verb } else if index == 1 and sub_verb { canonical_word(word) } else { word }
    )
}

loud_err : Model, Str -> Model
loud_err = |model, msg| { ..model, mode: Calc, ok: Bool.False, message: "ERROR: ${msg}" }

is_bare_amount : Str -> Bool
is_bare_amount = |verb| List.any(["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "$", "-"], |prefix| Str.starts_with(verb, prefix))

## Calculator/workspace views are an oracle for the exact challenge
## answer, so they are locked while a round is active (undo/redo
## included: they can neither reveal an answer nor refund anything).
is_oracle_verb : Str -> Bool
is_oracle_verb = |verb| List.any(["rent", "example", "preset", "presets", "history", "pin", "compare", "undo", "redo", "export"], |known| known == verb)

is_known_verb : Str -> Bool
is_known_verb = |verb| List.any(["rent", "challenge", "answer", "hint", "next", "quit", "off", "help", "reset", "example", "preset", "presets", "history", "pin", "compare", "undo", "redo", "export"], |known| known == verb)

## Exact arity/sub-verb forms for the calculator and workspace verbs,
## checked here rather than trusting dispatch/workspace handling:
## junk like "undo now", "example please" or "export foo" must be a
## loud ERROR that executes nothing, in every phase. Challenge verbs
## check their own arity in challenge_cmd; reset is checked in update.
well_formed_words : List(Str) -> Bool
well_formed_words = |words| {
    verb = Commands.arg(words, 0)
    sub = Commands.arg(words, 1)
    if List.any(["help", "example", "presets", "compare", "undo", "redo"], |known| known == verb) {
        List.len(words) == 1
    } else if verb == "rent" {
        List.len(words) == 6
    } else if verb == "history" {
        List.len(words) == 1 or (List.len(words) == 2 and sub == "clear")
    } else if verb == "pin" {
        List.len(words) == 2 and (sub == "a" or sub == "b")
    } else if verb == "export" {
        List.len(words) == 2 and List.any(["csv", "md", "json", "graph"], |known| known == sub)
    } else if verb == "preset" {
        List.len(words) == 3 and List.any(["save", "load", "del"], |known| known == sub)
    } else {
        Bool.True
    }
}

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    words = canonical_words(List.keep_if(Str.split_on(raw, " "), |word| !Str.is_empty(word)))
    verb = Commands.arg(words, 0)
    if List.is_empty(words) {
        loud_err(model, "empty command - use the Buttons row, or type help.")
    } else if verb == "reset" {
        if List.len(words) == 1 {
            ch_reset(model)
        } else {
            loud_err(model, "enter reset alone - it keeps your calculator setup and banked score.")
        }
    } else if model.ch_phase == Active and is_oracle_verb(verb) {
        loud_err(model, "calculator and workspace are locked during a challenge round - answer, hint, quit, or reset. ${ch_prompt(model)}")
    } else if !is_known_verb(verb) and !(model.ch_phase == Active and is_bare_amount(verb)) {
        loud_err(model, "unknown command '${verb}' - use the Buttons row, or type help.")
    } else if !well_formed_words(words) {
        loud_err(model, "invalid command '${verb}' with those words - type help for exact forms. No game state changed.")
    } else {
        Commands.dispatch(model, Str.join_with(words, " "), 160, "${help} ${workspace_help}", { reset: init, example, apply })
    }
}

hundredths : U64 -> Str
hundredths = |n| {
    units = n / 100
    "${units.to_str()}.${RocText.zero_pad(n % 100, 2)}"
}

init : U64 -> Model
init = |seed| {
    income: 0,
    pct: 0,
    deposit_months: 0,
    fees: 0,
    saving: 0,
    workspace: Workspace.initial(Workspace.default_history_cap),
    ch_set: 0,
    ch_round: 0,
    ch_score: 0,
    ch_lives: 0,
    ch_streak: 0,
    ch_wins: 0,
    ch_banked: 0,
    ch_hints: 0,
    ch_debt: 0,
    ch_seed: seed % 1000000,
    ch_phase: Idle,
    mode: Calc,
    message: help,
    ok: Bool.True,
}

example : Model -> Model
example = |model| apply(model, ["rent", "60000", "30", "1", "200", "400"])

apply : Model, List(Str) -> Model
apply = |model, words| if is_challenge_cmd(model, words) {
    challenge_cmd(model, words)
} else {
    match try_workspace(model, words) {
        Ok(next) => if next.ok { next } else { { ..next, message: "ERROR: ${next.message}" } }
        Err(NotWorkspace) => apply_calc(model, words)
    }
}

## Challenge commands are intercepted before the workspace so they never
## commit a workspace entry. A bare number counts as an answer only while
## a round is active, so idle calculator input keeps its legacy errors.
is_challenge_cmd : Model, List(Str) -> Bool
is_challenge_cmd = |model, words| {
    verb = Commands.arg(words, 0)
    verb == "challenge" or
        verb == "answer" or
        verb == "hint" or
        verb == "next" or
        verb == "quit" or
        verb == "off" or
        (model.ch_phase == Active and List.len(words) == 1 and is_bare_amount(verb))
}

parse_rent : List(Str) -> Try(RentParams, Str)
parse_rent = |words| {
    income = Portions.amount(Commands.arg(words, 1), 2)
    pct = Portions.amount(Commands.arg(words, 2), 0)
    deposit_months = Portions.amount(Commands.arg(words, 3), 0)
    fees = Portions.amount(Commands.arg(words, 4), 2)
    saving = Portions.amount(Commands.arg(words, 5), 2)
    if Commands.arg(words, 0) != "rent" or List.len(words) != 6 {
        Err(help)
    } else if income == 0 or income > 99999999 {
        Err("Enter a yearly income from $0.01 to $999999.99.")
    } else if pct == 0 or pct > 100 {
        Err("Choose a whole rent rule percentage from 1 to 100.")
    } else if deposit_months > 12 {
        Err("Enter a deposit from 0 to 12 months of rent.")
    } else if fees > 99999999 {
        Err("Enter fees from $0 to $999999.99.")
    } else if saving == 0 or saving > 99999999 {
        Err("Enter a monthly saving from $0.01 to $999999.99.")
    } else {
        Ok({ income, pct, deposit_months, fees, saving })
    }
}

format_rent_cmd : RentParams -> Str
format_rent_cmd = |r|
    "rent ${hundredths(r.income)} ${r.pct.to_str()} ${r.deposit_months.to_str()} ${hundredths(r.fees)} ${hundredths(r.saving)}"

apply_calc : Model, List(Str) -> Model
apply_calc = |model, words| match parse_rent(words) {
    Err(msg) => { ..model, mode: Calc, ok: Bool.False, message: "ERROR: ${msg}" }
    Ok(r) => {
        input = format_rent_cmd(r)
        summary = Str.join_with(calc_lines_for(r), " | ")
        ws1 = Workspace.commit(model.workspace, { input, summary })
        ws2 = Workspace.record_entry(ws1, "rent", input, summary)
        {
            income: r.income,
            pct: r.pct,
            deposit_months: r.deposit_months,
            fees: r.fees,
            saving: r.saving,
            workspace: ws2,
            ch_set: model.ch_set,
            ch_round: model.ch_round,
            ch_score: model.ch_score,
            ch_lives: model.ch_lives,
            ch_streak: model.ch_streak,
            ch_wins: model.ch_wins,
            ch_banked: model.ch_banked,
            ch_hints: model.ch_hints,
            ch_debt: model.ch_debt,
            ch_seed: model.ch_seed,
            ch_phase: model.ch_phase,
            mode: Calc,
            ok: Bool.True,
            message: "Ceiling rounds down to the cent. Move-in total is before any last-month prepayment beyond the deposit months entered.",
        }
    }
}

load_active_fields : Model, Workspace.State, Str -> Model
load_active_fields = |model, ws, msg| {
    if Str.is_empty(ws.active.input) {
        { ..model, income: 0, pct: 0, deposit_months: 0, fees: 0, saving: 0, workspace: ws, mode: Calc, ok: Bool.True, message: msg }
    } else {
        match parse_rent(Str.split_on(ws.active.input, " ")) {
            Ok(r) => {
                income: r.income,
                pct: r.pct,
                deposit_months: r.deposit_months,
                fees: r.fees,
                saving: r.saving,
                workspace: ws,
                ch_set: model.ch_set,
                ch_round: model.ch_round,
                ch_score: model.ch_score,
                ch_lives: model.ch_lives,
                ch_streak: model.ch_streak,
                ch_wins: model.ch_wins,
                ch_banked: model.ch_banked,
                ch_hints: model.ch_hints,
                ch_debt: model.ch_debt,
                ch_seed: model.ch_seed,
                ch_phase: model.ch_phase,
                mode: Calc,
                ok: Bool.True,
                message: msg,
            }
            Err(_) => { ..model, workspace: ws, mode: Calc, ok: Bool.False, message: "Stored snapshot could not be parsed." }
        }
    }
}

try_workspace : Model, List(Str) -> Try(Model, [NotWorkspace])
try_workspace = |model, words| WorkspaceModes.apply(model, words, { preset: handle_preset, pin: handle_pin, restore: load_active_fields, presets_message })

handle_preset : Model, List(Str) -> Model
handle_preset = |model, words| WorkspaceModes.preset(model, words, "Run a rent calculation", load_active_fields)

handle_pin : Model, List(Str) -> Model
handle_pin = |model, words| WorkspaceModes.pin(model, words, "Run a rent calculation")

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
        (Pinned(a), Pinned(b)) =>
            match (parse_rent(Str.split_on(a.input, " ")), parse_rent(Str.split_on(b.input, " "))) {
                (Ok(ra), Ok(rb)) => {
                    rent_a = ceiling_for(ra)
                    rent_b = ceiling_for(rb)
                    move_a = rent_a + rent_a * ra.deposit_months + ra.fees
                    move_b = rent_b + rent_b * rb.deposit_months + rb.fees
                    [
                        slot_a_line,
                        slot_b_line,
                        "Rent ceiling: A=$${hundredths(rent_a)}, B=$${hundredths(rent_b)} | Move-in: A=$${hundredths(move_a)}, B=$${hundredths(move_b)}",
                    ]
                }
                _ => [slot_a_line, slot_b_line]
            }
        _ => [slot_a_line, slot_b_line]
    }
}

ceiling_for : RentParams -> U64
ceiling_for = |r| r.income * r.pct / 1200

ceiling : Model -> U64
ceiling = |m| ceiling_for({ income: m.income, pct: m.pct, deposit_months: m.deposit_months, fees: m.fees, saving: m.saving })

move_in_for : RentParams -> U64
move_in_for = |r| {
    rent = ceiling_for(r)
    rent + rent * r.deposit_months + r.fees
}

months_for : RentParams -> U64
months_for = |r| (move_in_for(r) + r.saving - 1) / r.saving

calc_lines_for : RentParams -> List(Str)
calc_lines_for = |r| {
    rent = ceiling_for(r)
    deposit = rent * r.deposit_months
    move_in = move_in_for(r)
    months = months_for(r)
    [
        "Rent ceiling: $${hundredths(rent)} per month",
        "Move-in total: $${hundredths(move_in)}",
        "Deposit: $${hundredths(deposit)}",
        "Months to save: ${months.to_str()}",
    ]
}

lines : Model -> List(Str)
lines = |m| match m.mode {
    Calc => {
        base = if m.ch_phase == Active {
            ["Calculator locked during the challenge round - its results return when the set ends or you quit."]
        } else if m.income == 0 or !m.ok {
            []
        } else {
            calc_lines_for({ income: m.income, pct: m.pct, deposit_months: m.deposit_months, fees: m.fees, saving: m.saving })
        }
        List.concat(base, challenge_lines(m))
    }
    Presets => {
        presets = Workspace.list_presets(m.workspace)
        if List.is_empty(presets) {
            ["No saved presets. Use preset save <name>."]
        } else {
            List.map(presets, |p| "${p.name}: ${p.input} -> ${p.summary}")
        }
    }
    History => {
        entries = Workspace.recent_entries(m.workspace)
        if List.is_empty(entries) {
            ["No history entries yet."]
        } else {
            List.map(entries, |e| "#${e.seq.to_str()} [${e.label}] ${e.input} -> ${e.summary}")
        }
    }
    Compare => compare_lines(m.workspace)
    Export(Csv) => Str.split_on(Workspace.to_csv(m.workspace), "\n")
    Export(Md) => Str.split_on(Workspace.to_markdown(m.workspace), "\n")
    Export(Json) => [Workspace.to_json(m.workspace)]
    Export(Graph) => {
        out = Workspace.to_graph_records(m.workspace, app_id)
        if Str.is_empty(out) { ["No graph records yet."] } else { Str.split_on(out, "\n") }
    }
}

## Challenge state rides the snapshot as a canonical suffix
## ("challenge <set> <round> <score> <lives> <streak> <wins> <banked>
## <phase> <hints> <debt> <seed>"), additive over the first-pass
## 9-token suffix and the pre-arcade 6-token suffix, both of which
## still restore. While idle only a nonzero seed is carried ("seed
## <n>"), so legacy idle snapshots stay byte-identical -- unless a
## hint/debt tab is outstanding (quit/restart never refunds it), in
## which case the additive form is "seed <n> <hints> <debt>".
## Decoding is consistency-bounded: a forged suffix cannot claim
## more net score than the wins so far can have earned, wins that do
## not match the round/phase, more hints than the cap, or an
## out-of-range seed -- it is rejected whole, leaving the calculator
## part restored.
snapshot : Model -> Str
snapshot = |m| {
    rent_part = if m.income == 0 { "" } else {
        format_rent_cmd({ income: m.income, pct: m.pct, deposit_months: m.deposit_months, fees: m.fees, saving: m.saving })
    }
    if m.ch_phase == Idle {
        seed_part = if m.ch_hints == 0 and m.ch_debt == 0 {
            if m.ch_seed == 0 { "" } else { "seed ${m.ch_seed.to_str()}" }
        } else {
            "seed ${m.ch_seed.to_str()} ${m.ch_hints.to_str()} ${m.ch_debt.to_str()}"
        }
        if Str.is_empty(seed_part) {
            rent_part
        } else if Str.is_empty(rent_part) {
            seed_part
        } else {
            "${rent_part} ${seed_part}"
        }
    } else {
        token = "challenge ${m.ch_set.to_str()} ${m.ch_round.to_str()} ${m.ch_score.to_str()} ${m.ch_lives.to_str()} ${m.ch_streak.to_str()} ${m.ch_wins.to_str()} ${m.ch_banked.to_str()} ${ch_phase_token(m.ch_phase)} ${m.ch_hints.to_str()} ${m.ch_debt.to_str()} ${m.ch_seed.to_str()}"
        if Str.is_empty(rent_part) { token } else { "${rent_part} ${token}" }
    }
}

restore : Str -> Model
restore = |text| {
    words = List.keep_if(Str.split_on(text, " "), |word| !Str.is_empty(word))
    if Commands.arg(words, 0) == "rent" {
        base = update(init(0), 1, Str.join_with(List.take_first(words, 6), " "))
        if base.ok { ch_decode(base, List.drop_first(words, 6)) } else { base }
    } else if Commands.arg(words, 0) == "challenge" or Commands.arg(words, 0) == "seed" {
        ch_decode(init(0), words)
    } else {
        init(0)
    }
}

ch_phase_token : ChPhase -> Str
ch_phase_token = |phase| match phase {
    Idle => "i"
    Active => "a"
    Won => "w"
    Lost => "l"
    Done => "d"
}

parse_count : Str -> U64
parse_count = |text| if text == "0" { 0 } else { Portions.amount(text, 0) }

ch_restored : Model, U64, U64, U64, U64, U64, U64, U64, ChPhase, U64, U64, U64 -> Model
ch_restored = |model, set_no, round, score, lives, streak, wins, banked, phase, hints, debt, seed| {
    next = {
        ..model,
        ch_set: set_no,
        ch_round: round,
        ch_score: score,
        ch_lives: lives,
        ch_streak: streak,
        ch_wins: wins,
        ch_banked: banked,
        ch_hints: hints,
        ch_debt: debt,
        ch_seed: seed,
        ch_phase: phase,
        mode: Calc,
        ok: Bool.True,
    }
    { ..next, message: Commands.arg(challenge_lines(next), 0) }
}

## Most points the first `wins` rounds can have earned (100 x round
## plus 25 x streak, streak unbroken): 0, 100, 325, 675, 1150, 1750.
ch_max_gains : U64 -> U64
ch_max_gains = |wins| match wins {
    0 => 0
    1 => 100
    2 => 325
    3 => 675
    4 => 1150
    _ => 1750
}

## Shared consistency bounds for the 9- and 12-token suffixes. The
## 12-token form additionally requires score >= banked (penalties are
## paid from earned points or become debt, never from the bank).
## Net of debt, score over banked cannot exceed what the wins so far
## can have earned -- a forged "round 5, 4 wins, 1750 pts" is
## rejected, not bankable. Done (pre-arcade final grade, wins could
## be any subset of rounds) keeps the plain 1750 cap. Wins below
## round - 1 are accepted so a pre-arcade restore (earlier rounds
## lost) round-trips through its own snapshot. Every bound is
## checked before the arithmetic that relies on it, so forged huge
## tokens cannot overflow: set_no is capped before 1750 * set_no,
## banked and debt before they are added to.
ch_suffix_valid : U64, U64, U64, U64, U64, U64, U64, ChPhase, U64, U64, U64, Bool -> Bool
ch_suffix_valid = |set_no, round, score, lives, streak, wins, banked, phase, hints, debt, seed, strict| {
    wins_match = if wins > 5 {
        Bool.False
    } else {
        match phase {
            Active => wins < round
            Won => round == 5 and wins == 5
            Lost => wins < round
            Done => round == 5
            Idle => Bool.False
        }
    }
    set_no != Portions.invalid and set_no <= 999 and
        banked != Portions.invalid and banked <= 1750 * set_no and
        round >= 1 and round <= 5 and
        lives <= 3 and
        streak != Portions.invalid and streak <= wins and
        wins <= 5 and wins_match and
        hints <= 3 and
        debt != Portions.invalid and debt <= 999999 and
        seed != Portions.invalid and seed <= 999999 and
        phase != Idle and
        (phase != Lost or lives == 0) and
        (phase == Lost or lives >= 1) and
        score != Portions.invalid and score <= banked + 1750 and
        (!strict or score >= banked) and
        (phase == Done or score <= banked + debt + ch_max_gains(wins))
}

ch_decode : Model, List(Str) -> Model
ch_decode = |model, words| {
    if Commands.arg(words, 0) == "seed" {
        seed = parse_count(Commands.arg(words, 1))
        hints = if List.len(words) == 4 { parse_count(Commands.arg(words, 2)) } else { 0 }
        debt = if List.len(words) == 4 { parse_count(Commands.arg(words, 3)) } else { 0 }
        if (List.len(words) == 2 or List.len(words) == 4) and
            seed != Portions.invalid and seed <= 999999 and
            hints <= 3 and
            debt != Portions.invalid and debt <= 999999 {
            { ..model, ch_seed: seed, ch_hints: hints, ch_debt: debt }
        } else {
            model
        }
    } else if Commands.arg(words, 0) != "challenge" {
        model
    } else if List.len(words) == 12 or List.len(words) == 9 {
        set_no = parse_count(Commands.arg(words, 1))
        round = parse_count(Commands.arg(words, 2))
        score = parse_count(Commands.arg(words, 3))
        lives = parse_count(Commands.arg(words, 4))
        streak = parse_count(Commands.arg(words, 5))
        wins = parse_count(Commands.arg(words, 6))
        banked = parse_count(Commands.arg(words, 7))
        token = Commands.arg(words, 8)
        phase = match token {
            "a" => Active
            "w" => Won
            "l" => Lost
            "d" => Done
            _ => Idle
        }
        hints = if List.len(words) == 12 { parse_count(Commands.arg(words, 9)) } else { 0 }
        debt = if List.len(words) == 12 { parse_count(Commands.arg(words, 10)) } else { 0 }
        seed = if List.len(words) == 12 { parse_count(Commands.arg(words, 11)) } else { 0 }
        if ch_suffix_valid(set_no, round, score, lives, streak, wins, banked, phase, hints, debt, seed, List.len(words) == 12) {
            ch_restored(model, set_no, round, score, lives, streak, wins, banked, phase, hints, debt, seed)
        } else {
            model
        }
    } else if List.len(words) == 6 {
        ## Pre-arcade suffix: "challenge <round> <score> <streak> <wins>
        ## <phase>", where w/l meant that round had finished. Resume at
        ## the next round with a fresh 3 lives; d was the final grade.
        ## Score cannot exceed what the rounds played so far could
        ## earn, and wins cannot exceed rounds played, so a forged
        ## "challenge 5 1750 5 5 a" or "challenge 1 1750 0 0 w" is
        ## rejected instead of resuming one answer from a banked S.
        round = parse_count(Commands.arg(words, 1))
        score = parse_count(Commands.arg(words, 2))
        streak = parse_count(Commands.arg(words, 3))
        wins = parse_count(Commands.arg(words, 4))
        token = Commands.arg(words, 5)
        played = if token == "a" and round >= 1 and round <= 5 { round - 1 } else { round }
        valid = round >= 1 and round <= 5 and
            score != Portions.invalid and score <= ch_max_gains(played) and
            streak != Portions.invalid and streak <= wins and
            wins <= played and
            (token == "a" or token == "w" or token == "l" or token == "d")
        if !valid {
            model
        } else if token == "a" {
            ch_restored(model, 0, round, score, 3, streak, wins, 0, Active, 0, 0, 0)
        } else if token == "d" {
            ch_restored(model, 0, 5, score, 3, streak, wins, 0, Done, 0, 0, 0)
        } else if round < 5 {
            ch_restored(model, 0, round + 1, score, 3, streak, wins, 0, Active, 0, 0, 0)
        } else if token == "w" {
            ch_restored(model, 0, 5, score, 3, streak, wins, 0, Won, 0, 0, 0)
        } else {
            ch_restored(model, 0, 5, score, 0, streak, wins, 0, Lost, 0, 0, 0)
        }
    } else {
        model
    }
}

## --- Arcade challenge: 5 escalating rounds, 3 lives ------------------
## Scenarios are fixed by set, round and seed variant (seed % 8; seed 0
## is the legacy scenario set, so old snapshots play identically):
## rent ceiling, move-in total, months to save, then exact-cent
## move-in totals. Expected answers are computed with
## ceiling_for/move_in_for/months_for, never hard-coded. Correct
## scores 100 x round plus 25 x streak. A wrong answer costs 50
## points and a life; a hint costs 30 points, at most 3 per set.
## Penalties are paid only from points earned above the banked
## score; any shortfall becomes debt that future correct answers pay
## off first, so a hint or wrong guess at score 0 is never free and
## no escape refunds it: hints used and debt survive retry, reset,
## a fresh challenge, and quit-then-challenge alike.
## next after a win banks the score into a harder set; next after a
## loss, reset, a fresh challenge, and quit all advance the seed
## variant, so revealed/memorised answers never replay. The
## calculator and workspace are locked mid-round (see update).
ChSpec : {
    params : RentParams,
    kind : ChKind,
}

ch_spec : U64, U64, U64 -> ChSpec
ch_spec = |set_no, round, seed| {
    base = match round {
        1 => { params: { income: 4800000, pct: 30, deposit_months: 0, fees: 0, saving: 40000 }, kind: Ceiling }
        2 => { params: { income: 7200000, pct: 25, deposit_months: 1, fees: 30000, saving: 50000 }, kind: MoveIn }
        3 => { params: { income: 5400000, pct: 30, deposit_months: 2, fees: 15000, saving: 60000 }, kind: Months }
        4 => { params: { income: 9600000, pct: 28, deposit_months: 1, fees: 46000, saving: 70000 }, kind: MoveIn }
        _ => { params: { income: 12500000, pct: 32, deposit_months: 2, fees: 50000, saving: 80000 }, kind: MoveIn }
    }
    ## Harder sets lift income, the rent-rule percent, fees and saving;
    ## the lift caps at internal set 4, as in sale-price. The seed
    ## variant lifts income/fees/saving further so each seed (and each
    ## retry, which advances it) deals different numbers, and a slower
    ## cycle lift (one step per 8 seeds) means the board does not
    ## repeat after 8 quits/resets -- the combined period is 512
    ## advances. Seeds 0-7 deal exactly the boards they always did.
    lift = if set_no > 4 { 4 } else { set_no }
    variant = seed % 8
    cycle = (seed / 8) % 64
    {
        kind: base.kind,
        params: {
            income: base.params.income + lift * 360000 + variant * 600000 + cycle * 120000,
            pct: base.params.pct + lift,
            deposit_months: base.params.deposit_months,
            fees: base.params.fees + lift * 2500 + variant * 500 + cycle * 100,
            saving: base.params.saving + lift * 5000 + variant * 1000 + cycle * 100,
        },
    }
}

## Months answers are encoded in hundredths so answer parsing is uniform:
## a bare whole-month count parses to that many hundreds.
ch_expected : ChSpec -> U64
ch_expected = |spec| match spec.kind {
    Ceiling => ceiling_for(spec.params)
    MoveIn => move_in_for(spec.params)
    Months => months_for(spec.params) * 100
}

## Scenario money is always whole dollars.
ch_dollars : U64 -> Str
ch_dollars = |cents| {
    dollars = cents / 100
    "$${dollars.to_str()}"
}

ch_scenario_prompt : U64, ChSpec -> Str
ch_scenario_prompt = |round, spec| {
    p = spec.params
    dep_word = if p.deposit_months == 1 { "month" } else { "months" }
    match spec.kind {
        Ceiling => "Round ${round.to_str()}: ${ch_dollars(p.income)}/yr, ${p.pct.to_str()}% rule."
        MoveIn => "Round ${round.to_str()}: ${ch_dollars(p.income)}/yr, ${p.pct.to_str()}%, ${p.deposit_months.to_str()} deposit ${dep_word}, ${ch_dollars(p.fees)} fees."
        Months => "Round ${round.to_str()}: ${ch_dollars(p.income)}/yr, ${p.pct.to_str()}%, ${p.deposit_months.to_str()} deposit ${dep_word}, ${ch_dollars(p.fees)} fees, save ${ch_dollars(p.saving)}/mo."
    }
}

ch_goal : ChKind -> Str
ch_goal = |kind| match kind {
    Ceiling => "Answer the monthly rent ceiling."
    MoveIn => "Answer the move-in total, exact to the cent."
    Months => "Answer months to save for move-in."
}

## Formula only: a hint never prints the ceiling, move-in total, or
## any other intermediate amount that would hand over the answer.
ch_hint_text : ChSpec -> Str
ch_hint_text = |spec| match spec.kind {
    Ceiling => "Hint: ceiling = income x pct / 12, with pct as a percent; it floors to the cent."
    MoveIn => "Hint: ceiling = income x pct / 12, floored to the cent; move-in = ceiling x (1 + deposit months) + fees. Work the ceiling first and keep its cents."
    Months => "Hint: move-in = ceiling x (1 + deposit months) + fees, with ceiling = income x pct / 12 floored to the cent; months = move-in / monthly saving, rounded up."
}

ch_answer_text : ChSpec -> Str
ch_answer_text = |spec| match spec.kind {
    Months => {
        months = months_for(spec.params)
        "${months.to_str()} months"
    }
    _ => "$${hundredths(ch_expected(spec))}"
}

## Pay a penalty from points earned above the banked score; the
## shortfall becomes debt.
ch_charge : Model, U64 -> { score : U64, debt : U64 }
ch_charge = |model, cost| {
    earned = RocNum.sub_floor(model.ch_score, model.ch_banked)
    paid = if earned >= cost { cost } else { earned }
    { score: model.ch_score - paid, debt: model.ch_debt + (cost - paid) }
}

## Grade is on points earned this set net of debt, so a banked score
## cannot carry it; grade S also needs all 3 lives intact. A flawless
## set earns 1750; a set replayed after a loss carries its debt, so
## it cannot reach S.
ch_grade : Model -> Str
ch_grade = |model| {
    earned = RocNum.sub_floor(model.ch_score, model.ch_banked + model.ch_debt)
    if earned >= 1650 and model.ch_lives == 3 { "S" } else if earned >= 1300 { "A" } else if earned >= 1000 { "B" } else if earned >= 600 { "C" } else if earned >= 300 { "D" } else { "F" }
}

ch_prompt : Model -> Str
ch_prompt = |model| {
    spec = ch_spec(model.ch_set, model.ch_round, model.ch_seed)
    set_no = model.ch_set + 1
    set_part = if model.ch_set == 0 { "" } else { " (set ${set_no.to_str()})" }
    debt_part = if model.ch_debt == 0 { "" } else { " | Debt: ${model.ch_debt.to_str()}" }
    danger = if model.ch_phase == Active and model.ch_lives == 1 { " DANGER: 1 life left!" } else { "" }
    "Challenge round ${model.ch_round.to_str()}/5${set_part} | Score: ${model.ch_score.to_str()} | Lives: ${model.ch_lives.to_str()} | Streak: ${model.ch_streak.to_str()} | Wins: ${model.ch_wins.to_str()} | Hints: ${model.ch_hints.to_str()}/3${debt_part} - ${ch_scenario_prompt(model.ch_round, spec)} ${ch_goal(spec.kind)}${danger}"
}

challenge_lines : Model -> List(Str)
challenge_lines = |m| match m.ch_phase {
    Active => {
        goal = "GOAL: enter the exact answer each round (answer <amount> or a bare amount); correct scores 100 x round + 25 x streak, wrong -50 pts and a life, hint -30 pts (max 3 per set, shortfall becomes debt). Calculator locked mid-round."
        if m.ch_lives == 1 {
            [ch_prompt(m), goal, "DANGER: 1 life left - one more wrong answer loses the set."]
        } else {
            [ch_prompt(m), goal]
        }
    }
    Won => [
        "=== CHALLENGE WON === Grade ${ch_grade(m)} | Score: ${m.ch_score.to_str()} | Lives: ${m.ch_lives.to_str()} | Wins: ${m.ch_wins.to_str()}/5",
        "GOAL met. Enter next for a harder set (score banked), challenge to restart, reset to replay this set, or quit/off.",
    ]
    Lost => [
        "=== CHALLENGE LOST === Grade ${ch_grade(m)} | Score: ${m.ch_score.to_str()} | Round: ${m.ch_round.to_str()}/5 | Wins: ${m.ch_wins.to_str()}/5",
        "Enter next to retry this set at the banked score with new numbers (debt and hints used carry over), challenge to restart, or quit/off.",
    ]
    Done => [
        "=== CHALLENGE COMPLETE === Grade ${ch_grade(m)} | Score: ${m.ch_score.to_str()} | Wins: ${m.ch_wins.to_str()}/5",
        "Enter next for a harder set (score banked), challenge to restart, or quit/off.",
    ]
    Idle => []
}

ch_start_set : Model, U64, U64, U64, U64, U64 -> Model
ch_start_set = |model, set_no, banked, seed, hints, debt| {
    next = {
        ..model,
        ch_set: set_no,
        ch_round: 1,
        ch_score: banked,
        ch_lives: 3,
        ch_streak: 0,
        ch_wins: 0,
        ch_banked: banked,
        ch_hints: hints,
        ch_debt: debt,
        ch_seed: seed % 1000000,
        ch_phase: Active,
        mode: Calc,
        ok: Bool.True,
    }
    { ..next, message: "Challenge started! ${ch_prompt(next)}" }
}

## Quit clears the game but advances the seed, so the next challenge
## never replays numbers already seen, and it does NOT refund the
## hint/debt tab: hints used and debt carry into the next set (and
## ride the idle snapshot), so quitting cannot make hints or wrong
## guesses free. Calculator setup and workspace are untouched.
ch_quit : Model -> Model
ch_quit = |model| {
    tab = if model.ch_debt == 0 and model.ch_hints == 0 {
        ""
    } else {
        " Hint/debt tab kept: ${model.ch_hints.to_str()}/3 hints used, ${model.ch_debt.to_str()} debt."
    }
    {
        ..model,
        ch_set: 0,
        ch_round: 0,
        ch_score: 0,
        ch_lives: 0,
        ch_streak: 0,
        ch_wins: 0,
        ch_banked: 0,
        ch_seed: (model.ch_seed + 1) % 1000000,
        ch_phase: Idle,
        mode: Calc,
        ok: Bool.True,
        message: "Challenge off. Type challenge to play again with new numbers.${tab}",
    }
}

## Reset preserves the calculator setup, workspace, banked score,
## hints used and debt; mid-set it restarts the set with new numbers
## (seed variant advanced) so too-high/too-low probing cannot be
## farmed, and while idle it simply keeps everything.
ch_reset : Model -> Model
ch_reset = |model| if model.ch_phase == Idle {
    { ..model, mode: Calc, ok: Bool.True, message: "Reset: calculator setup kept. Type challenge to play, or enter a rent calculation." }
} else {
    started = ch_start_set(model, model.ch_set, model.ch_banked, model.ch_seed + 1, model.ch_hints, model.ch_debt)
    { ..started, message: "Reset: set restarted with new numbers; setup, banked score, hints used and debt kept. ${ch_prompt(started)}" }
}

challenge_cmd : Model, List(Str) -> Model
challenge_cmd = |model, words| {
    verb = Commands.arg(words, 0)
    if verb == "challenge" {
        if List.len(words) == 1 {
            ## A fresh set is dealt, but the hint/debt tab is never
            ## refunded by restarting (or by quit-then-challenge):
            ## it carries in until correct answers pay the debt and
            ## a won set's next refreshes the hint allowance.
            if model.ch_phase == Idle {
                ch_start_set(model, 0, 0, model.ch_seed, model.ch_hints, model.ch_debt)
            } else {
                ch_start_set(model, 0, 0, model.ch_seed + 1, model.ch_hints, model.ch_debt)
            }
        } else if List.len(words) == 2 and (Commands.arg(words, 1) == "off" or Commands.arg(words, 1) == "quit") {
            ch_quit(model)
        } else {
            loud_err(model, "enter challenge to start round 1, or challenge off to quit.")
        }
    } else if verb == "quit" or verb == "off" {
        if List.len(words) == 1 {
            ch_quit(model)
        } else {
            loud_err(model, "enter quit or off alone to end the challenge.")
        }
    } else if verb == "next" {
        ch_next(model, words)
    } else if verb == "hint" {
        ch_hint(model, words)
    } else {
        ch_answer(model, words)
    }
}

ch_next : Model, List(Str) -> Model
ch_next = |model, words| if List.len(words) != 1 {
    loud_err(model, "enter next alone after a win or loss, or challenge to start.")
} else {
    match model.ch_phase {
        Idle => loud_err(model, "no set to advance - type challenge to start round 1.")
        Active => loud_err(model, "finish round ${model.ch_round.to_str()} first (answer <amount> or a bare amount), or take a hint. ${ch_prompt(model)}")
        Lost => {
            started = ch_start_set(model, model.ch_set, model.ch_banked, model.ch_seed + 1, model.ch_hints, model.ch_debt)
            { ..started, message: "Retrying this set with new numbers; score reset to banked ${model.ch_banked.to_str()}, debt and hints used kept. ${ch_prompt(started)}" }
        }
        _ => {
            ## Set lift caps at internal set 4, so from there the seed
            ## advances instead -- later sets keep dealing new numbers
            ## rather than replaying one memorised board for +1750.
            next_seed = if model.ch_set >= 4 { model.ch_seed + 1 } else { model.ch_seed }
            started = ch_start_set(model, model.ch_set + 1, model.ch_score, next_seed, 0, model.ch_debt)
            set_no = model.ch_set + 2
            { ..started, message: "Escalating! Harder set ${set_no.to_str()} (score banked). ${ch_prompt(started)}" }
        }
    }
}

ch_hint : Model, List(Str) -> Model
ch_hint = |model, words| if List.len(words) != 1 {
    loud_err(model, "enter hint alone during a challenge round.")
} else if model.ch_phase != Active {
    loud_err(model, "hints work during a challenge round. Type challenge to start.")
} else if model.ch_hints >= 3 {
    loud_err(model, "hint limit reached (3 this set) - no charge. ${ch_prompt(model)}")
} else {
    spec = ch_spec(model.ch_set, model.ch_round, model.ch_seed)
    charged = ch_charge(model, 30)
    next = { ..model, ch_score: charged.score, ch_debt: charged.debt, ch_hints: model.ch_hints + 1, mode: Calc, ok: Bool.True }
    debt_note = if charged.debt > model.ch_debt { ", ${(charged.debt - model.ch_debt).to_str()} as debt" } else { "" }
    { ..next, message: "${ch_hint_text(spec)} (-30 pts${debt_note}; hint ${next.ch_hints.to_str()}/3) ${ch_prompt(next)}" }
}

ch_answer : Model, List(Str) -> Model
ch_answer = |model, words| {
    verb = Commands.arg(words, 0)
    raw_amount = if verb == "answer" { Commands.arg(words, 1) } else { verb }
    amount_word = if Str.starts_with(raw_amount, "$") { Commands.arg(Str.split_on(raw_amount, "$"), 1) } else { raw_amount }
    well_formed = (verb == "answer" and List.len(words) == 2) or (verb != "answer" and List.len(words) == 1)
    if model.ch_phase != Active {
        loud_err(model, "no active round. Type challenge to start, or next after a win or loss.")
    } else if !well_formed {
        loud_err(model, "use answer <amount> or a bare amount, with no extra words. No life lost. ${ch_prompt(model)}")
    } else {
        spec = ch_spec(model.ch_set, model.ch_round, model.ch_seed)
        expected = ch_expected(spec)
        given = Portions.amount(amount_word, 2)
        if given == Portions.invalid {
            loud_err(model, "enter answer <amount> or a bare amount (digits, optional cents, no commas). No life lost. ${ch_prompt(model)}")
        } else if given == expected {
            gained = 100 * model.ch_round + 25 * model.ch_streak
            debt_paid = if model.ch_debt >= gained { gained } else { model.ch_debt }
            score = model.ch_score + gained - debt_paid
            debt = model.ch_debt - debt_paid
            debt_note = if debt_paid == 0 { "" } else { " (${debt_paid.to_str()} paid debt)" }
            if model.ch_round >= 5 {
                next = {
                    ..model,
                    ch_score: score,
                    ch_debt: debt,
                    ch_streak: model.ch_streak + 1,
                    ch_wins: model.ch_wins + 1,
                    ch_phase: Won,
                    mode: Calc,
                    ok: Bool.True,
                }
                { ..next, message: "Correct! +${gained.to_str()} pts${debt_note} === CHALLENGE WON === Grade ${ch_grade(next)} Score: ${score.to_str()}. Enter next for a harder set (score banked), challenge to restart, or quit/off." }
            } else {
                next = {
                    ..model,
                    ch_round: model.ch_round + 1,
                    ch_score: score,
                    ch_debt: debt,
                    ch_streak: model.ch_streak + 1,
                    ch_wins: model.ch_wins + 1,
                    mode: Calc,
                    ok: Bool.True,
                }
                { ..next, message: "Correct! +${gained.to_str()} pts${debt_note}. ${ch_prompt(next)}" }
            }
        } else {
            direction = if given > expected { "too high" } else { "too low" }
            lives = if model.ch_lives >= 1 { model.ch_lives - 1 } else { 0 }
            charged = ch_charge(model, 50)
            score = charged.score
            debt = charged.debt
            if lives == 0 {
                next = {
                    ..model,
                    ch_score: score,
                    ch_debt: debt,
                    ch_lives: 0,
                    ch_streak: 0,
                    ch_phase: Lost,
                    mode: Calc,
                    ok: Bool.True,
                }
                { ..next, message: "Wrong - ${direction} (-50 pts). === CHALLENGE LOST === Grade ${ch_grade(next)} Score: ${score.to_str()}. Correct was ${ch_answer_text(spec)}. Enter next to retry this set with new numbers at the banked score, challenge to restart, or quit/off." }
            } else {
                next = {
                    ..model,
                    ch_score: score,
                    ch_debt: debt,
                    ch_lives: lives,
                    ch_streak: 0,
                    mode: Calc,
                    ok: Bool.True,
                }
                { ..next, message: "Wrong - ${direction} (-50 pts), you lose a life. ${ch_prompt(next)}" }
            }
        }
    }
}

## Oracles: the filed worked example ($60,000 at the 30% rule -> $1,500 ceiling;
## $1,500 rent + 1-month deposit + $200 fees -> $3,200 move-in), exact division,
## and one cent past a boundary.
expect lines(example(init(0))) == ["Rent ceiling: $1500.00 per month", "Move-in total: $3200.00", "Deposit: $1500.00", "Months to save: 8"]
expect lines(restore("rent 12000 25 0 0 250")) == ["Rent ceiling: $250.00 per month", "Move-in total: $250.00", "Deposit: $0.00", "Months to save: 1"]
expect lines(restore("rent 100 100 12 0 1")) == ["Rent ceiling: $8.33 per month", "Move-in total: $108.29", "Deposit: $99.96", "Months to save: 109"]
expect !restore("rent 0 30 1 200 400").ok
expect !restore("rent 60000 0 1 200 400").ok
expect !restore("rent 60000 101 1 200 400").ok
expect !restore("rent 60000 30 13 200 400").ok
expect !restore("rent 60000 30 1 200 0").ok
expect !restore("rent 60000 30 1 200 400.005").ok
expect !restore("rent 60000 30").ok
expect snapshot(restore("rent 1 2 3 4 5")) == "rent 1.00 2 3 4.00 5.00"
expect snapshot(update(example(init(0)), 1, "rent bad")) == snapshot(example(init(0)))
expect lines(update(example(init(0)), 1, "rent bad")) == []
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore("drive 12:00 1 1 1") == init(0)
expect snapshot(update(example(init(0)), 1, "reset")) == "rent 60000.00 30 1 200.00 400.00"
expect Str.contains(view(example(init(0))), "Rent Affordability")
expect Str.contains(records(example(init(0))), "$3200.00")
expect Str.contains(stdio_view(example(init(0))), "Rent ceiling: $1500.00 per month")

## Workspace oracle: presets save/list/load/delete round-trip.
expect {
    m0 = example(init(0))
    m1 = update(m0, 1, "preset save studio")
    m2 = update(m1, 1, "rent 84000 28 2 300 600")
    m3 = update(m2, 1, "presets")
    m4 = update(m3, 1, "preset load studio")
    m5 = update(m4, 1, "preset del studio")
    m1.ok and
        m4.ok and
        m5.ok and
        List.any(lines(m3), |l| Str.contains(l, "studio: rent 60000.00 30 1 200.00 400.00")) and
        lines(m4) == lines(m0) and
        List.is_empty(Workspace.list_presets(m5.workspace)) and
        !update(m5, 1, "preset load studio").ok
}

## Workspace oracle: history newest-first and clear preserves presets and pins.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "preset save base")
    m4 = update(m3, 1, "rent 84000 25 1 100 500")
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

## Workspace oracle: A/B compare shows rent ceilings and move-in totals.
expect {
    m1 = update(example(init(0)), 1, "pin a")
    m2 = update(m1, 1, "rent 84000 25 1 100 500")
    m3 = update(m2, 1, "pin b")
    cmp = update(m3, 1, "compare")
    cmp_lines = lines(cmp)
    cmp.ok and
        Workspace.has_comparison(cmp.workspace) and
        List.any(cmp_lines, |l| Str.contains(l, "Rent ceiling: A=$1500.00, B=$1750.00")) and
        List.any(cmp_lines, |l| Str.contains(l, "Move-in: A=$3200.00, B=$3600.00"))
}

## Workspace oracle: undo/redo restores domain state without pushing history.
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "rent 84000 25 1 100 500")
    m3 = update(m2, 1, "undo")
    m4 = update(m3, 1, "redo")
    m3.ok and
        m4.ok and
        snapshot(m3) == "rent 60000.00 30 1 200.00 400.00" and
        snapshot(m4) == "rent 84000.00 25 1 100.00 500.00" and
        List.len(Workspace.recent_entries(m4.workspace)) == 2 and
        !update(init(0), 1, "undo").ok and
        !update(m1, 1, "redo").ok
}

## Workspace oracle: csv/md/json/graph exports emit expected format markers.
expect {
    m1 = update(example(init(0)), 1, "preset save loft")
    csv = Str.join_with(lines(update(m1, 1, "export csv")), "\n")
    md = Str.join_with(lines(update(m1, 1, "export md")), "\n")
    js = Str.join_with(lines(update(m1, 1, "export json")), "\n")
    gr = Str.join_with(lines(update(m1, 1, "export graph")), "\n")
    Str.starts_with(csv, "kind,seq,name_or_label,input,summary") and
        Str.contains(csv, "loft") and
        Str.starts_with(md, "# Workspace") and
        Str.contains(md, "## Presets") and
        Str.starts_with(js, "{\"schema\":\"id.utility-workspace/v1\"") and
        Str.contains(gr, "id.utility/v1:rent-affordability:preset:loft")
}

## Workspace oracle: legacy snapshot round-trip.
expect {
    legacy = restore("rent 60000 30 1 200 400")
    legacy.ok and legacy == example(init(0))
}

## Challenge oracle: start, button row, goal/score/lives line in view;
## idle lines and snapshot stay exactly the legacy calculator ones.
expect {
    m = update(init(0), 1, "challenge")
    m.ok and m.ch_round == 1 and m.ch_lives == 3 and m.ch_phase == Active and
        Str.contains(view(init(0)), "Buttons: challenge example help reset") and
        Str.contains(view(m), "Buttons: hint help quit reset") and
        Str.contains(view(init(0)), "GOAL: type challenge for 5 escalating rent rounds") and
        List.any(lines(m), |l| Str.contains(l, "Challenge round 1/5 | Score: 0 | Lives: 3")) and
        List.any(lines(m), |l| Str.contains(l, "Round 1: $48000/yr, 30% rule. Answer the monthly rent ceiling.")) and
        List.any(lines(m), |l| Str.contains(l, "GOAL: enter the exact answer")) and
        Str.contains(records(m), "Lives: 3") and
        lines(example(init(0))) == ["Rent ceiling: $1500.00 per month", "Move-in total: $3200.00", "Deposit: $1500.00", "Months to save: 8"] and
        snapshot(example(init(0))) == "rent 60000.00 30 1 200.00 400.00" and
        snapshot(init(0)) == "" and
        !update(init(0), 1, "next").ok and update(init(0), 1, "next").ch_round == 0
}

## Challenge oracle: bare-number and answer <amount> both play; an invalid
## answer costs no life; streak bonus lands on the second correct round.
expect {
    m1 = update(init(0), 1, "challenge")
    bad = update(m1, 1, "answer banana")
    bad_bare = update(m1, 1, "1200.005")
    m2 = update(bad, 1, "1200")
    m3 = update(m2, 1, "answer 3300")
    !bad.ok and bad.ch_lives == 3 and bad.ch_round == 1 and
        !bad_bare.ok and bad_bare.ch_lives == 3 and
        m2.ch_phase == Active and m2.ch_round == 2 and m2.ch_score == 100 and
        m2.ch_streak == 1 and m2.ch_wins == 1 and
        Str.contains(m2.message, "Correct! +100 pts") and
        List.any(lines(m2), |l| Str.contains(l, "Round 2: $72000/yr")) and
        m3.ch_round == 3 and m3.ch_score == 325 and m3.ch_streak == 2
}

## Challenge oracle: wrong answers lose lives and 50 pts, reset the streak,
## warn DANGER on the last life, and next refuses mid-round.
expect {
    m1 = update(update(init(0), 1, "challenge"), 1, "answer 1200")
    w1 = update(m1, 1, "answer 9999")
    w2 = update(w1, 1, "answer 1")
    recovered = update(w2, 1, "answer 3300")
    w1.ch_phase == Active and w1.ch_round == 2 and w1.ch_lives == 2 and
        w1.ch_score == 50 and w1.ch_streak == 0 and
        Str.contains(w1.message, "too high") and
        w2.ch_lives == 1 and w2.ch_score == 0 and
        Str.contains(w2.message, "too low") and
        Str.contains(w2.message, "DANGER: 1 life left!") and
        List.any(lines(w2), |l| Str.contains(l, "DANGER: 1 life left!")) and
        !update(w2, 1, "next").ok and update(w2, 1, "next").ch_round == 2 and
        recovered.ch_round == 3 and recovered.ch_score == 200 and recovered.ch_lives == 1
}

## Challenge oracle: hint costs 30 points -- as debt at score 0, never
## free -- and is formula-only (no intermediate amount leaks);
## hint/answer with no active round are errors.
expect {
    m1 = update(init(0), 1, "challenge")
    charged = update(m1, 1, "hint")
    m2 = update(m1, 1, "answer 1200")
    hinted = update(m2, 1, "hint")
    charged.ok and charged.ch_score == 0 and charged.ch_debt == 30 and
        charged.ch_hints == 1 and charged.ch_round == 1 and
        Str.contains(charged.message, "Hint: ceiling = income x pct / 12") and
        Str.contains(charged.message, "30 as debt") and
        hinted.ok and hinted.ch_score == 70 and hinted.ch_debt == 0 and
        hinted.ch_round == 2 and
        Str.contains(hinted.message, "Hint: ceiling = income x pct / 12") and
        !Str.contains(hinted.message, "$1500") and
        Str.contains(hinted.message, "(-30 pts") and
        !update(init(0), 1, "hint").ok and
        !update(init(0), 1, "answer 1200").ok
}

## Challenge oracle: full win path to grade S (100+225+350+475+600 = 1750),
## then next banks the score into a harder set, also played to a win.
expect {
    s0 = update(init(0), 1, "challenge")
    s1 = update(s0, 1, "1200")
    s2 = update(s1, 1, "answer 3300")
    s3 = update(s2, 1, "7")
    s4 = update(s3, 1, "answer 4940")
    s5 = update(s4, 1, "answer 10499.99")
    harder = update(s5, 1, "next")
    t1 = update(harder, 1, "answer 1333")
    t2 = update(t1, 1, "3601")
    t3 = update(t2, 1, "answer 8")
    t4 = update(t3, 1, "5299")
    t5 = update(t4, 1, "answer 11134.50")
    s5.ch_phase == Won and s5.ch_wins == 5 and s5.ch_score == 1750 and
        s5.ch_lives == 3 and s5.ch_streak == 5 and
        Str.contains(s5.message, "=== CHALLENGE WON === Grade S") and
        List.any(lines(s5), |l| Str.contains(l, "=== CHALLENGE WON === Grade S")) and
        harder.ch_set == 1 and harder.ch_round == 1 and harder.ch_phase == Active and
        harder.ch_score == 1750 and harder.ch_banked == 1750 and harder.ch_lives == 3 and
        harder.ch_wins == 0 and harder.ch_streak == 0 and
        Str.contains(harder.message, "Harder set 2 (score banked)") and
        List.any(lines(harder), |l| Str.contains(l, "Challenge round 1/5 (set 2)")) and
        List.any(lines(harder), |l| Str.contains(l, "Round 1: $51600/yr, 31% rule.")) and
        t1.ch_round == 2 and t1.ch_score == 1850 and
        t5.ch_phase == Won and t5.ch_wins == 5 and t5.ch_score == 3500 and
        Str.contains(t5.message, "=== CHALLENGE WON === Grade S")
}

## Challenge oracle: lose path on the third wrong answer, banner and grade,
## then next retries the set and challenge restarts from scratch.
expect {
    m1 = update(init(0), 1, "challenge")
    w1 = update(m1, 1, "answer 1")
    w2 = update(w1, 1, "answer 9999")
    lost = update(w2, 1, "answer 1")
    retried = update(lost, 1, "next")
    restarted = update(lost, 1, "challenge")
    w2.ch_lives == 1 and Str.contains(w2.message, "DANGER: 1 life left!") and
        lost.ch_phase == Lost and lost.ch_lives == 0 and lost.ch_score == 0 and
        lost.ch_wins == 0 and
        Str.contains(lost.message, "=== CHALLENGE LOST === Grade F") and
        Str.contains(lost.message, "Correct was $1200.00") and
        List.any(lines(lost), |l| Str.contains(l, "=== CHALLENGE LOST === Grade F")) and
        retried.ch_phase == Active and retried.ch_round == 1 and
        retried.ch_lives == 3 and retried.ch_score == 0 and retried.ch_set == 0 and
        retried.ch_seed == 1 and retried.ch_debt == 150 and
        List.any(lines(retried), |l| Str.contains(l, "Round 1: $54000/yr")) and
        restarted.ch_phase == Active and restarted.ch_lives == 3 and
        restarted.ch_score == 0
}

## Challenge oracle: losing a banked harder set retries at the banked
## score; penalties become debt instead of eating the bank, so the
## retry cannot refund them. (Legacy 9-token snapshot restores.)
expect {
    m1 = restore("challenge 1 1 1750 3 0 0 1750 a")
    w1 = update(m1, 1, "answer 1")
    w2 = update(w1, 1, "answer 1")
    lost = update(w2, 1, "answer 1")
    retried = update(lost, 1, "next")
    m1.ch_set == 1 and m1.ch_score == 1750 and m1.ch_banked == 1750 and
        lost.ch_phase == Lost and lost.ch_score == 1750 and lost.ch_debt == 150 and
        retried.ch_phase == Active and retried.ch_set == 1 and
        retried.ch_round == 1 and retried.ch_lives == 3 and
        retried.ch_score == 1750 and retried.ch_banked == 1750 and
        retried.ch_debt == 150 and retried.ch_seed == 1
}

## Challenge oracle: quit, off and challenge off clear the game, keep
## the calculator setup, and advance the seed variant (carried in the
## snapshot) so seen numbers never replay; challenge restarts mid-game.
expect {
    m1 = update(update(example(init(0)), 1, "challenge"), 1, "answer 1200")
    quit = update(m1, 1, "quit")
    off = update(m1, 1, "off")
    challenge_off = update(m1, 1, "challenge off")
    quit_idle = update(init(0), 1, "quit")
    m1.ch_round == 2 and
        quit.ok and quit.ch_phase == Idle and quit.ch_round == 0 and
        quit.ch_score == 0 and quit.ch_lives == 0 and
        Str.contains(quit.message, "Challenge off") and
        snapshot(quit) == "rent 60000.00 30 1 200.00 400.00 seed 1" and
        lines(quit) == lines(example(init(0))) and
        off.ch_phase == Idle and challenge_off.ch_phase == Idle and
        quit_idle.ok and snapshot(quit_idle) == "seed 1" and
        restore(snapshot(quit)).ch_seed == 1 and
        update(quit, 1, "challenge").ch_round == 1 and
        update(m1, 1, "challenge").ch_score == 0
}

## Challenge oracle: snapshot round-trip mid-challenge, with and without a
## calculator result; a calculation during play is locked out (oracle);
## legacy and pre-arcade snapshots restore, and a bogus suffix is ignored.
expect {
    m1 = update(update(init(0), 1, "challenge"), 1, "answer 1200")
    m2 = update(m1, 1, "answer 1")
    back = restore(snapshot(m2))
    s1 = update(update(example(init(0)), 1, "challenge"), 1, "answer 1200")
    calc = update(s1, 1, "rent 84000 25 1 100 500")
    calc_back = restore(snapshot(calc))
    legacy = restore("rent 60000 30 1 200 400")
    old = restore("rent 60000.00 30 1 200.00 400.00 challenge 1 100 1 1 w")
    snapshot(m2) == "challenge 0 2 50 2 0 1 0 a 0 0 0" and
        back.ch_round == 2 and back.ch_score == 50 and back.ch_lives == 2 and
        back.ch_phase == Active and snapshot(back) == snapshot(m2) and
        lines(back) == lines(m2) and
        !calc.ok and calc.ch_round == 2 and calc.ch_score == 100 and
        Str.contains(calc.message, "ERROR: calculator and workspace are locked") and
        !List.any(lines(calc), |l| Str.contains(l, "Rent ceiling:")) and
        List.any(lines(calc), |l| Str.contains(l, "Challenge round 2/5")) and
        snapshot(calc) == "rent 60000.00 30 1 200.00 400.00 challenge 0 2 100 3 1 1 0 a 0 0 0" and
        snapshot(calc_back) == snapshot(calc) and
        calc_back.ch_phase == Active and calc_back.ch_score == 100 and
        legacy.ch_phase == Idle and legacy.ch_round == 0 and
        snapshot(legacy) == "rent 60000.00 30 1 200.00 400.00" and
        old.ch_phase == Active and old.ch_round == 2 and old.ch_score == 100 and
        old.ch_lives == 3 and
        snapshot(old) == "rent 60000.00 30 1 200.00 400.00 challenge 0 2 100 3 1 1 0 a 0 0 0" and
        restore("challenge 0 9 0 3 0 0 0 a").ch_phase == Idle
}

## Second-pass oracle: bracketed/capitalised spellings still work
## typed verbatim, and the Buttons row is state-aware (exact tokens
## since the third pass).
expect {
    idle = init(0)
    started = update(idle, 1, "[Challenge]")
    hinted = update(started, 1, "[Hint]")
    helped = update(hinted, 1, "[Help]")
    quit = update(helped, 1, "[Quit]")
    exampled = update(idle, 1, "[Example]")
    reset = update(exampled, 1, "[Reset]")
    started.ch_phase == Active and hinted.ch_hints == 1 and hinted.ch_debt == 30 and
        helped.ch_phase == Active and helped.ch_debt == 30 and
        quit.ch_phase == Idle and exampled.income == 6000000 and
        reset.income == 6000000 and reset.ch_phase == Idle and
        update(idle, 1, "CHALLENGE").ch_phase == Active and
        update(started, 1, "HINT").ch_hints == 1 and
        Str.contains(view(quit), "Buttons: challenge example help reset")
}

## Second-pass oracle: invalid input and extra words are loud ERRORs
## that cost no life, points, or hints -- never silent.
expect {
    m = update(init(0), 1, "challenge")
    bad = ["hint please", "next now", "challenge now", "1200 extra", "answer", "banana", "", "answer 1,200", "reset now", "quit now"]
    List.all(bad, |cmd| {
        next = update(m, 1, cmd)
        !next.ok and next.ch_lives == 3 and next.ch_score == 0 and
            next.ch_hints == 0 and next.ch_phase == Active and
            Str.starts_with(next.message, "ERROR:")
    }) and
        !update(init(0), 1, "challenge please").ok and
        Str.starts_with(update(init(0), 1, "banana").message, "ERROR:")
}

## Second-pass oracle: the calculator/workspace oracle is locked and
## masked mid-round (rent/example/presets/history/pin/compare/undo/
## redo/export), so no view reveals an exact answer; undo after a
## loss cannot resurrect the set or refund anything.
expect {
    m0 = update(example(init(0)), 1, "preset save base")
    m1 = update(update(m0, 1, "challenge"), 1, "answer 1200")
    locked = ["rent 72000 25 1 300 500", "example", "presets", "preset load base", "history", "pin a", "compare", "undo", "redo", "export csv"]
    lost = update(update(update(update(example(init(0)), 1, "challenge"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    List.all(locked, |cmd| {
        next = update(m1, 1, cmd)
        !next.ok and next.ch_phase == Active and next.ch_round == 2 and
            next.ch_score == 100 and next.ch_lives == 3 and
            snapshot(next) == snapshot(m1)
    }) and
        !List.any(lines(m1), |l| Str.contains(l, "Rent ceiling:")) and
        !Str.contains(view(m1), "$1500") and
        !Str.contains(records(m1), "$1500") and
        lost.ch_phase == Lost and
        update(lost, 1, "undo").ch_phase == Lost and
        update(lost, 1, "undo").ch_lives == 0 and
        update(lost, 1, "redo").ch_phase == Lost and
        !update(lost, 1, "hint").ok and
        !update(lost, 1, "answer 1200").ok and
        update(lost, 1, "[Next]").ch_phase == Active
}

## Second-pass oracle: hints cap at 3 per set, debt is paid from the
## next correct answer, and hints/debt survive reset (which also
## deals new numbers, so the old answer no longer applies).
expect {
    m = update(init(0), 1, "challenge")
    h3 = update(update(update(m, 1, "hint"), 1, "hint"), 1, "hint")
    h4 = update(h3, 1, "hint")
    paid = update(h3, 1, "answer 1200")
    reset = update(update(m, 1, "hint"), 1, "reset")
    h3.ch_hints == 3 and h3.ch_debt == 90 and h3.ch_score == 0 and
        !h4.ok and h4.ch_hints == 3 and h4.ch_debt == 90 and
        Str.contains(h4.message, "ERROR: hint limit reached") and
        !Str.contains(view(h3), "Buttons: hint") and
        paid.ch_round == 2 and paid.ch_score == 10 and paid.ch_debt == 0 and
        reset.ch_phase == Active and reset.ch_round == 1 and
        reset.ch_seed == 1 and reset.ch_hints == 1 and reset.ch_debt == 30 and
        update(reset, 1, "answer 1350").ch_score == 70 and
        update(reset, 1, "answer 1200").ch_lives == 2
}

## Second-pass oracle: the seed varies the dealt numbers (seed 0 is
## the legacy set), rides the snapshot, and a leading $ is accepted.
expect {
    a = update(init(1), 1, "challenge")
    a2 = update(a, 1, "answer 1350")
    b = update(init(2), 1, "challenge")
    List.any(lines(a), |l| Str.contains(l, "Round 1: $54000/yr")) and
        a2.ch_round == 2 and a2.ch_score == 100 and
        snapshot(a2) == "challenge 0 2 100 3 1 1 0 a 0 0 1" and
        restore(snapshot(a2)).ch_seed == 1 and
        List.any(lines(b), |l| Str.contains(l, "Round 1: $60000/yr")) and
        update(b, 1, "$1500").ch_round == 2 and
        init(1000001).ch_seed == 1
}

## Second-pass oracle: reset preserves calculator setup, workspace
## presets and banked score in every phase; a won set replays at its
## banked score with new numbers instead of wiping the setup.
expect {
    m0 = update(example(init(0)), 1, "preset save base")
    m1 = update(update(m0, 1, "challenge"), 1, "answer 1200")
    reset = update(m1, 1, "reset")
    idle_reset = update(m0, 1, "reset")
    won = restore("challenge 0 5 1750 3 5 5 0 w 0 0 0")
    won_reset = update(won, 1, "reset")
    reset.income == 6000000 and List.len(Workspace.list_presets(reset.workspace)) == 1 and
        reset.ch_phase == Active and reset.ch_round == 1 and reset.ch_score == 0 and
        idle_reset.income == 6000000 and lines(idle_reset) == lines(example(init(0))) and
        List.len(Workspace.list_presets(idle_reset.workspace)) == 1 and
        won.ch_phase == Won and !update(won, 1, "hint").ok and
        !update(won, 1, "answer 1").ok and
        won_reset.ch_phase == Active and won_reset.ch_round == 1 and
        won_reset.ch_score == 0 and won_reset.ch_seed == 1
}

## Second-pass oracle: forged snapshots are rejected whole (score
## beyond what a set can earn, wins/round mismatch, banked score on
## set 1, hints over the cap, out-of-range seed, won in round 1),
## while a consistent 12-token suffix and a bare seed restore.
expect {
    restore("challenge 0 1 999999 3 0 0 0 a 0 0 0").ch_phase == Idle and
        restore("challenge 0 1 0 3 0 5 0 a 0 0 0").ch_phase == Idle and
        restore("challenge 0 5 1750 3 5 5 100 w 0 0 0").ch_phase == Idle and
        restore("challenge 0 1 0 3 0 0 0 a 4 0 0").ch_phase == Idle and
        restore("challenge 0 1 0 3 0 0 0 a 0 0 1000000").ch_phase == Idle and
        restore("challenge 0 1 1750 3 0 0 0 w 0 0 0").ch_phase == Idle and
        restore("rent 60000 30 1 200 400 challenge 0 1 9999 3 0 0 0 a 0 0 0").income == 6000000 and
        restore("rent 60000 30 1 200 400 challenge 0 1 9999 3 0 0 0 a 0 0 0").ch_phase == Idle and
        restore("challenge 0 2 50 2 0 1 0 a 1 30 3").ch_hints == 1 and
        restore("challenge 0 2 50 2 0 1 0 a 1 30 3").ch_debt == 30 and
        restore("challenge 0 2 50 2 0 1 0 a 1 30 3").ch_seed == 3 and
        restore("seed 7").ch_seed == 7 and
        restore("seed 9999999").ch_seed == 0
}

## Second-pass oracle: losing then retrying deals new numbers (the
## revealed answer is wrong on the retry), debt carries over, and
## the retry can still be played to a win -- at grade A, not S.
expect {
    m = update(init(0), 1, "challenge")
    lost = update(update(update(m, 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    retry = update(lost, 1, "next")
    r1 = update(retry, 1, "answer 1350")
    r2 = update(r1, 1, "answer 3555")
    r3 = update(r2, 1, "answer 8")
    r4 = update(r3, 1, "answer 5225")
    r5 = update(r4, 1, "answer 10984.99")
    lost.ch_phase == Lost and lost.ch_debt == 150 and
        retry.ch_seed == 1 and retry.ch_debt == 150 and
        update(retry, 1, "answer 1200").ch_lives == 2 and
        r5.ch_phase == Won and r5.ch_score == 1600 and r5.ch_debt == 0 and
        Str.contains(r5.message, "=== CHALLENGE WON === Grade A") and
        Str.contains(view(r5), "Buttons: next challenge help quit reset")
}

## Third-pass oracle: quit and a fresh challenge do not refund the
## hint/debt tab. The tab rides the idle snapshot, is shown in the
## idle GOAL line, and the carried-in set can still be played to a
## win, with the debt paid from the first correct answer.
expect {
    hinted = update(update(init(0), 1, "challenge"), 1, "hint")
    quit = update(hinted, 1, "quit")
    restored = restore(snapshot(quit))
    restarted = update(hinted, 1, "challenge")
    back = update(quit, 1, "challenge")
    w1 = update(back, 1, "answer 1350")
    w2 = update(w1, 1, "answer 3555")
    w3 = update(w2, 1, "answer 8")
    w4 = update(w3, 1, "answer 5225")
    w5 = update(w4, 1, "answer 10984.99")
    hinted.ch_debt == 30 and hinted.ch_hints == 1 and
        quit.ch_phase == Idle and quit.ch_debt == 30 and quit.ch_hints == 1 and
        snapshot(quit) == "seed 1 1 30" and
        restored.ch_debt == 30 and restored.ch_hints == 1 and restored.ch_seed == 1 and
        Str.contains(view(quit), "Tab carried in: 1/3 hints used, 30 debt") and
        restarted.ch_phase == Active and restarted.ch_debt == 30 and
        restarted.ch_hints == 1 and restarted.ch_seed == 1 and
        back.ch_phase == Active and back.ch_debt == 30 and back.ch_hints == 1 and
        w1.ch_score == 70 and w1.ch_debt == 0 and
        w5.ch_phase == Won and w5.ch_wins == 5 and w5.ch_score == 1720 and
        Str.contains(w5.message, "=== CHALLENGE WON === Grade S")
}

## Third-pass oracle: the carried tab also survives into a set played
## to a loss (grade F), and the loss adds its own debt on top.
expect {
    hinted = update(update(init(0), 1, "challenge"), 1, "hint")
    back = update(update(hinted, 1, "quit"), 1, "challenge")
    lost = update(update(update(back, 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    lost.ch_phase == Lost and lost.ch_lives == 0 and lost.ch_score == 0 and
        lost.ch_hints == 1 and lost.ch_debt == 180 and
        Str.contains(lost.message, "=== CHALLENGE LOST === Grade F") and
        Str.contains(view(lost), "Buttons: next challenge help quit reset")
}

## Third-pass oracle: the board does not repeat after 8 seed advances
## (seed 8 deals a cycle-lifted board, not the seed-0 board), and
## escalation past the set-lift cap advances the seed so set 6 is not
## a replay of set 5.
expect {
    cycled = update(init(8), 1, "challenge")
    won4 = restore("challenge 4 5 7000 3 5 5 5250 w 0 0 0")
    set6 = update(won4, 1, "next")
    List.any(lines(cycled), |l| Str.contains(l, "Round 1: $49200/yr, 30% rule.")) and
        update(cycled, 1, "answer 1200").ch_lives == 2 and
        update(cycled, 1, "answer 1230").ch_round == 2 and
        won4.ch_phase == Won and
        set6.ch_set == 5 and set6.ch_seed == 1 and set6.ch_banked == 7000 and
        set6.ch_phase == Active and
        List.any(lines(set6), |l| Str.contains(l, "Round 1: $68400/yr, 34% rule.")) and
        update(set6, 1, "answer 1938").ch_round == 2
}

## Third-pass oracle: forged snapshots cannot claim more net score
## than the wins so far can earn (12-token and pre-arcade forms),
## while a pre-arcade restore with earlier rounds lost round-trips
## through its own snapshot.
expect {
    restore("challenge 0 5 1750 3 4 4 0 a 0 0 0").ch_phase == Idle and
        restore("challenge 0 5 1150 3 4 4 0 a 0 0 0").ch_phase == Active and
        restore("challenge 5 1750 5 5 a").ch_phase == Idle and
        restore("challenge 1 1750 0 0 w").ch_phase == Idle and
        restore("challenge 0 1 0 3 0 0 0 a 0 0 0").ch_phase == Active and
        restore(snapshot(restore("challenge 3 100 0 1 a"))).ch_phase == Active and
        restore(snapshot(restore("challenge 3 100 0 1 a"))).ch_wins == 1 and
        restore("seed 1 4 30").ch_hints == 0 and
        restore("seed 1 1 30").ch_debt == 30
}

## Third-pass oracle: junk arity/sub-verb forms of calculator and
## workspace verbs are loud ERRORs that execute nothing, idle or
## mid-round, leaving the snapshot byte-identical.
expect {
    m = update(example(init(0)), 1, "preset save base")
    bad = ["help now", "example now", "presets now", "compare now", "undo now", "redo now", "history foo", "history clear now", "pin c", "pin a now", "export foo", "export csv now", "preset save", "preset foo bar", "preset save a b", "rent 1 2 3"]
    active = update(m, 1, "challenge")
    List.all(bad, |cmd| {
        next = update(m, 1, cmd)
        !next.ok and Str.starts_with(next.message, "ERROR:") and
            snapshot(next) == snapshot(m) and next.income == m.income and
            List.len(Workspace.list_presets(next.workspace)) == 1
    }) and
        !update(active, 1, "undo now").ok and
        snapshot(update(active, 1, "undo now")) == snapshot(active) and
        update(active, 1, "undo now").ch_lives == 3
}
