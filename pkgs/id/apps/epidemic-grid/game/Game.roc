# Epidemic Grid: an SIR outbreak sandbox on a contact grid.
#
# Every square of the grid holds one person, who is susceptible, infected
# or recovered. You set three knobs, place patient zero, and watch the
# outbreak run. Each tick, in fixed square order:
#
#   1. Mobility: each person has a mobility in 10 chance to swap places with
#      a random neighbour.
#   2. Spread: a susceptible person with k infected neighbours catches it
#      with chance k x transmission x 10%, capped at certain.
#   3. Recovery: an infected person recovers after the recovery number of
#      ticks and stays immune.
#
# Every draw comes from one Park-Miller stream on the seed, so the same
# seed, knobs and patient zero always give the same outbreak. The chart
# under the grid stacks the three compartments over time.
#
# Goal: end the outbreak with at least three quarters of the town never
# infected (WIN, graded S/A/B/C; grades A and S need challenge 7+, the
# default knobs, so turning the outbreak off cannot farm a top grade).
# Reset after the run returns to your exact setup for a rematch; Next
# deals the next seed with the same setup and one knob turned harder.
#
# Small is 12 by 8 people, Medium 16 by 10 and Large 20 by 12.
import rng.Rng
import lib.RocList
import kit.Tape
import primitives.Cohort

