app [program] {
    pf: platform "../roc-stdio/platform.roc",
    archivist: "../../packages/id-archivists-conspiracy/package.roc",
}

import archivist.Bell
import archivist.BellNotebook
import archivist.Case
import archivist.Notebook
import archivist.Seal
import archivist.SealNotebook

Folio : { rows : List(Case.Assignment), solved : Bool, reply : Str }

Selection : [FolioCase, SealCase, BellCase]
SealState : { rows : List(Seal.Assignment), solved : Bool, reply : Str }
BellState : { rows : List(Bell.Assignment), solved : Bool, reply : Str }
Model : { folio : Folio, seal : SealState, bell : BellState, selected : Selection }

program = { init, update, view }

init : U64 -> Model
init = |seed| { folio: folio_start(seed), seal: seal_start({}), bell: bell_start({}), selected: FolioCase }

update : Model, Str -> Model
update = |session, line| match Str.trim(line) {
    "cases" => match session.selected {
        FolioCase => { ..session, folio: { ..session.folio, reply: case_list } }
        SealCase => { ..session, seal: { ..session.seal, reply: case_list } }
        BellCase => { ..session, bell: { ..session.bell, reply: case_list } }
    }
    "folio" => { ..session, selected: FolioCase,
        folio: { ..session.folio, reply: "The Missing Folio selected." } }
    "seal" => { ..session, selected: SealCase,
        seal: { ..session.seal, reply: "The Misplaced Seal selected." } }
    "bell" => { ..session, selected: BellCase,
        bell: { ..session.bell, reply: "The Bell at Midnight selected." } }
    _ => match session.selected {
        FolioCase => { ..session, folio: folio_update(session.folio, line) }
        SealCase => { ..session, seal: seal_update(session.seal, line) }
        BellCase => { ..session, bell: bell_update(session.bell, line) }
    }
}

view : Model -> Str
view = |session| match session.selected {
    FolioCase => folio_view(session.folio)
    SealCase => seal_view(session.seal)
    BellCase => bell_view(session.bell)
}

case_list : Str
case_list = "CASES folio: The Missing Folio (3 people); seal: The Misplaced Seal (4 people); bell: The Bell at Midnight (4 watches)."

folio_start : U64 -> Folio
folio_start = |_| { rows: [], solved: Bool.False, reply: "The folio is missing. Read the witnesses and reconstruct the incident. Type help." }

help : Str
help = "cases; folio; seal; bell; clues; read <clue>; options; set <person> <room> <object>; clear <person>; submit; save; load <AC1 token>; restart; quit."

folio_update : Folio, Str -> Folio
folio_update = |model, raw| match List.keep_if(Str.split_on(Str.trim(raw), " "), |word| word != "") {
    ["clues"] => { ..model, reply: Str.join_with(List.prepend(List.map(Case.evidence, |clue| clue.id), "CLUES"), " ") }
    ["read", id] => {
        text = List.fold(Case.evidence, "ERROR unknown clue", |found, clue| if clue.id == id { clue.text } else { found })
        { ..model, reply: text }
    }
    ["options"] => { ..model, reply: "PEOPLE mara orin rhea; ROOMS dock loft gallery; OBJECTS key note ribbon." }
    ["help"] => { ..model, reply: help }
    ["save"] => {
        snapshot : Notebook.Snapshot
        snapshot = { rows: model.rows, solved: model.solved }
        match Notebook.save(snapshot) {
            Err(_) => { ..model, reply: "ERROR invalid notebook state" }
            Ok(token) => { ..model, reply: Str.join_with(["SAVE ", token], "") }
        }
    }
    ["load", token] => match Notebook.load(token) {
        Err(_) => { ..model, reply: "ERROR invalid AC1 checkpoint" }
        Ok(snapshot) => { rows: snapshot.rows, solved: snapshot.solved, reply: "LOADED AC1" }
    }
    ["restart"] => folio_start(0)
    ["quit"] => { ..model, reply: "BYE archivists-conspiracy" }
    ["set", who, room_arg, what] => match (read_person(who), read_room(room_arg), read_object(what)) {
        (Ok(person), Ok(room), Ok(item)) => {
            proposal : Case.Assignment
            proposal = { person, room, item }
            assign(model, proposal)
        }
        _ => { ..model, reply: "ERROR use a person, room, and object from options." }
    }
    ["clear", who] => match read_person(who) {
        Err(_) => { ..model, reply: "ERROR unknown person" }
        Ok(person) => if model.solved { { ..model, reply: "Case closed. Restart to investigate again." } }
            else { ..model, rows: List.keep_if(model.rows, |row| person_text(row.person) != person_text(person)), reply: "CLEARED hypothesis" }
    }
    ["submit"] => if model.solved { { ..model, reply: "Case closed. Restart to investigate again." } }
        else { match Case.submit(model.rows) {
            Err(Case.Failure.IncompleteGrid) => { ..model, reply: "Assign each person a distinct room and object." }
            Err(Case.Failure.Contradiction(id)) => { ..model, reply: Str.join_with(["CONTRADICTION ", id, "; read that clue again."], "") }
            Ok(_) => { ..model, solved: Bool.True, reply: "SOLVED: the witnesses agree with your reconstruction." }
        } }
    [] => model
    _ => { ..model, reply: help }
}

