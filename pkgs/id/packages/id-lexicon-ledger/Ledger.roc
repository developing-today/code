## A four-glyph language puzzle driven by observations in a fictional journal.
Ledger := {}.{
    Edition := [Garden, Observatory].{}
    State := { guesses : List(U8), solved : Bool }.{}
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
}

replace : List(U8), U64, U8 -> List(U8)
replace = |guesses, glyph, meaning| List.map_with_index(guesses, |current, i| if i == glyph { meaning } else { current })

valid : List(U8) -> Bool
valid = |guesses| {
    if List.len(guesses) != 4 or !List.all(guesses, |item| item <= 4) { Bool.False }
    else { List.all([0.U8, 1, 2, 3], |meaning| List.len(List.keep_if(guesses, |item| item == meaning)) <= 1) }
}
