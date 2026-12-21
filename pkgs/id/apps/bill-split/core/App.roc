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

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| {
    if Str.contains(model.message, "\n") {
        head = if model.ok { [title] } else { [title, "Error:"] }
        Str.join_with(List.concat(head, List.concat(lines(model), Str.split_on(model.message, "\n"))), "\n")
    } else {
        Panel.text(panel(model))
    }
}

records : Model -> Str
records = |model| Panel.records(panel(model))

arg : List(Str), U64 -> Str
arg = |args, index| Commands.arg(args, index)

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 160) {
    TooLong => { ..model, ok: Bool.False, message: "Use at most 160 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, message: "Use 1 to 100 people and a whole tip percent. Omit currency and percent signs. ${help} ${workspace_help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => match apply_workspace(model, words) {
        Handled(next) => next
        NotWorkspace => apply(model, words)
    }
}

Model : {
    cents : U64,
    people : U64,
    percent : U64,
    message : Str,
    ok : Bool,
    workspace : Workspace.State,
}

title = "Bill Split"
app_id = "bill-split"
help = "Enter the bill, people and tip percent. Try split 42.50 3 18"
workspace_help = "Workspace: preset save/load/del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

empty_workspace : Workspace.State
empty_workspace = Workspace.initial(Workspace.default_history_cap)

init : U64 -> Model
init = |_seed| {
    cents: 0,
    people: 0,
    percent: 0,
    message: help,
    ok: Bool.True,
    workspace: empty_workspace,
}

example : Model -> Model
example = |model| apply(model, ["split", "42.50", "3", "18"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    cents = Portions.amount(arg(words, 1), 2)
    people = Portions.amount(arg(words, 2), 0)
    percent = Portions.amount(arg(words, 3), 0)
    if arg(words, 0) != "split" or List.len(words) != 4 {
        { ..model, ok: Bool.False, message: "Try split 42.50 3 18 for three people and an 18% tip." }
    } else if cents == Portions.invalid {
        { ..model, ok: Bool.False, message: "Enter a bill from 0 to 999999.99 with up to two decimal places." }
    } else if people < 1 or people > 100 {
        { ..model, ok: Bool.False, message: "Choose 1 to 100 people." }
    } else if percent > 100 {
        { ..model, ok: Bool.False, message: "Enter a whole tip percentage from 0 to 100." }
    } else {
        base = {
            cents,
            people,
            percent,
            ok: Bool.True,
            message: "Bill: $${decimal(cents)} before a ${percent.to_str()}% tip.",
            workspace: model.workspace,
        }
        input = legacy_snapshot(base)
        summary = calc_summary(base)
        committed = Workspace.commit(model.workspace, { input, summary })
        next_ws = Workspace.record_entry(committed, calc_label(base), input, summary)
        { ..base, workspace: next_ws }
    }
}

decimal : U64 -> Str
decimal = |cents| {
    whole = cents / 100
    part = cents % 100
    zero = if part < 10 { "0" } else { "" }
    "${whole.to_str()}.${zero}${part.to_str()}"
}

share : U64, U64 -> Str
share = |count, cents| {
    if count == 1 { "1 person pays $${decimal(cents)}" } else { "${count.to_str()} people pay $${decimal(cents)}" }
}

## Round the tip once. Each extra penny goes to a different person.
lines : Model -> List(Str)
lines = |model| {
    if model.people == 0 {
        []
    } else {
        tip = (model.cents * model.percent + 50) / 100
        total = model.cents + tip
        base = total / model.people
        extra = total % model.people
        header = ["Total: $${decimal(total)}", "Tip: $${decimal(tip)}"]
        first = if extra > 0 { List.append(header, share(extra, base + 1)) } else { header }
        List.append(first, share(model.people - extra, base))
    }
}

calc_label : Model -> Str
calc_label = |model| "$${decimal(model.cents)} / ${model.people.to_str()} @ ${model.percent.to_str()}%"

calc_summary : Model -> Str
calc_summary = |model| Str.join_with(lines(model), " | ")

legacy_snapshot : Model -> Str
legacy_snapshot = |model| if model.people == 0 { "" } else { "split ${decimal(model.cents)} ${model.people.to_str()} ${model.percent.to_str()}" }

apply_domain_only : Model, Str -> Try(Model, [BadState])
apply_domain_only = |model, text| {
    if text == "" {
        Ok({ cents: 0, people: 0, percent: 0, message: help, ok: Bool.True, workspace: model.workspace })
    } else {
        words = Str.split_on(text, " ")
        cents = Portions.amount(arg(words, 1), 2)
        people = Portions.amount(arg(words, 2), 0)
        percent = Portions.amount(arg(words, 3), 0)
        if arg(words, 0) != "split" or List.len(words) != 4 or cents == Portions.invalid or people < 1 or people > 100 or percent > 100 {
            Err(BadState)
        } else {
            Ok({
                cents,
                people,
                percent,
                ok: Bool.True,
                message: "Bill: $${decimal(cents)} before a ${percent.to_str()}% tip.",
                workspace: model.workspace,
            })
        }
    }
}

active_entry : Model -> Try(Workspace.Entry, [NoActive])
active_entry = |model| {
    input = legacy_snapshot(model)
    if input == "" {
        Err(NoActive)
    } else {
        match List.first(Workspace.recent_entries(model.workspace)) {
            Ok(latest) if latest.input == input => Ok(latest)
            _ => Ok({ seq: 0, label: calc_label(model), input, summary: calc_summary(model) })
        }
    }
}

apply_workspace : Model, List(Str) -> [Handled(Model), NotWorkspace]
apply_workspace = |model, words| {
    cmd = arg(words, 0)
    if cmd == "presets" {
        if List.len(words) != 1 {
            Handled({ ..model, ok: Bool.False, message: "Use presets with no arguments." })
        } else {
            items = Workspace.list_presets(model.workspace)
            msg = if List.is_empty(items) {
                "No presets saved yet. Try preset save <name>."
            } else {
                formatted = List.map(items, |p| "${p.name} (${p.summary})")
                "Presets (${List.len(items).to_str()}): ${Str.join_with(formatted, "; ")}"
            }
            Handled({ ..model, ok: Bool.True, message: msg })
        }
    } else if cmd == "preset" {
        sub = arg(words, 1)
        name = Str.join_with(List.drop_first(words, 2), " ")
        if sub == "save" {
            input = legacy_snapshot(model)
            if input == "" {
                Handled({ ..model, ok: Bool.False, message: "Run a calculation before saving a preset." })
            } else {
                match Workspace.save_preset(model.workspace, name, input, calc_summary(model)) {
                    Err(EmptyPresetName) => Handled({ ..model, ok: Bool.False, message: "Enter a preset name: preset save <name>." })
                    Ok(next_ws) => Handled({ ..model, workspace: next_ws, ok: Bool.True, message: "Saved preset \"${name}\"." })
                }
            }
        } else if sub == "load" {
            if name == "" {
                Handled({ ..model, ok: Bool.False, message: "Enter a preset name: preset load <name>." })
            } else {
                match Workspace.load_preset(model.workspace, name) {
                    Err(PresetNotFound) => Handled({ ..model, ok: Bool.False, message: "Preset \"${name}\" not found." })
                    Ok(next_ws) => match apply_domain_only({ ..model, workspace: next_ws }, next_ws.active.input) {
                        Ok(loaded) => Handled({ ..loaded, workspace: next_ws, ok: Bool.True, message: "Loaded preset \"${name}\"." })
                        Err(BadState) => Handled({ ..model, ok: Bool.False, message: "Preset \"${name}\" contains invalid input." })
                    }
                }
            }
        } else if sub == "del" {
            if name == "" {
                Handled({ ..model, ok: Bool.False, message: "Enter a preset name: preset del <name>." })
            } else {
                match Workspace.delete_preset(model.workspace, name) {
                    Err(PresetNotFound) => Handled({ ..model, ok: Bool.False, message: "Preset \"${name}\" not found." })
                    Ok(next_ws) => Handled({ ..model, workspace: next_ws, ok: Bool.True, message: "Deleted preset \"${name}\"." })
                }
            }
        } else {
            Handled({ ..model, ok: Bool.False, message: "Use preset save <name>, preset load <name>, preset del <name>, or presets." })
        }
    } else if cmd == "history" {
        if List.len(words) == 1 {
            recent = Workspace.recent_entries(model.workspace)
            msg = if List.is_empty(recent) {
                "History is empty."
            } else {
                rows = List.map(recent, |e| "#${e.seq.to_str()} ${e.label} [${e.input}] -> ${e.summary}")
                "History (newest first): ${Str.join_with(rows, "; ")}"
            }
            Handled({ ..model, ok: Bool.True, message: msg })
        } else if List.len(words) == 2 and arg(words, 1) == "clear" {
            next_ws = Workspace.clear_history(model.workspace)
            Handled({ ..model, workspace: next_ws, ok: Bool.True, message: "History cleared." })
        } else {
            Handled({ ..model, ok: Bool.False, message: "Use history or history clear." })
        }
    } else if cmd == "pin" {
        slot = arg(words, 1)
        if List.len(words) != 2 or (slot != "a" and slot != "b") {
            Handled({ ..model, ok: Bool.False, message: "Use pin a or pin b." })
        } else {
            match active_entry(model) {
                Err(NoActive) => Handled({ ..model, ok: Bool.False, message: "Run a calculation before pinning a slot." })
                Ok(entry) => {
                    if slot == "a" {
                        next_ws = Workspace.pin_slot_a(model.workspace, entry)
                        Handled({ ..model, workspace: next_ws, ok: Bool.True, message: "Pinned slot A: ${entry.input} (${entry.summary})." })
                    } else {
                        next_ws = Workspace.pin_slot_b(model.workspace, entry)
                        Handled({ ..model, workspace: next_ws, ok: Bool.True, message: "Pinned slot B: ${entry.input} (${entry.summary})." })
                    }
                }
            }
        }
    } else if cmd == "compare" and List.len(words) == 1 {
        Handled(compare_slots(model))
    } else if cmd == "undo" {
        if List.len(words) != 1 {
            Handled({ ..model, ok: Bool.False, message: "Use undo with no arguments." })
        } else {
            match Workspace.undo(model.workspace) {
                Err(NothingToUndo) => Handled({ ..model, ok: Bool.False, message: "Nothing to undo." })
                Ok(next_ws) => match apply_domain_only({ ..model, workspace: next_ws }, next_ws.active.input) {
                    Ok(restored) => {
                        msg = if next_ws.active.input == "" { "Undone to initial state." } else { "Undone to ${next_ws.active.input}." }
                        Handled({ ..restored, workspace: next_ws, ok: Bool.True, message: msg })
                    }
                    Err(BadState) => Handled({ ..model, ok: Bool.False, message: "Could not restore previous state." })
                }
            }
        }
    } else if cmd == "redo" {
        if List.len(words) != 1 {
            Handled({ ..model, ok: Bool.False, message: "Use redo with no arguments." })
        } else {
            match Workspace.redo(model.workspace) {
                Err(NothingToRedo) => Handled({ ..model, ok: Bool.False, message: "Nothing to redo." })
                Ok(next_ws) => match apply_domain_only({ ..model, workspace: next_ws }, next_ws.active.input) {
                    Ok(restored) => {
                        msg = if next_ws.active.input == "" { "Redone to initial state." } else { "Redone to ${next_ws.active.input}." }
                        Handled({ ..restored, workspace: next_ws, ok: Bool.True, message: msg })
                    }
                    Err(BadState) => Handled({ ..model, ok: Bool.False, message: "Could not restore next state." })
                }
            }
        }
    } else if cmd == "export" {
        fmt = arg(words, 1)
        if List.len(words) != 2 {
            Handled({ ..model, ok: Bool.False, message: "Use export csv, export md, export json, or export graph." })
        } else if fmt == "csv" {
            Handled({ ..model, ok: Bool.True, message: Workspace.to_csv(model.workspace) })
        } else if fmt == "md" {
            Handled({ ..model, ok: Bool.True, message: Workspace.to_markdown(model.workspace) })
        } else if fmt == "json" {
            Handled({ ..model, ok: Bool.True, message: Workspace.to_json(model.workspace) })
        } else if fmt == "graph" {
            Handled({ ..model, ok: Bool.True, message: Workspace.to_graph_records(model.workspace, app_id) })
        } else {
            Handled({ ..model, ok: Bool.False, message: "Use export csv, export md, export json, or export graph." })
        }
    } else {
        NotWorkspace
    }
}

format_slot : Str, Workspace.Slot -> Str
format_slot = |label, slot| match slot {
    Empty => "Slot ${label}: empty"
    Pinned(e) => "Slot ${label}: #${e.seq.to_str()} ${e.label} [${e.input}] -> ${e.summary}"
}

compare_slots : Model -> Model
compare_slots = |model| {
    ws = model.workspace
    if Workspace.has_comparison(ws) {
        { ..model, ok: Bool.True, message: "Compare A vs B | ${format_slot("A", ws.slot_a)} | ${format_slot("B", ws.slot_b)}" }
    } else {
        match (ws.slot_a, ws.slot_b) {
            (Empty, Empty) => { ..model, ok: Bool.False, message: "Nothing pinned. Use pin a and pin b to compare two calculations." }
            _ => { ..model, ok: Bool.False, message: "${format_slot("A", ws.slot_a)} | ${format_slot("B", ws.slot_b)}" }
        }
    }
}

is_empty_ws : Workspace.State -> Bool
is_empty_ws = |ws| {
    ws.active.input == "" and
    ws.active.summary == "" and
    List.is_empty(ws.presets) and
    List.is_empty(ws.history) and
    ws.next_seq == 1 and
    ws.slot_a == Empty and
    ws.slot_b == Empty and
    List.is_empty(ws.undo_stack) and
    List.is_empty(ws.redo_stack) and
    ws.history_cap == Workspace.default_history_cap and
    ws.undo_cap == Workspace.default_undo_cap
}

is_single_calc_ws : Workspace.State, Str -> Bool
is_single_calc_ws = |ws, cmd| {
    List.is_empty(ws.presets) and
    ws.slot_a == Empty and
    ws.slot_b == Empty and
    List.is_empty(ws.redo_stack) and
    List.len(ws.history) == 1 and
    List.len(ws.undo_stack) == 1 and
    ws.next_seq == 2 and
    ws.history_cap == Workspace.default_history_cap and
    ws.undo_cap == Workspace.default_undo_cap and
    ws.active.input == cmd
}

## Snapshot the validated input when workspace is minimal, or encode full
## workspace state cleanly so presets, history, pins, and undo/redo round-trip.
snapshot : Model -> Str
snapshot = |model| {
    legacy = legacy_snapshot(model)
    if legacy == "" and is_empty_ws(model.workspace) {
        ""
    } else if legacy != "" and is_single_calc_ws(model.workspace, legacy) {
        legacy
    } else {
        encode_ws_snapshot(legacy, model.workspace)
    }
}

restore : Str -> Model
restore = |text| {
    if Str.starts_with(text, "ws1\n") {
        match decode_ws_snapshot(text) {
            Ok(restored) => restored
            Err(_) => init(0)
        }
    } else if Str.starts_with(text, "split ") {
        update(init(0), 1, text)
    } else {
        init(0)
    }
}

encode_ws_snapshot : Str, Workspace.State -> Str
encode_ws_snapshot = |state_cmd, ws| {
    header = [
        "ws1",
        "state\t${pct_encode(state_cmd)}",
        "caps\t${ws.history_cap.to_str()}\t${ws.undo_cap.to_str()}\t${ws.next_seq.to_str()}",
        "active\t${pct_encode(ws.active.input)}\t${pct_encode(ws.active.summary)}",
    ]
    preset_lines = List.map(ws.presets, |p|
        "preset\t${pct_encode(p.name)}\t${pct_encode(p.input)}\t${pct_encode(p.summary)}")
    history_lines = List.map(ws.history, |e|
        "history\t${e.seq.to_str()}\t${pct_encode(e.label)}\t${pct_encode(e.input)}\t${pct_encode(e.summary)}")
    slot_a_lines = match ws.slot_a {
        Empty => []
        Pinned(e) => ["slot_a\t${e.seq.to_str()}\t${pct_encode(e.label)}\t${pct_encode(e.input)}\t${pct_encode(e.summary)}"]
    }
    slot_b_lines = match ws.slot_b {
        Empty => []
        Pinned(e) => ["slot_b\t${e.seq.to_str()}\t${pct_encode(e.label)}\t${pct_encode(e.input)}\t${pct_encode(e.summary)}"]
    }
    undo_lines = List.map(ws.undo_stack, |s|
        "undo\t${pct_encode(s.input)}\t${pct_encode(s.summary)}")
    redo_lines = List.map(ws.redo_stack, |s|
        "redo\t${pct_encode(s.input)}\t${pct_encode(s.summary)}")
    all = List.concat(
        List.concat(header, preset_lines),
        List.concat(
            List.concat(history_lines, List.concat(slot_a_lines, slot_b_lines)),
            List.concat(undo_lines, redo_lines),
        ),
    )
    Str.join_with(all, "\n")
}

decode_ws_snapshot : Str -> Try(Model, [BadSnapshot])
decode_ws_snapshot = |text| {
    if Str.count_utf8_bytes(text) > 65536 {
        Err(BadSnapshot)
    } else {
        rows = List.drop_first(Str.split_on(text, "\n"), 1)
        init_acc = {
            ok: Bool.True,
            state_cmd: "",
            ws: empty_workspace,
            saw_state: Bool.False,
            saw_caps: Bool.False,
            saw_active: Bool.False,
        }
        parsed = List.fold(rows, init_acc, |acc, line| {
            if !acc.ok {
                acc
            } else {
                cols = Str.split_on(line, "\t")
                tag = arg(cols, 0)
                if tag == "state" and List.len(cols) == 2 {
                    match pct_decode(arg(cols, 1)) {
                        Ok(cmd) => { ..acc, state_cmd: cmd, saw_state: Bool.True }
                        Err(_) => { ..acc, ok: Bool.False }
                    }
                } else if tag == "caps" and List.len(cols) == 4 {
                    match (parse_u64(arg(cols, 1)), parse_u64(arg(cols, 2)), parse_u64(arg(cols, 3))) {
                        (Ok(hcap), Ok(ucap), Ok(nseq)) => {
                            ws = acc.ws
                            { ..acc, ws: { ..ws, history_cap: hcap, undo_cap: ucap, next_seq: nseq }, saw_caps: Bool.True }
                        }
                        _ => { ..acc, ok: Bool.False }
                    }
                } else if tag == "active" and List.len(cols) == 3 {
                    match (pct_decode(arg(cols, 1)), pct_decode(arg(cols, 2))) {
                        (Ok(inp), Ok(sum)) => {
                            ws = acc.ws
                            { ..acc, ws: { ..ws, active: { input: inp, summary: sum } }, saw_active: Bool.True }
                        }
                        _ => { ..acc, ok: Bool.False }
                    }
                } else if tag == "preset" and List.len(cols) == 4 {
                    match (pct_decode(arg(cols, 1)), pct_decode(arg(cols, 2)), pct_decode(arg(cols, 3))) {
                        (Ok(name), Ok(inp), Ok(sum)) => {
                            ws = acc.ws
                            { ..acc, ws: { ..ws, presets: List.append(ws.presets, { name, input: inp, summary: sum }) } }
                        }
                        _ => { ..acc, ok: Bool.False }
                    }
                } else if (tag == "history" or tag == "slot_a" or tag == "slot_b") and List.len(cols) == 5 {
                    match (parse_u64(arg(cols, 1)), pct_decode(arg(cols, 2)), pct_decode(arg(cols, 3)), pct_decode(arg(cols, 4))) {
                        (Ok(seq), Ok(lbl), Ok(inp), Ok(sum)) => {
                            entry = { seq, label: lbl, input: inp, summary: sum }
                            ws = acc.ws
                            next_ws = if tag == "history" {
                                { ..ws, history: List.append(ws.history, entry) }
                            } else if tag == "slot_a" {
                                { ..ws, slot_a: Pinned(entry) }
                            } else {
                                { ..ws, slot_b: Pinned(entry) }
                            }
                            { ..acc, ws: next_ws }
                        }
                        _ => { ..acc, ok: Bool.False }
                    }
                } else if (tag == "undo" or tag == "redo") and List.len(cols) == 3 {
                    match (pct_decode(arg(cols, 1)), pct_decode(arg(cols, 2))) {
                        (Ok(inp), Ok(sum)) => {
                            snap = { input: inp, summary: sum }
                            ws = acc.ws
                            next_ws = if tag == "undo" {
                                { ..ws, undo_stack: List.append(ws.undo_stack, snap) }
                            } else {
                                { ..ws, redo_stack: List.append(ws.redo_stack, snap) }
                            }
                            { ..acc, ws: next_ws }
                        }
                        _ => { ..acc, ok: Bool.False }
                    }
                } else {
                    { ..acc, ok: Bool.False }
                }
            }
        })
        if !parsed.ok or !parsed.saw_state or !parsed.saw_caps or !parsed.saw_active {
            Err(BadSnapshot)
        } else {
            match apply_domain_only(init(0), parsed.state_cmd) {
                Ok(domain) => Ok({ ..domain, workspace: parsed.ws })
                Err(_) => Err(BadSnapshot)
            }
        }
    }
}

parse_u64 : Str -> Try(U64, [BadUint])
parse_u64 = |text| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    if len == 0 or len > 18 {
        Err(BadUint)
    } else {
        res = List.fold(bytes, { value: 0, ok: Bool.True }, |acc, b| {
            if !acc.ok or b < 48 or b > 57 {
                { ..acc, ok: Bool.False }
            } else {
                { value: acc.value * 10 + (b - 48).to_u64(), ok: Bool.True }
            }
        })
        if res.ok { Ok(res.value) } else { Err(BadUint) }
    }
}

pct_encode : Str -> Str
pct_encode = |text| {
    bytes = List.fold(Str.to_utf8(text), [], |out, b| {
        if b == 37 or b == 9 or b == 10 or b == 13 or b < 32 {
            List.concat(out, [37, hex_upper(b / 16), hex_upper(b % 16)])
        } else {
            List.append(out, b)
        }
    })
    Str.from_utf8_lossy(bytes)
}

hex_upper : U8 -> U8
hex_upper = |n| if n < 10 { 48 + n } else { 55 + n }

hex_val : U8 -> Try(U8, [BadHex])
hex_val = |b| {
    if b >= 48 and b <= 57 {
        Ok(b - 48)
    } else if b >= 65 and b <= 70 {
        Ok(b - 55)
    } else if b >= 97 and b <= 102 {
        Ok(b - 87)
    } else {
        Err(BadHex)
    }
}

pct_decode : Str -> Try(Str, [BadEncoding])
pct_decode = |text| {
    bytes = Str.to_utf8(text)
    decode_pct_loop(bytes, 0, List.len(bytes), [])
}

decode_pct_loop : List(U8), U64, U64, List(U8) -> Try(Str, [BadEncoding])
decode_pct_loop = |bytes, pos, len, out| {
    if pos >= len {
        match Str.from_utf8(out) {
            Ok(s) => Ok(s)
            Err(_) => Err(BadEncoding)
        }
    } else {
        b = List.get(bytes, pos) ?? 0
        if b == 37 {
            if pos + 2 >= len {
                Err(BadEncoding)
            } else {
                hi_b = List.get(bytes, pos + 1) ?? 0
                lo_b = List.get(bytes, pos + 2) ?? 0
                match (hex_val(hi_b), hex_val(lo_b)) {
                    (Ok(hi), Ok(lo)) => decode_pct_loop(bytes, pos + 3, len, List.append(out, hi * 16 + lo))
                    _ => Err(BadEncoding)
                }
            }
        } else {
            decode_pct_loop(bytes, pos + 1, len, List.append(out, b))
        }
    }
}

## Oracles: exact known splits, half-up tip rounding and round-trip equality.
expect lines(example(init(0))) == ["Total: $50.15", "Tip: $7.65", "2 people pay $16.72", "1 person pays $16.71"]
expect lines(update(init(0), 1, "split 0.05 2 10")) == ["Total: $0.06", "Tip: $0.01", "2 people pay $0.03"]
expect !update(init(0), 1, "split 10 0 0").ok
expect !update(init(0), 1, "split 1.111 3 0").ok
expect !update(init(0), 1, "split 1 3 101").ok
expect restore(snapshot(example(init(0)))) == example(init(0))
expect Str.contains(records(example(init(0))), "$16.72")
expect Str.contains(view(example(init(0))), "Bill Split")

## Workspace oracles: legacy snapshot, presets, history, A/B compare, undo/redo, exports.
expect snapshot(example(init(0))) == "split 42.50 3 18"
expect lines(restore("split 42.50 3 18")) == ["Total: $50.15", "Tip: $7.65", "2 people pay $16.72", "1 person pays $16.71"]
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save dinner")
    m3 = update(m2, 1, "split 100 4 20")
    m4 = update(m3, 1, "presets")
    m5 = update(m3, 1, "preset load dinner")
    m6 = update(m5, 1, "preset del dinner")
    m2.ok and m4.ok and Str.contains(m4.message, "dinner") and
        lines(m5) == lines(m1) and m6.ok and List.is_empty(Workspace.list_presets(m6.workspace))
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "split 100 4 20")
    h1 = update(m2, 1, "history")
    h2 = update(m2, 1, "history clear")
    h3 = update(h2, 1, "history")
    h1.ok and Str.starts_with(h1.message, "History (newest first): #2 ") and Str.contains(h1.message, "#1 ") and
        h2.ok and List.is_empty(Workspace.recent_entries(h2.workspace)) and
        Str.contains(h3.message, "empty")
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "split 100 4 20")
    m4 = update(m3, 1, "pin b")
    cmp = update(m4, 1, "compare")
    m2.ok and m4.ok and cmp.ok and
        Str.contains(cmp.message, "$50.15") and Str.contains(cmp.message, "$120.00")
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "split 100 4 20")
    u1 = update(m2, 1, "undo")
    u0 = update(u1, 1, "undo")
    r1 = update(u0, 1, "redo")
    r2 = update(r1, 1, "redo")
    u1.ok and lines(u1) == lines(m1) and u0.ok and lines(u0) == [] and
        r1.ok and lines(r1) == lines(m1) and r2.ok and lines(r2) == lines(m2)
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save dinner")
    csv = update(m2, 1, "export csv")
    md = update(m2, 1, "export md")
    js = update(m2, 1, "export json")
    gr = update(m2, 1, "export graph")
    csv.message == Workspace.to_csv(m2.workspace) and
        md.message == Workspace.to_markdown(m2.workspace) and
        js.message == Workspace.to_json(m2.workspace) and
        gr.message == Workspace.to_graph_records(m2.workspace, app_id) and
        Str.contains(gr.message, "id.utility/v1:bill-split:preset:dinner\t")
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save dinner")
    m3 = update(m2, 1, "pin a")
    m4 = update(m3, 1, "split 100 4 20")
    m5 = update(m4, 1, "pin b")
    restored = restore(snapshot(m5))
    Str.starts_with(snapshot(m5), "ws1\n") and
        lines(restored) == lines(m5) and
        restored.workspace == m5.workspace
}
