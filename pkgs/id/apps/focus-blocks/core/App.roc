import kit.Commands
import kit.Panel
import shared.Portions
import util.Workspace
import lib.RocText
import util.WorkspaceView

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
layout = |model, _w, _h| view_text(model, Panel.with_help(panel(model), "Finish every block before energy hits 0"))

stdio_view : Model -> Str
stdio_view = |model| view_text(model, Panel.text(panel(model)))

## Fixed button row for host default-controls / text box / Quake terminal:
## same row in every state so hosts can bind it once. 76 columns.
button_row = "[steady] [sprint] [recover] [hint] [next] [restart] [undo] [example] [reset]"

view_text : Model, Str -> Str
view_text = |model, base| "${base}\n${Str.join_with(game_lines(model), "\n")}\n${button_row}"

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, "Use a 24-hour clock and 1 to 12 blocks. Breaks go between blocks only. ${help} Play: steady, sprint, recover, hint, next, restart. ${ws_help}", { reset: init, example, apply: run_words })

run_words : Model, List(Str) -> Model
run_words = |model, words| {
    canonical = canonical_command(words)
    if canonical == "undo" {
        # Arrow/word alias for the existing workspace undo: route it through
        # the workspace so history/tape only ever see the canonical key.
        match handle_workspace(model, ["undo"]) {
            Handled(next) => next
            NotWorkspace => apply(model, words)
        }
    } else if canonical != "" {
        play(model, canonical)
    } else {
        match handle_workspace(model, words) {
            Handled(next) => next
            NotWorkspace => apply(model, words)
        }
    }
}

## Arrow, WASD and word aliases, canonicalised to the button-row commands.
## Only single-word commands are game moves; anything else falls through to
## the workspace and schedule parsers exactly as before.
canonical_command : List(Str) -> Str
canonical_command = |words| {
    if List.len(words) != 1 {
        ""
    } else {
        word = Commands.arg(words, 0)
        if word == "steady" or word == "work" or word == "done" or word == "right" or word == "d" {
            "steady"
        } else if word == "sprint" or word == "push" or word == "rush" or word == "up" or word == "w" {
            "sprint"
        } else if word == "recover" or word == "rest" or word == "break" or word == "down" or word == "s" {
            "recover"
        } else if word == "hint" or word == "tip" {
            "hint"
        } else if word == "restart" or word == "retry" or word == "again" or word == "replay" {
            "restart"
        } else if word == "next" or word == "level" {
            "next"
        } else if word == "left" or word == "a" {
            "undo"
        } else {
            ""
        }
    }
}

ViewMode : [Calc, Lines(List(Str))]

Model : {
    start : U64,
    work : U64,
    rest : U64,
    blocks : U64,
    done : U64,
    energy : U64,
    score : U64,
    banked : U64,
    level : U64,
    recovers : U64,
    message : Str,
    ok : Bool,
    workspace : Workspace.State,
    workspace_view : ViewMode,
}

title = "Focus Blocks"
app_id = "focus-blocks"
history_cap = 32
help = "Enter start, work, break, blocks: focus 09:00 25 5 4. Then play blocks."
ws_help = "Workspace: preset save|load|del <name>, presets, history [clear], pin a|b, compare, undo, redo, export csv|md|json|graph."

init : U64 -> Model
init = |_seed| {
    start: 0,
    work: 0,
    rest: 0,
    blocks: 0,
    done: 0,
    energy: 100,
    score: 0,
    banked: 0,
    level: 1,
    recovers: 0,
    message: help,
    ok: Bool.True,
    workspace: Workspace.initial(history_cap),
    workspace_view: Calc,
}

reset_fields : Model -> Model
reset_fields = |model| { ..model, start: 0, work: 0, rest: 0, blocks: 0, done: 0, energy: 100, score: 0, banked: 0, level: 1, recovers: 0 }

example : Model -> Model
example = |model| apply(model, ["focus", "09:00", "25", "5", "4"])

