import WordRules

## Evaluate positive traits and co-location wins for an Axiom Blocks turn.
Arena := {}.{
    Object := { noun : WordRules.Noun, cell : U64 }.{}
    Failure := [TooManyRules, TooManyObjects, InvalidCell].{}

    ## Rules are positive and repeated occurrences have no extra effect.
    enabled : List(WordRules.Occurrence), WordRules.Noun, WordRules.Property -> Bool
    enabled = |rules, noun, property| List.any(rules, |rule| rule.noun == noun and rule.property == property)

    ## Objects use row-major cell indices; the caller supplies the current
    ## layout. A controlled object must share a cell with a distinct goal
    ## object. An object with both properties cannot trigger a win alone.
    won : List(WordRules.Occurrence), List(Object) -> Try(Bool, Failure)
    won = |rules, objects| {
        if List.len(rules) > 448 { Err(Failure.TooManyRules) }
        else if List.len(objects) > 256 { Err(Failure.TooManyObjects) }
        else if List.any(objects, |object| object.cell >= 256) { Err(Failure.InvalidCell) }
        else {
            entries = List.map_with_index(objects, |object, i| {
                { index: i, cell: object.cell,
                    controlled: enabled(rules, object.noun, WordRules.Property.Controlled),
                    goal: enabled(rules, object.noun, WordRules.Property.Goal) }
            })
            goals = List.keep_if(entries, |entry| entry.goal)
            Ok(List.any(entries, |entry| entry.controlled and
                List.any(goals, |goal| goal.index != entry.index and goal.cell == entry.cell)
            ))
        }
    }
}
