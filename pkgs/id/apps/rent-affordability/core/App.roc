import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace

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

Model : {
    income : U64,
    pct : U64,
    deposit_months : U64,
    fees : U64,
    saving : U64,
    workspace : Workspace.State,
    mode : ViewMode,
    message : Str,
    ok : Bool,
}

title = "Rent Affordability"
app_id = "rent-affordability"
help = "Enter yearly income in dollars, the rent rule percent, deposit months, fees in dollars and monthly saving in dollars. Try rent 60000 30 1 200 400"
workspace_help = "Workspace: preset save/load/del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example or help (presets, history, compare, undo/redo, export)")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

arg : List(Str), U64 -> Str
arg = |args, index| Commands.arg(args, index)

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 160) {
    TooLong => { ..model, ok: Bool.False, message: "Use at most 160 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, message: "${help} ${workspace_help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

pair : U64 -> Str
pair = |n| if n < 10 { "0${n.to_str()}" } else { n.to_str() }

hundredths : U64 -> Str
hundredths = |n| {
    units = n / 100
    "${units.to_str()}.${pair(n % 100)}"
}

init : U64 -> Model
init = |_seed| {
    income: 0,
    pct: 0,
    deposit_months: 0,
    fees: 0,
    saving: 0,
    workspace: Workspace.initial(Workspace.default_history_cap),
    mode: Calc,
    message: help,
    ok: Bool.True,
}

example : Model -> Model
example = |model| apply(model, ["rent", "60000", "30", "1", "200", "400"])

apply : Model, List(Str) -> Model
apply = |model, words| match try_workspace(model, words) {
    Ok(next) => next
    Err(NotWorkspace) => apply_calc(model, words)
}

parse_rent : List(Str) -> Try(RentParams, Str)
parse_rent = |words| {
    income = Portions.amount(arg(words, 1), 2)
    pct = Portions.amount(arg(words, 2), 0)
    deposit_months = Portions.amount(arg(words, 3), 0)
    fees = Portions.amount(arg(words, 4), 2)
    saving = Portions.amount(arg(words, 5), 2)
    if arg(words, 0) != "rent" or List.len(words) != 6 {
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
                mode: Calc,
                ok: Bool.True,
                message: msg,
            }
            Err(_) => { ..model, workspace: ws, mode: Calc, ok: Bool.False, message: "Stored snapshot could not be parsed." }
        }
    }
}

try_workspace : Model, List(Str) -> Try(Model, [NotWorkspace])
try_workspace = |model, words| match arg(words, 0) {
    "preset" => Ok(handle_preset(model, words))
    "presets" =>
        if List.len(words) == 1 {
            Ok({ ..model, mode: Presets, ok: Bool.True, message: presets_message(model.workspace) })
        } else {
            Ok({ ..model, ok: Bool.False, message: "Usage: presets" })
        }
    "history" => Ok(handle_history(model, words))
    "pin" => Ok(handle_pin(model, words))
    "compare" =>
        if List.len(words) == 1 {
            Ok({ ..model, mode: Compare, ok: Bool.True, message: compare_message(model.workspace) })
        } else {
            Ok({ ..model, ok: Bool.False, message: "Usage: compare" })
        }
    "undo" =>
        if List.len(words) == 1 {
            Ok(match Workspace.undo(model.workspace) {
                Err(_) => { ..model, ok: Bool.False, message: "Nothing to undo." }
                Ok(ws) =>
                    if Str.is_empty(ws.active.input) {
                        load_active_fields(model, ws, "Undid to empty state.")
                    } else {
                        load_active_fields(model, ws, "Undid to: ${ws.active.input}")
                    }
            })
        } else {
            Ok({ ..model, ok: Bool.False, message: "Usage: undo" })
        }
    "redo" =>
        if List.len(words) == 1 {
            Ok(match Workspace.redo(model.workspace) {
                Err(_) => { ..model, ok: Bool.False, message: "Nothing to redo." }
                Ok(ws) =>
                    if Str.is_empty(ws.active.input) {
                        load_active_fields(model, ws, "Redid to empty state.")
                    } else {
                        load_active_fields(model, ws, "Redid to: ${ws.active.input}")
                    }
            })
        } else {
            Ok({ ..model, ok: Bool.False, message: "Usage: redo" })
        }
    "export" => Ok(handle_export(model, words))
    _ => Err(NotWorkspace)
}

handle_preset : Model, List(Str) -> Model
handle_preset = |model, words| {
    name = Str.join_with(List.drop_first(words, 2), " ")
    match arg(words, 1) {
        "save" =>
            if Str.is_empty(model.workspace.active.input) {
                { ..model, ok: Bool.False, message: "Run a rent calculation before saving a preset." }
            } else {
                match Workspace.save_preset(model.workspace, name, model.workspace.active.input, model.workspace.active.summary) {
                    Err(_) => { ..model, ok: Bool.False, message: "Usage: preset save <name>" }
                    Ok(ws) => { ..model, workspace: ws, mode: Presets, ok: Bool.True, message: "Saved preset '${Str.trim(name)}'." }
                }
            }
        "load" =>
            if Str.is_empty(Str.trim(name)) {
                { ..model, ok: Bool.False, message: "Usage: preset load <name>" }
            } else {
                match Workspace.load_preset(model.workspace, name) {
                    Err(_) => { ..model, ok: Bool.False, message: "Preset '${Str.trim(name)}' not found." }
                    Ok(ws) => load_active_fields(model, ws, "Loaded preset '${Str.trim(name)}'.")
                }
            }
        "del" =>
            if Str.is_empty(Str.trim(name)) {
                { ..model, ok: Bool.False, message: "Usage: preset del <name>" }
            } else {
                match Workspace.delete_preset(model.workspace, name) {
                    Err(_) => { ..model, ok: Bool.False, message: "Preset '${Str.trim(name)}' not found." }
                    Ok(ws) => { ..model, workspace: ws, mode: Presets, ok: Bool.True, message: "Deleted preset '${Str.trim(name)}'." }
                }
            }
        _ => { ..model, ok: Bool.False, message: "Usage: preset save <name> | preset load <name> | preset del <name>" }
    }
}

handle_history : Model, List(Str) -> Model
handle_history = |model, words| {
    if List.len(words) == 1 {
        { ..model, mode: History, ok: Bool.True, message: history_message(model.workspace) }
    } else if List.len(words) == 2 and arg(words, 1) == "clear" {
        { ..model, workspace: Workspace.clear_history(model.workspace), mode: History, ok: Bool.True, message: "History cleared. Saved presets and pinned slots are kept." }
    } else {
        { ..model, ok: Bool.False, message: "Usage: history | history clear" }
    }
}

active_entry_for_pin : Workspace.State -> Try(Workspace.Entry, [NoActive])
active_entry_for_pin = |ws| {
    if Str.is_empty(ws.active.input) {
        Err(NoActive)
    } else {
        match List.get(Workspace.recent_entries(ws), 0) {
            Ok(latest) =>
                if latest.input == ws.active.input {
                    Ok(latest)
                } else {
                    Ok({ seq: ws.next_seq, label: "active", input: ws.active.input, summary: ws.active.summary })
                }
            Err(_) => Ok({ seq: ws.next_seq, label: "active", input: ws.active.input, summary: ws.active.summary })
        }
    }
}

handle_pin : Model, List(Str) -> Model
handle_pin = |model, words| {
    slot = arg(words, 1)
    if List.len(words) != 2 or (slot != "a" and slot != "b") {
        { ..model, ok: Bool.False, message: "Usage: pin a | pin b" }
    } else {
        match active_entry_for_pin(model.workspace) {
            Err(_) => { ..model, ok: Bool.False, message: "Run a rent calculation before pinning slot ${slot}." }
            Ok(entry) =>
                if slot == "a" {
                    { ..model, workspace: Workspace.pin_slot_a(model.workspace, entry), ok: Bool.True, message: "Pinned slot A: ${entry.input}" }
                } else {
                    { ..model, workspace: Workspace.pin_slot_b(model.workspace, entry), ok: Bool.True, message: "Pinned slot B: ${entry.input}" }
                }
        }
    }
}

handle_export : Model, List(Str) -> Model
handle_export = |model, words| {
    if List.len(words) != 2 {
        { ..model, ok: Bool.False, message: "Usage: export csv | export md | export json | export graph" }
    } else {
        match arg(words, 1) {
            "csv" => { ..model, mode: Export(Csv), ok: Bool.True, message: "CSV export ready." }
            "md" => { ..model, mode: Export(Md), ok: Bool.True, message: "Markdown export ready." }
            "json" => { ..model, mode: Export(Json), ok: Bool.True, message: "JSON export ready (id.utility-workspace/v1)." }
            "graph" => { ..model, mode: Export(Graph), ok: Bool.True, message: "ID-graph triple export ready." }
            _ => { ..model, ok: Bool.False, message: "Usage: export csv | export md | export json | export graph" }
        }
    }
}

presets_message : Workspace.State -> Str
presets_message = |ws| {
    count = List.len(Workspace.list_presets(ws))
    if count == 0 { "No presets saved." } else { "Showing ${count.to_str()} saved preset(s)." }
}

history_message : Workspace.State -> Str
history_message = |ws| {
    count = List.len(Workspace.recent_entries(ws))
    if count == 0 { "No history entries yet." } else { "Showing ${count.to_str()} recent history entry(s), newest first." }
}

compare_message : Workspace.State -> Str
compare_message = |ws| {
    if Workspace.has_comparison(ws) {
        "Comparing pinned slots A and B."
    } else {
        "Pin both slots with pin a and pin b to compare."
    }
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
    Calc =>
        if m.income == 0 or !m.ok {
            []
        } else {
            calc_lines_for({ income: m.income, pct: m.pct, deposit_months: m.deposit_months, fees: m.fees, saving: m.saving })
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

snapshot : Model -> Str
snapshot = |m| if m.income == 0 { "" } else {
    format_rent_cmd({ income: m.income, pct: m.pct, deposit_months: m.deposit_months, fees: m.fees, saving: m.saving })
}

restore : Str -> Model
restore = |text| if Str.starts_with(text, "rent ") { update(init(0), 1, text) } else { init(0) }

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
