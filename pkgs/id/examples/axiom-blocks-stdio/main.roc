app [program] {
    pf: platform "../roc-stdio/platform.roc",
    axiom: "../../packages/id-axiom-rules/package.roc",
}

import axiom.WordRules
import axiom.Arena
import axiom.Motion
import axiom.WordBoard

## Pure Roc stdio guest for `../roc-stdio/platform.roc` (`roc_init`, `roc_update`,
## `roc_view` over `x64musl`; see `../roc-stdio/README.md` and `../roc-world/ABI.md`).
## Starts level 1 (ignoring the host `U64` seed/mode code), bounds `AX1` checkpoints
## to 1600 UTF-8 bytes / 256 steps and 64 undo frames, and emits plain text from `view`.

Snapshot : { tiles : List(WordRules.Token), objects : List(Arena.Object), rules : List(WordRules.Occurrence), won : Bool }
Model : { level : U64, history : List(Snapshot), trail : List(Str), tiles : List(WordRules.Token), objects : List(Arena.Object), rules : List(WordRules.Occurrence), won : Bool, reply : Str }

program = { init, update, view }

bounds : WordRules.Bounds
bounds = { columns: 5, rows: 4 }

init : U64 -> Model
init = |_| {
    blank = WordRules.Token.Blank
    link = WordRules.Token.Is
    tiles = [
        WordRules.Token.Subject(WordRules.Noun.Avatar), link, WordRules.Token.Trait(WordRules.Property.Controlled), blank, blank,
        WordRules.Token.Subject(WordRules.Noun.Gate), link, blank, blank, blank,
        blank, blank, WordRules.Token.Trait(WordRules.Property.Goal), blank, blank,
        WordRules.Token.Subject(WordRules.Noun.Crate), link, WordRules.Token.Trait(WordRules.Property.Pushable), blank, blank,
    ]
    rules = WordRules.scan(bounds, tiles) ?? []
    avatar : Arena.Object
    avatar = { noun: WordRules.Noun.Avatar, cell: 10 }
    crate : Arena.Object
    crate = { noun: WordRules.Noun.Crate, cell: 11 }
    gate : Arena.Object
    gate = { noun: WordRules.Noun.Gate, cell: 12 }
    { level: 1, history: [], trail: [], tiles, objects: [avatar, crate, gate], rules, won: Bool.False,
        reply: "Make the gate a goal, then reach it. Type help." }
}


second : Model
second = {
    blank = WordRules.Token.Blank
    link = WordRules.Token.Is
    tiles = [
        WordRules.Token.Subject(WordRules.Noun.Avatar), link, WordRules.Token.Trait(WordRules.Property.Controlled), blank, blank,
        WordRules.Token.Subject(WordRules.Noun.Gate), link, blank, blank, blank,
        blank, blank, WordRules.Token.Trait(WordRules.Property.Goal), blank, blank,
        WordRules.Token.Subject(WordRules.Noun.Wall), link, WordRules.Token.Trait(WordRules.Property.Solid), blank, blank,
    ]
    rules = WordRules.scan(bounds, tiles) ?? []
    avatar : Arena.Object
    avatar = { noun: WordRules.Noun.Avatar, cell: 10 }
    gate : Arena.Object
    gate = { noun: WordRules.Noun.Gate, cell: 13 }
    walls = List.map([5.U64, 11, 15], |cell| {
        wall : Arena.Object
        wall = { noun: WordRules.Noun.Wall, cell }
        wall
    })
    { level: 2, history: [], trail: [], tiles, objects: List.concat([avatar, gate], walls), rules, won: Bool.False,
        reply: "You are boxed in by walls. Break their rule and reach the active goal." }
}

third : Model
third = {
    blank = WordRules.Token.Blank
    link = WordRules.Token.Is
    tiles = [
        WordRules.Token.Subject(WordRules.Noun.Avatar), link, WordRules.Token.Trait(WordRules.Property.Controlled), blank, blank,
        WordRules.Token.Subject(WordRules.Noun.Crate), blank, blank, blank, blank,
        WordRules.Token.Subject(WordRules.Noun.Gate), link, WordRules.Token.Trait(WordRules.Property.Goal), blank, blank,
        WordRules.Token.Subject(WordRules.Noun.Wall), link, WordRules.Token.Trait(WordRules.Property.Solid), blank, blank,
    ]
    rules = WordRules.scan(bounds, tiles) ?? []
    avatar : Arena.Object
    avatar = { noun: WordRules.Noun.Avatar, cell: 10 }
    crate : Arena.Object
    crate = { noun: WordRules.Noun.Crate, cell: 7 }
    gate : Arena.Object
    gate = { noun: WordRules.Noun.Gate, cell: 9 }
    walls = List.map([5.U64, 11, 15], |cell| {
        wall : Arena.Object
        wall = { noun: WordRules.Noun.Wall, cell }
        wall
    })
    { level: 3, history: [], trail: [], tiles, objects: List.concat([avatar, crate, gate], walls), rules, won: Bool.False,
        reply: "The avatar is boxed in. Transfer YOU to the crate to reach the gate." }
}

