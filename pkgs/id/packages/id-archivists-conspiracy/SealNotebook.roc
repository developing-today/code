import Seal

## A checkpoint for local, partially completed deductions.
SealNotebook := {}.{
    Snapshot := { rows : List(Seal.Assignment), solved : Bool }.{}
    Failure := [Invalid].{}

    ## Each pair is room then object, ordered by Ivo, Nera, Sol, Tavi.
    ## Wrong unfinished hypotheses are legitimate; false completions are not.
    save : Snapshot -> Try(Str, Failure)
    save = |state| {
        if !unique(state.rows) or (state.solved and !solved_grid(state.rows)) { Err(Failure.Invalid) }
        else {
            pairs = List.map(["i", "n", "s", "t"], |who| List.fold(state.rows, "--", |found, row|
                if person_code(row.person) == who {
                    Str.join_with([room_code(row.room), object_code(row.item)], "")
                } else { found }))
            flag = if state.solved { "1" } else { "0" }
            Ok(Str.join_with(["AC1", "seal", Str.join_with(pairs, ","), flag], ":"))
        }
    }

    load : Str -> Try(Snapshot, Failure)
    load = |token| {
        if List.len(Str.to_utf8(token)) != 22 { Err(Failure.Invalid) }
        else { match Str.split_on(token, ":") {
            ["AC1", "seal", encoded, flag] => match Str.split_on(encoded, ",") {
                [i, n, s, t] => match (pair(i, Seal.Person.Ivo), pair(n, Seal.Person.Nera), pair(s, Seal.Person.Sol), pair(t, Seal.Person.Tavi)) {
                    (Ok(first), Ok(second), Ok(third), Ok(fourth)) => {
                        state : Snapshot
                        state = { rows: List.concat(List.concat(first, second), List.concat(third, fourth)), solved: flag == "1" }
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

unique : List(Seal.Assignment) -> Bool
unique = |rows| {
    size = List.len(rows)
    if size > 4 { Bool.False }
    else {
        people = List.fold(rows, Dict.empty(), |seen, row| Dict.insert(seen, person_code(row.person), Bool.True))
        rooms = List.fold(rows, Dict.empty(), |seen, row| Dict.insert(seen, room_code(row.room), Bool.True))
        objects = List.fold(rows, Dict.empty(), |seen, row| Dict.insert(seen, object_code(row.item), Bool.True))
        Dict.len(people) == size and Dict.len(rooms) == size and Dict.len(objects) == size
    }
}

solved_grid : List(Seal.Assignment) -> Bool
solved_grid = |rows| match Seal.submit(rows) {
    Ok(_) => Bool.True
    Err(_) => Bool.False
}

person_code : Seal.Person -> Str
person_code = |person| match person {
    Seal.Person.Ivo => "i"
    Seal.Person.Nera => "n"
    Seal.Person.Sol => "s"
    Seal.Person.Tavi => "t"
}

room_code : Seal.Room -> Str
room_code = |room| match room {
    Seal.Room.Vault => "v"
    Seal.Room.Roof => "r"
    Seal.Room.Archive => "a"
    Seal.Room.Cellar => "c"
}

object_code : Seal.Object -> Str
object_code = |item| match item {
    Seal.Object.Map => "m"
    Seal.Object.SealStamp => "s"
    Seal.Object.Lens => "l"
    Seal.Object.Chalk => "c"
}

pair : Str, Seal.Person -> Try(List(Seal.Assignment), SealNotebook.Failure)
pair = |encoded, person| match Str.to_utf8(encoded) {
    [45, 45] => Ok([])
    [a, b] => {
        room = match a {
            118 => Ok(Seal.Room.Vault)
            114 => Ok(Seal.Room.Roof)
            97 => Ok(Seal.Room.Archive)
            99 => Ok(Seal.Room.Cellar)
            _ => Err(SealNotebook.Failure.Invalid)
        }
        item = match b {
            109 => Ok(Seal.Object.Map)
            115 => Ok(Seal.Object.SealStamp)
            108 => Ok(Seal.Object.Lens)
            99 => Ok(Seal.Object.Chalk)
            _ => Err(SealNotebook.Failure.Invalid)
        }
        match (room, item) {
            (Ok(actual_room), Ok(actual_item)) => {
                row : Seal.Assignment
                row = { person, room: actual_room, item: actual_item }
                Ok([row])
            }
            _ => Err(SealNotebook.Failure.Invalid)
        }
    }
    _ => Err(SealNotebook.Failure.Invalid)
}
