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

ChPhase : [Idle, Active, Won, Lost, Done]

Model : {
    income : U64,
    pct : U64,
    deposit_months : U64,
    fees : U64,
    saving : U64,
    workspace : Workspace.State,
    ch_round : U64,
    ch_score : U64,
    ch_streak : U64,
    ch_wins : U64,
    ch_phase : ChPhase,
    mode : ViewMode,
    message : Str,
    ok : Bool,
}

title = "Rent Affordability"
app_id = "rent-affordability"
help = "Enter yearly income in dollars, the rent rule percent, deposit months, fees in dollars and monthly saving in dollars. Try rent 60000 30 1 200 400. Challenge game: challenge, answer <amount>, hint (-30 pts), next."
workspace_help = "Workspace: preset save/load/del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| {
    invite = if model.ch_round == 0 { ["Goal: type challenge for 5 escalating rent rounds."] } else { [] }
    rows = List.concat(lines(model), List.append(invite, "[Challenge] [Next] [Hint] [Help] [Reset]"))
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
    ch_round: 0,
    ch_score: 0,
    ch_streak: 0,
    ch_wins: 0,
    ch_phase: Idle,
    mode: Calc,
    message: help,
    ok: Bool.True,
}

example : Model -> Model
example = |model| apply(model, ["rent", "60000", "30", "1", "200", "400"])

