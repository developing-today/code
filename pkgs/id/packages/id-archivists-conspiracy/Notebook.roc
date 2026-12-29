import Case

## A checkpoint for local, partially completed deductions.
Notebook := {}.{
    Snapshot := { rows : List(Case.Assignment), solved : Bool }.{}
    Failure := [Invalid].{}

    ## Each pair is room then object, ordered by Mara, Orin, Rhea.
    ## Wrong unfinished hypotheses are legitimate; false completions are not.
    save : Snapshot -> Try(Str, Failure)
    save = |state| {
        if !unique(state.rows) or (state.solved and !solved_grid(state.rows)) { Err(Failure.Invalid) }
        else {
            pairs = List.map(["m", "o", "r"], |who| List.fold(state.rows, "--", |found, row|
                if person_code(row.person) == who {
                    Str.join_with([room_code(row.room), object_code(row.item)], "")
                } else { found }))
            flag = if state.solved { "1" } else { "0" }
            Ok(Str.join_with(["AC1", "folio", Str.join_with(pairs, ","), flag], ":"))
        }
    }

    load : Str -> Try(Snapshot, Failure)
    load = |token| {
        if List.len(Str.to_utf8(token)) != 20 { Err(Failure.Invalid) }
        else { match Str.split_on(token, ":") {
            ["AC1", "folio", encoded, flag] => match Str.split_on(encoded, ",") {
                [m, o, r] => match (pair(m, Case.Person.Mara), pair(o, Case.Person.Orin), pair(r, Case.Person.Rhea)) {
                    (Ok(first), Ok(second), Ok(third)) => {
                        state : Snapshot
                        state = { rows: List.concat(List.concat(first, second), third), solved: flag == "1" }
                        match save(state) {
                            Ok(canonical) => if canonical == token { Ok(state) } else { Err(Failure.Invalid) }
                            Err(reason) => Err(reason)
                        }
                    }
                    _ => Err(Failure.Invalid)
                }
                _ => Err(Failure.Invalid)
            }
            _ => Err(Failure.Invalid)
        } }
    }
}

unique : List(Case.Assignment) -> Bool
unique = |rows| {
    size = List.len(rows)
    if size > 3 { Bool.False }
    else {
        people = List.fold(rows, Dict.empty(), |seen, row| Dict.insert(seen, person_code(row.person), Bool.True))
        rooms = List.fold(rows, Dict.empty(), |seen, row| Dict.insert(seen, room_code(row.room), Bool.True))
        objects = List.fold(rows, Dict.empty(), |seen, row| Dict.insert(seen, object_code(row.item), Bool.True))
        Dict.len(people) == size and Dict.len(rooms) == size and Dict.len(objects) == size
    }
}

solved_grid : List(Case.Assignment) -> Bool
solved_grid = |rows| match Case.submit(rows) {
    Ok(_) => Bool.True
    Err(_) => Bool.False
}

person_code : Case.Person -> Str
person_code = |person| match person {
    Case.Person.Mara => "m"
    Case.Person.Orin => "o"
    Case.Person.Rhea => "r"
}

room_code : Case.Room -> Str
room_code = |room| match room {
    Case.Room.Dock => "d"
    Case.Room.Loft => "l"
    Case.Room.Gallery => "g"
}

object_code : Case.Object -> Str
object_code = |item| match item {
    Case.Object.Key => "k"
    Case.Object.Note => "n"
    Case.Object.Ribbon => "r"
}

pair : Str, Case.Person -> Try(List(Case.Assignment), Notebook.Failure)
pair = |encoded, person| match Str.to_utf8(encoded) {
    [45, 45] => Ok([])
    [a, b] => {
        room = match a {
            100 => Ok(Case.Room.Dock)
            108 => Ok(Case.Room.Loft)
            103 => Ok(Case.Room.Gallery)
            _ => Err(Notebook.Failure.Invalid)
        }
        item = match b {
            107 => Ok(Case.Object.Key)
            110 => Ok(Case.Object.Note)
            114 => Ok(Case.Object.Ribbon)
            _ => Err(Notebook.Failure.Invalid)
        }
        match (room, item) {
            (Ok(actual_room), Ok(actual_item)) => {
                row : Case.Assignment
                row = { person, room: actual_room, item: actual_item }
                Ok([row])
            }
            _ => Err(Notebook.Failure.Invalid)
        }
    }
    _ => Err(Notebook.Failure.Invalid)
}
