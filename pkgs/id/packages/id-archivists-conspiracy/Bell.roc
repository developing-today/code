import Case

## The Bell at Midnight uses before/after clues over four ordered watches.
Bell := {}.{
    Person := [Edda, Faris, Lio, Uma].{}
    Watch := [Dawn, Midday, Dusk, Midnight].{}
    Object := [Compass, Quill, BellClapper, Ledger].{}
    Assignment := { person : Person, watch : Watch, item : Object }.{}
    Failure := [IncompleteGrid, Contradiction(Str)].{}
    Entry := { watch : Watch, hypotheses : List(Assignment) }.{}

    ## Project the player's notebook into watch order without checking the solution.
    ## Empty watches remain explicit; duplicate assignments are ambiguous.
    chronology : List(Assignment) -> Try(List(Entry), Failure)
    chronology = |rows| {
        size = List.len(rows)
        if size > 4 { Err(Failure.IncompleteGrid) }
        else {
            people = List.fold(rows, Dict.empty(), |seen, row| Dict.insert(seen, person_code(row.person), Bool.True))
            watches = List.fold(rows, Dict.empty(), |seen, row| Dict.insert(seen, watch_code(row.watch), Bool.True))
            items = List.fold(rows, Dict.empty(), |seen, row| Dict.insert(seen, item_code(row.item), Bool.True))
            if Dict.len(people) != size or Dict.len(watches) != size or Dict.len(items) != size { Err(Failure.IncompleteGrid) }
            else {
                entries : List(Entry)
                entries = List.map([Watch.Dawn, Watch.Midday, Watch.Dusk, Watch.Midnight], |watch| {
                    hypotheses = List.keep_if(rows, |row| watch_code(row.watch) == watch_code(watch))
                    { watch, hypotheses }
                })
                Ok(entries)
            }
        }
    }

    evidence : List(Case.Evidence)
    evidence = [
        { id: "midnight", text: "The midnight watcher was Uma." },
        { id: "relief", text: "Uma relieved Lio on the very next watch." },
        { id: "handover", text: "Faris took the watch immediately after Edda." },
        { id: "ledger", text: "Uma carried the ledger." },
        { id: "compass", text: "The compass was seen on a watch earlier than the quill." },
        { id: "clapper", text: "The quill was seen on a watch earlier than the missing bell clapper." },
    ]

    submit : List(Assignment) -> Try({}, Failure)
    submit = |rows| {
        if List.len(rows) != 4 { Err(Failure.IncompleteGrid) }
        else {
            people = List.fold(rows, Dict.empty(), |seen, row| Dict.insert(seen, person_code(row.person), watch_code(row.watch)))
            items = List.fold(rows, Dict.empty(), |seen, row| Dict.insert(seen, item_code(row.item), watch_code(row.watch)))
            watches = List.fold(rows, Dict.empty(), |seen, row| Dict.insert(seen, watch_code(row.watch), Bool.True))
            if Dict.len(people) != 4 or Dict.len(items) != 4 or Dict.len(watches) != 4 { Err(Failure.IncompleteGrid) }
            else {
                edda = Dict.get(people, 0) ?? 0
                faris = Dict.get(people, 1) ?? 0
                lio = Dict.get(people, 2) ?? 0
                uma = Dict.get(people, 3) ?? 0
                compass = Dict.get(items, 0) ?? 0
                quill = Dict.get(items, 1) ?? 0
                clapper = Dict.get(items, 2) ?? 0
                ledger = Dict.get(items, 3) ?? 0
                if uma != 3 { Err(Failure.Contradiction("midnight")) }
                else if lio + 1 != uma { Err(Failure.Contradiction("relief")) }
                else if edda + 1 != faris { Err(Failure.Contradiction("handover")) }
                else if uma != ledger { Err(Failure.Contradiction("ledger")) }
                else if compass >= quill { Err(Failure.Contradiction("compass")) }
                else if quill >= clapper { Err(Failure.Contradiction("clapper")) }
                else { Ok({}) }
            }
        }
    }
}

person_code : Bell.Person -> U64
person_code = |person| match person {
    Bell.Person.Edda => 0
    Bell.Person.Faris => 1
    Bell.Person.Lio => 2
    Bell.Person.Uma => 3
}

watch_code : Bell.Watch -> U64
watch_code = |watch| match watch {
    Bell.Watch.Dawn => 0
    Bell.Watch.Midday => 1
    Bell.Watch.Dusk => 2
    Bell.Watch.Midnight => 3
}

item_code : Bell.Object -> U64
item_code = |item| match item {
    Bell.Object.Compass => 0
    Bell.Object.Quill => 1
    Bell.Object.BellClapper => 2
    Bell.Object.Ledger => 3
}
