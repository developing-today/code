import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace
import util.WorkspaceCommands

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

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: display_lines(model), message: model.message, ok: model.ok }

display_lines : Model -> List(Str)
display_lines = |model| List.concat(lines(model), challenge_lines(model))

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| ascii_view(model)

## Records keep the original calculator lines only, so idle records are
## unchanged by the challenge goal/button rows shown in the view.
records : Model -> Str
records = |model| Panel.records({ app_id, title, lines: lines(model), message: model.message, ok: model.ok })

num : Str -> U64
num = |text| Portions.amount(text, 0)

num_ok : Str, U64, U64 -> Bool
num_ok = |text, lo, hi| {
    value = num(text)
    value != Portions.invalid and value >= lo and value <= hi
}

decimal1 : U64 -> Str
decimal1 = |tenths| "${(tenths / 10).to_str()}.${(tenths % 10).to_str()}"

signed1 : U64, U64 -> Str
signed1 = |a, b| if a >= b { "+${decimal1(a - b)}" } else { "-${decimal1(b - a)}" }

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch_rows(model, raw, 300, "Compare tyre sizes. ${help} Challenge: challenge (or play) starts 8 rounds; answer a or b (or bare a/b in play); hint costs up to 30 pts and resets your streak; bank cashes out score plus 25 pts per life; undo takes back your last answer or hint; next advances, and after WIN/GAME OVER next banks your score and starts a harder level. ${workspace_help}", { reset: init, example, apply: dispatch_submit })

Model : {
    words : List(Str),
    message : Str,
    ok : Bool,
    extra_lines : List(Str),
    workspace : Workspace.State,
    challenge : Challenge,
}

## Arcade challenge state. Stage 0 means no game; stages 1-8 are the
## escalating rounds. The scenario for a (level, stage) pair is fixed
## (see scenario_for), so this record alone fully determines a game.
## bank carries cashed-out points across levels; best is the best streak
## this level; the undo_* fields snapshot the round before the last
## answer/hint so undo can take it back exactly once.
Challenge : {
    level : U64,
    stage : U64,
    score : U64,
    streak : U64,
    wins : U64,
    lives : U64,
    answered : Bool,
    hinted : Bool,
    done : Bool,
    bank : U64,
    best : U64,
    hints : U64,
    banked : Bool,
    can_undo : Bool,
    undo_score : U64,
    undo_streak : U64,
    undo_wins : U64,
    undo_lives : U64,
    undo_hinted : Bool,
}

no_challenge : Challenge
no_challenge = { level: 0, stage: 0, score: 0, streak: 0, wins: 0, lives: 0, answered: Bool.False, hinted: Bool.False, done: Bool.False, bank: 0, best: 0, hints: 0, banked: Bool.False, can_undo: Bool.False, undo_score: 0, undo_streak: 0, undo_wins: 0, undo_lives: 0, undo_hinted: Bool.False }

title = "Tyre Size Comparator"
app_id = "tyre-size-compare"
help = "Enter compare 225 65 17 235 60 17 100 to compare 225/65R17 with 235/60R17 at 100 km/h."
workspace_help = "Workspace: samples, sample <name>, preset save|load|del <name>, presets, history [clear], pin a|b [<seq>]|clear, compare (slots), undo, redo, export csv|md|json|graph."

builtin_samples : List({ name : Str, cmd : Str, note : Str })
builtin_samples = [
    { name: "suv-plus1", cmd: "compare 225 65 17 235 55 18 100", note: "SUV 17 to 18 inch wheel swap" },
    { name: "sedan", cmd: "compare 205 55 16 225 45 17 100", note: "Compact sedan low-profile upgrade" },
    { name: "truck", cmd: "compare 265 70 17 285 70 17 100", note: "Pickup upsize for clearance" },
    { name: "winter", cmd: "compare 235 45 18 215 55 17 100", note: "Narrower winter wheel package" },
]

init : U64 -> Model
init = |_seed| {
    words: [],
    message: help,
    ok: Bool.True,
    extra_lines: [],
    workspace: Workspace.initial(Workspace.default_history_cap),
    challenge: no_challenge,
}

example : Model -> Model
example = |model| apply(model, ["compare", "225", "65", "17", "235", "60", "17", "100"])

dispatch_submit : Model, List(Str) -> Model
dispatch_submit = |model, words| match Commands.arg(words, 0) {
    "challenge" => start_challenge(model, words)
    "play" => start_challenge(model, words)
    "game" => start_challenge(model, words)
    "start" => start_challenge(model, words)
    "retry" => start_challenge(model, words)
    "restart" => start_challenge(model, words)
    "next" => next_round(model, words)
    "continue" => next_round(model, words)
    "go" => next_round(model, words)
    "hint" => use_hint(model, words)
    "h" => use_hint(model, words)
    "bank" => bank_round(model, words)
    "cash" => bank_round(model, words)
    "takeback" => undo_round(model, words)
    "answer" => answer_command(model, words)
    "a" => answer_round(model, "a")
    "b" => answer_round(model, "b")
    "A" => answer_round(model, "a")
    "B" => answer_round(model, "b")
    "samples" => handle_samples(model, words)
    "sample" => handle_sample(model, words)
    "preset" => handle_preset(model, words)
    "presets" => handle_presets(model, words)
    "history" => handle_history(model, words)
    "pin" => handle_pin(model, words)
    "compare" if List.len(words) == 1 => handle_compare(model, words)
    "undo" if model.challenge.can_undo and !model.challenge.banked => undo_round(model, words)
    "undo" => handle_undo(model, words)
    "redo" => handle_redo(model, words)
    "export" => handle_export(model, words)
    "compare" => apply(model, words)
    "" => apply(model, words)
    _ => { ..model, ok: Bool.False, extra_lines: [], message: "Unknown command: ${Commands.arg(words, 0)}. Try compare, challenge, hint, next, bank, help or reset." }
}

canonical_compare_words : List(Str) -> Try(List(Str), Str)
canonical_compare_words = |words| {
    if Commands.arg(words, 0) != "compare" or List.len(words) != 8 {
        Err("Try compare 225 65 17 235 60 17 100: width, aspect and rim for both tyres, then speed in km/h.")
    } else if tyre_ok(words, 1) and tyre_ok(words, 4) and num_ok(Commands.arg(words, 7), 1, 300) {
        Ok([
            "compare",
            num(Commands.arg(words, 1)).to_str(),
            num(Commands.arg(words, 2)).to_str(),
            num(Commands.arg(words, 3)).to_str(),
            num(Commands.arg(words, 4)).to_str(),
            num(Commands.arg(words, 5)).to_str(),
            num(Commands.arg(words, 6)).to_str(),
            num(Commands.arg(words, 7)).to_str(),
        ])
    } else if !num_ok(Commands.arg(words, 1), 100, 400) {
        Err("Current width ${Commands.arg(words, 1)} is out of range: use 100 to 400 mm.")
    } else if !num_ok(Commands.arg(words, 2), 20, 90) {
        Err("Current aspect ${Commands.arg(words, 2)} is out of range: use 20 to 90.")
    } else if !num_ok(Commands.arg(words, 3), 10, 30) {
        Err("Current rim ${Commands.arg(words, 3)} is out of range: use 10 to 30 inches.")
    } else if !num_ok(Commands.arg(words, 4), 100, 400) {
        Err("New width ${Commands.arg(words, 4)} is out of range: use 100 to 400 mm.")
    } else if !num_ok(Commands.arg(words, 5), 20, 90) {
        Err("New aspect ${Commands.arg(words, 5)} is out of range: use 20 to 90.")
    } else if !num_ok(Commands.arg(words, 6), 10, 30) {
        Err("New rim ${Commands.arg(words, 6)} is out of range: use 10 to 30 inches.")
    } else {
        Err("Speed ${Commands.arg(words, 7)} is out of range: use 1 to 300 km/h.")
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| match canonical_compare_words(words) {
    Err(msg) => { ..model, ok: Bool.False, extra_lines: [], message: msg }
    Ok(canon) => {
        next = { ..model, words: canon, ok: Bool.True, extra_lines: [], message: "Tyres compared." }
        commit_calc(model, next)
    }
}

commit_calc : Model, Model -> Model
commit_calc = |prev, next| {
    input = legacy_snapshot(next)
    summary = summary_text(next)
    ws = Workspace.finish_calculation(prev.workspace, input, { input, summary })
    { ..next, workspace: ws, extra_lines: [] }
}

apply_workspace_snapshot : Model, Workspace.State, Str -> Model
apply_workspace_snapshot = |model, workspace, msg| {
    if workspace.active.input == "" {
        { ..init(0), workspace, challenge: model.challenge, ok: Bool.True, extra_lines: [], message: msg }
    } else {
        match canonical_compare_words(Str.split_on(workspace.active.input, " ")) {
            Ok(canon) => { ..model, words: canon, workspace, ok: Bool.True, extra_lines: [], message: msg }
            Err(_) => { ..init(0), workspace, challenge: model.challenge, ok: Bool.True, extra_lines: [], message: msg }
        }
    }
}

handle_samples : Model, List(Str) -> Model
handle_samples = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use samples with no arguments." }
    } else {
        rows = List.map(builtin_samples, |s| "${s.name}: ${s.cmd} (${s.note})")
        { ..model, ok: Bool.True, extra_lines: rows, message: "Use sample <name> to load a featured preset." }
    }
}

