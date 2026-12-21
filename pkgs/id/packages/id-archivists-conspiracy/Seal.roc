import Case

## The Misplaced Seal escalates from three to four witnesses and rooms.
Seal := {}.{
    Person := [Ivo, Nera, Sol, Tavi].{}
    Room := [Vault, Roof, Archive, Cellar].{}
    Object := [Lens, SealStamp, Map, Chalk].{}
    Assignment := { person : Person, room : Room, item : Object }.{}
    Failure := [IncompleteGrid, Contradiction(Str)].{}

    evidence : List(Case.Evidence)
    evidence = [
        { id: "roof-watch", text: "At the bell, the roof watch spoke to Nera on the roof." },
        { id: "tavi-route", text: "Tavi was neither in the vault nor in the archive when the bell sounded." },
        { id: "sol-note", text: "At that same bell, Sol was either in the archive or on the roof." },
        { id: "map-light", text: "The watcher saw the person in the vault holding the map." },
        { id: "chalk", text: "Tavi carried the chalk at the bell." },
        { id: "lens", text: "The witness saw that Nera was not carrying a lens." },
    ]

    submit : List(Assignment) -> Try({}, Failure)
    submit = |rows| {
        if List.len(rows) != 4 { Err(Failure.IncompleteGrid) }
        else {
            people = List.fold(rows, Dict.empty(), |seen, row| Dict.insert(seen, person_code(row.person), Bool.True))
            rooms = List.fold(rows, Dict.empty(), |seen, row| Dict.insert(seen, room_code(row.room), Bool.True))
            items = List.fold(rows, Dict.empty(), |seen, row| Dict.insert(seen, object_code(row.item), Bool.True))
            if Dict.len(people) != 4 or Dict.len(rooms) != 4 or Dict.len(items) != 4 { Err(Failure.IncompleteGrid) }
            else if !List.any(rows, |row| person_code(row.person) == 1 and room_code(row.room) == 1) {
                Err(Failure.Contradiction("roof-watch"))
            } else if List.any(rows, |row| person_code(row.person) == 3 and
                (room_code(row.room) == 0 or room_code(row.room) == 2)) {
                Err(Failure.Contradiction("tavi-route"))
            } else if !List.any(rows, |row| person_code(row.person) == 2 and
                (room_code(row.room) == 1 or room_code(row.room) == 2)) {
                Err(Failure.Contradiction("sol-note"))
            } else if !List.any(rows, |row| room_code(row.room) == 0 and object_code(row.item) == 2) {
                Err(Failure.Contradiction("map-light"))
            } else if !List.any(rows, |row| person_code(row.person) == 3 and object_code(row.item) == 3) {
                Err(Failure.Contradiction("chalk"))
            } else if List.any(rows, |row| person_code(row.person) == 1 and object_code(row.item) == 0) {
                Err(Failure.Contradiction("lens"))
            } else { Ok({}) }
        }
    }
}

person_code : Seal.Person -> U64
person_code = |person| match person {
    Seal.Person.Ivo => 0
    Seal.Person.Nera => 1
    Seal.Person.Sol => 2
    Seal.Person.Tavi => 3
}

room_code : Seal.Room -> U64
room_code = |room| match room {
    Seal.Room.Vault => 0
    Seal.Room.Roof => 1
    Seal.Room.Archive => 2
    Seal.Room.Cellar => 3
}

object_code : Seal.Object -> U64
object_code = |item| match item {
    Seal.Object.Lens => 0
    Seal.Object.SealStamp => 1
    Seal.Object.Map => 2
    Seal.Object.Chalk => 3
}
