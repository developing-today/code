import kit.Commands
import kit.Panel
import primitives.OptionalCap

## Moving Box & Van Load Estimator: list what each room holds, as moving
## boxes, named furniture or custom sizes in centimetres, and read back the
## volume per room and in all, in m³ or ft³, the smallest van or truck that
## carries it with room to spare, and a packing checklist.
##
## Pure integer arithmetic, never floating point: volumes are kept in cubic
## centimetres, and every shown figure is one division rounded half up.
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

## So many of one item in one room. `item` is a catalogue name or a custom
## size written as WxDxH in centimetres.
Entry : { room : Str, item : Str, count : U64 }

## A box size or a piece of furniture, with its outer size in centimetres.
Item : { name : Str, box : Bool, w : U64, d : U64, h : U64 }

## `entries` keeps the order things were first added. `units` is m or ft.
## `mode` is load, items or room, and `focus` the room that a room view shows.
Model : {
    entries : List(Entry),
    units : Str,
    mode : Str,
    focus : Str,
    message : Str,
    ok : Bool,
    challenge : Challenge,
    seed : U64,
}

## Arcade challenge state. Stage 0 means no game; stages 1-6 are the
## escalating rounds. The scenario for a stage and level is fixed (see
## scenario_for), so this record alone fully determines a game in progress.
Challenge : {
    stage : U64,
    score : U64,
    streak : U64,
    wins : U64,
    lives : U64,
    level : U64,
    answered : Bool,
    hinted : Bool,
    done : Bool,
    variant : U64,
    owed : U64,
}

no_challenge : Challenge
no_challenge = { stage: 0, score: 0, streak: 0, wins: 0, lives: 0, level: 0, answered: Bool.False, hinted: Bool.False, done: Bool.False, variant: 0, owed: 0 }

title = "Moving Load Estimator"
app_id = "moving-load-estimator"
help = "Enter add <room> <item> [count], remove <room> [item] [count], room <name>, items, units m or ft, or clear. Items are box sizes, furniture or a size in cm such as 200x90x85. Try example."

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: display_lines(model), message: model.message, ok: model.ok }

## The calculator lines plus the challenge goal/score line and button row.
## `lines` itself stays calculator-only, so records are unchanged.
display_lines : Model -> List(Str)
display_lines = |model| {
    if challenge_active(model.challenge) {
        List.concat(["Estimate hidden while the challenge runs - quit to see it again."], challenge_lines(model))
    } else {
        List.concat(lines(model), challenge_lines(model))
    }
}

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.render(panel(model), actions_for(model.challenge))

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records({ app_id, title, lines: lines(model), message: model.message, ok: model.ok })

init : U64 -> Model
init = |seed| { entries: [], units: "m", mode: "load", focus: "", message: help, ok: Bool.True, challenge: no_challenge, seed: seed % 1000000 }

## Limits that keep the panel readable and every product inside U64.
max_rooms : U64
max_rooms = 12

max_entries : U64
max_entries = 40

max_count : U64
max_count = 999

max_side : U64
max_side = 300

bad : U64
bad = 18446744073709551615

## Two rooms, worked by hand in the README.
example : Model -> Model
example = |model| {
    steps = [
        ["add", "bedroom", "double-bed"],
        ["add", "bedroom", "wardrobe"],
        ["add", "bedroom", "dresser"],
        ["add", "bedroom", "medium", "6"],
        ["add", "bedroom", "small", "4"],
        ["add", "kitchen", "fridge"],
        ["add", "kitchen", "washer"],
        ["add", "kitchen", "dining-table"],
        ["add", "kitchen", "chair", "4"],
        ["add", "kitchen", "medium", "8"],
        ["add", "kitchen", "small", "6"],
    ]
    List.fold(steps, { ..init(model.seed), units: model.units, challenge: model.challenge }, |m, words| apply(m, words))
}

## may be typed in any case. `reset` is handled here so it keeps the
## chosen units and seed instead of wiping the whole setup, and the
## worked example is paused while a challenge runs (it would give away
## the bedroom round).
update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    word = trim_text(lower_text(raw))
    if word == "reset" and challenge_active(model.challenge) {
        refuse(model, "Reset paused while the challenge runs, so it cannot wipe your estimate mid-game. Quit first - quit keeps the estimate - then reset if you still want a clean slate.")
    } else if word == "reset" {
        { ..init(model.seed), units: model.units, message: "Reset: estimate and challenge cleared; units kept (${model.units}). ${help}" }
    } else if word == "example" and challenge_active(model.challenge) {
        refuse(model, "Example paused while the challenge runs - it would give away a round. Answer, hint, or quit first.")
    } else {
        Commands.dispatch(model, word, 160, help, { reset: init, example, apply: run_words })
    }
}

lower_text : Str -> Str
lower_text = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

is_space : U8 -> Bool
is_space = |b| b == 32 or b == 9 or b == 10 or b == 13

trim_bytes : List(U8) -> List(U8)
trim_bytes = |bytes| {
    first = List.first(bytes) ?? 0
    last = List.last(bytes) ?? 0
    if !(List.is_empty(bytes)) and is_space(first) {
        trim_bytes(List.drop_first(bytes, 1))
    } else if !(List.is_empty(bytes)) and is_space(last) {
        trim_bytes(List.drop_last(bytes, 1))
    } else {
        bytes
    }
}

trim_text : Str -> Str
trim_text = |text| Str.from_utf8_lossy(trim_bytes(Str.to_utf8(text)))

## Challenge words first; a bare whole number answers while a round is in
## play. The calculator (add, items, example and friends) is paused for
## the whole challenge so it cannot be used as an answer oracle; quit
## hands it back with the estimate intact.
run_words : Model, List(Str) -> Model
run_words = |model, words| {
    verb = Commands.arg(words, 0)
    n = List.len(words)
    c = model.challenge
    if verb == "challenge" {
        if n == 1 { start_challenge(model) } else { refuse(model, "Enter challenge on its own to start the game.") }
    } else if verb == "next" {
        if n == 1 { next_round(model) } else { refuse(model, "Enter next on its own to move to the next round.") }
    } else if verb == "hint" {
        if n == 1 { use_hint(model) } else { refuse(model, "Enter hint on its own to buy a hint for this round.") }
    } else if verb == "quit" {
        if n != 1 {
            refuse(model, "Enter quit on its own to leave the challenge.")
        } else if c.stage == 0 {
            refuse(model, "No challenge to quit. Type challenge to start one.")
        } else {
            { ..model, ok: Bool.True, challenge: no_challenge, message: "Challenge quit - score ${c.score.to_str()} forfeited. The calculator and your estimate are back. ${help}" }
        }
    } else if verb == "answer" {
        if n == 2 { answer_round(model, Commands.arg(words, 1)) } else { refuse(model, "Enter answer <whole number>, such as answer 42.") }
    } else if verb == "example" or verb == "help" or verb == "reset" {
        refuse(model, "Enter ${verb} on its own.")
    } else if n == 1 and challenge_active(c) and number(Str.to_utf8(verb)) != bad {
        answer_round(model, verb)
    } else if challenge_active(c) and (verb == "add" or verb == "remove" or verb == "room" or verb == "items" or verb == "load" or verb == "estimate" or verb == "units" or verb == "clear") {
        refuse(model, "Calculator paused while the challenge runs - ${verb} would give away a round. Answer with a whole number, buy a hint, or quit to use the calculator.")
    } else {
        apply(model, words)
    }
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    verb = Commands.arg(words, 0)
    n = List.len(words)
    if verb == "add" {
        add(model, words)
    } else if verb == "remove" {
        remove(model, words)
    } else if verb == "units" {
        if n == 2 and (Commands.arg(words, 1) == "m" or Commands.arg(words, 1) == "ft") {
            shown({ ..model, units: Commands.arg(words, 1) }, model.mode, model.focus)
        } else {
            refuse(model, "Enter units m for cubic metres or units ft for cubic feet.")
        }
    } else if verb == "items" {
        if n == 1 { shown(model, "items", "") } else { refuse(model, "Enter items on its own for the item list.") }
    } else if verb == "load" or verb == "estimate" {
        if n == 1 { shown(model, "load", "") } else { refuse(model, "Enter load on its own for the whole-move estimate.") }
    } else if verb == "room" {
        name = room_name(Commands.arg(words, 1))
        if n != 2 {
            refuse(model, "Enter room <name>, such as room bedroom.")
        } else if !(List.any(model.entries, |e| e.room == name)) {
            refuse(model, "Nothing is listed for a room called ${Commands.arg(words, 1)}. ${known_rooms(model)}")
        } else {
            shown(model, "room", name)
        }
    } else if verb == "clear" {
        if n == 1 {
            shown({ ..init(model.seed), units: model.units, challenge: model.challenge }, "load", "")
        } else {
            refuse(model, "Enter clear on its own to empty the list.")
        }
    } else if verb == "" {
        refuse(model, help)
    } else {
        refuse(model, "\"${verb}\" is not a command. ${help}")
    }
}