handle_sample : Model, List(Str) -> Model
handle_sample = |model, words| {
    target = Commands.arg(words, 1)
    if List.len(words) != 2 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use sample suv-plus1|sedan|truck|winter." }
    } else {
        found = List.fold(builtin_samples, Err(NotFound), |acc, s| match acc {
            Ok(v) => Ok(v)
            Err(_) => if s.name == target { Ok(s) } else { Err(NotFound) }
        })
        match found {
            Err(_) => { ..model, ok: Bool.False, extra_lines: [], message: "Unknown sample: ${target}. Try samples." }
            Ok(s) => {
                updated = apply(model, Str.split_on(s.cmd, " "))
                { ..updated, message: "Loaded sample ${s.name}: ${s.note}." }
            }
        }
    }
}

handle_preset : Model, List(Str) -> Model
handle_preset = |model, words| {
    sub = Commands.arg(words, 1)
    name = Str.join_with(List.drop_first(words, 2), " ")
    if sub == "save" {
        current = legacy_snapshot(model)
        if current == "" {
            { ..model, ok: Bool.False, extra_lines: [], message: "Run a comparison before saving a preset." }
        } else {
            match Workspace.save_preset(model.workspace, name, current, summary_text(model)) {
                Err(EmptyPresetName) => { ..model, ok: Bool.False, extra_lines: [], message: "Enter a preset name after preset save." }
                Ok(workspace) => { ..model, workspace, ok: Bool.True, extra_lines: [], message: "Saved preset ${Str.trim(name)}." }
            }
        }
    } else if sub == "load" {
        if List.len(words) < 3 {
            { ..model, ok: Bool.False, extra_lines: [], message: "Usage: preset load <name>" }
        } else {
            match Workspace.load_preset(model.workspace, name) {
                Err(PresetNotFound) => { ..model, ok: Bool.False, extra_lines: [], message: "Preset not found: ${Str.trim(name)}." }
                Ok(workspace) => apply_workspace_snapshot(model, workspace, "Loaded preset ${Str.trim(name)}.")
            }
        }
    } else if sub == "del" {
        if List.len(words) < 3 {
            { ..model, ok: Bool.False, extra_lines: [], message: "Usage: preset del <name>" }
        } else {
            match Workspace.delete_preset(model.workspace, name) {
                Err(PresetNotFound) => { ..model, ok: Bool.False, extra_lines: [], message: "Preset not found: ${Str.trim(name)}." }
                Ok(workspace) => { ..model, workspace, ok: Bool.True, extra_lines: [], message: "Deleted preset ${Str.trim(name)}." }
            }
        }
    } else {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use preset save <name>, preset load <name>, preset del <name>, or presets." }
    }
}

handle_presets : Model, List(Str) -> Model
handle_presets = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use presets with no arguments." }
    } else {
        saved = Workspace.list_presets(model.workspace)
        if List.is_empty(saved) {
            { ..model, ok: Bool.True, extra_lines: ["No saved presets."], message: "Use preset save <name> to save the current comparison." }
        } else {
            rows = List.map(saved, |p| "${p.name}: ${p.input} -> ${p.summary}")
            { ..model, ok: Bool.True, extra_lines: rows, message: "${U64.to_str(List.len(saved))} saved preset(s)." }
        }
    }
}

handle_history : Model, List(Str) -> Model
handle_history = |model, words| {
    if List.len(words) == 1 {
        recent = Workspace.recent_entries(model.workspace)
        if List.is_empty(recent) {
            { ..model, ok: Bool.True, extra_lines: ["No history entries."], message: "Run a comparison to record history." }
        } else {
            rows = List.map(recent, |e| "#${U64.to_str(e.seq)} ${e.input} -> ${e.summary}")
            { ..model, ok: Bool.True, extra_lines: rows, message: "${U64.to_str(List.len(recent))} history entry(ies), newest first." }
        }
    } else if List.len(words) == 2 and Commands.arg(words, 1) == "clear" {
        workspace = Workspace.clear_history(model.workspace)
        { ..model, workspace, ok: Bool.True, extra_lines: [], message: "Cleared history." }
    } else {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use history or history clear." }
    }
}

active_entry : Model, Str, Str -> Workspace.Entry
active_entry = |model, current, summary| Workspace.current_entry(model.workspace, current, summary)

handle_pin : Model, List(Str) -> Model
handle_pin = |model, words| WorkspaceCommands.pin_history(model, words, legacy_snapshot(model), |current| active_entry(model, current, summary_text(model)))

format_slot : Str, Workspace.Slot -> Str
format_slot = |label, slot| Workspace.format_slot(label, slot)

handle_compare : Model, List(Str) -> Model
handle_compare = |model, _words| {
    ws = model.workspace
    row_a = format_slot("A", ws.slot_a)
    row_b = format_slot("B", ws.slot_b)
    if Workspace.has_comparison(ws) {
        diff_lines = match (ws.slot_a, ws.slot_b) {
            (Pinned(a), Pinned(b)) => compare_slot_deltas(a.input, b.input)
            _ => ["Delta: Incomplete"]
        }
        { ..model, ok: Bool.True, extra_lines: List.concat([row_a, row_b], diff_lines), message: "Comparing pinned slots A and B." }
    } else {
        { ..model, ok: Bool.True, extra_lines: [row_a, row_b], message: "Pin both slots with pin a and pin b to compare." }
    }
}

compare_slot_deltas : Str, Str -> List(Str)
compare_slot_deltas = |input_a, input_b| {
    if input_a == input_b {
        ["Delta: Same input"]
    } else {
        match (canonical_compare_words(Str.split_on(input_a, " ")), canonical_compare_words(Str.split_on(input_b, " "))) {
            (Ok(wa), Ok(wb)) => {
                new_a = diameter(wa, 4)
                new_b = diameter(wb, 4)
                spd_a = num(Commands.arg(wa, 7)) * 10 * new_a / diameter(wa, 1)
                spd_b = num(Commands.arg(wb, 7)) * 10 * new_b / diameter(wb, 1)
                ["Delta (B - A): New dia ${signed1(new_b, new_a)} mm, Actual speed ${signed1(spd_b, spd_a)} km/h"]
            }
            _ => ["Delta: Different inputs"]
        }
    }
}

handle_undo : Model, List(Str) -> Model
handle_undo = |model, words| WorkspaceCommands.undo(model, words, apply_workspace_snapshot)

handle_redo : Model, List(Str) -> Model
handle_redo = |model, words| WorkspaceCommands.redo(model, words, apply_workspace_snapshot)

handle_export : Model, List(Str) -> Model
handle_export = |model, words| WorkspaceCommands.export(model, words, app_id)

tyre_ok : List(Str), U64 -> Bool
tyre_ok = |words, base| num_ok(Commands.arg(words, base), 100, 400) and num_ok(Commands.arg(words, base + 1), 20, 90) and num_ok(Commands.arg(words, base + 2), 10, 30)

## Overall diameter in tenths of a millimetre: the rim contributes
## rim_inches * 254 tenths, and each sidewall contributes
## width * aspect / 10 tenths (width in mm times aspect percent).
diameter : List(Str), U64 -> U64
diameter = |words, base| num(Commands.arg(words, base + 2)) * 254 + 2 * (num(Commands.arg(words, base)) * num(Commands.arg(words, base + 1)) / 10)

sidewall : List(Str), U64 -> U64
sidewall = |words, base| num(Commands.arg(words, base)) * num(Commands.arg(words, base + 1)) / 10