clock : Str -> U64
clock = |text| {
    parts = Str.split_on(text, ":")
    hh = Commands.arg(parts, 0)
    mm = Commands.arg(parts, 1)
    hour = Portions.amount(hh, 0)
    minute = Portions.amount(mm, 0)
    if List.len(parts) != 2 or Str.count_utf8_bytes(hh) != 2 or Str.count_utf8_bytes(mm) != 2 or hour > 23 or minute > 59 {
        Portions.invalid
    } else {
        hour * 60 + minute
    }
}

## A schedule is the legacy five words. A snapshot taken mid-game appends
## "game <done> <energy> <score> <banked> <level> <recovers>"; a pristine
## schedule still snapshots as the legacy five words (see snapshot below).
parse_calc : Model, List(Str) -> Model
parse_calc = |model, words| {
    start = clock(Commands.arg(words, 1))
    work = Portions.amount(Commands.arg(words, 2), 0)
    rest = Portions.amount(Commands.arg(words, 3), 0)
    blocks = Portions.amount(Commands.arg(words, 4), 0)
    extended = List.len(words) == 12 and Commands.arg(words, 5) == "game"
    done = if extended { Portions.amount(Commands.arg(words, 6), 0) } else { 0 }
    energy = if extended { Portions.amount(Commands.arg(words, 7), 0) } else { 100 }
    score = if extended { Portions.amount(Commands.arg(words, 8), 0) } else { 0 }
    banked = if extended { Portions.amount(Commands.arg(words, 9), 0) } else { 0 }
    level = if extended { Portions.amount(Commands.arg(words, 10), 0) } else { 1 }
    recovers = if extended { Portions.amount(Commands.arg(words, 11), 0) } else { 0 }
    if Commands.arg(words, 0) != "focus" or (List.len(words) != 5 and !extended) {
        { ..model, ok: Bool.False, message: help }
    } else if start == Portions.invalid {
        { ..model, ok: Bool.False, message: "Enter a start time from 00:00 to 23:59." }
    } else if work < 1 or work > 180 {
        { ..model, ok: Bool.False, message: "Choose 1 to 180 minutes per work block." }
    } else if rest > 120 {
        { ..model, ok: Bool.False, message: "Allow 0 to 120 minutes between blocks." }
    } else if blocks < 1 or blocks > 12 {
        { ..model, ok: Bool.False, message: "Choose 1 to 12 blocks." }
    } else if done > blocks or energy > 100 or score > 999999999999 or banked > score or level < 1 or level > 9999 or recovers > 3 {
        { ..model, ok: Bool.False, message: "That saved game state is out of range. Start a fresh schedule." }
    } else {
        next = { ..model, start, work, rest, blocks, done, energy, score, banked, level, recovers, ok: Bool.True, message: "Wall-clock schedule only. No alarms are set." }
        { ..next, message: schedule_message(next) }
    }
}

