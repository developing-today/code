# Cistern Keep. The distributor can pass six units per night, split
# evenly. Unused shares stay upstream, where only two units can wait.
import lib.RocNum
import lib.RocText
import primitives.Cohort

Model : {
    shift : U64,
    # Difficulty 0-4: that many districts start one unit short, so
    # the spill slack shrinks 4 -> 0. Relief (after a loss at level
    # 0) instead starts one district one unit up, grade capped at A.
    # Level and relief never combine. Attempt salts the schedule:
    # every reset/next advances it, rotating the festival offset,
    # the festival rotation pattern, and which districts start
    # short/up, so a restart never replays the identical board.
    level : U64,
    relief : U64,
    attempt : U64,
    # Priced hints: each hint adds hint_cost debt, deducted from
    # the score. Hints/debt survive reset, quit, a loss and its
    # easing/retry, and restore; only a win settles the tab.
    hints : U64,
    debt : U64,
    pos : U64,
    gates : U64,
    tanks : List(U64),
    basin : U64,
    night : U64,
    rain : U64,
    spilled : U64,
    drawn : U64,
    phase : Str,
    dry : Str,
    journal : Str,
    show_help : Bool,
    # Transient feedback: last-night summary, hint, or a refusal.
    # Never in the snapshot; advance summaries are rebuilt exactly
    # by restore replay, hints/refusals restore blank-ish (the
    # replayed advance summary), like show_help.
    note : Str,
    # Transient reset guard: a mid-season reset must be sent twice,
    # so one stray press cannot wipe a run. Never in the snapshot;
    # a restored game always starts disarmed.
    reset_armed : Bool,
    difficulty : Str,
}

Game := {}.{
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
}

hint_cost : U64
hint_cost = 5

hint_limit : U64
hint_limit = 20

# One fresh season. Legacy init(seed) is exactly start_season with
# level/relief/attempt/hints all zero, so old seeds and C1 saves
# behave byte-identically.
start_season : U64, U64, U64, U64, U64 -> Model
start_season = |shift, level, relief, attempt, hints| {
    shift: shift % 4, level: level, relief: relief, attempt: attempt % 100,
    hints: hints, debt: hint_cost * hints,
    pos: 0, gates: 0,
    tanks: List.map(sites, |p|
        if relief == 1 and p == attempt % 4 { 5 }
        else if (p + 4 - attempt % 4) % 4 < level { 3 }
        else { 4 }
    ),
    basin: 0, night: 0, rain: 0, spilled: 0, drawn: 0,
    phase: "in_progress", dry: "", journal: "", show_help: Bool.False, note: "",
    reset_armed: Bool.False,
    difficulty: "normal",
}

init : U64 -> Model
init = |seed| start_season(seed, 0, 0, 0, 0)

sites : List(U64)
sites = [0, 1, 2, 3]

name : U64 -> Str
name = |p| if p == 0 { "Mill" } else if p == 1 { "Port" } else if p == 2 { "Hall" } else { "Farm" }

amount : List(U64), U64 -> U64
amount = |values, p| match List.get(values, p) {
    Ok(n) => n
    Err(_) => 0
}

total : List(U64) -> U64
total = |values| List.fold(values, 0, |acc, v| acc + v)

bit : U64 -> U64
bit = |p| if p == 0 { 1 } else if p == 1 { 2 } else if p == 2 { 4 } else { 8 }

opened : U64, U64 -> Bool
opened = |gates, p| (gates / bit(p)) % 2 == 1

# The extra ration rotates through all four districts every four
# nights, irrespective of seed. Attempt 0 keeps the legacy rotation;
# later attempts rotate the pattern itself, so a memorised tape for
# one attempt does not replay on the next.
busy : Model, U64 -> U64
busy = |m, night| {
    pattern =
        if m.attempt % 3 == 0 { [1, 3, 2, 0] }
        else if m.attempt % 3 == 1 { [1, 0, 2, 3] }
        else { [1, 2, 3, 0] }
    amount(pattern, (m.shift + night) % 4)
}

need : Model, U64 -> U64
need = |m, p|
    if m.phase != "in_progress" { 0 }
    else if p == busy(m, m.night) { 2 }
    else { 1 }

weather : Model -> U64
weather = |m|
    if m.phase != "in_progress" or m.night >= 8 { 0 }
    else if m.night % 2 == 0 { 8 }
    else { 4 }

# All transfers use the same pre-flow levels. A blocked outlet
# leaves its share in the basin instead of favoring a later site.
route : Model -> List(U64)
route = |m| {
    count = List.fold(sites, 0, |n, p| if opened(m.gates, p) { n + 1 } else { n })
    share = if count == 0 { 0 } else { RocNum.min_u64(6, m.basin) / count }
    List.map(sites, |p|
        if opened(m.gates, p) { RocNum.min_u64(share, 9 - amount(m.tanks, p)) } else { 0 }
    )
}

mask_text : U64 -> Str
mask_text = |n| RocText.zero_pad(n, 2)

# At sundown rain enters, the gates route water, the basin spills,
# then all districts draw together, even on the losing night.
advance : Model -> Model
advance = |m| {
    rain = weather(m)
    supply = m.basin + rain
    flow = route({ ..m, basin: supply })
    left = supply - total(flow)
    basin = RocNum.min_u64(2, left)
    levels = List.map(sites, |p| amount(m.tanks, p) + amount(flow, p))
    draws = List.map(sites, |p| RocNum.min_u64(need(m, p), amount(levels, p)))
    tanks = List.map(sites, |p| amount(levels, p) - amount(draws, p))
    dry = List.fold(sites, "", |first, p|
        if first == "" and amount(draws, p) < need(m, p) { name(p) } else { first }
    )
    night = m.night + 1
    phase = if dry != "" { "dry" } else if night == 12 { "survived" } else { "in_progress" }
    spilled = left - basin
    note =
        if dry != "" { "Night ${night.to_str()}: rain +${rain.to_str()}, drew ${total(draws).to_str()}, spilled ${spilled.to_str()}. ${dry} went dry." }
        else if phase == "survived" { "Night 12: drew ${total(draws).to_str()}. Every district paid - keep saved!" }
        else { "Night ${night.to_str()} done: rain +${rain.to_str()}, drew ${total(draws).to_str()}, spilled ${spilled.to_str()} (+10 pts). Festival moves to ${name(busy(m, night))}." }
    {
        ..m,
        tanks: tanks, basin: basin, night: night, rain: m.rain + rain,
        spilled: m.spilled + spilled, drawn: m.drawn + total(draws),
        dry: dry, phase: phase, journal: "${m.journal}${mask_text(m.gates)}",
        note: note,
    }
}

# Arrow glyphs / words from on-screen buttons normalize to tape keys.
# Word commands, text-box words and Quake-terminal commands are all
# the same commands; keys work in either case. Bracketed labels do
# not normalize: typing [x] is junk and ERRORs, even though [x] is
# how the button row declares the x button.
normalize : Str -> Str
normalize = |raw_key| {
    key = RocText.lowercase(Str.trim(raw_key))
    if key == "^" or key == "up" or key == "arrowup" { "w" }
    else if key == "<" or key == "left" or key == "arrowleft" { "a" }
    else if key == "v" or key == "down" or key == "arrowdown" { "s" }
    else if key == ">" or key == "right" or key == "arrowright" { "d" }
    else if key == "gate" or key == "toggle" or key == "toggle gate" or key == "enter" or key == "return" or key == "space" or key == "x gate" or raw_key == " " { "x" }
    else if key == "night" or key == "advance" or key == "advance night" or key == "commit" or key == "commit night" or key == "end night" or key == "end turn" or key == "next night" or key == "z next night" { "z" }
    else if key == "hint" or key == "tip" { "hint" }
    else if key == "quit" or key == "q" or key == "exit" or key == "forfeit" { "quit" }
    else if key == "restart" or key == "retry" { "reset" }
    else if key == "new" or key == "new game" or key == "play again" { "next" }
    else { key }
}