refuse : Model, Str -> Model
refuse = |model, why| { ..model, ok: Bool.False, message: why }

## A successful change or view. Its message depends only on the state, so a
## snapshot restores the same view.
shown : Model, Str, Str -> Model
shown = |model, mode, focus| {
    moved = { ..model, mode: mode, focus: focus, ok: Bool.True }
    { ..moved, message: state_message(moved) }
}

state_message : Model -> Str
state_message = |model| {
    if model.mode == "items" {
        "Add any of these by name, or a size in cm such as 200x90x85. Enter load for the estimate."
    } else if model.mode == "room" {
        "Room ${model.focus}. Enter load for the whole move, or remove ${model.focus} <item> [count]."
    } else if List.is_empty(model.entries) {
        help
    } else {
        "Recommended: ${recommend(tally(model.entries).cm3).short}. Enter add, remove, room <name>, items or units m or ft."
    }
}

known_rooms : Model -> Str
known_rooms = |model| {
    names = room_list(model.entries)
    if List.is_empty(names) { "No rooms are listed yet." } else { "Rooms: ${Str.join_with(names, ", ")}." }
}

# --- Adding and removing -------------------------------------------------------

## `add <room> <item> [count]`
add : Model, List(Str) -> Model
add = |model, words| {
    n = List.len(words)
    room = room_name(Commands.arg(words, 1))
    how_many = if n == 4 { number(Str.to_utf8(Commands.arg(words, 3))) } else { 1 }
    if n < 3 or n > 4 {
        refuse(model, "Enter add <room> <item> [count], such as add bedroom medium 6.")
    } else if room == "" {
        refuse(model, "Name the room with 1 to 20 letters, digits or hyphens, such as bedroom or kids-room.")
    } else {
        match find_item(Commands.arg(words, 2)) {
            Err(Unknown) => refuse(model, "No item called ${Commands.arg(words, 2)}. Enter items for the list, or give a size in cm from 1 to 300 per side, such as 200x90x85.")
            Ok(it) => {
                had = count_of(model.entries, room, it.name)
                new_room = !(List.any(model.entries, |e| e.room == room))
                if how_many == bad or how_many == 0 or how_many > max_count {
                    refuse(model, "Add from 1 to 999 at a time.")
                } else if had + how_many > max_count {
                    refuse(model, "Keep each item to at most 999 in one room; ${room} has ${had.to_str()} already.")
                } else if new_room and List.len(room_list(model.entries)) >= max_rooms {
                    refuse(model, "List at most 12 rooms. Fold small spaces into a nearby room.")
                } else if had == 0 and List.len(model.entries) >= max_entries {
                    refuse(model, "List at most 40 different items. Count similar pieces under one name or size.")
                } else {
                    shown({ ..model, entries: put(model.entries, room, it.name, had + how_many) }, "load", "")
                }
            }
        }
    }
}

## `remove <room>` drops a room; `remove <room> <item> [count]` takes away
## one, or the count given.
remove : Model, List(Str) -> Model
remove = |model, words| {
    n = List.len(words)
    room = room_name(Commands.arg(words, 1))
    if n < 2 or n > 4 {
        refuse(model, "Enter remove <room> to drop a room, or remove <room> <item> [count].")
    } else if room == "" or !(List.any(model.entries, |e| e.room == room)) {
        refuse(model, "Nothing is listed for a room called ${Commands.arg(words, 1)}. ${known_rooms(model)}")
    } else if n == 2 {
        shown({ ..model, entries: List.keep_if(model.entries, |e| e.room != room) }, "load", "")
    } else {
        name = match find_item(Commands.arg(words, 2)) {
            Ok(it) => it.name
            Err(Unknown) => ""
        }
        had = count_of(model.entries, room, name)
        how_many = if n == 4 { number(Str.to_utf8(Commands.arg(words, 3))) } else { 1 }
        if had == 0 {
            refuse(model, "${room} has no ${Commands.arg(words, 2)}. Enter room ${room} to see what it holds.")
        } else if how_many == bad or how_many == 0 or how_many > had {
            refuse(model, "Remove from 1 to ${had.to_str()} ${name}.")
        } else {
            kept = put(model.entries, room, name, had - how_many)
            focus = if model.mode == "room" and List.any(kept, |e| e.room == model.focus) { model.focus } else { "" }
            mode = if focus == "" { "load" } else { "room" }
            shown({ ..model, entries: kept }, mode, focus)
        }
    }
}

count_of : List(Entry), Str, Str -> U64
count_of = |entries, room, item| List.fold(entries, 0, |acc, e| if e.room == room and e.item == item { e.count } else { acc })

## Set how many of an item a room holds; zero takes the line away.
put : List(Entry), Str, Str, U64 -> List(Entry)
put = |entries, room, item, n| {
    same = |e| e.room == room and e.item == item
    if n == 0 {
        List.keep_if(entries, |e| !(same(e)))
    } else if count_of(entries, room, item) == 0 {
        List.append(entries, { room, item, count: n })
    } else {
        List.map(entries, |e| if same(e) { { ..e, count: n } } else { e })
    }
}

## Rooms in the order they were first listed.
room_list : List(Entry) -> List(Str)
room_list = |entries| List.fold(entries, [], |acc, e| if List.any(acc, |r| r == e.room) { acc } else { List.append(acc, e.room) })

## A room name in lower case: 1 to 20 letters, digits and hyphens, or "".
room_name : Str -> Str
room_name = |text| {
    bytes = List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    fine = List.all(bytes, |b| (b >= 97 and b <= 122) or (b >= 48 and b <= 57) or b == 45)
    if fine and !(List.is_empty(bytes)) and List.len(bytes) <= 20 { Str.from_utf8_lossy(bytes) } else { "" }
}

## Whole numbers of up to six digits; `bad` for anything else.
number : List(U8) -> U64
number = |bytes| {
    if List.is_empty(bytes) or List.len(bytes) > 6 {
        bad
    } else {
        List.fold(bytes, 0, |acc, b| if acc == bad or b < 48 or b > 57 { bad } else { acc * 10 + (b - 48).to_u64() })
    }
}

# --- The catalogue -------------------------------------------------------------

## Common moving box sizes and typical outer sizes of household furniture,
## width by depth by height in centimetres.
catalog : List(Item)
catalog = [
    { name: "small", box: Bool.True, w: 40, d: 30, h: 30 },
    { name: "medium", box: Bool.True, w: 50, d: 40, h: 40 },
    { name: "large", box: Bool.True, w: 60, d: 45, h: 45 },
    { name: "wardrobe-box", box: Bool.True, w: 50, d: 50, h: 100 },
    { name: "sofa", box: Bool.False, w: 200, d: 90, h: 85 },
    { name: "loveseat", box: Bool.False, w: 150, d: 90, h: 85 },
    { name: "armchair", box: Bool.False, w: 90, d: 90, h: 90 },
    { name: "coffee-table", box: Bool.False, w: 110, d: 60, h: 45 },
    { name: "tv-stand", box: Bool.False, w: 150, d: 40, h: 50 },
    { name: "tv", box: Bool.False, w: 120, d: 15, h: 75 },
    { name: "bookcase", box: Bool.False, w: 80, d: 30, h: 180 },
    { name: "double-bed", box: Bool.False, w: 140, d: 200, h: 50 },
    { name: "single-bed", box: Bool.False, w: 90, d: 200, h: 50 },
    { name: "mattress", box: Bool.False, w: 140, d: 200, h: 25 },
    { name: "wardrobe", box: Bool.False, w: 100, d: 60, h: 200 },
    { name: "dresser", box: Bool.False, w: 120, d: 50, h: 80 },
    { name: "bedside", box: Bool.False, w: 45, d: 40, h: 55 },
    { name: "dining-table", box: Bool.False, w: 160, d: 90, h: 75 },
    { name: "chair", box: Bool.False, w: 45, d: 50, h: 90 },
    { name: "desk", box: Bool.False, w: 120, d: 60, h: 75 },
    { name: "fridge", box: Bool.False, w: 60, d: 65, h: 180 },
    { name: "washer", box: Bool.False, w: 60, d: 60, h: 85 },
    { name: "bike", box: Bool.False, w: 180, d: 60, h: 100 },
]

blank_item : Item
blank_item = { name: "", box: Bool.False, w: 0, d: 0, h: 0 }

## A catalogue name, or a custom piece written WxDxH in whole centimetres,
## each from 1 to 300, with or without a trailing cm.
find_item : Str -> Try(Item, [Unknown])
find_item = |text| {
    lowered = lower_text(text)
    match List.first(List.keep_if(catalog, |c| c.name == lowered)) {
        Ok(found) => Ok(found)
        Err(_) => custom(lowered)
    }
}