## Circumference in tenths of a millimetre, using pi * 10000 = 31416.
circumference : U64 -> U64
circumference = |dia| dia * 31416 / 10000

calc_lines : Model -> List(Str)
calc_lines = |model| {
    if List.is_empty(model.words) {
        []
    } else {
        old_dia = diameter(model.words, 1)
        new_dia = diameter(model.words, 4)
        speed = num(Commands.arg(model.words, 7))
        actual_tenths = speed * 10 * new_dia / old_dia
        pct_tenths = if new_dia >= old_dia { (new_dia - old_dia) * 1000 / old_dia } else { (old_dia - new_dia) * 1000 / old_dia }
        pct = if new_dia >= old_dia { "+${decimal1(pct_tenths)}" } else { "-${decimal1(pct_tenths)}" }
        [
            "Current diameter: ${decimal1(old_dia)} mm (sidewall ${decimal1(sidewall(model.words, 1))} mm, circumference ${decimal1(circumference(old_dia))} mm)",
            "New diameter: ${decimal1(new_dia)} mm (sidewall ${decimal1(sidewall(model.words, 4))} mm, circumference ${decimal1(circumference(new_dia))} mm)",
            "Diameter change: ${signed1(new_dia, old_dia)} mm (${pct}%)",
            "At ${speed.to_str()} km/h indicated, actual speed is ${decimal1(actual_tenths)} km/h.",
        ]
    }
}

summary_text : Model -> Str
summary_text = |m| {
    if List.is_empty(m.words) {
        ""
    } else {
        old_dia = diameter(m.words, 1)
        new_dia = diameter(m.words, 4)
        speed = num(Commands.arg(m.words, 7))
        actual_tenths = speed * 10 * new_dia / old_dia
        "Old ${decimal1(old_dia)} mm | New ${decimal1(new_dia)} mm | Actual ${decimal1(actual_tenths)} km/h"
    }
}

lines : Model -> List(Str)
lines = |model| {
    if !model.ok {
        []
    } else if !List.is_empty(model.extra_lines) {
        model.extra_lines
    } else {
        calc_lines(model)
    }
}

sanitize_ascii : Str -> Str
sanitize_ascii = |text| {
    cleaned = sanitize_bytes(Str.to_utf8(text), Bool.False, [])
    match Str.from_utf8(cleaned) {
        Ok(s) => s
        Err(_) => ""
    }
}

sanitize_bytes : List(U8), Bool, List(U8) -> List(U8)
sanitize_bytes = |bytes, in_csi, out| match List.first(bytes) {
    Err(_) => out
    Ok(b) => {
        rest = List.drop_first(bytes, 1)
        if in_csi {
            if b >= 64 and b <= 126 {
                sanitize_bytes(rest, Bool.False, out)
            } else {
                sanitize_bytes(rest, Bool.True, out)
            }
        } else if b == 27 {
            match List.first(rest) {
                Ok(91) => sanitize_bytes(List.drop_first(rest, 1), Bool.True, out)
                _ => sanitize_bytes(rest, Bool.False, out)
            }
        } else if b >= 32 and b <= 126 {
            sanitize_bytes(rest, Bool.False, List.append(out, b))
        } else if b == 9 {
            sanitize_bytes(rest, Bool.False, List.append(out, 32))
        } else if b >= 192 {
            sanitize_bytes(rest, Bool.False, List.append(out, 63))
        } else {
            sanitize_bytes(rest, Bool.False, out)
        }
    }
}

split_chunks : List(U8), U64, List(Str) -> List(Str)
split_chunks = |bytes, width, acc| {
    len = List.len(bytes)
    if len == 0 {
        acc
    } else if len <= width {
        chunk = match Str.from_utf8(bytes) {
            Ok(s) => s
            Err(_) => ""
        }
        List.append(acc, chunk)
    } else {
        head = List.sublist(bytes, { start: 0, len: width })
        tail = List.sublist(bytes, { start: width, len: len - width })
        chunk = match Str.from_utf8(head) {
            Ok(s) => s
            Err(_) => ""
        }
        split_chunks(tail, width, List.append(acc, chunk))
    }
}

wrap_step : List(Str), Str, List(Str), U64 -> List(Str)
wrap_step = |words, current, acc, width| match List.first(words) {
    Err(_) => if current == "" { acc } else { List.append(acc, current) }
    Ok(word) => {
        rest = List.drop_first(words, 1)
        wlen = Str.count_utf8_bytes(word)
        if wlen > width {
            flushed = if current == "" { acc } else { List.append(acc, current) }
            chunks = split_chunks(Str.to_utf8(word), width, [])
            wrap_step(rest, "", List.concat(flushed, chunks), width)
        } else if current == "" {
            wrap_step(rest, word, acc, width)
        } else if Str.count_utf8_bytes(current) + 1 + wlen <= width {
            wrap_step(rest, "${current} ${word}", acc, width)
        } else {
            wrap_step(rest, word, List.append(acc, current), width)
        }
    }
}

wrap_line : Str, U64 -> List(Str)
wrap_line = |raw, width| {
    clean = sanitize_ascii(raw)
    if clean == "" {
        [""]
    } else if Str.count_utf8_bytes(clean) <= width {
        [clean]
    } else {
        wrap_step(Str.split_on(clean, " "), "", [], width)
    }
}

wrap_all : List(Str), U64 -> List(Str)
wrap_all = |rows, width|
    List.fold(rows, [], |acc, row| List.concat(acc, wrap_line(row, width)))

ascii_view : Model -> Str
ascii_view = |model| {
    body = if model.ok {
        List.concat([title], List.concat(display_lines(model), Str.split_on(model.message, "\n")))
    } else {
        prev = calc_lines(model)
        header = List.concat([title, "Error: ${model.message}"], challenge_lines(model))
        if List.is_empty(prev) {
            header
        } else {
            List.concat(header, List.concat(["Previous result"], prev))
        }
    }
    Str.join_with(wrap_all(body, 78), "\n")
}

is_clean_ascii_78 : Str -> Bool
is_clean_ascii_78 = |text| {
    rows = Str.split_on(text, "\n")
    List.all(rows, |row| {
        bytes = Str.to_utf8(row)
        List.len(bytes) <= 78 and List.all(bytes, |b| b >= 32 and b <= 126)
    })
}

## The plain calculator snapshot: the canonical compare words, or "".
## Workspace presets, pins and history keep storing this form, so a game
## in progress never leaks into workspace entries.
legacy_snapshot : Model -> Str
legacy_snapshot = |model| Str.join_with(model.words, " ")

snapshot : Model -> Str
snapshot = |model| {
    legacy = legacy_snapshot(model)
    if model.challenge == no_challenge {
        legacy
    } else {
        saved_message = if Str.contains(model.message, "\n") { "" } else { model.message }
        "ts3\n${encode_challenge(model)}\nmsg\t${saved_message}\n${legacy}"
    }
}

## Legacy snapshots ("" or "compare ...") restore exactly as before, with
## no challenge. A challenge wraps that same legacy snapshot in a "ts3"
## envelope carrying the challenge record, the ok flag and the one-line
## message, so a game survives a round trip. Older "ts2" envelopes (the
## six-round game, without bank/best/hints/undo fields) still restore,
## with those fields defaulted.
restore : Str -> Model
restore = |text| {
    if Str.starts_with(text, "ts3\n") or Str.starts_with(text, "ts2\n") {
        parts = Str.split_on(text, "\n")
        inner = Str.join_with(List.drop_first(parts, 3), "\n")
        match decode_challenge(Commands.arg(parts, 1)) {
            Ok(saved) => {
                base = restore(inner)
                stored = Commands.arg(parts, 2)
                message = if Str.starts_with(stored, "msg\t") {
                    Str.join_with(List.drop_first(Str.split_on(stored, "\t"), 1), "\t")
                } else {
                    ""
                }
                { ..base, challenge: saved.challenge, ok: saved.ok, extra_lines: [], message: if message == "" { challenge_message(saved.challenge) } else { message } }
            }
            Err(_) => init(0)
        }
    } else if Str.starts_with(text, "compare ") {
        update(init(0), 1, text)
    } else {
        init(0)
    }
}