# A surviving town drew 60 units; what remains stored is the slack
# (4 at level 0, one less per level, 5 on relief) minus spill. The
# season maximum is therefore 224 - level + relief, and the net
# score is that maximum minus spill minus hint debt (floored at 0).
max_score : Model -> U64
max_score = |m| 224 - m.level + m.relief

score : Model -> U64
score = |m| {
    base = 10 * m.night + (if m.phase == "survived" { 100 + total(m.tanks) + m.basin } else { 0 })
    if base > m.debt { base - m.debt } else { 0 }
}

# Grade by deficit (spill + hint debt) from the season maximum, so
# every band is reachable in a win: S flawless, A one unit spilled
# (or a flawless relief season, capped), B a few spilled, C one
# hint, D two hints, E four-plus hints; F is dry or forfeited.
grade : Model -> Str
grade = |m| {
    deficit = m.spilled + m.debt
    if m.phase == "dry" or m.phase == "forfeit" { "F" }
    else if deficit == 0 and m.relief == 0 { "S" }
    else if deficit <= 1 { "A" }
    else if deficit <= 4 { "B" }
    else if deficit <= 9 { "C" }
    else if deficit <= 19 { "D" }
    else { "E" }
}

open_count : Model -> U64
open_count = |m| List.fold(sites, 0, |n, p| if opened(m.gates, p) { n + 1 } else { n })

# Districts that cannot pay tonight under the pending gate settings.
danger_names : Model -> Str
danger_names = |m| {
    flow = route({ ..m, basin: m.basin + weather(m) })
    List.fold(sites, "", |acc, p|
        if amount(m.tanks, p) + amount(flow, p) < need(m, p) {
            if acc == "" { name(p) } else { "${acc}, ${name(p)}" }
        } else { acc }
    )
}

# Draws a district still owes from tonight through night twelve.
remaining_need : Model, U64 -> U64
remaining_need = |m, p|
    List.fold([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11], 0, |acc, n|
        if n >= m.night { acc + (if busy(m, n) == p { 2 } else { 1 }) } else { acc }
    )

# Districts whose tank alone cannot cover the remaining draws, and
# by how much in total. In the drought the basin is the only inflow
# left, so a shortfall larger than the basin is mathematically lost,
# and a shortfall split across two districts needs both gates open
# (one gate alone would strand the other district).
short_names : Model -> Str
short_names = |m|
    List.fold(sites, "", |acc, p|
        if amount(m.tanks, p) < remaining_need(m, p) {
            if acc == "" { name(p) } else { "${acc}, ${name(p)}" }
        } else { acc }
    )

short_count : Model -> U64
short_count = |m|
    List.fold(sites, 0, |n, p|
        if amount(m.tanks, p) < remaining_need(m, p) { n + 1 } else { n }
    )

shortfall : Model -> U64
shortfall = |m|
    List.fold(sites, 0, |acc, p|
        if amount(m.tanks, p) < remaining_need(m, p) {
            acc + (remaining_need(m, p) - amount(m.tanks, p))
        } else { acc }
    )

# Only sold mid-season (terminal hint is an ERROR): the exact
# resting district / drought routing is what the debt pays for.
hint_text : Model -> Str
hint_text = |m|
    if danger_names(m) != "" { "Hint: ${danger_names(m)} cannot pay tonight. Open the danger gate(s) first and rest a district that can pay - fewer open gates means a bigger share each (three open carry 2 each, two open carry 3 each)." }
    else if m.night >= 8 {
        if shortfall(m) == 0 { "Hint: drought math checks out - every tank covers its remaining draws. Commit the night and ride it out." }
        else if shortfall(m) > m.basin { "Hint: ${short_names(m)} cannot cover the remaining drought draws - short ${shortfall(m).to_str()} unit(s) with only ${m.basin.to_str()} in the basin and no rain left. This schedule is lost - reset (twice) and stock 5+ everywhere by night 9." }
        else if short_count(m) == 2 and shortfall(m) == 2 { "Hint: ${short_names(m)} are each short for the drought. Open both their gates and no others, so the basin's ${m.basin.to_str()} units split 1 each, then commit." }
        else if short_count(m) == 1 { "Hint: ${short_names(m)} is short for the drought. Open only its gate so the basin's ${m.basin.to_str()} unit(s) route there, then commit." }
        else { "Hint: ${short_names(m)} cannot cover the remaining drought draws and the basin cannot split to cover them all. This schedule is lost - reset (twice) and stock 5+ everywhere by night 9." }
    } else {
        rest = busy(m, m.night + 3)
        if open_count(m) == 3 and !opened(m.gates, rest) { "Hint: textbook setup - three gates open, ${name(rest)} resting before tonight's festival at ${name(busy(m, m.night))}. Commit the night; aim for 5+ in every tank by night 9." }
        else { "Hint: open three gates and rest ${name(rest)}, the district just before tonight's festival at ${name(busy(m, m.night))} in the rotation. Three open gates carry 2 each; four carry only 1 each." }
    }

# Junk or inapplicable input: loud ERROR, and only the transient
# note changes - puzzle state, help, an armed reset and the snapshot
# are all untouched. Notes never echo input, so a typed bracket
# label cannot forge a second button row in the view.
error : Model, Str -> Model
error = |m, msg| { ..m, note: "ERROR: ${msg}" }

forfeit_note : Model -> Str
forfeit_note = |m|
    "Forfeit recorded as a loss on night ${m.night.to_str()}/12, grade F, hint debt ${m.debt.to_str()} still owed. next eases the level; reset retries this level on a rotated schedule."

# Every fresh season after the first rotates the schedule (shift and
# attempt both advance), so reset/next never replay the same board.
rotated : Model, U64, U64, U64 -> Model
rotated = |m, level, relief, hints|
    start_season(m.shift + 1, level, relief, m.attempt + 1, hints)

# next after a win escalates (relief clears to level 0, then levels
# 1-4 start one more district short; level 4 is the cap) and
# settles the hint tab. next after a loss/forfeit eases one level
# (level 0 eases to a relief season) and the tab carries over.
next_season : Model -> Model
next_season = |m|
    if m.phase == "survived" {
        if m.relief == 1 { rotated(m, 0, 0, 0) }
        else { rotated(m, RocNum.min_u64(4, m.level + 1), 0, 0) }
    } else if m.level > 0 {
        rotated(m, m.level - 1, 0, m.hints)
    } else {
        rotated(m, 0, 1, m.hints)
    }

# reset retries the same level/relief on a rotated schedule. The
# hint tab carries unless the season was won (already settled).
reset_season : Model -> Model
reset_season = |m| {
    hints = if m.phase == "survived" { 0 } else { m.hints }
    rotated(m, m.level, m.relief, hints)
}

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
        }
    } else {
        { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
    }
}