Person : { status : U64, days : U64 }
Count : { sick : U64, immune : U64 }
Model : {
    seed : U64, size : U64, people : List(Person), rng : U64, transmission : U64, recovery : U64, mobility : U64,
    cursor : U64, clock : U64, history : List(Count), phase : Str, path : Str,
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

missing : U64
missing = 9999

max_path : U64
max_path = 600

## An outbreak still going at this tick is called off.
tick_cap : U64
tick_cap = 500

seed_count : U64
seed_count = 90

susceptible : U64
susceptible = 0

infected : U64
infected = 1

recovered : U64
recovered = 2

chart_rows : U64
chart_rows = 6

chart_columns : U64
chart_columns = 32

width : U64 -> U64
width = |size| if size == 1 { 12 } else if size == 2 { 16 } else { 20 }

height : U64 -> U64
height = |size| if size == 1 { 8 } else if size == 2 { 10 } else { 12 }

start : U64, U64 -> Model
start = |seed, size| {
    s = seed % seed_count
    {
        seed: s, size, people: List.repeat({ status: susceptible, days: 0 }, width(size) * height(size)), rng: s + 1,
        transmission: 2, recovery: 3, mobility: 2, cursor: (height(size) / 2) * width(size) + width(size) / 2,
        clock: 0, history: [{ sick: 0, immune: 0 }], phase: "in_progress", path: "",
        difficulty: "normal",
    }
}

init : U64 -> Model
init = |seed| start(seed, 2)

## ---- the outbreak --------------------------------------------------------------

## The square next door in direction 0 north, 1 east, 2 south or 3 west.
neighbour : U64, U64, U64 -> U64
neighbour = |size, c, dir| {
    w = width(size)
    x = c % w
    y = c / w
    if dir == 0 { if y > 0 { c - w } else { missing } }
    else if dir == 1 { if x + 1 < w { c + 1 } else { missing } }
    else if dir == 2 { if y + 1 < height(size) { c + w } else { missing } }
    else if x > 0 { c - 1 } else { missing }
}

person_at : List(Person), U64 -> Person
person_at = |people, c| List.get(people, c) ?? { status: susceptible, days: 0 }

tally : List(Person) -> Count
tally = |people| { sick: List.count_if(people, |p| p.status == infected), immune: List.count_if(people, |p| p.status == recovered) }

Mixing : { people : List(Person), rng : U64 }

mix : Model -> Mixing
mix = |m|
    List.fold(RocList.indices(List.len(m.people)), { people: m.people, rng: m.rng }, |acc, c| {
        roll = Rng.park_miller_sample(acc.rng, 10)
        if roll.index < m.mobility {
            way = Rng.park_miller_sample(roll.rng, 4)
            q = neighbour(m.size, c, way.index)
            if q == missing {
                { ..acc, rng: way.rng }
            } else {
                here = person_at(acc.people, c)
                there = person_at(acc.people, q)
                swapped = List.set(List.set(acc.people, c, there) ?? acc.people, q, here) ?? acc.people
                { people: swapped, rng: way.rng }
            }
        } else { { ..acc, rng: roll.rng } }
    })

Spreading : { next_people : List(Person), rng : U64 }

spread : Model, Mixing -> Spreading
spread = |m, mixed|
    List.fold(RocList.indices(List.len(mixed.people)), { next_people: [], rng: mixed.rng }, |acc, c| {
        p = person_at(mixed.people, c)
        if p.status == susceptible {
            exposed = List.count_if(RocList.indices(4), |dir| {
                q = neighbour(m.size, c, dir)
                q != missing and person_at(mixed.people, q).status == infected
            })
            if exposed == 0 {
                { ..acc, next_people: List.append(acc.next_people, p) }
            } else {
                roll = Rng.park_miller_sample(acc.rng, 100)
                odds = exposed * m.transmission * 10
                caught = roll.index < (if odds > 100 { 100 } else { odds })
                { next_people: List.append(acc.next_people, if caught { { status: infected, days: 0 } } else { p }), rng: roll.rng }
            }
        } else if p.status == infected {
            healed = if p.days + 1 >= m.recovery { { status: recovered, days: 0 } } else { { status: infected, days: p.days + 1 } }
            { ..acc, next_people: List.append(acc.next_people, healed) }
        } else {
            { ..acc, next_people: List.append(acc.next_people, p) }
        }
    })

tick : Model -> Model
tick = |m| {
    after = spread(m, mix(m))
    { ..m, people: after.next_people, rng: after.rng, clock: m.clock + 1, history: List.append(m.history, tally(after.next_people)) }
}

sick_now : Model -> U64
sick_now = |m| List.count_if(m.people, |p| p.status == infected)

## Steps until `ticks_left` run out or the outbreak is over.
advance : Model, U64 -> Model
advance = |m, ticks_left| {
    stepped = tick(m)
    if sick_now(stepped) == 0 or stepped.clock >= tick_cap { { ..stepped, phase: "ended" } }
    else if ticks_left <= 1 { stepped }
    else { advance(stepped, ticks_left - 1) }
}

## ---- play ----------------------------------------------------------------------

## Patient zero: toggle the person under the cursor before the first tick.
infect : Model -> Model
infect = |m| {
    p = person_at(m.people, m.cursor)
    flipped = if p.status == infected { { status: susceptible, days: 0 } } else { { status: infected, days: 0 } }
    people = List.set(m.people, m.cursor, flipped) ?? m.people
    { ..m, people, history: [tally(people)], path: "${m.path}x" }
}

steer : Model, Str -> Model
steer = |m, key| {
    w = width(m.size)
    x = m.cursor % w
    y = m.cursor / w
    moved =
        if key == "w" and y > 0 { m.cursor - w }
        else if key == "s" and y + 1 < height(m.size) { m.cursor + w }
        else if key == "a" and x > 0 { m.cursor - 1 }
        else if key == "d" and x + 1 < w { m.cursor + 1 }
        else { missing }
    if moved == missing { mark(m, "b") } else { { ..m, cursor: moved, path: "${m.path}${key}" } }
}

## Goal: finish with at least three quarters of the town untouched.
goal : Model -> U64
goal = |m| List.len(m.people) * 3 / 4

## How hard the knobs make the outbreak; the defaults sum to 7. Grades
## A and S need at least that, so zeroing transmission (or otherwise
## softening every knob) wins at most a B instead of farming an S.
challenge : Model -> U64
challenge = |m| m.transmission + m.mobility + m.recovery

won : Model -> Bool
won = |m| m.phase == "ended" and sick_now(m) == 0 and untouched(m) >= goal(m)

grade : Model -> Str
grade = |m|
    if m.phase != "ended" { "-" }
    else if sick_now(m) > 0 { "C" }
    else if untouched(m) * 10 >= List.len(m.people) * 9 and challenge(m) >= 7 { "S" }
    else if untouched(m) >= goal(m) and challenge(m) >= 7 { "A" }
    else if untouched(m) * 2 >= List.len(m.people) { "B" }
    else { "C" }

## ---- rejection and hint marks --------------------------------------------------
##
## A refused command (or Hint) appends one mark letter to the tape, so the
## notice it raises is part of the state: snapshots restore it exactly and
## legacy tapes, which never contain marks, replay unchanged. A new mark
## replaces a trailing one, and marks never take the tape's last slot,
## which is reserved so G can always finish a run. Pressing a mark letter
## directly just shows its advice line.
## p place patient zero first, l setup locked, f finished, b blocked by
## the edge, j Next not yet, u nothing to undo, q unknown command,
## k size already set, h hint.

is_code : U8 -> Bool
is_code = |b| b == 104 or b == 112 or b == 108 or b == 102 or b == 98 or b == 106 or b == 117 or b == 113 or b == 107

path_len : Model -> U64
path_len = |m| Str.count_utf8_bytes(m.path)

mark : Model, Str -> Model
mark = |m, code| {
    bytes = Str.to_utf8(m.path)
    last = List.last(bytes) ?? 0
    if is_code(last) { { ..m, path: "${Str.from_utf8(List.drop_last(bytes, 1)) ?? m.path}${code}" } }
    else if List.len(bytes) < max_path - 1 { { ..m, path: "${m.path}${code}" } }
    else { m }
}

strip_codes : List(U8) -> List(U8)
strip_codes = |bytes| {
    last = List.last(bytes) ?? 0
    if is_code(last) { strip_codes(List.drop_last(bytes, 1)) } else { bytes }
}

## The tape without any trailing mark: empty means no setup yet, even if
## a refused command or a hint was the only input so far.
setup_path : Model -> Str
setup_path = |m| Str.from_utf8(strip_codes(Str.to_utf8(m.path))) ?? m.path

code_notice : Model -> Str
code_notice = |m| {
    last = List.last(Str.to_utf8(m.path)) ?? 0
    if last == 112 { "Not yet: place patient zero with X before N or G." }
    else if last == 108 { "Locked: knobs, cursor and patient zero are fixed once ticks start. N steps, G runs, Reset retries your setup." }
    else if last == 102 { "Finished: Next deals a harder rematch, Reset retries this setup." }
    else if last == 98 { "Blocked: the cursor is at the edge of town." }
    else if last == 106 { "Not yet: Next unlocks when the outbreak ends." }
    else if last == 117 { if m.clock > 0 { "Undo is setup-only. Reset returns to your setup." } else { "Nothing to undo yet." } }
    else if last == 113 { "Unknown command. Try WASD, X, T, R, M, N, G, V, Hint, Undo, Next or Reset." }
    else if last == 107 { "Size is set once setup starts. Reset clears setup, then V changes size." }
    else if last == 104 { hint_text(m) }
    else { "" }
}

## Undo during setup replays the tape without its last setup key; a
## trailing mark is skipped, so Undo after a refusal still undoes setup.
undo_setup : Model -> Model
undo_setup = |m| {
    setup = setup_path(m)
    if m.clock != 0 or setup == "" { mark(m, "u") }
    else {
        bytes = List.drop_last(Str.to_utf8(setup), 1)
        match Str.from_utf8(bytes) {
            Ok(shorter) => play(start(m.seed, m.size), shorter)
            Err(_) => m
        }
    }
}

## The setup part of the tape: everything before the first tick key.
setup_prefix_bytes : List(U8) -> List(U8)
setup_prefix_bytes = |bytes| {
    first = List.first(bytes) ?? 0
    if first == 0 or first == 110 or first == 103 { [] }
    else { List.prepend(setup_prefix_bytes(List.drop_first(bytes, 1)), first) }
}

setup_prefix : Model -> Str
setup_prefix = |m| Str.from_utf8(strip_codes(setup_prefix_bytes(Str.to_utf8(m.path)))) ?? ""

## Reset clears setup before the run; once ticks have run it returns to
## the exact setup (knobs, cursor, patient zero) for a rematch instead of
## dropping it.
reset_model : Model -> Model
reset_model = |m| if m.clock == 0 { start(m.seed, m.size) } else { play(start(m.seed, m.size), setup_prefix(m)) }

## Next deals the next seed with the same setup and one knob harder:
## transmission first, then mobility, then recovery, each capped at its
## top so the bump never wraps round to easier. The bump is a tape key,
## so snapshots replay it.
next_model : Model -> Model
next_model = |m| {
    dealt = play(start(m.seed + 1, m.size), setup_prefix(m))
    if path_len(dealt) >= max_path - 1 { dealt }
    else if dealt.transmission < 9 { play(dealt, "t") }
    else if dealt.mobility < 9 { play(dealt, "m") }
    else if dealt.recovery < 9 { play(dealt, "r") }
    else { dealt }
}

## Commands are case-insensitive, so the button-row labels ([Up], [Place],
## [Step], [Run], [Hint], [Undo], [Next], [Reset]) and the uppercase keys
## in the hint line are accepted exactly as written.
lower : Str -> Str
lower = |text| Str.from_utf8(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b })) ?? text

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d, size: if d == "easy" { 0 } else if d == "hard" or d == "insane" or d == "expert" { 2 } else { 1 } }
            Err(_) => { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
        }
    } else {
        { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
    }
}

