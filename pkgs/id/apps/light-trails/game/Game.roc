import lib.RocJson
import lib.RocText

# Two to four riders race on a 40 by 20 grid, each leaving a solid trail
# behind them. On every host tick every rider still in the race moves one
# cell in their heading, all at once. A rider who runs into a wall, any
# trail (their own included) or the same cell as another rider that tick is
# out. The last rider left wins; if the last riders go out together the
# race is a draw.
#
# Rider A steers with w/a/s/d, B with i/j/k/l, C with t/f/g/h and D with
# up/left/down/right. A turn takes effect on the next tick, and a rider
# cannot turn straight back on themselves. Before the first tick, "players
# 3" or "players 4" adds riders (two race by default). "time.tick" events
# (or "tick") advance the race and "reset" starts again.

Rider : { x : U64, y : U64, heading : Str, want : Str, alive : Bool, human : Bool }

Model : {
    seed : U64,
    count : U64,
    ticks : U64,
    riders : List(Rider),
    grid : List(U64),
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

width : U64
width = 40

height : U64
height = 20

cell_count : U64
cell_count = 800

## The tick count a snapshot can hold; the count stops there.
tick_cap : U64
tick_cap = 9999999999

## Where each rider starts and which way they face: A on the left heading
## right, B on the right heading left, C at the top heading down, D at the
## bottom heading up.
starts : List({ x : U64, y : U64, heading : Str })
starts = [
    { x: 5, y: 10, heading: "r" },
    { x: 34, y: 10, heading: "l" },
    { x: 20, y: 2, heading: "d" },
    { x: 20, y: 17, heading: "u" },
]

empty_grid : List(U64)
empty_grid = List.repeat(0, 800)

names : List(Str)
names = ["A", "B", "C", "D"]

trail_names : List(Str)
trail_names = ["a", "b", "c", "d"]

init : U64 -> Model
init = |seed| setup(seed, 2)

## A race with `count` riders at their starting cells.
setup : U64, U64 -> Model
setup = |seed, count| {
    riders = List.map_with_index(starts, |s, i| { x: s.x, y: s.y, heading: s.heading, want: s.heading, alive: i < count, human: i == 0 })
    grid = List.fold(
        List.map_with_index(riders, |r, i| { rider: r, mark: i + 1 }),
        empty_grid,
        |cells, entry| if entry.rider.alive { mark(cells, entry.rider.y * width + entry.rider.x, entry.mark) } else { cells },
    )
    { seed: seed, count: count, ticks: 0, riders: riders, grid: grid }
}

mark : List(U64), U64, U64 -> List(U64)
mark = |cells, index, value| List.map_with_index(cells, |v, j| if j == index { value } else { v })

cell : List(U64), U64, U64 -> U64
cell = |cells, x, y|
    match List.get(cells, y * width + x) {
        Ok(v) => v
        Err(_) => 0
    }

alive_count : Model -> U64
alive_count = |model| List.len(List.keep_if(model.riders, |r| r.alive))

over : Model -> Bool
over = |model| alive_count(model) <= 1

## The winner's name, "draw" when nobody is left, or "" while the race
## goes on.
winner : Model -> Str
winner = |model|
    if !over(model) {
        ""
    } else {
        List.fold(
            List.map_with_index(model.riders, |r, i| { rider: r, index: i }),
            "draw",
            |acc, entry| if entry.rider.alive { name_of(entry.index) } else { acc },
        )
    }

name_of : U64 -> Str
name_of = |index|
    match List.get(names, index) {
        Ok(n) => n
        Err(_) => "?"
    }

opposite : Str -> Str
opposite = |heading|
    if heading == "u" {
        "d"
    } else if heading == "d" {
        "u"
    } else if heading == "l" {
        "r"
    } else {
        "l"
    }

update : Model, U64, Str -> Model
update = |model, _pid, ev| {
    trimmed = RocText.trim(ev)
    if trimmed == "reset" or trimmed == "RESET" {
        setup(model.seed, model.count)
    } else if over(model) {
        model
    } else if trimmed == "tick" {
        tick(model)
    } else if trimmed == "players 2" or trimmed == "players 3" or trimmed == "players 4" {
        riders = if trimmed == "players 2" { 2 } else if trimmed == "players 3" { 3 } else { 4 }
        if model.ticks == 0 {
            setup(model.seed, riders)
        } else {
            model
        }
    } else {
        match RocJson.decode(trimmed) {
            Ok(doc) =>
                if RocJson.get_string_or(doc, "cap", "") == "time.tick" {
                    tick(model)
                } else {
                    model
                }

            Err(_) => steer(model, trimmed)
        }
    }
}

## Which rider a key steers and where.
key_of : Str -> { rider : U64, heading : Str }
key_of = |k|
    if k == "w" {
        { rider: 0, heading: "u" }
    } else if k == "a" {
        { rider: 0, heading: "l" }
    } else if k == "s" {
        { rider: 0, heading: "d" }
    } else if k == "d" {
        { rider: 0, heading: "r" }
    } else if k == "i" {
        { rider: 1, heading: "u" }
    } else if k == "j" {
        { rider: 1, heading: "l" }
    } else if k == "k" {
        { rider: 1, heading: "d" }
    } else if k == "l" {
        { rider: 1, heading: "r" }
    } else if k == "t" {
        { rider: 2, heading: "u" }
    } else if k == "f" {
        { rider: 2, heading: "l" }
    } else if k == "g" {
        { rider: 2, heading: "d" }
    } else if k == "h" {
        { rider: 2, heading: "r" }
    } else if k == "up" {
        { rider: 3, heading: "u" }
    } else if k == "left" {
        { rider: 3, heading: "l" }
    } else if k == "down" {
        { rider: 3, heading: "d" }
    } else if k == "right" {
        { rider: 3, heading: "r" }
    } else {
        { rider: 9, heading: "" }
    }

## Set a rider's next heading, unless it would turn them straight back.
steer : Model, Str -> Model
steer = |model, k| {
    wanted = key_of(k)
    riders = List.map_with_index(
        model.riders,
        |r, i| if i == wanted.rider and r.alive and wanted.heading != opposite(r.heading) { { ..r, want: wanted.heading, human: Bool.True } } else { r },
    )
    { ..model, riders: riders }
}

## The cell a rider moves into, and whether it is on the grid.
target : Rider -> { inside : Bool, x : U64, y : U64 }
target = |r|
    if r.want == "u" {
        { inside: r.y > 0, x: r.x, y: if r.y > 0 { r.y - 1 } else { 0 } }
    } else if r.want == "d" {
        { inside: r.y + 1 < height, x: r.x, y: r.y + 1 }
    } else if r.want == "l" {
        { inside: r.x > 0, x: if r.x > 0 { r.x - 1 } else { 0 }, y: r.y }
    } else {
        { inside: r.x + 1 < width, x: r.x + 1, y: r.y }
    }

## Move every rider still in the race at once; a rider who hits a wall, a
## trail or another rider's cell this tick goes out where they stand.
## How far a rider could ride in a heading before a wall or trail.
run_length : Model, Rider, Str -> U64
run_length = |model, r, heading| {
    probe = { ..r, want: heading }
    List.fold(
        List.map_with_index(List.repeat("", 16), |_z, i| i),
        { at: probe, n: 0, stopped: Bool.False },
        |acc, _i| {
            to = target(acc.at)
            if acc.stopped or !to.inside or cell(model.grid, to.x, to.y) != 0 {
                { ..acc, stopped: Bool.True }
            } else {
                { at: { ..acc.at, x: to.x, y: to.y }, n: acc.n + 1, stopped: Bool.False }
            }
        },
    ).n
}

left_of : Str -> Str
left_of = |h| if h == "u" { "l" } else if h == "l" { "d" } else if h == "d" { "r" } else { "u" }

right_of : Str -> Str
right_of = |h| if h == "u" { "r" } else if h == "r" { "d" } else if h == "d" { "l" } else { "u" }

## CPU riders (any rider no human has steered) turn away from a crash
## they are about to ride into, picking the heading with the most open
## road. A human-steered rider is never overridden.
cpu_steer : Model -> Model
cpu_steer = |model| {
    riders = List.map(
        model.riders,
        |r| {
            if !r.alive or r.human or run_length(model, r, r.want) > 0 {
                r
            } else {
                left = left_of(r.heading)
                right = right_of(r.heading)
                if run_length(model, r, left) >= run_length(model, r, right) and run_length(model, r, left) > 0 {
                    { ..r, want: left }
                } else if run_length(model, r, right) > 0 {
                    { ..r, want: right }
                } else {
                    r
                }
            }
        },
    )
    { ..model, riders: riders }
}

tick : Model -> Model
tick = |raw| {
    model = cpu_steer(raw)
    ticks = if model.ticks >= tick_cap { tick_cap } else { model.ticks + 1 }
    moves = List.map_with_index(model.riders, |r, i| { rider: r, index: i, to: target(r) })
    crashed = |entry| {
        clash = List.len(
            List.keep_if(
                moves,
                |other| other.index != entry.index and other.rider.alive and other.to.inside and other.to.x == entry.to.x and other.to.y == entry.to.y,
            ),
        )
        !entry.to.inside or cell(model.grid, entry.to.x, entry.to.y) != 0 or clash > 0
    }
    riders = List.map(
        moves,
        |entry| {
            r = entry.rider
            if !r.alive {
                r
            } else if crashed(entry) {
                { ..r, heading: r.want, alive: Bool.False }
            } else {
                { ..r, heading: r.want, x: entry.to.x, y: entry.to.y }
            }
        },
    )
    grid = List.fold(
        List.map_with_index(riders, |r, i| { rider: r, mark: i + 1 }),
        model.grid,
        |cells, entry| if entry.rider.alive { mark(cells, entry.rider.y * width + entry.rider.x, entry.mark) } else { cells },
    )
    { ..model, ticks: ticks, riders: riders, grid: grid }
}

## Who is still riding (an x marks a rider who is out), the grid (riders
## as capitals, trails as small letters), then the tick count.
view : Model -> Str
view = |model| {
    racing = List.keep_if(List.map_with_index(model.riders, |r, i| { rider: r, index: i }), |entry| entry.index < model.count)
    roll = List.fold(
        racing,
        "",
        |acc, entry| {
            out = if entry.rider.alive { "" } else { "x" }
            gap = if acc == "" { "" } else { " " }
            "${acc}${gap}${name_of(entry.index)}${out}"
        },
    )
    result = if over(model) {
        champion = winner(model)
        if champion == "draw" { " winner=none" } else { " winner=${champion}" }
    } else {
        ""
    }
    board = List.fold(
        rows,
        "",
        |text, r| {
            line = List.fold(
                columns,
                "",
                |acc, c| {
                    head = List.keep_if(racing, |entry| entry.rider.alive and entry.rider.x == c and entry.rider.y == r)
                    ch = match List.first(head) {
                        Ok(entry) => name_of(entry.index)
                        Err(_) => {
                            v = cell(model.grid, c, r)
                            if v == 0 {
                                "."
                            } else {
                                match List.get(trail_names, v - 1) {
                                    Ok(n) => n
                                    Err(_) => "?"
                                }
                            }
                        }
                    }
                    "${acc}${ch}"
                },
            )
            "${text}\n${line}"
        },
    )
    "${roll}${result}${board}\nT=${model.ticks.to_str()}  SCORE ${score(model).to_str()}  WASD steer (IJKL/TFGH/arrows join)"
}

## Survival pays 10 a tick; the last rider standing banks 500.
score : Model -> U64
score = |model| model.ticks * 10 + (if over(model) and winner(model) != "draw" { 500 } else { 0 })

columns : List(U64)
columns = List.map_with_index(List.repeat("", 40), |_z, i| i)

rows : List(U64)
rows = List.map_with_index(List.repeat("", 20), |_z, i| i)

## The riders move on the host's tick clock, faster the longer the race
## runs; the subscription stops when the race is over.
wants : Model -> Str
wants = |model| {
    interval = if model.ticks < 40 { "100" } else if model.ticks < 80 { "80" } else if model.ticks < 120 { "65" } else { "50" }
    if over(model) { "{}" } else { "{\"v\":1,\"subscribe\":[\"time.tick:${interval}\"],\"requests\":[]}" }
}

## This program renders the same layout at any viewport.
layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

records : Model -> Str
records = |model| {
    champion = winner(model)
    outcome = if champion == "" { "in_progress" } else { champion }
    summary = if champion == "" {
        "In progress (${alive_count(model).to_str()} riders left)"
    } else if champion == "draw" {
        "Draw after ${model.ticks.to_str()} ticks"
    } else {
        "${champion} wins after ${model.ticks.to_str()} ticks"
    }
    players = List.map(List.keep_if(List.map_with_index(names, |n, i| { name: n, index: i }), |entry| entry.index < model.count), |entry| RocJson.String(entry.name))
    encode_or_crash(
        RocJson.Object([
            { key: "riders", value: RocJson.Number(model.count.to_str()) },
            { key: "left", value: RocJson.Number(alive_count(model).to_str()) },
            { key: "ticks", value: RocJson.Number(model.ticks.to_str()) },
            { key: "score", value: RocJson.Number(score(model).to_str()) },
            {
                key: "app_result",
                value: RocJson.Object([
                    { key: "app_id", value: RocJson.String("light-trails") },
                    { key: "result_kind", value: RocJson.String("match") },
                    { key: "players", value: RocJson.Array(players) },
                    { key: "outcome", value: RocJson.String(outcome) },
                    { key: "summary", value: RocJson.String(summary) },
                ]),
            },
        ]),
    )
}

## A snapshot is fixed width: the rider count, the ticks as ten digits,
## each of the four riders (column and row as two digits each, heading,
## next heading, 1 or 0 for still riding), the 800 grid cells (0 empty,
## 1-4 a rider's trail), then the seed as twenty digits.
snapshot : Model -> Str
snapshot = |model| {
    riders = List.fold(
        model.riders,
        "",
        |acc, r| {
            alive = if r.alive { "1" } else { "0" }
            "${acc}${RocText.zero_pad(r.x, 2)}${RocText.zero_pad(r.y, 2)}${r.heading}${r.want}${alive}"
        },
    )
    cells = List.fold(model.grid, "", |acc, v| "${acc}${v.to_str()}")
    humans = List.fold(model.riders, "", |acc, r| "${acc}${if r.human { "1" } else { "0" }}")
    "${model.count.to_str()}${RocText.zero_pad(model.ticks, 10)}${riders}${cells}${RocText.zero_pad(model.seed, 20)}${humans}"
}

## A snapshot is only taken back if play could leave it: two to four
## riders, riders on the grid with known headings, only racing riders
## still riding and each standing on their own trail, and trails only of
## racing riders. Anything else restores a new game.
restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    count = digit_at(bytes, 0)
    ticks = number_at(bytes, 1, 10)
    riders = List.map(
        rider_offsets,
        |i| {
            base = 11 + i * 7
            { x: number_at(bytes, base, 2), y: number_at(bytes, base + 2, 2), heading: byte_str(bytes, base + 4), want: byte_str(bytes, base + 5), alive: digit_at(bytes, base + 6) == 1, flag: digit_at(bytes, base + 6) }
        },
    )
    grid = List.map(grid_offsets, |i| digit_at(bytes, 39 + i))
    seed = number_at(bytes, 839, 20)
    known = |h| h == "u" or h == "d" or h == "l" or h == "r"
    riders_ok = List.all(
        List.map_with_index(riders, |r, i| { rider: r, index: i }),
        |entry| {
            r = entry.rider
            placed = r.x < width and r.y < height and known(r.heading) and known(r.want) and r.flag <= 1
            racing = entry.index < count or !r.alive
            standing = !r.alive or cell(grid, r.x, r.y) == entry.index + 1
            placed and racing and standing
        },
    )
    grid_ok = List.all(grid, |v| v <= count)
    legacy = List.len(bytes) == 859
    if !(legacy or List.len(bytes) == 863) or count < 2 or count > 4 or !riders_ok or !grid_ok {
        init(0)
    } else {
        restored = List.map_with_index(riders, |r, i| { x: r.x, y: r.y, heading: r.heading, want: r.want, alive: r.alive, human: if legacy { Bool.True } else { digit_at(bytes, 859 + i) == 1 } })
        { seed: seed, count: count, ticks: ticks, riders: restored, grid: grid }
    }
}