id_cohort_base_update : Model, U64, Str -> Model
id_cohort_base_update = |m, _pid, raw_key| {
    key = normalize(raw_key)
    unknown =
        if m.phase == "in_progress" { "Unknown command. Buttons list what fires: select, x gate, z night, hint, quit, help, reset." }
        else { "Unknown command. Season over: next, reset, or help." }
    # Moving keeps a hint on screen while you navigate to act on it;
    # toggling a gate acts on it, so a hint note goes stale and
    # clears. An armed-reset warning or an ERROR clears on the next
    # valid command (junk preserves both, changing nothing).
    move_note = if m.reset_armed or Str.starts_with(m.note, "ERROR:") { "" } else { m.note }
    toggle_note =
        if m.reset_armed or Str.starts_with(m.note, "ERROR:") or Str.contains(m.note, "Hint:") { "" }
        else { m.note }
    pristine = m.phase == "in_progress" and m.night == 0 and m.hints == 0 and m.gates == 0 and m.pos == 0
    # Host JSON payloads are not player commands: stay silent and
    # leave even an armed reset untouched. Everything else that is
    # junk, bracketed, empty or inapplicable is an ERROR below.
    if Str.contains(key, "{") { m }
    else if key == "reset" {
        if m.phase == "in_progress" and m.night > 0 and !m.reset_armed {
            { ..m, reset_armed: Bool.True, show_help: Bool.False, note: "Reset armed: night ${m.night.to_str()}/12 and score ${score(m).to_str()} would be lost, hint debt ${m.debt.to_str()} carries, and the schedule rotates. Send reset again to restart at this level, or any other valid command to keep playing." }
        } else if pristine {
            start_season(m.shift, m.level, m.relief, m.attempt, m.hints)
        } else {
            reset_season(m)
        }
    }
    else if key == "help" or key == "?" { { ..m, show_help: !m.show_help, reset_armed: Bool.False, note: move_note } }
    else if key == "hint" and m.phase != "in_progress" {
        error(m, "Season over: hints are sold mid-season only. Send next or reset.")
    }
    else if key == "hint" and m.hints >= hint_limit {
        error(m, "Hint limit reached: debt ${m.debt.to_str()} already owed. Win a season to settle it.")
    }
    else if key == "hint" {
        hinted = { ..m, hints: m.hints + 1, debt: m.debt + hint_cost, show_help: Bool.False, reset_armed: Bool.False }
        { ..hinted, note: "${hint_text(m)} (Hint debt +${hint_cost.to_str()}, total ${hinted.debt.to_str()}; survives reset/quit/loss, settled by a win.)" }
    }
    else if key == "next" and m.phase != "in_progress" { next_season(m) }
    else if key == "next" {
        error(m, "next is for after night 12, a dry tank, or a forfeit - finish this season, quit, or reset (twice mid-season).")
    }
    else if key == "quit" and m.phase == "in_progress" {
        { ..m, phase: "forfeit", show_help: Bool.False, reset_armed: Bool.False, note: forfeit_note(m) }
    }
    else if key == "quit" {
        error(m, "Season over: nothing to forfeit. Send next or reset.")
    }
    else if key == "undo" {
        error(m, "No undo: gates retoggle freely before you commit a night.")
    }
    else if m.phase != "in_progress" {
        if key == "w" or key == "a" or key == "s" or key == "d" or key == "x" or key == "z" {
            error(m, "Season over: gates and nights no longer move. Send next, reset, or help.")
        } else {
            error(m, unknown)
        }
    }
    else if key == "w" and m.pos >= 2 { { ..m, pos: m.pos - 2, show_help: Bool.False, reset_armed: Bool.False, note: move_note } }
    else if key == "s" and m.pos < 2 { { ..m, pos: m.pos + 2, show_help: Bool.False, reset_armed: Bool.False, note: move_note } }
    else if key == "a" and m.pos % 2 == 1 { { ..m, pos: m.pos - 1, show_help: Bool.False, reset_armed: Bool.False, note: move_note } }
    else if key == "d" and m.pos % 2 == 0 { { ..m, pos: m.pos + 1, show_help: Bool.False, reset_armed: Bool.False, note: move_note } }
    else if key == "w" or key == "a" or key == "s" or key == "d" {
        error(m, "Edge of the panel: no district that way from ${name(m.pos)}. Selection stays on ${name(m.pos)}.")
    }
    else if key == "x" {
        gates = if opened(m.gates, m.pos) { m.gates - bit(m.pos) } else { m.gates + bit(m.pos) }
        { ..m, gates: gates, show_help: Bool.False, reset_armed: Bool.False, note: toggle_note }
    }
    else if key == "z" { { ..advance(m), show_help: Bool.False, reset_armed: Bool.False } }
    else { error(m, unknown) }
}

gate : Model, List(U64), U64 -> Str
gate = |m, flow, p| {
    symbol = if opened(m.gates, p) { "v" } else { "-" }
    mark = if p == m.pos { "*${symbol}*" } else { " ${symbol} " }
    fest = if m.phase == "in_progress" and p == busy(m, m.night) { "*" } else { "" }
    level = amount(m.tanks, p) + amount(flow, p)
    after = level - RocNum.min_u64(need(m, p), level)
    "${mark} ${name(p)}${fest} +${amount(flow, p).to_str()} -${need(m, p).to_str()} =${after.to_str()}"
}

gauge : U64 -> Str
gauge = |n| {
    bar = List.fold([0, 1, 2, 3, 4, 5, 6, 7, 8], "", |s, i|
        if i < n { "${s}~" } else { "${s}." }
    )
    "    ${bar} ${n.to_str()}"
}