id_cohort_base_update : Model, U64, Str -> Model
id_cohort_base_update = |m, _pid, raw_key| {
    lowered = lower(raw_key)
    key =
        if lowered == "up" or lowered == "^" or lowered == "north" { "w" }
        else if lowered == "down" or lowered == "south" { "s" }
        else if lowered == "v" and setup_path(m) != "" { "s" }
        else if lowered == "left" or lowered == "<" or lowered == "west" { "a" }
        else if lowered == "right" or lowered == ">" or lowered == "east" { "d" }
        else if lowered == "place" or lowered == "enter" or lowered == "space" or lowered == "infect" { "x" }
        else if lowered == "step" or lowered == "tick" { "n" }
        else if lowered == "run" or lowered == "go" { "g" }
        else if lowered == "transmission" { "t" }
        else if lowered == "recovery" { "r" }
        else if lowered == "mobility" { "m" }
        else if lowered == "help" or lowered == "?" { "hint" }
        else if lowered == "restart" { "reset" }
        else if lowered == "rematch" { "next" }
        else { lowered }
    if key == "reset" { reset_model(m) }
    else if key == "next" { if m.phase == "ended" { next_model(m) } else { mark(m, "j") } }
    else if key == "undo" or key == "z" { undo_setup(m) }
    else if key == "hint" or key == "h" { mark(m, "h") }
    else if key == "p" or key == "l" or key == "f" or key == "b" or key == "j" or key == "u" or key == "q" or key == "k" { mark(m, key) }
    else if m.phase != "in_progress" { mark(m, "f") }
    else if key == "n" or key == "g" {
        if sick_now(m) == 0 { mark(m, "p") }
        else if key == "n" and path_len(m) >= max_path - 1 { m }
        else if key == "g" and path_len(m) >= max_path { m }
        else { advance({ ..m, path: "${m.path}${key}" }, if key == "n" { 1 } else { tick_cap }) }
    }
    else if m.clock != 0 { mark(m, "l") }
    else if key == "v" or key == "size" {
        if setup_path(m) == "" { start(m.seed, 1 + m.size % 3) } else { mark(m, "k") }
    }
    else if key == "x" or key == "t" or key == "r" or key == "m" or key == "w" or key == "a" or key == "s" or key == "d" {
        if path_len(m) >= max_path - 1 { m }
        else if key == "x" { infect(m) }
        else if key == "t" { { ..m, transmission: (m.transmission + 1) % 10, path: "${m.path}t" } }
        else if key == "r" { { ..m, recovery: m.recovery % 9 + 1, path: "${m.path}r" } }
        else if key == "m" { { ..m, mobility: (m.mobility + 1) % 10, path: "${m.path}m" } }
        else { steer(m, key) }
    }
    else { mark(m, "q") }
}

