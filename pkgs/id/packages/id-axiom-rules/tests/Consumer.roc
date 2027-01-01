import axiom.WordRules
import axiom.Arena
import axiom.Motion
import axiom.WordBoard

Consumer := {}.{}

matches : U64, U64, List(WordRules.Token), List((U64, Str, Str, Str)) -> Bool
matches = |columns, rows, tiles, expected| match WordRules.scan({ columns, rows }, tiles) {
    Ok(rules) => List.map(rules, |found| {
        axis = match found.axis {
            WordRules.Axis.Across => "across"
            WordRules.Axis.Down => "down"
        }
        noun = match found.noun {
            WordRules.Noun.Avatar => "avatar"
            WordRules.Noun.Crate => "crate"
            WordRules.Noun.Gate => "gate"
            WordRules.Noun.Wall => "wall"
        }
        property = match found.property {
            WordRules.Property.Controlled => "controlled"
            WordRules.Property.Pushable => "pushable"
            WordRules.Property.Solid => "solid"
            WordRules.Property.Goal => "goal"
        }
        (found.origin, axis, noun, property)
    }) == expected
    Err(_) => Bool.False
}

expect {
    s = WordRules.Token.Subject(WordRules.Noun.Avatar)
    is_word = WordRules.Token.Is
    c = WordRules.Token.Trait(WordRules.Property.Controlled)
    blank = WordRules.Token.Blank
    g = WordRules.Token.Trait(WordRules.Property.Goal)
    matches(3, 3, [s, is_word, c, is_word, blank, blank, g, blank, blank], [(0, "across", "avatar", "controlled"), (0, "down", "avatar", "goal")])
}

expect {
    s = WordRules.Token.Subject(WordRules.Noun.Crate)
    link = WordRules.Token.Is
    p = WordRules.Token.Trait(WordRules.Property.Pushable)
    matches(3, 2, [s, link, p, s, link, p], [(0, "across", "crate", "pushable"), (3, "across", "crate", "pushable")])
}

expect {
    s = WordRules.Token.Subject(WordRules.Noun.Wall)
    link = WordRules.Token.Is
    p = WordRules.Token.Trait(WordRules.Property.Solid)
    blank = WordRules.Token.Blank
    matches(3, 2, [blank, s, link, p, blank, blank], []) and
    matches(3, 1, [p, link, s], []) and
    matches(3, 1, [s, blank, p], [])
}

expect match WordRules.scan({ columns: 17, rows: 1 }, []) {
    Err(WordRules.Failure.InvalidBounds) => Bool.True
    _ => Bool.False
}

expect match WordRules.scan({ columns: 4, rows: 1 }, []) {
    Err(WordRules.Failure.InvalidTiles) => Bool.True
    _ => Bool.False
}

expect {
    user = WordRules.Token.Subject(WordRules.Noun.Avatar)
    gate = WordRules.Token.Subject(WordRules.Noun.Gate)
    link = WordRules.Token.Is
    controlled = WordRules.Token.Trait(WordRules.Property.Controlled)
    goal = WordRules.Token.Trait(WordRules.Property.Goal)
    board = { columns: 3, rows: 2 }
    objects : List(Arena.Object)
    objects = [{ noun: WordRules.Noun.Avatar, cell: 2 }, { noun: WordRules.Noun.Gate, cell: 2 }]
    match (WordRules.scan(board, [user, link, controlled, gate, link, goal]), WordRules.scan(board, [user, link, controlled, gate, WordRules.Token.Blank, goal])) {
        (Ok(active), Ok(broken)) => match (Arena.won(active, objects), Arena.won(broken, objects)) {
            (Ok(Bool.True), Ok(Bool.False)) => Bool.True
            _ => Bool.False
        }
        _ => Bool.False
    }
}

rule : WordRules.Noun, WordRules.Property -> WordRules.Occurrence
rule = |noun, property| { noun, property, origin: 0, axis: WordRules.Axis.Across }

expect {
    noun = WordRules.Noun.Crate
    rules = [rule(noun, WordRules.Property.Goal), rule(noun, WordRules.Property.Controlled)]
    one : List(Arena.Object)
    one = [{ noun, cell: 63 }]
    two = List.concat(one, one)
    match (Arena.won(rules, one), Arena.won(rules, two)) {
        (Ok(Bool.False), Ok(Bool.True)) => Bool.True
        _ => Bool.False
    }
}

expect {
    user = WordRules.Noun.Avatar
    gate = WordRules.Noun.Gate
    rules = [rule(user, WordRules.Property.Controlled), rule(user, WordRules.Property.Controlled), rule(gate, WordRules.Property.Goal)]
    objects : List(Arena.Object)
    objects = [{ noun: user, cell: 0 }, { noun: gate, cell: 1 }]
    match Arena.won(rules, objects) {
        Ok(Bool.False) => Arena.enabled(rules, user, WordRules.Property.Controlled) and !Arena.enabled(rules, gate, WordRules.Property.Controlled)
        _ => Bool.False
    }
}

expect {
    entry : Arena.Object
    entry = { noun: WordRules.Noun.Avatar, cell: 0 }
    r = rule(WordRules.Noun.Avatar, WordRules.Property.Controlled)
    match (Arena.won(List.repeat(r, 449), []), Arena.won([], List.repeat(entry, 257)), Arena.won([], [{ ..entry, cell: 256 }])) {
        (Err(Arena.Failure.TooManyRules), Err(Arena.Failure.TooManyObjects), Err(Arena.Failure.InvalidCell)) => Bool.True
        _ => Bool.False
    }
}

