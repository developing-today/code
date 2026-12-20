## The Missing Folio: deduce who was in each room and what each carried.
Case := {}.{
    Person := [Mara, Orin, Rhea].{}
    Room := [Dock, Loft, Gallery].{}
    Object := [Key, Note, Ribbon].{}
    Assignment := { person : Person, room : Room, item : Object }.{}
    Evidence := { id : Str, text : Str }.{}
    Failure := [IncompleteGrid, Contradiction(Str)].{}

    evidence : List(Evidence)
    evidence = [
        { id: "watch", text: "The night watch saw Mara in the loft when the folio vanished." },
        { id: "register", text: "Orin checked the gallery register later, but was not on the dock when it happened." },
        { id: "ribbon", text: "A dock worker recalls that the person on the dock carried the ribbon." },
        { id: "key", text: "The keykeeper saw Orin carrying the archive key when the alarm sounded." },
    ]

    ## Require a one-to-one assignment before validating each fact in
    ## notebook order. Only the conflicting evidence ID is returned.
    submit : List(Assignment) -> Try({}, Failure)
    submit = |rows| {
        if List.len(rows) != 3 { Err(Failure.IncompleteGrid) }
        else {
            people = List.fold(rows, Dict.empty(), |seen, row| Dict.insert(seen, person_code(row.person), Bool.True))
            rooms = List.fold(rows, Dict.empty(), |seen, row| Dict.insert(seen, room_code(row.room), Bool.True))
            objects = List.fold(rows, Dict.empty(), |seen, row| Dict.insert(seen, object_code(row.item), Bool.True))
            if Dict.len(people) != 3 or Dict.len(rooms) != 3 or Dict.len(objects) != 3 { Err(Failure.IncompleteGrid) }
            else if !List.any(rows, |row| person_code(row.person) == 0 and room_code(row.room) == 1) {
                Err(Failure.Contradiction("watch"))
            } else if List.any(rows, |row| person_code(row.person) == 1 and room_code(row.room) == 0) {
                Err(Failure.Contradiction("register"))
            } else if !List.any(rows, |row| room_code(row.room) == 0 and object_code(row.item) == 2) {
                Err(Failure.Contradiction("ribbon"))
            } else if !List.any(rows, |row| person_code(row.person) == 1 and object_code(row.item) == 0) {
                Err(Failure.Contradiction("key"))
            } else { Ok({}) }
        }
    }
}

person_code : Case.Person -> U64
person_code = |person| match person {
    Case.Person.Mara => 0
    Case.Person.Orin => 1
    Case.Person.Rhea => 2
}

room_code : Case.Room -> U64
room_code = |room| match room {
    Case.Room.Dock => 0
    Case.Room.Loft => 1
    Case.Room.Gallery => 2
}

object_code : Case.Object -> U64
object_code = |item| match item {
    Case.Object.Key => 0
    Case.Object.Note => 1
    Case.Object.Ribbon => 2
}