wants : Model -> Str
wants = |_m| "{}"

peak : Model -> U64
peak = |m| List.fold(m.history, 0, |most, h| if h.sick > most { h.sick } else { most })

untouched : Model -> U64
untouched = |m| List.count_if(m.people, |p| p.status == susceptible)

## Once the outbreak ends, everyone it never reached scores 10.
points : Model -> U64
points = |m| if m.phase == "ended" { 10 * untouched(m) } else { 0 }

## ---- view ----------------------------------------------------------------------

size_name : Model -> Str
size_name = |m| if m.size == 1 { "Small" } else if m.size == 2 { "Medium" } else { "Large" }

## Susceptible o, infected *, recovered . and the cursor a > before its square.
glyph : Model, U64 -> Str
glyph = |m, c| {
    p = person_at(m.people, c)
    prefix = if c == m.cursor and m.clock == 0 { ">" } else { " " }
    shown = if p.status == infected { "*" } else if p.status == recovered { "." } else { "o" }
    "${prefix}${shown}"
}

board : Model -> Str
board = |m| {
    w = width(m.size)
    Str.join_with(List.map(RocList.indices(height(m.size)), |y| Str.join_with(List.map(RocList.indices(w), |x| glyph(m, y * w + x)), "")), "\n")
}

## One chart column per tick, or per group of ticks once there are more than
## 32, each showing the last tick of its group.
column_counts : Model -> List(Count)
column_counts = |m| {
    total = List.len(m.history)
    group = (total + chart_columns - 1) / chart_columns
    columns = (total + group - 1) / group
    List.map(RocList.indices(columns), |j| {
        last = if (j + 1) * group > total { total - 1 } else { (j + 1) * group - 1 }
        List.get(m.history, last) ?? { sick: 0, immune: 0 }
    })
}

## Rows filled from the bottom with infected #, from the top with recovered
## ., and susceptible left blank.
cell : U64, Count, U64 -> Str
cell = |people, count, row| {
    rounded = (count.sick * chart_rows + people / 2) / people
    sick_rows = if count.sick > 0 and rounded == 0 { 1 } else { rounded }
    immune_full = (count.immune * chart_rows + people / 2) / people
    immune_rows = if immune_full + sick_rows > chart_rows { chart_rows - sick_rows } else { immune_full }
    from_bottom = chart_rows - 1 - row
    if from_bottom < sick_rows { "#" } else if row < immune_rows { "." } else { " " }
}

chart : Model -> Str
chart = |m| {
    people = List.len(m.people)
    columns = column_counts(m)
    Str.join_with(List.map(RocList.indices(chart_rows), |row| "|${Str.join_with(List.map(columns, |count| cell(people, count, row)), "")}|"), "\n")
}