custom : Str -> Try(Item, [Unknown])
custom = |text| {
    raw = Str.to_utf8(text)
    size = List.len(raw)
    ends_cm = if size >= 2 { List.drop_first(raw, size - 2) == [99, 109] } else { Bool.False }
    trimmed = if ends_cm { List.drop_last(raw, 2) } else { raw }
    sides = List.map(Str.split_on(Str.from_utf8_lossy(trimmed), "x"), |p| number(Str.to_utf8(p)))
    if List.len(sides) == 3 and List.all(sides, |s| s >= 1 and s <= max_side) {
        w = List.get(sides, 0) ?? 1
        d = List.get(sides, 1) ?? 1
        h = List.get(sides, 2) ?? 1
        Ok({ name: "${w.to_str()}x${d.to_str()}x${h.to_str()}", box: Bool.False, w, d, h })
    } else {
        Err(Unknown)
    }
}

item_of : Str -> Item
item_of = |name| match find_item(name) {
    Ok(it) => it
    Err(Unknown) => blank_item
}

volume : Item -> U64
volume = |it| it.w * it.d * it.h

## What a line of the inventory is called in a room view.
label : Item -> Str
label = |it| {
    if it.box {
        base = if it.name == "wardrobe-box" { "wardrobe" } else { it.name }
        "${base} box"
    } else if List.any(catalog, |c| c.name == it.name) {
        it.name
    } else {
        "${it.name} cm piece"
    }
}

# --- Totals --------------------------------------------------------------------

Tally : { cm3 : U64, boxes : U64, pieces : U64 }

tally : List(Entry) -> Tally
tally = |entries| List.fold(entries, { cm3: 0, boxes: 0, pieces: 0 }, |t, e| {
    it = item_of(e.item)
    v = volume(it) * e.count
    if it.box {
        { ..t, cm3: t.cm3 + v, boxes: t.boxes + e.count }
    } else {
        { ..t, cm3: t.cm3 + v, pieces: t.pieces + e.count }
    }
})

## `a / b`, rounded half up.
div_round : U64, U64 -> U64
div_round = |a, b| (a + b / 2) / b

## Cubic centimetres as cubic metres to two decimals, or as cubic feet to
## one: a cubic foot is exactly 28316.846592 cm³, and 10 / 28316.846592
## reduces to 78125 / 221225364.
vol : Str, U64 -> Str
vol = |units, cm3| {
    if units == "ft" {
        tenths = div_round(cm3 * 78125, 221225364)
        "${(tenths / 10).to_str()}.${(tenths % 10).to_str()} ft³"
    } else {
        hundredths = div_round(cm3, 10000)
        cents = hundredths % 100
        two = if cents < 10 { "0${cents.to_str()}" } else { cents.to_str() }
        "${(hundredths / 100).to_str()}.${two} m³"
    }
}

other_units : Str -> Str
other_units = |units| if units == "ft" { "m" } else { "ft" }

## Typical load space of each class, smallest first.
vans : List({ name : Str, cap : U64 })
vans = [
    { name: "small van", cap: 4000000 },
    { name: "medium van", cap: 7000000 },
    { name: "large van", cap: 12000000 },
    { name: "luton van", cap: 20000000 },
    { name: "7.5-tonne truck", cap: 35000000 },
]

cap_text : Str, U64 -> Str
cap_text = |units, cap| if units == "ft" { vol(units, cap) } else { "${(cap / 1000000).to_str()} m³" }

## The smallest class whose load space holds the volume with 25% to spare,
## so the load fills at most four fifths of it; or how many loads of the
## largest class it needs.
recommend : U64 -> { short : Str, cap : U64, loads : U64 }
recommend = |cm3| {
    fits = List.keep_if(vans, |v| cm3 * 5 <= v.cap * 4)
    match List.first(fits) {
        Ok(v) => { short: "a ${v.name}", cap: v.cap, loads: 1 }
        Err(_) => {
            biggest = List.last(vans) ?? { name: "truck", cap: 1 }
            per_load = biggest.cap * 4
            trips = (cm3 * 5 + per_load - 1) / per_load
            { short: "${trips.to_str()} loads of a ${biggest.name}", cap: biggest.cap, loads: trips }
        }
    }
}

plural : U64, Str, Str -> Str
plural = |n, one, many| if n == 1 { "1 ${one}" } else { "${n.to_str()} ${many}" }

contents : Tally -> Str
contents = |t| "${plural(t.boxes, "box", "boxes")} and ${plural(t.pieces, "piece", "pieces")}"

# --- Views ---------------------------------------------------------------------

lines : Model -> List(Str)
lines = |model| {
    if model.mode == "items" {
        item_lines(model.units)
    } else if model.mode == "room" {
        room_lines(model)
    } else {
        load_lines(model)
    }
}

load_lines : Model -> List(Str)
load_lines = |model| {
    if List.is_empty(model.entries) {
        []
    } else {
        u = model.units
        names = room_list(model.entries)
        per_room = List.map(names, |r| {
            t = tally(List.keep_if(model.entries, |e| e.room == r))
            "${r}: ${contents(t)}, ${vol(u, t.cm3)}"
        })
        all = tally(model.entries)
        rec = recommend(all.cm3)
        needed = div_round(all.cm3 * 5, 4)
        sizes = List.keep_if(catalog, |c| c.box)
        counts = List.keep_if(List.map(sizes, |c| { name: c.name, n: List.fold(model.entries, 0.U64, |acc, e| if e.item == c.name { acc + e.count } else { acc }) }), |s| s.n > 0)
        box_words = Str.join_with(List.map(counts, |s| "${s.n.to_str()} ${s.name}"), ", ")
        boxes_lines = if all.boxes == 0 { [] } else {
            rolls = (all.boxes + 7) / 8
            ["Get ${plural(all.boxes, "box", "boxes")}: ${box_words}", "Get ${plural(rolls, "roll", "rolls")} of tape, one per 8 boxes"]
        }
        piece_lines = if all.pieces == 0 { [] } else { ["Wrap ${plural(all.pieces, "piece", "pieces")} of furniture before loading"] }
        summary = [
            "Total ${vol(u, all.cm3)} (${vol(other_units(u), all.cm3)}): ${contents(all)} in ${plural(List.len(names), "room", "rooms")}",
            "Recommended: ${rec.short} (${cap_text(u, rec.cap)}), for ${vol(u, needed)} with 25% headroom",
        ]
        List.join([per_room, summary, boxes_lines, piece_lines, ["Label every box with its room: ${Str.join_with(names, ", ")}"]])
    }
}

room_lines : Model -> List(Str)
room_lines = |model| {
    mine = List.keep_if(model.entries, |e| e.room == model.focus)
    rows = List.map(mine, |e| {
        it = item_of(e.item)
        "${label(it)} x${e.count.to_str()}: ${vol(model.units, volume(it) * e.count)}"
    })
    t = tally(mine)
    List.append(rows, "${model.focus} total: ${contents(t)}, ${vol(model.units, t.cm3)}")
}

item_lines : Str -> List(Str)
item_lines = |units| List.map(catalog, |c| {
    kind = if c.box { " (box)" } else { "" }
    "${c.name}${kind}: ${c.w.to_str()}x${c.d.to_str()}x${c.h.to_str()} cm, ${vol(units, volume(c))}"
})

# --- Snapshots -----------------------------------------------------------------

## `mle1 <units> <mode> <focus or -> <room>/<item>/<count> ...`, or "" for a
## fresh estimate. With no challenge this is the whole snapshot, exactly as
## before; a challenge wraps it in an `mle2` envelope (see restore).
legacy_snapshot : Model -> Str
legacy_snapshot = |m| {
    if List.is_empty(m.entries) and m.units == "m" and m.mode == "load" {
        ""
    } else {
        focus = if m.focus == "" { "-" } else { m.focus }
        rows = List.map(m.entries, |e| "${e.room}/${e.item}/${e.count.to_str()}")
        Str.join_with(List.concat(["mle1", m.units, m.mode, focus], rows), " ")
    }
}

snapshot : Model -> Str
snapshot = |m| {
    inner = legacy_snapshot(m)
    if m.challenge == no_challenge {
        inner
    } else {
        saved_message = if Str.contains(m.message, "\n") { "" } else { m.message }
        "mle2\n${encode_challenge(m)}\nmsg\t${saved_message}\n${inner}"
    }
}

encode_challenge : Model -> Str
encode_challenge = |m| encode_fields(m.challenge, m.ok, m.seed)

encode_fields : Challenge, Bool, U64 -> Str
encode_fields = |c, ok, seed| {
    flag = |b| if b { "1" } else { "0" }
    "ch ${c.stage.to_str()} ${c.score.to_str()} ${c.streak.to_str()} ${c.wins.to_str()} ${c.lives.to_str()} ${c.level.to_str()} ${flag(c.answered)} ${flag(c.hinted)} ${flag(c.done)} ${flag(ok)} ${c.variant.to_str()} ${c.owed.to_str()} ${seed.to_str()}"
}