encode_challenge : Model -> Str
encode_challenge = |model| {
    c = model.challenge
    flag = |b| if b { "1" } else { "0" }
    "ch ${c.level.to_str()} ${c.stage.to_str()} ${c.score.to_str()} ${c.streak.to_str()} ${c.wins.to_str()} ${c.lives.to_str()} ${flag(c.answered)} ${flag(c.hinted)} ${flag(c.done)} ${flag(model.ok)} ${c.bank.to_str()} ${c.best.to_str()} ${c.hints.to_str()} ${flag(c.banked)} ${flag(c.can_undo)} ${c.undo_score.to_str()} ${c.undo_streak.to_str()} ${c.undo_wins.to_str()} ${c.undo_lives.to_str()} ${flag(c.undo_hinted)}"
}

decode_challenge : Str -> Try({ challenge : Challenge, ok : Bool }, [BadState])
decode_challenge = |text| {
    words = Str.split_on(text, " ")
    level = num(Commands.arg(words, 1))
    stage = num(Commands.arg(words, 2))
    score = num(Commands.arg(words, 3))
    streak = num(Commands.arg(words, 4))
    wins = num(Commands.arg(words, 5))
    lives = num(Commands.arg(words, 6))
    answered = num(Commands.arg(words, 7))
    hinted = num(Commands.arg(words, 8))
    done = num(Commands.arg(words, 9))
    ok_flag = num(Commands.arg(words, 10))
    bank = num(Commands.arg(words, 11))
    best = num(Commands.arg(words, 12))
    hints = num(Commands.arg(words, 13))
    banked = num(Commands.arg(words, 14))
    can_undo = num(Commands.arg(words, 15))
    undo_score = num(Commands.arg(words, 16))
    undo_streak = num(Commands.arg(words, 17))
    undo_wins = num(Commands.arg(words, 18))
    undo_lives = num(Commands.arg(words, 19))
    undo_hinted = num(Commands.arg(words, 20))
    legacy = List.len(words) == 11
    valid = Commands.arg(words, 0) == "ch" and (legacy or List.len(words) == 21) and
        level >= 1 and level <= 99 and stage >= 1 and stage <= 8 and
        score != Portions.invalid and streak <= 8 and wins <= 8 and lives <= 3 and
        answered <= 1 and hinted <= 1 and done <= 1 and ok_flag <= 1 and
        (legacy or (bank != Portions.invalid and best <= 8 and hints <= 8 and banked <= 1 and
            can_undo <= 1 and undo_score != Portions.invalid and undo_streak <= 8 and
            undo_wins <= 8 and undo_lives <= 3 and undo_hinted <= 1))
    if valid {
        Ok({
            challenge: {
                level, stage, score, streak, wins, lives,
                answered: answered == 1, hinted: hinted == 1, done: done == 1,
                bank: if legacy { 0 } else { bank },
                best: if legacy { streak } else { best },
                hints: if legacy { 0 } else { hints },
                banked: !legacy and banked == 1,
                can_undo: !legacy and can_undo == 1,
                undo_score: if legacy { score } else { undo_score },
                undo_streak: if legacy { streak } else { undo_streak },
                undo_wins: if legacy { wins } else { undo_wins },
                undo_lives: if legacy { lives } else { undo_lives },
                undo_hinted: if legacy { hinted == 1 } else { undo_hinted == 1 },
            },
            ok: ok_flag == 1,
        })
    } else {
        Err(BadState)
    }
}

## Challenge mode: eight deterministic rounds per level, margins shrink
## as the stage rises and again on harder levels (next after WIN/GAME
## OVER banks the score and starts the next level; level 3+ uses the
## tightest scenario set). Answer a or b (bare, or answer a|b): which
## tyre is taller overall, which has the taller sidewall, or whether
## actual speed beats the indicated speed after a swap. Correct answers
## earn points plus a streak bonus; wrong answers cost 50 pts and a life
## (three lives, DANGER on the last); a hint costs up to 30 pts once per
## round, resets the streak, and gives the formula and ranges. Bank
## cashes out early (score + 25 pts per life); undo/takeback reverts the
## last answer or hint in the current round, once.
## Exact answers are computed by this app's own diameter/sidewall
## formulas applied to the scenario sizes.

Scenario : { kind : Str, aw : U64, aa : U64, ar : U64, bw : U64, ba : U64, br : U64, speed : U64 }

scenario_for : U64, U64 -> Scenario
scenario_for = |level, stage| {
    if level <= 1 {
        match stage {
            1 => { kind: "taller", aw: 235, aa: 60, ar: 17, bw: 225, ba: 65, br: 17, speed: 100 }
            2 => { kind: "sidewall", aw: 205, aa: 55, ar: 16, bw: 225, ba: 45, br: 17, speed: 100 }
            3 => { kind: "taller", aw: 205, aa: 55, ar: 16, bw: 225, ba: 45, br: 18, speed: 100 }
            4 => { kind: "speedo", aw: 235, aa: 60, ar: 17, bw: 225, ba: 65, br: 17, speed: 100 }
            5 => { kind: "taller", aw: 285, aa: 65, ar: 17, bw: 265, ba: 70, br: 17, speed: 100 }
            6 => { kind: "taller", aw: 235, aa: 45, ar: 18, bw: 215, ba: 55, br: 17, speed: 100 }
            7 => { kind: "sidewall", aw: 205, aa: 40, ar: 16, bw: 235, ba: 35, br: 18, speed: 100 }
            _ => { kind: "taller", aw: 215, aa: 70, ar: 15, bw: 225, ba: 50, br: 18, speed: 100 }
        }
    } else if level == 2 {
        match stage {
            1 => { kind: "taller", aw: 245, aa: 45, ar: 18, bw: 225, ba: 50, br: 18, speed: 100 }
            2 => { kind: "sidewall", aw: 235, aa: 45, ar: 18, bw: 255, ba: 40, br: 19, speed: 100 }
            3 => { kind: "taller", aw: 205, aa: 60, ar: 16, bw: 225, ba: 55, br: 16, speed: 100 }
            4 => { kind: "speedo", aw: 225, aa: 55, ar: 17, bw: 235, ba: 50, br: 18, speed: 100 }
            5 => { kind: "taller", aw: 245, aa: 65, ar: 17, bw: 265, ba: 55, br: 18, speed: 100 }
            6 => { kind: "taller", aw: 255, aa: 30, ar: 20, bw: 225, ba: 40, br: 19, speed: 100 }
            7 => { kind: "taller", aw: 215, aa: 45, ar: 18, bw: 245, ba: 55, br: 15, speed: 100 }
            _ => { kind: "speedo", aw: 245, aa: 45, ar: 18, bw: 225, ba: 50, br: 18, speed: 100 }
        }
    } else {
        match stage {
            1 => { kind: "taller", aw: 235, aa: 50, ar: 17, bw: 225, ba: 55, br: 17, speed: 100 }
            2 => { kind: "sidewall", aw: 205, aa: 40, ar: 16, bw: 235, ba: 35, br: 18, speed: 100 }
            3 => { kind: "taller", aw: 245, aa: 45, ar: 18, bw: 225, ba: 50, br: 18, speed: 100 }
            4 => { kind: "speedo", aw: 225, aa: 55, ar: 17, bw: 235, ba: 50, br: 18, speed: 100 }
            5 => { kind: "taller", aw: 225, aa: 45, ar: 18, bw: 205, ba: 60, br: 16, speed: 100 }
            6 => { kind: "sidewall", aw: 255, aa: 35, ar: 19, bw: 215, ba: 45, br: 17, speed: 100 }
            7 => { kind: "taller", aw: 215, aa: 50, ar: 18, bw: 265, ba: 55, br: 15, speed: 100 }
            _ => { kind: "speedo", aw: 215, aa: 45, ar: 18, bw: 245, ba: 55, br: 15, speed: 100 }
        }
    }
}

## Scenario sizes as canonical compare words, so diameter/sidewall above
## compute the exact answers with the calculator's own arithmetic.
scenario_words : Scenario -> List(Str)
scenario_words = |sc| ["compare", sc.aw.to_str(), sc.aa.to_str(), sc.ar.to_str(), sc.bw.to_str(), sc.ba.to_str(), sc.br.to_str(), sc.speed.to_str()]

a_value : Scenario -> U64
a_value = |sc| match sc.kind {
    "sidewall" => sidewall(scenario_words(sc), 1)
    "speedo" => sc.speed * 10 * diameter(scenario_words(sc), 4) / diameter(scenario_words(sc), 1)
    _ => diameter(scenario_words(sc), 1)
}

