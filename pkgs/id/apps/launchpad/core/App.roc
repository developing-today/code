import primitives.Primitives
import lib.Ui
import lib.Line
import lib.RocJson
import util.Workspace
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

## Titles are presentation only. Two publishers may use the same title.
Entry : { key : Str, name : Str, slot : U64 }
ViewMode : [Catalog, Lines(List(Str))]

## Keep only accepted moves, never guess text. The six rounds, six hints
## and three lives bound the trail. Restart replaces it.
Challenge : {
    active : Bool,
    moves : Str,
    seed : U64,
    round : U64,
    score : U64,
    lives : U64,
    streak : U64,
    hints : U64,
    hints_total : U64,
    debt : U64,
    wrong : U64,
    restarts : U64,
    solved : Bool,
    won : Bool,
    over : Bool,
}
ChallengeEntry : { key : Str, name : Str, slug : Str, clue : Str, mask : Str }

Model : {
    rows : List(Entry),
    cursor : U64,
    pending : Str,
    launching : Bool,
    workspace : Workspace.State,
    workspace_view : ViewMode,
    message : Str,
    ok : Bool,
    challenge : Challenge,
}

app_id = "launchpad"
title = "ID Launchpad"
history_cap = 32
max_ascii_cols = 78
button_row = "[Challenge] [Hint] [Next] [Help]"
challenge_help = "Challenge: challenge [seed] (play), answer|guess <id or title>, hint, next, restart, quit. Commands and answers are case-insensitive; catalog is locked mid-challenge."
challenge_default_seed = 7
challenge_total_rounds = 6
challenge_start_lives = 3
ws_help = "Workspace: catalog, preset save|load|del <name>, preset defaults, presets, history [clear], pin a|b [seq], pin clear, compare, undo, redo, export csv|md|json|graph."

init : U64 -> Model
init = |_seed| restore("")

## A space cannot occur in a legacy catalog preference. A challenge save
## never supplies catalog rows, a launch intent or an authoritative score.
restore : Str -> Model
restore = |key| {
    safe_pending = if is_valid_restore_key(key) { key } else { "" }
    base = {
        rows: [],
        cursor: 0,
        pending: safe_pending,
        launching: Bool.False,
        workspace: Workspace.initial(history_cap),
        workspace_view: Catalog,
        message: "",
        ok: Bool.True,
        challenge: challenge_idle,
    }
    if Str.count_utf8_bytes(key) <= 256 and Str.starts_with(key, "LP1 ") {
        restore_challenge(base, key)
    } else {
        base
    }
}

restore_challenge : Model, Str -> Model
restore_challenge = |base, text| {
    fields = Str.split_on(text, " ")
    match (U64.from_str(arg(fields, 1)), U64.from_str(arg(fields, 2))) {
        (Ok(seed), Ok(restarts)) if List.len(fields) <= 24 => {
            prior = if restarts == 0 {
                base
            } else {
                { ..base, challenge: { ..challenge_idle, round: 1, seed, restarts: restarts - 1 } }
            }
            first = if arg(fields, 3) == "restart" {
                restart_challenge(prior)
            } else {
                start_challenge(prior, ["challenge", seed.to_str()])
            }
            restored = List.fold(List.drop_first(fields, 4), first, |m, move| match move {
                "hint" => hint_challenge(m)
                "miss" => answer_challenge(m, "-")
                "next" => next_challenge(m)
                _ => answer_challenge(m, move)
            })
            ## Reject unknown or illegal moves and non-canonical fields.
            if snapshot(restored) == text { restored } else { base }
        }
        _ => base
    }
}

is_valid_restore_key : Str -> Bool
is_valid_restore_key = |key| {
    len = Str.count_utf8_bytes(key)
    len > 0
    and len <= 4096
    and Line.sanitize(key) == key
    and !Str.contains(key, "\t")
    and !Str.contains(key, "\n")
    and !Str.contains(key, "\r")
    and !Str.contains(key, " ")
    and !Str.contains(key, "{")
    and !Str.contains(key, "}")
}

snapshot : Model -> Str
snapshot = |m| {
    c = m.challenge
    if c.active and List.is_empty(m.rows) {
        "LP1 ${c.seed.to_str()} ${c.restarts.to_str()} ${c.moves}"
    } else {
        selected_key(m)
    }
}

selected_key : Model -> Str
selected_key = |m| match List.get(m.rows, m.cursor) {
    Ok(row) => row.key
    Err(_) => ""
}

selected_entry : Model -> Try(Entry, [NoneSelected])
selected_entry = |m| match List.get(m.rows, m.cursor) {
    Ok(row) => Ok(row)
    Err(_) => Err(NoneSelected)
}

wants : Model -> Str
wants = |_m| OptionalCap.fallback_on_refused(Unavailable, "{}")

records : Model -> Str
records = |m| match RocJson.encode(RocJson.Object([
    { key: "app_id", value: RocJson.String(app_id) },
    { key: "selected", value: RocJson.String(selected_key(m)) },
    { key: "launch", value: RocJson.String(if m.launching { selected_key(m) } else { "" }) },
])) {
    Ok(text) => text
    Err(_) => "{}"
}

record_selection : Model, Str -> Model
record_selection = |m, label| match selected_entry(m) {
    Err(_) => m
    Ok(row) => {
        next_ws = Workspace.finish_calculation(m.workspace, label, { input: row.key, summary: row.name })
        { ..m, workspace: next_ws }
    }
}

move_to : Model, U64 -> Model
move_to = |m, slot| { ..m, cursor: slot, pending: "", workspace_view: Catalog, ok: Bool.True, message: "" }

move_and_record : Model, U64, Str -> Model
move_and_record = |m, slot, label| record_selection(move_to(m, slot), label)

add : Model, Str, Str -> Model
add = |m, key, name| {
    if key == "" or Line.sanitize(key) != key or List.any(m.rows, |r| r.key == key) {
        m
    } else {
        slot = List.len(m.rows)
        row = { key, name: Line.sanitize(name), slot }
        added = { ..m, rows: List.append(m.rows, row) }
        if m.pending == key {
            move_and_record(added, slot, "restore")
        } else if slot == 0 {
            record_selection(added, "add")
        } else {
            added
        }
    }
}

arg : List(Str), U64 -> Str
arg = |parts, index| List.get(parts, index) ?? ""

join_from : List(Str), U64 -> Str
join_from = |words, start| Str.join_with(List.drop_first(words, start), " ")

## ASCII-only lowercasing: commands, button labels typed verbatim, and
## answers are case-insensitive (the vim keys g/G stay distinct).
lower_ascii : Str -> Str
lower_ascii = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

## Lowercase the command word (and a workspace subcommand) while
## preserving argument case such as preset names.
dispatch_words : List(Str) -> List(Str)
dispatch_words = |words| {
    cmd = lower_ascii(arg(words, 0))
    rest = List.drop_first(words, 1)
    lower_sub = cmd == "preset" or cmd == "pin" or cmd == "history" or cmd == "export"
    rest2 = if lower_sub and List.len(rest) > 0 {
        List.prepend(List.drop_first(rest, 1), lower_ascii(arg(rest, 0)))
    } else {
        rest
    }
    if List.len(words) == 0 { [] } else { List.prepend(rest2, cmd) }
}

notice_line : Model -> Str
notice_line = |m|
    if Str.starts_with(m.message, "NOTICE:") {
        m.message
    } else if m.ok {
        "NOTICE: ${m.message}"
    } else {
        "NOTICE: Error: ${m.message}"
    }