view : Model -> Str
view = |m| {
    rain = weather(m)
    flow = if m.phase == "in_progress" { route({ ..m, basin: m.basin + rain }) } else { [0, 0, 0, 0] }
    relief_text = if m.relief == 1 { " relief (grade capped A)" } else { "" }
    title = "CISTERN KEEP   Level ${(m.level + 1).to_str()}/5${relief_text}   Attempt ${(m.attempt + 1).to_str()}   ${m.night.to_str()}/12 nights"
    goal = "GOAL: pay every district for 12 nights. Rain stops after night 8 - stock 5+ in every tank for the drought. A win raises the level (districts start shorter); a loss eases it."
    festival = if m.phase == "in_progress" { "Festival tonight: ${name(busy(m, m.night))} (draws 2)" } else { "Season over" }
    left = m.basin + rain - total(flow)
    basin_tomorrow = RocNum.min_u64(2, left)
    spill_tonight = left - basin_tomorrow
    basin_text =
        if m.phase == "in_progress" { "Basin ${m.basin.to_str()}/2 -> ${basin_tomorrow.to_str()} tomorrow" }
        else { "Basin ${m.basin.to_str()}/2" }
    spill_text = "Spilled ${m.spilled.to_str()}"
    header = "Rain +${rain.to_str()}   ${basin_text}   ${spill_text}   ${festival}"
    row = |p| {
        gates = "${gate(m, flow, p)}    ${gate(m, flow, p + 1)}"
        bars = "${gauge(amount(m.tanks, p))}   ${gauge(amount(m.tanks, p + 1))}"
        "${gates}\n${bars}"
    }
    danger = danger_names(m)
    low_stock = List.fold(sites, "", |acc, p|
        if amount(m.tanks, p) < 5 {
            if acc == "" { name(p) } else { "${acc}, ${name(p)}" }
        } else { acc }
    )
    stored = total(m.tanks) + m.basin
    owed = 5 * (12 - m.night)
    # Help is its own line below: it must never mask a verdict, a
    # DANGER, or a warning. Win/lose-relevant warnings (drought
    # shortfall, low stock) outrank the grade-only spill warning,
    # and low stock plus spill are reported together, not either/or.
    report =
        if m.phase == "dry" { "YOU LOSE - ${m.dry} went dry on night ${m.night.to_str()}. Final score ${score(m).to_str()}/${max_score(m).to_str()}, grade ${grade(m)}. next eases the level; reset retries this level on a rotated schedule." }
        else if m.phase == "forfeit" { "YOU LOSE - forfeited on night ${m.night.to_str()}. Final score ${score(m).to_str()}/${max_score(m).to_str()}, grade ${grade(m)}. next eases the level; reset retries this level on a rotated schedule." }
        else if m.phase == "survived" { "YOU WIN - keep saved! Final score ${score(m).to_str()}/${max_score(m).to_str()}, grade ${grade(m)} (${m.spilled.to_str()} spilled, hint debt ${m.debt.to_str()}). next raises the level; reset retries this level on a rotated schedule." }
        else if danger != "" { "DANGER: ${danger} cannot pay tonight - open the danger gate(s) and rest another district!" }
        else if m.night >= 8 and shortfall(m) > m.basin { "DOOMED: ${short_names(m)} short ${shortfall(m).to_str()} unit(s) for the remaining draws with only ${m.basin.to_str()} in the basin - no rain is coming. Stored ${stored.to_str()}, still owed ${owed.to_str()}. Reset (twice) to retry, or play it out." }
        else if m.night >= 8 and shortfall(m) > 0 { "WARNING: ${short_names(m)} short ${shortfall(m).to_str()} unit(s) for the drought - route the basin's ${m.basin.to_str()} unit(s) there tonight. Stored ${stored.to_str()}, still owed ${owed.to_str()}." }
        else if m.night == 11 { "Final night! Pay all four draws. Stored ${stored.to_str()}, still owed ${owed.to_str()}." }
        else if m.night >= 8 { "DROUGHT: no more rain - ${(12 - m.night).to_str()} night(s) left on stored water. Stored ${stored.to_str()}, still owed ${owed.to_str()}. Festival tonight at ${name(busy(m, m.night))}." }
        else if m.night >= 6 and low_stock != "" and spill_tonight > 0 { "WARNING: ${low_stock} below drought stock (5 by night 9), and ${spill_tonight.to_str()} unit(s) will spill tonight. Wet nights left: ${(8 - m.night).to_str()}. Next double draw at ${name(busy(m, m.night + 1))}." }
        else if m.night >= 6 and low_stock != "" { "WARNING: ${low_stock} below drought stock (5 by night 9). Wet nights left: ${(8 - m.night).to_str()}. Next double draw at ${name(busy(m, m.night + 1))}." }
        else if spill_tonight > 0 { "WARNING: ${spill_tonight.to_str()} unit(s) will spill tonight. Spill and hint debt are the only things between you and the season maximum." }
        else { "Wet season: rain through night 8, then drought. Next double draw at ${name(busy(m, m.night + 1))}." }
    danger_line =
        if m.phase == "dry" { "DANGER: ${m.dry} went dry - season lost." }
        else if m.phase == "forfeit" { "DANGER: forfeited - season lost." }
        else if m.phase == "survived" { "DANGER: none - keep saved." }
        else if danger != "" { "DANGER: ${danger} cannot pay tonight - open the danger gate(s) and rest another district!" }
        else if m.night >= 8 and shortfall(m) > m.basin { "DANGER: drought shortfall ${shortfall(m).to_str()} unit(s) with only ${m.basin.to_str()} in the basin - no rain is coming." }
        else if m.night >= 8 and shortfall(m) > 0 { "DANGER: ${short_names(m)} short ${shortfall(m).to_str()} unit(s) for the drought - route the basin there tonight." }
        else { "DANGER: none tonight." }
    score_line = "SCORE: ${score(m).to_str()}/${max_score(m).to_str()} (spilled ${m.spilled.to_str()}, hint debt ${m.debt.to_str()} from ${m.hints.to_str()} hint(s))"
    grade_line =
        if m.phase == "in_progress" { "GRADE: ${grade(m)} pace (spill + hint debt against the season maximum)" }
        else { "GRADE: ${grade(m)} (final)" }
    help_line =
        if m.show_help { "Help: turn-based puzzle. Rain enters, open gates split up to 6 evenly, basin holds 2, then districts draw (festival draws 2). Stock 5+ each before the drought. Hint costs ${hint_cost.to_str()} debt, which survives reset/quit/loss and is settled by a win; quit forfeits as a loss; reset twice mid-season restarts this level on a rotated schedule; next after the end escalates after a win and eases after a loss. Send ? to close.\n" }
        else { "" }
    note_line = if m.note == "" { "" } else { "${m.note}\n" }
    rules = "+in -draw =after   v open   - shut   * festival (draws 2)   *v* selected\nSplit up to 6 evenly. Tanks hold 9. Three open gates carry 2 each."
    controls = "Controls: w/a/s/d or arrows select, x gate, z night, hint (${hint_cost.to_str()} debt), quit, ? help, reset, next (after the end)"
    # Verbatim state-aware button row for the host default-controls
    # deck / text box / Quake terminal: each bracketed token is the
    # exact command that fires right now (edge-blocked directions
    # and a capped hint are omitted), square brackets appear nowhere
    # else in the view, and typing a bracketed token is junk.
    up_button = if m.pos >= 2 { "[w] " } else { "" }
    left_button = if m.pos % 2 == 1 { "[a] " } else { "" }
    down_button = if m.pos < 2 { "[s] " } else { "" }
    right_button = if m.pos % 2 == 0 { "[d] " } else { "" }
    hint_button = if m.hints < hint_limit { "[hint] " } else { "" }
    buttons =
        if m.phase == "in_progress" { "Buttons: ${up_button}${left_button}${down_button}${right_button}[x] [z] ${hint_button}[quit] [help] [reset]" }
        else { "Buttons: [next] [reset] [help]" }
    "${title}\n${goal}\n${header}\n${row(0)}\n${row(2)}\n${danger_line}\n${score_line}\n${grade_line}\n${report}\n${help_line}${note_line}${rules}\n${controls}\n${buttons}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_scale_records_score(id_raw_records(m), m.difficulty), Cohort.cohort_for_difficulty(m.difficulty))

id_scale_records_score : Str, Str -> Str
id_scale_records_score = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        id_scale_json_u64_all(raw, "\"score\":", d, "")
    }
}

id_scale_json_u64_all : Str, Str, Str, Str -> Str
id_scale_json_u64_all = |remaining, needle, difficulty, acc|
    match Str.split_first(remaining, needle) {
        Err(_) => "${acc}${remaining}"
        Ok(parts) => {
            after = Str.trim_start(parts.after)
            after_bytes = Str.to_utf8(after)
            parsed = id_scan_u64_digits(after_bytes, 0, 0)
            if parsed.digits == 0 {
                id_scale_json_u64_all(parts.after, needle, difficulty, "${acc}${parts.before}${needle}")
            } else {
                scaled = Cohort.difficulty_score_bonus(parsed.value, difficulty)
                rest_str = match Str.from_utf8(List.drop_first(after_bytes, parsed.digits)) {
                    Ok(s) => s
                    Err(_) => ""
                }
                id_scale_json_u64_all(rest_str, needle, difficulty, "${acc}${parts.before}${needle}${U64.to_str(scaled)}")
            }
        }
    }

id_scan_u64_digits : List(U8), U64, U64 -> { value : U64, digits : U64 }
id_scan_u64_digits = |bytes, idx, acc|
    match List.get(bytes, idx) {
        Err(_) => { value: acc, digits: idx }
        Ok(b) =>
            if b >= 48 and b <= 57 {
                digit = (b - 48).to_u64()
                next_acc = if acc > 1844674407370955160 { acc } else { acc * 10 + digit }
                id_scan_u64_digits(bytes, idx + 1, next_acc)
            } else {
                { value: acc, digits: idx }
            }
    }