assign : Folio, Case.Assignment -> Folio
assign = |model, proposal| {
    if model.solved { { ..model, reply: "Case closed. Restart to investigate again." } }
    else {
        other = List.keep_if(model.rows, |row| person_text(row.person) != person_text(proposal.person))
        if List.any(other, |row| room_text(row.room) == room_text(proposal.room) or object_text(row.item) == object_text(proposal.item)) {
            { ..model, reply: "That room or object is already assigned. Clear the other hypothesis first." }
        } else { { ..model, rows: List.append(other, proposal), reply: "NOTED hypothesis" } }
    }
}

person_text : Case.Person -> Str
person_text = |person| match person {
    Case.Person.Mara => "mara"
    Case.Person.Orin => "orin"
    Case.Person.Rhea => "rhea"
}

room_text : Case.Room -> Str
room_text = |room| match room {
    Case.Room.Dock => "dock"
    Case.Room.Loft => "loft"
    Case.Room.Gallery => "gallery"
}

object_text : Case.Object -> Str
object_text = |item| match item {
    Case.Object.Key => "key"
    Case.Object.Note => "note"
    Case.Object.Ribbon => "ribbon"
}

read_person : Str -> Try(Case.Person, [Invalid])
read_person = |raw| match raw {
    "mara" => Ok(Case.Person.Mara)
    "orin" => Ok(Case.Person.Orin)
    "rhea" => Ok(Case.Person.Rhea)
    _ => Err(Invalid)
}

read_room : Str -> Try(Case.Room, [Invalid])
read_room = |raw| match raw {
    "dock" => Ok(Case.Room.Dock)
    "loft" => Ok(Case.Room.Loft)
    "gallery" => Ok(Case.Room.Gallery)
    _ => Err(Invalid)
}

read_object : Str -> Try(Case.Object, [Invalid])
read_object = |raw| match raw {
    "key" => Ok(Case.Object.Key)
    "note" => Ok(Case.Object.Note)
    "ribbon" => Ok(Case.Object.Ribbon)
    _ => Err(Invalid)
}

folio_view : Folio -> Str
folio_view = |model| {
    heading = if model.solved { "ARCHIVIST solved" } else { "ARCHIVIST investigating" }
    people = ["mara", "orin", "rhea"]
    assignments = List.map(people, |person| {
        combination = List.fold(model.rows, "-", |found, row|
            if person_text(row.person) == person { Str.join_with([room_text(row.room), object_text(row.item)], "/") }
            else { found })
        Str.join_with([person, combination], "=")
    })
    Str.join_with([heading, Str.join_with(assignments, " "), model.reply], "\n")
}

seal_start : {} -> SealState
seal_start = |_| { rows: [], solved: Bool.False, reply: "The seal is missing. Type clues to read the witnesses." }