update : Model, U64, Str -> Model
update = |old, _pid, raw| {
    m = { ..old, launching: Bool.False }
    count = List.len(m.rows)
    trimmed = Str.trim(raw)
    words = List.drop_if(Str.split_on(trimmed, " "), |w| w == "")
    dispatch = dispatch_words(words)
    cmd = arg(dispatch, 0)
    single = List.len(words) == 1
    locked = m.challenge.active
    locked_error = { ..m, ok: Bool.False, message: "Catalog locked during challenge. Use answer, hint, next, restart, or quit." }
    no_listings = { ..m, ok: Bool.False, message: "No listings yet. Type challenge to play, or help." }
    if Str.count_utf8_bytes(raw) > 4096 {
        { ..m, ok: Bool.False, message: "Event too long (max 4096 bytes)." }
    } else if Str.contains(raw, "\t") {
        parts = Str.split_on(raw, "\t")
        verb = lower_ascii(arg(parts, 0))
        if verb == "add" and List.len(parts) == 3 {
            ## Host catalog feed stays open mid-challenge; the view is
            ## masked by the challenge, so nothing leaks to the player.
            add(m, arg(parts, 1), arg(parts, 2))
        } else if verb == "select" and List.len(parts) == 2 {
            if locked {
                locked_error
            } else {
                match List.find_first(m.rows, |r| r.key == arg(parts, 1)) {
                    Ok(row) => move_and_record(m, row.slot, "select")
                    Err(_) => { ..m, ok: Bool.False, message: "No such listing: ${arg(parts, 1)}." }
                }
            }
        } else {
            { ..m, ok: Bool.False, message: "Use: add<TAB>id<TAB>title or select<TAB>id." }
        }
    } else if cmd == "clear" and single {
        if locked { locked_error } else { init(0) }
    } else if cmd == "help" and single {
        if locked {
            { ..m, workspace_view: Catalog, ok: Bool.True, message: challenge_help }
        } else {
            { ..m, workspace_view: Lines([ws_help, challenge_help]), ok: Bool.True, message: "Catalog: add<TAB>id<TAB>title, select<TAB>id, prev/next/home/end/launch/clear. Challenge: challenge [seed], answer <id or title>, hint, next, restart, quit." }
        }
    } else if (cmd == "catalog" or cmd == "back") and single {
        if locked {
            locked_error
        } else {
            { ..m, workspace_view: Catalog, ok: Bool.True, message: "" }
        }
    } else {
        match handle_challenge(m, dispatch) {
            Handled(challenged) => challenged
            NotChallenge =>
                if locked {
                    locked_error
                } else {
                    match handle_workspace(m, dispatch) {
                        Handled(next) => next
                        NotWorkspace =>
                            if single and (cmd == "next" or cmd == "j") {
                                if count == 0 { no_listings } else { move_and_record(m, (m.cursor + 1) % count, "next") }
                            } else if single and (cmd == "prev" or cmd == "previous" or cmd == "k") {
                                if count == 0 { no_listings } else { move_and_record(m, (m.cursor + count - 1) % count, "prev") }
                            } else if single and (cmd == "home" or trimmed == "g") {
                                if count == 0 { no_listings } else { move_and_record(m, 0, "home") }
                            } else if single and (cmd == "end" or trimmed == "G") {
                                if count == 0 { no_listings } else { move_and_record(m, count - 1, "end") }
                            } else if single and cmd == "launch" {
                                if count == 0 {
                                    no_listings
                                } else {
                                    record_selection({ ..m, launching: Bool.True, pending: "", workspace_view: Catalog, ok: Bool.True, message: "" }, "launch")
                                }
                            } else if cmd == "" {
                                { ..m, ok: Bool.False, message: "Type help for commands, or challenge to play." }
                            } else {
                                { ..m, ok: Bool.False, message: "Unknown command: ${cmd}. Type help." }
                            }
                    }
                }
        }
    }
}

handle_workspace : Model, List(Str) -> [Handled(Model), NotWorkspace]
handle_workspace = |model, words| match words {
    ["preset", "save", ..] => Handled(save_preset(model, join_from(words, 2)))
    ["preset", "load", ..] => Handled(load_preset(model, join_from(words, 2)))
    ["preset", "del", ..] => Handled(delete_preset(model, join_from(words, 2)))
    ["preset", "defaults"] => Handled(load_default_presets(model))
    ["preset", ..] => Handled({ ..model, ok: Bool.False, message: "Use: preset save|load|del <name> | preset defaults" })
    ["presets"] => Handled(show_presets(model))
    ["history"] => Handled(show_history(model))
    ["history", "clear"] => Handled({ ..model, workspace: Workspace.clear_history(model.workspace), workspace_view: Lines([]), ok: Bool.True, message: "Cleared history." })
    ["history", ..] => Handled({ ..model, ok: Bool.False, message: "Use: history | history clear" })
    ["pin", "a"] => Handled(pin_current(model, SlotA))
    ["pin", "b"] => Handled(pin_current(model, SlotB))
    ["pin", "a", seq_str] => Handled(pin_by_seq(model, SlotA, seq_str))
    ["pin", "b", seq_str] => Handled(pin_by_seq(model, SlotB, seq_str))
    ["pin", "clear"] => Handled({ ..model, workspace: Workspace.clear_slots(model.workspace), workspace_view: Lines([]), ok: Bool.True, message: "Cleared comparison slots." })
    ["pin", ..] => Handled({ ..model, ok: Bool.False, message: "Use: pin a|b [seq] | pin clear" })
    ["compare"] => Handled(show_compare(model))
    ["undo"] => Handled(do_undo(model))
    ["redo"] => Handled(do_redo(model))
    ["export", "csv"] => Handled(export_workspace(model, Csv))
    ["export", "md"] => Handled(export_workspace(model, Md))
    ["export", "json"] => Handled(export_workspace(model, Json))
    ["export", "graph"] => Handled(export_workspace(model, Graph))
    ["export", ..] => Handled({ ..model, ok: Bool.False, message: "Use: export csv | export md | export json | export graph" })
    _ => NotWorkspace
}

featured_presets : List({ name : Str, key : Str, label : Str })
featured_presets = [
    { name: "sketch", key: "id/sketch", label: "Sketch" },
    { name: "docs", key: "id/docs-viewer", label: "Docs Viewer" },
    { name: "notes", key: "id/atlas-notes", label: "Atlas Notes" },
]

load_default_presets : Model -> Model
load_default_presets = |model| {
    next_ws = List.fold(featured_presets, model.workspace, |ws, item| {
        match Workspace.save_preset(ws, item.name, item.key, item.label) {
            Ok(updated) => updated
            Err(_) => ws
        }
    })
    rows = List.map(Workspace.list_presets(next_ws), |p| "${p.name}: ${p.input} (${p.summary})")
    { ..model, workspace: next_ws, workspace_view: Lines(rows), ok: Bool.True, message: "Loaded ${List.len(featured_presets).to_str()} featured presets." }
}

apply_active_key : Model, Workspace.State, Str, Str -> Model
apply_active_key = |model, next_ws, key, msg| {
    if key == "" {
        { ..model, cursor: 0, pending: "", workspace: next_ws, workspace_view: Catalog, ok: Bool.True, message: msg }
    } else {
        match List.find_first(model.rows, |r| r.key == key) {
            Ok(row) => { ..model, cursor: row.slot, pending: "", workspace: next_ws, workspace_view: Catalog, ok: Bool.True, message: msg }
            Err(_) => { ..model, pending: key, workspace: next_ws, workspace_view: Catalog, ok: Bool.True, message: "${msg} (pending until added)" }
        }
    }
}

save_preset : Model, Str -> Model
save_preset = |model, raw_name| {
    name = Str.trim(raw_name)
    match selected_entry(model) {
        Err(_) => { ..model, ok: Bool.False, message: "Select a listing before saving a preset." }
        Ok(row) => match Workspace.save_preset(model.workspace, raw_name, row.key, row.name) {
            Err(EmptyPresetName) => { ..model, ok: Bool.False, message: "Enter a preset name. Try: preset save <name>" }
            Ok(next_ws) => { ..model, workspace: next_ws, workspace_view: Catalog, ok: Bool.True, message: "Saved preset \"${name}\"." }
        }
    }
}

load_preset : Model, Str -> Model
load_preset = |model, raw_name| {
    name = Str.trim(raw_name)
    if name == "" {
        { ..model, ok: Bool.False, message: "Enter a preset name. Try: preset load <name>" }
    } else {
        match Workspace.load_preset(model.workspace, raw_name) {
            Err(PresetNotFound) => { ..model, ok: Bool.False, message: "Preset not found: ${name}." }
            Ok(next_ws) => apply_active_key(model, next_ws, next_ws.active.input, "Loaded preset \"${name}\".")
        }
    }
}

