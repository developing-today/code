import lib.RocJson
import axiom.WordRules
import axiom.Arena
import axiom.Motion
import axiom.WordBoard
import replay.Overlay
import json.JsonText
import primitives.Cohort

## Axiom Blocks: pure Baba Is You-style rule-mutation puzzle wrapping
## `id-axiom-rules` and `id-replay-overlay`. Players move controlled objects
## with WASD/arrows and shift word tiles on the synchronized rule grid to form
## or break positive `NOUN IS PROPERTY` axioms across 8 escalating rooms.

UndoFrame : {
    objects : List(Arena.Object),
    tiles : List(WordRules.Token),
    rules : List(WordRules.Occurrence),
    moves : U64,
    total_moves : U64,
    cleared_rooms : List(U64),
    par_rooms : List(U64),
    phase : Str,
    notice : Str,
    rule_breaks : U64,
    attempt_frames : List(Overlay.Frame),
}

RoomDef : {
    number : U64,
    name : Str,
    par : U64,
    hint : Str,
    bounds : WordRules.Bounds,
    objects : List(Arena.Object),
    tiles : List(WordRules.Token),
}

Model : {
    seed : U64,
    room : U64,
    bounds : WordRules.Bounds,
    objects : List(Arena.Object),
    tiles : List(WordRules.Token),
    rules : List(WordRules.Occurrence),
    moves : U64,
    total_moves : U64,
    cleared_rooms : List(U64),
    par_rooms : List(U64),
    phase : Str,
    notice : Str,
    inspect : Str,
    undo_stack : List(UndoFrame),
    timeline : Overlay.Timeline,
    attempt_num : U64,
    attempt_frames : List(Overlay.Frame),
    rule_breaks : U64,
    history : Str,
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

    stdio_program : {
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }
    stdio_program = {
        init: init,
        update: |m, line|
            if trim_lower(line) == "records" {
                next_inspect = if m.inspect == "records" { "" } else { "records" }
                { ..m, inspect: next_inspect }
            } else {
                update(m, 1, line)
            },
        view: view,
    }
}

## ---- constants & token shortcuts --------------------------------------------

total_rooms : U64
total_rooms = 8

max_undo : U64
max_undo = 64

max_replay_attempts : U64
max_replay_attempts = 32

grid_bounds : WordRules.Bounds
grid_bounds = { columns: 7, rows: 5 }

cell_of : U64, U64 -> U64
cell_of = |x, y| y * grid_bounds.columns + x

obj : WordRules.Noun, U64, U64 -> Arena.Object
obj = |noun, x, y| { noun, cell: cell_of(x, y) }

t_blank : WordRules.Token
t_blank = WordRules.Token.Blank

t_is : WordRules.Token
t_is = WordRules.Token.Is

t_hero : WordRules.Token
t_hero = WordRules.Token.Subject(WordRules.Noun.Avatar)

t_rock : WordRules.Token
t_rock = WordRules.Token.Subject(WordRules.Noun.Crate)

t_flag : WordRules.Token
t_flag = WordRules.Token.Subject(WordRules.Noun.Gate)

t_wall : WordRules.Token
t_wall = WordRules.Token.Subject(WordRules.Noun.Wall)

t_you : WordRules.Token
t_you = WordRules.Token.Trait(WordRules.Property.Controlled)

t_push : WordRules.Token
t_push = WordRules.Token.Trait(WordRules.Property.Pushable)

t_stop : WordRules.Token
t_stop = WordRules.Token.Trait(WordRules.Property.Solid)

t_win : WordRules.Token
t_win = WordRules.Token.Trait(WordRules.Property.Goal)

## ---- display helpers --------------------------------------------------------

noun_name : WordRules.Noun -> Str
noun_name = |noun| match noun {
    WordRules.Noun.Avatar => "HERO"
    WordRules.Noun.Crate => "ROCK"
    WordRules.Noun.Gate => "FLAG"
    WordRules.Noun.Wall => "WALL"
}

noun_lower : WordRules.Noun -> Str
noun_lower = |noun| match noun {
    WordRules.Noun.Avatar => "hero"
    WordRules.Noun.Crate => "rock"
    WordRules.Noun.Gate => "flag"
    WordRules.Noun.Wall => "wall"
}

noun_glyph : WordRules.Noun -> Str
noun_glyph = |noun| match noun {
    WordRules.Noun.Avatar => "@"
    WordRules.Noun.Crate => "O"
    WordRules.Noun.Gate => "F"
    WordRules.Noun.Wall => "#"
}

prop_name : WordRules.Property -> Str
prop_name = |prop| match prop {
    WordRules.Property.Controlled => "YOU"
    WordRules.Property.Pushable => "PUSH"
    WordRules.Property.Solid => "STOP"
    WordRules.Property.Goal => "WIN"
}

prop_lower : WordRules.Property -> Str
prop_lower = |prop| match prop {
    WordRules.Property.Controlled => "you"
    WordRules.Property.Pushable => "push"
    WordRules.Property.Solid => "stop"
    WordRules.Property.Goal => "win"
}

axis_name : WordRules.Axis -> Str
axis_name = |axis| match axis {
    WordRules.Axis.Across => "across"
    WordRules.Axis.Down => "down"
}

token_cell_text : WordRules.Token -> Str
token_cell_text = |token| match token {
    WordRules.Token.Blank => ".   "
    WordRules.Token.Is => "IS  "
    WordRules.Token.Subject(WordRules.Noun.Avatar) => "HERO"
    WordRules.Token.Subject(WordRules.Noun.Crate) => "ROCK"
    WordRules.Token.Subject(WordRules.Noun.Gate) => "FLAG"
    WordRules.Token.Subject(WordRules.Noun.Wall) => "WALL"
    WordRules.Token.Trait(WordRules.Property.Controlled) => "YOU "
    WordRules.Token.Trait(WordRules.Property.Pushable) => "PUSH"
    WordRules.Token.Trait(WordRules.Property.Solid) => "STOP"
    WordRules.Token.Trait(WordRules.Property.Goal) => "WIN "
}

token_short_name : WordRules.Token -> Str
token_short_name = |token| match token {
    WordRules.Token.Blank => "."
    WordRules.Token.Is => "IS"
    WordRules.Token.Subject(noun) => noun_name(noun)
    WordRules.Token.Trait(prop) => prop_name(prop)
}

same_noun : WordRules.Noun, WordRules.Noun -> Bool
same_noun = |a, b| match (a, b) {
    (WordRules.Noun.Avatar, WordRules.Noun.Avatar) => Bool.True
    (WordRules.Noun.Crate, WordRules.Noun.Crate) => Bool.True
    (WordRules.Noun.Gate, WordRules.Noun.Gate) => Bool.True
    (WordRules.Noun.Wall, WordRules.Noun.Wall) => Bool.True
    _ => Bool.False
}

same_prop : WordRules.Property, WordRules.Property -> Bool
same_prop = |a, b| match (a, b) {
    (WordRules.Property.Controlled, WordRules.Property.Controlled) => Bool.True
    (WordRules.Property.Pushable, WordRules.Property.Pushable) => Bool.True
    (WordRules.Property.Solid, WordRules.Property.Solid) => Bool.True
    (WordRules.Property.Goal, WordRules.Property.Goal) => Bool.True
    _ => Bool.False
}

rule_text : WordRules.Occurrence -> Str
rule_text = |r| "${noun_name(r.noun)} IS ${prop_name(r.property)}"

unique_rule_texts : List(WordRules.Occurrence) -> List(Str)
unique_rule_texts = |rules|
    List.fold(rules, [], |acc, r| {
        label = rule_text(r)
        if List.contains(acc, label) { acc } else { List.append(acc, label) }
    })

you_glyphs_text : List(WordRules.Occurrence) -> Str
you_glyphs_text = |rules| {
    nouns = [
        WordRules.Noun.Avatar,
        WordRules.Noun.Crate,
        WordRules.Noun.Gate,
        WordRules.Noun.Wall,
    ]
    glyphs = List.fold(nouns, [], |acc, n|
        if Arena.enabled(rules, n, WordRules.Property.Controlled) {
            List.append(acc, noun_glyph(n))
        } else {
            acc
        }
    )
    if List.is_empty(glyphs) { "NONE" } else { Str.join_with(glyphs, ",") }
}

## ---- 8 handcrafted escalating puzzle rooms (7x5) ----------------------------

