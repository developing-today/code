app [program] {
    pf: platform "../roc-stdio/platform.roc",
    archivist: "../../packages/id-archivists-conspiracy/package.roc",
}

import archivist.Case
import archivist.Notebook

Model : { rows : List(Case.Assignment), solved : Bool, reply : Str }

program = { init, update, view }

init : U64 -> Model
init = |_| { rows: [], solved: Bool.False, reply: "The folio is missing. Read the witnesses and reconstruct the incident. Type help." }

help : Str
help = "clues; read <clue>; options; set <person> <room> <object>; clear <person>; submit; save; load <AC1 token>; restart; quit."

update : Model, Str -> Model
update = |model, raw| match List.keep_if(Str.split_on(Str.trim(raw), " "), |word| word != "") {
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
    ["restart"] => init(0)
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

assign : Model, Case.Assignment -> Model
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

view : Model -> Str
view = |model| {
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