delete_preset : Model, Str -> Model
delete_preset = |model, raw_name| {
    name = Str.trim(raw_name)
    if name == "" {
        { ..model, ok: Bool.False, message: "Enter a preset name. Try: preset del <name>" }
    } else {
        match Workspace.delete_preset(model.workspace, raw_name) {
            Err(PresetNotFound) => { ..model, ok: Bool.False, message: "Preset not found: ${name}." }
            Ok(next_ws) => { ..model, workspace: next_ws, ok: Bool.True, message: "Deleted preset \"${name}\"." }
        }
    }
}

show_presets : Model -> Model
show_presets = |model| {
    saved = Workspace.list_presets(model.workspace)
    if List.len(saved) == 0 {
        { ..model, workspace_view: Lines([]), ok: Bool.True, message: "No saved presets. Use: preset save <name> | preset defaults" }
    } else {
        rows = List.map(saved, |p| "${p.name}: ${p.input} (${p.summary})")
        { ..model, workspace_view: Lines(rows), ok: Bool.True, message: "${List.len(saved).to_str()} preset(s)." }
    }
}

show_history : Model -> Model
show_history = |model| {
    entries = Workspace.recent_entries(model.workspace)
    count = List.len(entries)
    if count == 0 {
        { ..model, workspace_view: Lines([]), ok: Bool.True, message: "History is empty." }
    } else {
        rows = List.map(entries, |e| "#${e.seq.to_str()} [${e.label}] ${e.input} (${e.summary})")
        { ..model, workspace_view: Lines(rows), ok: Bool.True, message: "${count.to_str()} history entry/entries (newest first)." }
    }
}

pin_current : Model, [SlotA, SlotB] -> Model
pin_current = |model, slot| {
    slot_label = match slot {
        SlotA => "A"
        SlotB => "B"
    }
    match selected_entry(model) {
        Err(_) => { ..model, ok: Bool.False, message: "Select a listing before pinning slot ${slot_label}." }
        Ok(row) => {
            entry = match List.first(Workspace.recent_entries(model.workspace)) {
                Ok(latest) if latest.input == row.key => latest
                _ => { seq: 0, label: "pin", input: row.key, summary: row.name }
            }
            next_ws = match slot {
                SlotA => Workspace.pin_slot_a(model.workspace, entry)
                SlotB => Workspace.pin_slot_b(model.workspace, entry)
            }
            { ..model, workspace: next_ws, ok: Bool.True, message: "Pinned slot ${slot_label}: ${row.key}." }
        }
    }
}

pin_by_seq : Model, [SlotA, SlotB], Str -> Model
pin_by_seq = |model, slot, seq_str| {
    slot_label = match slot {
        SlotA => "A"
        SlotB => "B"
    }
    match U64.from_str(seq_str) {
        Err(_) => { ..model, ok: Bool.False, message: "Enter a numeric history sequence, like pin a 1." }
        Ok(seq) => match Workspace.pin_recent(model.workspace, slot, seq) {
            Err(HistoryEntryNotFound) => { ..model, ok: Bool.False, message: "History entry #${seq.to_str()} not found." }
            Ok(next_ws) => { ..model, workspace: next_ws, ok: Bool.True, message: "Pinned history #${seq.to_str()} to slot ${slot_label}." }
        }
    }
}

visibility_tag : Model, Str -> Str
visibility_tag = |model, key|
    if List.any(model.rows, |r| r.key == key) { "visible" } else { "missing" }

show_compare : Model -> Model
show_compare = |model| match (model.workspace.slot_a, model.workspace.slot_b) {
    (Empty, Empty) => { ..model, workspace_view: Lines([]), ok: Bool.True, message: "Both comparison slots are empty. Use: pin a and pin b" }
    (Pinned(a), Empty) => {
        out = [
            "Slot A: ${a.input} (${a.summary}) [${visibility_tag(model, a.input)}]",
            "Slot B: (empty)",
        ]
        { ..model, workspace_view: Lines(out), ok: Bool.True, message: "Pin slot B with: pin b" }
    }
    (Empty, Pinned(b)) => {
        out = [
            "Slot A: (empty)",
            "Slot B: ${b.input} (${b.summary}) [${visibility_tag(model, b.input)}]",
        ]
        { ..model, workspace_view: Lines(out), ok: Bool.True, message: "Pin slot A with: pin a" }
    }
    (Pinned(a), Pinned(b)) => {
        relation = if a.input == b.input {
            "Same listing ID"
        } else if a.summary == b.summary {
            "Different IDs, same title"
        } else {
            "Different listings"
        }
        out = [
            "Slot A: ${a.input} (${a.summary}) [${visibility_tag(model, a.input)}]",
            "Slot B: ${b.input} (${b.summary}) [${visibility_tag(model, b.input)}]",
            "Status: ${relation}",
        ]
        { ..model, workspace_view: Lines(out), ok: Bool.True, message: "Comparing slot A and slot B." }
    }
}

do_undo : Model -> Model
do_undo = |model| match Workspace.undo(model.workspace) {
    Err(NothingToUndo) => { ..model, ok: Bool.False, message: "Nothing to undo." }
    Ok(next_ws) => {
        msg = if next_ws.active.input == "" { "Undid to empty selection." } else { "Undid to ${next_ws.active.input}." }
        apply_active_key(model, next_ws, next_ws.active.input, msg)
    }
}

do_redo : Model -> Model
do_redo = |model| match Workspace.redo(model.workspace) {
    Err(NothingToRedo) => { ..model, ok: Bool.False, message: "Nothing to redo." }
    Ok(next_ws) => {
        msg = if next_ws.active.input == "" { "Redid to empty selection." } else { "Redid to ${next_ws.active.input}." }
        apply_active_key(model, next_ws, next_ws.active.input, msg)
    }
}

export_workspace : Model, [Csv, Md, Json, Graph] -> Model
export_workspace = |model, format| match format {
    Csv => {
        text = Workspace.to_csv(model.workspace)
        { ..model, workspace_view: Lines(Str.split_on(text, "\n")), ok: Bool.True, message: "Exported workspace as CSV." }
    }
    Md => {
        text = Workspace.to_markdown(model.workspace)
        { ..model, workspace_view: Lines(Str.split_on(text, "\n")), ok: Bool.True, message: "Exported workspace as Markdown." }
    }
    Json => {
        text = Workspace.to_json(model.workspace)
        { ..model, workspace_view: Lines([text]), ok: Bool.True, message: "Exported workspace as JSON." }
    }
    Graph => {
        text = Workspace.to_graph_records(model.workspace, app_id)
        if text == "" {
            { ..model, workspace_view: Lines([]), ok: Bool.True, message: "No graph records yet." }
        } else {
            { ..model, workspace_view: Lines(Str.split_on(text, "\n")), ok: Bool.True, message: "Exported workspace as ID-graph records." }
        }
    }
}

## --- Arcade challenge: Launch Sequence -----------------------------------
## Identify the hidden listing each round from an escalating clue and
## answer its ID, title, or slug (final round: exact ID only). The deck
## rotation is deterministic from the seed: round r targets deck index
## (seed % 12 + (r - 1) * 5) % 12, so the six rounds never repeat.
## Correct: 100 * round + 25 * streak-before. Wrong: lose a life (3 to
## start) and the streak; a wrong guess never names what it matched
## (no enumeration oracle). Round 1 accepts the exact ID only (the
## title is the clue), round 2 title/slug only (the ID is the clue),
## rounds 3-5 any form, the final round the exact ID only; the right
## listing in the wrong form is a NOTICE, not a lost life. Hints cost
## 15 / 30 / 50, escalate category -> pattern -> exact ID, cap at 3
## per round and 6 per game, and any cost the score cannot cover
## becomes debt eaten by the next award, so hints are never free.
## Restarting or replaying a seed already seen carries 150 pt debt,
## so reveal-then-restart farming cannot buy a clean grade. `next`
## advances only after a solve and only inside a challenge; outside,
## it still moves the catalog cursor. While a challenge runs the
## catalog/workspace is locked and masked (host `add` feed excepted);
## `quit` leaves it and leaves the catalog untouched.

challenge_idle : Challenge
challenge_idle = {
    active: Bool.False,
    moves: "",
    seed: 0,
    round: 0,
    score: 0,
    lives: 0,
    streak: 0,
    hints: 0,
    hints_total: 0,
    debt: 0,
    wrong: 0,
    restarts: 0,
    solved: Bool.False,
    won: Bool.False,
    over: Bool.False,
}