seal_update : SealState, Str -> SealState
seal_update = |model, raw| match List.keep_if(Str.split_on(Str.trim(raw), " "), |word| word != "") {
    ["clues"] => { ..model, reply: Str.join_with(List.prepend(List.map(Seal.evidence, |clue| clue.id), "CLUES"), " ") }
    ["read", id] => {
        text = List.fold(Seal.evidence, "ERROR unknown clue", |found, clue| if clue.id == id { clue.text } else { found })
        { ..model, reply: text }
    }
    ["options"] => { ..model, reply: "PEOPLE ivo nera sol tavi; ROOMS vault roof archive cellar; OBJECTS lens seal map chalk." }
    ["help"] => { ..model, reply: "cases; folio; seal; bell; clues; read <clue>; options; set <person> <room> <object>; clear <person>; submit; save; load <AC1 token>; restart; quit." }
    ["restart"] => seal_start({})
    ["quit"] => { ..model, reply: "BYE archivists-conspiracy" }
    ["save"] => {
        snapshot : SealNotebook.Snapshot
        snapshot = { rows: model.rows, solved: model.solved }
        match SealNotebook.save(snapshot) {
            Err(_) => { ..model, reply: "ERROR invalid notebook state" }
            Ok(token) => { ..model, reply: Str.join_with(["SAVE ", token], "") }
        }
    }
    ["load", token] => match SealNotebook.load(token) {
        Err(_) => { ..model, reply: "ERROR invalid AC1 checkpoint" }
        Ok(snapshot) => { rows: snapshot.rows, solved: snapshot.solved, reply: "LOADED AC1" }
    }
    ["set", who, room_arg, what] => match (
        read_label(who, [("ivo", Seal.Person.Ivo), ("nera", Seal.Person.Nera), ("sol", Seal.Person.Sol), ("tavi", Seal.Person.Tavi)]),
        read_label(room_arg, [("vault", Seal.Room.Vault), ("roof", Seal.Room.Roof), ("archive", Seal.Room.Archive), ("cellar", Seal.Room.Cellar)]),
        read_label(what, [("lens", Seal.Object.Lens), ("seal", Seal.Object.SealStamp), ("map", Seal.Object.Map), ("chalk", Seal.Object.Chalk)])) {
        (Ok(person), Ok(room), Ok(item)) => {
            proposal : Seal.Assignment
            proposal = { person, room, item }
            seal_assign(model, proposal)
        }
        _ => { ..model, reply: "ERROR use a person, room, and object from options." }
    }
    ["clear", who] => if model.solved { { ..model, reply: "Case closed. Restart to investigate again." } }
        else if !List.any(["ivo", "nera", "sol", "tavi"], |one| one == who) { { ..model, reply: "ERROR unknown person" } }
        else { ..model, rows: List.keep_if(model.rows, |row| seal_person(row.person) != who), reply: "CLEARED hypothesis" }
    ["submit"] => if model.solved { { ..model, reply: "Case closed. Restart to investigate again." } }
        else { match Seal.submit(model.rows) {
            Err(Seal.Failure.IncompleteGrid) => { ..model, reply: "Assign each person a distinct room and object." }
            Err(Seal.Failure.Contradiction(id)) => { ..model, reply: Str.join_with(["CONTRADICTION ", id, "; read that clue again."], "") }
            Ok(_) => { ..model, solved: Bool.True, reply: "SOLVED: the witnesses agree with your reconstruction." }
        } }
    [] => model
    _ => { ..model, reply: "Unknown command. Type help." }
}

read_label : Str, List((Str, a)) -> Try(a, [Invalid])
read_label = |raw, pairs| List.fold(pairs, Err(Invalid), |found, (label, choice)|
    if raw == label { Ok(choice) } else { found })