## The first-pass `mle2` line had eleven words and no variant, owed or
## seed; those snapshots still restore, as variant 0 with no debt.
legacy_encode_fields : Challenge, Bool -> Str
legacy_encode_fields = |c, ok| {
    flag = |b| if b { "1" } else { "0" }
    "ch ${c.stage.to_str()} ${c.score.to_str()} ${c.streak.to_str()} ${c.wins.to_str()} ${c.lives.to_str()} ${c.level.to_str()} ${flag(c.answered)} ${flag(c.hinted)} ${flag(c.done)} ${flag(ok)}"
}

hint_cost : U64 -> U64
hint_cost = |stage| 20 + stage * 10

## Most a score can be after `completed` rounds, winning every one in
## order with the full streak bonus each time.
max_score : U64 -> U64
max_score = |completed| List.fold(List.map_with_index(List.repeat(0, completed), |_, i| i + 1), 0, |acc, stage| acc + points_for(stage) + (stage - 1) * 25)

## Debt can only come from hint charges (up to the current round) and
## wrong-answer penalties, so it is bounded by those charges.
max_owed : U64, U64 -> U64
max_owed = |stage, losses| List.fold(List.map_with_index(List.repeat(0, stage), |_, i| i + 1), 50 * losses, |acc, s| acc + hint_cost(s))

## A challenge record the game can actually reach: wins and losses
## account for every completed round, lives match the losses, a game
## is done exactly when the last round was answered or the last life
## was spent, and score and debt stay inside what play can produce.
challenge_reachable : Challenge -> Bool
challenge_reachable = |c| {
    if c.stage < 1 or c.stage > 6 {
        Bool.False
    } else {
        completed = if c.answered { c.stage } else { c.stage - 1 }
        losses = if c.wins <= completed { completed - c.wins } else { 99 }
        c.wins <= completed and c.lives + losses == 3 and
            c.done == (c.answered and (c.stage == 6 or c.lives == 0)) and
            (c.done or c.lives >= 1) and
            c.streak <= c.wins and (losses > 0 or c.streak == c.wins) and
            c.score <= max_score(completed) and (c.wins > 0 or c.score == 0) and
            (c.owed == 0 or c.score == 0) and c.owed <= max_owed(c.stage, losses)
    }
}

decode_challenge : Str -> Try({ challenge : Challenge, ok : Bool, seed : U64 }, [BadState])
decode_challenge = |text| {
    words = Str.split_on(text, " ")
    num = |i| number(Str.to_utf8(Commands.arg(words, i)))
    stage = num(1)
    score = num(2)
    streak = num(3)
    wins = num(4)
    lives = num(5)
    level = num(6)
    answered = num(7)
    hinted = num(8)
    done = num(9)
    ok_flag = num(10)
    variant = if List.len(words) == 14 { num(11) } else { 0 }
    owed = if List.len(words) == 14 { num(12) } else { 0 }
    seed = if List.len(words) == 14 { num(13) } else { 0 }
    challenge = { stage, score, streak, wins, lives, level, answered: answered == 1, hinted: hinted == 1, done: done == 1, variant, owed }
    canonical = if List.len(words) == 14 {
        text == encode_fields(challenge, ok_flag == 1, seed)
    } else {
        text == legacy_encode_fields(challenge, ok_flag == 1)
    }
    valid = Commands.arg(words, 0) == "ch" and (List.len(words) == 11 or List.len(words) == 14) and
        stage >= 1 and stage <= 6 and score != bad and owed != bad and seed < 1000000 and
        streak <= 6 and wins <= 6 and lives <= 3 and level >= 1 and level <= 9 and
        answered <= 1 and hinted <= 1 and done <= 1 and ok_flag <= 1 and variant <= 4 and
        canonical and challenge_reachable(challenge)
    if valid {
        Ok({ challenge, ok: ok_flag == 1, seed })
    } else {
        Err(BadState)
    }
}

## Legacy snapshots ("" or `mle1 ...`) restore exactly as before, with no
## challenge. An `mle2` envelope carries the challenge record, the ok flag
## and the one-line message around that same legacy snapshot, so a game in
## progress round-trips exactly. The legacy part is replayed through the
## same commands, and kept only when it snapshots back to the same text.
restore : Str -> Model
restore = |text| {
    if Str.starts_with(text, "mle2\n") {
        parts = Str.split_on(text, "\n")
        inner = Commands.arg(parts, 3)
        match decode_challenge(Commands.arg(parts, 1)) {
            Ok(saved) => {
                base = restore(inner)
                stored = Commands.arg(parts, 2)
                message = if Str.starts_with(stored, "msg\t") {
                    Str.from_utf8_lossy(List.drop_first(Str.to_utf8(stored), 4))
                } else {
                    ""
                }
                if List.len(parts) != 4 or !(Str.starts_with(stored, "msg\t")) or Str.starts_with(inner, "mle2\n") or snapshot(base) != inner {
                    init(0)
                } else {
                    { ..base, seed: saved.seed, challenge: saved.challenge, ok: saved.ok, message: if message == "" { challenge_message(saved.challenge) } else { message } }
                }
            }
            Err(_) => init(0)
        }
    } else {
        restore_legacy(text)
    }
}

restore_legacy : Str -> Model
restore_legacy = |text| {
    words = List.keep_if(Str.split_on(text, " "), |w| w != "")
    if Commands.arg(words, 0) != "mle1" or List.len(words) < 4 {
        init(0)
    } else {
        start = { model: init(0), good: Bool.True }
        filled = List.fold(List.drop_first(words, 4), start, |acc, row| {
            parts = Str.split_on(row, "/")
            if !(acc.good) or List.len(parts) != 3 {
                { ..acc, good: Bool.False }
            } else {
                next = apply(acc.model, ["add", Commands.arg(parts, 0), Commands.arg(parts, 1), Commands.arg(parts, 2)])
                { model: next, good: next.ok }
            }
        })
        measured = apply(filled.model, ["units", Commands.arg(words, 1)])
        mode = Commands.arg(words, 2)
        viewed = if mode == "items" { apply(measured, ["items"]) } else if mode == "room" { apply(measured, ["room", Commands.arg(words, 3)]) } else { apply(measured, ["load"]) }
        if filled.good and measured.ok and viewed.ok and snapshot(viewed) == text { viewed } else { init(0) }
    }
}

# --- Challenge -----------------------------------------------------------------
##
## Six rounds from this app's own math: box volumes, tape rolls, 25%
## headroom, cubic feet, truck loads and the worked example. The seed
## picks a variant that rotates the round order and shifts every
## quantity, and each new game advances the seed, so answers cannot be
## memorised from a previous run. A harder run (next after game over)
## also scales the quantities by its level. Correct answers earn points
## plus a streak bonus; wrong answers cost 50 pts and a life (three
## lives); a hint costs 20 + 10 x round pts once per round, taken as
## debt when the score cannot cover it, so it is never free. Four or
## more wins out of six is a win, graded S-F. The calculator and the
## worked example are paused while a game runs; quit hands them back.

Scenario : { prompt : Str, goal_num : U64, hint_text : Str }

scenario_for : U64, U64, U64 -> Scenario
scenario_for = |stage, level, variant| {
    k = if level == 0 { 1 } else { level }
    v = variant
    kind = if stage == 0 { 1 } else { (stage - 1 + v) % 6 + 1 }
    match kind {
        1 => {
            medium = (6 + v) * k
            small = (4 + v) * k
            cm3 = volume(item_of("medium")) * medium + volume(item_of("small")) * small
            {
                prompt: "${medium.to_str()} medium boxes (50x40x40 cm) and ${small.to_str()} small boxes (40x30x30 cm): total volume in hundredths of a m³, rounded half up?",
                goal_num: div_round(cm3, 10000),
                hint_text: "Volume is width x depth x height per box; add them up, then divide cm³ by 10000 for hundredths of a m³.",
            }
        }
        2 => {
            boxes = (37 + 6 * v) * k
            {
                prompt: "You pack ${boxes.to_str()} boxes and use one roll of tape per 8 boxes: how many rolls do you need?",
                goal_num: (boxes + 7) / 8,
                hint_text: "Rolls round up: (boxes + 7) / 8, dropping the remainder.",
            }
        }
        3 => {
            total = (9 + v) * k
            cm3 = total * 1000000
            {
                prompt: "A load is ${total.to_str()} m³. With 25% headroom, how many hundredths of a m³ must the van hold?",
                goal_num: div_round(div_round(cm3 * 5, 4), 10000),
                hint_text: "Headroom multiplies by 5/4; hundredths of a m³ are cm³ divided by 10000.",
            }
        }
        4 => {
            sofas = (1 + v) * k
            cm3 = volume(item_of("sofa")) * sofas
            {
                prompt: "${plural(sofas, "sofa", "sofas")} at 200x90x85 cm each: total volume in tenths of a ft³, rounded half up?",
                goal_num: div_round(cm3 * 78125, 221225364),
                hint_text: "One sofa is 1530000 cm³ and a cubic metre is about 35.3 ft³, so tenths of a ft³ are roughly cm³ x 353 / 1000000.",
            }
        }
        5 => {
            total = (60 + 7 * v) * k
            cm3 = total * 1000000
            {
                prompt: "A move is ${total.to_str()} m³. A 7.5-tonne truck holds 35 m³ and you keep 25% headroom: how many truck loads?",
                goal_num: recommend(cm3).loads,
                hint_text: "With headroom each load carries at most 28 m³; loads round up from total / 28.",
            }
        }
        _ => {
            bedrooms = (1 + v) * k
            furniture = (volume(item_of("double-bed")) + volume(item_of("wardrobe")) + volume(item_of("dresser"))) * bedrooms
            boxes = volume(item_of("medium")) * (6 * bedrooms) + volume(item_of("small")) * (4 * bedrooms)
            cm3 = furniture + boxes
            {
                prompt: "${plural(bedrooms, "bedroom", "bedrooms")} like the example (double-bed 1.40 m³, wardrobe 1.20, dresser 0.48, 6 medium boxes, 4 small boxes each): total in hundredths of a m³, rounded half up?",
                goal_num: div_round(cm3, 10000),
                hint_text: "Per bedroom the furniture is 3.08 m³; a medium box is 0.08 m³ and a small box 0.036 m³.",
            }
        }
    }
}