room_def : U64 -> RoomDef
room_def = |num| match num {
    1 => {
        number: 1,
        name: "First Axiom",
        par: 5,
        hint: "Shift WIN left at (3,4) to form FLAG IS WIN, then push O past F.",
        bounds: grid_bounds,
        objects: [
            obj(WordRules.Noun.Avatar, 1, 2),
            obj(WordRules.Noun.Crate, 3, 2),
            obj(WordRules.Noun.Gate, 5, 2),
            obj(WordRules.Noun.Wall, 3, 0),
            obj(WordRules.Noun.Wall, 3, 1),
            obj(WordRules.Noun.Wall, 3, 3),
            obj(WordRules.Noun.Wall, 3, 4),
        ],
        tiles: [
            t_hero, t_is, t_you, t_blank, t_blank, t_blank, t_blank,
            t_rock, t_is, t_push, t_blank, t_blank, t_blank, t_blank,
            t_wall, t_is, t_stop, t_blank, t_blank, t_blank, t_blank,
            t_blank, t_blank, t_blank, t_blank, t_blank, t_blank, t_blank,
            t_flag, t_is, t_blank, t_win, t_blank, t_blank, t_blank,
        ],
    }
    2 => {
        number: 2,
        name: "Open Sesame",
        par: 5,
        hint: "Break WALL IS STOP (shift 2 2 down) to walk straight through #.",
        bounds: grid_bounds,
        objects: [
            obj(WordRules.Noun.Avatar, 1, 2),
            obj(WordRules.Noun.Gate, 5, 2),
            obj(WordRules.Noun.Wall, 3, 0),
            obj(WordRules.Noun.Wall, 3, 1),
            obj(WordRules.Noun.Wall, 3, 2),
            obj(WordRules.Noun.Wall, 3, 3),
            obj(WordRules.Noun.Wall, 3, 4),
        ],
        tiles: [
            t_hero, t_is, t_you, t_blank, t_blank, t_blank, t_blank,
            t_flag, t_is, t_win, t_blank, t_blank, t_blank, t_blank,
            t_wall, t_is, t_stop, t_blank, t_blank, t_blank, t_blank,
            t_blank, t_blank, t_blank, t_blank, t_blank, t_blank, t_blank,
            t_blank, t_blank, t_blank, t_blank, t_blank, t_blank, t_blank,
        ],
    }
    3 => {
        number: 3,
        name: "Golden Swap",
        par: 4,
        hint: "FLAG is boxed in. Swap ROCK into IS WIN instead of breaking WALL.",
        bounds: grid_bounds,
        objects: [
            obj(WordRules.Noun.Avatar, 1, 2),
            obj(WordRules.Noun.Crate, 3, 2),
            obj(WordRules.Noun.Gate, 6, 0),
            obj(WordRules.Noun.Wall, 5, 0),
            obj(WordRules.Noun.Wall, 5, 1),
            obj(WordRules.Noun.Wall, 6, 1),
        ],
        tiles: [
            t_rock, t_blank, t_blank, t_blank, t_blank, t_blank, t_blank,
            t_flag, t_is, t_win, t_blank, t_blank, t_blank, t_blank,
            t_blank, t_blank, t_blank, t_blank, t_blank, t_blank, t_blank,
            t_hero, t_is, t_you, t_blank, t_blank, t_blank, t_blank,
            t_wall, t_is, t_stop, t_blank, t_blank, t_blank, t_blank,
        ],
    }
    4 => {
        number: 4,
        name: "Become the Rock",
        par: 4,
        hint: "HERO is trapped. Shift HERO up and ROCK up to make ROCK IS YOU.",
        bounds: grid_bounds,
        objects: [
            obj(WordRules.Noun.Avatar, 1, 2),
            obj(WordRules.Noun.Wall, 0, 1),
            obj(WordRules.Noun.Wall, 1, 1),
            obj(WordRules.Noun.Wall, 2, 1),
            obj(WordRules.Noun.Wall, 0, 2),
            obj(WordRules.Noun.Wall, 2, 2),
            obj(WordRules.Noun.Wall, 0, 3),
            obj(WordRules.Noun.Wall, 1, 3),
            obj(WordRules.Noun.Wall, 2, 3),
            obj(WordRules.Noun.Crate, 4, 2),
            obj(WordRules.Noun.Gate, 6, 2),
        ],
        tiles: [
            t_blank, t_blank, t_blank, t_blank, t_blank, t_blank, t_blank,
            t_hero, t_is, t_you, t_blank, t_blank, t_blank, t_blank,
            t_rock, t_blank, t_blank, t_blank, t_blank, t_blank, t_blank,
            t_flag, t_is, t_win, t_blank, t_blank, t_blank, t_blank,
            t_wall, t_is, t_stop, t_blank, t_blank, t_blank, t_blank,
        ],
    }
    5 => {
        number: 5,
        name: "Mirror Self",
        par: 5,
        hint: "Form ROCK IS YOU (down) and ROCK IS WIN (across). Pin one O on #!",
        bounds: grid_bounds,
        objects: [
            obj(WordRules.Noun.Avatar, 0, 4),
            obj(WordRules.Noun.Crate, 1, 2),
            obj(WordRules.Noun.Crate, 4, 2),
            obj(WordRules.Noun.Wall, 5, 2),
            obj(WordRules.Noun.Wall, 0, 3),
            obj(WordRules.Noun.Wall, 1, 3),
            obj(WordRules.Noun.Wall, 1, 4),
        ],
        tiles: [
            t_rock, t_is, t_blank, t_win, t_blank, t_blank, t_blank,
            t_blank, t_is, t_blank, t_blank, t_blank, t_blank, t_blank,
            t_you, t_blank, t_blank, t_blank, t_blank, t_blank, t_blank,
            t_blank, t_blank, t_blank, t_blank, t_blank, t_blank, t_blank,
            t_wall, t_is, t_stop, t_blank, t_blank, t_blank, t_blank,
        ],
    }
    6 => {
        number: 6,
        name: "Living Wall",
        par: 6,
        hint: "Form WALL IS YOU and break ROCK IS STOP to march # onto F.",
        bounds: grid_bounds,
        objects: [
            obj(WordRules.Noun.Avatar, 0, 0),
            obj(WordRules.Noun.Wall, 1, 2),
            obj(WordRules.Noun.Gate, 5, 2),
            obj(WordRules.Noun.Crate, 3, 0),
            obj(WordRules.Noun.Crate, 3, 1),
            obj(WordRules.Noun.Crate, 3, 2),
            obj(WordRules.Noun.Crate, 3, 3),
            obj(WordRules.Noun.Crate, 3, 4),
        ],
        tiles: [
            t_wall, t_is, t_blank, t_you, t_blank, t_blank, t_blank,
            t_flag, t_is, t_win, t_blank, t_blank, t_blank, t_blank,
            t_rock, t_is, t_stop, t_blank, t_blank, t_blank, t_blank,
            t_blank, t_blank, t_blank, t_blank, t_blank, t_blank, t_blank,
            t_hero, t_blank, t_blank, t_blank, t_blank, t_blank, t_blank,
        ],
    }
    7 => {
        number: 7,
        name: "Chain Reaction",
        par: 6,
        hint: "Form FLAG IS WIN, break WALL IS STOP, then push the 2-O chain east.",
        bounds: grid_bounds,
        objects: [
            obj(WordRules.Noun.Avatar, 0, 2),
            obj(WordRules.Noun.Crate, 1, 2),
            obj(WordRules.Noun.Crate, 2, 2),
            obj(WordRules.Noun.Wall, 3, 2),
            obj(WordRules.Noun.Wall, 1, 1),
            obj(WordRules.Noun.Wall, 2, 1),
            obj(WordRules.Noun.Wall, 3, 1),
            obj(WordRules.Noun.Wall, 4, 1),
            obj(WordRules.Noun.Wall, 5, 1),
            obj(WordRules.Noun.Wall, 1, 3),
            obj(WordRules.Noun.Wall, 2, 3),
            obj(WordRules.Noun.Wall, 3, 3),
            obj(WordRules.Noun.Wall, 4, 3),
            obj(WordRules.Noun.Wall, 5, 3),
            obj(WordRules.Noun.Gate, 4, 2),
        ],
        tiles: [
            t_hero, t_is, t_you, t_blank, t_blank, t_blank, t_blank,
            t_rock, t_is, t_push, t_blank, t_blank, t_blank, t_blank,
            t_wall, t_is, t_stop, t_blank, t_blank, t_blank, t_blank,
            t_blank, t_blank, t_blank, t_blank, t_blank, t_blank, t_blank,
            t_flag, t_is, t_blank, t_win, t_blank, t_blank, t_blank,
        ],
    }
    _ => {
        number: 8,
        name: "Grand Axiom",
        par: 7,
        hint: "Make FLAG IS YOU, ROCK IS WIN, break WALL IS STOP, and reach O.",
        bounds: grid_bounds,
        objects: [
            obj(WordRules.Noun.Avatar, 0, 0),
            obj(WordRules.Noun.Gate, 1, 2),
            obj(WordRules.Noun.Crate, 4, 2),
            obj(WordRules.Noun.Wall, 3, 0),
            obj(WordRules.Noun.Wall, 3, 1),
            obj(WordRules.Noun.Wall, 3, 2),
            obj(WordRules.Noun.Wall, 3, 3),
            obj(WordRules.Noun.Wall, 3, 4),
        ],
        tiles: [
            t_blank, t_blank, t_blank, t_blank, t_blank, t_blank, t_blank,
            t_hero, t_is, t_you, t_blank, t_blank, t_blank, t_blank,
            t_flag, t_blank, t_blank, t_blank, t_blank, t_blank, t_blank,
            t_rock, t_is, t_blank, t_win, t_blank, t_blank, t_blank,
            t_wall, t_is, t_stop, t_blank, t_blank, t_blank, t_blank,
        ],
    }
}

scan_safe : WordRules.Bounds, List(WordRules.Token) -> List(WordRules.Occurrence)
scan_safe = |bounds, tiles| match WordRules.scan(bounds, tiles) {
    Ok(rules) => rules
    Err(_) => []
}

primary_actor_xy : WordRules.Bounds, List(WordRules.Occurrence), List(Arena.Object) -> { x : I64, y : I64 }
primary_actor_xy = |bounds, rules, objects| {
    controlled = List.keep_if(objects, |o| Arena.enabled(rules, o.noun, WordRules.Property.Controlled))
    chosen = match List.first(controlled) {
        Ok(o) => Ok(o)
        Err(_) => List.first(objects)
    }
    match chosen {
        Ok(o) => {
            x = U64.to_i64_wrap(o.cell % bounds.columns)
            y = U64.to_i64_wrap(o.cell / bounds.columns)
            { x, y }
        }
        Err(_) => { x: 0, y: 0 }
    }
}

