app [program] {
    pf: platform "../roc-stdio/platform.roc",
    lex: "../../packages/id-lexicon-ledger/package.roc",
}

import lex.Ledger

## Pure Roc stdio guest for `../roc-stdio/platform.roc` (`roc_init`, `roc_update`,
## `roc_view` over `x64musl`; see `../roc-stdio/README.md` and `../roc-world/ABI.md`).
## Starts in `Garden` edition (ignoring the host `U64` seed/mode code), enforces
## 32-byte `LLA1` bundles alongside `LL1` saves, and emits plain text from `view`.

Model : { state : Ledger.State, parked : Ledger.State, edition : Ledger.Edition, reply : Str }

program = { init, update, view }

init : U64 -> Model
init = |_| {
    state: Ledger.start({}),
    parked: Ledger.start({}),
    edition: Ledger.Edition.Garden,
    reply: intro,
}

intro : Str
intro = "Read the journal, then map each mark to a word. Type help."

select : Model, Ledger.Edition -> Model
select = |model, edition| match (model.edition, edition) {
    (Ledger.Edition.Garden, Ledger.Edition.Garden) => { ..model, reply: "Garden journal selected." }
    (Ledger.Edition.Observatory, Ledger.Edition.Observatory) => { ..model, reply: "Observatory journal selected." }
    _ => { state: model.parked, parked: model.state, edition, reply: "Switched journals; prior progress kept." }
}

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

journal : Ledger.Edition -> Str
journal = |edition| Str.join_with(List.map(Ledger.journal_for(edition), |entry| {
    names = Str.join_with(List.map(entry.glyphs, label), " ")
    Str.join_with([names, entry.note], ": ")
}), " / ")

update : Model, Str -> Model
update = |model, raw| match List.keep_if(Str.split_on(Str.trim(raw), " "), |word| word != "") {
    ["journal"] => { ..model, reply: journal(model.edition) }
    ["garden"] => select(model, Ledger.Edition.Garden)
    ["observatory"] => select(model, Ledger.Edition.Observatory)
    ["words"] => { ..model, reply: Str.join_with(Ledger.meanings, ", ") }
    ["help"] => { ..model, reply: "garden; observatory; journal; words; set <A-D> <word>; clear <A-D>; submit; look; save; load <LL1 token>; save all; load all <LLA1 bundle>; restart; quit." }
    ["save", "all"] => { ..model, reply: bundle(model) }
    ["load", "all", token] => load_bundle(model, token)
    ["save"] => match Ledger.snapshot(model.edition, model.state) {
        Err(_) => { ..model, reply: "ERROR invalid ledger state." }
        Ok(token) => { ..model, reply: token }
    }
    ["load", token] => match Ledger.restore(token) {
        Err(_) => { ..model, reply: "ERROR invalid LL1 checkpoint." }
        Ok(saved) => {
            selected = select(model, saved.edition)
            { ..selected, state: saved.state, reply: "LOADED LL1" }
        }
    }
    ["look"] => { ..model, reply: "Current ledger." }
    ["restart"] => { ..model, state: Ledger.start({}), reply: intro }
    ["quit"] => { ..model, reply: "BYE lexicon-ledger" }
    ["submit"] => apply(model, Ledger.submit_for(model.edition, model.state), "SOLVED: your journal agrees with every mark.")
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

bundle : Model -> Str
bundle = |model| {
    (selected, garden, observatory) = match model.edition {
        Ledger.Edition.Garden => ("G", model.state, model.parked)
        Ledger.Edition.Observatory => ("O", model.parked, model.state)
    }
    match (Ledger.snapshot(Ledger.Edition.Garden, garden), Ledger.snapshot(Ledger.Edition.Observatory, observatory)) {
        (Ok(g), Ok(o)) => Str.join_with(["LLA1", selected, g, o], "|")
        _ => "ERROR invalid ledger state."
    }
}

load_bundle : Model, Str -> Model
load_bundle = |model, token| {
    invalid = { ..model, reply: "ERROR invalid LLA1 bundle." }
    if List.len(Str.to_utf8(token)) != 32 { invalid }
    else { match Str.split_on(token, "|") {
        ["LLA1", choice, g, o] => match (Ledger.restore(g), Ledger.restore(o)) {
            (Ok(garden), Ok(observatory)) => match (garden.edition, observatory.edition, choice) {
                (Ledger.Edition.Garden, Ledger.Edition.Observatory, "G") =>
                    { state: garden.state, parked: observatory.state, edition: Ledger.Edition.Garden, reply: "LOADED LLA1" }
                (Ledger.Edition.Garden, Ledger.Edition.Observatory, "O") =>
                    { state: observatory.state, parked: garden.state, edition: Ledger.Edition.Observatory, reply: "LOADED LLA1" }
                _ => invalid
            }
            _ => invalid
        }
        _ => invalid
    } }
}

apply : Model, Try(Ledger.State, Ledger.Failure), Str -> Model
apply = |model, result, reply| match result {
    Ok(state) => { ..model, state, reply }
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
    title = match model.edition {
        Ledger.Edition.Garden => "LEXICON LEDGER"
        Ledger.Edition.Observatory => "LEXICON LEDGER Observatory"
    }
    Str.join_with([Str.join_with([title, status], " "), Str.join_with(cells, " "), model.reply], "\n")
}