hint_text : Model -> Str
hint_text = |m|
    if won(m) { "Hint: Next deals the next seed with one knob harder; Reset retries this setup." }
    else if m.phase == "ended" { "Hint: Reset retries this setup. A corner patient zero, lower transmission or mobility (cycle T or M round), or shorter recovery (cycle R round) spreads slower." }
    else if m.clock > 0 { "Hint: setup is locked now. N steps a tick, G runs to the end; watch untouched against the goal." }
    else if sick_now(m) == 0 { "Hint: a corner patient zero spreads slower than a central one. Challenge 7 or more is needed for grade A or S." }
    else if challenge(m) < 7 { "Hint: challenge below 7 caps the grade at B. Raise transmission, mobility or recovery, then N or G." }
    else { "Hint: N steps a tick or G runs it. Undo takes back the last setup key; Reset clears setup." }

## The message line is worked out from the state, so a replay shows the same.
notice : Model -> Str
notice = |m| {
    coded = code_notice(m)
    if coded != "" { coded }
    else if m.phase == "in_progress" and path_len(m) >= max_path { "Tape full. Reset returns to your setup." }
    else if m.phase == "in_progress" and path_len(m) >= max_path - 1 { "Tape nearly full: G runs to the end, or Undo and Reset free setup room." }
    else if m.phase == "ended" and sick_now(m) > 0 { "LOSE - called off at tick ${m.clock.to_str()}. Next deals a harder rematch, Reset retries this setup." }
    else if won(m) { "WIN - over after ${m.clock.to_str()} ticks. ${untouched(m).to_str()} were never infected, goal ${goal(m).to_str()}.${if challenge(m) < 7 { " Grade capped at B below challenge 7." } else { "" }} Next is harder." }
    else if m.phase == "ended" { "LOSE - over after ${m.clock.to_str()} ticks. ${untouched(m).to_str()} were never infected, short of goal ${goal(m).to_str()}. Reset retries this setup." }
    else if m.clock > 0 { "N steps a tick, G runs to the end." }
    else if sick_now(m) == 0 { "Move with WASD and press X to place patient zero." }
    else { "Set the knobs, then N steps a tick or G runs the outbreak." }
}

view : Model -> Str
view = |m| {
    now = tally(m.people)
    knobs = "Transmission ${(m.transmission * 10).to_str()}%  Recovery ${m.recovery.to_str()} ticks  Mobility ${(m.mobility * 10).to_str()}%"
    status = "S ${untouched(m).to_str()}  I ${now.sick.to_str()}  R ${now.immune.to_str()}  Peak ${peak(m).to_str()}"
    controls =
        if m.phase != "in_progress" { "Next harder rematch  Reset retry setup  Hint advice" }
        else if m.clock > 0 { "N step  G run  Reset retry setup  Hint advice" }
        else if setup_path(m) == "" { "WASD move  X patient zero  T R M knobs  N step  G run  V size  Undo  Hint" }
        else { "WASD move  X patient zero  T R M knobs  N step  G run  Undo  Hint" }
    danger =
        if m.phase == "in_progress" and sick_now(m) * 4 > List.len(m.people) { "  DANGER: outbreak out of control" }
        else if m.phase == "in_progress" and m.clock > 0 and untouched(m) < goal(m) { "  DANGER: goal out of reach" }
        else { "" }
    outcome = if won(m) { "  WIN" } else if m.phase == "ended" { "  LOSE" } else { "" }
    "EPIDEMIC GRID  ${size_name(m)}  tick ${m.clock.to_str()}  ${points(m).to_str()} pts\n${knobs}\n${board(m)}\n${chart(m)}\n${status}\n${notice(m)}\n${controls}\nGoal: keep ${goal(m).to_str()}+ untouched  Grade ${grade(m)}  Challenge ${challenge(m).to_str()} (7+ for A/S)${outcome}${danger}\n${hint_text(m)}\n[Up] [Left] [Down] [Right] [Place] [Step] [Run] [Hint] [Undo] [Next] [Reset]"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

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
    pts = points(m).to_str()
    result = "{\"app_id\":\"epidemic-grid\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${pts},\"outcome\":\"${m.phase}\",\"summary\":\"Epidemic Grid ${m.phase} on ${size_name(m)}, ${pts} points\"}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.size.to_str()},\"cpu\":false,\"score\":${pts},\"p1\":${pts},\"untouched\":${untouched(m).to_str()},\"peak\":${peak(m).to_str()},\"ticks\":${m.clock.to_str()},\"goal\":${goal(m).to_str()},\"grade\":\"${grade(m)}\",\"win\":${if won(m) { "true" } else { "false" }},\"challenge\":${challenge(m).to_str()},\"app_result\":${result}}"
}

## ---- snapshot ------------------------------------------------------------------

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, step_key)

step_key : Model, Str -> Model
step_key = |m, key| update(m, 1, key)

