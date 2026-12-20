import axiom.WordRules
import axiom.Arena

Consumer := {}.{}

matches : U64, U64, List(WordRules.Token), List((U64, Str, Str, Str)) -> Bool
matches = |columns, rows, tiles, expected| match WordRules.scan({ columns, rows }, tiles) {
    Ok(rules) => List.map(rules, |rule| {
        axis = match rule.axis {
            WordRules.Axis.Across => "across"
            WordRules.Axis.Down => "down"
        }
        noun = match rule.noun {
            WordRules.Noun.Avatar => "avatar"
            WordRules.Noun.Crate => "crate"
            WordRules.Noun.Gate => "gate"
            WordRules.Noun.Wall => "wall"
        }
        property = match rule.property {
            WordRules.Property.Controlled => "controlled"
            WordRules.Property.Pushable => "pushable"
            WordRules.Property.Solid => "solid"
            WordRules.Property.Goal => "goal"
        }
        (rule.origin, axis, noun, property)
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
