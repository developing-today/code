app [program] {
    pf: platform "../roc-stdio/platform.roc",
    lex: "../../packages/id-lexicon-ledger/package.roc",
}

import lex.Ledger

Model : { state : Ledger.State, reply : Str }

program = { init, update, view }

init : U64 -> Model
init = |_| { state: Ledger.start({}), reply: "Read the journal, then map each mark to a word. Type help." }

marks : List(Str)
marks = ["A", "B", "C", "D"]

label : U8 -> Str
label = |index| List.get(marks, U8.to_u64(index)) ?? "?"

word_id : Str -> Try(U8, [Unknown])
word_id = |word| List.fold([0.U8, 1, 2, 3], Err(Unknown), |found, i|
    match List.get(Ledger.meanings, U8.to_u64(i)) {
        Ok(name) => if name == word { Ok(i) } else { found }
        Err(_) => found
    })

mark_id : Str -> Try(U64, [Unknown])
mark_id = |mark| match mark {
    "A" => Ok(0)
    "B" => Ok(1)
    "C" => Ok(2)
    "D" => Ok(3)
    _ => Err(Unknown)
}

journal : Str
journal = Str.join_with(List.map(Ledger.journal, |entry| {
    names = Str.join_with(List.map(entry.glyphs, label), " ")
    Str.join_with([names, entry.note], ": ")
}), " / ")

update : Model, Str -> Model
update = |model, raw| match List.keep_if(Str.split_on(Str.trim(raw), " "), |word| word != "") {
    ["journal"] => { ..model, reply: journal }
    ["words"] => { ..model, reply: Str.join_with(Ledger.meanings, ", ") }
    ["help"] => { ..model, reply: "journal; words; set <A-D> <word>; clear <A-D>; submit; look; restart; quit." }
    ["look"] => { ..model, reply: "Current ledger." }
    ["restart"] => init(0)
    ["quit"] => { ..model, reply: "BYE lexicon-ledger" }
    ["submit"] => apply(model, Ledger.submit(model.state), "SOLVED: your journal agrees with every mark.")
    ["set", mark, word] => match (mark_id(mark), word_id(word)) {
        (Ok(i), Ok(w)) => apply(model, Ledger.assign(model.state, i, w), "Noted.")
        _ => { ..model, reply: "ERROR use a mark A-D and a word from words." }
    }
    ["clear", mark] => match mark_id(mark) {
        Ok(i) => apply(model, Ledger.clear(model.state, i), "Cleared.")
        Err(_) => { ..model, reply: "ERROR use a mark A-D." }
    }
    [] => model
    _ => { ..model, reply: "Unknown command. Type help." }
}

apply : Model, Try(Ledger.State, Ledger.Failure), Str -> Model
apply = |model, result, reply| match result {
    Ok(state) => { state, reply }
    Err(reason) => {
        message = match reason {
            Ledger.Failure.UsedMeaning => "That word is already assigned. Clear the other mark first."
            Ledger.Failure.Incomplete => "Assign all four marks first."
            Ledger.Failure.Wrong => "Not quite. Revisit the journal."
            Ledger.Failure.Finished => "This journal is solved. Restart to play again."
            _ => "ERROR invalid ledger command."
        }
        { ..model, reply: message }
    }
}

view : Model -> Str
view = |model| {
    status = if model.state.solved { "solved" } else { "reading" }
    cells = List.map_with_index(model.state.guesses, |item, i| {
        mark = List.get(marks, i) ?? "?"
        word = List.get(Ledger.meanings, U8.to_u64(item)) ?? "-"
        Str.join_with([mark, word], "=")
    })
    Str.join_with([Str.join_with(["LEXICON LEDGER", status], " "), Str.join_with(cells, " "), model.reply], "\n")
}
