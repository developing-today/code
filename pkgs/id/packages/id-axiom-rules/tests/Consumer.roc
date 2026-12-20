import axiom.WordRules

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