id_raw_records : Model -> Str
id_raw_records = |m| {
    pts = score(m)
    summary = "Cistern Keep ${m.phase} after ${m.night.to_str()} nights, ${m.drawn.to_str()} drawn"
    result = "{\"app_id\":\"cistern-keep\",\"result_kind\":\"completion\",\"players\":[\"keeper\"],\"score\":${pts.to_str()},\"outcome\":\"${m.phase}\",\"summary\":\"${summary}\"}"
    levels = "\"mill\":${amount(m.tanks, 0).to_str()},\"port\":${amount(m.tanks, 1).to_str()},\"hall\":${amount(m.tanks, 2).to_str()},\"farm\":${amount(m.tanks, 3).to_str()}"
    ledger = "\"basin\":${m.basin.to_str()},\"rain\":${m.rain.to_str()},\"spilled\":${m.spilled.to_str()},\"drawn\":${m.drawn.to_str()},\"level\":${m.level.to_str()},\"relief\":${m.relief.to_str()},\"attempt\":${m.attempt.to_str()},\"hints\":${m.hints.to_str()},\"debt\":${m.debt.to_str()},\"grade\":\"${grade(m)}\""
    "{\"night\":${m.night.to_str()},\"gates\":${m.gates.to_str()},\"dry\":\"${m.dry}\",${levels},${ledger},\"app_result\":${result}}"
}

# Legacy C1: weather offset, cursor, two digits per committed mask
# and the pending setting. It is still emitted whenever the season
# is legacy-representable (level/relief/attempt/hints zero, not
# forfeited), so legacy saves restore and re-encode byte-identically.
# C2 is additive for the new state: shift, cursor, level, relief,
# attempt (2 digits), hints (2 digits; debt is hint_cost * hints),
# forfeit flag, then the same journal and pending mask. Help, hint
# notes and an armed reset are transient and never enter either
# save; advance summaries and the forfeit note are rebuilt exactly
# by restore replay.
snapshot : Model -> Str
snapshot = |id_snap_m| id_snap_with_difficulty(id_raw_snapshot(id_snap_m), id_snap_m.difficulty)

id_snap_with_difficulty : Str, Str -> Str
id_snap_with_difficulty = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        trimmed = Str.trim(raw)
        if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
            if Str.contains(trimmed, "\"difficulty\":") {
                raw
            } else {
                prefix = Str.drop_suffix(trimmed, "}")
                sep = if Str.trim(prefix) == "{" { "" } else { "," }
                "${prefix}${sep}\"difficulty\":\"${d}\"}"
            }
        } else if Str.contains(raw, "|diff=") {
            raw
        } else {
            "${raw}|diff=${d}"
        }
    }
}

id_parse_snap_difficulty : Str -> Str
id_parse_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, "\"difficulty\":\"") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Err(_) => "normal"
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "|") {
                    Err(_) => Cohort.normalize_difficulty(parts.after)
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    }
}

id_strip_snap_difficulty : Str -> Str
id_strip_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, ",\"difficulty\":\"") {
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Ok(rest) => if rest.after == "}" { "${parts.before}}" } else { raw }
                    Err(_) => raw
                }
            Err(_) =>
                match Str.split_last(trimmed, "{\"difficulty\":\"") {
                    Ok(parts) =>
                        if parts.before == "" {
                            match Str.split_first(parts.after, "\"") {
                                Ok(rest) => if rest.after == "}" { "{}" } else { raw }
                                Err(_) => raw
                            }
                        } else {
                            raw
                        }
                    Err(_) => raw
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => raw
            Ok(parts) => parts.before
        }
    }
}

id_raw_snapshot : Model -> Str
id_raw_snapshot = |m|
    if m.level == 0 and m.relief == 0 and m.attempt == 0 and m.hints == 0 and m.phase != "forfeit" {
        "C1${m.shift.to_str()}${m.pos.to_str()}${m.journal}${mask_text(m.gates)}"
    } else {
        forfeit = if m.phase == "forfeit" { "1" } else { "0" }
        "C2${m.shift.to_str()}${m.pos.to_str()}${m.level.to_str()}${m.relief.to_str()}${mask_text(m.attempt)}${mask_text(m.hints)}${forfeit}${m.journal}${mask_text(m.gates)}"
    }

number : List(U8), U64, U64 -> U64
number = |bytes, start, len|
    match Str.from_utf8(List.sublist(bytes, { start: start, len: len })) {
        Ok(s) => match U64.from_str(s) {
            Ok(n) => n
            Err(_) => 0
        }
        Err(_) => 0
    }

set_gates : Model, U64 -> Model
set_gates = |m, gates|
    if gates <= 15 and m.phase == "in_progress" { { ..m, gates: gates } } else { m }

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    if Str.starts_with(text, "C2") {
        # Bounds-check every forged field before any arithmetic or
        # replay: shift/cursor/level/relief/hints/forfeit ranges,
        # and level/relief never combine.
        shift = number(bytes, 2, 1)
        cursor = number(bytes, 3, 1)
        level = number(bytes, 4, 1)
        relief = number(bytes, 5, 1)
        attempt = number(bytes, 6, 2)
        hints = number(bytes, 8, 2)
        forfeit = number(bytes, 10, 1)
        if n < 13 or n > 37 or n % 2 == 0 or shift > 3 or cursor > 3 or level > 4 or relief > 1 or hints > hint_limit or forfeit > 1 or (level > 0 and relief == 1) {
            init(0)
        } else {
            start = { ..start_season(shift, level, relief, attempt, hints), pos: cursor }
            offsets = List.map_with_index(bytes, |_byte, i| i)
            played = List.fold(offsets, start, |m, i|
                if i >= 11 and i % 2 == 1 and i + 2 < n {
                    update(set_gates(m, number(bytes, i, 2)), 1, "z")
                } else {
                    m
                }
            )
            pending = set_gates(played, number(bytes, n - 2, 2))
            result =
                if forfeit == 1 and pending.phase == "in_progress" {
                    { ..pending, phase: "forfeit", note: forfeit_note(pending) }
                } else {
                    pending
                }
            if snapshot(result) == text { result } else { init(0) }
        }
    } else if n < 6 or n > 30 or n % 2 != 0 {
        init(0)
    } else {
        start = init(number(bytes, 2, 1))
        cursor = number(bytes, 3, 1) % 4
        offsets = List.map_with_index(bytes, |_byte, i| i)
        played = List.fold(offsets, { ..start, pos: cursor }, |m, i|
            if i >= 4 and i % 2 == 0 and i + 2 < n {
                update(set_gates(m, number(bytes, i, 2)), 1, "z")
            } else {
                m
            }
        )
        result = set_gates(played, number(bytes, n - 2, 2))
        if snapshot(result) == text { result } else { init(0) }
    }
}

play : Model, Str -> Model
play = |start, keys|
    List.fold(Str.to_utf8(keys), start, |m, byte|
        match Str.from_utf8([byte]) {
            Ok(k) => update(m, 1, k)
            Err(_) => m
        }
    )

balanced : Model -> Bool
balanced = |m| 16 - m.level + m.relief + m.rain == m.basin + total(m.tanks) + m.spilled + m.drawn

# Before rainfall, overflow or demand, shut gates never transfer
# water. A full tank leaves its share upstream, too.
expect {
    start = init(0)
    held = { ..start, basin: 2 }
    flow = route(held)
    flow == [0, 0, 0, 0] and total(held.tanks) + held.basin - total(flow) == 18
}
expect {
    start = init(0)
    high = { ..start, basin: 8, gates: 3, tanks: [9, 7, 3, 2] }
    route(high) == [0, 2, 0, 0]
}
expect {
    fumbled = play(init(0), "awxxq")
    fumbled.pos == 0 and fumbled.gates == 0 and fumbled.night == 0
        and fumbled.phase == "forfeit" and grade(fumbled) == "F"
        and Str.contains(fumbled.note, "Forfeit recorded as a loss")
}
expect update(init(0), 0, "{\"cap\":\"time.tick\"}") == init(0)
expect play(init(0), "ddss").pos == 3
expect List.all([0, 1, 2, 3], |seed| {
    start = init(seed)
    List.all([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15], |mask| {
        wet = advance({ ..start, gates: mask })
        balanced(wet) and wet.basin <= 2 and wet.drawn == 5 and restore(snapshot(wet)) == wet
    })
})
expect {
    shut = play(init(0), "zzzz")
    shut.phase == "dry" and shut.dry == "Mill" and shut.night == 4 and shut.drawn == 16 and shut.spilled == 22 and balanced(shut) and restore(snapshot(shut)) == shut
}
expect {
    every_gate = play(init(0), "xdxsxaxzzzzzzzzzz")
    every_gate.phase == "dry" and every_gate.night == 10 and every_gate.dry == "Port" and balanced(every_gate)
}