rider_offsets : List(U64)
rider_offsets = [0, 1, 2, 3]

grid_offsets : List(U64)
grid_offsets = List.map_with_index(List.repeat("", 800), |_z, i| i)

# --- helpers ---------------------------------------------------------------

encode_or_crash = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => crash "light-trails attempted to encode an invalid or oversized JSON value"
}

## A non-negative integer field; 255 when absent or not a U64.

byte_str : List(U8), U64 -> Str
byte_str = |bytes, index|
    match List.get(bytes, index) {
        Ok(b) => RocText.text_of([b])
        Err(_) => ""
    }

## A decimal digit at `index`; 99 when it is not a digit.
digit_at : List(U8), U64 -> U64
digit_at = |bytes, index|
    match List.get(bytes, index) {
        Ok(d) => if d >= 48 and d <= 57 d.to_u64() - 48 else 99
        Err(_) => 99
    }

twenty_zeros : List(U8)
twenty_zeros = Str.to_utf8("00000000000000000000")

## The `count`-digit number at `start`; 0 when any of it is not a digit.
number_at : List(U8), U64, U64 -> U64
number_at = |bytes, start, count| {
    offsets = List.map_with_index(List.drop_last(twenty_zeros, 20 - count), |_z, i| i)
    digits = List.map(offsets, |i| digit_at(bytes, start + i))
    if List.all(digits, |d| d <= 9) {
        List.fold(digits, 0, |acc, d| acc * 10 + d)
    } else {
        0
    }
}

