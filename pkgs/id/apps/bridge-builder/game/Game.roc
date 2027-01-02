# ABI.md drift audit (2027-01-02T11:31:18Z / 2027-01-02T05:31:18-0600, model: Gemini):
# Audited against ABI.md and pkgs/id/examples/roc-world/platform.roc at base fc61545d9122b341d319774087311396814550d7.
# Finding: Pure Roc Game.program matches the 8-callback Plaza ABI v1 record (init/update/view/layout/records/wants/snapshot/restore); zero ABI drift.
# Refs #20792, #20785.
import lib.RocCap
import kit.Record
import kit.Tape
import rng.Rng
import lib.RocList
import lib.RocText
import primitives.OptionalCap
import primitives.Cohort

# Bridge Builder: brace a deck across a gap, then send the truck over.
#
# The gap is a lattice of joints three rows high. The cliffs on both sides
# and a seeded rock spire on the top row are anchors. The deck along the
# bottom row is already laid. Add beams and cables between neighbouring
# joints, across, up or diagonally, within a budget: a beam costs 3 and
# holds 24, a cable costs 2, holds 16 and can only hang a joint from a
# higher one, and a deck segment holds 14.
#
# Each beat the load settles. Every member weighs 2, shared by its ends, and
# the truck adds its weight where it stands. Each joint is held up by the
# members that lead one step closer to an anchor, and it passes its load
# down those members in equal shares, the farthest joints first. A member
# carrying more than it holds breaks, and the load settles again, up to
# three rounds a beat, so failures cascade. The truck drives a segment every
# other beat; if its segment is gone or its joint is no longer held up, it
# falls.
#
# While building, a forecast solves the load for every truck position and
# warns (DANGER) about members that would break, naming the weakest; Hint
# explains what to strengthen. Reset after a launch returns to building
# with the design kept, so a collapse is repaired rather than rebuilt;
# Next after a crossing deals a new gap one level harder (after a fall,
# the same level). A crossing grades S-D by budget kept, a fall E past
# halfway or F; the view's Buttons: row lists the exact typed commands
# for the current state. The note field is transient feedback (NOTICE:
# for hints and successes, ERROR: for a refused input, which changes
# nothing else); snapshots hold seed, level and tape only. Hard is
# winnable inside its budget (see the Hard expect below).
Model : {
    seed : U64, difficulty : U64, members : List(U64), stress : List(U64), spire : U64, cursor : U64, truck : U64,
    clock : U64, used : U64, running : Bool, phase : Str, path : Str, note : Str,
    refused_caps : List(Str),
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

missing : U64
missing = 9999

## A joint no anchor holds up.
adrift : U64
adrift = 99

max_path : U64
max_path = 900

seed_count : U64
seed_count = 90

rows : U64
rows = 3

## Member codes.
nothing : U64
nothing = 0

beam : U64
beam = 1

cable : U64
cable = 2

broken : U64
broken = 3

deck : U64
deck = 4

## ---- the gap -------------------------------------------------------------------

span : U64 -> U64
span = |difficulty| 4 + 2 * difficulty

budget : U64 -> U64
budget = |difficulty| 15 + 15 * difficulty

truck_weight : U64 -> U64
truck_weight = |difficulty| 8 + 2 * difficulty

holds : U64 -> U64
holds = |kind| if kind == beam { 24 } else if kind == cable { 16 } else if kind == deck { 14 } else { 0 }

price : U64 -> U64
price = |kind| if kind == beam { 3 } else if kind == cable { 2 } else { 0 }

live : U64 -> Bool
live = |kind| kind == beam or kind == cable or kind == deck

start : U64, U64 -> Model
start = |seed, difficulty| {
    s = seed % seed_count
    n = span(difficulty)
    joints = (n + 1) * rows
    laid = List.map(RocList.indices(joints * 4), |i| if i / 4 < n and i % 4 == 0 { deck } else { nothing })
    spot = Rng.park_miller_sample(s + 1, n - 3)
    {
        seed: s, difficulty, members: laid, stress: List.repeat(0, joints * 4), spire: (rows - 1) * (n + 1) + spot.index + 2,
        cursor: 1, truck: 0, clock: 0, used: 0, running: Bool.False, phase: "in_progress", path: "", note: "",
        refused_caps: [],
    }
}

init : U64 -> Model
init = |seed| start(seed, 2)

## ---- the lattice ---------------------------------------------------------------

joint_count : Model -> U64
joint_count = |m| (span(m.difficulty) + 1) * rows

column : Model, U64 -> U64
column = |m, j| j % (span(m.difficulty) + 1)

row : Model, U64 -> U64
row = |m, j| j / (span(m.difficulty) + 1)

## Member i joins joint i / 4 to its neighbour: 0 right, 1 up, 2 up-right,
## 3 up-left.
far_end : Model, U64 -> U64
far_end = |m, i| {
    j = i / 4
    k = i % 4
    x = column(m, j)
    y = row(m, j)
    n = span(m.difficulty)
    if y + 1 >= rows and k != 0 { missing }
    else if k == 0 { if x < n { j + 1 } else { missing } }
    else if k == 1 { j + n + 1 }
    else if k == 2 { if x < n { j + n + 2 } else { missing } }
    else if x > 0 { j + n } else { missing }
}

anchored : Model, U64 -> Bool
anchored = |m, j| column(m, j) == 0 or column(m, j) == span(m.difficulty) or j == m.spire

kind_of : Model, U64 -> U64
kind_of = |m, i| List.get(m.members, i) ?? nothing

## Member i lets joint b hold up joint a. A cable only hangs from above.
props : Model, U64, U64, U64 -> Bool
props = |m, i, a, b| {
    kind = kind_of(m, i)
    if kind == cable { row(m, b) > row(m, a) } else { live(kind) }
}

Link : { i : U64, a : U64, b : U64 }

links : Model -> List(Link)
links = |m| {
    all = List.map(RocList.indices(List.len(m.members)), |i| { i, a: i / 4, b: far_end(m, i) })
    List.keep_if(all, |l| l.b != missing and live(kind_of(m, l.i)))
}

at : List(U64), U64 -> U64
at = |list, i| List.get(list, i) ?? adrift

## How many steps each joint is from an anchor along members that hold it.
distances : Model, List(Link) -> List(U64)
distances = |m, ls| {
    first_pass = List.map(RocList.indices(joint_count(m)), |j| if anchored(m, j) { 0 } else { adrift })
    List.fold(RocList.indices(joint_count(m)), first_pass, |dist, d|
        List.fold(ls, dist, |acc, l| {
            one = if at(acc, l.b) == d and at(acc, l.a) == adrift and props(m, l.i, l.a, l.b) { List.set(acc, l.a, d + 1) ?? acc } else { acc }
            if at(one, l.a) == d and at(one, l.b) == adrift and props(m, l.i, l.b, l.a) { List.set(one, l.b, d + 1) ?? one } else { one }
        }))
}

Support : { i : U64, holder : U64 }
Flow : { load : List(U64), stress : List(U64) }

supporters : Model, List(Link), List(U64), U64 -> List(Support)
supporters = |m, ls, dist, j|
    List.fold(ls, [], |acc, l|
        if l.a == j and at(dist, l.b) + 1 == at(dist, j) and props(m, l.i, l.a, l.b) { List.append(acc, { i: l.i, holder: l.b }) }
        else if l.b == j and at(dist, l.a) + 1 == at(dist, j) and props(m, l.i, l.b, l.a) { List.append(acc, { i: l.i, holder: l.a }) }
        else { acc })

add_to : List(U64), U64, U64 -> List(U64)
add_to = |list, i, amount| List.set(list, i, (List.get(list, i) ?? 0) + amount) ?? list

## A joint passes its load down its supporters in equal shares; the first
## ones take the remainder.
pass_down : Model, List(Link), List(U64), Flow, U64 -> Flow
pass_down = |m, ls, dist, flow, j| {
    holders = supporters(m, ls, dist, j)
    k = List.len(holders)
    if k == 0 { flow } else {
        total = List.get(flow.load, j) ?? 0
        List.fold(List.map_with_index(holders, |h, n| { h, n }), flow, |acc, e| {
            amount = total / k + (if e.n < total % k { 1 } else { 0 })
            { load: add_to(acc.load, e.h.holder, amount), stress: add_to(acc.stress, e.h.i, amount) }
        })
    }
}

Solved : { dist : List(U64), stress : List(U64) }

solve : Model -> Solved
solve = |m| {
    ls = links(m)
    dist = distances(m, ls)
    weights = List.fold(ls, List.repeat(0, joint_count(m)), |acc, l| add_to(add_to(acc, l.a, 1), l.b, 1))
    loaded = add_to(weights, m.truck, truck_weight(m.difficulty))
    far = List.fold(dist, 0, |best, d| if d != adrift and d > best { d } else { best })
    flowed = List.fold(RocList.indices(far), { load: loaded, stress: List.repeat(0, List.len(m.members)) }, |flow, step| {
        d = far - step
        List.fold(RocList.indices(joint_count(m)), flow, |acc, j| if at(dist, j) == d { pass_down(m, ls, dist, acc, j) } else { acc })
    })
    { dist, stress: flowed.stress }
}

## Overloaded members break and the load settles again, three rounds at most.
Settled : { model : Model, dist : List(U64) }

settle : Model, U64 -> Settled
settle = |m, round| {
    solved = solve(m)
    snapped = List.map_with_index(m.members, |kind, i| if live(kind) and (List.get(solved.stress, i) ?? 0) > holds(kind) { broken } else { kind })
    next_model = { ..m, stress: solved.stress, members: snapped }
    if snapped == m.members or round >= 3 { { model: next_model, dist: solved.dist } } else { settle(next_model, round + 1) }
}

tick : Model -> Model
tick = |m| {
    settled = settle(m, 1)
    s = settled.model
    stepped =
        if at(settled.dist, s.truck) == adrift { { ..s, phase: "lost" } }
        else if s.clock % 2 == 1 {
            if kind_of(s, s.truck * 4) == deck {
                moved = s.truck + 1
                { ..s, truck: moved, phase: (if moved == span(s.difficulty) { "won" } else { s.phase }) }
            } else { { ..s, phase: "lost" } }
        } else { s }
    { ..stepped, clock: m.clock + 1, note: (if stepped.phase != m.phase { "" } else { m.note }) }
}

## ---- play ----------------------------------------------------------------------

cost : Model -> U64
cost = |m| List.fold(m.members, 0, |sum, kind| sum + price(kind))

steer : Model, Str -> Model
steer = |m, key| {
    n = span(m.difficulty)
    x = column(m, m.cursor)
    y = row(m, m.cursor)
    moved =
        if key == "w" and y + 1 < rows { m.cursor + n + 1 }
        else if key == "s" and y > 0 { m.cursor - n - 1 }
        else if key == "a" and x > 0 { m.cursor - 1 }
        else if key == "d" and x < n { m.cursor + 1 }
        else { missing }
    if moved == missing {
        { ..m, note: "ERROR: Edge of the lattice — no joint that way from column ${x.to_str()} row ${y.to_str()}." }
    } else {
        { ..m, cursor: moved, path: "${m.path}${key}", note: "" }
    }
}

## H, U, R and L cycle the member from the cursor right, up, up-right or
## up-left: none, beam, cable, none. A refused cycle says why in the note
## and leaves the bridge and the tape untouched.
toggle : Model, U64, Str -> Model
toggle = |m, k, key| {
    i = m.cursor * 4 + k
    o = far_end(m, i)
    kind = kind_of(m, i)
    if o == missing {
        { ..m, note: "ERROR: No joint ${dir_name(k)} from here — nothing to join." }
    } else if kind == deck {
        { ..m, note: "ERROR: Deck segments are fixed — brace them from above instead." }
    } else if kind == broken {
        { ..m, note: "ERROR: That member is broken — [Reset] repairs the design." }
    } else if anchored(m, m.cursor) and anchored(m, o) {
        { ..m, note: "ERROR: Both joints are anchors (#) — a member there carries nothing." }
    } else {
        left = if cost(m) < budget(m.difficulty) { budget(m.difficulty) - cost(m) } else { 0 }
        ## With only 2 left a diagonal/up slot gets its cable directly:
        ## refusing the unaffordable beam would strand the slot empty,
        ## since the cycle reaches cable only through beam. A horizontal
        ## slot still tries the beam — a horizontal cable carries
        ## nothing, so it is never worth the last of the budget.
        turned =
            if kind == nothing and k != 0 and left < 3 { cable }
            else if kind == nothing { beam }
            else if kind == beam { cable }
            else { nothing }
        tried = { ..m, members: List.set(m.members, i, turned) ?? m.members }
        if cost(tried) > budget(m.difficulty) {
            cheapest = if k == 0 { "a beam (3) — a horizontal cable carries nothing" } else { "a cable (2)" }
            { ..m, note: "ERROR: Over budget: the cheapest useful member here is ${cheapest} but only ${left.to_str()} left. Cycle a member to a cable or remove it, or [Undo]." }
        } else {
            note_text =
                if kind == nothing and turned == cable { "NOTICE: Beam would exceed the budget — placed a cable instead (cost 2)." }
                else if turned == cable and k == 0 { "NOTICE: Horizontal cable carries nothing — cables only hang from a higher joint. Press again to remove it." }
                else { "" }
            { ..tried, path: "${m.path}${key}", note: note_text }
        }
    }
}

## Buttons, words, arrows and capitals canonicalise to the tape byte or
## the plain command word, so the button deck, the text box and the
## terminal all drive the same actions.
canon : Str -> Str
canon = |key|
    if key == "W" or key == "up" or key == "Up" or key == "UP" or key == "[up]" or key == "[Up]" or key == "[UP]" or key == "^" or key == "↑" { "w" }
    else if key == "S" or key == "down" or key == "Down" or key == "DOWN" or key == "[down]" or key == "[Down]" or key == "[DOWN]" or key == "↓" { "s" }
    else if key == "A" or key == "left" or key == "Left" or key == "LEFT" or key == "[left]" or key == "[Left]" or key == "[LEFT]" or key == "<" or key == "←" { "a" }
    else if key == "D" or key == "right" or key == "Right" or key == "RIGHT" or key == "[right]" or key == "[Right]" or key == "[RIGHT]" or key == ">" or key == "→" { "d" }
    else if key == "H" or key == "member-right" or key == "Member-right" or key == "Member-Right" or key == "MEMBER-RIGHT" or key == "[member-right]" or key == "[Member-right]" or key == "[Member-Right]" or key == "[MEMBER-RIGHT]" { "h" }
    else if key == "U" or key == "member-up" or key == "Member-up" or key == "Member-Up" or key == "MEMBER-UP" or key == "[member-up]" or key == "[Member-up]" or key == "[Member-Up]" or key == "[MEMBER-UP]" { "u" }
    else if key == "R" or key == "member-up-right" or key == "Member-up-right" or key == "Member-Up-Right" or key == "MEMBER-UP-RIGHT" or key == "[member-up-right]" or key == "[Member-up-right]" or key == "[Member-Up-Right]" or key == "[MEMBER-UP-RIGHT]" { "r" }
    else if key == "L" or key == "member-up-left" or key == "Member-up-left" or key == "Member-Up-Left" or key == "MEMBER-UP-LEFT" or key == "[member-up-left]" or key == "[Member-up-left]" or key == "[Member-Up-Left]" or key == "[MEMBER-UP-LEFT]" { "l" }
    else if key == "X" or key == "send" or key == "Send" or key == "SEND" or key == "[send]" or key == "[Send]" or key == "[SEND]" or key == "truck" or key == "Truck" or key == "TRUCK" or key == "launch" or key == "Launch" or key == "LAUNCH" { "x" }
    else if key == "V" or key == "level" or key == "Level" or key == "LEVEL" or key == "[level]" or key == "[Level]" or key == "[LEVEL]" { "v" }
    else if key == "hint" or key == "Hint" or key == "HINT" or key == "[hint]" or key == "[Hint]" or key == "[HINT]" { "hint" }
    else if key == "next" or key == "Next" or key == "NEXT" or key == "[next]" or key == "[Next]" or key == "[NEXT]" { "next" }
    else if key == "reset" or key == "Reset" or key == "RESET" or key == "[reset]" or key == "[Reset]" or key == "[RESET]" or key == "retry" or key == "Retry" or key == "RETRY" or key == "[retry]" or key == "[Retry]" or key == "[RETRY]" or key == "repair" or key == "Repair" or key == "REPAIR" { "reset" }
    else if key == "undo" or key == "Undo" or key == "UNDO" or key == "[undo]" or key == "[Undo]" or key == "[UNDO]" { "undo" }
    else if key == "help" or key == "Help" or key == "HELP" or key == "[help]" or key == "[Help]" or key == "[HELP]" or key == "?" { "help" }
    else { key }

help_text : Str
help_text = "Help (?/help): goal — brace the deck within budget, then send the truck across. WASD/arrows move cursor (@ cursor, # anchor, T truck) | H/U/R/L cycle right/up/up-right/up-left member (beam cost 3 holds 24, cable cost 2 holds 16, press again for cable, again to remove; === beam/deck, --- cable, x broken) | X/send launch truck | Hint names the weakest member | V/level change level before building | undo last build input | reset clears while building, repairs the design after a launch | next after a result (harder after a win, capped at Hard; same level after a fall). Word commands work in any case (SEND, Hint, NEXT, RESET, UNDO, HELP). DANGER line forecasts members that break under the truck; ! marks a member over 3/4 load. Grade S/A/B/C/D for a crossing keeping at least 40/30/20/10/0% of budget, E for a fall past halfway, else F. The Buttons: row lists the exact commands for this state; a refused input shows ERROR: and changes nothing else."

## Undo one build input by replaying the tape without its last byte.
undo : Model -> Model
undo = |m|
    if m.phase != "in_progress" {
        { ..m, note: "ERROR: Crossing over — [Reset] repairs this design; undo works while building." }
    } else if m.running {
        { ..m, note: "ERROR: Cannot undo while the truck rolls — [Reset] aborts back to building." }
    } else if m.path == "" {
        { ..m, note: "ERROR: Nothing to undo yet." }
    } else {
        bytes = Str.to_utf8(m.path)
        kept = RocText.text_of(List.take_first(bytes, List.len(bytes) - 1))
        play(start(m.seed, m.difficulty), kept)
    }

## The build inputs on the tape, up to the launch byte.
build_prefix : Str -> Str
build_prefix = |path| {
    kept = List.fold(Str.to_utf8(path), { bytes: [], done: Bool.False }, |acc, b|
        if acc.done or b == 120 { { bytes: acc.bytes, done: Bool.True } }
        else { { bytes: List.append(acc.bytes, b), done: Bool.False } })
    RocText.text_of(kept.bytes)
}

## Reset while building clears the gap; reset after a launch (rolling,
## won or lost) returns to building with the design kept, by replaying
## the build tape, so broken members are whole again and can be braced.
retry : Model -> Model
retry = |m| {
    launched = m.running or m.phase != "in_progress"
    base = if launched { play(start(m.seed, m.difficulty), build_prefix(m.path)) } else { start(m.seed, m.difficulty) }
    note_text =
        if launched { "NOTICE: Back to building with your design kept — strengthen the weak spots, then [send] again." }
        else { "NOTICE: Gap reset — fresh deck, same seed and level. [Level]/V changes level before building." }
    { ..base, note: note_text }
}

known_key : Str -> Bool
known_key = |key|
    key == "w" or key == "a" or key == "s" or key == "d" or key == "h" or key == "u" or key == "r" or key == "l"
    or key == "x" or key == "v" or key == "hint" or key == "next" or key == "reset" or key == "undo" or key == "help"

id_cohort_spec : Model -> Cohort.Spec
id_cohort_spec = |m|
    Cohort.cohort_for_difficulty(if m.difficulty <= 1 { "easy" } else if m.difficulty == 2 { "normal" } else if m.difficulty == 3 { "hard" } else { "insane" })

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => {
                next_d = if d == "easy" { 1 } else if d == "normal" { 2 } else if d == "hard" { 3 } else { 4 }
                { ..m, difficulty: next_d }
            }
            Err(_) => id_cohort_base_update(m, pid, raw)
        }
    } else {
        id_cohort_base_update(m, pid, raw)
    }
}

