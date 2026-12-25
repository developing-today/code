import Arena
import WordRules

## Atomic directional movement under the positive rules for this turn.
Motion := {}.{
    Direction := [North, East, South, West].{}
    Failure := [InvalidBoard, InvalidActor, NotControlled, Blocked].{}

    ## Move exactly one controlled object. A single Pushable per cell can
    ## form a chain; Solid blocks even if Pushable. Other objects may share
    ## cells. More than one pushable in a cell refuses the move atomically.
    step : WordRules.Bounds, List(WordRules.Occurrence), List(Arena.Object), U64, Direction -> Try(List(Arena.Object), Failure)
    step = |bounds, rules, objects, actor, direction| {
        if bounds.columns == 0 or bounds.columns > 16 or bounds.rows == 0 or bounds.rows > 16
            or List.len(rules) > 448 or List.len(objects) > 256
            or List.any(objects, |object| object.cell >= bounds.columns * bounds.rows) {
            Err(Failure.InvalidBoard)
        } else { match List.get(objects, actor) {
            Err(_) => Err(Failure.InvalidActor)
            Ok(object) =>
                if !Arena.enabled(rules, object.noun, WordRules.Property.Controlled) { Err(Failure.NotControlled) }
                else {
                    ids = List.map_with_index(objects, |_, i| i)
                    match plan(bounds, rules, objects, ids, actor, object.cell, direction) {
                        Err(reason) => Err(reason)
                        Ok(moves) => Ok(List.map_with_index(objects, |old, index| {
                            cell = List.fold(moves, old.cell, |current, move| if move.index == index { move.cell } else { current })
                            next : Arena.Object
                            next = { ..old, cell }
                            next
                        }))
                    }
                }
        } }
    }
}

Destination : { index : U64, cell : U64 }

plan : WordRules.Bounds, List(WordRules.Occurrence), List(Arena.Object), List(U64), U64, U64, Motion.Direction -> Try(List(Destination), Motion.Failure)
plan = |bounds, rules, objects, ids, actor, cell, direction| match neighbor(bounds, cell, direction) {
    Err(reason) => Err(reason)
    Ok(next) => {
        if List.any(objects, |object| object.cell == next and Arena.enabled(rules, object.noun, WordRules.Property.Solid)) {
            Err(Motion.Failure.Blocked)
        } else {
            pushable = List.keep_if(ids, |index| match List.get(objects, index) {
                Err(_) => Bool.False
                Ok(object) => object.cell == next and Arena.enabled(rules, object.noun, WordRules.Property.Pushable)
            })
            moved = { index: actor, cell: next }
            match pushable {
                [] => Ok([moved])
                [one] => match plan(bounds, rules, objects, ids, one, next, direction) {
                    Err(reason) => Err(reason)
                    Ok(rest) => Ok(List.append(rest, moved))
                }
                _ => Err(Motion.Failure.Blocked)
            }
        }
    }
}

neighbor : WordRules.Bounds, U64, Motion.Direction -> Try(U64, Motion.Failure)
neighbor = |bounds, cell, direction| {
    x = cell % bounds.columns
    y = cell / bounds.columns
    match direction {
        Motion.Direction.North => if y == 0 { Err(Motion.Failure.Blocked) } else { Ok(cell - bounds.columns) }
        Motion.Direction.East => if x + 1 == bounds.columns { Err(Motion.Failure.Blocked) } else { Ok(cell + 1) }
        Motion.Direction.South => if y + 1 == bounds.rows { Err(Motion.Failure.Blocked) } else { Ok(cell + bounds.columns) }
        Motion.Direction.West => if x == 0 { Err(Motion.Failure.Blocked) } else { Ok(cell - 1) }
    }
}