## `n` in decimal, padded with zeros to `count` digits.

# --- expects ---------------------------------------------------------------

run : U64, List(Str) -> Model
run = |seed, inputs| List.fold(inputs, init(seed), |m, ev| update(m, 1, ev))

tick_ev = "{\"cap\":\"time.tick\",\"now\":100,\"interval\":100}"

expect snapshot(init(1)) == "200000000000510rr13410ll12002dd02017uu000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000010000000000000000000000000000200000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000011000"
expect view(init(1)) == "A B\n........................................\n........................................\n........................................\n........................................\n........................................\n........................................\n........................................\n........................................\n........................................\n........................................\n.....A............................B.....\n........................................\n........................................\n........................................\n........................................\n........................................\n........................................\n........................................\n........................................\n........................................\nT=0  SCORE 0  WASD steer (IJKL/TFGH/arrows join)"
expect alive_count(init(1)) == 2 and alive_count(run(1, ["players 4"])) == 4

# Riders cannot turn straight back, and a turn waits for the next tick.
expect run(1, ["a"]) == init(1)
expect run(1, ["w"]).riders == List.map_with_index(init(1).riders, |r, i| if i == 0 { { ..r, want: "u" } } else { r })
expect run(1, ["up"]) == init(1)
expect run(1, ["x"]) == init(1)

