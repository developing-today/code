app [program] {
    pf: platform "../roc-stdio/platform.roc",
    axiom: "../../packages/id-axiom-rules/package.roc",
}

import axiom.WordRules
import axiom.Arena
import axiom.Motion
import axiom.WordBoard

Snapshot : { tiles : List(WordRules.Token), objects : List(Arena.Object), rules : List(WordRules.Occurrence), won : Bool }
Model : { level : U64, history : List(Snapshot), tiles : List(WordRules.Token), objects : List(Arena.Object), rules : List(WordRules.Occurrence), won : Bool, reply : Str }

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
    { level: 1, history: [], tiles, objects: [avatar, crate, gate], rules, won: Bool.False,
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
    { level: 2, history: [], tiles, objects: List.concat([avatar, gate], walls), rules, won: Bool.False,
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
    { level: 3, history: [], tiles, objects: List.concat([avatar, crate, gate], walls), rules, won: Bool.False,
        reply: "The avatar is boxed in. Transfer YOU to the crate to reach the gate." }
}

update : Model, Str -> Model
update = |model, raw| {
    fields = List.keep_if(Str.split_on(Str.trim(raw), " "), |field| field != "")
    match fields {
        ["restart"] => if model.level == 1 { init(0) } else if model.level == 2 { second } else { third }
        ["undo"] => undo(model)
        ["next"] => if !model.won { { ..model, reply: "Finish this puzzle before advancing." } }
            else if model.level == 1 { second }
            else if model.level == 2 { third }
            else { { ..model, reply: "You solved all available puzzles." } }
        ["quit"] => { ..model, reply: "BYE axiom-blocks" }
        ["help"] => { ..model, reply: "Move: n/e/s/w. Move a word: word <from> <to>. Cells 0-19 are row-major. Undo: undo. Next puzzle: next. Restart: restart." }
        ["look"] => model
        [] => model
        _ => if model.won { { ..model, reply: "Already won. Type restart." } } else { command(model, fields) }
    }
}

command : Model, List(Str) -> Model
command = |model, fields| match fields {
    ["e"] => move(model, Motion.Direction.East)
    ["w"] => move(model, Motion.Direction.West)
    ["n"] => move(model, Motion.Direction.North)
    ["s"] => move(model, Motion.Direction.South)
    ["word", a, b] => match (number(a), number(b)) {
        (Ok(source), Ok(destination)) => match WordBoard.shift(bounds, model.tiles, source, destination) {
            Err(_) => { ..model, reply: "ERROR word shift refused" }
            Ok(edited) => finish(remember(model, { ..model, tiles: edited.tiles, rules: edited.rules }), "WORD shifted")
        }
        _ => { ..model, reply: "ERROR use word <from> <to>" }
    }
    _ => { ..model, reply: "Unknown command. Type help." }
}

move : Model, Motion.Direction -> Model
move = |model, direction| {
    indexed = List.map_with_index(model.objects, |object, index| { object, index })
    controlled = List.keep_if(indexed, |entry| Arena.enabled(model.rules, entry.object.noun, WordRules.Property.Controlled))
    match List.get(controlled, 0) {
        Err(_) => { ..model, reply: "ERROR movement refused; no active YOU rule" }
        Ok(active) => match Motion.step(bounds, model.rules, model.objects, active.index, direction) {
            Err(_) => { ..model, reply: "ERROR movement refused" }
            Ok(objects) => finish(remember(model, { ..model, objects }), "MOVE accepted")
        }
    }
}


remember : Model, Model -> Model
remember = |before, after| {
    frame : Snapshot
    frame = { tiles: before.tiles, objects: before.objects, rules: before.rules, won: before.won }
    history = List.take_last(List.append(before.history, frame), 64)
    { ..after, history }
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
                won: previous.won, history, reply: "UNDONE" }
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