# Leave one district resting each night. The double draw hits the
# next district clockwise. By the drought all four tanks hold six.
first_rain = play(init(0), "dxsxaxwz")
fourth = play(first_rain, "xdxzxsxzxaxz")
drought = play(fourth, "xwxzxdxzxsxzxaxz")
saved = play(drought, "zzzz")

expect first_rain.tanks == [3, 4, 5, 5] and first_rain.basin == 2 and first_rain.spilled == 0
expect fourth.night == 4 and fourth.tanks == [5, 5, 5, 5] and fourth.basin == 0
expect drought.night == 8 and drought.tanks == [6, 6, 6, 6] and drought.rain == 48
expect saved.night == 12 and saved.phase == "survived" and saved.tanks == [1, 1, 1, 1]
expect saved.drawn == 60 and saved.spilled == 0 and saved.basin == 0 and balanced(saved)
expect Str.contains(records(saved), "\"score\":224")
expect {
    poked = play(saved, "dzx")
    poked.phase == "survived" and poked.night == 12 and poked.tanks == saved.tanks
        and snapshot(poked) == snapshot(saved)
        and Str.starts_with(poked.note, "ERROR:")
        and update(saved, 1, "reset").shift == 1
        and update(saved, 1, "reset").attempt == 1
        and update(saved, 1, "reset").level == 0
}
expect {
    mid = play(init(7), "xsz")
    armed = update(mid, 1, "reset")
    armed.reset_armed and armed.night == 1 and armed.tanks == mid.tanks
        and Str.contains(armed.note, "Reset armed")
        and snapshot(armed) == snapshot(mid)
        and update(armed, 1, "reset").shift == 0
        and update(armed, 1, "reset").attempt == 1
        and update(armed, 1, "reset").night == 0
        and !update(armed, 1, "d").reset_armed
        and update(update(armed, 1, "d"), 1, "reset").night == 1
        and restore(snapshot(armed)) == mid
        and update(play(init(0), "x"), 1, "reset").attempt == 1
        and update(init(0), 1, "reset") == init(0)
}
expect {
    pending = play(fourth, "xwx")
    restore(snapshot(pending)) == pending and play(restore(snapshot(pending)), "zxdxzxsxzxaxzzzzz") == saved
}
expect List.len(Str.to_utf8(snapshot(saved))) == 30 and restore(snapshot(saved)) == saved
expect play(init(0), ">x") == play(init(0), "dx") and update(init(0), 1, "gate") == play(init(0), "x")
expect update(saved, 1, "next").level == 1 and update(saved, 1, "next").tanks == [4, 3, 4, 4] and Str.contains(view(saved), "Buttons: [next] [reset] [help]")
expect Str.contains(view({ ..init(0), tanks: [0, 4, 4, 4] }), "DANGER: Mill") and Str.contains(view(saved), "SCORE: 224/224")
expect restore("C21100") == init(0) and restore("C11400") == init(0) and restore("C11116") == init(0)
expect restore("C1110") == init(0) and restore("C1110!") == init(0)
expect restore("${snapshot(saved)}00") == init(0)
expect {
    lost = play(init(0), "zzzz")
    restore("${snapshot(lost)}00") == init(0)
}

# Help toggles without mutating puzzle state, clears on next action,
# and view exposes the Controls legend and verbatim [help] button.
expect {
    helped = update(init(0), 1, "help")
    closed = update(helped, 1, "?")
    moved = update(helped, 1, "d")
    helped.show_help
        and helped.gates == 0
        and closed == init(0)
        and !moved.show_help
        and moved.pos == 1
        and Str.contains(view(helped), "Help: turn-based puzzle")
        and Str.contains(view(init(0)), "Controls: w/a/s/d or arrows select")
        and Str.contains(view(init(0)), "[help]")
}

# Arcade loop: win to completion, verdict/grade/button row, then next.
expect {
    won = play(init(0), "dxsxaxwzxdxzxsxzxaxzxwxzxdxzxsxzxaxzzzzz")
    won.phase == "survived" and won.night == 12 and score(won) == 224 and grade(won) == "S"
        and Str.contains(view(won), "YOU WIN")
        and Str.contains(view(won), "Final score 224/224, grade S")
        and Str.contains(view(won), "Buttons: [next] [reset] [help]")
        and update(won, 1, "next").level == 1
        and update(won, 1, "restart").attempt == 1
        and update(won, 1, "restart").level == 0
        and restore(snapshot(won)) == won
}

# Arcade loop: lose to completion by word commands, then next
# (eased relief season) and reset (same level, rotated schedule).
expect {
    lost = update(update(update(update(init(0), 1, "Night"), 1, "night"), 1, "commit"), 1, "z next night")
    lost == play(init(0), "zzzz") and lost.phase == "dry" and lost.dry == "Mill" and grade(lost) == "F"
        and Str.contains(view(lost), "YOU LOSE")
        and Str.contains(view(lost), "Buttons: [next] [reset] [help]")
        and Str.contains(lost.note, "Mill went dry")
        and update(lost, 1, "next").relief == 1
        and update(lost, 1, "next").tanks == [4, 5, 4, 4]
        and update(lost, 1, "retry").attempt == 1
        and update(lost, 1, "retry").relief == 0
        and restore(snapshot(lost)) == lost
}

# Verbatim state-aware button row: at pos 0 only [s]/[d] directions
# fire, brackets appear only there, and word/uppercase/legacy
# commands still alias the keys when typed without brackets.
expect {
    start = init(0)
    Str.contains(view(start), "GOAL: pay every district for 12 nights")
        and Str.contains(view(start), "DANGER: none tonight.")
        and Str.contains(view(start), "SCORE: 0/224")
        and Str.contains(view(start), "GRADE: S pace")
        and Str.contains(view(start), "Buttons: [s] [d] [x] [z] [hint] [quit] [help] [reset]")
        and !Str.contains(view(start), "[next]")
        and update(start, 1, "Gate") == play(start, "x")
        and update(start, 1, "x gate") == play(start, "x")
        and update(start, 1, "Night") == play(start, "z")
        and update(start, 1, "D") == play(start, "d")
        and update(start, 1, "right") == play(start, "d")
        and update(start, 1, " down ") == play(start, "s")
}

# Priced hint, multi-district DANGER, spill warning, refused next:
# the hint tab enters the C2 snapshot, a refusal is an ERROR with
# zero state change, and the advance summary is rebuilt by replay.
expect {
    start = init(0)
    hinted = update(start, 1, "hint")
    refused = update(start, 1, "next")
    dire = { ..start, tanks: [0, 0, 4, 4] }
    Str.contains(hinted.note, "Hint: open three gates and rest Mill")
        and hinted.hints == 1 and hinted.debt == 5
        and snapshot(hinted) != snapshot(start)
        and restore(snapshot(hinted)).debt == 5
        and Str.starts_with(refused.note, "ERROR:")
        and refused.night == 0 and refused.gates == 0
        and snapshot(refused) == snapshot(start)
        and Str.contains(view(dire), "DANGER: Mill, Port")
        and Str.contains(view(start), "WARNING: 6 unit(s) will spill tonight")
        and Str.contains(first_rain.note, "Night 1 done")
        and restore(snapshot(first_rain)) == first_rain
        and Str.contains(update(drought, 1, "hint").note, "drought math checks out")
}