# A host tick and the manual fallback advance the same step.
expect run(1, ["tick"]) == run(1, [tick_ev])
expect run(1, ["tick", "players 4"]) == run(1, ["tick"])

# Riding straight at each other, CPU B dodges A's trail at the last
# moment and A rides into B's: B wins. (A human B would draw or die.)
head_on : Model
head_on = run(1, List.repeat("tick", 20))

expect head_on.ticks == 15 and alive_count(head_on) == 1 and winner(head_on) == "B"
expect Str.contains(records(head_on), "\"summary\":\"B wins after 15 ticks\"")

# B turns up into the wall, and A wins.
expect {
    race = run(1, List.concat(["i"], List.repeat("tick", 20)))
    race.ticks == 11 and winner(race) == "A" and view(race) == "A Bx winner=A\n..................................b.....\n..................................b.....\n..................................b.....\n..................................b.....\n..................................b.....\n..................................b.....\n..................................b.....\n..................................b.....\n..................................b.....\n..................................b.....\n.....aaaaaaaaaaaA.................b.....\n........................................\n........................................\n........................................\n........................................\n........................................\n........................................\n........................................\n........................................\n........................................\nT=11  SCORE 610  WASD steer (IJKL/TFGH/arrows join)"
}

# Four idle riders: the three CPU riders dodge their crashes and the
# race runs long before everyone is boxed in together.
expect {
    race = run(1, List.concat(["players 4"], List.repeat("tick", 60)))
    race.ticks == 38 and winner(race) == "draw" and restore(snapshot(race)) == race
}