initial_frame : WordRules.Bounds, List(WordRules.Occurrence), List(Arena.Object) -> List(Overlay.Frame)
initial_frame = |bounds, rules, objects| {
    pos = primary_actor_xy(bounds, rules, objects)
    [{ tick: 0, x: pos.x, y: pos.y, state: "start" }]
}

load_room_state : Model, U64, Str -> Model
load_room_state = |m, room_num, notice_override| {
    clamped = if room_num < 1 { 1 } else if room_num > total_rooms { total_rooms } else { room_num }
    def = room_def(clamped)
    rules = scan_safe(def.bounds, def.tiles)
    notice = if notice_override == "" { "Room ${clamped.to_str()}: ${def.name}. Hint costs 10 pts." } else { notice_override }
    {
        ..m,
        room: clamped,
        bounds: def.bounds,
        objects: def.objects,
        tiles: def.tiles,
        rules,
        moves: 0,
        phase: "playing",
        notice,
        inspect: "",
        undo_stack: [],
        attempt_num: m.attempt_num + 1,
        attempt_frames: initial_frame(def.bounds, rules, def.objects),
        rule_breaks: 0,
    }
}

init : U64 -> Model
init = |seed| {
    id = seed % 1000000
    def = room_def(1)
    rules = scan_safe(def.bounds, def.tiles)
    {
        seed: id,
        room: 1,
        bounds: def.bounds,
        objects: def.objects,
        tiles: def.tiles,
        rules,
        moves: 0,
        total_moves: 0,
        cleared_rooms: [],
        par_rooms: [],
        phase: "playing",
        notice: "Room 1: ${def.name}. Hint costs 10 pts.",
        inspect: "",
        undo_stack: [],
        timeline: Overlay.empty_with_cap(max_replay_attempts),
        attempt_num: 1,
        attempt_frames: initial_frame(def.bounds, rules, def.objects),
        rule_breaks: 0,
        history: "",
        difficulty: "normal",
    }
}

## ---- history & undo helpers -------------------------------------------------

append_history : Str, Str -> Str
append_history = |hist, token|
    if hist == "" { token } else { "${hist};${token}" }

push_undo : Model -> List(UndoFrame)
push_undo = |m| {
    frame : UndoFrame
    frame = {
        objects: m.objects,
        tiles: m.tiles,
        rules: m.rules,
        moves: m.moves,
        total_moves: m.total_moves,
        cleared_rooms: m.cleared_rooms,
        par_rooms: m.par_rooms,
        phase: m.phase,
        notice: m.notice,
        rule_breaks: m.rule_breaks,
        attempt_frames: m.attempt_frames,
    }
    appended = List.append(m.undo_stack, frame)
    len = List.len(appended)
    if len > max_undo {
        List.sublist(appended, { start: len - max_undo, len: max_undo })
    } else {
        appended
    }
}

record_failed_attempt : Model, Str -> Overlay.Timeline
record_failed_attempt = |m, cause|
    if m.moves == 0 or m.phase != "playing" {
        m.timeline
    } else {
        pos = primary_actor_xy(m.bounds, m.rules, m.objects)
        actual_cause = if cause == "retry" and m.rule_breaks > 0 { "rule_break_retry" } else { cause }
        attempt : Overlay.Attempt
        attempt = {
            attempt_id: "r${m.room.to_str()}-a${m.attempt_num.to_str()}",
            player_id: "p1",
            label: "Room ${m.room.to_str()} ${actual_cause} (${m.moves.to_str()}m)",
            seed: m.seed,
            frames: m.attempt_frames,
            outcome: Failed({
                tick: m.moves,
                x: pos.x,
                y: pos.y,
                cause: actual_cause,
            }),
        }
        Overlay.add_attempt(m.timeline, attempt)
    }

record_cleared_attempt : Model, List(Overlay.Frame), U64 -> Overlay.Timeline
record_cleared_attempt = |m, frames, moves| {
    def = room_def(m.room)
    par_tag = if moves <= def.par { " PAR" } else { "" }
    attempt : Overlay.Attempt
    attempt = {
        attempt_id: "r${m.room.to_str()}-a${m.attempt_num.to_str()}",
        player_id: "p1",
        label: "Room ${m.room.to_str()} clear (${moves.to_str()}m${par_tag})",
        seed: m.seed,
        frames,
        outcome: Cleared,
    }
    Overlay.add_attempt(m.timeline, attempt)
}

## ---- command parsing --------------------------------------------------------

ascii_lower_byte : U8 -> U8
ascii_lower_byte = |b| if b >= 65 and b <= 90 { b + 32 } else { b }

to_lower : Str -> Str
to_lower = |text| {
    lowered = List.map(Str.to_utf8(text), ascii_lower_byte)
    match Str.from_utf8(lowered) {
        Ok(s) => s
        Err(_) => text
    }
}

trim_lower : Str -> Str
trim_lower = |text| to_lower(Str.trim(text))

split_words : Str -> List(Str)
split_words = |text|
    List.keep_if(Str.split_on(Str.trim(text), " "), |part| part != "")

parse_move_dir : Str -> Try(Motion.Direction, {})
parse_move_dir = |cmd| match cmd {
    "w" | "up" | "north" | "n" | "^" => Ok(Motion.Direction.North)
    "s" | "down" | "south" | "v" => Ok(Motion.Direction.South)
    "a" | "left" | "west" | "<" => Ok(Motion.Direction.West)
    "d" | "right" | "east" | "e" | ">" => Ok(Motion.Direction.East)
    _ => Err({})
}

move_dir_code : Motion.Direction -> Str
move_dir_code = |dir| match dir {
    Motion.Direction.North => "w"
    Motion.Direction.South => "s"
    Motion.Direction.West => "a"
    Motion.Direction.East => "d"
}

move_dir_name : Motion.Direction -> Str
move_dir_name = |dir| match dir {
    Motion.Direction.North => "north"
    Motion.Direction.South => "south"
    Motion.Direction.West => "west"
    Motion.Direction.East => "east"
}

parse_shift_dir : Str -> Try(Motion.Direction, {})
parse_shift_dir = |token| match token {
    "n" | "north" | "up" => Ok(Motion.Direction.North)
    "s" | "south" | "down" => Ok(Motion.Direction.South)
    "w" | "west" | "left" => Ok(Motion.Direction.West)
    "e" | "east" | "right" => Ok(Motion.Direction.East)
    _ => Err({})
}

shift_dir_code : Motion.Direction -> Str
shift_dir_code = |dir| match dir {
    Motion.Direction.North => "n"
    Motion.Direction.South => "s"
    Motion.Direction.West => "w"
    Motion.Direction.East => "e"
}

strict_u64 : Str -> Try(U64, {})
strict_u64 = |text| {
    bytes = Str.to_utf8(text)
    if List.is_empty(bytes) or !List.all(bytes, |b| b >= 48 and b <= 57) {
        Err({})
    } else {
        match U64.from_str(text) {
            Ok(n) => Ok(n)
            Err(_) => Err({})
        }
    }
}

## ---- core gameplay transitions ----------------------------------------------

actor_sort_key : WordRules.Bounds, List(Arena.Object), U64, Motion.Direction -> U64
actor_sort_key = |bounds, objects, idx, dir| {
    cell = match List.get(objects, idx) {
        Ok(o) => o.cell
        Err(_) => 0
    }
    x = cell % bounds.columns
    y = cell / bounds.columns
    match dir {
        Motion.Direction.North => y * bounds.columns + x
        Motion.Direction.South => (bounds.rows - 1 - y) * bounds.columns + x
        Motion.Direction.West => x * bounds.rows + y
        Motion.Direction.East => (bounds.columns - 1 - x) * bounds.rows + y
    }
}

insert_actor_sorted : WordRules.Bounds, List(Arena.Object), Motion.Direction, List(U64), U64 -> List(U64)
insert_actor_sorted = |bounds, objects, dir, sorted, idx| {
    key = actor_sort_key(bounds, objects, idx, dir)
    split = find_actor_split(bounds, objects, dir, sorted, key, 0)
    prefix = List.sublist(sorted, { start: 0, len: split })
    suffix = List.sublist(sorted, { start: split, len: List.len(sorted) - split })
    List.concat(List.append(prefix, idx), suffix)
}

find_actor_split : WordRules.Bounds, List(Arena.Object), Motion.Direction, List(U64), U64, U64 -> U64
find_actor_split = |bounds, objects, dir, sorted, key, pos| match List.get(sorted, pos) {
    Err(_) => pos
    Ok(curr) =>
        if actor_sort_key(bounds, objects, curr, dir) > key {
            pos
        } else {
            find_actor_split(bounds, objects, dir, sorted, key, pos + 1)
        }
}

objects_cells : List(Arena.Object) -> List(U64)
objects_cells = |objects| List.map(objects, |o| o.cell)

