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
    Help => { ..model, ok: Bool.True, message: "${help} ${workspace_help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => match apply_workspace(model, words) {
        Handled(next) => next
        NotWorkspace => apply(model, words)
    }
}

pair : U64 -> Str
pair = |n| if n < 10 { "0${n.to_str()}" } else { n.to_str() }

hundredths : U64 -> Str
hundredths = |n| {
    units = n / 100
    "${units.to_str()}.${pair(n % 100)}"
}

Model : {
    coffee : U64,
    ratio : U64,
    message : Str,
    ok : Bool,
    workspace : Workspace.State,
}

title = "Coffee Brew Ratio"
app_id = "coffee-brew-ratio"
help = "Enter coffee in grams and the brew ratio denominator (15 for 1:15). Try brew 30 15"
workspace_help = "Workspace: preset save/load/del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

empty_workspace : Workspace.State
empty_workspace = Workspace.initial(Workspace.default_history_cap)

init : U64 -> Model
init = |_seed| { coffee: 0, ratio: 0, message: help, ok: Bool.True, workspace: empty_workspace }

example : Model -> Model
example = |model| apply(model, ["brew", "30", "15"])

apply : Model, List(Str) -> Model
apply = |model, words| {
    coffee = Portions.amount(arg(words, 1), 0)
    ratio = Portions.amount(arg(words, 2), 0)
    if arg(words, 0) != "brew" or List.len(words) != 3 {
        { ..model, ok: Bool.False, message: help }
    } else if coffee == 0 or coffee > 9999 {
        { ..model, ok: Bool.False, message: "Enter coffee from 1 to 9999 grams." }
    } else if ratio == 0 or ratio > 30 {
        { ..model, ok: Bool.False, message: "Enter a ratio denominator from 1 to 30 (for example 15 for 1:15)." }
    } else {
        base = {
            coffee,
            ratio,
            ok: Bool.True,
            message: "Bloom is twice the coffee weight; the rest splits into three pours, the last taking any remainder gram.",
            workspace: model.workspace,
        }
        input = legacy_snapshot(base)
        summary = calc_summary(base)
        committed = Workspace.commit(model.workspace, { input, summary })
        next_ws = Workspace.record_entry(committed, calc_label(base), input, summary)
        { ..base, workspace: next_ws }
    }
}

lines : Model -> List(Str)
lines = |m| {
    if m.coffee == 0 or !m.ok {
        []
    } else {
        water = m.coffee * m.ratio
        bloom = if m.coffee * 2 > water { water } else { m.coffee * 2 }
        rest = water - bloom
        pour = rest / 3
        last = rest - 2 * pour
        [
            "Water: ${water.to_str()} g",
            "Bloom: ${bloom.to_str()} g",
            "Pours: ${pour.to_str()} g + ${pour.to_str()} g + ${last.to_str()} g",
        ]
    }
}

calc_label : Model -> Str
calc_label = |m| "${m.coffee.to_str()}g 1:${m.ratio.to_str()}"

calc_summary : Model -> Str
calc_summary = |m| Str.join_with(lines(m), " | ")

legacy_snapshot : Model -> Str
legacy_snapshot = |m| if m.coffee == 0 { "" } else {
    "brew ${m.coffee.to_str()} ${m.ratio.to_str()}"
}