challenge_deck : List(ChallengeEntry)
challenge_deck = [
    { key: "id/sketch", name: "Sketch", slug: "sketch", clue: "draw and doodle", mask: "S_____" },
    { key: "id/docs-viewer", name: "Docs Viewer", slug: "docs-viewer", clue: "read manuals and guides", mask: "D___ V_____" },
    { key: "id/atlas-notes", name: "Atlas Notes", slug: "atlas-notes", clue: "keep notes by place", mask: "A____ N____" },
    { key: "id/pixel-painter", name: "Pixel Painter", slug: "pixel-painter", clue: "paint tiny squares", mask: "P____ P______" },
    { key: "id/sound-board", name: "Sound Board", slug: "sound-board", clue: "tap noises and tones", mask: "S____ B____" },
    { key: "id/map-room", name: "Map Room", slug: "map-room", clue: "explore places and routes", mask: "M__ R___" },
    { key: "id/code-lab", name: "Code Lab", slug: "code-lab", clue: "write and test programs", mask: "C___ L__" },
    { key: "id/photo-vault", name: "Photo Vault", slug: "photo-vault", clue: "store pictures safely", mask: "P____ V____" },
    { key: "id/chat-hub", name: "Chat Hub", slug: "chat-hub", clue: "talk with people", mask: "C___ H__" },
    { key: "id/game-arcade", name: "Game Arcade", slug: "game-arcade", clue: "play cabinet games", mask: "G___ A_____" },
    { key: "id/data-desk", name: "Data Desk", slug: "data-desk", clue: "sort tables and numbers", mask: "D___ D___" },
    { key: "id/star-chart", name: "Star Chart", slug: "star-chart", clue: "chart the night sky", mask: "S___ C____" },
]

challenge_fallback : ChallengeEntry
challenge_fallback = { key: "id/sketch", name: "Sketch", slug: "sketch", clue: "draw and doodle", mask: "S_____" }

## Guarded for idle state: round 0 must never reach (round - 1).
challenge_target : Challenge -> ChallengeEntry
challenge_target = |c| {
    safe_round = if c.round == 0 { 1 } else { c.round }
    index = (c.seed % 12 + (safe_round - 1) * 5) % 12
    List.get(challenge_deck, index) ?? challenge_fallback
}

challenge_error : Model, Str -> Model
challenge_error = |m, msg| { ..m, ok: Bool.False, message: msg }

begin_challenge : Model, U64, Str, Str -> Model
begin_challenge = |m, seed, moves, msg| {
    c = m.challenge
    replay = c.seed == seed and c.round > 0
    debt = if replay { 150 } else { 0 }
    note = if replay { " Replay penalty: 150 pt debt (this seed was already seen; pick a new seed for a clean run)." } else { "" }
    {
        ..m,
        challenge: {
            active: Bool.True,
            moves,
            seed,
            round: 1,
            score: 0,
            lives: challenge_start_lives,
            streak: 0,
            hints: 0,
            hints_total: 0,
            debt,
            wrong: 0,
            restarts: if !replay { 0 } else if c.restarts == 18446744073709551615 { c.restarts } else { c.restarts + 1 },
            solved: Bool.False,
            won: Bool.False,
            over: Bool.False,
        },
        workspace_view: Catalog,
        ok: Bool.True,
        message: "${msg}${note}",
    }
}

handle_challenge : Model, List(Str) -> [Handled(Model), NotChallenge]
handle_challenge = |m, words| {
    cmd = arg(words, 0)
    if cmd == "challenge" or cmd == "play" {
        Handled(start_challenge(m, words))
    } else if cmd == "answer" or cmd == "guess" {
        Handled(answer_challenge(m, Str.trim(join_from(words, 1))))
    } else if cmd == "hint" {
        Handled(if List.len(words) == 1 { hint_challenge(m) } else { challenge_error(m, "Use: hint") })
    } else if cmd == "next" and m.challenge.active {
        Handled(next_challenge(m))
    } else if cmd == "restart" {
        Handled(if List.len(words) == 1 { restart_challenge(m) } else { challenge_error(m, "Use: restart") })
    } else if cmd == "quit" {
        Handled(if List.len(words) == 1 { quit_challenge(m) } else { challenge_error(m, "Use: quit") })
    } else {
        NotChallenge
    }
}

start_challenge : Model, List(Str) -> Model
start_challenge = |m, words| {
    c = m.challenge
    if c.active and !c.won and !c.over {
        challenge_error(m, "Challenge already running. Use restart to reset or quit to leave.")
    } else if List.len(words) == 1 {
        begin_challenge(m, challenge_default_seed, "start", "Challenge started (seed ${challenge_default_seed.to_str()}). Identify each listing; clear ${challenge_total_rounds.to_str()} rounds to WIN.")
    } else if List.len(words) == 2 {
        match U64.from_str(arg(words, 1)) {
            Ok(seed) => begin_challenge(m, seed, "start", "Challenge started (seed ${seed.to_str()}). Identify each listing; clear ${challenge_total_rounds.to_str()} rounds to WIN.")
            Err(_) => challenge_error(m, "Use: challenge [seed] with a numeric seed, like challenge 42.")
        }
    } else {
        challenge_error(m, "Use: challenge [seed] with a numeric seed, like challenge 42.")
    }
}

restart_challenge : Model -> Model
restart_challenge = |m| {
    ## Setup-preserving: same seed as the current/last challenge.
    seed = if m.challenge.round > 0 { m.challenge.seed } else { challenge_default_seed }
    begin_challenge(m, seed, "restart", "Challenge restarted (seed ${seed.to_str()}). Round 1 of ${challenge_total_rounds.to_str()}.")
}

quit_challenge : Model -> Model
quit_challenge = |m| {
    if m.challenge.active {
        ## Keep the record (inactive) so replaying this seed carries
        ## the replay debt instead of erasing what was revealed.
        { ..m, challenge: { ..m.challenge, active: Bool.False, solved: Bool.False }, workspace_view: Catalog, ok: Bool.True, message: "Left challenge. Catalog unchanged." }
    } else {
        challenge_error(m, "No challenge running. Type challenge to start.")
    }
}

next_challenge : Model -> Model
next_challenge = |m| {
    c = m.challenge
    if c.won or c.over {
        challenge_error(m, "Challenge finished. Type restart to play again or quit to leave.")
    } else if !c.solved {
        challenge_error(m, "Solve round ${c.round.to_str()} first with answer or hint, or quit to leave.")
    } else {
        next_round = c.round + 1
        {
            ..m,
            challenge: { ..c, moves: "${c.moves} next", round: next_round, solved: Bool.False, hints: 0 },
            workspace_view: Catalog,
            ok: Bool.True,
            message: "Round ${next_round.to_str()} of ${challenge_total_rounds.to_str()}. Identify the listing.",
        }
    }
}

hint_challenge : Model -> Model
hint_challenge = |m| {
    c = m.challenge
    if !c.active {
        challenge_error(m, "No challenge running. Type challenge to start.")
    } else if c.won or c.over {
        challenge_error(m, "Challenge finished. Type restart to play again or quit to leave.")
    } else if c.solved {
        challenge_error(m, "Round already solved. Type next.")
    } else if c.hints >= 3 {
        challenge_error(m, "No hints left this round.")
    } else if c.hints_total >= 6 {
        challenge_error(m, "No hints left this game (6 total). Answer from the clue or quit.")
    } else {
        level = c.hints + 1
        cost = if level == 1 { 15 } else if level == 2 { 30 } else { 50 }
        target = challenge_target(c)
        text = if level == 1 {
            "category: ${target.clue}"
        } else if level == 2 {
            "title pattern ${target.mask}, slug is ${Str.count_utf8_bytes(target.slug).to_str()} characters"
        } else {
            "exact ID is ${target.key}"
        }
        score = if c.score >= cost { c.score - cost } else { 0 }
        debt = if c.score >= cost { c.debt } else { c.debt + (cost - c.score) }
        debt_note = if debt > c.debt { " Debt: ${debt.to_str()} pts." } else { "" }
        {
            ..m,
            challenge: { ..c, moves: "${c.moves} hint", hints: level, hints_total: c.hints_total + 1, score: score, debt: debt },
            ok: Bool.True,
            message: "Hint ${level.to_str()} (-${cost.to_str()} pts): ${text}.${debt_note}",
        }
    }
}