points_for : U64 -> U64
points_for = |stage| 100 + (stage - 1) * 50

grade_for : U64 -> Str
grade_for = |wins| match wins {
    6 => "S"
    5 => "A"
    4 => "B"
    3 => "C"
    2 => "D"
    1 => "E"
    _ => "F"
}

verdict_word : U64 -> Str
verdict_word = |wins| if wins >= 4 { "YOU WIN" } else { "YOU LOSE" }

challenge_message : Challenge -> Str
challenge_message = |c| {
    if c.done {
        "Challenge over: ${verdict_word(c.wins)} - score ${c.score.to_str()}, wins ${c.wins.to_str()}/6, grade ${grade_for(c.wins)}. Type next for a harder run or challenge to play again."
    } else {
        sc = scenario_for(c.stage, c.level, c.variant)
        "Round ${c.stage.to_str()}/6 (level ${c.level.to_str()}): ${sc.prompt} Answer with a whole number (worth ${points_for(c.stage).to_str()} pts)."
    }
}

## The declared button row lists exact command strings the parser
## accepts, and only the ones that work in the current state: answer
## choices (the goal among two near misses, rotated by round, variant
## and level so the right one is not always first), hint and quit
## while a round is open; next once it is answered; challenge, example
## and items when no game is running.
buttons_for : Challenge -> Str
buttons_for = |c| {
    buttons = List.map(actions_for(c), |item| "[${item.action}]")
    row = Str.join_with(buttons, " ")
    "Buttons: ${row}"
}

actions_for : Challenge -> List(Panel.Action)
actions_for = |c| {
    challenge = { id: "challenge", action: "challenge", label: "Challenge" }
    help_action = { id: "help", action: "help", label: "How to use" }
    quit = { id: "quit", action: "quit", label: "Quit" }
    next = { id: "next", action: "next", label: "Next" }
    if c.stage == 0 or c.done {
        tools = [
            challenge,
            { id: "example", action: "example", label: "Try an example" },
            { id: "items", action: "items", label: "Items" },
            help_action,
            { id: "reset", action: "reset", label: "Start over" },
        ]
        if c.done { List.prepend(tools, next) } else { tools }
    } else if c.answered {
        [next, challenge, quit, help_action]
    } else {
        goal = scenario_for(c.stage, c.level, c.variant).goal_num
        step = if goal / 10 == 0 { 1 } else { goal / 10 }
        low = goal - step
        high = goal + step
        options = match (c.stage + c.variant + c.level) % 3 {
            0 => [low, goal, high]
            1 => [goal, high, low]
            _ => [high, low, goal]
        }
        picks = List.map(options, |n| { id: "answer-${n.to_str()}", action: "answer ${n.to_str()}", label: "Answer ${n.to_str()}" })
        List.concat(picks, [{ id: "hint", action: "hint", label: "Hint" }, quit, help_action])
    }
}

challenge_active : Challenge -> Bool
challenge_active = |c| c.stage >= 1 and !(c.done)

challenge_lines : Model -> List(Str)
challenge_lines = |model| {
    c = model.challenge
    buttons = buttons_for(c)
    if c.stage == 0 {
        ["Goal: win 4+ of 6 rounds - type challenge for load-estimating rounds of boxes, vans and truck loads!", buttons]
    } else if c.done {
        ["Challenge over: ${verdict_word(c.wins)} score ${c.score.to_str()} wins ${c.wins.to_str()}/6 grade ${grade_for(c.wins)} - next starts a harder run", buttons]
    } else {
        danger = if c.lives == 1 { " DANGER: last life!" } else { "" }
        debt = if c.owed > 0 { " debt ${c.owed.to_str()}" } else { "" }
        [
            "Goal: win 4+ of 6 - round ${c.stage.to_str()}/6 level ${c.level.to_str()} score ${c.score.to_str()}${debt} wins ${c.wins.to_str()}/6 streak ${c.streak.to_str()} lives ${c.lives.to_str()} - answer with a whole number!${danger}",
            scenario_for(c.stage, c.level, c.variant).prompt,
            buttons,
        ]
    }
}

begin_challenge : Model, U64, Str -> Model
begin_challenge = |model, level, prefix| {
    fresh = { stage: 1, score: 0, streak: 0, wins: 0, lives: 3, level, answered: Bool.False, hinted: Bool.False, done: Bool.False, variant: model.seed % 5, owed: 0 }
    { ..model, ok: Bool.True, seed: (model.seed + 1) % 1000000, challenge: fresh, message: "${prefix}${challenge_message(fresh)}" }
}

start_challenge : Model -> Model
start_challenge = |model| {
    warning = if model.challenge.stage > 0 and !model.challenge.done {
        "Warning: restarting loses your score of ${model.challenge.score.to_str()}. "
    } else {
        ""
    }
    begin_challenge(model, 1, warning)
}

next_round : Model -> Model
next_round = |model| {
    c = model.challenge
    if c.stage == 0 {
        { ..model, ok: Bool.False, message: "No challenge in play. Type challenge to start one." }
    } else if c.done {
        if c.level >= 9 {
            begin_challenge(model, 9, "Top level again! ")
        } else {
            begin_challenge(model, c.level + 1, "Harder run! ")
        }
    } else if !c.answered {
        { ..model, ok: Bool.False, message: "Danger: answer round ${c.stage.to_str()} first with a whole number - skipping is not allowed!" }
    } else {
        advanced = { ..c, stage: c.stage + 1, answered: Bool.False, hinted: Bool.False }
        { ..model, ok: Bool.True, challenge: advanced, message: "Stakes rise: ${points_for(advanced.stage).to_str()} pts on offer, hints now ${hint_cost(advanced.stage).to_str()} pts. ${challenge_message(advanced)}" }
    }
}

use_hint : Model -> Model
use_hint = |model| {
    c = model.challenge
    sc = scenario_for(c.stage, c.level, c.variant)
    low = sc.goal_num * 3 / 4
    high = sc.goal_num * 5 / 4 + 1
    text = "${sc.hint_text} The answer is between ${low.to_str()} and ${high.to_str()}."
    cost = hint_cost(c.stage)
    if c.stage == 0 or c.done {
        { ..model, ok: Bool.False, message: "No round in play. Type challenge to start." }
    } else if c.answered {
        { ..model, ok: Bool.False, message: "Round ${c.stage.to_str()} is already answered. Type next." }
    } else if c.hinted {
        { ..model, ok: Bool.True, message: "Hint (already paid): ${text}" }
    } else {
        paid = if c.score >= cost { cost } else { c.score }
        charged = { ..c, hinted: Bool.True, score: c.score - paid, owed: c.owed + (cost - paid) }
        debt = if charged.owed > 0 { " Debt ${charged.owed.to_str()} pts comes off your next winnings." } else { "" }
        { ..model, ok: Bool.True, challenge: charged, message: "Hint (-${cost.to_str()} pts): ${text} Score ${charged.score.to_str()}.${debt}" }
    }
}