## A test rider who turns (left first, then right) only when the cell
## ahead is taken.
free : Model, { inside : Bool, x : U64, y : U64 } -> Bool
free = |model, to| to.inside and cell(model.grid, to.x, to.y) == 0

key_for : U64, Str -> Str
key_for = |rider, h| {
    keys = if rider == 0 {
        ["w", "a", "s", "d"]
    } else if rider == 1 {
        ["i", "j", "k", "l"]
    } else if rider == 2 {
        ["t", "f", "g", "h"]
    } else {
        ["up", "left", "down", "right"]
    }
    slot = if h == "u" { 0 } else if h == "l" { 1 } else if h == "d" { 2 } else { 3 }
    match List.get(keys, slot) {
        Ok(k) => k
        Err(_) => ""
    }
}

auto_step : Model -> Model
auto_step = |model| {
    steered = List.fold(
        List.map_with_index(model.riders, |_r, i| { index: i }),
        model,
        |m, entry| {
            r = match List.get(m.riders, entry.index) {
                Ok(found) => found
                Err(_) => { x: 0, y: 0, heading: "u", want: "u", alive: Bool.False, human: Bool.False }
            }
            ahead = target({ ..r, want: r.heading })
            if !r.alive or free(m, ahead) {
                m
            } else if free(m, target({ ..r, want: left_of(r.heading) })) {
                update(m, 1, key_for(entry.index, left_of(r.heading)))
            } else if free(m, target({ ..r, want: right_of(r.heading) })) {
                update(m, 1, key_for(entry.index, right_of(r.heading)))
            } else {
                m
            }
        },
    )
    update(steered, 0, tick_ev)
}