answer_challenge : Model, Str -> Model
answer_challenge = |m, guess| {
    c = m.challenge
    if !c.active {
        challenge_error(m, "No challenge running. Type challenge to start.")
    } else if c.won or c.over {
        challenge_error(m, "Challenge finished. Type restart to play again or quit to leave.")
    } else if c.solved {
        challenge_error(m, "Round already solved. Type next.")
    } else if guess == "" {
        challenge_error(m, "Use: answer <id or title>")
    } else {
        target = challenge_target(c)
        norm = lower_ascii(guess)
        id_match = norm == target.key
        title_match = norm == lower_ascii(target.name)
        slug_match = norm == target.slug
        any_match = id_match or title_match or slug_match
        form_ok = if c.round == 1 or c.round >= challenge_total_rounds {
            id_match
        } else if c.round == 2 {
            title_match or slug_match
        } else {
            any_match
        }
        if any_match and !form_ok {
            need = if c.round == 2 { "its title (the ID was the clue)" } else { "the exact ID (id/...)" }
            challenge_error(m, "Right listing, wrong form: round ${c.round.to_str()} needs ${need}. No life lost.")
        } else if form_ok {
            accepted = if c.round == 2 { target.slug } else { target.key }
            gross = 100 * c.round + 25 * c.streak
            paid = if c.debt >= gross { gross } else { c.debt }
            points = gross - paid
            new_score = c.score + points
            finished = c.round >= challenge_total_rounds
            debt_note = if paid > 0 { " (${gross.to_str()} - ${paid.to_str()} debt)" } else { "" }
            msg = if finished {
                "WIN! Correct: ${target.name} [${target.key}] (+${points.to_str()} pts${debt_note}). Final score: ${new_score.to_str()}. Grade: ${grade_for(new_score, c.wrong, c.hints_total, Bool.True, c.round)}."
            } else {
                "Correct: ${target.name} [${target.key}] (+${points.to_str()} pts${debt_note}). Type next for round ${(c.round + 1).to_str()}."
            }
            {
                ..m,
                challenge: { ..c, moves: "${c.moves} ${accepted}", score: new_score, debt: c.debt - paid, streak: c.streak + 1, solved: Bool.True, won: finished },
                ok: Bool.True,
                message: msg,
            }
        } else {
            lives_left = if c.lives > 0 { c.lives - 1 } else { 0 }
            msg = if lives_left == 0 {
                "GAME OVER. Wrong launch. It was ${target.name} [${target.key}]. Final score: ${c.score.to_str()}. Grade: ${grade_for(c.score, c.wrong + 1, c.hints_total, Bool.False, c.round)}."
            } else if lives_left == 1 {
                "Wrong launch. Lives left: 1. DANGER: one life left!"
            } else {
                "Wrong launch. Lives left: ${lives_left.to_str()}."
            }
            {
                ..m,
                challenge: { ..c, moves: "${c.moves} miss", lives: lives_left, streak: 0, wrong: c.wrong + 1, over: lives_left == 0 },
                ok: Bool.False,
                message: msg,
            }
        }
    }
}

## Grade rewards score, clean play, and finishing; a loss grades by
## how far the run got.
grade_for : U64, U64, U64, Bool, U64 -> Str
grade_for = |score, wrong, hints_total, won, round|
    if won {
        if score >= 2200 and wrong == 0 and hints_total == 0 {
            "S"
        } else if score >= 1800 {
            "A"
        } else if score >= 1200 {
            "B"
        } else if score >= 600 {
            "C"
        } else {
            "D"
        }
    } else if round >= 5 {
        "D"
    } else {
        "F"
    }

challenge_clue : Challenge, ChallengeEntry -> Str
challenge_clue = |c, target| {
    if c.won {
        "WIN! You cleared all ${challenge_total_rounds.to_str()} rounds. Final score: ${c.score.to_str()}. Grade: ${grade_for(c.score, c.wrong, c.hints_total, Bool.True, c.round)}. Type restart or quit."
    } else if c.over {
        "GAME OVER. The listing was ${target.name} [${target.key}]. Final score: ${c.score.to_str()}. Grade: ${grade_for(c.score, c.wrong, c.hints_total, Bool.False, c.round)}. Type restart or quit."
    } else if c.solved {
        "Solved: ${target.name} [${target.key}]. Type next for round ${(c.round + 1).to_str()}."
    } else if c.round == 1 {
        "Clue: the title is \"${target.name}\". Answer its exact ID (id/...); the title will not count."
    } else if c.round == 2 {
        "Clue: the ID is ${target.key}. Answer its title; the ID will not count."
    } else if c.round == 3 {
        "Clue: title pattern ${target.mask}; it lets you ${target.clue}."
    } else if c.round == 4 {
        "Clue: title pattern ${target.mask} only. Answer its ID or title."
    } else if c.round == 5 {
        "Clue: it lets you ${target.clue}. Answer its ID or title."
    } else {
        "Final clue: it lets you ${target.clue}. Answer the exact ID (id/...); slug or title will not count."
    }
}

challenge_lines : Model -> List(Str)
challenge_lines = |m| {
    c = m.challenge
    status = if c.won { "WIN" } else if c.over { "GAME OVER" } else if c.solved { "SOLVED" } else { "PLAYING" }
    danger = List.concat(
        if c.lives == 1 and !c.won and !c.over { ["DANGER: one life left!"] } else { [] },
        List.concat(
            if c.debt > 0 and !c.won and !c.over { ["DANGER: ${c.debt.to_str()} pt debt eats your next points!"] } else { [] },
            if c.round >= challenge_total_rounds and !c.solved and !c.won and !c.over { ["DANGER: final round - exact ID only!"] } else { [] },
        ),
    )
    rows = List.concat([
        "CHALLENGE: Launch Sequence (${status})",
        "GOAL: identify the hidden listing each round; clear ${challenge_total_rounds.to_str()} rounds to WIN. Lose all ${challenge_start_lives.to_str()} lives and it is GAME OVER.",
        "Round ${c.round.to_str()}/${challenge_total_rounds.to_str()}  Score: ${c.score.to_str()}  Lives: ${c.lives.to_str()}  Streak: ${c.streak.to_str()}  Seed: ${c.seed.to_str()}",
        "Hints used: ${c.hints_total.to_str()}/6  Wrong: ${c.wrong.to_str()}  Debt: ${c.debt.to_str()}",
    ], List.concat(danger, [
        challenge_clue(c, challenge_target(c)),
        "Commands: answer <id or title> | hint | next | restart | quit",
    ]))
    if m.message == "" {
        rows
    } else {
        List.append(rows, notice_line(m))
    }
}

catalog_lines : Model -> List(Str)
catalog_lines = |m| {
    base = if List.is_empty(m.rows) {
        ["No listings. Send add, an ID and a title separated by tabs."]
    } else {
        rows = List.map(m.rows, |r| {
            marker = if r.slot == m.cursor { "> " } else { "  " }
            "${marker}${r.name}  [${r.key}]"
        })
        prompt = if m.launching { "Launch requested: ${selected_key(m)}" } else { "prev / next / launch" }
        List.append(rows, prompt)
    }
    with_goal = List.append(base, "GOAL: type Challenge to identify hidden listings and WIN; quit returns here untouched.")
    if m.message == "" {
        with_goal
    } else {
        List.append(with_goal, notice_line(m))
    }
}

## State-aware declared buttons: every label works typed verbatim
## (case-insensitive), and dead controls are not offered.
buttons_row : Model -> Str
buttons_row = |m| {
    c = m.challenge
    if c.active and (c.won or c.over) {
        "Buttons: [Challenge] [Restart] [Quit] [Help]"
    } else if c.active and c.solved {
        "Buttons: [Next] [Restart] [Quit] [Help]"
    } else if c.active {
        "Buttons: [Hint] [Restart] [Quit] [Help]"
    } else {
        match m.workspace_view {
            Lines(_) => "Buttons: [Catalog] [Challenge] [Help]"
            Catalog =>
                if List.is_empty(m.rows) {
                    "Buttons: [Challenge] [Help]"
                } else {
                    "Buttons: [Challenge] [Prev] [Next] [Launch] [Help]"
                }
        }
    }
}