answer_round : Model, Str -> Model
answer_round = |model, pick| {
    c = model.challenge
    sc = scenario_for(c.stage, c.level, c.variant)
    given = number(Str.to_utf8(pick))
    if c.stage == 0 or c.done {
        { ..model, ok: Bool.False, message: "No round in play. Type challenge to start." }
    } else if c.answered {
        { ..model, ok: Bool.False, message: "Round ${c.stage.to_str()} is already answered. Type next." }
    } else if given == bad {
        { ..model, ok: Bool.False, message: "\"${pick}\" is not a whole number from 0 to 999999. Answer with a whole number, such as answer 42." }
    } else if given == sc.goal_num {
        bonus = c.streak * 25
        gained = points_for(c.stage) + bonus
        repaid = if c.owed >= gained { gained } else { c.owed }
        won = { ..c, score: c.score + (gained - repaid), owed: c.owed - repaid, streak: c.streak + 1, wins: c.wins + 1, answered: Bool.True, done: c.stage == 6 }
        debt = if repaid > 0 { " Debt ${repaid.to_str()} pts repaid." } else { "" }
        tail = if won.done {
            "Challenge complete: ${verdict_word(won.wins)}, grade ${grade_for(won.wins)}! Type next for a harder run."
        } else {
            "Type next for round ${(c.stage + 1).to_str()}."
        }
        { ..model, ok: Bool.True, challenge: won, message: "Correct! The answer is ${sc.goal_num.to_str()}. +${gained.to_str()} pts (streak bonus ${bonus.to_str()}).${debt} Score ${won.score.to_str()}. ${tail}" }
    } else {
        lives = if c.lives >= 1 { c.lives - 1 } else { 0 }
        paid = if c.score >= 50 { 50 } else { c.score }
        lost = { ..c, score: c.score - paid, owed: c.owed + (50 - paid), streak: 0, lives, answered: Bool.True, done: lives == 0 or c.stage == 6 }
        debt = if lost.owed > 0 { " Debt ${lost.owed.to_str()} pts comes off your next winnings." } else { "" }
        tail = if lives == 0 {
            "Game over: ${verdict_word(lost.wins)}, grade ${grade_for(lost.wins)}. Type next for a harder run or challenge to retry."
        } else if lost.done {
            "Challenge complete: ${verdict_word(lost.wins)}, grade ${grade_for(lost.wins)}! Type next for a harder run."
        } else if lives == 1 {
            "DANGER: one life left! Type next for round ${(c.stage + 1).to_str()}."
        } else {
            "Lives left ${lives.to_str()}. Type next for round ${(c.stage + 1).to_str()}."
        }
        { ..model, ok: Bool.False, challenge: lost, message: "Wrong! The answer is ${sc.goal_num.to_str()}, not ${given.to_str()}. -50 pts.${debt} Score ${lost.score.to_str()}. ${tail}" }
    }
}

run : List(Str) -> Model
run = |inputs| List.fold(inputs, init(0), |m, line| update(m, 1, line))

# Volumes: 40 x 30 x 30 cm is 36000 cm³, shown as 0.04 m³ and 1.3 ft³. A
# cubic metre is 35.3147 ft³.
expect vol("m", 36000) == "0.04 m³" and vol("ft", 36000) == "1.3 ft³" and vol("m", 1000000) == "1.00 m³" and vol("ft", 1000000) == "35.3 ft³"
expect vol("m", 3704000) == "3.70 m³" and vol("m", 7458000) == "7.46 m³" and vol("ft", 7458000) == "263.4 ft³" and vol("m", 0) == "0.00 m³"
expect vol("ft", 28317) == "1.0 ft³" and vol("m", 105000) == "0.11 m³" and vol("m", 104999) == "0.10 m³"
expect volume(item_of("sofa")) == 1530000 and volume(item_of("medium")) == 80000 and volume(item_of("200x90x85cm")) == 1530000

# Custom sizes: whole centimetres from 1 to 300 a side, written back plainly.
expect item_of("200x90x85").name == "200x90x85" and item_of("090x90x85cm").name == "90x90x85" and !(item_of("12x34x56").box)
expect find_item("301x10x10") == Err(Unknown) and find_item("0x10x10") == Err(Unknown) and find_item("10x10") == Err(Unknown) and find_item("10x10x10x10") == Err(Unknown)
expect find_item("1.5x10x10") == Err(Unknown) and find_item("piano") == Err(Unknown) and find_item("") == Err(Unknown) and item_of("Sofa").name == "sofa" and item_of("200X90X85CM").name == "200x90x85"
expect room_name("Kids-Room") == "kids-room" and room_name("") == "" and room_name("living room") == "" and room_name("a_b") == "" and room_name("abcdefghijklmnopqrstu") == ""

# Recommendations keep a quarter in hand: 3.2 m³ is the most a 4 m³ van
# takes, and past 28 m³ the move needs more than one truck.
expect recommend(3200000).short == "a small van" and recommend(3200001).short == "a medium van" and recommend(9322500).short == "a large van"
expect recommend(16000000).short == "a luton van" and recommend(28000000).short == "a 7.5-tonne truck" and recommend(28000001).short == "2 loads of a 7.5-tonne truck"
expect recommend(56000000).loads == 2 and recommend(56000001).loads == 3 and recommend(1).short == "a small van"

# The worked example: bedroom 3.704 m³, kitchen 3.754 m³, 7.458 m³ in all;
# with 25% to spare that is 9.3225 m³, more than a 7 m³ van and within 12.
expect lines(example(init(0))) == [
    "bedroom: 10 boxes and 3 pieces, 3.70 m³",
    "kitchen: 14 boxes and 7 pieces, 3.75 m³",
    "Total 7.46 m³ (263.4 ft³): 24 boxes and 10 pieces in 2 rooms",
    "Recommended: a large van (12 m³), for 9.32 m³ with 25% headroom",
    "Get 24 boxes: 10 small, 14 medium",
    "Get 3 rolls of tape, one per 8 boxes",
    "Wrap 10 pieces of furniture before loading",
    "Label every box with its room: bedroom, kitchen",
]
expect example(init(0)).message == "Recommended: a large van. Enter add, remove, room <name>, items or units m or ft."
expect List.take_first(lines(update(example(init(0)), 1, "units ft")), 4) == [
    "bedroom: 10 boxes and 3 pieces, 130.8 ft³",
    "kitchen: 14 boxes and 7 pieces, 132.6 ft³",
    "Total 263.4 ft³ (7.46 m³): 24 boxes and 10 pieces in 2 rooms",
    "Recommended: a large van (423.8 ft³), for 329.2 ft³ with 25% headroom",
]
expect lines(update(example(init(0)), 1, "room bedroom")) == [
    "double-bed x1: 1.40 m³",
    "wardrobe x1: 1.20 m³",
    "dresser x1: 0.48 m³",
    "medium box x6: 0.48 m³",
    "small box x4: 0.14 m³",
    "bedroom total: 10 boxes and 3 pieces, 3.70 m³",
]

# Adding merges into the same line; removing takes away and drops empty lines.
expect run(["add hall medium 2", "add HALL medium 3"]).entries == [{ room: "hall", item: "medium", count: 5 }]
expect run(["add hall 200x90x85", "add hall 200x90x85cm 2"]).entries == [{ room: "hall", item: "200x90x85", count: 3 }]
expect run(["add hall medium 5", "remove hall medium 2"]).entries == [{ room: "hall", item: "medium", count: 3 }]
expect run(["add hall medium 5", "remove hall medium 5", "add den small"]).entries == [{ room: "den", item: "small", count: 1 }]
expect run(["add hall sofa", "add den chair", "remove hall"]).entries == [{ room: "den", item: "chair", count: 1 }]
expect lines(run(["add hall wardrobe-box 2", "room hall"])) == ["wardrobe box x2: 0.50 m³", "hall total: 2 boxes and 0 pieces, 0.50 m³"]
expect lines(run(["add hall 10x10x10 3", "room hall"])) == ["10x10x10 cm piece x3: 0.00 m³", "hall total: 0 boxes and 3 pieces, 0.00 m³"]
expect lines(run(["add hall chair"])) == [
    "hall: 0 boxes and 1 piece, 0.20 m³",
    "Total 0.20 m³ (7.2 ft³): 0 boxes and 1 piece in 1 room",
    "Recommended: a small van (4 m³), for 0.25 m³ with 25% headroom",
    "Wrap 1 piece of furniture before loading",
    "Label every box with its room: hall",
]
expect List.take_first(List.drop_first(lines(run(["add hall small"])), 3), 2) == ["Get 1 box: 1 small", "Get 1 roll of tape, one per 8 boxes"]
expect run(["add hall medium 999"]).ok and !(run(["add hall medium 999", "add hall medium"]).ok) and !(run(["add hall medium 1000"]).ok)

# Errors say what to fix and leave the estimate as it was.
expect !(run(["add"]).ok) and !(run(["add hall"]).ok) and !(run(["add hall piano"]).ok) and !(run(["add hall medium 0"]).ok) and !(run(["add hall medium x"]).ok)
expect !(run(["add a_b medium"]).ok) and !(run(["add hall medium 2 3"]).ok) and !(run(["remove"]).ok) and !(run(["remove hall"]).ok)
expect !(run(["add hall medium 2", "remove hall medium 3"]).ok) and !(run(["add hall medium", "remove hall small"]).ok) and !(run(["add hall medium", "remove den"]).ok)
expect !(run(["room"]).ok) and !(run(["room hall"]).ok) and !(run(["units yards"]).ok) and !(run(["units"]).ok)
expect update(example(init(0)), 1, "add bedroom piano").entries == example(init(0)).entries and !(update(example(init(0)), 1, "add bedroom piano").ok)
expect Str.contains(run(["frobnicate"]).message, "\"frobnicate\" is not a command") and run([""]).message == help and !(run([""]).ok) and run(["help"]).message == help
expect !(update(init(0), 1, "add hall medium\nadd hall small").ok) and update(init(0), 1, "add hall medium\n").ok