b_value : Scenario -> U64
b_value = |sc| match sc.kind {
    "sidewall" => sidewall(scenario_words(sc), 4)
    "speedo" => sc.speed * 10
    _ => diameter(scenario_words(sc), 4)
}

## No scenario is a tie (checked by an expect below), so a or b always wins.
correct_pick : Scenario -> Str
correct_pick = |sc| if a_value(sc) > b_value(sc) { "a" } else { "b" }

tyre_label : U64, U64, U64 -> Str
tyre_label = |width, aspect, rim| "${width.to_str()}/${aspect.to_str()}R${rim.to_str()}"

scenario_text : U64, U64 -> Str
scenario_text = |level, stage| {
    sc = scenario_for(level, stage)
    label_a = tyre_label(sc.aw, sc.aa, sc.ar)
    label_b = tyre_label(sc.bw, sc.ba, sc.br)
    match sc.kind {
        "sidewall" => "Round ${stage.to_str()}: which tyre has the taller sidewall, a) ${label_a} or b) ${label_b}?"
        "speedo" => "Round ${stage.to_str()}: current ${label_a}, new ${label_b}, indicated ${sc.speed.to_str()} km/h. Is actual speed a) higher or b) lower?"
        _ => "Round ${stage.to_str()}: which tyre is taller overall, a) ${label_a} or b) ${label_b}?"
    }
}

verdict_text : Scenario -> Str
verdict_text = |sc| {
    label_a = tyre_label(sc.aw, sc.aa, sc.ar)
    label_b = tyre_label(sc.bw, sc.ba, sc.br)
    winner = if correct_pick(sc) == "a" { "A" } else { "B" }
    match sc.kind {
        "sidewall" => "${winner} wins: ${label_a} sidewall ${decimal1(a_value(sc))} mm vs ${label_b} sidewall ${decimal1(b_value(sc))} mm."
        "speedo" => "${if correct_pick(sc) == "a" { "Higher" } else { "Lower" }} wins: actual speed ${decimal1(a_value(sc))} km/h vs ${sc.speed.to_str()} indicated (new diameter ${decimal1(diameter(scenario_words(sc), 4))} mm vs current ${decimal1(diameter(scenario_words(sc), 1))} mm)."
        _ => "${winner} wins: ${label_a} is ${decimal1(a_value(sc))} mm tall vs ${label_b} at ${decimal1(b_value(sc))} mm."
    }
}

range_text : U64 -> Str
range_text = |tenths| "${(tenths / 100 * 10).to_str()}-${(tenths / 100 * 10 + 10).to_str()}"

hint_text : Scenario -> Str
hint_text = |sc| match sc.kind {
    "sidewall" => "sidewall = width x aspect / 100 mm; A is ${range_text(a_value(sc))} mm, B is ${range_text(b_value(sc))} mm."
    "speedo" => "actual = indicated x new diameter / current diameter; actual is about ${(a_value(sc) / 50 * 5).to_str()}-${(a_value(sc) / 50 * 5 + 5).to_str()} km/h vs ${sc.speed.to_str()} indicated."
    _ => "diameter = rim x 25.4 + 2 x width x aspect / 100 mm; A is ${range_text(a_value(sc))} mm, B is ${range_text(b_value(sc))} mm."
}

points_for : U64, U64 -> U64
points_for = |level, stage| 100 + (stage - 1) * 50 + (level - 1) * 50

grade_for : U64 -> Str
grade_for = |wins| if wins >= 8 {
    "S"
} else if wins == 7 {
    "A"
} else if wins == 6 {
    "B"
} else if wins == 5 {
    "C"
} else if wins >= 3 {
    "D"
} else {
    "F"
}

## A WIN needs at least five of the eight rounds and a life to spare;
## anything else (out of lives, too few wins, or banking early short of
## five wins) is GAME OVER. Banking never forfeits the points, only the
## verdict.
verdict_word : Challenge -> Str
verdict_word = |c| if c.lives > 0 and c.wins >= 5 { "WIN" } else { "GAME OVER" }

challenge_message : Challenge -> Str
challenge_message = |c| {
    if c.done {
        "${verdict_word(c)}! Score ${c.score.to_str()}, wins ${c.wins.to_str()}/8, grade ${grade_for(c.wins)}, bank ${c.bank.to_str()}. Type next for level ${(c.level + 1).to_str()} (harder) or challenge to replay."
    } else if c.answered {
        "Round ${c.stage.to_str()} answered. Type next for round ${(c.stage + 1).to_str()}."
    } else {
        "${scenario_text(c.level, c.stage)} Answer a or b (worth ${points_for(c.level, c.stage).to_str()} pts)."
    }
}

challenge_lines : Model -> List(Str)
challenge_lines = |model| {
    c = model.challenge
    if c.stage == 0 {
        ["Goal: challenge = 8 rounds, pick the taller tyre (a or b), bank your score!", "[Challenge] [Help] [Reset]"]
    } else if c.done {
        buttons = if c.banked { "[Next] [Challenge] [Help] [Reset]" } else { "[Next] [Challenge] [Bank] [Help] [Reset]" }
        ["${verdict_word(c)}: score ${c.score.to_str()} wins ${c.wins.to_str()}/8 grade ${grade_for(c.wins)} bank ${c.bank.to_str()} - next = harder level ${(c.level + 1).to_str()}", buttons]
    } else {
        danger = if c.lives == 1 { " DANGER: last life!" } else { "" }
        buttons = if c.answered { "[Next] [Undo] [Bank] [Help]" } else { "[Answer A] [Answer B] [Hint] [Bank] [Help]" }
        [
            "Goal: level ${c.level.to_str()} round ${c.stage.to_str()}/8 score ${c.score.to_str()} streak ${c.streak.to_str()} lives ${c.lives.to_str()} bank ${c.bank.to_str()} - answer a or b!${danger}",
            scenario_text(c.level, c.stage),
            buttons,
        ]
    }
}

fresh_challenge : U64, U64 -> Challenge
fresh_challenge = |level, bank| { level, stage: 1, score: 0, streak: 0, wins: 0, lives: 3, answered: Bool.False, hinted: Bool.False, done: Bool.False, bank, best: 0, hints: 0, banked: Bool.False, can_undo: Bool.False, undo_score: 0, undo_streak: 0, undo_wins: 0, undo_lives: 3, undo_hinted: Bool.False }

## Snapshot the round before an answer/hint so undo can revert it once.
arm_undo : Challenge -> Challenge
arm_undo = |c| { ..c, can_undo: Bool.True, undo_score: c.score, undo_streak: c.streak, undo_wins: c.wins, undo_lives: c.lives, undo_hinted: c.hinted }

start_challenge : Model, List(Str) -> Model
start_challenge = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use challenge with no arguments (got: ${Str.join_with(List.drop_first(words, 1), " ")})." }
    } else {
        fresh = fresh_challenge(1, model.challenge.bank)
        warning = if model.challenge.stage > 0 and !model.challenge.done {
            "Warning: restarting loses your score of ${model.challenge.score.to_str()}. "
        } else {
            ""
        }
        { ..model, ok: Bool.True, extra_lines: [], challenge: fresh, message: "${warning}${challenge_message(fresh)}" }
    }
}

next_round : Model, List(Str) -> Model
next_round = |model, words| {
    c = model.challenge
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use next with no arguments." }
    } else if c.stage == 0 {
        start_challenge(model, words)
    } else if c.done {
        payout = if c.banked { 0 } else { c.score + c.lives * 25 }
        fresh = fresh_challenge(c.level + 1, c.bank + payout)
        banked_note = if c.banked { "Bank ${fresh.bank.to_str()} carried over. " } else { "Banked ${payout.to_str()} pts (score ${c.score.to_str()} + ${c.lives.to_str()} lives x 25); bank total ${fresh.bank.to_str()}. " }
        { ..model, ok: Bool.True, extra_lines: [], challenge: fresh, message: "${banked_note}Level ${fresh.level.to_str()} - harder: tighter margins, bigger points. ${challenge_message(fresh)}" }
    } else if !c.answered {
        { ..model, ok: Bool.False, extra_lines: [], message: "DANGER: answer round ${c.stage.to_str()} first (a or b) - skipping is not allowed!" }
    } else {
        advanced = { ..c, stage: c.stage + 1, answered: Bool.False, hinted: Bool.False, can_undo: Bool.False }
        { ..model, ok: Bool.True, extra_lines: [], challenge: advanced, message: "Margins shrink, stakes rise. ${challenge_message(advanced)}" }
    }
}

