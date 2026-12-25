import deduction.Bell

BellConsumer := {}.{}

edda : Bell.Assignment
edda = { person: Bell.Person.Edda, watch: Bell.Watch.Dawn, item: Bell.Object.Compass }
faris : Bell.Assignment
faris = { person: Bell.Person.Faris, watch: Bell.Watch.Midday, item: Bell.Object.Quill }
lio : Bell.Assignment
lio = { person: Bell.Person.Lio, watch: Bell.Watch.Dusk, item: Bell.Object.BellClapper }
uma : Bell.Assignment
uma = { person: Bell.Person.Uma, watch: Bell.Watch.Midnight, item: Bell.Object.Ledger }

expect match (Bell.submit([edda, faris, lio, uma]), Bell.submit([uma, lio, faris, edda])) {
    (Ok(_), Ok(_)) => Bool.True
    _ => Bool.False
}

expect match (Bell.submit([edda, faris, lio]), Bell.submit([edda, faris, lio, { ..uma, watch: Bell.Watch.Dawn }]),
    Bell.submit([edda, faris, lio, { ..uma, item: Bell.Object.Compass }]),
    Bell.submit([edda, faris, lio, { ..uma, person: Bell.Person.Edda }])) {
    (Err(Bell.Failure.IncompleteGrid), Err(Bell.Failure.IncompleteGrid),
     Err(Bell.Failure.IncompleteGrid), Err(Bell.Failure.IncompleteGrid)) => Bool.True
    _ => Bool.False
}

expect match Bell.submit([edda, faris, { ..lio, watch: Bell.Watch.Midnight }, { ..uma, watch: Bell.Watch.Dusk }]) {
    Err(Bell.Failure.Contradiction("midnight")) => Bool.True
    _ => Bool.False
}

expect match Bell.submit([edda, { ..faris, watch: Bell.Watch.Dusk }, { ..lio, watch: Bell.Watch.Midday }, uma]) {
    Err(Bell.Failure.Contradiction("relief")) => Bool.True
    _ => Bool.False
}

expect match Bell.submit([{ ..edda, watch: Bell.Watch.Midday }, { ..faris, watch: Bell.Watch.Dawn }, lio, uma]) {
    Err(Bell.Failure.Contradiction("handover")) => Bool.True
    _ => Bool.False
}

expect match (
    Bell.submit([edda, faris, { ..lio, item: Bell.Object.Ledger }, { ..uma, item: Bell.Object.BellClapper }]),
    Bell.submit([{ ..edda, item: Bell.Object.Quill }, { ..faris, item: Bell.Object.Compass }, lio, uma]),
    Bell.submit([edda, { ..faris, item: Bell.Object.BellClapper }, { ..lio, item: Bell.Object.Quill }, uma])) {
    (Err(Bell.Failure.Contradiction("ledger")), Err(Bell.Failure.Contradiction("compass")),
     Err(Bell.Failure.Contradiction("clapper"))) => Bool.True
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

watch : U64 -> Bell.Watch
watch = |n| List.get([Bell.Watch.Dawn, Bell.Watch.Midday, Bell.Watch.Dusk, Bell.Watch.Midnight], n) ?? Bell.Watch.Dawn

item : U64 -> Bell.Object
item = |n| List.get([Bell.Object.Compass, Bell.Object.Quill, Bell.Object.BellClapper, Bell.Object.Ledger], n) ?? Bell.Object.Compass

expect {
    found = List.fold(permutations, 0.U64, |total, (a,b,c,d)| {
        List.fold(permutations, total, |count, (w,x,y,z)| {
            proposal = [{ ..edda, watch: watch(a), item: item(w) }, { ..faris, watch: watch(b), item: item(x) },
                { ..lio, watch: watch(c), item: item(y) }, { ..uma, watch: watch(d), item: item(z) }]
            match Bell.submit(proposal) {
                Ok(_) => count + 1
                Err(_) => count
            }
        })
    })
    List.len(permutations) == 24 and found == 1 and List.len(Bell.evidence) == 6
}

expect match Bell.chronology([]) {
    Ok([{watch: Bell.Watch.Dawn, hypotheses: []}, {watch: Bell.Watch.Midday, hypotheses: []},
        {watch: Bell.Watch.Dusk, hypotheses: []}, {watch: Bell.Watch.Midnight, hypotheses: []}]) => Bool.True
    _ => Bool.False
}

expect match Bell.chronology([uma, { ..edda, item: Bell.Object.Quill }]) {
    Ok([{watch: Bell.Watch.Dawn, hypotheses: [{person: Bell.Person.Edda, item: Bell.Object.Quill, ..}]},
        {watch: Bell.Watch.Midday, hypotheses: []}, {watch: Bell.Watch.Dusk, hypotheses: []},
        {watch: Bell.Watch.Midnight, hypotheses: [{person: Bell.Person.Uma, item: Bell.Object.Ledger, ..}]}]) => Bool.True
    _ => Bool.False
}

expect match Bell.chronology([lio, faris, uma, edda]) {
    Ok(entries) => List.map(entries, |entry| List.len(entry.hypotheses)) == [1.U64, 1, 1, 1]
    _ => Bool.False
}

expect match (
    Bell.chronology([edda, edda]),
    Bell.chronology([edda, { ..faris, watch: Bell.Watch.Dawn }]),
    Bell.chronology([edda, { ..faris, item: Bell.Object.Compass }])) {
    (Err(Bell.Failure.IncompleteGrid), Err(Bell.Failure.IncompleteGrid), Err(Bell.Failure.IncompleteGrid)) => Bool.True
    _ => Bool.False
}