apply_win_check : Model, List(Arena.Object), List(WordRules.Token), List(WordRules.Occurrence), U64, U64, U64, List(Overlay.Frame), Str, Str -> Model
apply_win_check = |m, next_objects, next_tiles, next_rules, next_moves, next_total, next_breaks, next_frames, move_notice, hist_tok| {
    won = match Arena.won(next_rules, next_objects) {
        Ok(flag) => flag
        Err(_) => Bool.False
    }
    def = room_def(m.room)
    if won {
        cleared = if List.contains(m.cleared_rooms, m.room) { m.cleared_rooms } else { List.append(m.cleared_rooms, m.room) }
        par_hit = next_moves <= def.par
        pars = if par_hit and !List.contains(m.par_rooms, m.room) { List.append(m.par_rooms, m.room) } else { m.par_rooms }
        next_phase = if List.len(cleared) == total_rooms { "all_cleared" } else { "cleared" }
        pos = primary_actor_xy(m.bounds, next_rules, next_objects)
        win_frames = List.append(next_frames, { tick: next_moves, x: pos.x, y: pos.y, state: "win" })
        win_timeline = record_cleared_attempt(m, win_frames, next_moves)
        par_note = if par_hit { " (PAR ${def.par.to_str()}!)" } else { " (par ${def.par.to_str()})" }
        follow_note =
            if next_phase == "all_cleared" {
                "All ${total_rooms.to_str()} rooms cleared! Type 'reset' to replay or 'trace' to inspect."
            } else if m.room < total_rooms {
                "Type 'next' for Room ${(m.room + 1).to_str()}."
            } else {
                "Type 'room <1-8>' to finish remaining rooms."
            }
        {
            ..m,
            objects: next_objects,
            tiles: next_tiles,
            rules: next_rules,
            moves: next_moves,
            total_moves: next_total,
            cleared_rooms: cleared,
            par_rooms: pars,
            phase: next_phase,
            notice: "Cleared Room ${m.room.to_str()} in ${next_moves.to_str()} moves${par_note}. ${follow_note}",
            inspect: "",
            undo_stack: push_undo(m),
            timeline: win_timeline,
            attempt_frames: win_frames,
            rule_breaks: next_breaks,
            history: append_history(m.history, hist_tok),
        }
    } else {
        {
            ..m,
            objects: next_objects,
            tiles: next_tiles,
            rules: next_rules,
            moves: next_moves,
            total_moves: next_total,
            notice: move_notice,
            inspect: "",
            undo_stack: push_undo(m),
            attempt_frames: next_frames,
            rule_breaks: next_breaks,
            history: append_history(m.history, hist_tok),
        }
    }
}

step_direction : Model, Motion.Direction -> Model
step_direction = |m, dir| {
    if m.phase != "playing" {
        { ..m, inspect: "", notice: "Room already cleared. Type 'next', 'retry', or 'room <1-8>'." }
    } else {
        ids = List.map_with_index(m.objects, |_, i| i)
        controlled = List.keep_if(ids, |i| match List.get(m.objects, i) {
            Ok(o) => Arena.enabled(m.rules, o.noun, WordRules.Property.Controlled)
            Err(_) => Bool.False
        })
        if List.is_empty(controlled) {
            { ..m, inspect: "", notice: "No object has YOU! Shift a word to form NOUN IS YOU." }
        } else {
            ordered = List.fold(controlled, [], |acc, idx| insert_actor_sorted(m.bounds, m.objects, dir, acc, idx))
            next_objects = List.fold(ordered, m.objects, |curr, actor|
                match Motion.step(m.bounds, m.rules, curr, actor, dir) {
                    Ok(moved) => moved
                    Err(_) => curr
                }
            )
            if objects_cells(next_objects) == objects_cells(m.objects) {
                { ..m, inspect: "", notice: "Blocked!" }
            } else {
                next_moves = m.moves + 1
                next_total = m.total_moves + 1
                pos = primary_actor_xy(m.bounds, m.rules, next_objects)
                frame : Overlay.Frame
                frame = { tick: next_moves, x: pos.x, y: pos.y, state: "move_${move_dir_code(dir)}" }
                next_frames = List.append(m.attempt_frames, frame)
                notice = "Moved ${move_dir_name(dir)}."
                apply_win_check(m, next_objects, m.tiles, m.rules, next_moves, next_total, m.rule_breaks, next_frames, notice, move_dir_code(dir))
            }
        }
    }
}

shift_destination : WordRules.Bounds, U64, U64, Motion.Direction -> Try(U64, {})
shift_destination = |bounds, x, y, dir| {
    if x >= bounds.columns or y >= bounds.rows {
        Err({})
    } else {
        match dir {
            Motion.Direction.North => if y == 0 { Err({}) } else { Ok(cell_of(x, y - 1)) }
            Motion.Direction.South => if y + 1 >= bounds.rows { Err({}) } else { Ok(cell_of(x, y + 1)) }
            Motion.Direction.West => if x == 0 { Err({}) } else { Ok(cell_of(x - 1, y)) }
            Motion.Direction.East => if x + 1 >= bounds.columns { Err({}) } else { Ok(cell_of(x + 1, y)) }
        }
    }
}

diff_rules : List(WordRules.Occurrence), List(WordRules.Occurrence) -> List(Str)
diff_rules = |from_rules, against_rules|
    List.fold(unique_rule_texts(from_rules), [], |acc, label| {
        kept = List.any(against_rules, |r| rule_text(r) == label)
        if kept { acc } else { List.append(acc, label) }
    })

apply_shift : Model, U64, U64, Motion.Direction -> Model
apply_shift = |m, x, y, dir| {
    if m.phase != "playing" {
        { ..m, inspect: "", notice: "Room already cleared. Type 'next', 'retry', or 'room <1-8>'." }
    } else if x >= m.bounds.columns or y >= m.bounds.rows {
        { ..m, inspect: "", notice: "Shift source (${x.to_str()}, ${y.to_str()}) is outside the board." }
    } else {
        match shift_destination(m.bounds, x, y, dir) {
            Err(_) => { ..m, inspect: "", notice: "Cannot shift ${move_dir_name(dir)} past the board edge." }
            Ok(dst) => {
                src = cell_of(x, y)
                moved_word = match List.get(m.tiles, src) {
                    Ok(tok) => token_short_name(tok)
                    Err(_) => "?"
                }
                match WordBoard.shift(m.bounds, m.tiles, src, dst) {
                    Err(WordBoard.Failure.EmptySource) =>
                        { ..m, inspect: "", notice: "No word tile at (${x.to_str()}, ${y.to_str()})." }
                    Err(WordBoard.Failure.Occupied) =>
                        { ..m, inspect: "", notice: "Destination cell is occupied." }
                    Err(_) =>
                        { ..m, inspect: "", notice: "Shift refused." }
                    Ok(changed) => {
                        broken = diff_rules(m.rules, changed.rules)
                        formed = diff_rules(changed.rules, m.rules)
                        next_moves = m.moves + 1
                        next_total = m.total_moves + 1
                        next_breaks = m.rule_breaks + List.len(broken)
                        frame_state = match (List.first(broken), List.first(formed)) {
                            (Ok(b), _) => "rule_break:${b}"
                            (Err(_), Ok(f)) => "rule_form:${f}"
                            _ => "shift"
                        }
                        frame : Overlay.Frame
                        frame = {
                            tick: next_moves,
                            x: U64.to_i64_wrap(dst % m.bounds.columns),
                            y: U64.to_i64_wrap(dst / m.bounds.columns),
                            state: frame_state,
                        }
                        next_frames = List.append(m.attempt_frames, frame)
                        change_parts = List.concat(
                            if List.is_empty(broken) { [] } else { ["Broke: ${Str.join_with(broken, ", ")}."] },
                            if List.is_empty(formed) { [] } else { ["Formed: ${Str.join_with(formed, ", ")}."] },
                        )
                        suffix = if List.is_empty(change_parts) { "" } else { " ${Str.join_with(change_parts, " ")}" }
                        notice = "Shifted ${moved_word} ${move_dir_name(dir)}.${suffix}"
                        hist_tok = "sh:${x.to_str()}:${y.to_str()}:${shift_dir_code(dir)}"
                        apply_win_check(m, m.objects, changed.tiles, changed.rules, next_moves, next_total, next_breaks, next_frames, notice, hist_tok)
                    }
                }
            }
        }
    }
}

apply_undo : Model -> Model
apply_undo = |m| match List.last(m.undo_stack) {
    Err(_) => { ..m, inspect: "", notice: "Nothing to undo." }
    Ok(prev) => {
        remaining = List.sublist(m.undo_stack, { start: 0, len: List.len(m.undo_stack) - 1 })
        {
            ..m,
            objects: prev.objects,
            tiles: prev.tiles,
            rules: prev.rules,
            moves: prev.moves,
            total_moves: prev.total_moves,
            cleared_rooms: prev.cleared_rooms,
            par_rooms: prev.par_rooms,
            phase: prev.phase,
            notice: "Undid last move.",
            inspect: "",
            undo_stack: remaining,
            attempt_frames: prev.attempt_frames,
            rule_breaks: prev.rule_breaks,
            history: append_history(m.history, "u"),
        }
    }
}

apply_retry : Model -> Model
apply_retry = |m| {
    next_timeline = record_failed_attempt(m, "retry")
    loaded = load_room_state({ ..m, timeline: next_timeline }, m.room, "Retried Room ${m.room.to_str()}.")
    { ..loaded, history: append_history(m.history, "rt") }
}

apply_room : Model, U64 -> Model
apply_room = |m, room_num|
    if room_num < 1 or room_num > total_rooms {
        { ..m, inspect: "", notice: "Choose a room from 1 to ${total_rooms.to_str()}." }
    } else {
        next_timeline = record_failed_attempt(m, "room_switch")
        loaded = load_room_state({ ..m, timeline: next_timeline }, room_num, "")
        { ..loaded, history: append_history(m.history, "rm:${room_num.to_str()}") }
    }