update : Model, Str -> Model
update = |model, raw| {
    fields = List.keep_if(Str.split_on(Str.trim(raw), " "), |field| field != "")
    match fields {
        ["restart"] => if model.level == 1 { init(0) } else if model.level == 2 { second } else { third }
        ["undo"] => undo(model)
        ["save"] => { ..model, reply: Str.join_with(["SAVE ", checkpoint(model)], "") }
        ["load", token] => restore(model, token)
        ["next"] => if !model.won { { ..model, reply: "Finish this puzzle before advancing." } }
            else if model.level == 1 { second }
            else if model.level == 2 { third }
            else { { ..model, reply: "You solved all available puzzles." } }
        ["quit"] => { ..model, reply: "BYE axiom-blocks" }
        ["help"] => { ..model, reply: "Move: n/e/s/w. Move a word: word <from> <to>. Preview: preview <direction> or preview word <from> <to>. Cells 0-19 are row-major. Undo: undo. Save/load: save or load <checkpoint>. Next puzzle: next. Restart: restart." }
        ["preview", direction] => match direction {
            "n" => preview(model, [direction])
            "e" => preview(model, [direction])
            "s" => preview(model, [direction])
            "w" => preview(model, [direction])
            _ => { ..model, reply: "ERROR use preview <n|e|s|w> or preview word <from> <to>." }
        }
        ["preview", "word", from, to] => preview(model, ["word", from, to])
        ["look"] => model
        [] => model
        _ => action_command(model, fields)
    }
}

action_command : Model, List(Str) -> Model
action_command = |model, fields| {
    if model.won { { ..model, reply: "Already won. Type restart." } }
    else if List.len(model.trail) >= 256 { { ..model, reply: "Checkpoint turn limit; undo or restart." } }
    else { command(model, fields) }
}

preview : Model, List(Str) -> Model
preview = |model, fields| {
    trial = action_command(model, fields)
    if List.len(trial.trail) == List.len(model.trail) {
        { ..model, reply: Str.join_with(["PREVIEW: ", trial.reply], "") }
    } else {
        detail = Str.join_with(List.map(trial.objects, object_text), " ")
        { ..model, reply: Str.join_with(["PREVIEW: ", trial.reply,
            " rules=", U64.to_str(List.len(trial.rules)), "; ", detail], "") }
    }
}

command : Model, List(Str) -> Model
command = |model, fields| match fields {
    ["e"] => move(model, Motion.Direction.East, "e")
    ["w"] => move(model, Motion.Direction.West, "w")
    ["n"] => move(model, Motion.Direction.North, "n")
    ["s"] => move(model, Motion.Direction.South, "s")
    ["word", a, b] => match (number(a), number(b)) {
        (Ok(source), Ok(destination)) => match WordBoard.shift(bounds, model.tiles, source, destination) {
            Err(_) => { ..model, reply: "ERROR word shift refused" }
            Ok(edited) => {
                action = Str.join_with([U64.to_str(source), U64.to_str(destination)], ".")
                finish(remember(model, { ..model, tiles: edited.tiles, rules: edited.rules }, action), "WORD shifted")
            }
        }
        _ => { ..model, reply: "ERROR use word <from> <to>" }
    }
    _ => { ..model, reply: "Unknown command. Type help." }
}

move : Model, Motion.Direction, Str -> Model
move = |model, direction, action| {
    indexed = List.map_with_index(model.objects, |object, index| { object, index })
    controlled = List.keep_if(indexed, |entry| Arena.enabled(model.rules, entry.object.noun, WordRules.Property.Controlled))
    match List.get(controlled, 0) {
        Err(_) => { ..model, reply: "ERROR movement refused; no active YOU rule" }
        Ok(active) => match Motion.step(bounds, model.rules, model.objects, active.index, direction) {
            Err(_) => { ..model, reply: "ERROR movement refused" }
            Ok(objects) => finish(remember(model, { ..model, objects }, action), "MOVE accepted")
        }
    }
}


remember : Model, Model, Str -> Model
remember = |before, after, action| {
    frame : Snapshot
    frame = { tiles: before.tiles, objects: before.objects, rules: before.rules, won: before.won }
    history = List.take_last(List.append(before.history, frame), 64)
    { ..after, history, trail: List.append(before.trail, action) }
}