apply_domain_only : Model, Str -> Try(Model, [BadState])
apply_domain_only = |model, text| {
    if text == "" {
        Ok({ coffee: 0, ratio: 0, message: help, ok: Bool.True, workspace: model.workspace })
    } else {
        words = Str.split_on(text, " ")
        coffee = Portions.amount(arg(words, 1), 0)
        ratio = Portions.amount(arg(words, 2), 0)
        if arg(words, 0) != "brew" or List.len(words) != 3 or coffee == 0 or coffee > 9999 or ratio == 0 or ratio > 30 {
            Err(BadState)
        } else {
            Ok({
                coffee,
                ratio,
                ok: Bool.True,
                message: "Bloom is twice the coffee weight; the rest splits into three pours, the last taking any remainder gram.",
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

snapshot : Model -> Str
snapshot = |m| {
    legacy = legacy_snapshot(m)
    if legacy == "" and is_empty_ws(m.workspace) {
        ""
    } else if legacy != "" and is_single_calc_ws(m.workspace, legacy) {
        legacy
    } else {
        encode_ws_snapshot(legacy, m.workspace)
    }
}

restore : Str -> Model
restore = |text| {
    if Str.starts_with(text, "ws1\n") {
        match decode_ws_snapshot(text) {
            Ok(restored) => restored
            Err(_) => init(0)
        }
    } else if Str.starts_with(text, "brew ") {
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

## Oracles: the filed worked example (30 g coffee at 1:15 -> 450 g water,
## a 60 g bloom plus three 130 g pours), plus a remainder-gram schedule.
expect lines(example(init(0))) == ["Water: 450 g", "Bloom: 60 g", "Pours: 130 g + 130 g + 130 g"]
expect lines(restore("brew 10 16")) == ["Water: 160 g", "Bloom: 20 g", "Pours: 46 g + 46 g + 48 g"]
expect lines(restore("brew 1 1")) == ["Water: 1 g", "Bloom: 1 g", "Pours: 0 g + 0 g + 0 g"]
expect !restore("brew 0 15").ok
expect !restore("brew 30 0").ok
expect !restore("brew 30 31").ok
expect !restore("brew 30.5 15").ok
expect !restore("brew 30").ok
expect snapshot(restore("brew 1 2")) == "brew 1 2"
expect snapshot(update(example(init(0)), 1, "brew bad")) == snapshot(example(init(0)))
expect lines(update(example(init(0)), 1, "brew bad")) == []
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore("drive 12:00 1 1 1") == init(0)
expect snapshot(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(view(example(init(0))), "Coffee Brew Ratio")
expect Str.contains(records(example(init(0))), "450 g")
expect Str.contains(stdio_view(example(init(0))), "Bloom: 60 g")

## Workspace oracles: legacy snapshot, presets, history, A/B compare, undo/redo, exports.
expect snapshot(example(init(0))) == "brew 30 15"
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save v60")
    m3 = update(m2, 1, "brew 18 16")
    m4 = update(m3, 1, "presets")
    m5 = update(m3, 1, "preset load v60")
    m6 = update(m5, 1, "preset del v60")
    m2.ok and m4.ok and Str.contains(m4.message, "v60") and
        lines(m5) == lines(m1) and m6.ok and List.is_empty(Workspace.list_presets(m6.workspace))
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "brew 18 16")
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
    m3 = update(m2, 1, "brew 18 16")
    m4 = update(m3, 1, "pin b")
    cmp = update(m4, 1, "compare")
    m2.ok and m4.ok and cmp.ok and
        Str.contains(cmp.message, "450 g") and Str.contains(cmp.message, "288 g")
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "brew 18 16")
    u1 = update(m2, 1, "undo")
    u0 = update(u1, 1, "undo")
    r1 = update(u0, 1, "redo")
    r2 = update(r1, 1, "redo")
    u1.ok and lines(u1) == lines(m1) and u0.ok and lines(u0) == [] and
        r1.ok and lines(r1) == lines(m1) and r2.ok and lines(r2) == lines(m2)
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save v60")
    csv = update(m2, 1, "export csv")
    md = update(m2, 1, "export md")
    js = update(m2, 1, "export json")
    gr = update(m2, 1, "export graph")
    csv.message == Workspace.to_csv(m2.workspace) and
        md.message == Workspace.to_markdown(m2.workspace) and
        js.message == Workspace.to_json(m2.workspace) and
        gr.message == Workspace.to_graph_records(m2.workspace, app_id) and
        Str.contains(gr.message, "id.utility/v1:coffee-brew-ratio:preset:v60\t")
}
expect {
    m1 = example(init(0))
    m2 = update(m1, 1, "preset save v60")
    m3 = update(m2, 1, "pin a")
    m4 = update(m3, 1, "brew 18 16")
    m5 = update(m4, 1, "pin b")
    restored = restore(snapshot(m5))
    Str.starts_with(snapshot(m5), "ws1\n") and
        lines(restored) == lines(m5) and
        restored.workspace == m5.workspace
}
