import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace
import util.WorkspaceModes
import lib.RocText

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
    ch_phase : ChPhase,
    mode : ViewMode,
    message : Str,
    ok : Bool,
}

title = "Rent Affordability"
app_id = "rent-affordability"
help = "Enter yearly income in dollars, the rent rule percent, deposit months, fees in dollars and monthly saving in dollars. Try rent 60000 30 1 200 400. Challenge game: challenge, answer <amount> or a bare amount, hint (-30 pts), next, quit/off. Five rounds, 3 lives."
workspace_help = "Workspace: preset save/load/del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| {
    invite = if model.ch_round == 0 { ["Goal: type challenge for 5 escalating rent rounds."] } else { [] }
    rows = List.concat(lines(model), List.append(invite, "[Challenge] [Hint] [Next] [Help] [Reset]"))
    { app_id, title, lines: rows, message: model.message, ok: model.ok }
}

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example or help (presets, history, compare, undo/redo, export)")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, "${help} ${workspace_help}", { reset: init, example, apply })

hundredths : U64 -> Str
hundredths = |n| {
    units = n / 100
    "${units.to_str()}.${RocText.zero_pad(n % 100, 2)}"
}

init : U64 -> Model
init = |_seed| {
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
        Ok(next) => next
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
        (model.ch_phase == Active and List.len(words) == 1 and List.any(["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"], |digit| Str.starts_with(verb, digit)))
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
    Err(msg) => { ..model, mode: Calc, ok: Bool.False, message: msg }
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
        base = if m.income == 0 or !m.ok {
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

## Challenge state rides the snapshot as a canonical suffix
## ("challenge <set> <round> <score> <lives> <streak> <wins> <banked>
## <phase>"), omitted while idle so legacy snapshots stay byte-identical
## and still restore with the challenge off. It stands alone when no
## calculation exists. The pre-arcade 6-token suffix still decodes.
snapshot_body : Model -> Str
snapshot_body = |m| {
    rent_part = if m.income == 0 { "" } else {
        format_rent_cmd({ income: m.income, pct: m.pct, deposit_months: m.deposit_months, fees: m.fees, saving: m.saving })
    }
    if m.ch_phase == Idle {
        rent_part
    } else {
        token = "challenge ${m.ch_set.to_str()} ${m.ch_round.to_str()} ${m.ch_score.to_str()} ${m.ch_lives.to_str()} ${m.ch_streak.to_str()} ${m.ch_wins.to_str()} ${m.ch_banked.to_str()} ${ch_phase_token(m.ch_phase)}"
        if Str.is_empty(rent_part) { token } else { "${rent_part} ${token}" }
    }
}

restore_body : Str -> Model
restore_body = |text| {
    words = Str.split_on(text, " ")
    if Commands.arg(words, 0) == "rent" {
        base = update(init(0), 1, Str.join_with(List.take_first(words, 6), " "))
        if base.ok { ch_decode(base, List.drop_first(words, 6)) } else { base }
    } else if Commands.arg(words, 0) == "challenge" {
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

ch_restored : Model, U64, U64, U64, U64, U64, U64, U64, ChPhase -> Model
ch_restored = |model, set_no, round, score, lives, streak, wins, banked, phase| {
    next = {
        ..model,
        ch_set: set_no,
        ch_round: round,
        ch_score: score,
        ch_lives: lives,
        ch_streak: streak,
        ch_wins: wins,
        ch_banked: banked,
        ch_phase: phase,
        mode: Calc,
        ok: Bool.True,
    }
    { ..next, message: Commands.arg(challenge_lines(next), 0) }
}

ch_decode : Model, List(Str) -> Model
ch_decode = |model, words| {
    if Commands.arg(words, 0) != "challenge" {
        model
    } else if List.len(words) == 9 {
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
        valid = set_no != Portions.invalid and set_no <= 9999 and
            round >= 1 and round <= 5 and
            score != Portions.invalid and score <= 9999999 and
            lives <= 3 and
            streak != Portions.invalid and streak <= 99 and
            wins <= 5 and
            banked != Portions.invalid and banked <= 9999999 and
            phase != Idle and
            (phase != Lost or lives == 0) and
            (phase == Lost or lives >= 1)
        if valid {
            ch_restored(model, set_no, round, score, lives, streak, wins, banked, phase)
        } else {
            model
        }
    } else if List.len(words) == 6 {
        ## Pre-arcade suffix: "challenge <round> <score> <streak> <wins>
        ## <phase>", where w/l meant that round had finished. Resume at
        ## the next round with a fresh 3 lives; d was the final grade.
        round = parse_count(Commands.arg(words, 1))
        score = parse_count(Commands.arg(words, 2))
        streak = parse_count(Commands.arg(words, 3))
        wins = parse_count(Commands.arg(words, 4))
        token = Commands.arg(words, 5)
        valid = round >= 1 and round <= 5 and
            score != Portions.invalid and score <= 9999999 and
            streak != Portions.invalid and streak <= 99 and
            wins <= 5 and
            (token == "a" or token == "w" or token == "l" or token == "d")
        if !valid {
            model
        } else if token == "a" {
            ch_restored(model, 0, round, score, 3, streak, wins, 0, Active)
        } else if token == "d" {
            ch_restored(model, 0, 5, score, 3, streak, wins, 0, Done)
        } else if round < 5 {
            ch_restored(model, 0, round + 1, score, 3, streak, wins, 0, Active)
        } else if token == "w" {
            ch_restored(model, 0, 5, score, 3, streak, wins, 0, Won)
        } else {
            ch_restored(model, 0, 5, score, 0, streak, wins, 0, Lost)
        }
    } else {
        model
    }
}

## --- Arcade challenge: 5 deterministic escalating rounds, 3 lives ------
## Scenarios are fixed by set and round (no randomness): rent ceiling,
## move-in total, months to save, then exact-cent move-in totals. Expected
## answers are computed with ceiling_for/move_in_for/months_for, never
## hard-coded. Correct scores 100 x round plus 25 x streak; a wrong answer
## costs 50 points and a life; a hint costs 30 points. next after a win
## banks the score into a harder set; next after a loss retries the same
## set at the banked score; quit/off clears the game.
ChSpec : {
    params : RentParams,
    kind : ChKind,
}

ch_spec : U64, U64 -> ChSpec
ch_spec = |set_no, round| {
    base = match round {
        1 => { params: { income: 4800000, pct: 30, deposit_months: 0, fees: 0, saving: 40000 }, kind: Ceiling }
        2 => { params: { income: 7200000, pct: 25, deposit_months: 1, fees: 30000, saving: 50000 }, kind: MoveIn }
        3 => { params: { income: 5400000, pct: 30, deposit_months: 2, fees: 15000, saving: 60000 }, kind: Months }
        4 => { params: { income: 9600000, pct: 28, deposit_months: 1, fees: 46000, saving: 70000 }, kind: MoveIn }
        _ => { params: { income: 12500000, pct: 32, deposit_months: 2, fees: 50000, saving: 80000 }, kind: MoveIn }
    }
    ## Harder sets lift income, the rent-rule percent, fees and saving;
    ## the lift caps at internal set 4, as in sale-price.
    lift = if set_no > 4 { 4 } else { set_no }
    {
        kind: base.kind,
        params: {
            income: base.params.income + lift * 360000,
            pct: base.params.pct + lift,
            deposit_months: base.params.deposit_months,
            fees: base.params.fees + lift * 2500,
            saving: base.params.saving + lift * 5000,
        },
    }
}

## Months answers are encoded in hundredths so answer parsing is uniform:
## "answer 7" and a bare "7" both parse to 700.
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

ch_hint_text : ChSpec -> Str
ch_hint_text = |spec| match spec.kind {
    Ceiling => "Hint: ceiling = income x pct / 12, with pct as a percent; it floors to the cent."
    MoveIn => "Hint: ceiling is $${hundredths(ceiling_for(spec.params))}; move-in = ceiling + deposit months x ceiling + fees."
    Months => "Hint: move-in is $${hundredths(move_in_for(spec.params))}; months = move-in / monthly saving, rounded up."
}

ch_answer_text : ChSpec -> Str
ch_answer_text = |spec| match spec.kind {
    Months => {
        months = months_for(spec.params)
        "${months.to_str()} months"
    }
    _ => "$${hundredths(ch_expected(spec))}"
}

ch_sub : U64, U64 -> U64
ch_sub = |score, cost| if score >= cost { score - cost } else { 0 }

## Grade is on points earned this set, so a banked score cannot carry it;
## grade S also needs all 3 lives intact. A flawless set earns 1750.
ch_grade : Model -> Str
ch_grade = |model| {
    earned = ch_sub(model.ch_score, model.ch_banked)
    if earned >= 1600 and model.ch_lives == 3 { "S" } else if earned >= 1300 { "A" } else if earned >= 1000 { "B" } else if earned >= 600 { "C" } else { "D" }
}

ch_prompt : Model -> Str
ch_prompt = |model| {
    spec = ch_spec(model.ch_set, model.ch_round)
    set_no = model.ch_set + 1
    set_part = if model.ch_set == 0 { "" } else { " (set ${set_no.to_str()})" }
    danger = if model.ch_phase == Active and model.ch_lives == 1 { " DANGER: 1 life left!" } else { "" }
    "Challenge round ${model.ch_round.to_str()}/5${set_part} | Score: ${model.ch_score.to_str()} | Lives: ${model.ch_lives.to_str()} | Streak: ${model.ch_streak.to_str()} | Wins: ${model.ch_wins.to_str()} - ${ch_scenario_prompt(model.ch_round, spec)} ${ch_goal(spec.kind)}${danger}"
}

challenge_lines : Model -> List(Str)
challenge_lines = |m| match m.ch_phase {
    Active => [
        ch_prompt(m),
        "Goal: enter the exact answer each round (answer <amount> or a bare amount); correct scores 100 x round + 25 x streak, wrong -50 pts and a life, hint -30 pts.",
    ]
    Won => [
        "=== CHALLENGE WON === Grade ${ch_grade(m)} | Score: ${m.ch_score.to_str()} | Lives: ${m.ch_lives.to_str()} | Wins: ${m.ch_wins.to_str()}/5",
        "Enter next for a harder set (score banked), challenge to restart, or quit/off.",
    ]
    Lost => [
        "=== CHALLENGE LOST === Grade ${ch_grade(m)} | Score: ${m.ch_score.to_str()} | Round: ${m.ch_round.to_str()}/5 | Wins: ${m.ch_wins.to_str()}/5",
        "Enter next to retry this set at the banked score, challenge to restart, or quit/off.",
    ]
    Done => [
        "=== CHALLENGE COMPLETE === Grade ${ch_grade(m)} | Score: ${m.ch_score.to_str()} | Wins: ${m.ch_wins.to_str()}/5",
        "Enter next for a harder set (score banked), challenge to restart, or quit/off.",
    ]
    Idle => []
}

ch_start_set : Model, U64, U64 -> Model
ch_start_set = |model, set_no, banked| {
    next = {
        ..model,
        ch_set: set_no,
        ch_round: 1,
        ch_score: banked,
        ch_lives: 3,
        ch_streak: 0,
        ch_wins: 0,
        ch_banked: banked,
        ch_phase: Active,
        mode: Calc,
        ok: Bool.True,
    }
    { ..next, message: "Challenge started! ${ch_prompt(next)}" }
}

ch_clear : Model -> Model
ch_clear = |model| {
    ..model,
    ch_set: 0,
    ch_round: 0,
    ch_score: 0,
    ch_lives: 0,
    ch_streak: 0,
    ch_wins: 0,
    ch_banked: 0,
    ch_phase: Idle,
}

ch_quit : Model -> Model
ch_quit = |model| {
    ..ch_clear(model),
    mode: Calc,
    ok: Bool.True,
    message: "Challenge off. Type challenge to play again.",
}

challenge_cmd : Model, List(Str) -> Model
challenge_cmd = |model, words| {
    verb = Commands.arg(words, 0)
    if verb == "challenge" {
        if List.len(words) == 1 {
            ch_start_set(model, 0, 0)
        } else if List.len(words) == 2 and (Commands.arg(words, 1) == "off" or Commands.arg(words, 1) == "quit") {
            ch_quit(model)
        } else {
            { ..model, mode: Calc, ok: Bool.False, message: "Enter challenge to start round 1, or challenge off to quit. ${help}" }
        }
    } else if verb == "quit" or verb == "off" {
        if List.len(words) == 1 {
            ch_quit(model)
        } else {
            { ..model, mode: Calc, ok: Bool.False, message: "Enter quit or off to end the challenge." }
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
    { ..model, mode: Calc, ok: Bool.False, message: "Enter next after a win or loss, or challenge to start." }
} else {
    match model.ch_phase {
        Idle => ch_start_set(model, 0, 0)
        Active => { ..model, mode: Calc, ok: Bool.False, message: "WARNING: finish round ${model.ch_round.to_str()} first (answer <amount> or a bare amount), or take a hint. ${ch_prompt(model)}" }
        Lost => {
            started = ch_start_set(model, model.ch_set, model.ch_banked)
            { ..started, message: "Retrying this set; score reset to banked ${model.ch_banked.to_str()}. ${ch_prompt(started)}" }
        }
        _ => {
            started = ch_start_set(model, model.ch_set + 1, model.ch_score)
            set_no = model.ch_set + 2
            { ..started, message: "Escalating! Harder set ${set_no.to_str()} (score banked). ${ch_prompt(started)}" }
        }
    }
}

ch_hint : Model, List(Str) -> Model
ch_hint = |model, words| if model.ch_phase != Active or List.len(words) != 1 {
    { ..model, mode: Calc, ok: Bool.False, message: "Hints work during a challenge round. Type challenge to start." }
} else {
    spec = ch_spec(model.ch_set, model.ch_round)
    next = { ..model, ch_score: ch_sub(model.ch_score, 30), mode: Calc, ok: Bool.True }
    { ..next, message: "${ch_hint_text(spec)} (-30 pts) ${ch_prompt(next)}" }
}

ch_answer : Model, List(Str) -> Model
ch_answer = |model, words| {
    verb = Commands.arg(words, 0)
    amount_word = if verb == "answer" { Commands.arg(words, 1) } else { verb }
    well_formed = (verb == "answer" and List.len(words) == 2) or (verb != "answer" and List.len(words) == 1)
    if model.ch_phase != Active {
        { ..model, mode: Calc, ok: Bool.False, message: "No active round. Type challenge to start, or next after a win or loss." }
    } else if !well_formed {
        { ..model, mode: Calc, ok: Bool.False, message: "Use answer <amount> or a bare amount, e.g. answer 1200 or 10499.99. No life lost." }
    } else {
        spec = ch_spec(model.ch_set, model.ch_round)
        expected = ch_expected(spec)
        given = Portions.amount(amount_word, 2)
        if given == Portions.invalid {
            { ..model, mode: Calc, ok: Bool.False, message: "Enter answer <amount> or a bare amount, e.g. answer 1200. No life lost. ${ch_prompt(model)}" }
        } else if given == expected {
            gained = 100 * model.ch_round + 25 * model.ch_streak
            score = model.ch_score + gained
            if model.ch_round >= 5 {
                next = {
                    ..model,
                    ch_score: score,
                    ch_streak: model.ch_streak + 1,
                    ch_wins: model.ch_wins + 1,
                    ch_phase: Won,
                    mode: Calc,
                    ok: Bool.True,
                }
                { ..next, message: "Correct! +${gained.to_str()} pts === CHALLENGE WON === Grade ${ch_grade(next)} Score: ${score.to_str()}. Enter next for a harder set (score banked), challenge to restart, or quit/off." }
            } else {
                next = {
                    ..model,
                    ch_round: model.ch_round + 1,
                    ch_score: score,
                    ch_streak: model.ch_streak + 1,
                    ch_wins: model.ch_wins + 1,
                    mode: Calc,
                    ok: Bool.True,
                }
                { ..next, message: "Correct! +${gained.to_str()} pts. ${ch_prompt(next)}" }
            }
        } else {
            direction = if given > expected { "too high" } else { "too low" }
            lives = if model.ch_lives >= 1 { model.ch_lives - 1 } else { 0 }
            score = ch_sub(model.ch_score, 50)
            if lives == 0 {
                next = {
                    ..model,
                    ch_score: score,
                    ch_lives: 0,
                    ch_streak: 0,
                    ch_phase: Lost,
                    mode: Calc,
                    ok: Bool.True,
                }
                { ..next, message: "Wrong - ${direction} (-50 pts). === CHALLENGE LOST === Grade ${ch_grade(next)} Score: ${score.to_str()}. Correct was ${ch_answer_text(spec)}. Enter next to retry this set at the banked score, challenge to restart, or quit/off." }
            } else {
                next = {
                    ..model,
                    ch_score: score,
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
expect lines(restore_body("rent 12000 25 0 0 250")) == ["Rent ceiling: $250.00 per month", "Move-in total: $250.00", "Deposit: $0.00", "Months to save: 1"]
expect lines(restore_body("rent 100 100 12 0 1")) == ["Rent ceiling: $8.33 per month", "Move-in total: $108.29", "Deposit: $99.96", "Months to save: 109"]
expect !restore_body("rent 0 30 1 200 400").ok
expect !restore_body("rent 60000 0 1 200 400").ok
expect !restore_body("rent 60000 101 1 200 400").ok
expect !restore_body("rent 60000 30 13 200 400").ok
expect !restore_body("rent 60000 30 1 200 0").ok
expect !restore_body("rent 60000 30 1 200 400.005").ok
expect !restore_body("rent 60000 30").ok
expect snapshot_body(restore_body("rent 1 2 3 4 5")) == "rent 1.00 2 3 4.00 5.00"
expect snapshot_body(update(example(init(0)), 1, "rent bad")) == snapshot_body(example(init(0)))
expect lines(update(example(init(0)), 1, "rent bad")) == []
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect restore_body("drive 12:00 1 1 1") == init(0)
expect snapshot_body(update(example(init(0)), 1, "reset")) == ""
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
        snapshot_body(m3) == "rent 60000.00 30 1 200.00 400.00" and
        snapshot_body(m4) == "rent 84000.00 25 1 100.00 500.00" and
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
    legacy = restore_body("rent 60000 30 1 200 400")
    legacy.ok and legacy == example(init(0))
}

## Challenge oracle: start, button row, goal/score/lives line in view;
## idle lines and snapshot stay exactly the legacy calculator ones.
expect {
    m = update(init(0), 1, "challenge")
    m.ok and m.ch_round == 1 and m.ch_lives == 3 and m.ch_phase == Active and
        Str.contains(view(init(0)), "[Challenge] [Hint] [Next] [Help] [Reset]") and
        Str.contains(view(m), "[Challenge] [Hint] [Next] [Help] [Reset]") and
        Str.contains(view(init(0)), "Goal: type challenge for 5 escalating rent rounds.") and
        List.any(lines(m), |l| Str.contains(l, "Challenge round 1/5 | Score: 0 | Lives: 3")) and
        List.any(lines(m), |l| Str.contains(l, "Round 1: $48000/yr, 30% rule. Answer the monthly rent ceiling.")) and
        List.any(lines(m), |l| Str.contains(l, "Goal: enter the exact answer")) and
        Str.contains(records(m), "Lives: 3") and
        lines(example(init(0))) == ["Rent ceiling: $1500.00 per month", "Move-in total: $3200.00", "Deposit: $1500.00", "Months to save: 8"] and
        snapshot_body(example(init(0))) == "rent 60000.00 30 1 200.00 400.00" and
        snapshot_body(init(0)) == "" and
        update(init(0), 1, "next").ch_round == 1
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

## Challenge oracle: hint costs 30 points (floored at zero) and shows the
## intermediate ceiling; hint/answer with no active round are errors.
expect {
    m1 = update(init(0), 1, "challenge")
    free = update(m1, 1, "hint")
    m2 = update(m1, 1, "answer 1200")
    hinted = update(m2, 1, "hint")
    free.ok and free.ch_score == 0 and free.ch_round == 1 and
        Str.contains(free.message, "Hint: ceiling = income x pct / 12") and
        hinted.ok and hinted.ch_score == 70 and hinted.ch_round == 2 and
        Str.contains(hinted.message, "Hint: ceiling is $1500.00") and
        Str.contains(hinted.message, "(-30 pts)") and
        !update(init(0), 1, "hint").ok and
        !update(init(0), 1, "answer 1200").ok
}

## Challenge oracle: full win path to grade S (100+225+350+475+600 = 1750),
## then next banks the score into a harder set, also played to a win.
## Set 2 answers: 1333, 3601, 8, 5299, 11134.50.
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
        Str.contains(lost.message, "=== CHALLENGE LOST === Grade D") and
        Str.contains(lost.message, "Correct was $1200.00") and
        List.any(lines(lost), |l| Str.contains(l, "=== CHALLENGE LOST === Grade D")) and
        retried.ch_phase == Active and retried.ch_round == 1 and
        retried.ch_lives == 3 and retried.ch_score == 0 and retried.ch_set == 0 and
        restarted.ch_phase == Active and restarted.ch_lives == 3 and
        restarted.ch_score == 0
}

## Challenge oracle: losing a banked harder set retries at the banked score.
expect {
    m1 = restore_body("challenge 1 1 1750 3 0 0 1750 a")
    w1 = update(m1, 1, "answer 1")
    w2 = update(w1, 1, "answer 1")
    lost = update(w2, 1, "answer 1")
    retried = update(lost, 1, "next")
    m1.ch_set == 1 and m1.ch_score == 1750 and m1.ch_banked == 1750 and
        lost.ch_phase == Lost and lost.ch_score == 1600 and
        retried.ch_phase == Active and retried.ch_set == 1 and
        retried.ch_round == 1 and retried.ch_lives == 3 and
        retried.ch_score == 1750 and retried.ch_banked == 1750
}

## Challenge oracle: quit, off and challenge off clear the game and restore
## the legacy calculator view/snapshot; challenge restarts mid-game.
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
        snapshot_body(quit) == "rent 60000.00 30 1 200.00 400.00" and
        lines(quit) == lines(example(init(0))) and
        off.ch_phase == Idle and challenge_off.ch_phase == Idle and
        quit_idle.ok and snapshot_body(quit_idle) == "" and
        update(quit, 1, "challenge").ch_round == 1 and
        update(m1, 1, "challenge").ch_score == 0
}

## Challenge oracle: snapshot round-trip mid-challenge, with and without a
## calculator result; a calculation during play keeps the game; legacy and
## pre-arcade snapshots restore, and a bogus suffix is ignored.
expect {
    m1 = update(update(init(0), 1, "challenge"), 1, "answer 1200")
    m2 = update(m1, 1, "answer 1")
    back = restore_body(snapshot_body(m2))
    s1 = update(update(example(init(0)), 1, "challenge"), 1, "answer 1200")
    calc = update(s1, 1, "rent 84000 25 1 100 500")
    calc_back = restore_body(snapshot_body(calc))
    legacy = restore_body("rent 60000 30 1 200 400")
    old = restore_body("rent 60000.00 30 1 200.00 400.00 challenge 1 100 1 1 w")
    snapshot_body(m2) == "challenge 0 2 50 2 0 1 0 a" and
        back.ch_round == 2 and back.ch_score == 50 and back.ch_lives == 2 and
        back.ch_phase == Active and snapshot_body(back) == snapshot_body(m2) and
        lines(back) == lines(m2) and
        calc.ch_round == 2 and calc.ch_score == 100 and
        List.any(lines(calc), |l| Str.contains(l, "Rent ceiling: $1750.00 per month")) and
        List.any(lines(calc), |l| Str.contains(l, "Challenge round 2/5")) and
        snapshot_body(calc) == "rent 84000.00 25 1 100.00 500.00 challenge 0 2 100 3 1 1 0 a" and
        snapshot_body(calc_back) == snapshot_body(calc) and
        lines(calc_back) == lines(calc) and
        legacy.ch_phase == Idle and legacy.ch_round == 0 and
        snapshot_body(legacy) == "rent 60000.00 30 1 200.00 400.00" and
        old.ch_phase == Active and old.ch_round == 2 and old.ch_score == 100 and
        old.ch_lives == 3 and
        snapshot_body(old) == "rent 60000.00 30 1 200.00 400.00 challenge 0 2 100 3 1 1 0 a" and
        restore_body("challenge 0 9 0 3 0 0 0 a").ch_phase == Idle
}