# Every verbatim button token is a live command in the state whose
# row declares it - no dead buttons; edge directions are omitted
# from the row and ERROR if typed anyway.
expect {
    start = init(0)
    update(start, 1, "^") == play(start, "w")
        and update(start, 1, "<") == play(start, "a")
        and update(start, 1, "v") == play(start, "s")
        and update(start, 1, ">") == play(start, "d")
        and update(start, 1, "Gate") == play(start, "x")
        and update(start, 1, "Night") == play(start, "z")
        and update(start, 1, "Hint") == update(start, 1, "hint")
        and update(start, 1, "Help") == update(start, 1, "help")
        and update(start, 1, "Reset") == init(0)
        and update(start, 1, "gate") == play(start, "x")
        and update(start, 1, "night") == play(start, "z")
        and update(saved, 1, "next").level == 1
        and update(saved, 1, "reset").attempt == 1
        and Str.starts_with(update(saved, 1, "hint").note, "ERROR:")
        and update(saved, 1, "help").show_help
        and Str.starts_with(update(start, 1, "w").note, "ERROR:")
        and Str.contains(view(play(start, "ds")), "Buttons: [w] [a] [x] [z] [hint] [quit] [help] [reset]")
}

# Standard key names and word commands alias the keys in either
# case; nothing a host keyboard sends is silently dead.
expect {
    start = init(0)
    update(play(start, "s"), 1, "arrowup") == start
        and update(start, 1, "ArrowDown") == play(start, "s")
        and update(play(start, "d"), 1, "arrowleft") == start
        and update(start, 1, "arrowright") == play(start, "d")
        and update(start, 1, "space") == play(start, "x")
        and update(start, 1, "return") == play(start, "x")
        and update(start, 1, "toggle gate") == play(start, "x")
        and update(start, 1, "end turn") == play(start, "z")
        and update(start, 1, "commit night") == play(start, "z")
        and update(saved, 1, "play again") == update(saved, 1, "next")
        and update(saved, 1, "new game") == update(saved, 1, "next")
}

# Blocked moves, unknown/bracketed/empty words, undo and mistimed
# commands are loud ERRORs with zero puzzle-state change (snapshot
# byte-identical, help/armed-reset preserved); the note never
# echoes input, so a typed bracket label cannot forge a row. Only
# host JSON payloads stay silent.
expect {
    start = init(0)
    forged = update(start, 1, "[next]")
    Str.starts_with(play(start, "w").note, "ERROR: Edge of the panel")
        and Str.starts_with(play(start, "dd").note, "ERROR: Edge of the panel")
        and play(start, "dd").pos == 1
        and Str.starts_with(update(start, 1, "frobnicate").note, "ERROR: Unknown command")
        and snapshot(update(start, 1, "frobnicate")) == snapshot(start)
        and Str.starts_with(forged.note, "ERROR:")
        and !Str.contains(forged.note, "[")
        and snapshot(forged) == snapshot(start)
        and Str.starts_with(update(start, 1, "[x]").note, "ERROR:")
        and Str.starts_with(update(start, 1, "[Gate]").note, "ERROR:")
        and Str.starts_with(update(first_rain, 1, "undo").note, "ERROR: No undo")
        and update(first_rain, 1, "undo").night == 1
        and Str.starts_with(update(start, 1, "").note, "ERROR:")
        and snapshot(update(start, 1, "   ")) == snapshot(start)
        and Str.starts_with(update(start, 1, "tick").note, "ERROR:")
        and Str.starts_with(update(saved, 1, "frobnicate").note, "ERROR:")
        and Str.starts_with(update(saved, 1, "quit").note, "ERROR:")
        and snapshot(update(saved, 1, "z")) == snapshot(saved)
}

# Help is its own line: it never masks DANGER or the verdict.
expect {
    dire = { ..init(0), tanks: [0, 0, 4, 4] }
    Str.contains(view(update(dire, 1, "help")), "DANGER: Mill, Port")
        and Str.contains(view(update(dire, 1, "help")), "Help: turn-based puzzle")
        and Str.contains(view(update(saved, 1, "help")), "YOU WIN")
        and Str.contains(view(update(saved, 1, "help")), "Help: turn-based puzzle")
}

# Drought shortfall: a two-district shortfall splits the basin, a
# shortfall beyond the basin is called doomed, and the drought
# report counts stored water against what is still owed.
expect {
    split = { ..init(0), night: 8, tanks: [4, 4, 6, 6], basin: 2 }
    doomed = { ..init(0), night: 8, tanks: [3, 6, 6, 6], basin: 0 }
    Str.contains(update(split, 1, "hint").note, "Mill, Port are each short")
        and Str.contains(update(split, 1, "hint").note, "Open both their gates")
        and play({ ..split, gates: 3 }, "zzzz").phase == "survived"
        and Str.contains(view(split), "WARNING: Mill, Port short 2")
        and Str.contains(view(split), "Stored 22, still owed 20")
        and Str.contains(view(doomed), "DOOMED: Mill short 2")
        and Str.contains(update(doomed, 1, "hint").note, "cannot cover")
        and Str.contains(view(drought), "Stored 24, still owed 20")
}

# Low stock and spill are reported together, and the header/board
# preview basin tomorrow, grade pace, and after-draw levels.
expect {
    late = { ..init(0), night: 6, tanks: [4, 4, 6, 6], basin: 2 }
    Str.contains(view(late), "Mill, Port below drought stock")
        and Str.contains(view(late), "8 unit(s) will spill tonight")
        and Str.contains(view(init(0)), "Basin 0/2 -> 2 tomorrow")
        and Str.contains(view(init(0)), "GRADE: S pace")
        and Str.contains(view({ ..init(0), spilled: 2 }), "GRADE: B pace")
        and Str.contains(view(init(0)), "Mill +0 -1 =3")
        and Str.contains(view(init(0)), "Port* +0 -2 =2")
}

# A hint survives navigation but clears once a gate toggles, so it
# never contradicts the board; a night summary survives toggling.
expect {
    hinted = update(init(0), 1, "hint")
    Str.contains(update(hinted, 1, "d").note, "Hint:")
        and update(hinted, 1, "x").note == ""
        and update(update(init(0), 1, "next"), 1, "x").note == ""
        and Str.contains(update(first_rain, 1, "x").note, "Night 1 done")
}

# Every seed is a real, winnable schedule: the textbook resting
# rotation saves the keep with zero spill from all four offsets,
# and each offset starts the festival at a different district.
expect {
    won0 = play(init(0), "dxsaxdxzwaxdxzxsxzaxdxzwaxsxzwxdxzxsxzaxdxzzzzz")
    won1 = play(init(1), "xsxdxzwxsxzaxdxzwaxsxzwxdxzxsxzaxdxzwaxsxzzzzz")
    won2 = play(init(2), "xdxsaxzxdxzwaxsxzwxdxzxsxzaxdxzwaxsxzwxdxzzzzz")
    won3 = play(init(3), "xdxsxzwaxsxzwxdxzxsxzaxdxzwaxsxzwxdxzxsxzzzzz")
    won0.phase == "survived" and score(won0) == 224 and restore(snapshot(won0)) == won0
        and won1.phase == "survived" and score(won1) == 224 and restore(snapshot(won1)) == won1
        and won2.phase == "survived" and score(won2) == 224 and restore(snapshot(won2)) == won2
        and won3.phase == "survived" and score(won3) == 224 and restore(snapshot(won3)) == won3
        and Str.contains(view(init(0)), "Festival tonight: Port")
        and Str.contains(view(init(1)), "Festival tonight: Farm")
        and Str.contains(view(init(2)), "Festival tonight: Hall")
        and Str.contains(view(init(3)), "Festival tonight: Mill")
}

