# ABI.md drift audit (20261227-041217, base a87d2fba0a55): verified zero ABI drift
# against pkgs/id/examples/roc-world/ABI.md, pkgs/id/examples/roc-world/platform.roc,
# pkgs/id/examples/roc-web-wasm/ABI.md, pkgs/id/examples/roc-web-wasm/platform.roc,
# and pkgs/id/examples/roc-stdio/platform.roc. Pure Roc library module
# (`Arena := {}.{ Object, Failure, enabled, won }`) importing `WordRules` with
# no Roc `platform` header, FFI exports, or host ABI shims. Refs #20792, Refs #20785.
import WordRules

## Evaluate positive traits and co-location wins for an Axiom Blocks turn.
Arena := {}.{
    Object := { noun : WordRules.Noun, cell : U64 }.{}
    Failure := [TooManyRules, TooManyObjects, InvalidCell].{}

    ## Rules are positive and repeated occurrences have no extra effect.
    enabled : List(WordRules.Occurrence), WordRules.Noun, WordRules.Property -> Bool
    enabled = |rules, noun, property| List.any(rules, |rule| same_noun(rule.noun, noun) and same_property(rule.property, property))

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

same_noun : WordRules.Noun, WordRules.Noun -> Bool
same_noun = |a, b| match (a, b) {
    (WordRules.Noun.Avatar, WordRules.Noun.Avatar) => Bool.True
    (WordRules.Noun.Crate, WordRules.Noun.Crate) => Bool.True
    (WordRules.Noun.Gate, WordRules.Noun.Gate) => Bool.True
    (WordRules.Noun.Wall, WordRules.Noun.Wall) => Bool.True
    _ => Bool.False
}

same_property : WordRules.Property, WordRules.Property -> Bool
same_property = |a, b| match (a, b) {
    (WordRules.Property.Controlled, WordRules.Property.Controlled) => Bool.True
    (WordRules.Property.Pushable, WordRules.Property.Pushable) => Bool.True
    (WordRules.Property.Solid, WordRules.Property.Solid) => Bool.True
    (WordRules.Property.Goal, WordRules.Property.Goal) => Bool.True
    _ => Bool.False
}