apply_next : Model -> Model
apply_next = |m| {
    target = if m.room < total_rooms { m.room + 1 } else { 1 }
    next_timeline = record_failed_attempt(m, "room_switch")
    loaded = load_room_state({ ..m, timeline: next_timeline }, target, "")
    { ..loaded, history: append_history(m.history, "nx") }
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
id_cohort_base_update = |m, _actor, raw| {
    cmd = trim_lower(raw)
    words = split_words(cmd)
    match words {
        [] => m
        ["reset"] => init(m.seed)
        ["undo"] => apply_undo(m)
        ["retry"] => apply_retry(m)
        ["next"] => apply_next(m)
        ["hint"] | ["h"] => apply_hint(m)
        ["rules"] => { ..m, inspect: "rules" }
        ["trace"] => { ..m, inspect: "trace" }
        ["graph"] => { ..m, inspect: "graph" }
        ["help"] => { ..m, inspect: "help" }
        ["legend"] => { ..m, inspect: "legend" }
        ["board"] | ["play"] | ["back"] => { ..m, inspect: "" }
        ["room", num_str] => match strict_u64(num_str) {
            Ok(num) => apply_room(m, num)
            Err(_) => { ..m, inspect: "", notice: "Usage: room <1-8>" }
        }
        ["shift", x_str, y_str, dir_str] => match (strict_u64(x_str), strict_u64(y_str), parse_shift_dir(dir_str)) {
            (Ok(x), Ok(y), Ok(dir)) => apply_shift(m, x, y, dir)
            _ => { ..m, inspect: "", notice: "Usage: shift <x> <y> <up|down|left|right>" }
        }
        [single] => match parse_move_dir(single) {
            Ok(dir) => step_direction(m, dir)
            Err(_) => { ..m, inspect: "", notice: "Unknown command '${cmd}'. Type 'help' for controls." }
        }
        _ => { ..m, inspect: "", notice: "Unknown command '${cmd}'. Type 'help' for controls." }
    }
}

## ---- graph & scoring --------------------------------------------------------

hint_count : Model -> U64
hint_count = |m|
    if m.history == "" {
        0
    } else {
        List.count_if(Str.split_on(m.history, ";"), |tok| tok == "hint")
    }

score : Model -> U64
score = |m| {
    base = List.len(m.cleared_rooms) * 100 + List.len(m.par_rooms) * 50
    penalty = hint_count(m) * 10
    if penalty >= base { 0 } else { base - penalty }
}

grade : Model -> Str
grade = |m| {
    pts = score(m)
    if pts >= 1200 { "S" }
    else if pts >= 1000 { "A" }
    else if pts >= 800 { "B" }
    else if pts >= 600 { "C" }
    else { "D" }
}

apply_hint : Model -> Model
apply_hint = |m| {
    def = room_def(m.room)
    {
        ..m,
        inspect: "",
        notice: "Hint (-10 pts): ${def.hint}",
        history: append_history(m.history, "hint"),
    }
}

graph_triples : Model -> List(Str)
graph_triples = |m| {
    room_triple = "id.axiom-blocks/v1:room:${m.room.to_str()}:status:${m.phase}"
    cleared_triples = List.map(m.cleared_rooms, |r| "id.axiom-blocks/v1:room:${r.to_str()}:cleared:true")
    par_triples = List.map(m.par_rooms, |r| "id.axiom-blocks/v1:room:${r.to_str()}:par_achieved:true")
    rule_triples = List.map(m.rules, |r|
        "id.axiom-blocks/v1:rule:${m.room.to_str()}:${noun_lower(r.noun)}_is_${prop_lower(r.property)}:cell_${r.origin.to_str()}_${axis_name(r.axis)}"
    )
    summary_triples = [
        "id.axiom-blocks/v1:run:cleared_count:${List.len(m.cleared_rooms).to_str()}",
        "id.axiom-blocks/v1:run:total_moves:${m.total_moves.to_str()}",
        "id.axiom-blocks/v1:run:rule_breaks:${m.rule_breaks.to_str()}",
    ]
    List.concat(
        List.concat([room_triple], cleared_triples),
        List.concat(par_triples, List.concat(rule_triples, summary_triples)),
    )
}

## ---- views ------------------------------------------------------------------

arena_glyph_at : Model, U64 -> Str
arena_glyph_at = |m, cell| {
    here = List.keep_if(m.objects, |o| o.cell == cell)
    if List.is_empty(here) {
        "."
    } else {
        has_you = List.any(here, |o| Arena.enabled(m.rules, o.noun, WordRules.Property.Controlled))
        has_win = List.any(here, |o| Arena.enabled(m.rules, o.noun, WordRules.Property.Goal))
        if has_you and has_win and List.len(here) >= 2 {
            "*"
        } else {
            pick =
                match List.first(List.keep_if(here, |o| Arena.enabled(m.rules, o.noun, WordRules.Property.Controlled))) {
                    Ok(o) => Ok(o)
                    Err(_) => match List.first(List.keep_if(here, |o| Arena.enabled(m.rules, o.noun, WordRules.Property.Goal))) {
                        Ok(o) => Ok(o)
                        Err(_) => match List.first(List.keep_if(here, |o| Arena.enabled(m.rules, o.noun, WordRules.Property.Pushable))) {
                            Ok(o) => Ok(o)
                            Err(_) => match List.first(List.keep_if(here, |o| Arena.enabled(m.rules, o.noun, WordRules.Property.Solid))) {
                                Ok(o) => Ok(o)
                                Err(_) => List.first(here)
                            }
                        }
                    }
                }
            match pick {
                Ok(o) => noun_glyph(o.noun)
                Err(_) => "."
            }
        }
    }
}

arena_row_line : Model, U64 -> Str
arena_row_line = |m, y| {
    xs = List.map_with_index(List.repeat(0, m.bounds.columns), |_, x| x)
    cells = List.map(xs, |x| arena_glyph_at(m, cell_of(x, y)))
    "${y.to_str()} ${Str.join_with(cells, " ")}"
}

words_row_line : Model, U64 -> Str
words_row_line = |m, y| {
    xs = List.map_with_index(List.repeat(0, m.bounds.columns), |_, x| x)
    cells = List.map(xs, |x| {
        tok = List.get(m.tiles, cell_of(x, y)) ?? WordRules.Token.Blank
        token_cell_text(tok)
    })
    "${y.to_str()} ${Str.join_with(cells, " ")}"
}

board_view : Model, Bool -> Str
board_view = |m, stacked| {
    def = room_def(m.room)
    status =
        if m.phase == "all_cleared" { "ALL CLEARED" }
        else if m.phase == "cleared" { "CLEARED" }
        else { "PLAYING" }
    header = "AXIOM BLOCKS  Room ${m.room.to_str()}/${total_rooms.to_str()}: ${def.name}  [${status}]"
    stats = "Moves: ${m.moves.to_str()}  Par: ${def.par.to_str()} (${if m.moves <= def.par { "on pace" } else { "over par" }})  Cleared: ${List.len(m.cleared_rooms).to_str()}/${total_rooms.to_str()}  Score: ${score(m).to_str()}"
    ys = List.map_with_index(List.repeat(0, m.bounds.rows), |_, y| y)
    boards =
        if stacked {
            a_head = "ARENA (0-6, 0-4)\n  0 1 2 3 4 5 6"
            a_rows = List.map(ys, |y| arena_row_line(m, y))
            w_head = "WORDS (shift x y dir)\n  0    1    2    3    4    5    6"
            w_rows = List.map(ys, |y| words_row_line(m, y))
            "${a_head}\n${Str.join_with(a_rows, "\n")}\n\n${w_head}\n${Str.join_with(w_rows, "\n")}"
        } else {
            head1 = "ARENA (7x5)       WORDS (shift x y dir)"
            head2 = "  0 1 2 3 4 5 6     0    1    2    3    4    5    6"
            rows = List.map(ys, |y| "${arena_row_line(m, y)}   ${words_row_line(m, y)}")
            "${head1}\n${head2}\n${Str.join_with(rows, "\n")}"
        }
    active = unique_rule_texts(m.rules)
    rules_line = if List.is_empty(active) { "(none)" } else { Str.join_with(active, " | ") }
    hud = "RULES: ${rules_line}\nYOU: ${you_glyphs_text(m.rules)}   Rule breaks: ${m.rule_breaks.to_str()}   Attempts: ${List.len(m.timeline.attempts).to_str()}"
    controls = "[^][<][v][>] move | shift <x> <y> <dir> | [Hint] [Undo] [Retry] [Next] room <1-8> | [Rules] [Help] [Legend]"
    goal =
        if m.phase == "all_cleared" {
            "Grade: ${grade(m)} — all ${total_rooms.to_str()} rooms cleared! Reset to run it back for a better grade."
        } else if m.phase == "cleared" {
            "Room cleared! Press [Next] for the next room."
        } else if m.moves > def.par {
            "Goal: get a YOU object onto a WIN object. DANGER: over par ${def.par.to_str()} — undo or retry to protect the par bonus."
        } else if m.moves == def.par {
            "Goal: get a YOU object onto a WIN object. At par — clear now for the par bonus."
        } else {
            "Goal: get a YOU object onto a WIN object in par ${def.par.to_str()} moves."
        }
    buttons = "[Up] [Down] [Left] [Right] [Hint] [Undo] [Retry] [Next]"
    "${header}\n${stats}\n${goal}\n\n${boards}\n\n${hud}\n${m.notice}\n${buttons}\n${controls}"
}

rules_view : Model -> Str
rules_view = |m| {
    def = room_def(m.room)
    lines =
        if List.is_empty(m.rules) {
            ["  (no active rules)"]
        } else {
            List.map(m.rules, |r| {
                ox = (r.origin % m.bounds.columns).to_str()
                oy = (r.origin / m.bounds.columns).to_str()
                "  - ${rule_text(r)}  (origin ${ox},${oy} ${axis_name(r.axis)})"
            })
        }
    "ACTIVE RULES — Room ${m.room.to_str()}: ${def.name}\nYOU: ${you_glyphs_text(m.rules)}\n${Str.join_with(lines, "\n")}\n\nType 'board' or any move command to return."
}

trace_view : Model -> Str
trace_view = |m| {
    dur = Overlay.duration_ticks(m.timeline)
    markers = Overlay.failure_markers(m.timeline, dur)
    cleared_count = List.len((Overlay.filter_attempts(m.timeline, WinnersOnly)).attempts)
    failed_count = List.len((Overlay.filter_attempts(m.timeline, FailuresOnly)).attempts)
    attempt_lines =
        if List.is_empty(m.timeline.attempts) {
            ["  (no finalized attempts yet — clear or retry a room to record ghosts)"]
        } else {
            List.map(m.timeline.attempts, |a| {
                outcome_text = match a.outcome {
                    Cleared => "cleared"
                    Failed(info) => "failed:${info.cause}@${info.tick.to_str()}(${info.x.to_str()},${info.y.to_str()})"
                }
                "  - ${a.attempt_id}: ${a.label} [${outcome_text}, ${List.len(a.frames).to_str()} frames]"
            })
        }
    marker_lines =
        if List.is_empty(markers) {
            ["  (no failure/retry markers)"]
        } else {
            List.map(markers, |mk| "  - tick ${mk.tick.to_str()} (${mk.x.to_str()},${mk.y.to_str()}) ${mk.cause} [${mk.attempt_id}]")
        }
    "REPLAY OVERLAY TRACE (id.replay-overlay/v1)\nAttempts: ${List.len(m.timeline.attempts).to_str()} (${cleared_count.to_str()} cleared, ${failed_count.to_str()} failed)  Duration ticks: ${dur.to_str()}\nLive attempt #${m.attempt_num.to_str()}: ${m.moves.to_str()} moves, ${List.len(m.attempt_frames).to_str()} frames, ${m.rule_breaks.to_str()} rule breaks\n\nRecorded Attempts:\n${Str.join_with(attempt_lines, "\n")}\n\nFailure/Retry Markers:\n${Str.join_with(marker_lines, "\n")}\n\nType 'board' or any move command to return."
}

graph_view : Model -> Str
graph_view = |m| Str.join_with(graph_triples(m), "\n")

help_view : Str
help_view =
    Str.join_with([
        "AXIOM BLOCKS — CONTROLS",
        "  w / up / north / n          Move YOU object(s) north",
        "  s / down / south            Move YOU object(s) south",
        "  a / left / west             Move YOU object(s) west",
        "  d / right / east / e        Move YOU object(s) east",
        "  shift <x> <y> <dir>         Shift word tile at (x,y) into blank cell",
        "                              dir: up|down|left|right|north|south|east|west|n|s|e|w",
        "  undo                        Revert the last move or word shift",
        "  retry                       Restart current room (logs failed attempt)",
        "  room <1-8>                  Jump to room 1..8",
        "  next                        Advance to the next room",
        "  hint / h                    Show the room hint (-10 points each)",
        "  reset                       Reset run back to Room 1",
        "  rules                       List scanned rule occurrences with origin/axis",
        "  trace                       Show multi-attempt replay overlay summary",
        "  graph                       Show id.axiom-blocks/v1 graph triples",
        "  legend                      Show arena glyphs and word token legend",
        "  board / play / back         Return to board view",
    ], "\n")

legend_view : Str
legend_view =
    Str.join_with([
        "AXIOM BLOCKS — LEGEND",
        "Arena Objects:",
        "  @  HERO  (Avatar noun)",
        "  O  ROCK  (Crate noun)",
        "  F  FLAG  (Gate noun)",
        "  #  WALL  (Wall noun)",
        "  *  YOU + WIN sharing a cell (victory!)",
        "  .  Empty floor",
        "",
        "Word Tokens (read rightward or downward as NOUN IS PROPERTY):",
        "  HERO, ROCK, FLAG, WALL   Subject nouns",
        "  IS                       Linking operator",
        "  YOU                      Controlled by WASD/arrows",
        "  PUSH                     Can be pushed in single-object chains",
        "  STOP                     Blocks movement (even PUSH)",
        "  WIN                      Goal; touch with a distinct YOU object to clear",
        "  .                        Blank tile (shift target)",
    ], "\n")

view : Model -> Str
view = |m|
    if m.inspect == "rules" { rules_view(m) }
    else if m.inspect == "trace" { trace_view(m) }
    else if m.inspect == "graph" { graph_view(m) }
    else if m.inspect == "help" { help_view }
    else if m.inspect == "legend" { legend_view }
    else if m.inspect == "records" { records(m) }
    else { board_view(m, Bool.False) }

layout : Model, U64, U64 -> Str
layout = |m, width, _height|
    if m.inspect == "" and width > 0 and width < 58 {
        board_view(m, Bool.True)
    } else {
        view(m)
    }

wants : Model -> Str
wants = |_m| "{}"

## ---- JSON records export ----------------------------------------------------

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
    def = room_def(m.room)
    pts = score(m).to_str()
    cleared_n = List.len(m.cleared_rooms).to_str()
    summary = "Axiom Blocks ${m.phase}, room ${m.room.to_str()}/${total_rooms.to_str()}, ${cleared_n}/${total_rooms.to_str()} cleared, ${pts} points"
    app_result = "{\"app_id\":\"axiom-blocks\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${pts},\"outcome\":${JsonText.quote(m.phase)},\"summary\":${JsonText.quote(summary)}}"
    graph_json = Str.join_with(List.map(graph_triples(m), JsonText.quote), ",")
    cleared_json = Str.join_with(List.map(m.cleared_rooms, |r| r.to_str()), ",")
    rules_json = Str.join_with(List.map(unique_rule_texts(m.rules), JsonText.quote), ",")
    replay_json = Overlay.encode_json(m.timeline)
    "{\"app_id\":\"axiom-blocks\",\"seed\":${m.seed.to_str()},\"room\":${m.room.to_str()},\"room_name\":${JsonText.quote(def.name)},\"phase\":${JsonText.quote(m.phase)},\"moves\":${m.moves.to_str()},\"total_moves\":${m.total_moves.to_str()},\"par\":${def.par.to_str()},\"score\":${pts},\"cleared_rooms\":[${cleared_json}],\"active_rules\":[${rules_json}],\"rule_breaks\":${m.rule_breaks.to_str()},\"graph_records\":[${graph_json}],\"replay_trace\":${replay_json},\"app_result\":${app_result}}"
}