seal_assign : SealState, Seal.Assignment -> SealState
seal_assign = |model, proposal| {
    if model.solved { { ..model, reply: "Case closed. Restart to investigate again." } }
    else {
        other = List.keep_if(model.rows, |row| seal_person(row.person) != seal_person(proposal.person))
        if List.any(other, |row| seal_room(row.room) == seal_room(proposal.room) or seal_item(row.item) == seal_item(proposal.item)) {
            { ..model, reply: "That room or object is already assigned. Clear the other hypothesis first." }
        } else { { ..model, rows: List.append(other, proposal), reply: "NOTED hypothesis" } }
    }
}

seal_person : Seal.Person -> Str
seal_person = |person| match person {
    Seal.Person.Ivo => "ivo"
    Seal.Person.Nera => "nera"
    Seal.Person.Sol => "sol"
    Seal.Person.Tavi => "tavi"
}

seal_room : Seal.Room -> Str
seal_room = |room| match room {
    Seal.Room.Vault => "vault"
    Seal.Room.Roof => "roof"
    Seal.Room.Archive => "archive"
    Seal.Room.Cellar => "cellar"
}

seal_item : Seal.Object -> Str
seal_item = |item| match item {
    Seal.Object.Lens => "lens"
    Seal.Object.SealStamp => "seal"
    Seal.Object.Map => "map"
    Seal.Object.Chalk => "chalk"
}

seal_view : SealState -> Str
seal_view = |model| {
    heading = if model.solved { "ARCHIVIST seal solved" } else { "ARCHIVIST seal investigating" }
    rows = List.map(["ivo", "nera", "sol", "tavi"], |person| {
        value = List.fold(model.rows, "-", |found, row|
            if seal_person(row.person) == person { Str.join_with([seal_room(row.room), seal_item(row.item)], "/") }
            else { found })
        Str.join_with([person, value], "=")
    })
    Str.join_with([heading, Str.join_with(rows, " "), model.reply], "\n")
}

bell_start : {} -> BellState
bell_start = |_| { rows: [], solved: Bool.False, reply: "Reconstruct the four watches in order. Type clues." }

bell_update : BellState, Str -> BellState
bell_update = |model, raw| match List.keep_if(Str.split_on(Str.trim(raw), " "), |word| word != "") {
    ["clues"] => { ..model, reply: Str.join_with(List.prepend(List.map(Bell.evidence, |clue| clue.id), "CLUES"), " ") }
    ["read", id] => {
        text = List.fold(Bell.evidence, "ERROR unknown clue", |found, clue| if clue.id == id { clue.text } else { found })
        { ..model, reply: text }
    }
    ["options"] => { ..model, reply: "PEOPLE edda faris lio uma; WATCHES dawn midday dusk midnight; OBJECTS compass quill clapper ledger." }
    ["timeline"] => { ..model, reply: bell_timeline(model.rows) }
    ["help"] => { ..model, reply: "cases; folio; seal; bell; clues; read <clue>; options; timeline; set <person> <watch> <object>; clear <person>; submit; save; load <AC1 token>; restart; quit." }
    ["restart"] => bell_start({})
    ["quit"] => { ..model, reply: "BYE archivists-conspiracy" }
    ["save"] => {
        snapshot : BellNotebook.Snapshot
        snapshot = { rows: model.rows, solved: model.solved }
        match BellNotebook.save(snapshot) {
            Err(_) => { ..model, reply: "ERROR invalid notebook state" }
            Ok(token) => { ..model, reply: Str.join_with(["SAVE ", token], "") }
        }
    }
    ["load", token] => match BellNotebook.load(token) {
        Err(_) => { ..model, reply: "ERROR invalid AC1 checkpoint" }
        Ok(snapshot) => { rows: snapshot.rows, solved: snapshot.solved, reply: "LOADED AC1" }
    }
    ["set", who, when_arg, what] => match (
        read_label(who, [("edda", Bell.Person.Edda), ("faris", Bell.Person.Faris), ("lio", Bell.Person.Lio), ("uma", Bell.Person.Uma)]),
        read_label(when_arg, [("dawn", Bell.Watch.Dawn), ("midday", Bell.Watch.Midday), ("dusk", Bell.Watch.Dusk), ("midnight", Bell.Watch.Midnight)]),
        read_label(what, [("compass", Bell.Object.Compass), ("quill", Bell.Object.Quill), ("clapper", Bell.Object.BellClapper), ("ledger", Bell.Object.Ledger)])) {
        (Ok(person), Ok(watch), Ok(item)) => {
            row : Bell.Assignment
            row = { person, watch, item }
            bell_assign(model, row)
        }
        _ => { ..model, reply: "ERROR use a person, watch, and object from options." }
    }
    ["clear", who] => if model.solved { { ..model, reply: "Case closed. Restart to investigate again." } }
        else if !List.any(["edda", "faris", "lio", "uma"], |name| name == who) { { ..model, reply: "ERROR unknown person" } }
        else { ..model, rows: List.keep_if(model.rows, |row| bell_person(row.person) != who), reply: "CLEARED hypothesis" }
    ["submit"] => if model.solved { { ..model, reply: "Case closed. Restart to investigate again." } }
        else { match Bell.submit(model.rows) {
            Err(Bell.Failure.IncompleteGrid) => { ..model, reply: "Assign each person a distinct watch and object." }
            Err(Bell.Failure.Contradiction(id)) => { ..model, reply: Str.join_with(["CONTRADICTION ", id, "; read that clue again."], "") }
            Ok(_) => { ..model, solved: Bool.True, reply: "SOLVED: the four watches and objects agree." }
        } }
    [] => model
    _ => { ..model, reply: "Unknown command. Type help." }
}