autoplay : Model, U64 -> Model
autoplay = |start, steps| List.fold(List.repeat("", steps), start, |m, _z| auto_step(m))

duel : Model
duel = autoplay(init(1), 234)

melee : Model
melee = autoplay(run(1, ["players 4"]), 86)

expect duel.ticks == 234 and winner(duel) == "B" and snapshot(duel) == "200000002341515rr03004ll12002dd02017uu011111111111111111111222222222222222222221000000000000000000122222222222222222222100000000000000000012222222222222222222210000000000000000001222222222222222222221000000000000000000122220000002222222222100000000000000000012222000000000002222210000000000000000001222222222222222222221000000000000000000122222222222222222222100000000000000000012222222222222222222210000000000000000001222222222222222222221000011111111111111122222222222222200002111111111111111111112000000000000000000211111111111111111111200000000000000000021111111111111111111120000000000000000002111111111111111111112000000000000000000211111111111111111111200000000000000000021111111111111111111120000000000000000002111111111111111111112000000000000000000211111111111111111111200000000000000000021111111111111111111122222222222222222222000000000000000000011100"
expect melee.ticks == 86 and winner(melee) == "C" and snapshot(melee) == "400000000861510rr03712uu00012dd11710ll033333333333333333333333333333333333333333000000000000000000000000000000000000003300000000000000000003000000000000000000330000000000000000000300000000000000000033000000000000000000030000000000000000003300000000000000000003000000000000000000330000000000000000000300000000000000000033000000000000000000030000000000000000003300000000000000000003000000000000000000330000000000000000000333333333333333333333000011111111111044442222222222222222222300000000000000000004200000000000002222230000000000000000000420000000000000222220000000000000000000042000000000000022222000000000000000000004200000000000002222200000000000000000000420000000000000222220000000000000000000042000000000000022222000000000000000000004200000000000002222200000000000000000000020000000000000222220000000000000000000002222222222222222222000000000000000000011111"
expect view(melee) == "Ax Bx C Dx winner=C\ncccccccccccccccccccccccccccccccccccccccc\nc......................................c\nc...................c..................c\nc...................c..................c\nc...................c..................c\nc...................c..................c\nc...................c..................c\nc...................c..................c\nc...................c..................c\nc...................cccccccccccccccccccc\nc....aaaaaaaaaaa.ddddbbbbbbbbbbbbbbbbbbb\nc...................db.............bbbbb\nC...................db.............bbbbb\n....................db.............bbbbb\n....................db.............bbbbb\n....................db.............bbbbb\n....................db.............bbbbb\n....................db.............bbbbb\n.....................b.............bbbbb\n.....................bbbbbbbbbbbbbbbbbbb\nT=86  SCORE 1360  WASD steer (IJKL/TFGH/arrows join)"
expect Str.contains(records(melee), "\"summary\":\"C wins after 86 ticks\"")
expect Str.contains(records(init(1)), "\"summary\":\"In progress (2 riders left)\"")
expect update(melee, 0, tick_ev) == melee and update(melee, 1, "w") == melee
expect update(melee, 1, "reset") == run(1, ["players 4"])