## ---- canonical snapshot / restore (AB1:<seed>:<view>:<hist>) ----------------

inspect_code : Str -> Str
inspect_code = |insp| match insp {
    "rules" => "r"
    "trace" => "t"
    "graph" => "g"
    "help" => "h"
    "legend" => "l"
    "records" => "c"
    _ => "b"
}

code_to_inspect : Str -> Try(Str, {})
code_to_inspect = |code| match code {
    "b" => Ok("")
    "r" => Ok("rules")
    "t" => Ok("trace")
    "g" => Ok("graph")
    "h" => Ok("help")
    "l" => Ok("legend")
    "c" => Ok("records")
    _ => Err({})
}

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
id_raw_snapshot = |m| "AB1:${m.seed.to_str()}:${inspect_code(m.inspect)}:${m.history}"

replay_token : Model, Str -> Try(Model, {})
replay_token = |m, tok| match tok {
    "w" => Ok(step_direction(m, Motion.Direction.North))
    "s" => Ok(step_direction(m, Motion.Direction.South))
    "a" => Ok(step_direction(m, Motion.Direction.West))
    "d" => Ok(step_direction(m, Motion.Direction.East))
    "u" => Ok(apply_undo(m))
    "rt" => Ok(apply_retry(m))
    "nx" => Ok(apply_next(m))
    "hint" => Ok(apply_hint(m))
    _ => {
        parts = Str.split_on(tok, ":")
        match parts {
            ["rm", n_str] => match strict_u64(n_str) {
                Ok(n) => if n >= 1 and n <= total_rooms { Ok(apply_room(m, n)) } else { Err({}) }
                Err(_) => Err({})
            }
            ["sh", x_str, y_str, dir_str] => match (strict_u64(x_str), strict_u64(y_str), parse_shift_dir(dir_str)) {
                (Ok(x), Ok(y), Ok(dir)) => Ok(apply_shift(m, x, y, dir))
                _ => Err({})
            }
            _ => Err({})
        }
    }
}

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |raw| {
    if !Str.starts_with(raw, "AB1:") {
        init(0)
    } else {
        rest = match Str.from_utf8(List.drop_first(Str.to_utf8(raw), 4)) {
            Ok(s) => s
            Err(_) => ""
        }
        parts = Str.split_on(rest, ":")
        match parts {
            [seed_str, v_code, .. as tail] => {
                hist_str = Str.join_with(tail, ":")
                match (strict_u64(seed_str), code_to_inspect(v_code)) {
                    (Ok(seed), Ok(insp)) => {
                        base = init(seed)
                        if seed != base.seed {
                            init(0)
                        } else {
                            replayed_res =
                                if hist_str == "" {
                                    Ok(base)
                                } else {
                                    tokens = Str.split_on(hist_str, ";")
                                    List.fold(tokens, Ok(base), |acc, tok| match acc {
                                        Err(_) => Err({})
                                        Ok(state) => replay_token(state, tok)
                                    })
                                }
                            match replayed_res {
                                Err(_) => init(0)
                                Ok(replayed) => {
                                    final = { ..replayed, inspect: insp }
                                    if snapshot(final) == raw { final } else { init(0) }
                                }
                            }
                        }
                    }
                    _ => init(0)
                }
            }
            _ => init(0)
        }
    }
}

