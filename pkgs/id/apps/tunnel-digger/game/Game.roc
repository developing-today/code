import lib.RocJson

## Tunnel Digger: dig through soil, pump up the burrowers, drop apples.
##
## The field is 16 by 12 cells; row 0 is open ground and the rest is soil.
## Each level hides burrowers (two on level 1, three on level 2, four on
## level 3) in short tunnels, and four apples sit in the soil.
##
## Every action is one tick: a move (which digs), a pump, or a wait. Within
## a tick, in order:
##
## 1. The digger acts. A move turns to face that way and steps unless an
##    apple or an inflated burrower is in the way. A pump reaches up to three
##    open cells ahead and inflates the first burrower it meets; the fourth
##    pump pops it (200 points, plus 50 per three rows of depth).
## 2. Walking into a burrower that is not inflated loses a life.
## 3. Apples, bottom row first and then left to right: an apple with an open
##    cell below it (and the digger not standing there) wobbles for two ticks,
##    then falls one cell per tick, crushing burrowers and the digger. When it
##    lands it breaks; crushing burrowers with one apple scores 500, 1000,
##    2000, 4000 or 8000 for one to five of them.
## 4. On even ticks each burrower that is not inflated steps one cell closer
##    to the digger through open cells, if it can (up, left, down, right
##    breaks ties). Meeting the digger loses a life.
## 5. Every third tick, burrowers that were not pumped this tick deflate by one.
##
## Losing a life sends the digger and the burrowers back to their starts.
## Clearing every burrower moves on to the next level; clearing level 3 wins.

Enemy : { id : U64, x : U64, y : U64, home_x : U64, home_y : U64, inflate : U64 }

Apple : { id : U64, x : U64, y : U64, state : U64, wob : U64, fell : U64, crushed : U64 }

Model : {
    seed : U64,
    level : U64,
    tick : U64,
    soil : List(Bool),
    enemies : List(Enemy),
    apples : List(Apple),
    px : U64,
    py : U64,
    face : U64,
    lives : U64,
    score : U64,
    phase : Str,
    log : List(U64),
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
        restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        ok = number_field(doc, "version") == 1 and has_numeric_field(doc, "seed") and number_field(doc, "seed") < 1000000
        replayed = if ok { replay(number_field(doc, "seed"), string_field(doc, "actions")) } else { Err(Bad) }
        match replayed {
            Ok(m) => if m.tick == number_field(doc, "tick") and m.score == number_field(doc, "score") { m } else { init(0) }
            Err(_) => init(0)
        }
    }
    Err(_) => init(0)
}

## Plays a string of action digits from a fresh game; Err if a character is
## not an action or the game ended before the actions ran out.
replay : U64, Str -> Try(Model, [Bad])
replay = |seed, digits| List.fold(Str.to_utf8(digits), Ok(init(seed)), |acc, b| {
    match acc {
        Ok(m) => if m.phase == "play" and b >= 48 and b <= 53 { Ok(act(m, b.to_u64() - 48)) } else { Err(Bad) }
        Err(e) => Err(e)
    }
})

## ---- helpers -------------------------------------------------------------------

range : U64, U64 -> List(U64)
range = |a, b| if b <= a { [] } else { List.map_with_index(List.repeat(0, b - a), |_z, i| a + i) }

set_bool : List(Bool), U64, Bool -> List(Bool)
set_bool = |list, i, v| match List.set(list, i, v) {
    Ok(next) => next
    Err(_) => list
}

set_at : List(U64), U64, U64 -> List(U64)
set_at = |list, i, v| match List.set(list, i, v) {
    Ok(next) => next
    Err(_) => list
}

set_str : List(Str), U64, Str -> List(Str)
set_str = |list, i, v| match List.set(list, i, v) {
    Ok(next) => next
    Err(_) => list
}

lower : Str -> Str
lower = |s| match Str.from_utf8(List.map(Str.to_utf8(s), |b| if b >= 65 and b <= 90 { b + 32 } else { b })) {
    Ok(t) => t
    Err(_) => ""
}

encode = |json| match RocJson.encode(json) { Ok(text) => text Err(_) => "{}" }
field = |json, key| match RocJson.get(json, key) { Ok(value) => value Err(_) => RocJson.Null }
string_value = |json| match RocJson.as_string(json) { Ok(value) => value Err(_) => "" }
string_field = |json, key| string_value(field(json, key))
has_numeric_field = |json, key| match RocJson.as_number(field(json, key)) {
    Ok(text) => match U64.from_str(text) { Ok(_) => Bool.True Err(_) => Bool.False }
    Err(_) => Bool.False
}
number_value = |json| match RocJson.as_number(json) { Ok(text) => match U64.from_str(text) { Ok(n) => n Err(_) => 0 } Err(_) => 0 }
number_field = |json, key| number_value(field(json, key))

## ---- deterministic test oracle -------------------------------------------------

run : U64, Str -> Model
run = |seed, digits| match replay(seed, digits) {
    Ok(m) => m
    Err(_) => init(999999)
}