# Snapshots round-trip, and states play could not leave restore a new game.
expect restore(snapshot(init(1))) == init(1)
expect restore(snapshot(autoplay(init(1), 100))) == autoplay(init(1), 100)
expect restore(snapshot(melee)) == melee
expect restore("<<<malformed-not-json-snapshot>>>") == init(0)
expect restore("500000000000510rr13410ll12002dd02017uu00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000001000000000000000000000000000020000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000001") == init(0)
expect restore("200000000000610rr13410ll12002dd02017uu00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000001000000000000000000000000000020000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000001") == init(0)
expect restore("200000000000510rr13410ll12002dd02017uu03000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000001000000000000000000000000000020000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000001") == init(0)

# Resume from a mid-race checkpoint: the rest of the race plays out the same
# as the race played straight through.
expect {
    restored = restore(snapshot(autoplay(init(1), 120)))
    finished = autoplay(restored, 234 - 120)
    finished == duel and records(finished) == records(duel)
}

## CPU riders dodge instead of suiciding: an idle B outlives the old
## straight-line death, speed escalates, and the clock stops at the end.
expect {
    idle = run(1, List.repeat("tick", 30))
    idle.ticks == 15 and winner(idle) == "B"
}
expect Str.contains(wants(init(1)), "time.tick:100") and Str.contains(wants(autoplay(init(1), 50)), "time.tick:80")
expect {
    race = run(1, List.concat(["i"], List.repeat("tick", 11)))
    over(race) and wants(race) == "{}" and score(race) == 610
}
expect restore(snapshot(run(1, ["tick", "tick"]))) == run(1, ["tick", "tick"])