lines : Model -> List(Str)
lines = |m| {
    base = match m.workspace_view {
        Catalog => if m.challenge.active { challenge_lines(m) } else { catalog_lines(m) }
        Lines(extra) =>
            if m.message == "" {
                extra
            } else {
                List.append(extra, notice_line(m))
            }
    }
    List.append(base, buttons_row(m))
}

## Strip ANSI escape sequences, convert non-ASCII bytes to '?', and wrap
## every line to at most max_cols printable ASCII characters.
to_ascii_view : Str, U64 -> Str
to_ascii_view = |text, max_cols| {
    wrapped = List.fold(Str.split_on(text, "\n"), [], |acc, line| {
        List.concat(acc, wrap_ascii_line(line, max_cols))
    })
    Str.join_with(wrapped, "\n")
}

wrap_ascii_line : Str, U64 -> List(Str)
wrap_ascii_line = |line, max_cols| {
    sanitized = strip_esc_and_ascii(line)
    len = List.len(sanitized)
    if len == 0 {
        [""]
    } else {
        chunk_bytes(sanitized, 0, len, max_cols, [])
    }
}

strip_esc_and_ascii : Str -> List(U8)
strip_esc_and_ascii = |text| {
    res = List.fold(Str.to_utf8(text), { out: [], mode: Normal }, |acc, b| match acc.mode {
        Normal =>
            if b == 27 {
                { out: acc.out, mode: Esc }
            } else if b == 9 {
                { out: List.append(acc.out, 32), mode: Normal }
            } else if b == 13 {
                acc
            } else if b >= 32 and b <= 126 {
                { out: List.append(acc.out, b), mode: Normal }
            } else if b >= 192 {
                { out: List.append(acc.out, 63), mode: Normal }
            } else if b >= 128 {
                acc
            } else {
                { out: List.append(acc.out, 63), mode: Normal }
            }
        Esc =>
            if b == 91 {
                { out: acc.out, mode: Csi }
            } else {
                { out: acc.out, mode: Normal }
            }
        Csi =>
            if b >= 64 and b <= 126 {
                { out: acc.out, mode: Normal }
            } else {
                acc
            }
    })
    res.out
}

chunk_bytes : List(U8), U64, U64, U64, List(Str) -> List(Str)
chunk_bytes = |bytes, start, len, width, acc| {
    if start >= len {
        acc
    } else {
        rem = len - start
        take = if rem > width { width } else { rem }
        piece = Str.from_utf8_lossy(List.sublist(bytes, { start, len: take }))
        chunk_bytes(bytes, start + take, len, width, List.append(acc, piece))
    }
}

is_escape_free_ascii_78 : Str -> Bool
is_escape_free_ascii_78 = |text| {
    List.all(Str.split_on(text, "\n"), |line| {
        bytes = Str.to_utf8(line)
        List.len(bytes) <= max_ascii_cols and List.all(bytes, |b| b >= 32 and b <= 126)
    })
}

stdio_view : Model -> Str
stdio_view = |m| to_ascii_view(Line.format_lines(List.prepend(lines(m), title)), max_ascii_cols)

view : Model -> Str
view = |m| layout(m, 80, 24)

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| {
    body = List.concat([Ui.heading(1, title)], List.map(lines(m), |line| Ui.text(line)))
    root = Ui.document([Ui.page("Catalog", body)])
    c = m.challenge
    actions = if c.active and (c.won or c.over) {
        [
            Ui.action("challenge", "challenge", "Challenge"),
            Ui.action("restart", "restart", "Restart"),
            Ui.action("quit", "quit", "Quit"),
            Ui.action("help", "help", "Help"),
        ]
    } else if c.active and c.solved {
        [
            Ui.action("next", "next", "Next"),
            Ui.action("restart", "restart", "Restart"),
            Ui.action("quit", "quit", "Quit"),
            Ui.action("help", "help", "Help"),
        ]
    } else if c.active {
        [
            Ui.action("hint", "hint", "Hint"),
            Ui.action("restart", "restart", "Restart"),
            Ui.action("quit", "quit", "Quit"),
            Ui.action("help", "help", "Help"),
        ]
    } else {
        match m.workspace_view {
            Lines(_) => [
                Ui.action("catalog", "catalog", "Catalog"),
                Ui.action("challenge", "challenge", "Challenge"),
                Ui.action("help", "help", "Help"),
            ]
            Catalog =>
                if List.is_empty(m.rows) {
                    [
                        Ui.action("challenge", "challenge", "Challenge"),
                        Ui.action("help", "help", "Help"),
                    ]
                } else {
                    [
                        Ui.action("challenge", "challenge", "Challenge"),
                        Ui.action("prev", "prev", "Prev"),
                        Ui.action("next", "next", "Next"),
                        Ui.action("launch", "launch", "Launch"),
                        Ui.action("help", "help", "Help"),
                    ]
                }
        }
    }
    Ui.render_json(Ui.doc(title, root, actions))
}

## Oracle: stable ID within a circular list, independent of duplicate titles.
pair : Model -> Model
pair = |m| update(update(m, 1, "add\ta\tSketch"), 1, "add\tb\tSketch")

expect snapshot(pair(init(0))) == "a"
expect snapshot(update(pair(init(0)), 1, "prev")) == "b"
expect snapshot(update(pair(init(0)), 1, "end")) == "b"
expect snapshot(update(update(pair(init(0)), 1, "end"), 1, "home")) == "a"
expect snapshot(update(pair(init(0)), 1, "G")) == "b"
expect snapshot(update(update(pair(init(0)), 1, "G"), 1, "g")) == "a"
expect snapshot(update(pair(init(0)), 1, "select\tb")) == "b"
expect snapshot(update(pair(init(0)), 1, "clear")) == ""
expect snapshot(pair(restore("b"))) == "b"
expect snapshot(update(restore("b"), 1, "launch")) == ""
expect Str.contains(stdio_view(pair(init(0))), "> Sketch")
expect Str.contains(view(pair(init(0))), "ID Launchpad")

## Malformed restore fallback oracle: control bytes, whitespace, braces, empty -> init(0).
expect restore("{{bad").pending == ""
expect restore("a\tb").pending == ""
expect restore("a b").pending == ""
expect restore("line1\nline2").pending == ""
expect restore("") == init(0)

## Workspace: presets save, list, load, delete, defaults, and missing error.
expect {
    m1 = pair(init(0))
    m2 = update(m1, 1, "preset save alpha")
    m3 = update(m2, 1, "select\tb")
    listed = update(m3, 1, "presets")
    loaded = update(listed, 1, "preset load alpha")
    deleted = update(loaded, 1, "preset del alpha")
    missing = update(deleted, 1, "preset load alpha")
    defaults = update(deleted, 1, "preset defaults")
    m2.ok
    and Str.starts_with(arg(lines(listed), 0), "alpha: a (Sketch)")
    and loaded.ok
    and snapshot(loaded) == "a"
    and deleted.ok
    and !missing.ok
    and defaults.ok
    and List.len(Workspace.list_presets(defaults.workspace)) == 3
}

## Workspace: history records navigation/selection newest-first and clears cleanly.
expect {
    m1 = update(pair(init(0)), 1, "select\tb")
    m2 = update(m1, 1, "launch")
    hist = update(m2, 1, "history")
    cleared = update(hist, 1, "history clear")
    after_clear = update(cleared, 1, "history")
    List.len(Workspace.recent_entries(m2.workspace)) == 3
    and Str.starts_with(arg(lines(hist), 0), "#3 [launch] b")
    and cleared.ok
    and Str.contains(Str.join_with(lines(after_clear), "\n"), "History is empty")
}

## Workspace: pin A/B current and by seq, compare duplicate-title distinct IDs, clear.
expect {
    m1 = pair(init(0))
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "select\tb")
    m4 = update(m3, 1, "pin b")
    cmp = update(m4, 1, "compare")
    by_seq = update(m4, 1, "pin b 1")
    cmp_same = update(by_seq, 1, "compare")
    bad_seq = update(m4, 1, "pin a 999")
    cleared = update(m4, 1, "pin clear")
    Workspace.has_comparison(m4.workspace)
    and Str.contains(Str.join_with(lines(cmp), "\n"), "Different IDs, same title")
    and Str.contains(Str.join_with(lines(cmp), "\n"), "[visible]")
    and Str.contains(Str.join_with(lines(cmp_same), "\n"), "Same listing ID")
    and !bad_seq.ok
    and !Workspace.has_comparison(cleared.workspace)
}

