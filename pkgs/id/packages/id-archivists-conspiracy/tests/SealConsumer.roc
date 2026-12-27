# ABI.md drift audit (2026-12-26T20:13:28Z, base d48a93739a57): pure Roc package
# deduction tests (`deduction.Seal`); zero host FFI exports or Roc platform
# bindings. No drift against `pkgs/id/examples/roc-world/ABI.md`,
# `pkgs/id/examples/roc-web-wasm/ABI.md`, or
# `pkgs/id/examples/roc-stdio/platform.roc` (Refs #20792, Refs #20785).

import deduction.Seal

SealConsumer := {}.{}

ivo : Seal.Assignment
ivo = { person: Seal.Person.Ivo, room: Seal.Room.Vault, item: Seal.Object.Map }
nera : Seal.Assignment
nera = { person: Seal.Person.Nera, room: Seal.Room.Roof, item: Seal.Object.SealStamp }
sol : Seal.Assignment
sol = { person: Seal.Person.Sol, room: Seal.Room.Archive, item: Seal.Object.Lens }
tavi : Seal.Assignment
tavi = { person: Seal.Person.Tavi, room: Seal.Room.Cellar, item: Seal.Object.Chalk }

expect match (Seal.submit([ivo, nera, sol, tavi]), Seal.submit([tavi, sol, nera, ivo])) {
    (Ok(_), Ok(_)) => Bool.True
    _ => Bool.False
}

expect match (Seal.submit([ivo, nera, sol]), Seal.submit([ivo, nera, sol, { ..tavi, room: Seal.Room.Roof }]),
    Seal.submit([ivo, nera, sol, { ..tavi, item: Seal.Object.Map }])) {
    (Err(Seal.Failure.IncompleteGrid), Err(Seal.Failure.IncompleteGrid), Err(Seal.Failure.IncompleteGrid)) => Bool.True
    _ => Bool.False
}

expect match Seal.submit([{ ..ivo, room: Seal.Room.Roof }, { ..nera, room: Seal.Room.Vault }, sol, tavi]) {
    Err(Seal.Failure.Contradiction("roof-watch")) => Bool.True
    _ => Bool.False
}

expect match (Seal.submit([ivo, nera, { ..sol, room: Seal.Room.Cellar }, { ..tavi, room: Seal.Room.Archive }]),
    Seal.submit([{ ..ivo, room: Seal.Room.Archive }, nera, { ..sol, room: Seal.Room.Vault }, tavi])) {
    (Err(Seal.Failure.Contradiction("tavi-route")), Err(Seal.Failure.Contradiction("sol-note"))) => Bool.True
    _ => Bool.False
}

expect match (Seal.submit([{ ..ivo, item: Seal.Object.Lens }, nera, { ..sol, item: Seal.Object.Map }, tavi]),
    Seal.submit([ivo, nera, { ..sol, item: Seal.Object.Chalk }, { ..tavi, item: Seal.Object.Lens }])) {
    (Err(Seal.Failure.Contradiction("map-light")), Err(Seal.Failure.Contradiction("chalk"))) => Bool.True
    _ => Bool.False
}

expect match Seal.submit([ivo, { ..nera, item: Seal.Object.Lens }, { ..sol, item: Seal.Object.SealStamp }, tavi]) {
    Err(Seal.Failure.Contradiction("lens")) => Bool.True
    _ => Bool.False
}

permutations : List((U64, U64, U64, U64))
permutations = List.fold([0.U64, 1, 2, 3], [], |first, a|
    List.fold([0.U64, 1, 2, 3], first, |second, b|
        List.fold([0.U64, 1, 2, 3], second, |third, c|
            List.fold([0.U64, 1, 2, 3], third, |all, d|
                if a != b and a != c and a != d and b != c and b != d and c != d {
                    List.append(all, (a,b,c,d))
                } else { all }))))

room : U64 -> Seal.Room
room = |n| List.get([Seal.Room.Vault, Seal.Room.Roof, Seal.Room.Archive, Seal.Room.Cellar], n) ?? Seal.Room.Vault

item : U64 -> Seal.Object
item = |n| List.get([Seal.Object.Lens, Seal.Object.SealStamp, Seal.Object.Map, Seal.Object.Chalk], n) ?? Seal.Object.Lens

expect {
    found = List.fold(permutations, 0.U64, |total, (a,b,c,d)| {
        List.fold(permutations, total, |count, (w,x,y,z)| {
            proposal = [{ ..ivo, room: room(a), item: item(w) }, { ..nera, room: room(b), item: item(x) },
                { ..sol, room: room(c), item: item(y) }, { ..tavi, room: room(d), item: item(z) }]
            match Seal.submit(proposal) {
                Ok(_) => count + 1
                Err(_) => count
            }
        })
    })
    List.len(permutations) == 24 and found == 1 and List.len(Seal.evidence) == 6
}