## ---- test helpers -----------------------------------------------------------

run_cmds : Model, List(Str) -> Model
run_cmds = |start, cmds| List.fold(cmds, start, |m, cmd| update(m, 1, cmd))

is_valid_json : Str -> Bool
is_valid_json = |s| RocJson.decode(s).is_ok()

tokens_text : List(WordRules.Token) -> List(Str)
tokens_text = |tiles| List.map(tiles, token_short_name)

same_model : Model, Model -> Bool
same_model = |a, b|
    a.seed == b.seed and
        a.room == b.room and
        a.bounds.columns == b.bounds.columns and
        a.bounds.rows == b.bounds.rows and
        objects_cells(a.objects) == objects_cells(b.objects) and
        tokens_text(a.tiles) == tokens_text(b.tiles) and
        unique_rule_texts(a.rules) == unique_rule_texts(b.rules) and
        a.moves == b.moves and
        a.total_moves == b.total_moves and
        a.cleared_rooms == b.cleared_rooms and
        a.par_rooms == b.par_rooms and
        a.phase == b.phase and
        a.notice == b.notice and
        a.inspect == b.inspect and
        a.attempt_num == b.attempt_num and
        a.rule_breaks == b.rule_breaks and
        a.history == b.history and
        Overlay.encode_json(a.timeline) == Overlay.encode_json(b.timeline) and
        snapshot(a) == snapshot(b)

start_room : U64 -> Model
start_room = |n| update(init(0), 1, "room ${n.to_str()}")

room1_sol : List(Str)
room1_sol = ["shift 3 4 left", "d", "d", "d", "d"]

room2_sol : List(Str)
room2_sol = ["shift 2 2 down", "d", "d", "d", "d"]

room3_sol : List(Str)
room3_sol = ["shift 0 1 down", "shift 0 0 down", "d", "d"]

room4_sol : List(Str)
room4_sol = ["shift 0 1 up", "shift 0 2 up", "d", "d"]

room5_sol : List(Str)
room5_sol = ["shift 1 1 left", "shift 3 0 left", "d", "d", "d"]

room6_sol : List(Str)
room6_sol = ["shift 3 0 left", "shift 2 2 down", "d", "d", "d", "d"]

room7_sol : List(Str)
room7_sol = ["shift 3 4 left", "shift 2 2 down", "d", "d", "d", "d"]

room8_sol : List(Str)
room8_sol = ["shift 0 1 up", "shift 0 2 up", "shift 3 3 left", "shift 2 4 right", "d", "d", "d"]

## ---- expect tests (32 comprehensive checks) ---------------------------------

# 1. Room 1 verified solution hits par 5.
expect {
    m = run_cmds(init(0), room1_sol)
    m.room == 1 and m.phase == "cleared" and m.moves == 5 and List.contains(m.cleared_rooms, 1) and List.contains(m.par_rooms, 1)
}

# 2. Room 2 verified solution breaks WALL IS STOP and hits par 5.
expect {
    m = run_cmds(start_room(2), room2_sol)
    m.room == 2 and m.phase == "cleared" and m.moves == 5 and m.rule_breaks == 1 and !Arena.enabled(m.rules, WordRules.Noun.Wall, WordRules.Property.Solid)
}

# 3. Room 3 verified solution swaps WIN to ROCK and hits par 4.
expect {
    m = run_cmds(start_room(3), room3_sol)
    m.room == 3 and m.phase == "cleared" and m.moves == 4 and Arena.enabled(m.rules, WordRules.Noun.Crate, WordRules.Property.Goal)
}

# 4. Room 4 verified solution swaps YOU to ROCK and hits par 4.
expect {
    m = run_cmds(start_room(4), room4_sol)
    m.room == 4 and m.phase == "cleared" and m.moves == 4 and Arena.enabled(m.rules, WordRules.Noun.Crate, WordRules.Property.Controlled)
}

# 5. Room 5 verified solution proves distinct-object win with ROCK IS YOU + ROCK IS WIN.
expect {
    m = run_cmds(start_room(5), room5_sol)
    m.room == 5 and m.phase == "cleared" and m.moves == 5 and
        Arena.enabled(m.rules, WordRules.Noun.Crate, WordRules.Property.Controlled) and
        Arena.enabled(m.rules, WordRules.Noun.Crate, WordRules.Property.Goal)
}

# 6. Room 6 verified solution makes WALL IS YOU and breaks ROCK IS STOP.
expect {
    m = run_cmds(start_room(6), room6_sol)
    m.room == 6 and m.phase == "cleared" and m.moves == 6 and
        Arena.enabled(m.rules, WordRules.Noun.Wall, WordRules.Property.Controlled) and
        !Arena.enabled(m.rules, WordRules.Noun.Crate, WordRules.Property.Solid)
}

# 7. Room 7 verified solution pushes a 2-rock chain through a broken wall.
expect {
    m = run_cmds(start_room(7), room7_sol)
    m.room == 7 and m.phase == "cleared" and m.moves == 6 and m.rule_breaks == 1
}

# 8. Room 8 verified solution combines FLAG IS YOU + ROCK IS WIN + breaking WALL IS STOP.
expect {
    m = run_cmds(start_room(8), room8_sol)
    m.room == 8 and m.phase == "cleared" and m.moves == 7 and
        Arena.enabled(m.rules, WordRules.Noun.Gate, WordRules.Property.Controlled) and
        Arena.enabled(m.rules, WordRules.Noun.Crate, WordRules.Property.Goal) and
        !Arena.enabled(m.rules, WordRules.Noun.Wall, WordRules.Property.Solid)
}

# 9. Full campaign clears all 8 rooms with max score 1200 (8 * (100 + 50 par bonus)).
expect {
    all_cmds = List.concat(
        List.concat(room1_sol, List.concat(["next"], room2_sol)),
        List.concat(
            List.concat(["next"], room3_sol),
            List.concat(
                List.concat(["next"], room4_sol),
                List.concat(
                    List.concat(["next"], room5_sol),
                    List.concat(
                        List.concat(["next"], room6_sol),
                        List.concat(
                            List.concat(["next"], room7_sol),
                            List.concat(["next"], room8_sol),
                        ),
                    ),
                ),
            ),
        ),
    )
    end = run_cmds(init(42), all_cmds)
    end.phase == "all_cleared" and List.len(end.cleared_rooms) == 8 and List.len(end.par_rooms) == 8 and score(end) == 1200 and List.len(end.timeline.attempts) == 8
}

# 10. All 8 room initial boards scan cleanly and have exact 35 tiles.
expect List.all([1, 2, 3, 4, 5, 6, 7, 8], |n| {
    def = room_def(n)
    List.len(def.tiles) == 35 and match WordRules.scan(def.bounds, def.tiles) {
        Ok(rs) => !List.is_empty(rs)
        Err(_) => Bool.False
    }
})

# 11. Room 1 cannot be won before forming FLAG IS WIN.
expect {
    m = run_cmds(init(0), ["d", "d", "d", "d"])
    m.phase == "playing" and !Arena.enabled(m.rules, WordRules.Noun.Gate, WordRules.Property.Goal)
}

# 12. Room 2 wall blocks movement until WALL IS STOP is broken.
expect {
    blocked = run_cmds(start_room(2), ["d", "d"])
    broken = run_cmds(blocked, ["shift 2 2 down", "d", "d"])
    blocked.moves == 1 and blocked.notice == "Blocked!" and broken.phase == "playing" and broken.moves == 4
}

# 13. Room 7 push chain is blocked by solid wall before breaking WALL IS STOP.
expect {
    m = run_cmds(start_room(7), ["d"])
    m.moves == 0 and m.notice == "Blocked!"
}

# 14. Room 7 push chain advances both crates together once WALL IS STOP breaks.
expect {
    m = run_cmds(start_room(7), ["shift 2 2 down", "d"])
    objects_cells(m.objects) == List.map(
        List.map_with_index((room_def(7)).objects, |o, i|
            if i == 0 { { ..o, cell: cell_of(1, 2) } }
            else if i == 1 { { ..o, cell: cell_of(2, 2) } }
            else if i == 2 { { ..o, cell: cell_of(3, 2) } }
            else { o }
        ),
        |o| o.cell,
    )
}

# 15. Breaking HERO IS YOU removes control and shows helpful notice.
expect {
    m = run_cmds(init(0), ["shift 2 0 right", "d"])
    !Arena.enabled(m.rules, WordRules.Noun.Avatar, WordRules.Property.Controlled) and
        m.moves == 1 and
        Str.contains(m.notice, "No object has YOU")
}

# 16. Breaking ROCK IS PUSH lets HERO walk onto ROCK without pushing it.
expect {
    m = run_cmds(init(0), ["shift 2 1 right", "d", "d"])
    !Arena.enabled(m.rules, WordRules.Noun.Crate, WordRules.Property.Pushable) and
        m.moves == 3 and
        (List.get(m.objects, 0) ?? obj(WordRules.Noun.Avatar, 0, 0)).cell == cell_of(3, 2) and
        (List.get(m.objects, 1) ?? obj(WordRules.Noun.Crate, 0, 0)).cell == cell_of(3, 2)
}

