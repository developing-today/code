import ledger.Ledger

Consumer := {}.{}

start = Ledger.start({})
one = Ledger.assign(start, 0, 2) ?? start
two = Ledger.assign(one, 1, 0) ?? start
three = Ledger.assign(two, 2, 3) ?? start
all = Ledger.assign(three, 3, 1) ?? start
done = Ledger.submit(all) ?? start

expect List.len(Ledger.journal) == 4 and List.len(Ledger.meanings) == 4
expect match start.guesses {
    [4, 4, 4, 4] => Bool.True
    _ => Bool.False
}
expect match Ledger.submit(start) {
    Err(Ledger.Failure.Incomplete) => Bool.True
    _ => Bool.False
}
expect match Ledger.assign(one, 1, 2) {
    Err(Ledger.Failure.UsedMeaning) => Bool.True
    _ => Bool.False
}
expect match Ledger.assign(one, 0, 2) {
    Ok(_) => Bool.True
    _ => Bool.False
}
expect match Ledger.assign(one, 4, 2) {
    Err(Ledger.Failure.UnknownGlyph) => Bool.True
    _ => Bool.False
}
expect match Ledger.assign(one, 0, 4) {
    Err(Ledger.Failure.UnknownMeaning) => Bool.True
    _ => Bool.False
}
expect {
    empty = Ledger.clear(one, 0) ?? one
    match Ledger.assign(empty, 3, 2) {
        Ok(_) => Bool.True
        _ => Bool.False
    }
}
expect match Ledger.clear(one, 4) {
    Err(Ledger.Failure.UnknownGlyph) => Bool.True
    _ => Bool.False
}
expect {
    wrong : Ledger.State
    wrong = { guesses: [1, 0, 2, 3], solved: Bool.False }
    match Ledger.submit(wrong) {
        Err(Ledger.Failure.Wrong) => Bool.True
        _ => Bool.False
    }
}
expect done.solved
expect match Ledger.assign(done, 0, 3) {
    Err(Ledger.Failure.Finished) => Bool.True
    _ => Bool.False
}
expect match Ledger.clear(done, 0) {
    Err(Ledger.Failure.Finished) => Bool.True
    _ => Bool.False
}
expect {
    duplicate : Ledger.State
    duplicate = { guesses: [0, 0, 4, 4], solved: Bool.False }
    match Ledger.submit(duplicate) {
        Err(Ledger.Failure.BadState) => Bool.True
        _ => Bool.False
    }
}

observatory : Ledger.State
observatory = { guesses: [1, 3, 0, 2], solved: Bool.False }

expect List.len(Ledger.journal_for(Ledger.Edition.Garden)) == 4
expect List.len(Ledger.journal_for(Ledger.Edition.Observatory)) == 4
expect match List.get(Ledger.journal_for(Ledger.Edition.Observatory), 0) {
    Ok(entry) => match entry.glyphs {
        [2, 1] => Bool.True
        _ => Bool.False
    }
    _ => Bool.False
}
expect (Ledger.submit_for(Ledger.Edition.Observatory, observatory) ?? start).solved
expect match Ledger.submit_for(Ledger.Edition.Observatory, all) {
    Err(Ledger.Failure.Wrong) => Bool.True
    _ => Bool.False
}
expect match Ledger.submit(observatory) {
    Err(Ledger.Failure.Wrong) => Bool.True
    _ => Bool.False
}
expect match Ledger.submit_for(Ledger.Edition.Observatory, start) {
    Err(Ledger.Failure.Incomplete) => Bool.True
    _ => Bool.False
}
expect (Ledger.submit_for(Ledger.Edition.Garden, all) ?? start).solved

rejected : Str -> Bool
rejected = |token| match Ledger.restore(token) {
    Err(_) => Bool.True
    Ok(_) => Bool.False
}

expect (Ledger.snapshot(Ledger.Edition.Garden, start) ?? "") == "LL1:G:4444:0"
expect (Ledger.snapshot(Ledger.Edition.Garden, one) ?? "") == "LL1:G:2444:0"
expect (Ledger.snapshot(Ledger.Edition.Garden, all) ?? "") == "LL1:G:2031:0"
expect (Ledger.snapshot(Ledger.Edition.Garden, done) ?? "") == "LL1:G:2031:1"
expect {
    solved = Ledger.submit_for(Ledger.Edition.Observatory, observatory) ?? start
    (Ledger.snapshot(Ledger.Edition.Observatory, solved) ?? "") == "LL1:O:1302:1"
}
expect match Ledger.restore("LL1:O:1344:0") {
    Ok(saved) => (Ledger.snapshot(saved.edition, saved.state) ?? "") == "LL1:O:1344:0"
    _ => Bool.False
}
expect match Ledger.restore("LL1:G:2031:0") {
    Ok(saved) => !saved.state.solved and (Ledger.submit_for(saved.edition, saved.state) ?? start).solved
    _ => Bool.False
}
expect match Ledger.restore("LL1:G:2031:1") {
    Ok(saved) => saved.state.solved
    _ => Bool.False
}
expect rejected("LL2:G:4444:0") and rejected("LL1:X:4444:0") and rejected("LL1:G:4444:2")
expect rejected("LL1:G:0440:0") and rejected("LL1:G:0445:0") and rejected("LL1:G:444:0")
expect rejected("LL1:G:4444:1") and rejected("LL1:O:2031:1") and rejected("LL1:O:1302:1 ")
expect match Ledger.snapshot(Ledger.Edition.Observatory, done) {
    Err(_) => Bool.True
    Ok(_) => Bool.False
}