expect match Arena.won([], []) {
    Ok(Bool.False) => Bool.True
    _ => Bool.False
}

motion_rules : List(WordRules.Occurrence)
motion_rules = [rule(WordRules.Noun.Avatar, WordRules.Property.Controlled),
    rule(WordRules.Noun.Crate, WordRules.Property.Pushable),
    rule(WordRules.Noun.Wall, WordRules.Property.Solid),
    rule(WordRules.Noun.Gate, WordRules.Property.Goal)]

obj : WordRules.Noun, U64 -> Arena.Object
obj = |noun, cell| { noun, cell }

expect {
    objects = [obj(WordRules.Noun.Avatar, 0), obj(WordRules.Noun.Crate, 1), obj(WordRules.Noun.Crate, 2)]
    match Motion.step({ columns: 4, rows: 2 }, motion_rules, objects, 0, Motion.Direction.East) {
        Ok(next) => List.map(next, |item| item.cell) == [1, 2, 3] and List.map(objects, |item| item.cell) == [0, 1, 2]
        Err(_) => Bool.False
    }
}

expect {
    pieces = [obj(WordRules.Noun.Avatar, 0), obj(WordRules.Noun.Crate, 1), obj(WordRules.Noun.Crate, 2)]
    blocked = List.append(pieces, obj(WordRules.Noun.Wall, 3))
    match (Motion.step({ columns: 3, rows: 2 }, motion_rules, pieces, 0, Motion.Direction.East),
           Motion.step({ columns: 4, rows: 2 }, motion_rules, blocked, 0, Motion.Direction.East)) {
        (Err(Motion.Failure.Blocked), Err(Motion.Failure.Blocked)) => List.map(blocked, |item| item.cell) == [0, 1, 2, 3]
        _ => Bool.False
    }
}

expect {
    objects = [obj(WordRules.Noun.Avatar, 0), obj(WordRules.Noun.Gate, 2)]
    match Motion.step({ columns: 2, rows: 2 }, motion_rules, objects, 0, Motion.Direction.South) {
        Err(_) => Bool.False
        Ok(next) => match Arena.won(motion_rules, next) {
            Ok(Bool.True) => List.map(next, |item| item.cell) == [2, 2]
            _ => Bool.False
        }
    }
}

expect {
    objects = [obj(WordRules.Noun.Avatar, 0), obj(WordRules.Noun.Crate, 1), obj(WordRules.Noun.Crate, 1)]
    match (Motion.step({ columns: 3, rows: 1 }, motion_rules, objects, 0, Motion.Direction.East),
        Motion.step({ columns: 3, rows: 1 }, motion_rules, objects, 1, Motion.Direction.East),
        Motion.step({ columns: 0, rows: 1 }, motion_rules, objects, 0, Motion.Direction.East)) {
        (Err(Motion.Failure.Blocked), Err(Motion.Failure.NotControlled), Err(Motion.Failure.InvalidBoard)) => Bool.True
        _ => Bool.False
    }
}

expect {
    avatar = WordRules.Token.Subject(WordRules.Noun.Avatar)
    gate = WordRules.Token.Subject(WordRules.Noun.Gate)
    link = WordRules.Token.Is
    controlled = WordRules.Token.Trait(WordRules.Property.Controlled)
    goal = WordRules.Token.Trait(WordRules.Property.Goal)
    blank = WordRules.Token.Blank
    tiles = [avatar, link, controlled, gate, link, blank, blank, blank, goal]
    bounds : WordRules.Bounds
    bounds = { columns: 3, rows: 3 }
    objects = [obj(WordRules.Noun.Avatar, 5), obj(WordRules.Noun.Gate, 5)]
    match (WordRules.scan(bounds, tiles), WordBoard.shift(bounds, tiles, 8, 5)) {
        (Ok(before), Ok(edited)) => match WordBoard.shift(bounds, edited.tiles, 5, 8) {
            Err(_) => Bool.False
            Ok(removed) => match (Arena.won(before, objects), Arena.won(edited.rules, objects), Arena.won(removed.rules, objects)) {
                (Ok(Bool.False), Ok(Bool.True), Ok(Bool.False)) =>
                    List.len(before) == 1 and List.len(edited.rules) == 2 and List.len(removed.rules) == 1
                _ => Bool.False
            }
        }
        _ => Bool.False
    }
}

expect {
    bounds : WordRules.Bounds
    bounds = { columns: 3, rows: 2 }
    blank = WordRules.Token.Blank
    link = WordRules.Token.Is
    tiles = [blank, blank, link, blank, link, blank]
    match (WordBoard.shift(bounds, tiles, 2, 3), WordBoard.shift(bounds, tiles, 2, 1),
        WordBoard.shift(bounds, tiles, 0, 1), WordBoard.shift(bounds, tiles, 2, 6)) {
        (Err(WordBoard.Failure.NotAdjacent), Ok(_), Err(WordBoard.Failure.EmptySource), Err(WordBoard.Failure.Outside)) => Bool.True
        _ => Bool.False
    }
}

expect match (
    WordBoard.shift({ columns: 2, rows: 1 }, [WordRules.Token.Is, WordRules.Token.Is], 0, 1),
    WordBoard.shift({ columns: 2, rows: 2 }, [WordRules.Token.Is], 0, 1),
) {
    (Err(WordBoard.Failure.Occupied), Err(WordBoard.Failure.InvalidBoard(WordRules.Failure.InvalidTiles))) => Bool.True
    _ => Bool.False
}