# The header holds the seed and the size; the tape holds every accepted
# input, so restore rebuilds the knobs, patient zero and the outbreak.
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
id_raw_snapshot = |m| Tape.write("EG1", m.seed, m.size, m.path)

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| Tape.replay(text, "EG1", { seeds: seed_count, levels: 3, budget: max_path }, start, step_key, snapshot) ?? init(0)

## ---- tests -------------------------------------------------------------------

expect {
    out = play(init(0), "xg")
    out.phase == "ended" and out.clock == 20 and untouched(out) == 110 and tally(out.people).immune == 50 and peak(out) == 14
    and points(out) == 1100 and out.rng == 631271176 and restore(snapshot(out)) == out
}
expect Str.contains(view(play(init(0), "xg")), "\n|        .............|\n|                .....|\n|                     |\n|                     |\n|                     |\n|#################### |\nS 110  I 0  R 50  Peak 14\nLOSE - over after 20 ticks. 110 were never infected, short of goal 120. Reset retries this setup.\n")
expect {
    five = play(init(0), "xnnnnn")
    five.clock == 5 and tally(five.people) == { sick: 11, immune: 3 } and five.phase == "in_progress" and five.rng == 1491754107
    and Str.contains(view(five), "\n o o o o o o o * * * * o o o o o\n o o o o o o o o * * * o o o o o\n") and Str.contains(view(five), "\n|######|\n")
}
expect Str.contains(view(play(init(0), "x")), "\n o o o o o o o o>* o o o o o o o\n") and sick_now(play(init(0), "xx")) == 0 and play(init(0), "xx").path == "xx"
expect untouched(play(init(0), "xtg")) == 18 and peak(play(init(0), "xtg")) == 28 and play(init(0), "xtg").clock == 32
expect untouched(play(init(0), "xmmmg")) == 96 and peak(play(init(0), "xmmmg")) == 18 and play(init(0), "xmmmg").rng == 292862777
expect untouched(play(init(0), "xaaaaxg")) == 29 and peak(play(init(0), "xaaaaxg")) == 40 and play(init(0), "xaaaaxg").clock == 28
expect {
    big = play(start(4, 3), "xg")
    untouched(big) == 185 and peak(big) == 15 and big.clock == 23 and List.len(big.history) == 24
}
expect {
    wild = play(init(0), "tttttttrrrrrrmmmmmmmmxg")
    wild.transmission == 9 and wild.recovery == 9 and wild.mobility == 0 and untouched(wild) == 0 and peak(wild) == 143 and wild.clock == 22
    and Str.contains(view(wild), "\n|            ...........|\n|         #####.........|\n|       ########........|\n|      ##########.......|\n|     #############.....|\n|######################.|\n")
}
expect play(init(0), "n").path == "p" and play(init(0), "g").path == "p" and play(init(0), "xnx").path == "xnl" and play(init(0), "xnt").transmission == 2
expect play(init(0), "xg").phase == "ended" and update(play(init(0), "xg"), 1, "x").path == "xgf" and update(play(init(0), "xg"), 1, "reset") == play(init(0), "x")
expect play(init(0), "v").size == 3 and play(init(0), "tv").size == 2 and play(init(0), "vvv") == init(0) and init(95) == init(5)
expect play(init(0), "wwwwwwwwww").cursor == 8 and play(init(0), "wwwwwwwwww").path == "wwwwwb" and play(init(0), "ddddddddddd").cursor == 95 and play(init(0), "ddddddddddd").path == "dddddddb"
expect Str.contains(view(init(0)), "EPIDEMIC GRID  Medium  tick 0  0 pts\nTransmission 20%  Recovery 3 ticks  Mobility 20%\n o o o")
expect Str.contains(view(init(0)), "S 160  I 0  R 0  Peak 0\nMove with WASD and press X to place patient zero.\nWASD move  X patient zero  T R M knobs  N step  G run  V size")
expect restore(snapshot(play(start(3, 1), "axtnn"))) == play(start(3, 1), "axtnn") and restore("${snapshot(play(init(0), "ax"))}1") == init(0)
expect restore("EG1104") == init(0) and restore("EG1002") == init(0) and restore("EG1") == init(0) and restore("bad") == init(0)
expect Str.contains(records(play(init(0), "xg")), "\"outcome\":\"ended\"") and Str.contains(records(play(init(0), "xg")), "\"p1\":1100")

# Lane SF: goal/grade/undo/next/aliases/buttons.
expect {
    done = play(init(0), "xg")
    goal(init(0)) == 120 and grade(done) == "B"
    and update(play(init(0), "ax"), 1, "undo") == play(init(0), "a")
    and update(done, 1, "next") == play(start(1, 2), "xt")
    and update(init(0), 1, "down").cursor == init(0).cursor + 16
    and update(init(0), 1, "place") == play(init(0), "x")
    and Str.contains(view(init(0)), "[Place]") and Str.contains(records(done), "\"grade\":\"B\"")
}