## Workspace: undo and redo across catalog navigation and empty boundary.
expect {
    m1 = pair(init(0))
    m2 = update(m1, 1, "select\tb")
    u1 = update(m2, 1, "undo")
    u2 = update(u1, 1, "undo")
    u3 = update(u2, 1, "undo")
    r1 = update(u2, 1, "redo")
    r2 = update(r1, 1, "redo")
    r3 = update(r2, 1, "redo")
    snapshot(u1) == "a"
    and u2.ok
    and !u3.ok
    and snapshot(r1) == "a"
    and snapshot(r2) == "b"
    and !r3.ok
}

## Workspace: JSON, CSV, Markdown, and ID-graph exports.
expect {
    m1 = update(pair(init(0)), 1, "preset save main")
    m2 = update(m1, 1, "pin a")
    csv = update(m2, 1, "export csv")
    md = update(m2, 1, "export md")
    json = update(m2, 1, "export json")
    graph = update(m2, 1, "export graph")
    Str.contains(Str.join_with(lines(csv), "\n"), "kind,seq,name_or_label,input,summary")
    and Str.contains(Str.join_with(lines(md), "\n"), "## Presets")
    and Str.contains(arg(lines(json), 0), "\"schema\":\"id.utility-workspace/v1\"")
    and Str.contains(Str.join_with(lines(graph), "\n"), "id.utility/v1:launchpad:preset:main")
}

## Escape-free ASCII stdio_view stays <= 78 columns even with UTF-8, ANSI, and JSON export.
expect {
    m1 = update(init(0), 1, "add\tuser/glider\t\u(001b)[32mDelta\u(001b)[0m Glider")
    m2 = update(m1, 1, "preset save featured")
    json = update(m2, 1, "export json")
    is_escape_free_ascii_78(stdio_view(m1))
    and is_escape_free_ascii_78(stdio_view(json))
    and !Str.contains(stdio_view(m1), "\u(001b)")
}

## Challenge: perfect default-seed (7) run to WIN. Targets rotate
## photo-vault, sketch, map-room, data-desk, pixel-painter, chat-hub;
## points 100+225+350+475+600+725 = 2475 (100*round + 25*streak-before).
expect {
    a0 = update(init(0), 1, "challenge")
    a1 = update(a0, 1, "answer id/photo-vault")
    a2 = update(a1, 1, "next")
    a3 = update(a2, 1, "guess Sketch")
    a4 = update(a3, 1, "next")
    a5 = update(a4, 1, "answer map-room")
    a6 = update(a5, 1, "next")
    a7 = update(a6, 1, "answer Data Desk")
    a8 = update(a7, 1, "next")
    a9 = update(a8, 1, "answer id/pixel-painter")
    a10 = update(a9, 1, "next")
    a11 = update(a10, 1, "answer id/chat-hub")
    a0.challenge.active
    and a0.challenge.seed == 7
    and a1.challenge.score == 100
    and a3.challenge.score == 325
    and a11.challenge.won
    and a11.challenge.score == 2475
    and a11.challenge.lives == 3
    and a11.challenge.streak == 6
    and Str.contains(a11.message, "WIN!")
    and Str.contains(view(a11), "WIN")
    and Str.contains(stdio_view(a11), "Final score: 2475")
    and Str.contains(a11.message, "Grade: S")
    and Str.contains(stdio_view(a11), "Buttons: [Challenge] [Restart] [Quit] [Help]")
}

## Challenge: losing path names the wrong listing, warns DANGER at one
## life, and ends in GAME OVER revealing the target.
expect {
    b0 = update(init(0), 1, "challenge")
    b1 = update(b0, 1, "answer id/sketch")
    b2 = update(b1, 1, "answer bogus")
    b3 = update(b2, 1, "answer nope")
    b4 = update(b3, 1, "answer id/photo-vault")
    !b1.ok
    and b1.challenge.lives == 2
    and !Str.contains(b1.message, "Sketch")
    and Str.contains(b1.message, "Wrong launch")
    and b2.challenge.lives == 1
    and Str.contains(stdio_view(b2), "DANGER: one life left!")
    and b3.challenge.over
    and b3.challenge.lives == 0
    and b3.challenge.score == 0
    and b3.challenge.streak == 0
    and Str.contains(b3.message, "GAME OVER")
    and Str.contains(b3.message, "Photo Vault")
    and Str.contains(view(b3), "GAME OVER")
    and Str.contains(b3.message, "Grade: F")
    and b3.challenge.wrong == 3
    and !b4.ok
    and b4.challenge.over
}

## Challenge: escalating hints cost 15, then 30, then 50; a fourth is refused.
expect {
    c0 = update(init(0), 1, "challenge")
    c1 = update(c0, 1, "answer id/photo-vault")
    c2 = update(c1, 1, "next")
    c3 = update(c2, 1, "hint")
    c4 = update(c3, 1, "hint")
    c5 = update(c4, 1, "hint")
    c6 = update(c5, 1, "hint")
    c3.challenge.score == 85
    and Str.contains(c3.message, "Hint 1 (-15 pts)")
    and c4.challenge.score == 55
    and Str.contains(c4.message, "Hint 2 (-30 pts)")
    and c5.challenge.score == 5
    and Str.contains(c5.message, "exact ID is id/sketch")
    and !c6.ok
    and c6.challenge.score == 5
}

## Challenge: next needs a solve, restart resets on the same seed, a
## running challenge is not reset by `challenge`, and seed 42 (via the
## play alias) deterministically targets code-lab first.
expect {
    d0 = update(init(0), 1, "challenge")
    d1 = update(d0, 1, "next")
    d2 = update(d1, 1, "answer id/photo-vault")
    d3 = update(d2, 1, "challenge")
    d4 = update(d3, 1, "next")
    d5 = update(d4, 1, "restart")
    d6 = update(init(0), 1, "play 42")
    d7 = update(d6, 1, "answer id/code-lab")
    !d1.ok
    and d1.challenge.round == 1
    and !d3.ok
    and d3.challenge.score == 100
    and d4.challenge.round == 2
    and !d4.challenge.solved
    and d5.challenge.round == 1
    and d5.challenge.score == 0
    and d5.challenge.lives == 3
    and d5.challenge.seed == 7
    and d6.challenge.seed == 42
    and d7.challenge.score == 100
    and d7.ok
}

## Challenge: declared button row is in the semantic view, the stdio
## view, and help documents the challenge commands.
expect {
    helped = update(init(0), 1, "help")
    Str.contains(view(init(0)), "Buttons: [Challenge] [Help]")
    and Str.contains(stdio_view(init(0)), "Buttons: [Challenge] [Help]")
    and !Str.contains(stdio_view(init(0)), "[Hint]")
    and button_row == "[Challenge] [Hint] [Next] [Help]"
    and Str.contains(Str.join_with(lines(helped), "\n"), "answer|guess <id or title>")
}

## The Store uses a populated catalog's bare key as a preference, even
## while a challenge masks the list. It must reauthorize that key.
expect {
    e0 = pair(init(0))
    e1 = update(e0, 1, "challenge")
    e2 = restore(snapshot(e1))
    snapshot(e1) == "a"
    and !e2.challenge.active
    and e2.challenge.round == 0
    and snapshot(pair(e2)) == "a"
    and !restore("b").challenge.active
}

## Signed demo saves resume round two without inventing an app selection.
expect {
    m = List.fold(["challenge", "answer id/photo-vault", "next"], init(0), |state, line| update(state, 1, line))
    text = snapshot(m)
    resumed = restore(text)
    text == "LP1 7 0 start id/photo-vault next"
    and resumed == m
    and snapshot(resumed) == text
    and records(resumed) == records(init(0))
    and update(resumed, 1, "guess Sketch").challenge.score == 325
}