apply : Model, List(Str) -> Model
apply = |model, words| match Commands.arg(words, 0) {
    "challenge" => ch_start(model)
    "next" => ch_next(model)
    "hint" => ch_hint(model)
    "answer" => ch_answer(model, words)
    _ =>
        match try_workspace(model, words) {
            Ok(next) => next
            Err(NotWorkspace) => apply_calc(model, words)
        }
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
            ch_round: model.ch_round,
            ch_score: model.ch_score,
            ch_streak: model.ch_streak,
            ch_wins: model.ch_wins,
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
                ch_round: model.ch_round,
                ch_score: model.ch_score,
                ch_streak: model.ch_streak,
                ch_wins: model.ch_wins,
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

calc_lines_for : RentParams -> List(Str)
calc_lines_for = |r| {
    rent = ceiling_for(r)
    deposit = rent * r.deposit_months
    move_in = rent + deposit + r.fees
    months = (move_in + r.saving - 1) / r.saving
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
        List.concat(base, ch_lines(m))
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

## Challenge state rides the snapshot as a canonical suffix token
## ("challenge <round> <score> <streak> <wins> <phase>"), omitted while
## idle so legacy snapshots stay byte-identical and still restore.
snapshot : Model -> Str
snapshot = |m| {
    rent_part = if m.income == 0 { "" } else {
        format_rent_cmd({ income: m.income, pct: m.pct, deposit_months: m.deposit_months, fees: m.fees, saving: m.saving })
    }
    if m.ch_round == 0 {
        rent_part
    } else {
        token = "challenge ${m.ch_round.to_str()} ${m.ch_score.to_str()} ${m.ch_streak.to_str()} ${m.ch_wins.to_str()} ${ch_phase_token(m.ch_phase)}"
        if Str.is_empty(rent_part) { token } else { "${rent_part} ${token}" }
    }
}

restore : Str -> Model
restore = |text| {
    words = Str.split_on(text, " ")
    if Commands.arg(words, 0) == "rent" {
        base = update(init(0), 1, Str.join_with(List.take_first(words, 6), " "))
        ch_decode(base, List.drop_first(words, 6))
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

ch_decode : Model, List(Str) -> Model
ch_decode = |model, words| {
    round = Portions.amount(Commands.arg(words, 1), 0)
    if Commands.arg(words, 0) != "challenge" or List.len(words) != 6 or round == 0 or round > 5 {
        model
    } else {
        phase = match Commands.arg(words, 5) {
            "a" => Active
            "w" => Won
            "l" => Lost
            "d" => Done
            _ => Idle
        }
        {
            ..model,
            ch_round: round,
            ch_score: Portions.amount(Commands.arg(words, 2), 0),
            ch_streak: Portions.amount(Commands.arg(words, 3), 0),
            ch_wins: Portions.amount(Commands.arg(words, 4), 0),
            ch_phase: phase,
            mode: Calc,
            ok: Bool.True,
            message: "Challenge restored at round ${round.to_str()} of 5.",
        }
    }
}

## --- Challenge game: 5 deterministic escalating rounds -------------------
## Scenarios are fixed by round number (no randomness): ceiling, move-in,
## months to save, then exact-cent move-in totals. One answer per round;
## correct scores 100 x round plus a 25-per-streak bonus, wrong loses the
## round and 50 points, a hint costs 30 points.
ch_scenario : U64 -> { prompt : Str, goal : Str, expected : U64, hint : Str }
ch_scenario = |round| match round {
    1 => { prompt: "Round 1: $48000/yr, 30% rule.", goal: "Answer the monthly rent ceiling.", expected: 120000, hint: "Hint: ceiling = income x pct / 12, pct as a percent." }
    2 => { prompt: "Round 2: $72000/yr, 25%, 1 deposit month, $300 fees.", goal: "Answer the move-in total.", expected: 330000, hint: "Hint: move-in = ceiling + deposit months x ceiling + fees." }
    3 => { prompt: "Round 3: $54000/yr, 30%, 2 dep. months, $150 fees, save $600/mo.", goal: "Answer months to save for move-in.", expected: 700, hint: "Hint: months = move-in / monthly saving, rounded up." }
    4 => { prompt: "Round 4: $96000/yr, 28%, 1 deposit month, $460 fees.", goal: "Answer the move-in total.", expected: 494000, hint: "Hint: ceiling is $96000 x 28% / 12; add deposit and fees." }
    _ => { prompt: "Round 5: $125000/yr, 32%, 2 deposit months, $500 fees.", goal: "Answer move-in, exact to the cent.", expected: 1049999, hint: "Hint: ceiling floors to cents: $125000 x 32% / 12 = $3333.33." }
}

ch_grade : U64 -> Str
ch_grade = |score| if score >= 1600 { "S" } else if score >= 1300 { "A" } else if score >= 1000 { "B" } else if score >= 600 { "C" } else { "D" }

ch_sub : U64, U64 -> U64
ch_sub = |score, cost| if score >= cost { score - cost } else { 0 }

ch_lines : Model -> List(Str)
ch_lines = |m| if m.ch_round == 0 { [] } else {
    sc = ch_scenario(m.ch_round)
    status = match m.ch_phase {
        Active => "Goal: ${sc.goal} answer <amount>; hint -30 pts."
        Won => "Round won. Press next to escalate."
        Lost => "Round lost. Press next to escalate."
        Done => "Challenge complete: grade ${ch_grade(m.ch_score)} (${m.ch_wins.to_str()}/5 wins). Type challenge to replay."
        Idle => "Type challenge to start."
    }
    [
        "Challenge round ${m.ch_round.to_str()}/5 | Score: ${m.ch_score.to_str()} | Streak: ${m.ch_streak.to_str()} | Wins: ${m.ch_wins.to_str()}",
        sc.prompt,
        status,
    ]
}

ch_start : Model -> Model
ch_start = |model| {
    sc = ch_scenario(1)
    {
    ..model,
    ch_round: 1,
    ch_score: 0,
    ch_streak: 0,
    ch_wins: 0,
    ch_phase: Active,
    mode: Calc,
    ok: Bool.True,
    message: "Challenge started! ${sc.prompt} ${sc.goal}",
    }
}

ch_next : Model -> Model
ch_next = |model| match model.ch_phase {
    Idle => ch_start(model)
    Active => { ..model, ok: Bool.False, message: "WARNING: answer round ${model.ch_round.to_str()} first (answer <amount>), or take a hint." }
    Done => { ..model, ok: Bool.True, message: "Challenge complete: grade ${ch_grade(model.ch_score)}, score ${model.ch_score.to_str()}, ${model.ch_wins.to_str()}/5 wins. Type challenge to replay." }
    _ =>
        if model.ch_round >= 5 {
            { ..model, ch_phase: Done, mode: Calc, ok: Bool.True, message: "Challenge complete: grade ${ch_grade(model.ch_score)}, score ${model.ch_score.to_str()}, ${model.ch_wins.to_str()}/5 wins. Type challenge to replay." }
        } else {
            round = model.ch_round + 1
            sc = ch_scenario(round)
            { ..model, ch_round: round, ch_phase: Active, mode: Calc, ok: Bool.True, message: "Escalating! ${sc.prompt} ${sc.goal}" }
        }
}

ch_hint : Model -> Model
ch_hint = |model| if model.ch_phase != Active {
    { ..model, ok: Bool.False, message: "No active round to hint. Type challenge to start." }
} else {
    sc = ch_scenario(model.ch_round)
    { ..model, ch_score: ch_sub(model.ch_score, 30), mode: Calc, ok: Bool.True, message: "${sc.hint} (-30 pts)" }
}

ch_answer : Model, List(Str) -> Model
ch_answer = |model, words| if model.ch_phase != Active {
    { ..model, ok: Bool.False, message: "No active round. Type challenge to start, or next to escalate." }
} else if List.len(words) != 2 {
    { ..model, ok: Bool.False, message: "Use answer <amount>, e.g. answer 1200 or answer 10499.99." }
} else {
    sc = ch_scenario(model.ch_round)
    given = Portions.amount(Commands.arg(words, 1), 2)
    if given == sc.expected {
        gained = 100 * model.ch_round + 25 * model.ch_streak
        {
            ..model,
            ch_score: model.ch_score + gained,
            ch_streak: model.ch_streak + 1,
            ch_wins: model.ch_wins + 1,
            ch_phase: Won,
            mode: Calc,
            ok: Bool.True,
            message: "WIN! +${gained.to_str()} pts (streak bonus included). Press next.",
        }
    } else {
        {
            ..model,
            ch_score: ch_sub(model.ch_score, 50),
            ch_streak: 0,
            ch_phase: Lost,
            mode: Calc,
            ok: Bool.True,
            message: "DANGER: wrong answer, round lost (-50 pts). Correct was ${hundredths(sc.expected)}. Press next.",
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
expect snapshot(update(example(init(0)), 1, "reset")) == ""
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

## Challenge oracle: start, button row, goal/score line in view.
expect {
    m = update(init(0), 1, "challenge")
    m.ok and m.ch_round == 1 and m.ch_phase == Active and
        Str.contains(view(m), "[Challenge] [Next] [Hint] [Help] [Reset]") and
        List.any(lines(m), |l| Str.contains(l, "Challenge round 1/5 | Score: 0")) and
        List.any(lines(m), |l| Str.contains(l, "Round 1: $48000/yr"))
}

## Challenge oracle: correct play wins and scores; next escalates.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer 1200")
    m3 = update(m2, 1, "next")
    m2.ch_phase == Won and m2.ch_score == 100 and m2.ch_streak == 1 and
        Str.contains(m2.message, "WIN!") and
        m3.ch_round == 2 and m3.ch_phase == Active and
        List.any(lines(m3), |l| Str.contains(l, "Round 2: $72000/yr"))
}

## Challenge oracle: wrong play loses the round, penalty and streak reset.
expect {
    m1 = update(update(init(0), 1, "challenge"), 1, "answer 1200")
    m2 = update(update(m1, 1, "next"), 1, "answer 9999")
    m2.ch_phase == Lost and m2.ch_score == 50 and m2.ch_streak == 0 and
        Str.contains(m2.message, "DANGER")
}

## Challenge oracle: hint costs 30 points and next refuses mid-round.
expect {
    m1 = update(update(init(0), 1, "challenge"), 1, "answer 1200")
    m2 = update(m1, 1, "next")
    m3 = update(m2, 1, "hint")
    m3.ok and m3.ch_score == 70 and Str.contains(m3.message, "Hint:") and
        !update(m2, 1, "next").ok and
        !update(init(0), 1, "hint").ok and
        !update(init(0), 1, "answer 1200").ok
}

## Challenge oracle: full win path to grade S (100+225+350+475+600).
expect {
    s0 = update(init(0), 1, "challenge")
    s1 = update(s0, 1, "answer 1200")
    s2 = update(update(s1, 1, "next"), 1, "answer 3300")
    s3 = update(update(s2, 1, "next"), 1, "answer 7")
    s4 = update(update(s3, 1, "next"), 1, "answer 4940")
    s5 = update(update(s4, 1, "next"), 1, "answer 10499.99")
    done = update(s5, 1, "next")
    s5.ch_wins == 5 and s5.ch_score == 1750 and
        done.ch_phase == Done and Str.contains(done.message, "grade S") and
        List.any(lines(done), |l| Str.contains(l, "grade S"))
}

## Challenge oracle: snapshot round-trip mid-challenge, with and without
## a calculator result; legacy snapshots restore idle.
expect {
    m1 = update(update(example(init(0)), 1, "challenge"), 1, "answer 1200")
    snap = snapshot(m1)
    back = restore(snap)
    bare = update(init(0), 1, "challenge")
    bare_back = restore(snapshot(bare))
    snap == "rent 60000.00 30 1 200.00 400.00 challenge 1 100 1 1 w" and
        back.ch_round == 1 and back.ch_score == 100 and back.ch_phase == Won and
        snapshot(back) == snap and
        bare_back.ch_round == 1 and bare_back.ch_phase == Active and
        snapshot(bare_back) == snapshot(bare) and
        restore("rent 60000 30 1 200 400").ch_round == 0
}