# Lane WG: WIN/LOSE to completion, grade cap, case/button aliases,
# rejection marks, setup-preserving reset and escalating next.
expect {
    lost = play(init(0), "xg")
    won_game = play(start(4, 3), "xg")
    lost.phase == "ended" and Str.contains(records(lost), "\"win\":false") and grade(lost) == "B" and Str.contains(view(lost), "LOSE")
    and won_game.phase == "ended" and won(won_game) and untouched(won_game) == 185 and goal(won_game) == 180
    and grade(won_game) == "A" and Str.contains(view(won_game), "WIN") and Str.contains(records(won_game), "\"win\":true")
    and restore(snapshot(won_game)) == won_game
}
expect {
    easy = play(init(0), "ttttttttxg")
    easy.transmission == 0 and easy.clock == 3 and untouched(easy) == 159 and won(easy)
    and challenge(easy) == 5 and grade(easy) == "B" and Str.contains(view(easy), "Grade capped at B")
}
expect {
    update(init(0), 1, "X") == play(init(0), "x")
    and update(init(0), 1, "Up").cursor == init(0).cursor - 16
    and update(init(0), 1, "Place") == play(init(0), "x")
    and update(play(init(0), "x"), 1, "STEP").clock == 1
    and update(play(init(0), "x"), 1, "Run") == play(init(0), "xg")
    and update(init(0), 1, "Hint").path == "h" and Str.contains(view(update(init(0), 1, "Hint")), "Hint:")
    and Str.contains(view(init(0)), "[Hint] [Undo] [Next] [Reset]")
    and restore(snapshot(update(init(0), 1, "hint"))) == update(init(0), 1, "hint")
}
expect {
    refused = update(init(0), 1, "n")
    refused.path == "p" and Str.contains(view(refused), "place patient zero with X")
    and restore(snapshot(refused)) == refused
    and update(play(init(0), "xn"), 1, "t").path == "xnl"
    and update(init(0), 1, "Next").path == "j"
    and update(init(0), 1, "Undo").path == "u"
    and update(init(0), 1, "bogus").path == "q"
    and update(play(init(0), "x"), 1, "size").path == "xk"
    and update(refused, 1, "v").size == 3
    and update(play(init(0), "x"), 1, "V").cursor == init(0).cursor + 16
    and update(update(play(init(0), "a"), 1, "n"), 1, "undo") == init(0)
    and update(play(init(0), "xn"), 1, "undo").path == "xnu"
}
expect {
    done = play(init(0), "xg")
    harder = update(done, 1, "Next")
    update(done, 1, "Reset") == play(init(0), "x")
    and update(play(init(0), "ax"), 1, "reset") == init(0)
    and harder == play(start(1, 2), "xt") and harder.seed == 1 and harder.transmission == 3
    and sick_now(harder) == 1 and challenge(harder) == 8 and restore(snapshot(harder)) == harder
}

# Additional edge-case, alias, knob wrap, grading, hint, and snapshot/restore tests.
expect update(init(0), 1, "north").cursor == init(0).cursor - 16
    and update(init(0), 1, "^").cursor == init(0).cursor - 16
    and update(init(0), 1, "south").cursor == init(0).cursor + 16
    and update(init(0), 1, "west").cursor == init(0).cursor - 1
    and update(init(0), 1, "<").cursor == init(0).cursor - 1
    and update(init(0), 1, "east").cursor == init(0).cursor + 1
    and update(init(0), 1, ">").cursor == init(0).cursor + 1
    and update(play(init(0), "a"), 1, "v").cursor == init(0).cursor + 15
expect update(init(0), 1, "enter") == play(init(0), "x")
    and update(init(0), 1, "space") == play(init(0), "x")
    and update(init(0), 1, "infect") == play(init(0), "x")
    and update(play(init(0), "x"), 1, "tick").clock == 1
    and update(play(init(0), "x"), 1, "go") == play(init(0), "xg")
    and update(init(0), 1, "transmission").transmission == 3
    and update(init(0), 1, "recovery").recovery == 4
    and update(init(0), 1, "mobility").mobility == 3
    and update(init(0), 1, "help").path == "h"
    and update(init(0), 1, "?").path == "h"
    and update(play(init(0), "xg"), 1, "restart") == play(init(0), "x")
    and update(play(init(0), "xg"), 1, "rematch") == play(start(1, 2), "xt")
expect {
    corner = play(start(0, 1), "wwwwwwwaaaaaaa")
    corner.cursor == 0 and corner.path == "wwwwbaaaaaab"
}
expect Str.contains(view(start(0, 1)), "Small")
    and goal(start(0, 1)) == 72
    and Str.contains(view(start(0, 2)), "Medium")
    and goal(start(0, 2)) == 120
    and Str.contains(view(start(0, 3)), "Large")
    and goal(start(0, 3)) == 180