bell_assign : BellState, Bell.Assignment -> BellState
bell_assign = |model, proposal| {
    if model.solved { { ..model, reply: "Case closed. Restart to investigate again." } }
    else {
        other = List.keep_if(model.rows, |row| bell_person(row.person) != bell_person(proposal.person))
        if List.any(other, |row| bell_watch(row.watch) == bell_watch(proposal.watch) or bell_object(row.item) == bell_object(proposal.item)) {
            { ..model, reply: "That watch or object is already assigned. Clear the other hypothesis first." }
        } else { { ..model, rows: List.append(other, proposal), reply: "NOTED hypothesis" } }
    }
}

bell_person : Bell.Person -> Str
bell_person = |person| match person {
    Bell.Person.Edda => "edda"
    Bell.Person.Faris => "faris"
    Bell.Person.Lio => "lio"
    Bell.Person.Uma => "uma"
}

bell_watch : Bell.Watch -> Str
bell_watch = |watch| match watch {
    Bell.Watch.Dawn => "dawn"
    Bell.Watch.Midday => "midday"
    Bell.Watch.Dusk => "dusk"
    Bell.Watch.Midnight => "midnight"
}

bell_object : Bell.Object -> Str
bell_object = |item| match item {
    Bell.Object.Compass => "compass"
    Bell.Object.Quill => "quill"
    Bell.Object.BellClapper => "clapper"
    Bell.Object.Ledger => "ledger"
}

bell_view : BellState -> Str
bell_view = |model| {
    heading = if model.solved { "ARCHIVIST bell solved" } else { "ARCHIVIST bell investigating" }
    entries = List.map(["edda", "faris", "lio", "uma"], |person| {
        assignment = List.fold(model.rows, "-", |found, row|
            if bell_person(row.person) == person { Str.join_with([bell_watch(row.watch), bell_object(row.item)], "/") } else { found })
        Str.join_with([person, assignment], "=")
    })
    Str.join_with([heading, Str.join_with(entries, " "), model.reply], "\n")
}

bell_timeline : List(Bell.Assignment) -> Str
bell_timeline = |rows| match Bell.chronology(rows) {
    Err(_) => "ERROR notebook has ambiguous hypotheses"
    Ok(entries) => {
        slots = List.map(entries, |entry| {
            value = match entry.hypotheses {
                [row] => Str.join_with([bell_person(row.person), bell_object(row.item)], "/")
                _ => "-"
            }
            Str.join_with([bell_watch(entry.watch), value], "=")
        })
        Str.join_with(List.prepend(slots, "TIMELINE"), " ")
    }
}
