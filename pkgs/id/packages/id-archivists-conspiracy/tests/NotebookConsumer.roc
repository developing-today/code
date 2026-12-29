import deduction.Case
import deduction.Notebook

NotebookConsumer := {}.{}

mara : Case.Assignment
mara = { person: Case.Person.Mara, room: Case.Room.Loft, item: Case.Object.Note }
orin : Case.Assignment
orin = { person: Case.Person.Orin, room: Case.Room.Gallery, item: Case.Object.Key }
rhea : Case.Assignment
rhea = { person: Case.Person.Rhea, room: Case.Room.Dock, item: Case.Object.Ribbon }

expect match Notebook.load("AC1:folio:--,--,--:0") {
    Ok(snapshot) => !snapshot.solved and List.len(snapshot.rows) == 0
    _ => Bool.False
}

expect {
    partial : Notebook.Snapshot
    partial = { rows: [rhea, mara], solved: Bool.False }
    match Notebook.save(partial) {
        Ok("AC1:folio:ln,--,dr:0") => Bool.True
        _ => Bool.False
    }
}

expect match Notebook.load("AC1:folio:ln,gk,dr:1") {
    Ok(snapshot) => snapshot.solved and (match Case.submit(snapshot.rows) {
        Ok(_) => Bool.True
        _ => Bool.False
    })
    _ => Bool.False
}

expect match Notebook.load("AC1:folio:gn,lk,dr:0") {
    Ok(snapshot) => !snapshot.solved and (match Case.submit(snapshot.rows) {
        Err(Case.Failure.Contradiction("watch")) => Bool.True
        _ => Bool.False
    })
    _ => Bool.False
}

expect match (Notebook.load("AC1:folio:gn,lk,dr:1"), Notebook.load("AC1:folio:ln,lk,dr:0"),
    Notebook.load("AC1:folio:ln,gn,dr:0"), Notebook.load("AC2:folio:ln,gk,dr:1"),
    Notebook.load("AC1:folio:ln,gk,dr:2")) {
    (Err(Notebook.Failure.Invalid), Err(Notebook.Failure.Invalid), Err(Notebook.Failure.Invalid),
        Err(Notebook.Failure.Invalid), Err(Notebook.Failure.Invalid)) => Bool.True
    _ => Bool.False
}

expect {
    duplicate : Notebook.Snapshot
    duplicate = { rows: [mara, { ..orin, person: Case.Person.Mara }], solved: Bool.False }
    incomplete : Notebook.Snapshot
    incomplete = { rows: [mara], solved: Bool.True }
    match (Notebook.save(duplicate), Notebook.save(incomplete)) {
        (Err(Notebook.Failure.Invalid), Err(Notebook.Failure.Invalid)) => Bool.True
        _ => Bool.False
    }
}