use_hint : Model, List(Str) -> Model
use_hint = |model, words| {
    c = model.challenge
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use hint with no arguments." }
    } else if c.stage == 0 or c.done {
        { ..model, ok: Bool.False, extra_lines: [], message: "No round in play. Type challenge to start." }
    } else if c.answered {
        { ..model, ok: Bool.False, extra_lines: [], message: "Round ${c.stage.to_str()} is already answered. Type next." }
    } else if c.hinted {
        { ..model, ok: Bool.True, extra_lines: [], message: "Hint (already paid): ${hint_text(scenario_for(c.level, c.stage))}" }
    } else {
        cost = if c.score >= 30 { 30 } else { c.score }
        charged = { ..arm_undo(c), hinted: Bool.True, hints: c.hints + 1, streak: 0, score: c.score - cost }
        { ..model, ok: Bool.True, extra_lines: [], challenge: charged, message: "Hint (-${cost.to_str()} pts, streak reset): ${hint_text(scenario_for(c.level, c.stage))} Score ${charged.score.to_str()}." }
    }
}

## `answer` takes exactly one argument; extra words are named, never
## silently ignored. Uppercase picks are accepted.
answer_command : Model, List(Str) -> Model
answer_command = |model, words| {
    if List.len(words) != 2 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use answer a or answer b (got: ${Str.join_with(List.drop_first(words, 1), " ")})." }
    } else if Commands.arg(words, 1) == "A" {
        answer_round(model, "a")
    } else if Commands.arg(words, 1) == "B" {
        answer_round(model, "b")
    } else {
        answer_round(model, Commands.arg(words, 1))
    }
}

## Bank cashes out now: score + 25 pts per remaining life moves to the
## bank (kept across levels), the run ends, and the verdict/grade are
## settled on wins so far. Banking an already-finished run just moves
## the money; banking twice is named feedback, not a silent no-op.
bank_round : Model, List(Str) -> Model
bank_round = |model, words| {
    c = model.challenge
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use bank with no arguments." }
    } else if c.stage == 0 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Nothing to bank. Type challenge to start." }
    } else if c.banked {
        { ..model, ok: Bool.False, extra_lines: [], message: "Already banked: bank total ${c.bank.to_str()} pts. Type next for level ${(c.level + 1).to_str()} or challenge to replay." }
    } else {
        payout = c.score + c.lives * 25
        banked = { ..c, bank: c.bank + payout, banked: Bool.True, done: Bool.True, can_undo: Bool.False }
        { ..model, ok: Bool.True, extra_lines: [], challenge: banked, message: "Banked ${payout.to_str()} pts (score ${c.score.to_str()} + ${c.lives.to_str()} lives x 25). Bank total ${banked.bank.to_str()}. ${verdict_word(banked)}, grade ${grade_for(banked.wins)} (wins ${banked.wins.to_str()}/8). Type next for harder level ${(c.level + 1).to_str()}, or challenge to replay." }
    }
}

## Undo/takeback reverts the last answer or hint in the current round
## (score, streak, wins, lives, hint flag), once. It never crosses a
## round boundary (next clears it) and never un-banks.
undo_round : Model, List(Str) -> Model
undo_round = |model, words| {
    c = model.challenge
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, extra_lines: [], message: "Use undo with no arguments." }
    } else if c.stage == 0 or !c.can_undo or c.banked {
        { ..model, ok: Bool.False, extra_lines: [], message: "Nothing to take back in this round. Answer, hint, bank or next." }
    } else {
        reverted = { ..c, score: c.undo_score, streak: c.undo_streak, wins: c.undo_wins, lives: c.undo_lives, hinted: c.undo_hinted, answered: Bool.False, done: Bool.False, can_undo: Bool.False }
        danger = if reverted.lives == 1 { " DANGER: last life!" } else { "" }
        { ..model, ok: Bool.True, extra_lines: [], challenge: reverted, message: "Taken back. Score ${reverted.score.to_str()}, streak ${reverted.streak.to_str()}, lives ${reverted.lives.to_str()}.${danger} ${challenge_message(reverted)}" }
    }
}

answer_round : Model, Str -> Model
answer_round = |model, pick| {
    c = model.challenge
    if pick != "a" and pick != "b" {
        { ..model, ok: Bool.False, extra_lines: [], message: "Invalid answer: ${pick}. Answer a or answer b." }
    } else if c.stage == 0 or c.done {
        { ..model, ok: Bool.False, extra_lines: [], message: "No round in play. Type challenge to start." }
    } else if c.answered {
        { ..model, ok: Bool.False, extra_lines: [], message: "Round ${c.stage.to_str()} is already answered. Type next, undo or bank." }
    } else if pick == correct_pick(scenario_for(c.level, c.stage)) {
        bonus = c.streak * 25
        gained = points_for(c.level, c.stage) + bonus
        streak = c.streak + 1
        won = { ..arm_undo(c), score: c.score + gained, streak, best: if streak > c.best { streak } else { c.best }, wins: c.wins + 1, answered: Bool.True, done: c.stage == 8 }
        tail = if won.done {
            "${verdict_word(won)}, grade ${grade_for(won.wins)}! Type next to bank and play harder level ${(c.level + 1).to_str()}, bank to cash out here, or challenge to replay."
        } else {
            "Type next for round ${(c.stage + 1).to_str()}, undo to take it back, or bank to cash out."
        }
        { ..model, ok: Bool.True, extra_lines: [], challenge: won, message: "Correct! ${verdict_text(scenario_for(c.level, c.stage))} +${gained.to_str()} pts (streak bonus ${bonus.to_str()}). Score ${won.score.to_str()}. ${tail}" }
    } else {
        lives = if c.lives >= 1 { c.lives - 1 } else { 0 }
        lost = { ..arm_undo(c), score: if c.score >= 50 { c.score - 50 } else { 0 }, streak: 0, lives, answered: Bool.True, done: lives == 0 or c.stage == 8 }
        tail = if lives == 0 {
            "GAME OVER, grade ${grade_for(lost.wins)}. Type next to bank and play harder level ${(c.level + 1).to_str()}, bank to cash out here, undo to take it back, or challenge to retry."
        } else if lost.done {
            "${verdict_word(lost)}, grade ${grade_for(lost.wins)}. Type next to bank and play harder level ${(c.level + 1).to_str()}, bank to cash out here, or challenge to replay."
        } else if lives == 1 {
            "DANGER: one life left! Type next for round ${(c.stage + 1).to_str()}, undo to take it back, or bank to cash out."
        } else {
            "Lives left ${lives.to_str()}. Type next for round ${(c.stage + 1).to_str()}, undo to take it back, or bank to cash out."
        }
        { ..model, ok: Bool.False, extra_lines: [], challenge: lost, message: "Wrong! ${verdict_text(scenario_for(c.level, c.stage))} -50 pts. Score ${lost.score.to_str()}. ${tail}" }
    }
}

## Oracles: by hand — 225/65R17 has a 146.2 mm sidewall (225 * 65 / 100,
## truncated to tenths) and a 431.8 + 292.4 = 724.2 mm diameter;
## 235/60R17 has a 141.0 mm sidewall and a 713.8 mm diameter, 10.4 mm
## smaller, so at 100 km/h indicated the actual speed is
## 100 * 713.8 / 724.2 = 98.5 km/h and the change is -1.4 percent.
expect lines(example(init(0))) == ["Current diameter: 724.2 mm (sidewall 146.2 mm, circumference 2275.1 mm)", "New diameter: 713.8 mm (sidewall 141.0 mm, circumference 2242.4 mm)", "Diameter change: -10.4 mm (-1.4%)", "At 100 km/h indicated, actual speed is 98.5 km/h."]
expect !update(init(0), 1, "compare 225 65 17 235 60 17 0").ok
expect !update(init(0), 1, "compare 99 65 17 235 60 17 100").ok
expect !update(init(0), 1, "compare 225 19 17 235 60 17 100").ok
expect !update(init(0), 1, "compare 225 65 9 235 60 17 100").ok
expect !update(init(0), 1, "compare 225 65 17 235 60 17 301").ok
expect !update(init(0), 1, "compare 225 65 17").ok
expect snapshot(restore("compare 0225 65 17 235 60 17 100")) == "compare 225 65 17 235 60 17 100"
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore("garbage input") == init(0)
expect restore("") == init(0)
expect snapshot(update(example(init(0)), 1, "reset")) == ""
expect Str.contains(records(example(init(0))), "713.8 mm")
expect Str.contains(view(example(init(0))), "Tyre Size Comparator")
expect Str.contains(stdio_view(example(init(0))), "713.8 mm")

