## A four-glyph language puzzle driven by observations in a fictional journal.
Ledger := {}.{
    Edition := [Garden, Observatory].{}
    State := { guesses : List(U8), solved : Bool }.{}
    Checkpoint := { edition : Edition, state : State }.{}
    Entry := { glyphs : List(U8), note : Str }.{}
    Failure := [UnknownGlyph, UnknownMeaning, UsedMeaning, BadState, Finished, Incomplete, Wrong].{}

    meanings : List(Str)
    meanings = ["seed", "sun", "water", "grow"]

    journal : List(Entry)
    journal = journal_for(Edition.Garden)

    journal_for : Edition -> List(Entry)
    journal_for = |edition| match edition {
        Edition.Garden => [
            { glyphs: [0], note: "This mark is painted on the cistern and on buckets filled by the well." },
            { glyphs: [1], note: "This mark appears beside drawings of small kernels and on the gardener's sowing pouch." },
            { glyphs: [3], note: "This mark is carved above an east-facing window beside a picture of a rising disk." },
            { glyphs: [1, 2], note: "A panel with these two marks shows a kernel becoming a taller plant." },
        ]
        Edition.Observatory => [
            { glyphs: [2, 1], note: "On a sequence of plates, the first mark labels a buried kernel and the second labels the stem as it increases in height." },
            { glyphs: [0, 2], note: "A drawer at the east window pairs the first mark with the daylight dial and the second with a packet of kernels." },
            { glyphs: [3, 1], note: "The caretaker annotates these marks when something poured from a jug helps a seedling increase in height." },
            { glyphs: [0, 3], note: "An irrigation sketch sets a disk high over the channel. The two marks sit above the bright sky disk and beside the stream, respectively." },
        ]
    }

    start : {} -> State
    start = |_| { guesses: [4, 4, 4, 4], solved: Bool.False }

    ## Glyph indices refer to the journal. Meaning indices refer to meanings.
    assign : State, U64, U8 -> Try(State, Failure)
    assign = |state, glyph, meaning| {
        if state.solved { Err(Failure.Finished) }
        else if !valid(state.guesses) { Err(Failure.BadState) }
        else if glyph >= 4 { Err(Failure.UnknownGlyph) }
        else if meaning >= 4 { Err(Failure.UnknownMeaning) }
        else {
            next = replace(state.guesses, glyph, meaning)
            if valid(next) { Ok({ ..state, guesses: next }) } else { Err(Failure.UsedMeaning) }
        }
    }

    clear : State, U64 -> Try(State, Failure)
    clear = |state, glyph| {
        if state.solved { Err(Failure.Finished) }
        else if !valid(state.guesses) { Err(Failure.BadState) }
        else if glyph >= 4 { Err(Failure.UnknownGlyph) }
        else { Ok({ ..state, guesses: replace(state.guesses, glyph, 4) }) }
    }

    ## Check the complete assignment without leaking hints for individual marks.
    submit : State -> Try(State, Failure)
    submit = |state| submit_for(Edition.Garden, state)

    ## The host chooses the active edition and keeps its guesses separate.
    submit_for : Edition, State -> Try(State, Failure)
    submit_for = |edition, state| {
        if state.solved { Err(Failure.Finished) }
        else if !valid(state.guesses) { Err(Failure.BadState) }
        else if List.any(state.guesses, |item| item == 4) { Err(Failure.Incomplete) }
        else { match (edition, state.guesses) {
            (Edition.Garden, [2, 0, 3, 1]) => Ok({ ..state, solved: Bool.True })
            (Edition.Observatory, [1, 3, 0, 2]) => Ok({ ..state, solved: Bool.True })
            _ => Err(Failure.Wrong)
        } }
    }

    ## Persist this edition only; an unsubmitted correct answer stays unconfirmed.
    snapshot : Edition, State -> Try(Str, [Invalid])
    snapshot = |edition, state| {
        if !valid(state.guesses) or (state.solved and !confirmed(edition, state)) { Err(Invalid) }
        else {
            code = match edition {
                Edition.Garden => "G"
                Edition.Observatory => "O"
            }
            slots = Str.join_with(List.map(state.guesses, slot_text), "")
            flag = if state.solved { "1" } else { "0" }
            Ok(Str.join_with(["LL1", code, slots, flag], ":"))
        }
    }

    restore : Str -> Try(Checkpoint, [Invalid])
    restore = |token| {
        if List.len(Str.to_utf8(token)) != 12 { Err(Invalid) }
        else { match Str.split_on(token, ":") {
            ["LL1", "G", slots, flag] => restore_edition(Edition.Garden, slots, flag)
            ["LL1", "O", slots, flag] => restore_edition(Edition.Observatory, slots, flag)
            _ => Err(Invalid)
        } }
    }

}

replace : List(U8), U64, U8 -> List(U8)
replace = |guesses, glyph, meaning| List.map_with_index(guesses, |current, i| if i == glyph { meaning } else { current })

valid : List(U8) -> Bool
valid = |guesses| {
    if List.len(guesses) != 4 or !List.all(guesses, |item| item <= 4) { Bool.False }
    else { List.all([0.U8, 1, 2, 3], |meaning| List.len(List.keep_if(guesses, |item| item == meaning)) <= 1) }
}

slot_text : U8 -> Str
slot_text = |slot| match slot {
    0 => "0"
    1 => "1"
    2 => "2"
    3 => "3"
    _ => "4"
}

confirmed : Ledger.Edition, Ledger.State -> Bool
confirmed = |edition, state| match Ledger.submit_for(edition, { ..state, solved: Bool.False }) {
    Ok(_) => Bool.True
    Err(_) => Bool.False
}

restore_edition : Ledger.Edition, Str, Str -> Try(Ledger.Checkpoint, [Invalid])
restore_edition = |edition, slots, flag| {
    bytes = Str.to_utf8(slots)
    if List.len(bytes) != 4 or !List.all(bytes, |byte| byte >= 48 and byte <= 52) or (flag != "0" and flag != "1") {
        Err(Invalid)
    } else {
        state : Ledger.State
        state = { guesses: List.map(bytes, |byte| byte - 48), solved: flag == "1" }
        if !valid(state.guesses) or (state.solved and !confirmed(edition, state)) { Err(Invalid) }
        else { Ok({ edition, state }) }
    }
}