undo : Model -> Model
undo = |model| {
    count = List.len(model.history)
    if count == 0 { { ..model, reply: "Nothing to undo." } }
    else { match List.get(model.history, count - 1) {
        Err(_) => { ..model, reply: "Nothing to undo." }
        Ok(previous) => {
            history = List.sublist(model.history, { start: 0, len: count - 1 })
            { ..model, tiles: previous.tiles, objects: previous.objects, rules: previous.rules,
                won: previous.won, history,
                trail: List.take_first(model.trail, List.len(model.trail) - 1), reply: "UNDONE" }
        }
    } }
}

finish : Model, Str -> Model
finish = |model, reply| {
    won = Arena.won(model.rules, model.objects) ?? Bool.False
    { ..model, won, reply: if won { "WON: a controlled piece reached the active goal." } else { reply } }
}

word_text : WordRules.Token -> Str
word_text = |token| match token {
    WordRules.Token.Blank => "."
    WordRules.Token.Is => "IS"
    WordRules.Token.Subject(noun) => match noun {
        WordRules.Noun.Avatar => "AVATAR"
        WordRules.Noun.Crate => "CRATE"
        WordRules.Noun.Gate => "GATE"
        WordRules.Noun.Wall => "WALL"
    }
    WordRules.Token.Trait(trait) => match trait {
        WordRules.Property.Controlled => "YOU"
        WordRules.Property.Pushable => "PUSH"
        WordRules.Property.Solid => "SOLID"
        WordRules.Property.Goal => "GOAL"
    }
}

object_text : Arena.Object -> Str
object_text = |object| {
    name = word_text(WordRules.Token.Subject(object.noun))
    "${name}@${U64.to_str(object.cell)}"
}

view : Model -> Str
view = |model| {
    status = if model.won { "won" } else { "playing" }
    heading = "AXIOM BLOCKS level=${U64.to_str(model.level)} ${status} rules=${U64.to_str(List.len(model.rules))}"
    words = List.map_with_index(model.tiles, |tile, index| "${U64.to_str(index)}:${word_text(tile)}")
    Str.join_with([heading, Str.join_with(List.map(model.objects, object_text), " "), Str.join_with(words, " "), model.reply], "\n")
}

number : Str -> Try(U64, [Bad])
number = |text| match Str.to_utf8(text) {
    [a] => if digit(a) { Ok(U8.to_u64(a - 48)) } else { Err(Bad) }
    [a, b] => if digit(a) and digit(b) { Ok(U8.to_u64(a - 48) * 10 + U8.to_u64(b - 48)) } else { Err(Bad) }
    _ => Err(Bad)
}

digit : U8 -> Bool
digit = |b| b >= 48 and b <= 57

checkpoint : Model -> Str
checkpoint = |model| {
    steps = if List.len(model.trail) == 0 { "-" } else { Str.join_with(model.trail, ",") }
    Str.join_with(["AX1", U64.to_str(model.level), steps], ":")
}

restore : Model, Str -> Model
restore = |model, token| {
    if List.len(Str.to_utf8(token)) > 1600 { { ..model, reply: "ERROR invalid checkpoint" } }
    else { match Str.split_on(token, ":") {
        ["AX1", level, raw] => {
            origin = match level {
                "1" => Ok(init(0))
                "2" => Ok(second)
                "3" => Ok(third)
                _ => Err(Invalid)
            }
            steps = if raw == "-" { [] } else { Str.split_on(raw, ",") }
            if List.len(steps) > 256 { { ..model, reply: "ERROR invalid checkpoint" } }
            else { match List.fold(steps, origin, replay_step) {
                Err(_) => { ..model, reply: "ERROR invalid checkpoint" }
                Ok(replayed) => if checkpoint(replayed) == token { { ..replayed, reply: "RESTORED" } }
                    else { { ..model, reply: "ERROR invalid checkpoint" } }
            } }
        }
        _ => { ..model, reply: "ERROR invalid checkpoint" }
    } }
}

replay_step : Try(Model, [Invalid]), Str -> Try(Model, [Invalid])
replay_step = |result, action| match result {
    Err(_) => Err(Invalid)
    Ok(model) => {
        if model.won { Err(Invalid) }
        else {
            fields = if action == "n" or action == "e" or action == "s" or action == "w" { [action] }
                else { match Str.split_on(action, ".") {
                    [a, b] => ["word", a, b]
                    _ => []
                } }
            next = command(model, fields)
            if List.len(next.trail) != List.len(model.trail) + 1 { Err(Invalid) } else { Ok(next) }
        }
    }
}