id_cohort_base_update : Model, U64, Str -> Model
id_cohort_base_update = |m, pid, raw| {
    cap_res = OptionalCap.handle_cap_event(m.refused_caps, raw)
    if cap_res.handled {
        { ..m, refused_caps: cap_res.refused_caps, note: cap_res.notice }
    } else {
        { ..id_raw_update({ ..m, refused_caps: cap_res.refused_caps }, pid, raw), refused_caps: cap_res.refused_caps }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, _pid, raw| {
    key = canon(raw)
    if key == "help" { m }
    else if key == "hint" { { ..m, note: "NOTICE: ${hint_text(m)}" } }
    else if key == "reset" { retry(m) }
    else if key == "next" {
        if m.phase == "won" {
            base = start(m.seed + 1, if m.difficulty < 3 { m.difficulty + 1 } else { 3 })
            note_text = if m.difficulty < 3 { "NOTICE: New gap one level harder (${level(base)}) — brace the deck, then [send]." } else { "NOTICE: New gap at the same level (${level(base)}, already the hardest) — brace the deck, then [send]." }
            { ..base, note: note_text }
        } else if m.phase == "lost" {
            base = start(m.seed + 1, m.difficulty)
            { ..base, note: "NOTICE: New gap at the same level (${level(base)}) after the fall — brace the deck, then [send]." }
        } else if m.running {
            { ..m, note: "ERROR: Truck is rolling — [Next] comes after the result; [Reset] aborts back to building." }
        } else {
            { ..m, note: "ERROR: Finish this crossing first — [send] the truck, or [Reset] to restart the gap." }
        }
    }
    else if key == "undo" { undo(m) }
    else if !known_key(key) and !RocCap.is_beat(key) {
        if raw == "" { { ..m, note: "ERROR: Empty command — try help, [Hint], WASD/HURL/X." } }
        else { { ..m, note: "ERROR: Unknown command '${raw}' — try help, [Hint], WASD/HURL/X." } }
    }
    else if m.phase != "in_progress" {
        { ..m, note: "ERROR: Crossing over — [Next] for a new gap or [Reset] to retry this design." }
    }
    else if RocCap.is_beat(key) {
        if m.running and Str.count_utf8_bytes(m.path) < max_path { tick({ ..m, path: "${m.path}." }) }
        else if m.running { { ..m, note: "ERROR: Input tape full — [Reset] to repair the design." } }
        else { { ..m, note: "ERROR: Truck not launched yet — brace the deck, then [send]/X." } }
    }
    else if m.running {
        { ..m, note: "ERROR: Truck is rolling — building is locked. [Reset] aborts back to building." }
    }
    else if key == "x" {
        if Str.count_utf8_bytes(m.path) >= max_path {
            { ..m, note: "ERROR: Input tape full — [Reset] to start the gap again." }
        } else {
            f = forecast(m)
            launch_note =
                if f.breaks > 0 { "NOTICE: DANGER: launching with ${f.breaks.to_str()} member(s) forecast to break!" }
                else { "NOTICE: Forecast clear — truck rolling!" }
            tick({ ..m, running: Bool.True, used: cost(m), path: "${m.path}x", note: launch_note })
        }
    }
    else if key == "v" {
        if cost(m) == 0 {
            base = start(m.seed, 1 + m.difficulty % 3)
            { ..base, note: "NOTICE: Level changed to ${level(base)} — brace the deck, then [send]. [Level]/V cycles again before building." }
        }
        else { { ..m, note: "ERROR: Level locked once you have built — [Reset] clears the bridge, then [Level]/V." } }
    }
    else if key == "h" or key == "u" or key == "r" or key == "l" or key == "w" or key == "a" or key == "s" or key == "d" {
        ## Build and move inputs stop short of the tape cap so the launch
        ## and the crossing beats always fit; the truck can never be
        ## stranded mid-gap by a full tape.
        if Str.count_utf8_bytes(m.path) >= max_path - 32 {
            { ..m, note: "ERROR: Input tape nearly full — [send] the truck or [Reset]." }
        } else if key == "h" { toggle(m, 0, key) }
        else if key == "u" { toggle(m, 1, key) }
        else if key == "r" { toggle(m, 2, key) }
        else if key == "l" { toggle(m, 3, key) }
        else { steer(m, key) }
    }
    else { { ..m, note: "ERROR: Unknown command '${raw}' — try help, [Hint], WASD/HURL/X." } }
}

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m| RocCap.beat_subscription(m.running and m.phase == "in_progress", 250)

## A crossing scores 1000 plus 10 for every unit of budget left; otherwise
## 50 for every segment the truck drove.
points : Model -> U64
points = |m| if m.phase == "won" { 1000 + 10 * (budget(m.difficulty) - m.used) } else { 50 * m.truck }

## Grade S-D for a crossing by budget kept (at least 40/30/20/10/0%);
## while building or rolling it is the provisional grade if the truck
## crosses at the current spend. A fall grades E past halfway, else F.
grade : Model -> Str
grade = |m| {
    spent = if m.running { m.used } else { cost(m) }
    left = if spent < budget(m.difficulty) { budget(m.difficulty) - spent } else { 0 }
    if m.phase == "lost" {
        if m.truck * 2 >= span(m.difficulty) { "E" } else { "F" }
    } else if left * 5 >= 2 * budget(m.difficulty) { "S" }
    else if left * 10 >= 3 * budget(m.difficulty) { "A" }
    else if left * 5 >= budget(m.difficulty) { "B" }
    else if left * 10 >= budget(m.difficulty) { "C" }
    else { "D" }
}

## ---- forecast and hint ---------------------------------------------------------

kind_name : U64 -> Str
kind_name = |kind| if kind == beam { "beam" } else if kind == cable { "cable" } else if kind == deck { "deck" } else { "member" }

dir_name : U64 -> Str
dir_name = |k| if k == 0 { "right" } else if k == 1 { "up" } else if k == 2 { "up-right" } else { "up-left" }

member_desc : Model, U64 -> Str
member_desc = |m, i| {
    j = i / 4
    x = column(m, j)
    y = row(m, j)
    if kind_of(m, i) == deck {
        "deck segment from column ${x.to_str()}"
    } else {
        "${kind_name(kind_of(m, i))} ${dir_name(i % 4)} from column ${x.to_str()} row ${y.to_str()}"
    }
}

Forecast : { breaks : U64, worst : U64, worst_stress : U64 }

## Solve the load with the truck on every segment: how many members peak
## over what they hold, and which member is weakest (highest peak share
## of its limit).
forecast : Model -> Forecast
forecast = |m| {
    solved = List.map(RocList.indices(span(m.difficulty)), |j| solve({ ..m, truck: j }).stress)
    List.fold(RocList.indices(List.len(m.members)), { breaks: 0, worst: missing, worst_stress: 0 }, |acc, i| {
        kind = kind_of(m, i)
        if !live(kind) { acc } else {
            peak = List.fold(solved, 0, |best, stress| {
                s = List.get(stress, i) ?? 0
                if s > best { s } else { best }
            })
            worse = acc.worst == missing or peak * holds(kind_of(m, acc.worst)) > acc.worst_stress * holds(kind)
            {
                breaks: acc.breaks + (if peak > holds(kind) { 1 } else { 0 }),
                worst: (if worse { i } else { acc.worst }),
                worst_stress: (if worse { peak } else { acc.worst_stress }),
            }
        }
    })
}

hint_text : Model -> Str
hint_text = |m|
    if m.phase == "won" and m.difficulty < 3 {
        "Hint: [Next] deals a new gap one level harder; [Reset] retries this design — trim members to save budget and score more."
    } else if m.phase == "won" {
        "Hint: [Next] deals a new gap at the same level (already the hardest); [Reset] retries this design — trim members to save budget and score more."
    } else if m.phase == "lost" {
        "Hint: [Reset] repairs this design — strengthen where it broke (x), then send again. [Next] deals a new gap at this level."
    } else if m.running {
        "Hint: watch for ! (over 3/4 load) and x (broken). [Reset] aborts back to building with your design kept."
    } else {
        f = forecast(m)
        spire_x = column(m, m.spire)
        if f.breaks > 0 and cost(m) == 0 {
            "Hint: hang deck joints from higher joints — cables (press H/U/R/L twice, cost 2) up-left and up-right toward the cliffs and the spire anchor (#, top row column ${spire_x.to_str()}). A short beam chord (cost 3) lets hangers share the load; watch the DANGER line fall."
        } else if f.breaks > 0 {
            worst_desc = member_desc(m, f.worst)
            worst_holds = holds(kind_of(m, f.worst))
            trim_text = if budget(m.difficulty) - cost(m) < 2 { " Budget nearly spent — cycle a member to a cable or remove it to free budget, or [Undo]." } else { "" }
            "Hint: weakest is the ${worst_desc}, peaking at ${f.worst_stress.to_str()}/${worst_holds.to_str()} under the truck; ${f.breaks.to_str()} member(s) forecast to break. Give its joints another supporter — a cable to a higher joint nearer an anchor (spire top column ${spire_x.to_str()}) — or turn a cable there into a beam.${trim_text}"
        } else {
            "Hint: forecast clear — no member breaks under the truck. [send]/X launches; removing a member saves budget worth 10 pts each if it stays clear."
        }
    }

## ---- view ----------------------------------------------------------------------

level : Model -> Str
level = |m| Record.level_name(m.difficulty)

## A member over three quarters of what it holds shows !.
strained : Model, U64 -> Bool
strained = |m, i| live(kind_of(m, i)) and 4 * (List.get(m.stress, i) ?? 0) > 3 * holds(kind_of(m, i))

## Anchors #, joints o (or . with nothing on them), the cursor @ and the
## truck T. Beams ===, cables ---, broken x.
joint_line : Model, U64 -> Str
joint_line = |m, y| {
    n = span(m.difficulty)
    parts = List.map(RocList.indices(n + 1), |x| {
        j = y * (n + 1) + x
        used = List.any(RocList.indices(List.len(m.members)), |i| live(kind_of(m, i)) and (i / 4 == j or far_end(m, i) == j))
        mark =
            if y == 0 and x == m.truck and m.running { "T" }
            else if j == m.cursor and !m.running { "@" }
            else if anchored(m, j) { "#" }
            else if used { "o" }
            else { "." }
        i = j * 4
        kind = kind_of(m, i)
        bar =
            if x == n { "" }
            else if strained(m, i) { if kind == cable { "-!-" } else { "=!=" } }
            else if kind == beam or kind == deck { "===" }
            else if kind == cable { "---" }
            else if kind == broken { " x " }
            else { "   " }
        "${mark}${bar}"
    })
    Str.join_with(parts, "")
}

upright : Model, U64 -> Str
upright = |m, i| {
    kind = kind_of(m, i)
    if strained(m, i) { "!" } else if kind == beam { "|" } else if kind == cable { ":" } else if kind == broken { "x" } else { " " }
}

## Diagonals between x and x + 1: / up-right from x, \ up-left from x + 1.
slant : Model, U64 -> Str
slant = |m, j| {
    rising = kind_of(m, j * 4 + 2)
    falling = kind_of(m, (j + 1) * 4 + 3)
    if strained(m, j * 4 + 2) or strained(m, (j + 1) * 4 + 3) { " ! " }
    else if live(rising) and live(falling) { " X " }
    else if rising == broken and live(falling) { "x\\ " }
    else if live(rising) and falling == broken { " /x" }
    else if live(rising) { " / " }
    else if live(falling) { " \\ " }
    else if rising == broken or falling == broken { " x " }
    else { "   " }
}

brace_line : Model, U64 -> Str
brace_line = |m, y| {
    n = span(m.difficulty)
    Str.join_with(List.map(RocList.indices(n + 1), |x| {
        j = y * (n + 1) + x
        if x == n { upright(m, j * 4 + 1) } else { "${upright(m, j * 4 + 1)}${slant(m, j)}" }
    }), "")
}

lattice : Model -> Str
lattice = |m| "${joint_line(m, 2)}\n${brace_line(m, 1)}\n${joint_line(m, 1)}\n${brace_line(m, 0)}\n${joint_line(m, 0)}"

notice : Model -> Str
notice = |m|
    if m.phase == "won" and m.difficulty < 3 { "The truck made it across — ${points(m).to_str()} pts, grade ${grade(m)}! [Next] for a harder gap, [Reset] to retry this design for a better score." }
    else if m.phase == "won" { "The truck made it across — ${points(m).to_str()} pts, grade ${grade(m)}! [Next] for a new gap at the same level, [Reset] to retry this design for a better score." }
    else if m.phase == "lost" { "The bridge gave way after ${m.truck.to_str()} segment(s) — ${points(m).to_str()} pts, grade ${grade(m)}. [Reset] repairs this design, [Next] deals a new gap." }
    else if m.running { "The truck is crossing: at segment ${m.truck.to_str()} of ${span(m.difficulty).to_str()}. [Reset] aborts back to building." }
    else { "Brace the deck, then [send]/X sends the truck. Crossing now would grade ${grade(m)}." }

view : Model -> Str
view = |m| {
    spent = if m.running { m.used } else { cost(m) }
    gone = List.count_if(m.members, |kind| kind == broken)
    potential = 1000 + 10 * (budget(m.difficulty) - spent)
    next_text = if m.difficulty < 3 { "a harder gap" } else { "a new gap at the same level" }
    goal = "Goal: brace the deck within budget, then [send] the truck across all ${span(m.difficulty).to_str()} segments. Crossing scores ${potential.to_str()} pts (1000 + 10 per budget left); a fall scores 50 per segment. Winning, then [Next], deals ${next_text}. Grade S/A/B/C/D keeps at least 40/30/20/10/0% of budget; a fall grades E past halfway, else F."
    cursor_text = if m.running { "" } else { "  Cursor column ${column(m, m.cursor).to_str()} row ${row(m, m.cursor).to_str()}" }
    status = "Budget ${spent.to_str()} of ${budget(m.difficulty).to_str()}  Truck ${truck_weight(m.difficulty).to_str()} at ${m.truck.to_str()} of ${span(m.difficulty).to_str()}  Broken ${gone.to_str()}${cursor_text}"
    f = forecast(m)
    danger =
        if !m.running and m.phase == "in_progress" and f.breaks > 0 {
            worst_desc = member_desc(m, f.worst)
            worst_holds = holds(kind_of(m, f.worst))
            member_word = if f.breaks == 1 { "member breaks" } else { "members break" }
            "\nDANGER: ${f.breaks.to_str()} ${member_word} under the truck! Weakest: ${worst_desc} peaks ${f.worst_stress.to_str()}/${worst_holds.to_str()}."
        } else { "" }
    note_line = if m.note == "" { "" } else { "\n${m.note}" }
    ## Verbatim typed commands for this state only: [Undo] appears once
    ## there is a build input to undo, [Level] only before building
    ## locks it, and rolling/finished rows drop the build controls.
    buttons =
        if m.phase != "in_progress" { "Buttons: [Next] [Reset] [Hint] [help]" }
        else if m.running { "Buttons: [Reset] [Hint] [help]" }
        else {
            undo_button = if m.path == "" { "" } else { " [Undo]" }
            level_button = if cost(m) == 0 { " [Level]" } else { "" }
            "Buttons: [left] [up] [down] [right] [member-right] [member-up] [member-up-right] [member-up-left] [send] [Hint]${undo_button}${level_button} [Reset] [help]"
        }
    grade_note = if m.phase == "in_progress" { " (provisional)" } else { "" }
    "BRIDGE BUILDER  ${level(m)}  tick ${m.clock.to_str()}  ${points(m).to_str()} pts  Grade ${grade(m)}${grade_note}\n${goal}\n${status}${danger}\n${lattice(m)}\n${notice(m)}${note_line}\n${buttons}\n${help_text}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), id_cohort_spec(m))

id_raw_records : Model -> Str
id_raw_records = |m| {
    spent = if m.running { m.used } else { cost(m) }
    Record.completion({
        app_id: "bridge-builder", title: "Bridge Builder", phase: m.phase, level: level(m), difficulty: m.difficulty, score: points(m),
        fields: [{ name: "progress", value: m.truck }, { name: "spent", value: spent }, { name: "ticks", value: m.clock }],
    })
}

## ---- snapshot ------------------------------------------------------------------

## Replays keys, with a dot for each beat.
play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, tape_key)

## A dot on the tape is a manual tick.
tape_key : Model, Str -> Model
tape_key = |m, key| if key == "." { update(m, 1, "tick") } else { update(m, 1, key) }

# The header holds the seed and the level; the tape holds every accepted
# build, move, launch and beat input, so restore rebuilds the bridge and
# replays the crossing. The transient note (hint/feedback) is not saved.
snapshot : Model -> Str
snapshot = |m| Tape.write("BB1", m.seed, m.difficulty, m.path)

restore : Str -> Model
restore = |text| Tape.replay(text, "BB1", { seeds: seed_count, levels: 3, budget: max_path }, start, tape_key, snapshot) ?? init(0)

## ---- tests -------------------------------------------------------------------

beats : U64 -> Str
beats = |n| Str.join_with(List.repeat(".", n), "")

repeat : Str, U64 -> Str
repeat = |text, n| Str.join_with(List.repeat(text, n), "")

## Seed 0 on Normal: cables hang the deck from a short top chord and from
## the spire.
build_zero : Str
build_zero = "llwrrdsllwhdsllwllddsrrdrrwhdsrrwh"

route_zero : Str
route_zero = "${build_zero}x${beats(15)}"

## Hard seed 0 (spire top column 7): cables hang the deck and the row
## above toward the cliffs and spire, two short beams tie the top chord
## to the spire. Costs 45 of the 60 budget.
hard_build : Str
hard_build = "arrduulldlldlldduuduurrddrrdrraaaaaaaaawrdrrlldlldllddrrdrrduddrrdllaaaawh"

expect {
    out = play(init(0), route_zero)
    out.phase == "won" and out.truck == 8 and out.clock == 16 and out.used == 25 and points(out) == 1200
    and List.count_if(out.members, |kind| kind == broken) == 0 and restore(snapshot(out)) == out
}
## The bare deck snaps under the truck.
expect {
    out = play(init(0), "x..")
    out.phase == "lost" and out.truck == 1 and out.clock == 3 and points(out) == 50
    and List.keep_if(RocList.indices(List.len(out.members)), |i| kind_of(out, i) == broken) == [0, 8, 12, 16, 20, 24, 28]
}
expect {
    out = play(init(0), "x")
    out.truck == 0 and out.clock == 1 and List.take_first(out.stress, 12) == [7, 0, 0, 0, 5, 0, 0, 0, 3, 0, 0, 0]
}
expect {
    out = play(init(0), "${build_zero}x")
    List.take_first(out.stress, 32) == [3, 0, 0, 0, 3, 0, 0, 3, 2, 0, 0, 2, 1, 0, 0, 2, 1, 0, 0, 0, 2, 0, 2, 0, 3, 0, 2, 0, 3, 0, 3, 0]
}
expect init(0).spire == 20 and start(0, 1).spire == 16 and start(0, 3).spire == 29 and init(5).spire == 20 and init(37).spire == 22
expect kind_of(play(init(0), "l"), 7) == beam and cost(play(init(0), "l")) == 3 and kind_of(play(init(0), "ll"), 7) == cable
expect kind_of(play(init(0), "lll"), 7) == nothing and play(init(0), "lll").path == "lll"
## The deck stays, and nothing joins two anchors.
expect play(init(0), "h").path == "" and play(init(0), "awu").path == "aw"
expect cost(play(init(0), repeat("u", 16))) == 3
expect {
    out = play(init(0), "wah${repeat("dh", 7)}wh${repeat("ah", 6)}ah")
    cost(out) == 45 and Str.count_utf8_bytes(out.path) == 32
}
expect play(init(0), "xsh").path == "x" and play(init(0), ".").path == ""
## Bug fix: moving the cursor no longer locks the level; only building
## does, so "dv" now reaches Hard instead of silently staying Normal.
expect play(init(0), "dv").difficulty == 3 and update(init(0), 1, "v").difficulty == 3
expect restore("BB1") == init(0) and restore("BB1994") == init(0) and restore("BB1992") == init(89) and restore("XX1102") == init(0)
expect {
    out = play(init(0), route_zero)
    update(out, 1, "x").path == out.path and update(out, 1, "tick").path == out.path and wants(out) == wants(init(0))
}
expect Str.contains(view(init(0)), "Budget 0 of 45  Truck 12 at 0 of 8  Broken 0")
expect Str.contains(records(play(init(0), route_zero)), "\"p1\":1200")
expect update(init(0), 1, "member-up-left") == update(init(0), 1, "l") and update(play(init(0), "ll"), 1, "undo") == play(init(0), "l")
expect {
    done = play(init(0), route_zero)
    nxt = update(done, 1, "next")
    nxt.phase == "in_progress" and nxt.seed == 1 and update(init(0), 1, "next").path == "" and update(play(start(0, 3), "l"), 1, "reset").difficulty == 3
}
expect Str.contains(view(init(0)), "break under the truck") and Str.contains(view(init(0)), "[send]")

# Oracle: help, ?, and [help] are non-mutating across building, running, and
# finished states (never touching path/undo/snapshot) and show rules in view.
expect {
    m0 = init(0)
    building = play(m0, "ll")
    running = play(m0, "${build_zero}x")
    done = play(m0, route_zero)
    v = view(m0)
    update(m0, 1, "help") == m0
    and update(m0, 1, "?") == m0
    and update(m0, 1, "[help]") == m0
    and update(building, 1, "help") == building
    and update(running, 1, "?") == running
    and update(done, 1, "help") == done
    and snapshot(update(building, 1, "help")) == snapshot(building)
    and update(building, 1, "help").path == "ll"
    and Str.contains(v, "[help]")
    and Str.contains(v, "Help (?/help):")
    and Str.contains(v, "beam cost 3 holds 24")
    and Str.contains(v, "cable cost 2 holds 16")
}

## Easy seed 0 wins too, so the level ladder is climbable from the bottom.
expect {
    out = play(start(0, 1), "lldlldrrddrraaaawrrdhdhx${beats(11)}")
    out.phase == "won" and out.truck == 6 and out.clock == 12 and out.used == 16 and points(out) == 1140
    and restore(snapshot(out)) == out
}
## A collapse is repaired, not rebuilt: reset after the fall keeps the
## design (whole again), the missing bracing is added, and the truck
## crosses. The snapshot of the repaired state restores it exactly,
## apart from the transient note.
expect {
    lost = play(init(0), "llwrrdsllwhdsllwllx${beats(10)}")
    repaired = update(lost, 1, "[Reset]")
    done = play(repaired, "ddsrrdrrwhdsrrwhx${beats(15)}")
    lost.phase == "lost" and lost.truck == 5
    and repaired.phase == "in_progress" and repaired.truck == 0 and repaired.clock == 0
    and repaired.path == "llwrrdsllwhdsllwll" and cost(repaired) == 13
    and restore(snapshot(repaired)) == { ..repaired, note: "" }
    and done.phase == "won" and done.used == 25 and points(done) == 1200
}
## Next escalates after a win (capped at Hard), holds the level after a
## fall, and explains itself instead of silently doing nothing mid-game.
expect {
    done = play(init(0), route_zero)
    harder = update(done, 1, "[Next]")
    same = update(play(init(0), "x.."), 1, "next")
    capped = update({ ..done, difficulty: 3 }, 1, "next")
    early = update(init(0), 1, "next")
    harder.seed == 1 and harder.difficulty == 3
    and same.seed == 1 and same.difficulty == 2
    and capped.difficulty == 3
    and early.path == "" and Str.contains(early.note, "Finish this crossing")
}
## Hint names the spire and the weakest member, stays off the tape, and
## reports a clear forecast once the bridge is sound. Refused inputs
## explain themselves in the note and change nothing else.
expect {
    m0 = init(0)
    hinted = update(m0, 1, "[Hint]")
    ready = play(m0, build_zero)
    Str.contains(hinted.note, "Hint:") and Str.contains(hinted.note, "spire")
    and hinted.path == "" and snapshot(hinted) == snapshot(m0)
    and Str.contains(update(ready, 1, "hint").note, "forecast clear")
    and Str.contains(update(m0, 1, "h").note, "Deck segments are fixed")
    and update(m0, 1, "h").members == m0.members
    and Str.contains(play(m0, "aa").note, "Edge of the lattice") and play(m0, "aa").path == "a"
    and Str.contains(update(m0, 1, "zzz").note, "Unknown command")
    and Str.contains(update(m0, 1, "undo").note, "Nothing to undo")
    and Str.contains(update(m0, 1, "tick").note, "not launched")
}
## Over-budget and level-lock refusals are explained, not silent.
expect {
    full = play(init(0), "wah${repeat("dh", 7)}wh${repeat("ah", 6)}ah")
    refused = update(full, 1, "h")
    built = play(init(0), "ll")
    Str.contains(refused.note, "Over budget") and cost(refused) == 45 and refused.path == full.path
    and Str.contains(update(built, 1, "v").note, "Level locked") and update(built, 1, "v").difficulty == 2
    and update(play(init(0), "d"), 1, "[Level]").difficulty == 3
}
## Declared buttons and aliases drive the same actions as the keys,
## including the bracketed forms the old view advertised but the old
## canon dropped ([next], [reset], [undo]) and the [down] button that
## used to collide with the V level key.
expect update(init(0), 1, "[left]") == update(init(0), 1, "a")
    and update(init(0), 1, "<") == update(init(0), 1, "a")
    and update(play(init(0), "w"), 1, "[down]") == play(init(0), "ws")
    and update(play(init(0), "ll"), 1, "[Undo]") == play(init(0), "l")
    and update(init(0), 1, "[send]") == update(init(0), 1, "x")
    and update(play(init(0), "x.."), 1, "retry") == update(play(init(0), "x.."), 1, "[Reset]")
## The view carries a goal line, a DANGER forecast naming the weakest
## member, and the declared button row.
expect {
    v = view(init(0))
    Str.contains(v, "Goal:") and Str.contains(v, "DANGER: 6 members break under the truck!")
    and Str.contains(v, "Weakest: deck segment from column 0 peaks 19/14")
    and Str.contains(v, "[Hint]") and Str.contains(v, "[down]") and !Str.contains(v, "[v]")
    and Str.contains(view(play(init(0), route_zero)), "[Next]")
}
## Launching into a forecast collapse warns; launching clear says so;
## building while the truck rolls is refused with a reason.
expect Str.contains(update(init(0), 1, "x").note, "DANGER")
    and Str.contains(play(init(0), "${build_zero}x").note, "Forecast clear")
    and Str.contains(update(play(init(0), "${build_zero}x"), 1, "h").note, "building is locked")
## Word commands and uppercase aliases drive the same actions as the
## keys and declared buttons, in any case, bracketed or not.
expect update(init(0), 1, "UP") == update(init(0), 1, "w")
    and update(init(0), 1, "Down") == update(init(0), 1, "s")
    and update(init(0), 1, "[LEFT]") == update(init(0), 1, "a")
    and update(init(0), 1, "→") == update(init(0), 1, "d")
    and update(init(0), 1, "[MEMBER-UP-LEFT]") == update(init(0), 1, "l")
    and update(init(0), 1, "Member-Up") == update(init(0), 1, "u")
    and update(init(0), 1, "SEND") == update(init(0), 1, "x")
    and update(init(0), 1, "Launch") == update(init(0), 1, "x")
    and update(init(0), 1, "LEVEL") == update(init(0), 1, "v")
    and update(init(0), 1, "Hint") == update(init(0), 1, "hint")
    and update(init(0), 1, "HELP") == init(0)
    and update(play(init(0), "ll"), 1, "UNDO") == play(init(0), "l")
    and update(play(init(0), "x.."), 1, "REPAIR") == update(play(init(0), "x.."), 1, "reset")
    and update(play(init(0), route_zero), 1, "NEXT") == update(play(init(0), route_zero), 1, "next")
## A win and a fall played to completion through word commands.
expect {
    won = play(update(play(init(0), build_zero), 1, "SEND"), beats(15))
    lost = play(update(init(0), 1, "LAUNCH"), "..")
    won.phase == "won" and points(won) == 1200 and restore(snapshot(won)) == won
    and lost.phase == "lost" and lost.truck == 1 and points(lost) == 50
}
## Unknown and empty input are named as such even while the truck
## rolls or after the crossing, undo after a result says the crossing
## is over (not that the truck rolls), and Next mid-crossing explains
## itself. None of them touch the tape.
expect {
    running = play(init(0), "${build_zero}x")
    done = play(init(0), route_zero)
    Str.contains(update(running, 1, "zzz").note, "Unknown command")
    and update(running, 1, "zzz").path == running.path
    and Str.contains(update(running, 1, "").note, "Empty command")
    and Str.contains(update(done, 1, "zzz").note, "Unknown command")
    and Str.contains(update(done, 1, "undo").note, "Crossing over")
    and !Str.contains(update(done, 1, "undo").note, "truck rolls")
    and Str.contains(update(running, 1, "next").note, "Truck is rolling")
}
## A horizontal cable warns that it carries nothing instead of
## silently costing budget, and with only 2 budget left a diagonal
## slot gets its cable directly rather than being stranded empty by
## the unaffordable beam. The direct cable replays from snapshot.
expect kind_of(play(init(0), "wwhh"), 76) == cable
expect cost(play(init(0), "wwhh")) == 2
expect Str.contains(play(init(0), "wwhh").note, "Horizontal cable carries nothing")
expect cost(play(init(0), "wah${repeat("dh", 7)}wh${repeat("ah", 6)}ah")) == 45
expect kind_of(play(play(init(0), "wah${repeat("dh", 7)}wh${repeat("ah", 6)}ah"), "dhdhsr"), 46) == cable
expect cost(play(play(init(0), "wah${repeat("dh", 7)}wh${repeat("ah", 6)}ah"), "dhdhsr")) == 45
expect Str.contains(play(play(init(0), "wah${repeat("dh", 7)}wh${repeat("ah", 6)}ah"), "dhdhsr").note, "placed a cable instead")
expect restore(snapshot(play(play(init(0), "wah${repeat("dh", 7)}wh${repeat("ah", 6)}ah"), "dhdhsr"))) == play(play(init(0), "wah${repeat("dh", 7)}wh${repeat("ah", 6)}ah"), "dhdhsr")
## Records report what building has spent, not only the launch cost;
## Reset while the truck rolls keeps the design; level and Next
## successes say what changed, including the Hard cap.
expect {
    done = play(init(0), route_zero)
    aborted = update(play(init(0), "llx"), 1, "RESET")
    records(play(init(0), "ll")) != records(init(0))
    and aborted.phase == "in_progress" and aborted.path == "ll" and cost(aborted) == 2
    and records(aborted) != records(init(0))
    and Str.contains(update(init(0), 1, "v").note, "Level changed to")
    and Str.contains(update(done, 1, "next").note, "one level harder")
    and Str.contains(update({ ..done, difficulty: 3 }, 1, "next").note, "same level")
    and Str.contains(update(play(init(0), "x.."), 1, "next").note, "same level")
}
## Scoring and escalation feedback in the view: the result line names
## the points, Hard does not promise a harder gap, and the building
## row labels Reset as clearing and shows the cursor position.
expect {
    done = play(init(0), route_zero)
    capped = { ..done, difficulty: 3 }
    Str.contains(view(done), "made it across — 1200 pts")
    and Str.contains(view(play(init(0), "x..")), "gave way after 1 segment(s) — 50 pts")
    and Str.contains(view(capped), "new gap at the same level")
    and Str.contains(hint_text(capped), "same level")
    and Str.contains(view(init(0)), "Cursor column 1 row 0")
    and Str.contains(view(init(0)), "Buttons: [left]")
    and Str.contains(view(init(0)), "@ cursor")
}

## Hard is winnable well inside budget: the design above costs 45 of
## 60, peaks below every member limit, and crosses with nothing
## broken. (A prior solver reported no Hard win at full budget; that
## was a search limit, not the balance — no budget change needed.)
expect {
    out = play(start(0, 3), "${hard_build}x${beats(19)}")
    out.phase == "won" and out.truck == 10 and out.clock == 20 and out.used == 45
    and points(out) == 1150 and grade(out) == "B"
    and List.count_if(out.members, |kind| kind == broken) == 0
    and restore(snapshot(out)) == out
}
## Grades S-F: the known Normal build grades S, Hard above B, a
## fall past halfway E and an early fall F; thresholds by budget kept.
expect {
    done = play(init(0), route_zero)
    grade(done) == "S"
    and grade({ ..done, used: 31 }) == "A"
    and grade({ ..done, used: 40 }) == "C"
    and grade({ ..done, used: 44 }) == "D"
    and grade(play(init(0), "llwrrdsllwhdsllwllx${beats(10)}")) == "E"
    and grade(play(init(0), "x..")) == "F"
    and Str.contains(view(done), "grade S")
    and Str.contains(view(init(0)), "Grade S (provisional)")
}
## The Buttons: row is verbatim typed commands, state-aware ([Undo]
## only with a build input, [Level] only before building, build
## controls gone while rolling/finished), and junk or refused input
## is a loud ERROR: that changes nothing but the note. Hint is a
## NOTICE: and stays off the tape.
expect {
    m0 = init(0)
    built = play(m0, "ll")
    done = play(m0, route_zero)
    junk = update(built, 1, "zzz")
    Str.contains(view(m0), "Buttons: [left] [up] [down] [right] [member-right] [member-up] [member-up-right] [member-up-left] [send] [Hint] [Level] [Reset] [help]")
    and !Str.contains(view(m0), "[Undo]")
    and Str.contains(view(built), "[send] [Hint] [Undo] [Reset] [help]")
    and !Str.contains(view(built), "[Level]")
    and Str.contains(view(play(m0, "${build_zero}x")), "Buttons: [Reset] [Hint] [help]")
    and Str.contains(view(done), "Buttons: [Next] [Reset] [Hint] [help]")
    and Str.contains(junk.note, "ERROR: Unknown command")
    and junk.path == built.path and junk.members == built.members and junk.cursor == built.cursor
    and junk.clock == built.clock and junk.phase == built.phase and junk.truck == built.truck
    and snapshot(junk) == snapshot(built)
    and Str.contains(update(m0, 1, "h").note, "ERROR: Deck segments are fixed")
    and update(m0, 1, "h").members == m0.members
    and Str.contains(update(m0, 1, "hint").note, "NOTICE: Hint:")
    and snapshot(update(m0, 1, "hint")) == snapshot(m0)
}

# OptionalCap runtime refusal degrades cleanly: refused cap is dropped from wants and app keeps working.
expect {
    base = init(1)
    refused = update(base, 1, "{\"cap\":\"subscription\",\"spec\":\"time.tick:100\",\"ok\":false,\"error\":\"cap_denied\"}")
    after_help = update(refused, 1, "help")
    granted = update(refused, 1, "{\"cap\":\"subscription\",\"spec\":\"time.tick:100\",\"ok\":true}")
    OptionalCap.is_refused(refused.refused_caps, "time.tick")
        and !Str.contains(wants(refused), "time.tick")
        and view(refused) != ""
        and view(after_help) != ""
        and !OptionalCap.is_refused(granted.refused_caps, "time.tick")
}

# Dynamic Cohort: selecting difficulty updates emitted board_variant and score_multiplier_pct.
expect {
    base = init(1)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    hard_rec = records(hard_m)
    easy_rec = records(easy_m)
    Str.contains(hard_rec, "\"board_variant\":\"diff:hard\"")
        and Str.contains(hard_rec, "\"score_multiplier_pct\":150")
        and Str.contains(easy_rec, "\"board_variant\":\"diff:easy\"")
        and Str.contains(easy_rec, "\"score_multiplier_pct\":75")
}