expect play(init(0), "tttttttt").transmission == 0
    and play(init(0), "mmmmmmmm").mobility == 0
    and play(init(0), "rrrrrrr").recovery == 1
expect {
    # Next bumps mobility once transmission is capped at 9, then recovery, then stays capped.
    max_t = play(init(0), "tttttttxg")
    bumped_m = update(max_t, 1, "next")
    max_tm = play(init(0), "tttttttmmmmmmmxg")
    bumped_r = update(max_tm, 1, "next")
    max_all = play(init(0), "tttttttmmmmmmmrrrrrrxg")
    capped = update(max_all, 1, "next")
    bumped_m.transmission == 9 and bumped_m.mobility == 3
    and bumped_r.transmission == 9 and bumped_r.mobility == 9 and bumped_r.recovery == 4
    and capped.transmission == 9 and capped.mobility == 9 and capped.recovery == 9
}
expect {
    base = start(0, 1)
    # 96 people: >= 87 untouched & challenge >= 7 -> S; 72..86 -> A; 48..71 -> B; < 48 or active sick -> C.
    s_model = { ..base, phase: "ended", people: List.repeat({ status: susceptible, days: 0 }, 90) }
    a_model = { ..base, phase: "ended", people: List.concat(List.repeat({ status: susceptible, days: 0 }, 75), List.repeat({ status: recovered, days: 0 }, 21)) }
    b_model = { ..base, phase: "ended", people: List.concat(List.repeat({ status: susceptible, days: 0 }, 50), List.repeat({ status: recovered, days: 0 }, 46)) }
    c_model = { ..base, phase: "ended", people: List.concat(List.repeat({ status: susceptible, days: 0 }, 20), List.repeat({ status: recovered, days: 0 }, 76)) }
    active_end = { ..base, phase: "ended", people: List.repeat({ status: infected, days: 0 }, 1) }
    grade(base) == "-" and grade(s_model) == "S" and grade(a_model) == "A"
    and grade(b_model) == "B" and grade(c_model) == "C" and grade(active_end) == "C"
}
expect Str.contains(hint_text(init(0)), "corner patient zero")
    and Str.contains(hint_text(play(init(0), "ttttttttx")), "challenge below 7")
    and Str.contains(hint_text(play(init(0), "x")), "Undo takes back")
    and Str.contains(hint_text(play(init(0), "xn")), "setup is locked")
    and Str.contains(hint_text(play(start(4, 3), "xg")), "Next deals the next seed")
    and Str.contains(hint_text(play(init(0), "xg")), "Reset retries this setup")
expect {
    m_p = update(init(0), 1, "n")
    m_l = update(play(init(0), "xn"), 1, "t")
    m_f = update(play(init(0), "xg"), 1, "x")
    m_b = play(init(0), "wwwwww")
    m_j = update(init(0), 1, "next")
    m_u0 = update(init(0), 1, "undo")
    m_u1 = update(play(init(0), "xn"), 1, "undo")
    m_q = update(init(0), 1, "zzz")
    m_k = update(play(init(0), "x"), 1, "size")
    replaced = update(m_p, 1, "zzz")
    Str.contains(code_notice(m_p), "place patient zero")
    and Str.contains(code_notice(m_l), "Locked:")
    and Str.contains(code_notice(m_f), "Finished:")
    and Str.contains(code_notice(m_b), "Blocked:")
    and Str.contains(code_notice(m_j), "Next unlocks")
    and Str.contains(code_notice(m_u0), "Nothing to undo")
    and Str.contains(code_notice(m_u1), "Undo is setup-only")
    and Str.contains(code_notice(m_q), "Unknown command")
    and Str.contains(code_notice(m_k), "Size is set")
    and replaced.path == "q"
}
expect layout(init(0), 80, 24) == view(init(0))
    and wants(init(0)) == "{}"
    and Str.contains(records(start(0, 1)), "\"difficulty\":1")
    and Str.contains(records(start(0, 1)), "\"goal\":72")
    and Str.contains(records(start(0, 1)), "\"grade\":\"-\"")
    and Str.contains(records(start(0, 1)), "\"win\":false")
expect {
    s1 = play(start(2, 1), "axhn")
    s3 = play(start(4, 3), "dxm")
    restore(snapshot(s1)) == s1 and restore(snapshot(s3)) == s3
    and restore("EG1991:") == init(0) and restore("EG1004:") == init(0) and restore("EG1002:!") == init(0)
}
expect {
    wild_mid = play(init(0), "tttttttrrrrrrmmmmmmmmxnnnnn")
    Str.contains(view(wild_mid), "DANGER: outbreak out of control")
}

# Dynamic Cohort: selecting difficulty updates emitted difficulty, board_variant, and score_multiplier_pct.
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