# 17. Forming a rule when already overlapping triggers immediate win.
expect {
    on_flag = run_cmds(init(0), ["d", "d", "d", "d"])
    won = update(on_flag, 1, "shift 3 4 left")
    on_flag.phase == "playing" and won.phase == "cleared" and won.moves == 5
}

# 18. Invalid shifts (empty source, occupied, edge, out of bounds) are pure no-ops.
expect {
    s = init(0)
    e1 = update(s, 1, "shift 5 3 right")
    e2 = update(s, 1, "shift 0 0 right")
    e3 = update(s, 1, "shift 0 0 up")
    e4 = update(s, 1, "shift 9 9 left")
    e1.moves == 0 and e2.moves == 0 and e3.moves == 0 and e4.moves == 0 and
        tokens_text(e1.tiles) == tokens_text(s.tiles) and
        tokens_text(e2.tiles) == tokens_text(s.tiles) and
        tokens_text(e3.tiles) == tokens_text(s.tiles) and
        tokens_text(e4.tiles) == tokens_text(s.tiles)
}

# 19. Undo restores objects, tiles, rules, moves, and rule_breaks cleanly.
expect {
    s = init(0)
    s1 = update(s, 1, "shift 2 2 down")
    s2 = update(s1, 1, "d")
    u1 = update(s2, 1, "undo")
    u2 = update(u1, 1, "undo")
    u1.moves == 1 and u1.rule_breaks == 1 and u2.moves == 0 and u2.rule_breaks == 0 and
        tokens_text(u2.tiles) == tokens_text(s.tiles) and objects_cells(u2.objects) == objects_cells(s.objects) and
        unique_rule_texts(u2.rules) == unique_rule_texts(s.rules)
}

# 20. Undo after winning reverts phase back to playing.
expect {
    won = run_cmds(init(0), room1_sol)
    undone = update(won, 1, "undo")
    won.phase == "cleared" and undone.phase == "playing" and undone.moves == 4
}

# 21. Undo on fresh state is a safe no-op with notice.
expect {
    u = update(init(0), 1, "undo")
    u.moves == 0 and u.notice == "Nothing to undo."
}

# 22. Arrow keys / long direction names work identically to WASD.
expect {
    a = run_cmds(init(0), ["shift 3 4 left", "right", "right", "right", "right"])
    b = run_cmds(init(0), ["shift 3 4 w", "east", "e", "d", "d"])
    a.phase == "cleared" and b.phase == "cleared" and a.history == b.history
}

# 23. Retry logs a failed attempt in Overlay.Timeline with rule_break_retry cause when rules broke.
expect {
    played = run_cmds(start_room(2), ["shift 2 2 down", "d", "d"])
    retried = update(played, 1, "retry")
    markers = Overlay.failure_markers(retried.timeline, 10)
    retried.moves == 0 and retried.phase == "playing" and
        List.len(retried.timeline.attempts) == 1 and
        List.len(markers) == 1 and
        (List.first(markers) ?? { x: 0, y: 0, attempt_id: "", label: "", cause: "", tick: 0 }).cause == "rule_break_retry"
}

# 24. Replay overlay encodes valid id.replay-overlay/v1 JSON with cleared and failed attempts.
expect {
    m1 = run_cmds(start_room(2), ["d", "shift 2 2 down", "d"])
    m2 = update(m1, 1, "retry")
    m3 = run_cmds(m2, room2_sol)
    encoded = Overlay.encode_json(m3.timeline)
    is_valid_json(encoded) and
        Str.contains(encoded, "\"schema\":\"id.replay-overlay/v1\"") and
        Str.contains(encoded, "\"kind\":\"failed\"") and
        Str.contains(encoded, "\"kind\":\"cleared\"")
}

# 25. Multi-attempt trace view lists attempts and markers cleanly.
expect {
    m = run_cmds(start_room(2), ["shift 2 2 down", "d", "retry", "trace"])
    txt = view(m)
    Str.contains(txt, "REPLAY OVERLAY TRACE") and
        Str.contains(txt, "rule_break_retry") and
        Str.contains(txt, "r2-a2")
}

# 26. Graph view and triples contain id.axiom-blocks/v1 for rules and cleared rooms.
expect {
    m = run_cmds(init(0), List.concat(room1_sol, ["graph"]))
    g = view(m)
    Str.contains(g, "id.axiom-blocks/v1:room:1:cleared:true") and
        Str.contains(g, "id.axiom-blocks/v1:room:1:par_achieved:true") and
        Str.contains(g, "id.axiom-blocks/v1:rule:1:flag_is_win:") and
        Str.contains(g, "id.axiom-blocks/v1:run:cleared_count:1")
}

# 27. records emits valid JSON with app_result, graph_records, and replay_trace.
expect {
    m = run_cmds(init(77), room1_sol)
    rec = records(m)
    is_valid_json(rec) and
        Str.contains(rec, "\"app_result\":") and
        Str.contains(rec, "\"result_kind\":\"completion\"") and
        Str.contains(rec, "\"graph_records\":[") and
        Str.contains(rec, "\"replay_trace\":{\"schema\":\"id.replay-overlay/v1\"") and
        Str.contains(rec, "\"score\":150")
}

# 28. wants emits valid JSON.
expect {
    w = wants(init(0))
    is_valid_json(w) and (w == "{}")
}

# 29. Snapshot and restore round-trip exactly for mid-game, cleared, and inspect states.
expect {
    mid = run_cmds(init(12345), ["shift 3 4 left", "d", "d"])
    won = run_cmds(mid, ["d", "d"])
    insp = update(won, 1, "rules")
    snap = snapshot(mid)
    Str.starts_with(snap, "AB1:12345:b:") and
        same_model(restore(snap), mid) and
        same_model(restore(snapshot(won)), won) and
        same_model(restore(snapshot(insp)), insp) and
        same_model(restore(snapshot(init(0))), init(0))
}

# 30. Malformed snapshots strictly fall back to init(0).
expect {
    bad = [
        "",
        "garbage",
        "AB2:0:b:",
        "AB1:abc:b:",
        "AB1:0:z:",
        "AB1:0:b:bogus",
        "AB1:0:b:rm:9",
        "AB1:0:b:sh:0:0:x",
        "AB1:000:b:",
        "AB1:1000000:b:",
    ]
    List.all(bad, |s| same_model(restore(s), init(0)))
}

# 31. Board view shows ASCII arena, word grid, active rules HUD, YOU glyph, moves, par, cleared.
expect {
    txt = view(init(0))
    narrow = layout(init(0), 40, 24)
    Str.contains(txt, "AXIOM BLOCKS") and
        Str.contains(txt, "ROCK IS PUSH") and
        Str.contains(txt, "WALL IS STOP") and
        Str.contains(txt, "YOU: @") and
        Str.contains(txt, "Moves: 0") and
        Str.contains(txt, "Par: 5") and
        Str.contains(txt, "Cleared: 0/8") and
        narrow != txt and
        Str.contains(narrow, "ARENA (0-6, 0-4)")
}

# 32. stdio_program toggles JSON records view with "records" and plays normally otherwise.
expect {
    s0 = (Game.stdio_program.init)(5)
    s1 = (Game.stdio_program.update)(s0, "records")
    s2 = (Game.stdio_program.update)(s1, "records")
    s3 = (Game.stdio_program.update)(s2, "shift 3 4 left")
    is_valid_json((Game.stdio_program.view)(s1)) and
        Str.contains((Game.stdio_program.view)(s1), "\"app_result\"") and
        Str.contains((Game.stdio_program.view)(s2), "AXIOM BLOCKS") and
        Str.contains((Game.stdio_program.view)(s3), "FLAG IS WIN")
}

# 33. Help, legend, rules, and reset views behave cleanly.
expect {
    s = init(9)
    r = run_cmds(s, ["shift 3 4 left", "rules"])
    h = update(r, 1, "help")
    lg = update(h, 1, "legend")
    rst = update(lg, 1, "reset")
    Str.contains(view(r), "FLAG IS WIN") and
        Str.contains(view(h), "CONTROLS") and
        Str.contains(view(lg), "LEGEND") and
        same_model(rst, init(9))
}

# 34. Out-of-range room numbers leave state room unchanged with error notice.
expect {
    s = init(0)
    r0 = update(s, 1, "room 0")
    r9 = update(s, 1, "room 9")
    rx = update(s, 1, "room abc")
    r0.room == 1 and r9.room == 1 and rx.room == 1 and
        Str.contains(r0.notice, "1 to 8")
}

# 35. Hint costs 10 points, survives snapshot replay, buttons/goal declared.
expect {
    hinted = update(init(0), 1, "hint")
    cleared = run_cmds(hinted, room1_sol)
    restored = restore(snapshot(cleared))
    Str.contains(hinted.notice, "Hint (-10 pts)") and
        cleared.phase == "cleared" and score(cleared) == 140 and
        same_model(restored, cleared) and
        Str.contains(view(init(0)), "[Hint]") and
        Str.contains(view(init(0)), "Goal: get a YOU object onto a WIN object")
}

# Lane RE: arrow-glyph buttons + par pace.
expect {
    m0 = init(1)
    update(m0, 1, ">").history == update(m0, 1, "d").history and
        Str.contains(view(m0), "[^][<][v][>]") and Str.contains(view(m0), "on pace")
}

# Room load does not leak the paid hint for free.
expect {
    m0 = init(0)
    room2 = update(m0, 1, "room 2")
    room2.room == 2 and !(Str.contains(m0.notice, room_def(1).hint)) and
        !(Str.contains(room2.notice, room_def(2).hint)) and
        Str.contains(update(m0, 1, "hint").notice, room_def(1).hint)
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