# Escalation: winning level 1 (one district short, rotated festival
# pattern) is winnable to completion for its 223 maximum, restores
# exactly from C2, and next escalates again.
expect {
    level_one = update(saved, 1, "next")
    won = play(level_one, "xsxdxzwaxdxzaxsxzxdxzwxsxzwaxdxzaxsxzxdxzwaxdxsaxzzzz")
    level_one.level == 1 and level_one.attempt == 1
        and won.phase == "survived" and won.tanks == [1, 0, 1, 1]
        and score(won) == 223 and max_score(won) == 223 and grade(won) == "S"
        and balanced(won) and restore(snapshot(won)) == won
        and Str.starts_with(snapshot(won), "C2")
        and update(won, 1, "next").level == 2
}

# Easing: a loss drops a level; a loss at level 0 earns a relief
# season (one district up, grade capped at A), and winning relief
# returns to level 0. Relief is winnable to completion.
expect {
    dropped = update(play(start_season(0, 2, 0, 0, 0), "zzzz"), 1, "next")
    relief = update(play(init(0), "zzzz"), 1, "next")
    won = play(relief, "xsxdxzwaxdxzaxsxzxdxzwxsxzwaxdxzaxsxzxdxzwaxdxsaxzzzz")
    dropped.level == 1 and dropped.relief == 0
        and relief.relief == 1 and relief.tanks == [4, 5, 4, 4]
        and won.phase == "survived" and won.tanks == [1, 2, 1, 1]
        and score(won) == 225 and grade(won) == "A" and balanced(won)
        and restore(snapshot(won)) == won
        and update(won, 1, "next").level == 0
        and update(won, 1, "next").relief == 0
}

# Hint debt survives reset, quit, a natural loss and restore, is
# deducted from the score, and is settled only by a win. The hint
# cap stops debt farming and removes [hint] from the button row.
expect {
    hinted = update(init(0), 1, "hint")
    lost = play(hinted, "zzzz")
    won = play(hinted, "dxsxaxwzxdxzxsxzxaxzxwxzxdxzxsxzxaxzzzzz")
    capped = List.fold([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19], init(0), |m, _i| update(m, 1, "hint"))
    update(hinted, 1, "reset").debt == 5
        and update(hinted, 1, "reset").attempt == 1
        and update(hinted, 1, "quit").debt == 5
        and lost.phase == "dry" and score(lost) == 35
        and update(lost, 1, "next").debt == 5
        and update(lost, 1, "next").relief == 1
        and restore(snapshot(play(hinted, "z"))) == play(hinted, "z")
        and won.phase == "survived" and score(won) == 219 and grade(won) == "C"
        and update(won, 1, "next").debt == 0
        and capped.hints == 20 and capped.debt == 100
        and Str.starts_with(update(capped, 1, "hint").note, "ERROR:")
        and !Str.contains(view(capped), "[hint]")
        and restore(snapshot(capped)).debt == 100
}

# Quit is a recorded forfeit loss: grade F, terminal buttons, exact
# C2 restore (note rebuilt), next eases and reset retries the level
# with the tab intact.
expect {
    quit = update(play(update(init(0), 1, "hint"), "xz"), 1, "quit")
    quit.phase == "forfeit" and quit.night == 1 and grade(quit) == "F"
        and Str.contains(records(quit), "\"outcome\":\"forfeit\"")
        and Str.contains(view(quit), "YOU LOSE - forfeited")
        and Str.contains(view(quit), "Buttons: [next] [reset] [help]")
        and restore(snapshot(quit)) == quit
        and update(quit, 1, "next").relief == 1
        and update(quit, 1, "next").debt == 5
        and update(quit, 1, "reset").level == 0
        and update(quit, 1, "reset").debt == 5
}

# Every grade band is reachable: S flawless, A one spilled or a
# flawless relief season, B a few spilled, C/D/E by hint debt in a
# played win, F dry/forfeited (above).
expect {
    four_hints = List.fold([0, 1, 2, 3], init(0), |m, _i| update(m, 1, "hint"))
    e_win = play(four_hints, "dxsxaxwzxdxzxsxzxaxzxwxzxdxzxsxzxaxzzzzz")
    grade(saved) == "S"
        and grade({ ..saved, spilled: 1 }) == "A"
        and grade({ ..saved, relief: 1 }) == "A"
        and grade({ ..saved, spilled: 2 }) == "B"
        and grade({ ..saved, debt: 5 }) == "C"
        and grade({ ..saved, debt: 10 }) == "D"
        and e_win.phase == "survived" and score(e_win) == 204 and grade(e_win) == "E"
}

# Legacy C1 saves restore and re-encode byte-identically; forged C2
# fields (level, level+relief, hints over cap, forfeit after a
# terminal journal, bad pending mask, trailing nights) are rejected
# to seed zero before replay arithmetic.
expect {
    snapshot(init(0)) == "C10000"
        and restore("C10000") == init(0)
        and Str.starts_with(snapshot(saved), "C1")
        and snapshot(restore(snapshot(saved))) == snapshot(saved)
        and restore("C200900000000") == init(0)
        and restore("C200110000000") == init(0)
        and restore("C200000021000") == init(0)
        and restore("C20000000010000000000") == init(0)
        and restore("C200000000016") == init(0)
}

# Reset never replays the identical board once anything is at stake
# (hint taken: shift, attempt and festival pattern all rotate), a
# pristine reset is the identity, and junk preserves both an armed
# reset and the help line.
expect {
    hinted = update(init(0), 1, "hint")
    restarted = update(hinted, 1, "reset")
    mid = play(init(0), "z")
    armed = update(mid, 1, "reset")
    restarted.shift == 1 and restarted.attempt == 1 and restarted.debt == 5
        and Str.contains(view(restarted), "Festival tonight: Mill")
        and update(init(0), 1, "reset") == init(0)
        and update(armed, 1, "frobnicate").reset_armed
        and snapshot(update(armed, 1, "[reset]")) == snapshot(armed)
        and update(update(init(0), 1, "help"), 1, "frobnicate").show_help
}

# The level cap is real and winnable: level 5 (all districts short,
# zero spill slack) saves the keep for 220, and next stays at cap
# on a rotated schedule.
expect {
    top = start_season(0, 4, 0, 4, 0)
    won = play(top, "xdxsaxzwdxsxzwaxdxzaxsxzxdxzwxsxzwaxdxzaxsxzwxdxsxzzzz")
    top.tanks == [3, 3, 3, 3]
        and won.phase == "survived" and won.tanks == [0, 0, 0, 0]
        and score(won) == 220 and grade(won) == "S" and balanced(won)
        and restore(snapshot(won)) == won
        and update(won, 1, "next").level == 4
        and update(won, 1, "next").attempt == 5
}

# Dynamic Cohort: selecting difficulty updates emitted difficulty, board_variant, and score_multiplier_pct.
expect {
    base = init(1)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    hard_rec = records(hard_m)
    easy_rec = records(easy_m)
    Str.contains(hard_rec, "\"difficulty\":\"hard\"")
        and Str.contains(hard_rec, "\"board_variant\":\"diff:hard\"")
        and Str.contains(hard_rec, "\"score_multiplier_pct\":150")
        and Str.contains(easy_rec, "\"difficulty\":\"easy\"")
        and Str.contains(easy_rec, "\"board_variant\":\"diff:easy\"")
        and Str.contains(easy_rec, "\"score_multiplier_pct\":75")
}

# Oracle (Cohort effect + additive snapshot): hard difficulty scales emitted score higher than normal/easy,
# and additive snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    sample = "{\"score\":100}"
    Str.contains(id_scale_records_score(sample, "hard"), "\"score\":150")
        and Str.contains(id_scale_records_score(sample, "normal"), "\"score\":100")
        and Str.contains(id_scale_records_score(sample, "easy"), "\"score\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