# Room and line limits.
twelve = List.map_with_index(List.repeat(0, 12), |_, i| "add r${(i + 1).to_str()} small")
expect run(twelve).ok and !(run(List.append(twelve, "add r13 small")).ok) and run(List.append(twelve, "add r12 medium")).ok
forty = List.map_with_index(List.repeat(0, 40), |_, i| "add hall ${(i + 10).to_str()}x10x10")
expect run(forty).ok and !(run(List.append(forty, "add hall 50x10x10")).ok) and run(List.append(forty, "add hall 49x10x10")).ok

# Views and clearing.
expect List.len(lines(run(["items"]))) == 23 and List.first(lines(run(["items"]))) == Ok("small (box): 40x30x30 cm, 0.04 m³")
expect List.first(lines(run(["units ft", "items"]))) == Ok("small (box): 40x30x30 cm, 1.3 ft³") and List.last(lines(run(["items"]))) == Ok("bike: 180x60x100 cm, 1.08 m³")
expect update(example(init(0)), 1, "clear") == init(0) and update(run(["units ft", "add hall sofa"]), 1, "clear").units == "ft"
expect run(["add hall sofa", "room hall", "remove hall sofa"]).mode == "load" and run(["add hall sofa 2", "room hall", "remove hall sofa"]).mode == "room"
expect lines(init(0)) == [] and init(0).message == help and init(0).ok

# Snapshots restore the same state and view.
expect snapshot(init(0)) == "" and restore("") == init(0) and snapshot(run(["units ft"])) == "mle1 ft load -"
expect snapshot(run(["add hall medium 2", "add den 200x90x85cm"])) == "mle1 m load - hall/medium/2 den/200x90x85/1"
expect List.all([example(init(0)), update(example(init(0)), 1, "room kitchen"), update(example(init(0)), 1, "units ft"), run(["units ft", "items"]), run(["add hall 10x20x30 7", "add Den bike"])], |m| restore(snapshot(m)) == m)
expect view(restore(snapshot(update(example(init(0)), 1, "room bedroom")))) == view(update(example(init(0)), 1, "room bedroom"))
expect restore("mle1 m load - hall/piano/2") == init(0) and restore("mle1 yards load -") == init(0) and restore("mle1 m room den hall/medium/2") == init(0)
expect restore("mle1 m load - hall/medium/2 hall/medium/3") == init(0) and restore("mle2 m load -") == init(0) and restore("mle1 m load - hall/medium") == init(0)
expect Str.contains(view(example(init(0))), "Moving Load Estimator") and Str.contains(records(example(init(0))), "Recommended: a large van (12 m³)")
expect Str.contains(stdio_view(example(init(0))), "Total 7.46 m³ (263.4 ft³)")

# Challenge: idle view carries the goal and a declared Buttons row of
# exact, state-aware command strings; records stay as before, and a
# bare number while idle explains itself.
expect Str.contains(view(init(0)), "Goal: win 4+ of 6 rounds") and Str.contains(view(init(0)), "Buttons: [challenge] [example] [items] [help] [reset]")
expect !(Str.contains(view(init(0)), "[hint]")) and !(Str.contains(records(init(0)), "Buttons:")) and !(Str.contains(records(example(init(0))), "Buttons:"))
expect Str.contains(run(["62"]).message, "\"62\" is not a command") and !(run(["62"]).ok) and !(run(["answer 62"]).ok) and !(run(["hint"]).ok) and !(run(["next"]).ok) and !(run(["quit"]).ok)
expect {
    m = update(init(0), 1, "challenge")
    m.ok and m.challenge.stage == 1 and m.challenge.lives == 3 and m.challenge.level == 1 and
        Str.contains(m.message, "Round 1/6") and Str.contains(view(m), "Goal: win 4+ of 6 - round 1/6") and
        Str.contains(view(m), "wins 0/6") and
        Str.contains(view(m), "Buttons: [answer 68] [answer 56] [answer 62] [hint] [quit] [help]")
}

# Win path, answers from the formulas: 6 medium + 4 small is 624000 cm³
# (62 hundredths), 37 boxes need 5 tape rolls, 9 m³ with headroom is 1125
# hundredths, a sofa is 540 tenths of a ft³, 60 m³ is 3 truck loads, and
# the example bedroom is 3704000 cm³ (370 hundredths). Points 100..350
# plus streak bonuses 0..125 make 1725.
expect scenario_for(1, 1, 0).goal_num == 62 and scenario_for(2, 1, 0).goal_num == 5 and scenario_for(3, 1, 0).goal_num == 1125
expect scenario_for(4, 1, 0).goal_num == 540 and scenario_for(5, 1, 0).goal_num == 3 and scenario_for(6, 1, 0).goal_num == 370
expect {
    r1 = update(update(init(0), 1, "challenge"), 1, "62")
    r2 = update(update(r1, 1, "next"), 1, "answer 5")
    r3 = update(update(r2, 1, "next"), 1, "1125")
    r4 = update(update(r3, 1, "next"), 1, "answer 540")
    r5 = update(update(r4, 1, "next"), 1, "3")
    r6 = update(update(r5, 1, "next"), 1, "answer 370")
    r1.challenge.score == 100 and r1.challenge.streak == 1 and
        r6.challenge.done and r6.challenge.wins == 6 and r6.challenge.score == 1725 and
        Str.contains(r6.message, "YOU WIN") and Str.contains(r6.message, "grade S") and
        Str.contains(view(r6), "Challenge over: YOU WIN") and restore(snapshot(r6)) == r6
}

# Lose path: three wrong answers spend three lives, with a DANGER warning
# on the last one, and the streak and score reset.
expect {
    r1 = update(update(init(0), 1, "challenge"), 1, "answer 1")
    r2 = update(update(r1, 1, "next"), 1, "answer 1")
    r3 = update(update(r2, 1, "next"), 1, "answer 1")
    !r1.ok and r1.challenge.lives == 2 and r2.challenge.lives == 1 and
        Str.contains(r2.message, "DANGER: one life left") and
        Str.contains(view(update(r2, 1, "next")), "DANGER: last life") and
        r3.challenge.done and r3.challenge.lives == 0 and r3.challenge.score == 0 and
        Str.contains(r3.message, "Game over") and Str.contains(r3.message, "YOU LOSE") and
        Str.contains(r3.message, "grade F")
}

# Hints cost 20 + 10 x round pts once per round and give the formula
# and a range; answering twice or skipping ahead is refused.
expect {
    r1 = update(update(init(0), 1, "challenge"), 1, "answer 62")
    r2 = update(r1, 1, "next")
    h1 = update(r2, 1, "hint")
    h2 = update(h1, 1, "hint")
    h1.ok and h1.challenge.score == 60 and Str.contains(h1.message, "Hint (-40 pts)") and
        Str.contains(h1.message, "between 3 and 7") and h2.challenge.score == 60 and
        !(update(r1, 1, "answer 62").ok) and !(update(r2, 1, "answer x").ok)
}
expect {
    m1 = update(init(0), 1, "challenge")
    blocked = update(m1, 1, "next")
    !blocked.ok and blocked.challenge.stage == 1 and Str.contains(blocked.message, "Danger: answer round 1 first")
}

# Next after game over starts a harder run at level 2, and the seed
# has advanced, so the variant rotates round 1 to tape rolls:
# (37 + 6) x 2 = 86 boxes need 11 rolls.
expect scenario_for(1, 2, 0).goal_num == 125 and scenario_for(2, 2, 0).goal_num == 10 and scenario_for(1, 2, 1).goal_num == 11
expect {
    r1 = update(update(init(0), 1, "challenge"), 1, "answer 1")
    r2 = update(update(r1, 1, "next"), 1, "answer 1")
    r3 = update(update(r2, 1, "next"), 1, "answer 1")
    again = update(r3, 1, "next")
    a1 = update(again, 1, "answer 11")
    again.challenge.level == 2 and again.challenge.stage == 1 and again.challenge.score == 0 and
        again.challenge.lives == 3 and Str.contains(again.message, "Harder run!") and
        Str.contains(again.message, "86 boxes") and again.challenge.variant == 1 and a1.ok and a1.challenge.score == 100
}

# Snapshots: a game in progress round-trips through the mle2 envelope,
# with or without a calculator estimate; legacy snapshots restore with
# the challenge off, exactly as before.
expect {
    r1 = update(update(init(0), 1, "challenge"), 1, "answer 62")
    r2 = update(update(r1, 1, "next"), 1, "hint")
    Str.starts_with(snapshot(r2), "mle2\n") and restore(snapshot(r2)) == r2
}
expect {
    m1 = update(example(init(0)), 1, "challenge")
    m2 = update(m1, 1, "answer 1")
    restore(snapshot(m2)) == m2 and lines(restore(snapshot(m2))) == lines(m2) and !restore(snapshot(m2)).ok
}
expect restore("mle1 m load - hall/medium/2").challenge == no_challenge and snapshot(run(["add hall medium 2"])) == "mle1 m load - hall/medium/2"
expect restore("mle2\nch 9 0 0 0 3 1 0 0 0 1\nmsg\tx\n") == init(0) and restore("mle2\nnonsense\nmsg\tx\n") == init(0)