schedule_message : Model -> Str
schedule_message = |m| {
    if is_won(m) {
        "All ${m.blocks.to_str()} blocks done. Press next for a harder level."
    } else if is_lost(m) {
        "Burned out. Press restart to retry, or undo the last block."
    } else if m.done > 0 or m.level > 1 {
        "Level ${m.level.to_str()}, block ${(m.done + 1).to_str()} of ${m.blocks.to_str()}. Energy ${m.energy.to_str()}/100, score ${m.score.to_str()}."
    } else {
        "Wall-clock schedule only. No alarms are set."
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    next = parse_calc(model, words)
    if !next.ok {
        next
    } else {
        commit(model, next)
    }
}

## Every accepted schedule and game move is committed the same way, so
## history, presets and undo/redo step through moves as well as schedules.
## The committed input is the canonical snapshot, never the alias typed.
commit : Model, Model -> Model
commit = |model, next| {
    cmd = snapshot_body(next)
    summary = summary_line(next)
    committed = Workspace.commit(model.workspace, { input: cmd, summary })
    next_ws = Workspace.record_entry(committed, cmd, cmd, summary)
    { ..next, workspace: next_ws, workspace_view: Calc }
}

## The game: finish every block before energy hits 0. Each block you play
## steady (safe points) or sprint (more points, more drain); between blocks
## the scheduled break restores energy. Drain escalates per block and per
## level, and every third block is a distraction surge. Recover buys energy
## back at a rising points penalty, three times per level at most. Hitting
## 0 energy before the last block is a burnout (lose); finishing the last
## block on empty still wins. Winning unlocks next: a harder schedule at
## the next level, score carried over.
is_won : Model -> Bool
is_won = |m| m.blocks > 0 and m.done >= m.blocks

is_lost : Model -> Bool
is_lost = |m| m.blocks > 0 and m.done < m.blocks and m.energy == 0

sub_floor : U64, U64 -> U64
sub_floor = |a, b| if a > b { a - b } else { 0 }

cap_energy : U64 -> U64
cap_energy = |n| if n > 100 { 100 } else { n }

surge : Model -> U64
surge = |m| if (m.done + 1) % 3 == 0 { 6 } else { 0 }

steady_drain : Model -> U64
steady_drain = |m| 4 + m.work / 5 + m.done * 3 + surge(m) + (if m.level > 13 { 12 } else { m.level - 1 })

sprint_drain : Model -> U64
sprint_drain = |m| steady_drain(m) + 6 + m.work / 10

reject : Model, Str -> Model
reject = |model, message| { ..model, ok: Bool.False, message }

play : Model, Str -> Model
play = |model, command| {
    if command == "steady" {
        do_block(model, Bool.False)
    } else if command == "sprint" {
        do_block(model, Bool.True)
    } else if command == "recover" {
        do_recover(model)
    } else if command == "hint" {
        { ..model, ok: Bool.True, message: hint_text(model), workspace_view: Calc }
    } else if command == "restart" {
        do_restart(model)
    } else {
        do_next(model)
    }
}

no_schedule : Model -> Model
no_schedule = |model| reject(model, "No schedule yet. Try example or focus 09:00 25 5 4.")

do_block : Model, Bool -> Model
do_block = |model, sprinting| {
    if model.blocks == 0 {
        no_schedule(model)
    } else if is_won(model) {
        reject(model, "Already finished. Press next for a harder level, or restart.")
    } else if is_lost(model) {
        reject(model, "Burned out. Press restart to retry, or undo the last block.")
    } else {
        drain = if sprinting { sprint_drain(model) } else { steady_drain(model) }
        pace = if sprinting { "sprint" } else { "steady" }
        spent = sub_floor(model.energy, drain)
        done = model.done + 1
        energy = if done < model.blocks and spent > 0 { cap_energy(spent + model.rest) } else { spent }
        points = (if sprinting { model.work * 15 + 50 } else { model.work * 10 }) + model.done * 25
        bonus = if done == model.blocks { spent * 5 + model.level * 100 } else { 0 }
        note = if done == model.blocks {
            " YOU WIN!"
        } else if energy == 0 {
            " Burned out!"
        } else if surge(model) > 0 {
            " Surge hit."
        } else {
            ""
        }
        next = { ..model, done, energy, score: model.score + points + bonus, ok: Bool.True, message: "Block ${done.to_str()}/${model.blocks.to_str()} ${pace} done: +${(points + bonus).to_str()} pts, energy ${energy.to_str()}/100.${note}" }
        commit(model, next)
    }
}

do_recover : Model -> Model
do_recover = |model| {
    if model.blocks == 0 {
        no_schedule(model)
    } else if is_won(model) {
        reject(model, "Already finished. Press next for a harder level, or restart.")
    } else if is_lost(model) {
        reject(model, "Too late to recover. Press restart to retry, or undo.")
    } else if model.recovers >= 3 {
        reject(model, "No recovers left (3 used). Play steady, undo or restart.")
    } else if model.energy >= 100 {
        reject(model, "Energy already full. Play steady or sprint instead.")
    } else {
        energy = cap_energy(model.energy + 12 + model.rest)
        penalty = 40 * (model.recovers + 1)
        score = if model.score > model.banked + penalty { model.score - penalty } else { model.banked }
        recovers = model.recovers + 1
        next = { ..model, energy, score, recovers, ok: Bool.True, message: "Recovered +${(energy - model.energy).to_str()} energy for -${(model.score - score).to_str()} pts. ${(3 - recovers).to_str()} recovers left." }
        commit(model, next)
    }
}

do_restart : Model -> Model
do_restart = |model| {
    if model.blocks == 0 {
        no_schedule(model)
    } else if model.done == 0 and model.energy == 100 and model.recovers == 0 and model.score == model.banked {
        { ..model, ok: Bool.True, message: "Already at block 1 with full energy.", workspace_view: Calc }
    } else {
        next = { ..model, done: 0, energy: 100, recovers: 0, score: model.banked, ok: Bool.True, message: "Restarted level ${model.level.to_str()}: block 1, energy 100, score ${model.banked.to_str()}." }
        commit(model, next)
    }
}

do_next : Model -> Model
do_next = |model| {
    if !is_won(model) {
        reject(model, "Finish every block first. Next unlocks after a win.")
    } else {
        blocks = if model.blocks < 12 { model.blocks + 1 } else { model.blocks }
        work = if model.blocks < 12 or model.work >= 180 {
            model.work
        } else if model.work > 175 {
            180
        } else {
            model.work + 5
        }
        rest = if model.blocks == 12 and model.work >= 180 and model.rest > 0 { model.rest - 1 } else { model.rest }
        level = model.level + 1
        next = { ..model, blocks, work, rest, level, done: 0, energy: 100, recovers: 0, banked: model.score, ok: Bool.True, message: "Level ${level.to_str()}: ${blocks.to_str()} blocks of ${work.to_str()} min, ${rest.to_str()} min breaks. Score ${model.score.to_str()} carried." }
        commit(model, next)
    }
}

hint_text : Model -> Str
hint_text = |m| {
    if m.blocks == 0 {
        "Hint: try example, or focus 09:00 25 5 4 for a first run."
    } else if is_won(m) {
        "Hint: press next for a harder level, or restart to beat your grade."
    } else if is_lost(m) {
        "Hint: restart this schedule, or undo the block that burned you out."
    } else if m.done + 1 == m.blocks {
        "Hint: last block. Steady finishes it; sprint for bonus if energy allows."
    } else if m.energy <= steady_drain(m) and m.recovers < 3 {
        "Hint: steady drains ${steady_drain(m).to_str()} and would burn you out. Recover first."
    } else if m.energy <= steady_drain(m) {
        "Hint: no recovers left and steady drains ${steady_drain(m).to_str()}. Undo or restart."
    } else if surge(m) > 0 and m.energy <= steady_drain(m) + 10 {
        "Hint: distraction surge on block ${(m.done + 1).to_str()}. Recover or play steady."
    } else if m.energy > sprint_drain(m) + 25 {
        "Hint: energy is high. Sprint block ${(m.done + 1).to_str()} for bonus points."
    } else {
        "Hint: steady block ${(m.done + 1).to_str()} drains ${steady_drain(m).to_str()}; sprint drains ${sprint_drain(m).to_str()}."
    }
}

energy_bar : Model -> Str
energy_bar = |m| "[${Str.join_with(List.repeat("#", m.energy / 10), "")}${Str.join_with(List.repeat("-", 10 - m.energy / 10), "")}]"

grade : Model -> Str
grade = |m| {
    run = sub_floor(m.score, m.banked)
    par = m.blocks * m.work * 10
    if run >= par + m.blocks * 100 {
        "S"
    } else if run >= par + m.blocks * 50 {
        "A"
    } else if run >= par {
        "B"
    } else {
        "C"
    }
}

game_lines : Model -> List(Str)
game_lines = |m| {
    if m.blocks == 0 {
        [
            "Goal: finish every block before energy hits 0. Harder plans score more.",
            "Start with example, or focus 09:00 25 5 4, then steady, sprint, recover.",
        ]
    } else if is_won(m) {
        [
            "YOU WIN! Level ${m.level.to_str()} clear: ${m.done.to_str()}/${m.blocks.to_str()} blocks, grade ${grade(m)}, score ${m.score.to_str()}.",
            "Energy left ${m.energy.to_str()}/100 ${energy_bar(m)}. Press next for level ${(m.level + 1).to_str()}, or restart.",
        ]
    } else if is_lost(m) {
        [
            "BURNED OUT after ${m.done.to_str()} of ${m.blocks.to_str()} blocks. Level ${m.level.to_str()}, score ${m.score.to_str()}.",
            "Press restart to retry this plan, or undo to take back the last block.",
        ]
    } else {
        status = [
            "Level ${m.level.to_str()}  Blocks ${m.done.to_str()}/${m.blocks.to_str()} done  Energy ${m.energy.to_str()}/100 ${energy_bar(m)}  Score ${m.score.to_str()}",
            "Next block ${(m.done + 1).to_str()}: steady drains ${steady_drain(m).to_str()}, sprint drains ${sprint_drain(m).to_str()}, recover ${m.recovers.to_str()}/3 used.",
        ]
        warning = if surge(m) > 0 {
            ["Warning: distraction surge on block ${(m.done + 1).to_str()} (+6 drain)."]
        } else if m.done + 1 < m.blocks and m.energy <= steady_drain(m) {
            ["Warning: the next steady block would burn you out. Recover!"]
        } else if m.energy <= 30 {
            ["Warning: energy low."]
        } else {
            []
        }
        List.concat(status, warning)
    }
}

handle_workspace : Model, List(Str) -> [Handled(Model), NotWorkspace]
handle_workspace = |model, words| WorkspaceView.apply(model, words, { app_id, snapshot: snapshot_body, summary: summary_line, entry: current_entry, restore: apply_snapshot })

summary_line : Model -> Str
summary_line = |model| Commands.arg(calc_lines(model), 0)

apply_snapshot : Model, Workspace.State, Str, Str -> Model
apply_snapshot = |model, next_ws, input, msg| {
    base = { ..reset_fields(model), workspace: next_ws, workspace_view: Calc }
    if input == "" {
        { ..base, ok: Bool.True, message: msg }
    } else {
        loaded = parse_calc(base, Str.split_on(input, " "))
        if loaded.ok {
            { ..loaded, workspace: next_ws, workspace_view: Calc, ok: Bool.True, message: msg }
        } else {
            { ..loaded, workspace: next_ws, workspace_view: Calc }
        }
    }
}

current_entry : Model, Str -> Workspace.Entry
current_entry = |model, cmd| {
    summary = summary_line(model)
    match List.first(Workspace.recent_entries(model.workspace)) {
        Ok(latest) if latest.input == cmd => latest
        _ => { seq: 0, label: cmd, input: cmd, summary }
    }
}

stamp : U64 -> Str
stamp = |n| {
    day = n / 1440
    text = "${RocText.zero_pad((n / 60) % 24, 2)}:${RocText.zero_pad(n % 60, 2)}"
    if day == 0 { text }
    else if day == 1 { "${text} (+1 day)" }
    else { "${text} (+${day.to_str()} days)" }
}

calc_lines : Model -> List(Str)
calc_lines = |m| {
    if m.blocks == 0 or !m.ok {
        []
    } else {
        work = m.work * m.blocks
        rest = m.rest * (m.blocks - 1)
        timeline = List.map_with_index(List.repeat("", m.blocks), |_slot, i| {
            start = m.start + (m.work + m.rest) * i
            "Block ${(i + 1).to_str()} from ${stamp(start)} to ${stamp(start + m.work)}"
        })
        List.concat([
            "Finish at ${stamp(m.start + work + rest)}",
            "Focus for ${work.to_str()} min and rest for ${rest.to_str()} min",
        ], timeline)
    }
}

lines : Model -> List(Str)
lines = |model| {
    if !model.ok {
        []
    } else {
        match model.workspace_view {
            Lines(extra) => extra
            Calc => calc_lines(model)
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
snapshot_body = |m| {
    if m.blocks == 0 {
        ""
    } else if m.done == 0 and m.energy == 100 and m.score == 0 and m.banked == 0 and m.level == 1 and m.recovers == 0 {
        "focus ${stamp(m.start)} ${m.work.to_str()} ${m.rest.to_str()} ${m.blocks.to_str()}"
    } else {
        "focus ${stamp(m.start)} ${m.work.to_str()} ${m.rest.to_str()} ${m.blocks.to_str()} game ${m.done.to_str()} ${m.energy.to_str()} ${m.score.to_str()} ${m.banked.to_str()} ${m.level.to_str()} ${m.recovers.to_str()}"
    }
}

restore_body : Str -> Model
restore_body = |text| if Str.starts_with(text, "focus ") { update(init(0), 1, text) } else { init(0) }

## Oracle: four sessions have three breaks, with no rest after the last.
expect lines(example(init(0))) == [
    "Finish at 10:55",
    "Focus for 100 min and rest for 15 min",
    "Block 1 from 09:00 to 09:25", "Block 2 from 09:30 to 09:55",
    "Block 3 from 10:00 to 10:25", "Block 4 from 10:30 to 10:55",
]
expect lines(restore_body("focus 23:50 10 5 2")) == [
    "Finish at 00:15 (+1 day)", "Focus for 20 min and rest for 5 min",
    "Block 1 from 23:50 to 00:00 (+1 day)", "Block 2 from 00:05 (+1 day) to 00:15 (+1 day)",
]
expect lines(restore_body("focus 00:00 1 120 1")) == [
    "Finish at 00:01", "Focus for 1 min and rest for 0 min", "Block 1 from 00:00 to 00:01",
]
expect stamp(4919) == "09:59 (+3 days)"
expect Commands.arg(lines(restore_body("focus 23:59 180 120 12")), 0) == "Finish at 09:59 (+3 days)"
expect List.all(["focus 1:30 1 0 1", "focus 24:00 1 0 1", "focus 00:60 1 0 1", "focus 00:00 181 0 1", "focus 00:00 1 121 1", "focus 00:00 1 0 13", "focus 00:00 0 0 1", "focus 00:00 1 0 0", "focus 00:00 1 0 3 x"], |text| !restore_body(text).ok)
expect List.all([1, 2, 3, 6, 12], |n| {
    m = restore_body("focus 07:30 25 0 ${n.to_str()}")
    List.len(lines(m)) == n + 2 and restore_body(snapshot_body(m)) == m
})

## Host contract: rejected inputs do not overwrite the last good save.
expect {
    m = update(init(4), 1, "example")
    rejected = update(m, 1, "bad")
    !rejected.ok and lines(rejected) == [] and snapshot_body(rejected) == snapshot_body(m)
    and restore_body(snapshot_body(m)) == m and snapshot_body(update(m, 1, "reset")) == ""
    and Str.contains(records(m), app_id) and Str.contains(stdio_view(m), title)
    and Str.contains(view(m), title) and wants(m) == "{}"
}

## Workspace: presets save/load/list/delete and error paths.
expect {
    m1 = update(init(0), 1, "focus 09:00 25 5 4")
    m2 = update(m1, 1, "preset save morning")
    m3 = update(m2, 1, "focus 14:00 50 10 2")
    listed = update(m3, 1, "presets")
    loaded = update(listed, 1, "preset load morning")
    deleted = update(loaded, 1, "preset del morning")
    empty_list = update(deleted, 1, "presets")
    missing = update(empty_list, 1, "preset load morning")
    m2.ok
    and Commands.arg(lines(listed), 0) == "morning: focus 09:00 25 5 4 (Finish at 10:55)"
    and loaded.ok
    and Commands.arg(lines(loaded), 0) == "Finish at 10:55"
    and deleted.ok
    and lines(empty_list) == []
    and !missing.ok
}

## Workspace: history ring buffer ordering and clear.
expect {
    m1 = update(init(0), 1, "example")
    m2 = update(m1, 1, "focus 14:00 50 10 2")
    hist = update(m2, 1, "history")
    cleared = update(hist, 1, "history clear")
    after_clear = update(cleared, 1, "history")
    List.len(lines(hist)) == 2
    and Str.starts_with(Commands.arg(lines(hist), 0), "#2 focus 14:00 50 10 2")
    and Str.starts_with(Commands.arg(lines(hist), 1), "#1 focus 09:00 25 5 4")
    and cleared.ok
    and lines(after_clear) == []
}

## Workspace: A/B comparison slots and compare view.
expect {
    m1 = update(init(0), 1, "focus 09:00 25 5 4")
    m2 = update(m1, 1, "pin a")
    m3 = update(m2, 1, "focus 14:00 50 10 2")
    m4 = update(m3, 1, "pin b")
    cmp = update(m4, 1, "compare")
    m2.ok and m4.ok and cmp.ok
    and Workspace.has_comparison(m4.workspace)
    and Commands.arg(lines(cmp), 0) == "Slot A: focus 09:00 25 5 4 -> Finish at 10:55"
    and Commands.arg(lines(cmp), 1) == "Slot B: focus 14:00 50 10 2 -> Finish at 15:50"
    and Commands.arg(lines(cmp), 2) == "Status: Different inputs"
}

## Workspace: undo and redo including empty state boundary.
expect {
    m1 = update(init(0), 1, "focus 09:00 25 5 4")
    m2 = update(m1, 1, "focus 14:00 50 10 2")
    u1 = update(m2, 1, "undo")
    u2 = update(u1, 1, "undo")
    u3 = update(u2, 1, "undo")
    r1 = update(u2, 1, "redo")
    r2 = update(r1, 1, "redo")
    r3 = update(r2, 1, "redo")
    lines(u1) == lines(m1)
    and lines(u2) == []
    and snapshot_body(u2) == ""
    and !u3.ok
    and lines(r1) == lines(m1)
    and lines(r2) == lines(m2)
    and !r3.ok
}

## Workspace: CSV, Markdown, JSON, and ID-graph exports plus legacy restore.
expect {
    m1 = update(init(0), 1, "focus 09:00 25 5 4")
    m2 = update(m1, 1, "preset save base")
    m3 = update(m2, 1, "pin a")
    csv = update(m3, 1, "export csv")
    md = update(m3, 1, "export md")
    json = update(m3, 1, "export json")
    graph = update(m3, 1, "export graph")
    legacy = restore_body("focus 09:00 25 5 4")
    Str.contains(Str.join_with(lines(csv), "\n"), "kind,seq,name_or_label,input,summary")
    and Str.contains(Str.join_with(lines(md), "\n"), "## Presets")
    and Str.contains(Commands.arg(lines(json), 0), "\"schema\":\"id.utility-workspace/v1\"")
    and Str.contains(Str.join_with(lines(graph), "\n"), "id.utility/v1:focus-blocks:preset:base")
    and Commands.arg(lines(legacy), 0) == "Finish at 10:55"
    and snapshot_body(legacy) == "focus 09:00 25 5 4"
}

## Game: steady playthrough of the example wins, next escalates, restart
## returns to the banked score. Drains 9/12/21(surge)/18, breaks +5.
expect {
    m0 = update(init(0), 1, "example")
    m1 = update(m0, 1, "steady")
    m2 = update(m1, 1, "steady")
    m3 = update(m2, 1, "steady")
    won = update(m3, 1, "steady")
    level2 = update(won, 1, "next")
    moved = update(level2, 1, "steady")
    restarted = update(moved, 1, "restart")
    m1.energy == 96 and m1.score == 250
    and m2.energy == 89 and m2.score == 525
    and m3.energy == 73 and m3.score == 825
    and is_won(won) and won.energy == 55 and won.score == 1525
    and Str.contains(view(won), "YOU WIN! Level 1 clear: 4/4 blocks, grade S, score 1525.")
    and snapshot_body(level2) == "focus 09:00 25 5 5 game 0 100 1525 1525 2 0"
    and Str.contains(view(level2), "Level 2  Blocks 0/5 done")
    and moved.score > 1525
    and restarted.done == 0 and restarted.energy == 100 and restarted.score == 1525
    and snapshot_body(restarted) == snapshot_body(level2)
}

## Game: arrow/WASD aliases canonicalise; sprint scores more, recover buys
## energy at a points penalty, left is the workspace undo.
expect {
    m0 = update(init(0), 1, "example")
    m1 = update(m0, 1, "right")
    m2 = update(m1, 1, "up")
    m3 = update(m2, 1, "down")
    undone = update(m3, 1, "left")
    redone = update(undone, 1, "redo")
    m1.done == 1 and m1.energy == 96 and m1.score == 250
    and m2.done == 2 and m2.energy == 81 and m2.score == 700
    and m3.done == 2 and m3.energy == 98 and m3.score == 660 and m3.recovers == 1
    and snapshot_body(m3) == "focus 09:00 25 5 4 game 2 98 660 0 1 1"
    and snapshot_body(undone) == snapshot_body(m2)
    and snapshot_body(redone) == snapshot_body(m3)
}

## Game: an unsustainable plan burns out (lose), hint warns first, further
## blocks are rejected without touching the save, restart restores pristine.
expect {
    m0 = update(init(0), 1, "focus 09:00 180 0 12")
    m1 = update(m0, 1, "steady")
    m2 = update(m1, 1, "steady")
    hinted = update(m2, 1, "hint")
    lost = update(hinted, 1, "steady")
    rejected = update(lost, 1, "sprint")
    restarted = update(lost, 1, "restart")
    m1.energy == 60 and m2.energy == 17
    and Str.contains(hinted.message, "Recover first")
    and is_lost(lost) and lost.done == 3 and lost.energy == 0
    and Str.contains(view(lost), "BURNED OUT after 3 of 12 blocks")
    and !rejected.ok and snapshot_body(rejected) == snapshot_body(lost)
    and restarted.done == 0 and restarted.energy == 100 and restarted.score == 0
    and snapshot_body(restarted) == "focus 09:00 180 0 12"
}

## Game: mid-game snapshot roundtrips, legacy snapshot stays pristine,
## out-of-range saved states are rejected, button row is in the view text.
expect {
    m0 = update(init(0), 1, "example")
    m1 = update(update(m0, 1, "steady"), 1, "steady")
    restored = restore_body(snapshot_body(m1))
    snapshot_body(m1) == "focus 09:00 25 5 4 game 2 89 525 0 1 0"
    and snapshot_body(restored) == snapshot_body(m1)
    and restored.done == 2 and restored.energy == 89 and restored.score == 525
    and Str.contains(view(restored), "Blocks 2/4 done")
    and snapshot_body(restore_body("focus 09:00 25 5 4")) == "focus 09:00 25 5 4"
    and !restore_body("focus 09:00 25 5 4 game 9 100 0 0 1 0").ok
    and !restore_body("focus 09:00 25 5 4 game 1 101 0 0 1 0").ok
    and Str.contains(view(m1), "[steady] [sprint] [recover] [hint] [next] [restart] [undo] [example] [reset]")
    and Str.count_utf8_bytes(button_row) <= 78
    and Str.contains(stdio_view(m1), button_row)
}

## Game: hint reads the position; locked or pointless moves are rejected
## with feedback and leave the save untouched.
expect {
    idle = update(init(0), 1, "steady")
    m0 = update(init(0), 1, "example")
    hinted = update(m0, 1, "hint")
    locked = update(m0, 1, "next")
    full = update(m0, 1, "recover")
    !idle.ok and Str.contains(idle.message, "No schedule yet")
    and hinted.ok and Str.contains(hinted.message, "Sprint block 1")
    and snapshot_body(hinted) == snapshot_body(m0)
    and !locked.ok and Str.contains(locked.message, "unlocks after a win")
    and snapshot_body(locked) == snapshot_body(m0)
    and !full.ok and Str.contains(full.message, "already full")
    and snapshot_body(full) == snapshot_body(m0)
}
