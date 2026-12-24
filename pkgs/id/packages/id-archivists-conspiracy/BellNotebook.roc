import Bell

## A checkpoint for local, partially completed deductions.
BellNotebook := {}.{
    Snapshot := { rows : List(Bell.Assignment), solved : Bool }.{}
    Failure := [Invalid].{}

    ## Each pair is watch then object, ordered by Edda, Faris, Lio, Uma.
    ## Wrong unfinished hypotheses are legitimate; false completions are not.
    save : Snapshot -> Try(Str, Failure)
    save = |state| {
        if !unique(state.rows) or (state.solved and !solved_grid(state.rows)) { Err(Failure.Invalid) }
        else {
            pairs = List.map(["e", "f", "l", "u"], |who| List.fold(state.rows, "--", |found, row|
                if person_code(row.person) == who {
                    Str.join_with([watch_code(row.watch), object_code(row.item)], "")
                } else { found }))
            flag = if state.solved { "1" } else { "0" }
            Ok(Str.join_with(["AC1", "bell", Str.join_with(pairs, ","), flag], ":"))
        }
    }

    load : Str -> Try(Snapshot, Failure)
    load = |token| {
        if List.len(Str.to_utf8(token)) != 22 { Err(Failure.Invalid) }
        else { match Str.split_on(token, ":") {
            ["AC1", "bell", encoded, flag] => match Str.split_on(encoded, ",") {
                [i, n, s, t] => match (pair(i, Bell.Person.Edda), pair(n, Bell.Person.Faris), pair(s, Bell.Person.Lio), pair(t, Bell.Person.Uma)) {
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

unique : List(Bell.Assignment) -> Bool
unique = |rows| {
    size = List.len(rows)
    if size > 4 { Bool.False }
    else {
        people = List.fold(rows, Dict.empty(), |seen, row| Dict.insert(seen, person_code(row.person), Bool.True))
        watchs = List.fold(rows, Dict.empty(), |seen, row| Dict.insert(seen, watch_code(row.watch), Bool.True))
        objects = List.fold(rows, Dict.empty(), |seen, row| Dict.insert(seen, object_code(row.item), Bool.True))
        Dict.len(people) == size and Dict.len(watchs) == size and Dict.len(objects) == size
    }
}

solved_grid : List(Bell.Assignment) -> Bool
solved_grid = |rows| match Bell.submit(rows) {
    Ok(_) => Bool.True
    Err(_) => Bool.False
}

person_code : Bell.Person -> Str
person_code = |person| match person {
    Bell.Person.Edda => "e"
    Bell.Person.Faris => "f"
    Bell.Person.Lio => "l"
    Bell.Person.Uma => "u"
}

watch_code : Bell.Watch -> Str
watch_code = |watch| match watch {
    Bell.Watch.Dawn => "d"
    Bell.Watch.Midday => "m"
    Bell.Watch.Dusk => "u"
    Bell.Watch.Midnight => "n"
}

object_code : Bell.Object -> Str
object_code = |item| match item {
    Bell.Object.Compass => "c"
    Bell.Object.Quill => "q"
    Bell.Object.BellClapper => "b"
    Bell.Object.Ledger => "l"
}

pair : Str, Bell.Person -> Try(List(Bell.Assignment), BellNotebook.Failure)
pair = |encoded, person| match Str.to_utf8(encoded) {
    [45, 45] => Ok([])
    [a, b] => {
        watch = match a {
            100 => Ok(Bell.Watch.Dawn)
            109 => Ok(Bell.Watch.Midday)
            117 => Ok(Bell.Watch.Dusk)
            110 => Ok(Bell.Watch.Midnight)
            _ => Err(BellNotebook.Failure.Invalid)
        }
        item = match b {
            99 => Ok(Bell.Object.Compass)
            113 => Ok(Bell.Object.Quill)
            98 => Ok(Bell.Object.BellClapper)
            108 => Ok(Bell.Object.Ledger)
            _ => Err(BellNotebook.Failure.Invalid)
        }
        match (watch, item) {
            (Ok(actual_watch), Ok(actual_item)) => {
                row : Bell.Assignment
                row = { person, watch: actual_watch, item: actual_item }
                Ok([row])
            }
            _ => Err(BellNotebook.Failure.Invalid)
        }
    }
    _ => Err(BellNotebook.Failure.Invalid)
}