## Workspace oracle: built-in featured samples and custom presets save/load/list/del.
expect {
    s0 = update(init(0), 1, "samples")
    s1 = update(s0, 1, "sample sedan")
    m1 = update(s1, 1, "preset save sedan")
    m2 = update(m1, 1, "example")
    m3 = update(m2, 1, "presets")
    m4 = update(m3, 1, "preset load sedan")
    m5 = update(m4, 1, "preset del sedan")
    m6 = update(m5, 1, "presets")
    List.len(lines(s0)) == 4
        and s1.ok and snapshot(s1) == "compare 205 55 16 225 45 17 100"
        and !update(s1, 1, "sample unknown").ok
        and m1.ok and m4.ok and snapshot(m4) == "compare 205 55 16 225 45 17 100"
        and List.any(lines(m3), |l| Str.contains(l, "sedan:"))
        and m5.ok and lines(m6) == ["No saved presets."]
        and !update(m5, 1, "preset load sedan").ok
}

## Workspace oracle: history newest-first, clear, pin by seq, and bare compare deltas.
expect {
    m1 = update(init(0), 1, "compare 205 55 16 225 45 17 100")
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "example")
    m4 = update(m3, 1, "pin b 2")
    h = update(m4, 1, "history")
    cmp = update(m4, 1, "compare")
    cleared = update(m4, 1, "history clear")
    pin_gone = update(cleared, 1, "pin a 1")
    unpinned = update(cleared, 1, "pin clear")
    List.len(lines(h)) == 2
        and Str.contains(Commands.arg(lines(h), 0), "#2 compare 225 65 17 235 60 17 100")
        and Str.contains(Commands.arg(lines(h), 1), "#1 compare 205 55 16 225 45 17 100")
        and Workspace.has_comparison(m4.workspace)
        and List.any(lines(cmp), |l| Str.contains(l, "Delta (B - A): New dia +"))
        and cleared.ok and !pin_gone.ok
        and unpinned.ok and !Workspace.has_comparison(unpinned.workspace)
}

## Workspace oracle: undo/redo restores active calculation and handles empty stacks.
expect {
    m1 = update(init(0), 1, "compare 205 55 16 225 45 17 100")
    m2 = update(m1, 1, "example")
    u1 = update(m2, 1, "undo")
    u2 = update(u1, 1, "undo")
    r1 = update(u2, 1, "redo")
    r2 = update(r1, 1, "redo")
    u1.ok and snapshot(u1) == "compare 205 55 16 225 45 17 100"
        and u2.ok and snapshot(u2) == "" and lines(u2) == []
        and !update(u2, 1, "undo").ok
        and r1.ok and snapshot(r1) == "compare 205 55 16 225 45 17 100"
        and r2.ok and snapshot(r2) == "compare 225 65 17 235 60 17 100"
        and !update(r2, 1, "redo").ok
}

## Workspace oracle: CSV, Markdown, JSON, and ID-graph exports.
expect {
    m1 = update(example(init(0)), 1, "preset save daily")
    csv = update(m1, 1, "export csv")
    md = update(m1, 1, "export md")
    js = update(m1, 1, "export json")
    gr = update(m1, 1, "export graph")
    csv.ok and Str.contains(Str.join_with(lines(csv), "\n"), "kind,seq,name_or_label,input,summary")
        and md.ok and Str.contains(Str.join_with(lines(md), "\n"), "# Workspace")
        and js.ok and Str.contains(Str.join_with(lines(js), "\n"), "id.utility-workspace/v1")
        and gr.ok and Str.contains(Str.join_with(lines(gr), "\n"), "id.utility/v1:tyre-size-compare:preset:daily")
}

## ASCII view oracle: escape-free printable ASCII wrapped to <= 78 columns across views.
expect {
    m1 = update(example(init(0)), 1, "preset save daily")
    m_err = update(m1, 1, "compare 99 65 17 235 60 17 100")
    m_js = update(m1, 1, "export json")
    m_gr = update(m1, 1, "export graph")
    is_clean_ascii_78(stdio_view(init(0)))
        and is_clean_ascii_78(stdio_view(m1))
        and is_clean_ascii_78(stdio_view(m_err))
        and is_clean_ascii_78(stdio_view(m_js))
        and is_clean_ascii_78(stdio_view(m_gr))
        and sanitize_ascii("ok\u(001b)[31m!\t€") == "ok! ?"
}

## Challenge oracles: exact picks by hand from the diameter/sidewall
## formulas (tenths of mm). Level 1: 713.8<724.2 b; sidewall 112.7>101.2 a;
## 631.8<659.6 b; actual 101.4>100 a; 802.2<802.8 b; 668.6>668.2 a;
## sidewall 82.0<82.2 b; 682.0<682.2 b.
## Level 2: 677.6<682.2 b; sidewall 105.7>102.0 a; 652.4<653.8 b;
## actual 101.9>100 a; 750.2>748.6 a; 661.0<662.6 b; 650.6>650.4 a;
## actual 100.6>100 a.
## Level 3: 666.8<679.2 b; sidewall 82.0<82.2 b; 677.6<682.2 b;
## actual 101.9>100 a; 659.6>652.4 a; sidewall 89.2<96.7 b;
## 672.2<672.4 b; actual 99.9<100 b. No round is a tie.
expect {
    picks1 = Str.join_with(List.map([1, 2, 3, 4, 5, 6, 7, 8], |stage| correct_pick(scenario_for(1, stage))), "")
    picks2 = Str.join_with(List.map([1, 2, 3, 4, 5, 6, 7, 8], |stage| correct_pick(scenario_for(2, stage))), "")
    picks3 = Str.join_with(List.map([1, 2, 3, 4, 5, 6, 7, 8], |stage| correct_pick(scenario_for(3, stage))), "")
    no_ties = List.all([1, 2, 3], |level| List.all([1, 2, 3, 4, 5, 6, 7, 8], |stage| a_value(scenario_for(level, stage)) != b_value(scenario_for(level, stage))))
    picks1 == "babababb" and picks2 == "babaabaa" and picks3 == "bbbaabbb" and no_ties
}
expect {
    m = update(init(0), 1, "challenge")
    m.ok and m.challenge.level == 1 and m.challenge.stage == 1 and m.challenge.lives == 3 and
        Str.contains(m.message, "Round 1: which tyre is taller overall, a) 235/60R17 or b) 225/65R17?") and
        Str.contains(view(m), "Goal: level 1 round 1/8") and
        Str.contains(view(m), "[Answer A] [Answer B] [Hint] [Bank] [Help]") and
        Str.contains(view(init(0)), "Goal: challenge = 8 rounds") and
        Str.contains(view(init(0)), "[Challenge] [Help] [Reset]") and
        is_clean_ascii_78(stdio_view(m))
}
## Win path: bare b, then a b a b a b b. Points 100+150+...+450 = 2200
## plus streak bonuses 0+25+...+175 = 700, total 2900. Next banks
## 2900 + 3 lives x 25 = 2975 and starts harder level 2 (round 1 worth
## 150); challenge replays level 1 keeping the bank.
expect {
    r1 = update(update(init(0), 1, "challenge"), 1, "b")
    r2 = update(update(r1, 1, "next"), 1, "answer a")
    r3 = update(update(r2, 1, "next"), 1, "answer b")
    r4 = update(update(r3, 1, "next"), 1, "answer a")
    r5 = update(update(r4, 1, "next"), 1, "answer b")
    r6 = update(update(r5, 1, "next"), 1, "answer a")
    r7 = update(update(r6, 1, "next"), 1, "answer b")
    r8 = update(update(r7, 1, "next"), 1, "answer b")
    harder = update(r8, 1, "next")
    h1 = update(harder, 1, "answer b")
    replay = update(h1, 1, "challenge")
    r1.ok and r1.challenge.score == 100 and Str.contains(r1.message, "Correct! B wins: 235/60R17 is 713.8 mm tall vs 225/65R17 at 724.2 mm.") and
        !r6.challenge.done and r8.challenge.done and r8.challenge.wins == 8 and r8.challenge.score == 2900 and r8.challenge.best == 8 and
        Str.contains(r8.message, "WIN, grade S!") and
        Str.contains(view(r8), "WIN: score 2900 wins 8/8 grade S") and
        Str.contains(view(r8), "[Next] [Challenge] [Bank] [Help] [Reset]") and
        harder.challenge.level == 2 and harder.challenge.stage == 1 and harder.challenge.score == 0 and harder.challenge.bank == 2975 and
        Str.contains(harder.message, "Banked 2975 pts") and Str.contains(harder.message, "Level 2 - harder") and
        h1.ok and h1.challenge.score == 150 and
        replay.challenge.level == 1 and replay.challenge.stage == 1 and replay.challenge.bank == 2975
}
## Lose path: three wrong answers burn all lives, DANGER on the last one.
expect {
    r1 = update(update(init(0), 1, "challenge"), 1, "answer a")
    r2 = update(update(r1, 1, "next"), 1, "answer b")
    r3 = update(update(r2, 1, "next"), 1, "answer a")
    harder = update(r3, 1, "next")
    !r1.ok and r1.challenge.lives == 2 and r1.challenge.score == 0 and Str.contains(r1.message, "Wrong!") and
        !r2.ok and r2.challenge.lives == 1 and Str.contains(r2.message, "DANGER: one life left!") and
        Str.contains(view(r2), "DANGER: last life!") and
        r3.challenge.done and r3.challenge.lives == 0 and r3.challenge.wins == 0 and
        Str.contains(r3.message, "GAME OVER, grade F.") and
        harder.challenge.level == 2 and harder.challenge.stage == 1 and harder.challenge.lives == 3
}
expect {
    m1 = update(update(init(0), 1, "challenge"), 1, "answer b")
    m2 = update(m1, 1, "next")
    h1 = update(m2, 1, "hint")
    h2 = update(h1, 1, "hint")
    h1.ok and h1.challenge.score == 70 and h1.challenge.hinted and h1.challenge.streak == 0 and h1.challenge.hints == 1 and
        Str.contains(h1.message, "Hint (-30 pts, streak reset): sidewall = width x aspect / 100 mm; A is 110-120 mm, B is 100-110 mm.") and
        h2.challenge.score == 70 and Str.contains(h2.message, "already paid")
}
expect {
    m1 = update(init(0), 1, "challenge")
    blocked = update(m1, 1, "next")
    m2 = update(m1, 1, "answer b")
    again = update(m2, 1, "answer b")
    m3 = update(m2, 1, "next")
    !blocked.ok and blocked.challenge.stage == 1 and Str.contains(blocked.message, "DANGER: answer round 1 first") and
        !again.ok and Str.contains(again.message, "already answered") and
        m3.challenge.stage == 2 and Str.contains(m3.message, "Round 2: which tyre has the taller sidewall")
}
## Snapshot round trip mid-challenge (including a wrong answer's ok flag),
## and legacy snapshots restoring exactly with no challenge.
expect {
    m1 = update(update(init(0), 1, "challenge"), 1, "answer b")
    m2 = update(m1, 1, "next")
    wrong = update(update(init(0), 1, "challenge"), 1, "answer a")
    Str.starts_with(snapshot(m2), "ts3\n") and restore(snapshot(m2)) == m2 and
        restore(snapshot(wrong)) == wrong and !wrong.ok
}
expect snapshot(init(0)) == "" and
    snapshot(example(init(0))) == "compare 225 65 17 235 60 17 100" and
    restore("compare 225 65 17 235 60 17 100").challenge == no_challenge and
    restore("").challenge == no_challenge and
    !Str.contains(records(example(init(0))), "[Challenge]")
