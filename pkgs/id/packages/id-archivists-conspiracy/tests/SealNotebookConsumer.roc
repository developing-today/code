import deduction.Seal
import deduction.SealNotebook

SealNotebookConsumer := {}.{}

expect match SealNotebook.load("AC1:seal:--,--,--,--:0") {
    Ok(snapshot) => !snapshot.solved and List.len(snapshot.rows) == 0
    _ => Bool.False
}

expect match SealNotebook.load("AC1:seal:vm,rs,al,cc:1") {
    Ok(snapshot) => snapshot.solved and (match Seal.submit(snapshot.rows) {
        Ok(_) => Bool.True
        _ => Bool.False
    })
    _ => Bool.False
}

expect match SealNotebook.load("AC1:seal:--,as,--,cl:0") {
    Ok(snapshot) => !snapshot.solved and List.len(snapshot.rows) == 2
    _ => Bool.False
}

expect List.all([
    "AC1:folio:ln,gk,dr:1", "AC1:seal:vm,as,rl,cc:1",
    "AC1:seal:vm,rs,al,cc:2", "AC1:seal:vm,vs,--,--:0",
    "AC1:seal:vm,rm,--,--:0", "AC1:seal:v-,--,--,--:0",
], |token| match SealNotebook.load(token) {
    Err(SealNotebook.Failure.Invalid) => Bool.True
    _ => Bool.False
})

expect match SealNotebook.load("AC1:seal:vm,rs,al,cc:1") {
    Ok(snapshot) => {
        reversed : SealNotebook.Snapshot
        reversed = { rows: List.fold(snapshot.rows, [], |acc, row| List.prepend(acc, row)), solved: Bool.True }
        match SealNotebook.save(reversed) {
            Ok("AC1:seal:vm,rs,al,cc:1") => Bool.True
            _ => Bool.False
        }
    }
    _ => Bool.False
}

expect {
    ivo : Seal.Assignment
    ivo = { person: Seal.Person.Ivo, room: Seal.Room.Vault, item: Seal.Object.Map }
    duplicate : SealNotebook.Snapshot
    duplicate = { rows: [ivo, ivo], solved: Bool.False }
    match SealNotebook.save(duplicate) {
        Err(SealNotebook.Failure.Invalid) => Bool.True
        _ => Bool.False
    }
}