play : Model, List(Str) -> Model
play = |model, moves| List.fold(moves, model, |m, move| update(m, 0, move))

click : Str, U64, U64 -> Str
click = |button, x, y| "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"${button}\",\"is_click\":true,\"x\":${x.to_str()},\"y\":${y.to_str()}}"

winning_runs : List({ seed : U64, actions : Str, score : U64, lives : U64 })
winning_runs = [
    { seed: 3, actions: "111111122222222111111122444422233333333444422222222234444001001114444121111222244442222444422224444014444000014444", score: 2500, lives: 1 },
    { seed: 6, actions: "12222222244440003344442222444422232234444001114444111111122222222111111122444422234444223333444400003334444", score: 2550, lives: 2 },
    { seed: 7, actions: "2222222444422222244442222234444222444401111144441122222111224444222222444401144440000333334444", score: 2650, lives: 1 },
]

## Seed 0's first level, as the reference model lays it out.
expect rows_text(init(0)) == [
    "        @       ",
    "################",
    "####a###########",
    "#a############a#",
    "################",
    "####  e ########",
    "################",
    "################",
    "########a#######",
    "# e  ###########",
    "################",
    "################",
]

## Every level of the first 20 seeds has its burrowers on open cells and four
## apples resting on soil with soil above and below.
expect List.all(range(0, 20), |seed| List.all(range(1, 4), |level| {
    lay = level_layout(seed, level)
    solid = |x, y| List.get(lay.soil, y * width + x) ?? Bool.False
    List.len(lay.enemies) == level + 1 and List.len(lay.apples) == 4 and List.all(lay.enemies, |e| !(solid(e.x, e.y))) and List.all(lay.apples, |a| solid(a.x, a.y) and solid(a.x, a.y - 1) and solid(a.x, a.y + 1))
}))

## Digging down then pumping inflates the burrower below; the fourth pump
## pops it for 250 points (row 5).
expect {
    m = run(0, "22112244")
    List.map(m.enemies, |e| e.inflate) == [0, 2] and m.score == 0
}
expect {
    m = run(0, "2211224444")
    List.len(m.enemies) == 1 and m.score == 250 and m.lives == 3 and m.tick == 10
}

## An inflated burrower stays put and deflates by one every third tick.
expect {
    m = run(0, "221122455")
    List.map(m.enemies, |e| e.inflate) == [0, 0] and List.map(m.enemies, |e| e.y) == [9, 5]
}

## Digging under an apple and stepping aside drops it on the burrower.
expect {
    m = run(0, "11122212551104")
    m.score == 500 and m.lives == 3 and List.len(m.enemies) == 1 and List.len(m.apples) == 3 and m.px == 2 and m.py == 3
}

## The digger cannot walk into an apple.
expect {
    m = run(0, "11122210")
    m.px == 4 and m.py == 3 and m.face == up
}

## Waiting in the burrower's path costs a life and resets the field.
expect {
    m = run(0, "1112221233555555")
    m.lives == 2 and m.px == start_x and m.py == 0 and m.tick == 16 and List.map(m.enemies, |e| e.x) == [2, 6]
}

## The reference bot's runs clear all three levels.
expect List.all(winning_runs, |w| {
    m = run(w.seed, w.actions)
    m.phase == "won" and m.score == w.score and m.lives == w.lives and m.level == 3 and Str.contains(records(m), "\"outcome\":\"won\"")
})

## A snapshot mid-run restores to the same game, and both go on identically.
expect {
    m = run(6, "22112244441")
    back = restore(snapshot(m))
    back == m and records(act(back, down)) == records(act(m, down))
}

## A snapshot whose score or actions were changed restores a fresh game.
expect {
    m = run(0, "2211224444")
    good = snapshot(m)
    forged = Str.join_with(Str.split_on(good, "\"score\":250"), "\"score\":900")
    bad_action = Str.join_with(Str.split_on(good, "2211224444"), "2211224449")
    restore(good) == m and restore(forged) == init(0) and restore(bad_action) == init(0)
}

## Text commands, host ticks and clicks are actions; the digger ignores
## clicks off the field and input once the game is over.
expect {
    typed = play(init(0), ["s", "down", "a", "LEFT", "pump", "."])
    typed.log == [2, 2, 1, 1, 4, 5] and typed.px == 6 and typed.py == 2
}
expect {
    m = play(init(0), [click("primary", 8, 5), click("primary", 2, 2), click("secondary", 0, 0), "{\"v\":1,\"cap\":\"time.tick\"}", click("primary", 30, 2)])
    m.log == [2, 1, 4, 5] and m.px == 7 and m.py == 1
}
expect {
    over = run(0, "1112221233555555")
    dead = { ..over, lives: 1 }
    gone = die(dead)
    gone.phase == "over" and update(gone, 0, "s") == gone and Str.contains(wants(gone), "[]") and Str.contains(wants(init(0)), "time.tick")
}
expect play(init(0), ["new 5"]) == init(5) and play(run(5, "22"), ["restart"]) == init(5) and play(init(0), ["dance", "new x", "new 2000000"]) == init(0)
