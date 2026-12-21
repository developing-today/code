import deduction.Case

Consumer := {}.{}

mara : Case.Assignment
mara = { person: Case.Person.Mara, room: Case.Room.Loft, item: Case.Object.Note }
orin : Case.Assignment
orin = { person: Case.Person.Orin, room: Case.Room.Gallery, item: Case.Object.Key }
rhea : Case.Assignment
rhea = { person: Case.Person.Rhea, room: Case.Room.Dock, item: Case.Object.Ribbon }

expect match (Case.submit([mara, orin, rhea]), Case.submit([rhea, mara, orin])) {
    (Ok(_), Ok(_)) => Bool.True
    _ => Bool.False
}

expect match (Case.submit([mara, orin]), Case.submit([mara, orin, { ..rhea, room: Case.Room.Loft }]),
    Case.submit([mara, orin, { ..rhea, item: Case.Object.Note }]),
    Case.submit([mara, orin, { ..rhea, person: Case.Person.Orin }])) {
    (Err(Case.Failure.IncompleteGrid), Err(Case.Failure.IncompleteGrid),
        Err(Case.Failure.IncompleteGrid), Err(Case.Failure.IncompleteGrid)) => Bool.True
    _ => Bool.False
}

expect match Case.submit([{ ..mara, room: Case.Room.Gallery }, { ..orin, room: Case.Room.Loft }, rhea]) {
    Err(Case.Failure.Contradiction("watch")) => Bool.True
    _ => Bool.False
}

expect match Case.submit([mara, { ..orin, room: Case.Room.Dock }, { ..rhea, room: Case.Room.Gallery }]) {
    Err(Case.Failure.Contradiction("register")) => Bool.True
    _ => Bool.False
}

expect match Case.submit([mara, { ..orin, item: Case.Object.Ribbon }, { ..rhea, item: Case.Object.Key }]) {
    Err(Case.Failure.Contradiction("ribbon")) => Bool.True
    _ => Bool.False
}

expect match Case.submit([{ ..mara, item: Case.Object.Key }, { ..orin, item: Case.Object.Note }, rhea]) {
    Err(Case.Failure.Contradiction("key")) => Bool.True
    _ => Bool.False
}

expect {
    routes = [(Case.Room.Dock, Case.Room.Loft, Case.Room.Gallery),
        (Case.Room.Dock, Case.Room.Gallery, Case.Room.Loft),
        (Case.Room.Loft, Case.Room.Dock, Case.Room.Gallery),
        (Case.Room.Loft, Case.Room.Gallery, Case.Room.Dock),
        (Case.Room.Gallery, Case.Room.Dock, Case.Room.Loft),
        (Case.Room.Gallery, Case.Room.Loft, Case.Room.Dock)]
    objects = [(Case.Object.Key, Case.Object.Note, Case.Object.Ribbon),
        (Case.Object.Key, Case.Object.Ribbon, Case.Object.Note),
        (Case.Object.Note, Case.Object.Key, Case.Object.Ribbon),
        (Case.Object.Note, Case.Object.Ribbon, Case.Object.Key),
        (Case.Object.Ribbon, Case.Object.Key, Case.Object.Note),
        (Case.Object.Ribbon, Case.Object.Note, Case.Object.Key)]
    solved = List.fold(routes, 0.U64, |found, (a, b, c)| {
        List.fold(objects, found, |count, (x, y, z)| {
            match Case.submit([{ ..mara, room: a, item: x }, { ..orin, room: b, item: y }, { ..rhea, room: c, item: z }]) {
                Ok(_) => count + 1
                Err(_) => count
            }
        })
    })
    solved == 1 and List.map(Case.evidence, |clue| clue.id) == ["watch", "register", "ribbon", "key"]
}
