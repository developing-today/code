import deduction.Bell
import deduction.BellNotebook

BellNotebookConsumer := {}.{}

expect match BellNotebook.load("AC1:bell:--,--,--,--:0") {
    Ok(snapshot) => !snapshot.solved and List.len(snapshot.rows) == 0
    _ => Bool.False
}

expect match BellNotebook.load("AC1:bell:dc,mq,ub,nl:1") {
    Ok(snapshot) => snapshot.solved and (match Bell.submit(snapshot.rows) {
        Ok(_) => Bool.True
        _ => Bool.False
    })
    _ => Bool.False
}

expect match BellNotebook.load("AC1:bell:--,uq,--,nb:0") {
    Ok(snapshot) => !snapshot.solved and List.len(snapshot.rows) == 2
    _ => Bool.False
}

expect List.all([
    "AC1:folio:ln,gk,dr:1", "AC1:seal:vm,rs,al,cc:1", "AC1:bell:dq,mc,ub,nl:1",
    "AC1:bell:dc,mq,ub,nl:2", "AC1:bell:dc,dq,--,--:0",
    "AC1:bell:dc,mc,--,--:0", "AC1:bell:d-,--,--,--:0",
], |token| match BellNotebook.load(token) {
    Err(BellNotebook.Failure.Invalid) => Bool.True
    _ => Bool.False
})

expect match BellNotebook.load("AC1:bell:dc,mq,ub,nl:1") {
    Ok(snapshot) => {
        reversed : BellNotebook.Snapshot
        reversed = { rows: List.fold(snapshot.rows, [], |acc, row| List.prepend(acc, row)), solved: Bool.True }
        match BellNotebook.save(reversed) {
            Ok("AC1:bell:dc,mq,ub,nl:1") => Bool.True
            _ => Bool.False
        }
    }
    _ => Bool.False
}

expect {
    edda : Bell.Assignment
    edda = { person: Bell.Person.Edda, watch: Bell.Watch.Dawn, item: Bell.Object.Compass }
    duplicate : BellNotebook.Snapshot
    duplicate = { rows: [edda, edda], solved: Bool.False }
    match BellNotebook.save(duplicate) {
        Err(BellNotebook.Failure.Invalid) => Bool.True
        _ => Bool.False
    }
}