## Calculator still works during and after a challenge, and workspace
## preset load / undo carry the challenge through their reconstructions.
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "example")
    m3 = update(m2, 1, "answer b")
    m1.challenge.stage == 1 and m2.ok and m2.challenge.stage == 1 and
        Str.contains(Str.join_with(lines(m2), "\n"), "713.8 mm") and
        m3.ok and m3.challenge.score == 100 and m3.challenge.answered
}
expect {
    m1 = update(example(init(0)), 1, "preset save daily")
    m2 = update(m1, 1, "challenge")
    m3 = update(m2, 1, "preset load daily")
    u1 = update(init(0), 1, "compare 205 55 16 225 45 17 100")
    u2 = update(u1, 1, "example")
    u3 = update(u2, 1, "challenge")
    u4 = update(u3, 1, "undo")
    m3.ok and m3.challenge.stage == 1 and lines(m3) == lines(m1) and
        u4.ok and u4.challenge.stage == 1 and
        Str.contains(Str.join_with(lines(u4), "\n"), "631.8 mm")
}

## Bank path: cash out after one win (100 + 3 lives x 25 = 175), double
## bank is named feedback, next carries the bank into harder level 2.
expect {
    m1 = update(update(init(0), 1, "challenge"), 1, "answer b")
    banked = update(m1, 1, "bank")
    again = update(banked, 1, "bank")
    harder = update(banked, 1, "next")
    idle = update(init(0), 1, "bank")
    banked.ok and banked.challenge.done and banked.challenge.banked and banked.challenge.bank == 175 and
        Str.contains(banked.message, "Banked 175 pts (score 100 + 3 lives x 25). Bank total 175. GAME OVER, grade F") and
        !again.ok and Str.contains(again.message, "Already banked") and
        harder.challenge.level == 2 and harder.challenge.bank == 175 and harder.challenge.score == 0 and
        Str.contains(harder.message, "Bank 175 carried over.") and
        !idle.ok and Str.contains(idle.message, "Nothing to bank")
}
## Undo/takeback: revert a wrong answer (life restored) and a hint,
## once only; a hint at 0 pts honestly charges 0 and resets the streak.
expect {
    m1 = update(update(init(0), 1, "challenge"), 1, "answer a")
    undone = update(m1, 1, "undo")
    again = update(undone, 1, "takeback")
    hinted = update(undone, 1, "hint")
    unhinted = update(hinted, 1, "takeback")
    m1.challenge.lives == 2 and undone.ok and undone.challenge.lives == 3 and
        !undone.challenge.answered and Str.contains(undone.message, "Taken back.") and
        !again.ok and Str.contains(again.message, "Nothing to take back") and
        hinted.ok and hinted.challenge.hinted and Str.contains(hinted.message, "Hint (-0 pts, streak reset):") and
        unhinted.ok and !unhinted.challenge.hinted and unhinted.challenge.hints == 1
}
## Aliases and named invalid input: play/go, uppercase picks, extra
## answer words, invalid pick, bare pick with no game, unknown command,
## and out-of-range compare fields all name the problem.
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "answer B")
    m3 = update(m2, 1, "go")
    extra = update(m1, 1, "answer a junk")
    bad_pick = update(m1, 1, "answer c")
    idle_pick = update(init(0), 1, "a")
    unknown = update(init(0), 1, "frobnicate")
    bad_width = update(init(0), 1, "compare 99 65 17 235 60 17 100")
    bad_speed = update(init(0), 1, "compare 225 65 17 235 60 17 301")
    m1.challenge.stage == 1 and m2.ok and m2.challenge.score == 100 and
        Str.contains(view(m2), "[Next] [Undo] [Bank] [Help]") and
        m3.challenge.stage == 2 and
        !extra.ok and Str.contains(extra.message, "Use answer a or answer b (got: a junk).") and extra.challenge.stage == 1 and !extra.challenge.answered and
        !bad_pick.ok and Str.contains(bad_pick.message, "Invalid answer: c.") and
        !idle_pick.ok and Str.contains(idle_pick.message, "No round in play.") and
        !unknown.ok and Str.contains(unknown.message, "Unknown command: frobnicate.") and
        !bad_width.ok and Str.contains(bad_width.message, "Current width 99 is out of range") and
        !bad_speed.ok and Str.contains(bad_speed.message, "Speed 301 is out of range")
}
## A ts2 snapshot from the six-round game still restores, with the new
## bank/best/hints/undo fields defaulted.
expect {
    old = restore("ts2\nch 1 2 100 1 1 3 0 0 0 1\nmsg\tRound 2\n")
    old.challenge.stage == 2 and old.challenge.score == 100 and old.challenge.bank == 0 and
        old.challenge.best == 1 and old.challenge.hints == 0 and !old.challenge.can_undo and
        old.message == "Round 2"
}