## Recompute the penalty, wrong answers and hints without storing a guess.
expect {
    m = List.fold(["challenge 42", "restart", "hint", "answer private-guess"], init(0), |state, line| update(state, 1, line))
    text = snapshot(m)
    lost = update(update(m, 1, "answer -"), 1, "answer -")
    text == "LP1 42 1 restart hint miss"
    and m.challenge.debt == 165
    and restore(text) == m
    and lost.challenge.over
    and restore(snapshot(lost)) == lost
}

## Corrupt saves cannot set a score, skip a round, or inject a host event.
expect {
    bad = ["LP1 7 0 start next", "LP1 7 0 start id/photo-vault id/photo-vault", "LP1 7 0 start launch", "LP1 7 0 start 99999", "LP1 7 0 start miss miss miss next", "LP1 09 0 start", "LP1 8 0 restart", "LP1 7 0 start "]
    List.all(bad, |text| restore(text) == init(0))
}

## Challenge: quit leaves the game with the catalog intact, and the
## normal catalog `next` works again afterwards.
expect {
    f0 = pair(init(0))
    f1 = update(f0, 1, "challenge")
    f2 = update(f1, 1, "answer id/photo-vault")
    f3 = update(f2, 1, "quit")
    f4 = update(f3, 1, "next")
    f3.ok
    and !f3.challenge.active
    and Str.contains(f3.message, "Left challenge")
    and snapshot(f3) == "a"
    and snapshot(f4) == "b"
}

## Challenge: idle answer/hint/quit are errors, not crashes (idle
## round 0 must not underflow), and idle next still moves the catalog.
expect {
    g0 = update(init(0), 1, "answer id/sketch")
    g1 = update(init(0), 1, "hint")
    g2 = update(init(0), 1, "quit")
    g3 = update(pair(init(0)), 1, "next")
    !g0.ok
    and g0.challenge.round == 0
    and Str.contains(g0.message, "No challenge running")
    and !g1.ok
    and !g2.ok
    and snapshot(g3) == "b"
}

## Second pass: declared buttons work typed verbatim, commands and
## answers are case-insensitive, and workspace subcommands too.
expect {
    v0 = update(init(0), 1, "Challenge")
    v1 = update(v0, 1, "HINT")
    v2 = update(v1, 1, "ANSWER ID/PHOTO-VAULT")
    v3 = update(v2, 1, "Next")
    v4 = update(v3, 1, "QUIT")
    v5 = update(pair(init(0)), 1, "Prev")
    v6 = update(v5, 1, "Launch")
    v7 = update(v6, 1, "preset SAVE alpha")
    v8 = update(v7, 1, "PRESET LOAD alpha")
    v9 = update(v8, 1, "Help")
    v10 = update(v9, 1, "Catalog")
    v0.challenge.active
    and v1.challenge.debt == 15
    and v2.challenge.score == 85
    and v2.challenge.debt == 0
    and v3.challenge.round == 2
    and !v4.challenge.active
    and snapshot(v5) == "b"
    and v6.launching
    and v7.ok
    and v8.ok
    and Str.contains(stdio_view(v9), "Buttons: [Catalog] [Challenge] [Help]")
    and Str.contains(stdio_view(v10), "Buttons: [Challenge] [Prev] [Next] [Launch] [Help]")
    and Str.contains(stdio_view(v0), "Buttons: [Hint] [Restart] [Quit] [Help]")
    and Str.contains(stdio_view(v2), "Buttons: [Next] [Restart] [Quit] [Help]")
}

## Second pass: catalog/workspace is locked and masked mid-challenge
## (prev, launch, select, preset, undo, clear all refuse with a
## NOTICE), the host add feed still lands, and quit unlocks it.
expect {
    w0 = pair(init(0))
    w1 = update(w0, 1, "challenge")
    w2 = update(w1, 1, "prev")
    w3 = update(w2, 1, "launch")
    w4 = update(w3, 1, "select\tb")
    w5 = update(w4, 1, "preset save alpha")
    w6 = update(w5, 1, "undo")
    w7 = update(w6, 1, "clear")
    w8 = update(w7, 1, "add\tc\tGamma")
    w9 = update(w8, 1, "quit")
    w10 = update(w9, 1, "prev")
    !w2.ok
    and !w3.launching
    and snapshot(w4) == "a"
    and !w5.ok
    and !w6.ok
    and !w7.ok
    and w7.challenge.active
    and Str.contains(stdio_view(w7), "NOTICE: Error: Catalog locked")
    and !Str.contains(stdio_view(w8), "Gamma")
    and List.len(w9.rows) == 3
    and snapshot(w10) == "c"
}

## Second pass: hints are never free. Three round-1 hints at score 0
## become 95 debt eaten by the award; the 6-per-game cap then bites.
expect {
    h0 = update(init(0), 1, "challenge")
    h1 = update(h0, 1, "hint")
    h2 = update(h1, 1, "hint")
    h3 = update(h2, 1, "hint")
    h4 = update(h3, 1, "answer id/photo-vault")
    h5 = update(h4, 1, "next")
    h6 = update(h5, 1, "hint")
    h7 = update(h6, 1, "hint")
    h8 = update(h7, 1, "hint")
    h9 = update(h8, 1, "answer Sketch")
    h10 = update(h9, 1, "next")
    h11 = update(h10, 1, "hint")
    h1.challenge.debt == 15
    and h3.challenge.debt == 95
    and h3.challenge.score == 0
    and Str.contains(stdio_view(h3), "DANGER: 95 pt debt")
    and h4.challenge.score == 5
    and h4.challenge.debt == 0
    and h8.challenge.debt == 90
    and h9.challenge.score == 135
    and h9.challenge.hints_total == 6
    and !h11.ok
    and Str.contains(h11.message, "6 total")
}

## Second pass: the right listing in the wrong form costs no life
## (round 1 title, round 2 ID, final-round title), then exact ID wins.
expect {
    q0 = update(init(0), 1, "challenge 42")
    q1 = update(q0, 1, "answer Code Lab")
    q2 = update(q1, 1, "answer id/code-lab")
    q3 = update(q2, 1, "next")
    q4 = update(q3, 1, "answer id/star-chart")
    q5 = update(q4, 1, "answer star chart")
    q6 = update(q5, 1, "next")
    q7 = update(q6, 1, "answer sound-board")
    q8 = update(q7, 1, "next")
    q9 = update(q8, 1, "answer Game Arcade")
    q10 = update(q9, 1, "next")
    q11 = update(q10, 1, "answer atlas-notes")
    q12 = update(q11, 1, "next")
    q13 = update(q12, 1, "answer Photo Vault")
    q14 = update(q13, 1, "answer id/photo-vault")
    !q1.ok
    and q1.challenge.lives == 3
    and Str.contains(q1.message, "No life lost")
    and !q4.ok
    and q4.challenge.lives == 3
    and q5.ok
    and !q13.ok
    and q13.challenge.lives == 3
    and q14.challenge.won
    and q14.challenge.wrong == 0
}

## Second pass: restart preserves the seed but replaying a seen seed
## carries debt; a fresh seed is clean. Dead controls NOTICE.
expect {
    r0 = update(init(0), 1, "challenge")
    r1 = update(r0, 1, "hint")
    r2 = update(r1, 1, "Restart")
    r3 = update(r2, 1, "quit")
    r4 = update(r3, 1, "challenge")
    r5 = update(r4, 1, "quit")
    r6 = update(r5, 1, "challenge 99")
    r7 = update(init(0), 1, "next")
    r8 = update(init(0), 1, "launch")
    r9 = update(init(0), 1, "frobnicate")
    r2.challenge.seed == 7
    and r2.challenge.debt == 150
    and r2.challenge.restarts == 1
    and Str.contains(r2.message, "Replay penalty")
    and r4.challenge.debt == 150
    and r6.challenge.seed == 99
    and r6.challenge.debt == 0
    and !r7.ok
    and !r8.ok
    and Str.contains(stdio_view(r7), "NOTICE: Error: No listings yet")
    and !r9.ok
    and Str.contains(r9.message, "Unknown command: frobnicate")
}

# --- Shared Primitives integration ------------------------------------------

canonical_item_uri : Str -> Str
canonical_item_uri = |id| Primitives.canonical_uri("launchpad", "entry", id)

expect {
    u = canonical_item_uri("vault")
    u == "id.launchpad/v1:entry:vault"
        and Primitives.normalize_slug_or("launchpad item", "fallback") == "launchpad-item"
}