# The calculator and example are paused for the whole challenge so
# they cannot be used as an answer oracle, and the estimate is hidden;
# quit hands them back with the estimate intact, and after game over
# the calculator works again.
expect {
    m1 = update(example(init(0)), 1, "challenge")
    blocked_add = update(m1, 1, "add hall medium 2")
    blocked_example = update(m1, 1, "example")
    blocked_items = update(m1, 1, "items")
    quit = update(m1, 1, "quit")
    back = update(quit, 1, "add hall medium 2")
    !blocked_add.ok and Str.contains(blocked_add.message, "Calculator paused") and
        !blocked_example.ok and Str.contains(blocked_example.message, "Example paused") and
        !blocked_items.ok and !(Str.contains(view(m1), "bedroom: 10 boxes")) and
        Str.contains(view(m1), "Estimate hidden") and
        quit.challenge == no_challenge and quit.entries == example(init(0)).entries and
        back.ok and List.len(back.entries) == 12
}
expect {
    r1 = update(update(init(0), 1, "challenge"), 1, "answer 1")
    r2 = update(update(r1, 1, "next"), 1, "answer 1")
    r3 = update(update(r2, 1, "next"), 1, "answer 1")
    m = update(r3, 1, "add hall chair")
    m.ok and Str.contains(Str.join_with(lines(m), " "), "Total 0.20 m³") and
        Str.contains(view(r3), "Buttons: [next] [challenge] [example] [items] [help] [reset]")
}

# Button-only paths: every label in the Buttons row is a verbatim
# command, so a whole game can be played by clicking. The correct
# choice is present each round but not always first.
expect {
    m0 = update(init(0), 1, "challenge")
    r1 = update(m0, 1, "answer 62")
    m1 = update(r1, 1, "next")
    r2 = update(m1, 1, "answer 5")
    m2 = update(r2, 1, "next")
    r3 = update(m2, 1, "answer 1125")
    m3 = update(r3, 1, "next")
    r4 = update(m3, 1, "answer 540")
    m4 = update(r4, 1, "next")
    r5 = update(m4, 1, "answer 3")
    m5 = update(r5, 1, "next")
    r6 = update(m5, 1, "answer 370")
    Str.contains(view(m0), "[answer 62]") and Str.contains(view(m1), "[answer 5]") and
        Str.contains(view(m2), "[answer 1125]") and Str.contains(view(m3), "[answer 540]") and
        Str.contains(view(m4), "[answer 3]") and Str.contains(view(m5), "[answer 370]") and
        Str.contains(view(r1), "Buttons: [next] [challenge] [quit] [help]") and
        !(Str.contains(view(r1), "[hint]")) and
        r6.challenge.done and r6.challenge.wins == 6 and Str.contains(r6.message, "YOU WIN")
}
expect {
    m0 = update(init(0), 1, "challenge")
    r1 = update(m0, 1, "answer 56")
    m1 = update(r1, 1, "next")
    r2 = update(m1, 1, "answer 4")
    m2 = update(r2, 1, "next")
    r3 = update(m2, 1, "answer 1013")
    Str.contains(view(m0), "[answer 56]") and Str.contains(view(m1), "[answer 4]") and
        Str.contains(view(m2), "[answer 1013]") and
        r3.challenge.done and r3.challenge.lives == 0 and Str.contains(r3.message, "YOU LOSE")
}

# Case is ignored everywhere, and malformed challenge and calculator
# commands explain what to enter instead of falling back to help.
expect run(["ADD HALL Sofa", "UNITS FT"]).ok and run(["ADD HALL Sofa"]).entries == [{ room: "hall", item: "sofa", count: 1 }]
expect {
    m = update(init(0), 1, "Challenge")
    r = update(m, 1, "ANSWER 62")
    m.challenge.stage == 1 and r.ok and r.challenge.score == 100
}
expect Str.contains(run(["challenge now"]).message, "challenge on its own") and
    Str.contains(run(["answer"]).message, "answer <whole number>") and
    Str.contains(run(["answer 1 2"]).message, "answer <whole number>") and
    Str.contains(run(["hint please"]).message, "hint on its own") and
    Str.contains(run(["next round"]).message, "next on its own") and
    Str.contains(run(["items all"]).message, "items on its own") and
    Str.contains(run(["clear all"]).message, "clear on its own") and
    Str.contains(run(["example please"]).message, "example on its own")
expect {
    m = update(init(0), 1, "challenge")
    Str.contains(update(m, 1, "answer x").message, "not a whole number") and
        Str.contains(update(m, 1, "answer 1234567").message, "0 to 999999") and
        update(m, 1, "answer x").challenge == m.challenge
}

# A hint bought at score 0 is debt, repaid from the next winnings,
# so it is never free; wrong-answer penalties work the same way.
expect {
    m = update(init(0), 1, "challenge")
    h = update(m, 1, "hint")
    r = update(h, 1, "answer 62")
    h.challenge.score == 0 and h.challenge.owed == 30 and
        Str.contains(h.message, "Debt 30 pts") and
        r.challenge.score == 70 and r.challenge.owed == 0 and restore(snapshot(r)) == r
}
expect {
    m = update(init(0), 1, "challenge")
    r = update(m, 1, "answer 1")
    r.challenge.score == 0 and r.challenge.owed == 50 and restore(snapshot(r)) == r
}

# The seed picks the variant: seed 1 opens with tape rolls for
# 37 + 6 = 43 boxes (6 rolls), seed 7 with 11 m³ of headroom
# (1375 hundredths), and restarting advances the variant instead of
# replaying the same rounds.
expect {
    m = update(init(1), 1, "challenge")
    r = update(m, 1, "answer 6")
    m.challenge.variant == 1 and Str.contains(m.message, "43 boxes") and r.ok
}
expect {
    m = update(init(7), 1, "challenge")
    m.challenge.variant == 2 and Str.contains(m.message, "11 m³") and update(m, 1, "answer 1375").ok
}
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(update(m1, 1, "quit"), 1, "challenge")
    m1.challenge.variant == 0 and m2.challenge.variant == 1 and
        Str.contains(m2.message, "43 boxes")
}

# Reset keeps the units and seed while clearing estimate and game;
# example keeps the units too.
expect {
    m = run(["units ft", "add hall sofa"])
    r = update(m, 1, "reset")
    r.units == "ft" and List.is_empty(r.entries) and r.challenge == no_challenge and
        Str.contains(r.message, "units kept (ft)")
}
expect {
    m = update(run(["units ft"]), 1, "example")
    m.units == "ft" and Str.contains(Str.join_with(lines(m), " "), "130.8 ft³")
}
expect {
    m = update(update(init(3), 1, "add hall sofa"), 1, "challenge")
    blocked = update(m, 1, "reset")
    r = update(update(m, 1, "quit"), 1, "reset")
    !blocked.ok and blocked.entries == m.entries and blocked.challenge == m.challenge and
        r.challenge == no_challenge and r.seed == m.seed and List.is_empty(r.entries)
}

# Forged challenge snapshots are rejected: impossible scores, wins,
# lives, done/answered combinations, debt beside a score, unknown
# variants, non-canonical numbers and malformed envelopes. A genuine
# first-pass eleven-word mle2 line still restores as variant 0.
expect restore("mle2\nch 1 9999 0 0 3 1 0 0 0 1 0 0 0\nmsg\tx\n") == init(0)
expect restore("mle2\nch 1 0 0 1 3 1 0 0 0 1 0 0 0\nmsg\tx\n") == init(0)
expect restore("mle2\nch 2 0 0 0 3 1 0 0 0 1 0 0 0\nmsg\tx\n") == init(0)
expect restore("mle2\nch 6 0 0 0 0 1 1 0 0 1 0 0 0\nmsg\tx\n") == init(0)
expect restore("mle2\nch 1 0 0 0 3 1 0 0 1 1 0 0 0\nmsg\tx\n") == init(0)
expect restore("mle2\nch 1 100 1 1 3 1 1 0 0 1 0 30 0\nmsg\tx\n") == init(0)
expect restore("mle2\nch 1 0 0 0 3 1 0 0 0 1 9 0 0\nmsg\tx\n") == init(0)
expect restore("mle2\nch 01 0 0 0 3 1 0 0 0 1 0 0 0\nmsg\tx\n") == init(0)
expect restore("mle2\nch 1 0 0 0 3 1 0 0 0 1 0 0 0\nnope\n") == init(0)
expect restore("mle2\nch 1 0 0 0 3 1 0 0 0 1 0 0 0\nmsg\tx\nextra") == init(0)
expect {
    m = restore("mle2\nch 1 0 0 0 3 1 0 0 0 1\nmsg\tx\n")
    m.challenge.stage == 1 and m.challenge.variant == 0 and m.challenge.owed == 0 and m.message == "x"
}
