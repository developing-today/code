import ac.Case
import ac.Notebook
import ac.Bell
import ac.BellNotebook
import ac.Seal
import ac.SealNotebook
import json.JsonText
import lib.RocText
import primitives.OptionalCap

## Archivist's Conspiracy: a 3-case forensic deduction mystery over rooms,
## ordered watches, witnesses, and ID Graph evidence triples.
## Integrates Case/Notebook (The Missing Folio), Bell/BellNotebook (The Bell
## at Midnight, with Bell.chronology), and Seal/SealNotebook (The Misplaced Seal).

CaseId := [Folio, Bell, Seal].{}

CaseSnapshot : {
    rows : List(Case.Assignment),
    solved : Bool,
}

BellSnapshot : {
    rows : List(Bell.Assignment),
    solved : Bool,
}

SealSnapshot : {
    rows : List(Seal.Assignment),
    solved : Bool,
}

GraphTriple : {
    s : Str,
    p : Str,
    o : Str,
}

Model : {
    seed : U64,
    active_case : CaseId,
    folio_rows : List(Case.Assignment),
    folio_solved : Bool,
    folio_undo : List(CaseSnapshot),
    bell_rows : List(Bell.Assignment),
    bell_solved : Bool,
    bell_undo : List(BellSnapshot),
    seal_rows : List(Seal.Assignment),
    seal_solved : Bool,
    seal_undo : List(SealSnapshot),
    inspected : List(Str),
    attempts : U64,
    hints_used : U64,
    command_log : List(Str),
    notice : Str,
    inspect : Str,
    phase : Str,
}

Game := {}.{
    State : Model

    program : {
        init : U64 -> Model,
        update : Model, U64, Str -> Model,
        view : Model -> Str,
        layout : Model, U64, U64 -> Str,
        records : Model -> Str,
        wants : Model -> Str,
        snapshot : Model -> Str,
        restore : Str -> Model,
    }
    program = { init, update, view, layout, records, wants, snapshot, restore }

    stdio_program : {
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }
    stdio_program = { init: stdio_init, update: stdio_update, view: stdio_view }
}

# ---------------------------------------------------------------------------
# Constants & Initialization
# ---------------------------------------------------------------------------

max_seed : U64
max_seed = 1000000

max_command_log : U64
max_command_log = 2000

max_undo : U64
max_undo = 32

max_line_cols : U64
max_line_cols = 78

init : U64 -> Model
init = |seed| {
    s = seed % max_seed
    dossier = dossier_code(s)
    {
        seed: s,
        active_case: CaseId.Folio,
        folio_rows: [],
        folio_solved: Bool.False,
        folio_undo: [],
        bell_rows: [],
        bell_solved: Bool.False,
        bell_undo: [],
        seal_rows: [],
        seal_solved: Bool.False,
        seal_undo: [],
        inspected: [],
        attempts: 0,
        hints_used: 0,
        command_log: [],
        notice: "Dossier ${dossier} opened. Read clues or set hypotheses; type help.",
        inspect: "",
        phase: "playing",
    }
}

stdio_init : U64 -> Model
stdio_init = |seed| init(seed)

dossier_code : U64 -> Str
dossier_code = |s| "ARC-${(100 + (s % 900)).to_str()}"

# ---------------------------------------------------------------------------
# String & List Helpers
# ---------------------------------------------------------------------------

split_words : Str -> List(Str)
split_words = |raw| List.keep_if(Str.split_on(Str.trim(raw), " "), |w| w != "")

normalize_load_token : Str -> Str
normalize_load_token = |tok| {
    bytes = Str.to_utf8(tok)
    if List.len(bytes) >= 4 {
        b0 = List.get(bytes, 0) ?? 0
        b1 = List.get(bytes, 1) ?? 0
        b2 = List.get(bytes, 2) ?? 0
        b3 = List.get(bytes, 3) ?? 0
        if b0 == 97 and b1 == 99 and b2 == 49 and b3 == 58 {
            rest = List.drop_first(bytes, 4)
            match Str.from_utf8(List.concat([65, 67, 49, 58], rest)) {
                Ok(out) => out
                Err(_) => tok
            }
        } else {
            tok
        }
    } else {
        tok
    }
}

sanitize_cmd : Str -> Str
sanitize_cmd = |raw| {
    parts = split_words(raw)
    match parts {
        [] => ""
        [verb, ..] => {
            lv = RocText.lowercase(verb)
            if lv == "load" {
                match List.get(parts, 1) {
                    Ok(tok) => "load ${normalize_load_token(tok)}"
                    Err(_) => "load"
                }
            } else {
                RocText.lowercase(Str.join_with(parts, " "))
            }
        }
    }
}

record_cmd : Model, Str -> Model
record_cmd = |m, cmd| {
    if Str.contains(cmd, ";") or List.len(m.command_log) >= max_command_log {
        m
    } else {
        { ..m, command_log: List.append(m.command_log, cmd) }
    }
}

add_inspected : List(Str), Str -> List(Str)
add_inspected = |seen, key| {
    if List.any(seen, |k| k == key) { seen } else { List.append(seen, key) }
}

is_inspected : Model, CaseId, Str -> Bool
is_inspected = |m, cid, clue_id| {
    key = "${case_slug(cid)}:${clue_id}"
    List.any(m.inspected, |k| k == key)
}

push_folio_undo : List(CaseSnapshot), List(Case.Assignment), Bool -> List(CaseSnapshot)
push_folio_undo = |stack, rows, solved| {
    entry : CaseSnapshot
    entry = { rows, solved }
    next = List.append(stack, entry)
    if List.len(next) > max_undo { List.drop_first(next, 1) } else { next }
}

push_bell_undo : List(BellSnapshot), List(Bell.Assignment), Bool -> List(BellSnapshot)
push_bell_undo = |stack, rows, solved| {
    entry : BellSnapshot
    entry = { rows, solved }
    next = List.append(stack, entry)
    if List.len(next) > max_undo { List.drop_first(next, 1) } else { next }
}

push_seal_undo : List(SealSnapshot), List(Seal.Assignment), Bool -> List(SealSnapshot)
push_seal_undo = |stack, rows, solved| {
    entry : SealSnapshot
    entry = { rows, solved }
    next = List.append(stack, entry)
    if List.len(next) > max_undo { List.drop_first(next, 1) } else { next }
}

wrap_text : Str, U64 -> List(Str)
wrap_text = |text, width| {
    if width == 0 {
        [text]
    } else {
        paragraphs = Str.split_on(text, "\n")
        List.fold(paragraphs, [], |acc, para| {
            words = List.keep_if(Str.split_on(para, " "), |w| w != "")
            if List.len(words) == 0 {
                List.append(acc, "")
            } else {
                wrapped = List.fold(words, { lines: [], cur: "" }, |st, word| {
                    wlen = List.len(Str.to_utf8(word))
                    clen = List.len(Str.to_utf8(st.cur))
                    if clen == 0 {
                        if wlen > width {
                            { lines: List.concat(st.lines, chunk_str(word, width)), cur: "" }
                        } else {
                            { lines: st.lines, cur: word }
                        }
                    } else if clen + 1 + wlen <= width {
                        { lines: st.lines, cur: "${st.cur} ${word}" }
                    } else if wlen > width {
                        flushed = List.append(st.lines, st.cur)
                        { lines: List.concat(flushed, chunk_str(word, width)), cur: "" }
                    } else {
                        { lines: List.append(st.lines, st.cur), cur: word }
                    }
                })
                final_lines = if wrapped.cur == "" {
                    wrapped.lines
                } else {
                    List.append(wrapped.lines, wrapped.cur)
                }
                List.concat(acc, final_lines)
            }
        })
    }
}

chunk_str : Str, U64 -> List(Str)
chunk_str = |text, width| {
    bytes = Str.to_utf8(text)
    if width == 0 or List.len(bytes) <= width {
        [text]
    } else {
        res = List.fold(bytes, { lines: [], buf: [] }, |st, b| {
            next = List.append(st.buf, b)
            if List.len(next) == width {
                s = match Str.from_utf8(next) {
                    Ok(out) => out
                    Err(_) => ""
                }
                { lines: List.append(st.lines, s), buf: [] }
            } else {
                { lines: st.lines, buf: next }
            }
        })
        if List.len(res.buf) == 0 {
            res.lines
        } else {
            tail = match Str.from_utf8(res.buf) {
                Ok(out) => out
                Err(_) => ""
            }
            List.append(res.lines, tail)
        }
    }
}

# ---------------------------------------------------------------------------
# Case Metadata & Name/Parser Helpers
# ---------------------------------------------------------------------------

case_slug : CaseId -> Str
case_slug = |cid| match cid {
    CaseId.Folio => "folio"
    CaseId.Bell => "bell"
    CaseId.Seal => "seal"
}

case_num : CaseId -> Str
case_num = |cid| match cid {
    CaseId.Folio => "1"
    CaseId.Bell => "2"
    CaseId.Seal => "3"
}

case_title : CaseId -> Str
case_title = |cid| match cid {
    CaseId.Folio => "The Missing Folio"
    CaseId.Bell => "The Bell at Midnight"
    CaseId.Seal => "The Misplaced Seal"
}

case_required_rows : CaseId -> U64
case_required_rows = |cid| match cid {
    CaseId.Folio => 3
    CaseId.Bell => 4
    CaseId.Seal => 4
}

case_filled_rows : Model, CaseId -> U64
case_filled_rows = |m, cid| match cid {
    CaseId.Folio => List.len(m.folio_rows)
    CaseId.Bell => List.len(m.bell_rows)
    CaseId.Seal => List.len(m.seal_rows)
}

case_solved : Model, CaseId -> Bool
case_solved = |m, cid| match cid {
    CaseId.Folio => m.folio_solved
    CaseId.Bell => m.bell_solved
    CaseId.Seal => m.seal_solved
}

cases_solved_count : Model -> U64
cases_solved_count = |m| {
    f = if m.folio_solved { 1 } else { 0 }
    b = if m.bell_solved { 1 } else { 0 }
    s = if m.seal_solved { 1 } else { 0 }
    f + b + s
}

refresh_phase : Model -> Model
refresh_phase = |m| {
    { ..m, phase: if cases_solved_count(m) == 3 { "won" } else { "playing" } }
}

case_status_tag : Model, CaseId -> Str
case_status_tag = |m, cid| {
    if case_solved(m, cid) {
        "solved"
    } else if case_filled_rows(m, cid) == case_required_rows(cid) {
        "review"
    } else {
        "open"
    }
}

next_unsolved_case : Model -> Try(CaseId, [AllSolved])
next_unsolved_case = |m| {
    if !m.folio_solved {
        Ok(CaseId.Folio)
    } else if !m.bell_solved {
        Ok(CaseId.Bell)
    } else if !m.seal_solved {
        Ok(CaseId.Seal)
    } else {
        Err(AllSolved)
    }
}

case_evidence_raw : CaseId -> List(Case.Evidence)
case_evidence_raw = |cid| match cid {
    CaseId.Folio => Case.evidence
    CaseId.Bell => Bell.evidence
    CaseId.Seal => Seal.evidence
}

## Deterministically rotates displayed evidence order by seed while keeping
## clue IDs and engine verification exact.
case_evidence_for_seed : CaseId, U64 -> List(Case.Evidence)
case_evidence_for_seed = |cid, seed| {
    items = case_evidence_raw(cid)
    n = List.len(items)
    if n == 0 {
        []
    } else {
        offset = seed % n
        List.concat(List.drop_first(items, offset), List.take_first(items, offset))
    }
}

find_clue_text : CaseId, Str -> Try(Str, [NotFound])
find_clue_text = |cid, clue_id| {
    needle = RocText.lowercase(clue_id)
    match List.find_first(case_evidence_raw(cid), |ev| RocText.lowercase(ev.id) == needle) {
        Ok(ev) => Ok(ev.text)
        Err(_) => Err(NotFound)
    }
}

parse_case_id : Str -> Try(CaseId, [Unknown])
parse_case_id = |raw| match RocText.lowercase(raw) {
    "1" | "folio" | "missing" | "missing-folio" => Ok(CaseId.Folio)
    "2" | "bell" | "midnight" | "bell-at-midnight" => Ok(CaseId.Bell)
    "3" | "seal" | "misplaced" | "misplaced-seal" => Ok(CaseId.Seal)
    _ => Err(Unknown)
}

# --- Case 1 (Folio) enums ---

folio_person_name : Case.Person -> Str
folio_person_name = |p| match p {
    Case.Person.Mara => "Mara"
    Case.Person.Orin => "Orin"
    Case.Person.Rhea => "Rhea"
}

folio_room_name : Case.Room -> Str
folio_room_name = |r| match r {
    Case.Room.Dock => "Dock"
    Case.Room.Loft => "Loft"
    Case.Room.Gallery => "Gallery"
}

folio_item_name : Case.Object -> Str
folio_item_name = |o| match o {
    Case.Object.Key => "Key"
    Case.Object.Note => "Note"
    Case.Object.Ribbon => "Ribbon"
}

parse_folio_person : Str -> Try(Case.Person, [Unknown])
parse_folio_person = |s| match RocText.lowercase(s) {
    "mara" => Ok(Case.Person.Mara)
    "orin" => Ok(Case.Person.Orin)
    "rhea" => Ok(Case.Person.Rhea)
    _ => Err(Unknown)
}

parse_folio_room : Str -> Try(Case.Room, [Unknown])
parse_folio_room = |s| match RocText.lowercase(s) {
    "dock" => Ok(Case.Room.Dock)
    "loft" => Ok(Case.Room.Loft)
    "gallery" => Ok(Case.Room.Gallery)
    _ => Err(Unknown)
}

parse_folio_item : Str -> Try(Case.Object, [Unknown])
parse_folio_item = |s| match RocText.lowercase(s) {
    "key" => Ok(Case.Object.Key)
    "note" => Ok(Case.Object.Note)
    "ribbon" => Ok(Case.Object.Ribbon)
    _ => Err(Unknown)
}

# --- Case 2 (Bell) enums ---

bell_person_name : Bell.Person -> Str
bell_person_name = |p| match p {
    Bell.Person.Edda => "Edda"
    Bell.Person.Faris => "Faris"
    Bell.Person.Lio => "Lio"
    Bell.Person.Uma => "Uma"
}

bell_watch_name : Bell.Watch -> Str
bell_watch_name = |w| match w {
    Bell.Watch.Dawn => "Dawn"
    Bell.Watch.Midday => "Midday"
    Bell.Watch.Dusk => "Dusk"
    Bell.Watch.Midnight => "Midnight"
}

bell_item_name : Bell.Object -> Str
bell_item_name = |o| match o {
    Bell.Object.Compass => "Compass"
    Bell.Object.Quill => "Quill"
    Bell.Object.BellClapper => "BellClapper"
    Bell.Object.Ledger => "Ledger"
}

parse_bell_person : Str -> Try(Bell.Person, [Unknown])
parse_bell_person = |s| match RocText.lowercase(s) {
    "edda" => Ok(Bell.Person.Edda)
    "faris" => Ok(Bell.Person.Faris)
    "lio" => Ok(Bell.Person.Lio)
    "uma" => Ok(Bell.Person.Uma)
    _ => Err(Unknown)
}

parse_bell_watch : Str -> Try(Bell.Watch, [Unknown])
parse_bell_watch = |s| match RocText.lowercase(s) {
    "dawn" | "1" => Ok(Bell.Watch.Dawn)
    "midday" | "noon" | "2" => Ok(Bell.Watch.Midday)
    "dusk" | "3" => Ok(Bell.Watch.Dusk)
    "midnight" | "4" => Ok(Bell.Watch.Midnight)
    _ => Err(Unknown)
}

parse_bell_item : Str -> Try(Bell.Object, [Unknown])
parse_bell_item = |s| match RocText.lowercase(s) {
    "compass" => Ok(Bell.Object.Compass)
    "quill" => Ok(Bell.Object.Quill)
    "bellclapper" | "clapper" | "bell_clapper" | "bell-clapper" => Ok(Bell.Object.BellClapper)
    "ledger" => Ok(Bell.Object.Ledger)
    _ => Err(Unknown)
}

bell_watch_index : Bell.Watch -> U64
bell_watch_index = |w| match w {
    Bell.Watch.Dawn => 0
    Bell.Watch.Midday => 1
    Bell.Watch.Dusk => 2
    Bell.Watch.Midnight => 3
}

# --- Case 3 (Seal) enums ---

seal_person_name : Seal.Person -> Str
seal_person_name = |p| match p {
    Seal.Person.Ivo => "Ivo"
    Seal.Person.Nera => "Nera"
    Seal.Person.Sol => "Sol"
    Seal.Person.Tavi => "Tavi"
}

seal_room_name : Seal.Room -> Str
seal_room_name = |r| match r {
    Seal.Room.Vault => "Vault"
    Seal.Room.Roof => "Roof"
    Seal.Room.Archive => "Archive"
    Seal.Room.Cellar => "Cellar"
}

seal_item_name : Seal.Object -> Str
seal_item_name = |o| match o {
    Seal.Object.Lens => "Lens"
    Seal.Object.SealStamp => "SealStamp"
    Seal.Object.Map => "Map"
    Seal.Object.Chalk => "Chalk"
}

parse_seal_person : Str -> Try(Seal.Person, [Unknown])
parse_seal_person = |s| match RocText.lowercase(s) {
    "ivo" => Ok(Seal.Person.Ivo)
    "nera" => Ok(Seal.Person.Nera)
    "sol" => Ok(Seal.Person.Sol)
    "tavi" => Ok(Seal.Person.Tavi)
    _ => Err(Unknown)
}

parse_seal_room : Str -> Try(Seal.Room, [Unknown])
parse_seal_room = |s| match RocText.lowercase(s) {
    "vault" => Ok(Seal.Room.Vault)
    "roof" => Ok(Seal.Room.Roof)
    "archive" => Ok(Seal.Room.Archive)
    "cellar" => Ok(Seal.Room.Cellar)
    _ => Err(Unknown)
}

parse_seal_item : Str -> Try(Seal.Object, [Unknown])
parse_seal_item = |s| match RocText.lowercase(s) {
    "lens" => Ok(Seal.Object.Lens)
    "sealstamp" | "stamp" | "seal_stamp" | "seal-stamp" | "seal" => Ok(Seal.Object.SealStamp)
    "map" => Ok(Seal.Object.Map)
    "chalk" => Ok(Seal.Object.Chalk)
    _ => Err(Unknown)
}

# ---------------------------------------------------------------------------
# Engine AC1 Token Wrappers
# ---------------------------------------------------------------------------

case_token : Model, CaseId -> Str
case_token = |m, cid| match cid {
    CaseId.Folio => {
        snap : Notebook.Snapshot
        snap = { rows: m.folio_rows, solved: m.folio_solved }
        match Notebook.save(snap) {
            Ok(tok) => tok
            Err(_) => ""
        }
    }
    CaseId.Bell => {
        snap : BellNotebook.Snapshot
        snap = { rows: m.bell_rows, solved: m.bell_solved }
        match BellNotebook.save(snap) {
            Ok(tok) => tok
            Err(_) => ""
        }
    }
    CaseId.Seal => {
        snap : SealNotebook.Snapshot
        snap = { rows: m.seal_rows, solved: m.seal_solved }
        match SealNotebook.save(snap) {
            Ok(tok) => tok
            Err(_) => ""
        }
    }
}

# ---------------------------------------------------------------------------
# Command Execution
# ---------------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    cmd = sanitize_cmd(raw)
    if cmd == "" or cmd == "tick" {
        m
    } else if cmd == "reset" {
        fresh = init(m.seed)
        { ..fresh, notice: "Archive reset (dossier ${dossier_code(m.seed)}, seed ${m.seed.to_str()})." }
    } else if cmd == "next" and cases_solved_count(m) == 3 {
        # Tape reset, like reset/seed: do_next returns exactly
        # init(seed + 1), so recording "next" onto it (the generic path
        # below) would make its snapshot AC1:<seed+1>:1:next, which
        # restores by replaying `next` on an unsolved archive and lands
        # on Case 2 instead of the fresh Case 1. Unrecorded, the
        # snapshot is the canonical AC1:<seed+1>:0: and restores to itself.
        do_next(m)
    } else {
        parts = split_words(cmd)
        match parts {
            ["seed", seed_str] => {
                match RocText.canonical_u64(seed_str) {
                    Ok(n) => {
                        if n < max_seed {
                            init(n)
                        } else {
                            { ..m, notice: "Seed must be a canonical integer < 1000000." }
                        }
                    }
                    Err(_) => { ..m, notice: "Usage: seed <0..999999>." }
                }
            }
            _ =>
                if List.len(m.command_log) >= max_command_log {
                    { ..m, notice: "Command tape full (${max_command_log.to_str()}). Type 'reset' or 'seed <n>' for a new tape." }
                } else {
                    next = dispatch(m, cmd, parts)
                    record_cmd(next, cmd)
                }
        }
    }
}

stdio_update : Model, Str -> Model
stdio_update = |m, line| {
    cmd = RocText.lowercase(Str.trim(line))
    if cmd == "records" {
        { ..m, inspect: "records" }
    } else {
        update(m, 1, line)
    }
}

dispatch : Model, Str, List(Str) -> Model
dispatch = |m, _cmd, parts| {
    match parts {
        ["help"] | ["?"] => toggle_inspect(m, "help", "Command reference.")
        ["cases"] | ["progress"] => toggle_inspect(m, "cases", "Case archive overview.")
        ["clues"] | ["evidence"] => toggle_inspect(m, "clues", "Witness dossier for ${case_title(m.active_case)}.")
        ["options"] | ["cast"] | ["roster"] => toggle_inspect(m, "options", "Cast, places, and objects.")
        ["rooms"] | ["locations"] | ["watches"] => toggle_inspect(m, "rooms", "Room/watch inspection board.")
        ["timeline"] | ["chronology"] => toggle_inspect(m, "timeline", "Watch chronology view.")
        ["graph"] => toggle_inspect(m, "graph", "ID Graph triples view.")
        ["records"] => toggle_inspect(m, "records", "Raw JSON records.")
        ["board"] | ["grid"] | ["notebook"] | ["status"] | ["back"] => { ..m, inspect: "" }
        ["folio"] => switch_case(m, CaseId.Folio)
        ["bell"] => switch_case(m, CaseId.Bell)
        ["seal"] => switch_case(m, CaseId.Seal)
        ["case", target] => match parse_case_id(target) {
            Ok(cid) => switch_case(m, cid)
            Err(_) => { ..m, notice: "Unknown case '${target}'. Try: case 1, case 2, or case 3." }
        }
        ["read", target] | ["clue", target] => do_read_clue(m, target)
        ["inspect", target] => do_inspect_target(m, target)
        ["witness", target] => do_inspect_person(m, target)
        ["room", target] | ["watch", target] => do_inspect_place(m, target)
        ["set", who, place, item] => do_set_hypothesis(m, who, place, item)
        ["set", ..] => { ..m, notice: "Usage: set <person> <room|watch> <object>." }
        ["clear", who] => do_clear_hypothesis(m, who)
        ["undo"] => do_undo(m)
        ["next"] => do_next(m)
        ["hint"] => do_hint(m)
        ["submit"] | ["check"] | ["accuse"] => do_submit(m)
        ["save"] => do_save_case(m)
        ["load", token] => do_load_case(m, token)
        ["load"] => { ..m, notice: "Usage: load <AC1:case:...:flag>." }
        ["restart"] => do_restart_case(m)
        _ => { ..m, notice: "Unknown command. Type help for available verbs." }
    }
}

toggle_inspect : Model, Str, Str -> Model
toggle_inspect = |m, mode, note| {
    if m.inspect == mode {
        { ..m, inspect: "" }
    } else {
        { ..m, inspect: mode, notice: note }
    }
}

switch_case : Model, CaseId -> Model
switch_case = |m, cid| {
    next = {
        ..m,
        active_case: cid,
        inspect: "",
        notice: "Opened Case ${case_num(cid)}: ${case_title(cid)} [${case_status_tag(m, cid)}].",
    }
    next
}

## First unsolved case after the active one, wrapping around the archive.
next_case_after : Model -> Try(CaseId, [OnlyActiveLeft])
next_case_after = |m| match m.active_case {
    CaseId.Folio =>
        if !m.bell_solved {
            Ok(CaseId.Bell)
        } else if !m.seal_solved {
            Ok(CaseId.Seal)
        } else {
            Err(OnlyActiveLeft)
        }
    CaseId.Bell =>
        if !m.seal_solved {
            Ok(CaseId.Seal)
        } else if !m.folio_solved {
            Ok(CaseId.Folio)
        } else {
            Err(OnlyActiveLeft)
        }
    CaseId.Seal =>
        if !m.folio_solved {
            Ok(CaseId.Folio)
        } else if !m.bell_solved {
            Ok(CaseId.Bell)
        } else {
            Err(OnlyActiveLeft)
        }
}

## `next` advances to the next unsolved case; once all 3 are solved it opens
## a fresh archive at seed + 1 (wrapping). Returning exactly init(seed + 1)
## keeps snapshot/restore identity: the new archive's tape is empty, so its
## snapshot is the canonical AC1:<seed+1>:0: and restores to itself.
do_next : Model -> Model
do_next = |m| {
    if cases_solved_count(m) == 3 {
        init((m.seed + 1) % max_seed)
    } else {
        match next_case_after(m) {
            Ok(cid) => switch_case(m, cid)
            Err(_) => {
                {
                    ..m,
                    inspect: "",
                    notice: "Only Case ${case_num(m.active_case)} (${case_title(m.active_case)}) remains. Finish it, then submit.",
                }
            }
        }
    }
}

do_restart_case : Model -> Model
do_restart_case = |m| {
    next = match m.active_case {
        CaseId.Folio => {
            ..m,
            folio_undo: push_folio_undo(m.folio_undo, m.folio_rows, m.folio_solved),
            folio_rows: [],
            folio_solved: Bool.False,
            inspect: "",
            notice: "Cleared The Missing Folio notebook. Use undo to revert.",
        }
        CaseId.Bell => {
            ..m,
            bell_undo: push_bell_undo(m.bell_undo, m.bell_rows, m.bell_solved),
            bell_rows: [],
            bell_solved: Bool.False,
            inspect: "",
            notice: "Cleared The Bell at Midnight notebook. Use undo to revert.",
        }
        CaseId.Seal => {
            ..m,
            seal_undo: push_seal_undo(m.seal_undo, m.seal_rows, m.seal_solved),
            seal_rows: [],
            seal_solved: Bool.False,
            inspect: "",
            notice: "Cleared The Misplaced Seal notebook. Use undo to revert.",
        }
    }
    refresh_phase(next)
}

# ---------------------------------------------------------------------------
# Inspection: Clues, Witnesses, Rooms / Watches
# ---------------------------------------------------------------------------

do_read_clue : Model, Str -> Model
do_read_clue = |m, target| {
    cid = m.active_case
    needle = RocText.lowercase(target)
    match find_clue_text(cid, needle) {
        Ok(text) => {
            key = "${case_slug(cid)}:${needle}"
            {
                ..m,
                inspected: add_inspected(m.inspected, key),
                inspect: "",
                notice: "Clue [${needle}]: ${text}",
            }
        }
        Err(_) => { ..m, notice: "No clue '${target}' in ${case_title(cid)}. Try clues." }
    }
}

do_inspect_target : Model, Str -> Model
do_inspect_target = |m, target| {
    needle = RocText.lowercase(target)
    match find_clue_text(m.active_case, needle) {
        Ok(_) => do_read_clue(m, needle)
        Err(_) => {
            if is_active_person(m.active_case, needle) {
                do_inspect_person(m, needle)
            } else if is_active_place(m.active_case, needle) {
                do_inspect_place(m, needle)
            } else if needle == "rooms" or needle == "watches" {
                { ..m, inspect: "rooms", notice: "Inspecting rooms/watches." }
            } else if needle == "clues" or needle == "evidence" {
                { ..m, inspect: "clues", notice: "Inspecting witness dossier." }
            } else {
                { ..m, notice: "Nothing found for '${target}'. Try clues, rooms, or options." }
            }
        }
    }
}

is_active_person : CaseId, Str -> Bool
is_active_person = |cid, s| match cid {
    CaseId.Folio => match parse_folio_person(s) { Ok(_) => Bool.True, Err(_) => Bool.False }
    CaseId.Bell => match parse_bell_person(s) { Ok(_) => Bool.True, Err(_) => Bool.False }
    CaseId.Seal => match parse_seal_person(s) { Ok(_) => Bool.True, Err(_) => Bool.False }
}

is_active_place : CaseId, Str -> Bool
is_active_place = |cid, s| match cid {
    CaseId.Folio => match parse_folio_room(s) { Ok(_) => Bool.True, Err(_) => Bool.False }
    CaseId.Bell => match parse_bell_watch(s) { Ok(_) => Bool.True, Err(_) => Bool.False }
    CaseId.Seal => match parse_seal_room(s) { Ok(_) => Bool.True, Err(_) => Bool.False }
}

mark_related_clues : Model, CaseId, Str -> Model
mark_related_clues = |m, cid, keyword| {
    needle = RocText.lowercase(keyword)
    next_seen = List.fold(case_evidence_raw(cid), m.inspected, |acc, ev| {
        if Str.contains(RocText.lowercase(ev.text), needle) or Str.contains(RocText.lowercase(ev.id), needle) {
            add_inspected(acc, "${case_slug(cid)}:${RocText.lowercase(ev.id)}")
        } else {
            acc
        }
    })
    { ..m, inspected: next_seen }
}

related_clue_ids : CaseId, Str -> List(Str)
related_clue_ids = |cid, keyword| {
    needle = RocText.lowercase(keyword)
    List.fold(case_evidence_raw(cid), [], |acc, ev| {
        if Str.contains(RocText.lowercase(ev.text), needle) or Str.contains(RocText.lowercase(ev.id), needle) {
            List.append(acc, ev.id)
        } else {
            acc
        }
    })
}

do_inspect_person : Model, Str -> Model
do_inspect_person = |m, target| {
    cid = m.active_case
    if !is_active_person(cid, target) {
        { ..m, notice: "Unknown witness '${target}' for ${case_title(cid)}. Try options." }
    } else {
        m1 = mark_related_clues(m, cid, target)
        ids = related_clue_ids(cid, target)
        cited = if List.len(ids) == 0 { "none directly" } else { Str.join_with(ids, ", ") }
        { ..m1, inspect: "", notice: "Witness ${RocText.lowercase(target)} cited in: ${cited}. Use read <id>." }
    }
}

do_inspect_place : Model, Str -> Model
do_inspect_place = |m, target| {
    cid = m.active_case
    if !is_active_place(cid, target) {
        { ..m, notice: "Unknown place '${target}' for ${case_title(cid)}. Try rooms." }
    } else {
        m1 = mark_related_clues(m, cid, target)
        ids = related_clue_ids(cid, target)
        cited = if List.len(ids) == 0 { "none directly" } else { Str.join_with(ids, ", ") }
        { ..m1, inspect: "", notice: "Place ${RocText.lowercase(target)} cited in: ${cited}. Use read <id>." }
    }
}

# ---------------------------------------------------------------------------
# Notebook Mutations (set / clear / undo)
# ---------------------------------------------------------------------------

do_set_hypothesis : Model, Str, Str, Str -> Model
do_set_hypothesis = |m, who, place, item| match m.active_case {
    CaseId.Folio => set_folio(m, who, place, item)
    CaseId.Bell => set_bell(m, who, place, item)
    CaseId.Seal => set_seal(m, who, place, item)
}

set_folio : Model, Str, Str, Str -> Model
set_folio = |m, who, place, item| {
    match (parse_folio_person(who), parse_folio_room(place), parse_folio_item(item)) {
        (Ok(p), Ok(r), Ok(o)) => {
            others = List.keep_if(m.folio_rows, |row| folio_person_name(row.person) != folio_person_name(p))
            room_clash = List.find_first(others, |row| folio_room_name(row.room) == folio_room_name(r))
            item_clash = List.find_first(others, |row| folio_item_name(row.item) == folio_item_name(o))
            match (room_clash, item_clash) {
                (Ok(existing), _) => {
                    { ..m, notice: "${folio_person_name(existing.person)} already uses ${folio_room_name(r)}; clear ${RocText.lowercase(folio_person_name(existing.person))} first." }
                }
                (_, Ok(existing)) => {
                    { ..m, notice: "${folio_person_name(existing.person)} already holds ${folio_item_name(o)}; clear ${RocText.lowercase(folio_person_name(existing.person))} first." }
                }
                (Err(_), Err(_)) => {
                    row : Case.Assignment
                    row = { person: p, room: r, item: o }
                    next = {
                        ..m,
                        folio_undo: push_folio_undo(m.folio_undo, m.folio_rows, m.folio_solved),
                        folio_rows: List.append(others, row),
                        folio_solved: Bool.False,
                        inspect: "",
                        notice: "Noted: ${folio_person_name(p)} -> ${folio_room_name(r)} with ${folio_item_name(o)}.",
                    }
                    refresh_phase(next)
                }
            }
        }
        (Err(_), _, _) => { ..m, notice: "Unknown person '${who}'. Try: Mara, Orin, Rhea." }
        (_, Err(_), _) => { ..m, notice: "Unknown room '${place}'. Try: Dock, Loft, Gallery." }
        (_, _, Err(_)) => { ..m, notice: "Unknown object '${item}'. Try: Key, Note, Ribbon." }
    }
}

set_bell : Model, Str, Str, Str -> Model
set_bell = |m, who, place, item| {
    match (parse_bell_person(who), parse_bell_watch(place), parse_bell_item(item)) {
        (Ok(p), Ok(w), Ok(o)) => {
            others = List.keep_if(m.bell_rows, |row| bell_person_name(row.person) != bell_person_name(p))
            watch_clash = List.find_first(others, |row| bell_watch_name(row.watch) == bell_watch_name(w))
            item_clash = List.find_first(others, |row| bell_item_name(row.item) == bell_item_name(o))
            match (watch_clash, item_clash) {
                (Ok(existing), _) => {
                    { ..m, notice: "${bell_person_name(existing.person)} already holds ${bell_watch_name(w)}; clear ${RocText.lowercase(bell_person_name(existing.person))} first." }
                }
                (_, Ok(existing)) => {
                    { ..m, notice: "${bell_person_name(existing.person)} already holds ${bell_item_name(o)}; clear ${RocText.lowercase(bell_person_name(existing.person))} first." }
                }
                (Err(_), Err(_)) => {
                    row : Bell.Assignment
                    row = { person: p, watch: w, item: o }
                    next = {
                        ..m,
                        bell_undo: push_bell_undo(m.bell_undo, m.bell_rows, m.bell_solved),
                        bell_rows: List.append(others, row),
                        bell_solved: Bool.False,
                        inspect: "",
                        notice: "Noted: ${bell_person_name(p)} -> ${bell_watch_name(w)} with ${bell_item_name(o)}.",
                    }
                    refresh_phase(next)
                }
            }
        }
        (Err(_), _, _) => { ..m, notice: "Unknown person '${who}'. Try: Edda, Faris, Lio, Uma." }
        (_, Err(_), _) => { ..m, notice: "Unknown watch '${place}'. Try: Dawn, Midday, Dusk, Midnight." }
        (_, _, Err(_)) => { ..m, notice: "Unknown object '${item}'. Try: Compass, Quill, clapper, Ledger." }
    }
}

set_seal : Model, Str, Str, Str -> Model
set_seal = |m, who, place, item| {
    match (parse_seal_person(who), parse_seal_room(place), parse_seal_item(item)) {
        (Ok(p), Ok(r), Ok(o)) => {
            others = List.keep_if(m.seal_rows, |row| seal_person_name(row.person) != seal_person_name(p))
            room_clash = List.find_first(others, |row| seal_room_name(row.room) == seal_room_name(r))
            item_clash = List.find_first(others, |row| seal_item_name(row.item) == seal_item_name(o))
            match (room_clash, item_clash) {
                (Ok(existing), _) => {
                    { ..m, notice: "${seal_person_name(existing.person)} already uses ${seal_room_name(r)}; clear ${RocText.lowercase(seal_person_name(existing.person))} first." }
                }
                (_, Ok(existing)) => {
                    { ..m, notice: "${seal_person_name(existing.person)} already holds ${seal_item_name(o)}; clear ${RocText.lowercase(seal_person_name(existing.person))} first." }
                }
                (Err(_), Err(_)) => {
                    row : Seal.Assignment
                    row = { person: p, room: r, item: o }
                    next = {
                        ..m,
                        seal_undo: push_seal_undo(m.seal_undo, m.seal_rows, m.seal_solved),
                        seal_rows: List.append(others, row),
                        seal_solved: Bool.False,
                        inspect: "",
                        notice: "Noted: ${seal_person_name(p)} -> ${seal_room_name(r)} with ${seal_item_name(o)}.",
                    }
                    refresh_phase(next)
                }
            }
        }
        (Err(_), _, _) => { ..m, notice: "Unknown person '${who}'. Try: Ivo, Nera, Sol, Tavi." }
        (_, Err(_), _) => { ..m, notice: "Unknown room '${place}'. Try: Vault, Roof, Archive, Cellar." }
        (_, _, Err(_)) => { ..m, notice: "Unknown object '${item}'. Try: Lens, stamp, Map, Chalk." }
    }
}

do_clear_hypothesis : Model, Str -> Model
do_clear_hypothesis = |m, who| match m.active_case {
    CaseId.Folio => match parse_folio_person(who) {
        Ok(p) => {
            target = folio_person_name(p)
            kept = List.keep_if(m.folio_rows, |r| folio_person_name(r.person) != target)
            if List.len(kept) == List.len(m.folio_rows) {
                { ..m, notice: "No entry recorded for ${target}." }
            } else {
                next = {
                    ..m,
                    folio_undo: push_folio_undo(m.folio_undo, m.folio_rows, m.folio_solved),
                    folio_rows: kept,
                    folio_solved: Bool.False,
                    inspect: "",
                    notice: "Cleared hypothesis for ${target}.",
                }
                refresh_phase(next)
            }
        }
        Err(_) => { ..m, notice: "Unknown person '${who}'. Try: Mara, Orin, Rhea." }
    }
    CaseId.Bell => match parse_bell_person(who) {
        Ok(p) => {
            target = bell_person_name(p)
            kept = List.keep_if(m.bell_rows, |r| bell_person_name(r.person) != target)
            if List.len(kept) == List.len(m.bell_rows) {
                { ..m, notice: "No entry recorded for ${target}." }
            } else {
                next = {
                    ..m,
                    bell_undo: push_bell_undo(m.bell_undo, m.bell_rows, m.bell_solved),
                    bell_rows: kept,
                    bell_solved: Bool.False,
                    inspect: "",
                    notice: "Cleared hypothesis for ${target}.",
                }
                refresh_phase(next)
            }
        }
        Err(_) => { ..m, notice: "Unknown person '${who}'. Try: Edda, Faris, Lio, Uma." }
    }
    CaseId.Seal => match parse_seal_person(who) {
        Ok(p) => {
            target = seal_person_name(p)
            kept = List.keep_if(m.seal_rows, |r| seal_person_name(r.person) != target)
            if List.len(kept) == List.len(m.seal_rows) {
                { ..m, notice: "No entry recorded for ${target}." }
            } else {
                next = {
                    ..m,
                    seal_undo: push_seal_undo(m.seal_undo, m.seal_rows, m.seal_solved),
                    seal_rows: kept,
                    seal_solved: Bool.False,
                    inspect: "",
                    notice: "Cleared hypothesis for ${target}.",
                }
                refresh_phase(next)
            }
        }
        Err(_) => { ..m, notice: "Unknown person '${who}'. Try: Ivo, Nera, Sol, Tavi." }
    }
}

do_undo : Model -> Model
do_undo = |m| match m.active_case {
    CaseId.Folio => {
        n = List.len(m.folio_undo)
        if n == 0 {
            { ..m, notice: "Nothing to undo in The Missing Folio." }
        } else {
            prev = List.get(m.folio_undo, n - 1)
            match prev {
                Ok(snap) => {
                    next = {
                        ..m,
                        folio_rows: snap.rows,
                        folio_solved: snap.solved,
                        folio_undo: List.take_first(m.folio_undo, n - 1),
                        inspect: "",
                        notice: "Undid last edit in The Missing Folio.",
                    }
                    refresh_phase(next)
                }
                Err(_) => { ..m, notice: "Nothing to undo." }
            }
        }
    }
    CaseId.Bell => {
        n = List.len(m.bell_undo)
        if n == 0 {
            { ..m, notice: "Nothing to undo in The Bell at Midnight." }
        } else {
            prev = List.get(m.bell_undo, n - 1)
            match prev {
                Ok(snap) => {
                    next = {
                        ..m,
                        bell_rows: snap.rows,
                        bell_solved: snap.solved,
                        bell_undo: List.take_first(m.bell_undo, n - 1),
                        inspect: "",
                        notice: "Undid last edit in The Bell at Midnight.",
                    }
                    refresh_phase(next)
                }
                Err(_) => { ..m, notice: "Nothing to undo." }
            }
        }
    }
    CaseId.Seal => {
        n = List.len(m.seal_undo)
        if n == 0 {
            { ..m, notice: "Nothing to undo in The Misplaced Seal." }
        } else {
            prev = List.get(m.seal_undo, n - 1)
            match prev {
                Ok(snap) => {
                    next = {
                        ..m,
                        seal_rows: snap.rows,
                        seal_solved: snap.solved,
                        seal_undo: List.take_first(m.seal_undo, n - 1),
                        inspect: "",
                        notice: "Undid last edit in The Misplaced Seal.",
                    }
                    refresh_phase(next)
                }
                Err(_) => { ..m, notice: "Nothing to undo." }
            }
        }
    }
}

# ---------------------------------------------------------------------------
# Non-Spoiling Contradiction Hints
# ---------------------------------------------------------------------------

first_uninspected_clue : Model, CaseId -> Try(Case.Evidence, [AllRead])
first_uninspected_clue = |m, cid| {
    ordered = case_evidence_for_seed(cid, m.seed)
    match List.find_first(ordered, |ev| !is_inspected(m, cid, RocText.lowercase(ev.id))) {
        Ok(ev) => Ok(ev)
        Err(_) => Err(AllRead)
    }
}

partial_folio_contradiction : List(Case.Assignment) -> Try(Str, [None])
partial_folio_contradiction = |rows| {
    if List.any(rows, |r| folio_person_name(r.person) == "Mara" and folio_room_name(r.room) != "Loft") {
        Ok("watch")
    } else if List.any(rows, |r| folio_person_name(r.person) == "Orin" and folio_room_name(r.room) == "Dock") {
        Ok("register")
    } else if List.any(rows, |r| folio_room_name(r.room) == "Dock" and folio_item_name(r.item) != "Ribbon") {
        Ok("ribbon")
    } else if List.any(rows, |r| folio_person_name(r.person) == "Orin" and folio_item_name(r.item) != "Key") {
        Ok("key")
    } else {
        Err(None)
    }
}

partial_bell_contradiction : List(Bell.Assignment) -> Try(Str, [None])
partial_bell_contradiction = |rows| {
    people = List.fold(rows, Dict.empty(), |d, r| Dict.insert(d, bell_person_name(r.person), bell_watch_index(r.watch)))
    items = List.fold(rows, Dict.empty(), |d, r| Dict.insert(d, bell_item_name(r.item), bell_watch_index(r.watch)))
    uma_opt = Dict.get(people, "Uma")
    lio_opt = Dict.get(people, "Lio")
    edda_opt = Dict.get(people, "Edda")
    faris_opt = Dict.get(people, "Faris")
    compass_opt = Dict.get(items, "Compass")
    quill_opt = Dict.get(items, "Quill")
    clapper_opt = Dict.get(items, "BellClapper")
    ledger_opt = Dict.get(items, "Ledger")
    uma_bad = match uma_opt { Ok(w) => w != 3, Err(_) => Bool.False }
    relief_bad = match (lio_opt, uma_opt) { (Ok(lw), Ok(uw)) => lw + 1 != uw, _ => Bool.False }
    handover_bad = match (edda_opt, faris_opt) { (Ok(ew), Ok(fw)) => ew + 1 != fw, _ => Bool.False }
    ledger_bad = match (uma_opt, ledger_opt) { (Ok(uw), Ok(lw)) => uw != lw, _ => Bool.False }
    compass_bad = match (compass_opt, quill_opt) { (Ok(cw), Ok(qw)) => cw >= qw, _ => Bool.False }
    clapper_bad = match (quill_opt, clapper_opt) { (Ok(qw), Ok(bw)) => qw >= bw, _ => Bool.False }
    if uma_bad {
        Ok("midnight")
    } else if relief_bad {
        Ok("relief")
    } else if handover_bad {
        Ok("handover")
    } else if ledger_bad {
        Ok("ledger")
    } else if compass_bad {
        Ok("compass")
    } else if clapper_bad {
        Ok("clapper")
    } else {
        Err(None)
    }
}

partial_seal_contradiction : List(Seal.Assignment) -> Try(Str, [None])
partial_seal_contradiction = |rows| {
    if List.any(rows, |r| seal_person_name(r.person) == "Nera" and seal_room_name(r.room) != "Roof") {
        Ok("roof-watch")
    } else if List.any(rows, |r| seal_person_name(r.person) == "Tavi" and (seal_room_name(r.room) == "Vault" or seal_room_name(r.room) == "Archive")) {
        Ok("tavi-route")
    } else if List.any(rows, |r| seal_person_name(r.person) == "Sol" and (seal_room_name(r.room) != "Archive" and seal_room_name(r.room) != "Roof")) {
        Ok("sol-note")
    } else if List.any(rows, |r| seal_room_name(r.room) == "Vault" and seal_item_name(r.item) != "Map") {
        Ok("map-light")
    } else if List.any(rows, |r| seal_person_name(r.person) == "Tavi" and seal_item_name(r.item) != "Chalk") {
        Ok("chalk")
    } else if List.any(rows, |r| seal_person_name(r.person) == "Nera" and seal_item_name(r.item) == "Lens") {
        Ok("lens")
    } else {
        Err(None)
    }
}

partial_contradiction : Model, CaseId -> Try(Str, [None])
partial_contradiction = |m, cid| match cid {
    CaseId.Folio => partial_folio_contradiction(m.folio_rows)
    CaseId.Bell => partial_bell_contradiction(m.bell_rows)
    CaseId.Seal => partial_seal_contradiction(m.seal_rows)
}

do_hint : Model -> Model
do_hint = |m| {
    cid = m.active_case
    m1 = { ..m, hints_used: m.hints_used + 1, inspect: "" }
    if case_solved(m1, cid) {
        match next_unsolved_case(m1) {
            Ok(other) => { ..m1, notice: "Hint: This case is closed. Try case ${case_num(other)} (${case_title(other)})." }
            Err(_) => { ..m1, notice: "Hint: All 3 cases are solved (Grade ${final_grade(m1)}). Type next for a new archive." }
        }
    } else {
        match partial_contradiction(m1, cid) {
            Ok(clue_id) => {
                {
                    ..m1,
                    notice: "Hint: Re-check clue [${clue_id}]; a current entry conflicts with it.",
                }
            }
            Err(_) => {
                if case_filled_rows(m1, cid) == case_required_rows(cid) {
                    { ..m1, notice: "Hint: Grid is full and consistent so far; run submit to verify." }
                } else {
                    match first_uninspected_clue(m1, cid) {
                        Ok(ev) => {
                            { ..m1, notice: "Hint: No conflict in placed rows yet. Read clue [${ev.id}]." }
                        }
                        Err(_) => {
                            { ..m1, notice: "Hint: Placed rows match every clue. Assign remaining people." }
                        }
                    }
                }
            }
        }
    }
}

# ---------------------------------------------------------------------------
# Case Verification (submit / check / accuse)
# ---------------------------------------------------------------------------

## People in the active case with no hypothesis row yet, in cast order.
missing_people : Model, CaseId -> List(Str)
missing_people = |m, cid| match cid {
    CaseId.Folio =>
        List.keep_if(["Mara", "Orin", "Rhea"], |name| {
            !List.any(m.folio_rows, |r| folio_person_name(r.person) == name)
        })
    CaseId.Bell =>
        List.keep_if(["Edda", "Faris", "Lio", "Uma"], |name| {
            !List.any(m.bell_rows, |r| bell_person_name(r.person) == name)
        })
    CaseId.Seal =>
        List.keep_if(["Ivo", "Nera", "Sol", "Tavi"], |name| {
            !List.any(m.seal_rows, |r| seal_person_name(r.person) == name)
        })
}

incomplete_notice : Model, CaseId -> Str
incomplete_notice = |m, cid| {
    filled = case_filled_rows(m, cid).to_str()
    req = case_required_rows(cid).to_str()
    missing = missing_people(m, cid)
    if List.len(missing) == 0 {
        "Incomplete grid (${filled}/${req}). Assign every person."
    } else {
        "Incomplete grid (${filled}/${req}): missing ${Str.join_with(missing, ", ")}. Set each row, then submit."
    }
}

do_submit : Model -> Model
do_submit = |m| {
    cid = m.active_case
    base = { ..m, attempts: m.attempts + 1, inspect: "" }
    match cid {
        CaseId.Folio => match Case.submit(base.folio_rows) {
            Ok({}) => {
                next = refresh_phase({ ..base, folio_solved: Bool.True })
                { ..next, notice: solved_notice(next, cid) }
            }
            Err(Case.Failure.IncompleteGrid) => {
                { ..base, notice: incomplete_notice(base, cid) }
            }
            Err(Case.Failure.Contradiction(clue_id)) => {
                text = match find_clue_text(cid, clue_id) { Ok(t) => t, Err(_) => "witness testimony" }
                {
                    ..base,
                    inspected: add_inspected(base.inspected, "folio:${RocText.lowercase(clue_id)}"),
                    notice: "Contradiction [${clue_id}]: ${text}",
                }
            }
        }
        CaseId.Bell => match Bell.submit(base.bell_rows) {
            Ok({}) => {
                next = refresh_phase({ ..base, bell_solved: Bool.True })
                { ..next, notice: solved_notice(next, cid) }
            }
            Err(Bell.Failure.IncompleteGrid) => {
                { ..base, notice: incomplete_notice(base, cid) }
            }
            Err(Bell.Failure.Contradiction(clue_id)) => {
                text = match find_clue_text(cid, clue_id) { Ok(t) => t, Err(_) => "witness testimony" }
                {
                    ..base,
                    inspected: add_inspected(base.inspected, "bell:${RocText.lowercase(clue_id)}"),
                    notice: "Contradiction [${clue_id}]: ${text}",
                }
            }
        }
        CaseId.Seal => match Seal.submit(base.seal_rows) {
            Ok({}) => {
                next = refresh_phase({ ..base, seal_solved: Bool.True })
                { ..next, notice: solved_notice(next, cid) }
            }
            Err(Seal.Failure.IncompleteGrid) => {
                { ..base, notice: incomplete_notice(base, cid) }
            }
            Err(Seal.Failure.Contradiction(clue_id)) => {
                text = match find_clue_text(cid, clue_id) { Ok(t) => t, Err(_) => "witness testimony" }
                {
                    ..base,
                    inspected: add_inspected(base.inspected, "seal:${RocText.lowercase(clue_id)}"),
                    notice: "Contradiction [${clue_id}]: ${text}",
                }
            }
        }
    }
}

solved_notice : Model, CaseId -> Str
solved_notice = |m, cid| {
    tok = case_token(m, cid)
    match next_unsolved_case(m) {
        Ok(other) => "Case ${case_num(cid)} solved (${tok}). Type next for Case ${case_num(other)}: ${case_title(other)}."
        Err(_) => "CONSPIRACY SOLVED! All 3 cases closed (${tok}). Grade ${final_grade(m)}, score ${score_of(m).to_str()}. Type next for a new archive."
    }
}

# ---------------------------------------------------------------------------
# Case-Local AC1 Save / Load
# ---------------------------------------------------------------------------

do_save_case : Model -> Model
do_save_case = |m| {
    tok = case_token(m, m.active_case)
    if tok == "" {
        { ..m, notice: "Unable to encode notebook token." }
    } else {
        { ..m, inspect: "", notice: "Saved token: ${tok}" }
    }
}

do_load_case : Model, Str -> Model
do_load_case = |m, token| {
    match m.active_case {
        CaseId.Folio => match Notebook.load(token) {
            Ok(snap) => {
                next = refresh_phase({
                    ..m,
                    folio_undo: push_folio_undo(m.folio_undo, m.folio_rows, m.folio_solved),
                    folio_rows: snap.rows,
                    folio_solved: snap.solved,
                    inspect: "",
                    notice: "Loaded Case 1 notebook (${if snap.solved { "solved" } else { "open" }}).",
                })
                next
            }
            Err(_) => { ..m, notice: "Invalid Case 1 token. Expected canonical AC1:folio:..." }
        }
        CaseId.Bell => match BellNotebook.load(token) {
            Ok(snap) => {
                next = refresh_phase({
                    ..m,
                    bell_undo: push_bell_undo(m.bell_undo, m.bell_rows, m.bell_solved),
                    bell_rows: snap.rows,
                    bell_solved: snap.solved,
                    inspect: "",
                    notice: "Loaded Case 2 notebook (${if snap.solved { "solved" } else { "open" }}).",
                })
                next
            }
            Err(_) => { ..m, notice: "Invalid Case 2 token. Expected canonical AC1:bell:..." }
        }
        CaseId.Seal => match SealNotebook.load(token) {
            Ok(snap) => {
                next = refresh_phase({
                    ..m,
                    seal_undo: push_seal_undo(m.seal_undo, m.seal_rows, m.seal_solved),
                    seal_rows: snap.rows,
                    seal_solved: snap.solved,
                    inspect: "",
                    notice: "Loaded Case 3 notebook (${if snap.solved { "solved" } else { "open" }}).",
                })
                next
            }
            Err(_) => { ..m, notice: "Invalid Case 3 token. Expected canonical AC1:seal:..." }
        }
    }
}

# ---------------------------------------------------------------------------
# Graph Records & Scoring
# ---------------------------------------------------------------------------

## Live score, derived entirely from existing state (no new counters, so
## snapshot/records formats are unchanged): +1000 per case solved, +10 per
## distinct clue inspected (the inspected set dedupes, so re-reading a clue
## cannot farm points), -25 per hint, -50 per submit beyond one clean
## submit per case. Floored at 0.
score_of : Model -> U64
score_of = |m| {
    solved = cases_solved_count(m)
    clue_pts = List.len(m.inspected) * 10
    base = solved * 1000 + clue_pts
    # Brute force is not free: one clean submit per case, then -50 each.
    extra_attempts = if m.attempts > 3 { m.attempts - 3 } else { 0 }
    penalty = m.hints_used * 25 + extra_attempts * 50
    if base > penalty { base - penalty } else { 0 }
}

## End-of-archive grade from the live score. A clean 3-case solve scores
## 3000 (Grade S); clue inspection offsets a hint or two, while repeated
## hints / brute-force submits step the grade down.
final_grade : Model -> Str
final_grade = |m| {
    pts = score_of(m)
    if pts >= 3000 {
        "S"
    } else if pts >= 2700 {
        "A"
    } else if pts >= 2200 {
        "B"
    } else {
        "C"
    }
}

graph_triples : Model -> List(GraphTriple)
graph_triples = |m| {
    ns = "id.archivists-conspiracy/v1"
    header = [
        { s: "${ns}:archive", p: "dossier", o: dossier_code(m.seed) },
        { s: "${ns}:archive", p: "active_case", o: case_slug(m.active_case) },
        { s: "${ns}:archive", p: "cases_solved", o: cases_solved_count(m).to_str() },
        { s: "${ns}:archive", p: "attempts", o: m.attempts.to_str() },
    ]
    case_meta = List.fold([CaseId.Folio, CaseId.Bell, CaseId.Seal], [], |acc, cid| {
        slug = case_slug(cid)
        subj = "${ns}:case:${slug}"
        rows = [
            { s: subj, p: "status", o: case_status_tag(m, cid) },
            { s: subj, p: "filled", o: "${case_filled_rows(m, cid).to_str()}/${case_required_rows(cid).to_str()}" },
            { s: subj, p: "token", o: case_token(m, cid) },
        ]
        with_solved = if case_solved(m, cid) {
            List.append(rows, { s: subj, p: "solved", o: "true" })
        } else {
            rows
        }
        List.concat(acc, with_solved)
    })
    ev_triples = List.map(m.inspected, |key| {
        { s: "${ns}:evidence:${key}", p: "inspected", o: "true" }
    })
    folio_triples = List.map(m.folio_rows, |r| {
        p = RocText.lowercase(folio_person_name(r.person))
        { s: "${ns}:deduction:folio:${p}", p: "assigned", o: "${RocText.lowercase(folio_room_name(r.room))}+${RocText.lowercase(folio_item_name(r.item))}" }
    })
    bell_triples = List.map(m.bell_rows, |r| {
        p = RocText.lowercase(bell_person_name(r.person))
        { s: "${ns}:deduction:bell:${p}", p: "assigned", o: "${RocText.lowercase(bell_watch_name(r.watch))}+${RocText.lowercase(bell_item_name(r.item))}" }
    })
    seal_triples = List.map(m.seal_rows, |r| {
        p = RocText.lowercase(seal_person_name(r.person))
        { s: "${ns}:deduction:seal:${p}", p: "assigned", o: "${RocText.lowercase(seal_room_name(r.room))}+${RocText.lowercase(seal_item_name(r.item))}" }
    })
    List.concat(
        List.concat(header, case_meta),
        List.concat(ev_triples, List.concat(folio_triples, List.concat(bell_triples, seal_triples))),
    )
}

records : Model -> Str
records = |m| {
    solved = cases_solved_count(m)
    pts = score_of(m)
    summary = "Archivist's Conspiracy ${m.phase}: ${solved.to_str()}/3 cases solved, attempts ${m.attempts.to_str()}, score ${pts.to_str()}"
    app_result = Str.join_with([
        "{\"app_id\":\"archivists-conspiracy\"",
        "\"result_kind\":\"completion\"",
        "\"players\":[\"p1\"]",
        "\"score\":${pts.to_str()}",
        "\"outcome\":${JsonText.quote(m.phase)}",
        "\"summary\":${JsonText.quote(summary)}}",
    ], ",")
    case_tokens = Str.join_with([
        "{\"folio\":${JsonText.quote(case_token(m, CaseId.Folio))}",
        "\"bell\":${JsonText.quote(case_token(m, CaseId.Bell))}",
        "\"seal\":${JsonText.quote(case_token(m, CaseId.Seal))}}",
    ], ",")
    triples_json = Str.join_with(
        List.map(graph_triples(m), |t| "{\"subject\":${JsonText.quote(t.s)},\"predicate\":${JsonText.quote(t.p)},\"object\":${JsonText.quote(t.o)}}"),
        ",",
    )
    Str.join_with([
        "{\"app_id\":\"archivists-conspiracy\"",
        "\"seed\":${m.seed.to_str()}",
        "\"dossier\":${JsonText.quote(dossier_code(m.seed))}",
        "\"active_case\":${JsonText.quote(case_slug(m.active_case))}",
        "\"cases_solved\":${solved.to_str()}",
        "\"total_cases\":3",
        "\"attempts\":${m.attempts.to_str()}",
        "\"hints_used\":${m.hints_used.to_str()}",
        "\"inspected_count\":${List.len(m.inspected).to_str()}",
        "\"outcome\":${JsonText.quote(m.phase)}",
        "\"score\":${pts.to_str()}",
        "\"case_tokens\":${case_tokens}",
        "\"graph_records\":[${triples_json}]",
        "\"app_result\":${app_result}}",
    ], ",")
}

# ---------------------------------------------------------------------------
# View & Layout (Escape-free ASCII, <= 78 cols)
# ---------------------------------------------------------------------------

view : Model -> Str
view = |m| {
    if m.inspect == "records" {
        records(m)
    } else if m.inspect == "help" {
        view_help(m)
    } else if m.inspect == "cases" {
        view_cases(m)
    } else if m.inspect == "clues" {
        view_clues(m)
    } else if m.inspect == "options" {
        view_options(m)
    } else if m.inspect == "rooms" {
        view_rooms(m)
    } else if m.inspect == "timeline" {
        view_timeline(m)
    } else if m.inspect == "graph" {
        view_graph(m)
    } else {
        view_main(m)
    }
}

stdio_view : Model -> Str
stdio_view = |m| if m.inspect == "records" { records(m) } else { view(m) }

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |_m| OptionalCap.fallback_on_refused(Unavailable, "{}")

clamp_lines : List(Str) -> Str
clamp_lines = |lines| {
    wrapped = List.fold(lines, [], |acc, line| {
        if List.len(Str.to_utf8(line)) <= max_line_cols {
            List.append(acc, line)
        } else {
            List.concat(acc, wrap_text(line, max_line_cols))
        }
    })
    Str.join_with(wrapped, "\n")
}

header_lines : Model -> List(Str)
header_lines = |m| {
    solved = cases_solved_count(m)
    cid = m.active_case
    l1 = "=== ARCHIVIST'S CONSPIRACY ===  ${dossier_code(m.seed)} | Solved ${solved.to_str()}/3 | Score ${score_of(m).to_str()}"
    l2 = "Case ${case_num(cid)}: ${case_title(cid)} [${case_status_tag(m, cid)}]"
    l3 = "Rows ${case_filled_rows(m, cid).to_str()}/${case_required_rows(cid).to_str()} | Clues inspected ${List.len(m.inspected).to_str()} | Attempts ${m.attempts.to_str()} | Hints ${m.hints_used.to_str()}"
    base = [l1, l2, l3, "------------------------------------------------------------------------------"]
    if solved == 3 {
        banner = "*** CONSPIRACY SOLVED! Grade ${final_grade(m)} | Score ${score_of(m).to_str()} | Type next: new archive ***"
        List.concat(base, [banner])
    } else {
        base
    }
}

footer_lines : Model -> List(Str)
footer_lines = |m| {
    notice_wrapped = wrap_text("> ${m.notice}", max_line_cols)
    # Declared button row: [Label command] pairs, 76 cols (the fully spaced
    # row would be 79). Last word of each bracket is the command to send.
    buttons = "[Clues clues][Hint hint] [Submit submit][Undo undo] [Cases cases][Help help]"
    List.concat(
        ["------------------------------------------------------------------------------"],
        List.concat(
            notice_wrapped,
            ["Cmd: read <id> | set <who> <where> <item> | hint | submit | help", buttons],
        ),
    )
}

view_main : Model -> Str
view_main = |m| {
    cid = m.active_case
    board = render_active_board(m)
    clue_line = {
        ids = List.map(case_evidence_for_seed(cid, m.seed), |ev| {
            mark = if is_inspected(m, cid, RocText.lowercase(ev.id)) { "*" } else { " " }
            "[${mark}]${ev.id}"
        })
        "Clues: ${Str.join_with(ids, " ")}"
    }
    tok_line = "Token: ${case_token(m, cid)}"
    clamp_lines(
        List.concat(
            header_lines(m),
            List.concat(
                board,
                List.concat(["", clue_line, tok_line], footer_lines(m)),
            ),
        ),
    )
}

render_active_board : Model -> List(Str)
render_active_board = |m| match m.active_case {
    CaseId.Folio => {
        head = ["NOTEBOOK (3/3 unique: person -> room + object)"]
        rows = List.map([Case.Person.Mara, Case.Person.Orin, Case.Person.Rhea], |p| {
            pname = folio_person_name(p)
            match List.find_first(m.folio_rows, |r| folio_person_name(r.person) == pname) {
                Ok(r) => "  ${RocText.pad_right(pname, 6)} -> ${RocText.pad_right(folio_room_name(r.room), 8)} | ${folio_item_name(r.item)}"
                Err(_) => "  ${RocText.pad_right(pname, 6)} -> --       | --"
            }
        })
        List.concat(head, rows)
    }
    CaseId.Bell => {
        head = ["NOTEBOOK (4/4 unique: person -> watch + object)"]
        rows = List.map([Bell.Person.Edda, Bell.Person.Faris, Bell.Person.Lio, Bell.Person.Uma], |p| {
            pname = bell_person_name(p)
            match List.find_first(m.bell_rows, |r| bell_person_name(r.person) == pname) {
                Ok(r) => "  ${RocText.pad_right(pname, 6)} -> ${RocText.pad_right(bell_watch_name(r.watch), 8)} | ${bell_item_name(r.item)}"
                Err(_) => "  ${RocText.pad_right(pname, 6)} -> --       | --"
            }
        })
        List.concat(head, rows)
    }
    CaseId.Seal => {
        head = ["NOTEBOOK (4/4 unique: person -> room + object)"]
        rows = List.map([Seal.Person.Ivo, Seal.Person.Nera, Seal.Person.Sol, Seal.Person.Tavi], |p| {
            pname = seal_person_name(p)
            match List.find_first(m.seal_rows, |r| seal_person_name(r.person) == pname) {
                Ok(r) => "  ${RocText.pad_right(pname, 6)} -> ${RocText.pad_right(seal_room_name(r.room), 8)} | ${seal_item_name(r.item)}"
                Err(_) => "  ${RocText.pad_right(pname, 6)} -> --       | --"
            }
        })
        List.concat(head, rows)
    }
}

view_cases : Model -> Str
view_cases = |m| {
    rows = List.map([CaseId.Folio, CaseId.Bell, CaseId.Seal], |cid| {
        mark = if case_slug(cid) == case_slug(m.active_case) { ">" } else { " " }
        filled = case_filled_rows(m, cid).to_str()
        req = case_required_rows(cid).to_str()
        st = case_status_tag(m, cid)
        "${mark} [${case_num(cid)}] ${RocText.pad_right(case_title(cid), 22)} ${filled}/${req}  ${st}"
    })
    clamp_lines(List.concat(header_lines(m), List.concat(["CASE ARCHIVE (switch with: case 1 | case 2 | case 3)"], List.concat(rows, footer_lines(m)))))
}

view_clues : Model -> Str
view_clues = |m| {
    cid = m.active_case
    ordered = case_evidence_for_seed(cid, m.seed)
    lines = List.fold(ordered, ["WITNESS CLUES (${case_title(cid)}):"], |acc, ev| {
        mark = if is_inspected(m, cid, RocText.lowercase(ev.id)) { "x" } else { " " }
        wrapped = wrap_text("[${mark}] ${ev.id}: ${ev.text}", max_line_cols - 2)
        List.concat(acc, List.map(wrapped, |l| "  ${l}"))
    })
    clamp_lines(List.concat(header_lines(m), List.concat(lines, footer_lines(m))))
}

view_options : Model -> Str
view_options = |m| {
    body = match m.active_case {
        CaseId.Folio => [
            "CAST & ITEMS (Case 1: The Missing Folio):",
            "  People : Mara, Orin, Rhea",
            "  Rooms  : Dock, Loft, Gallery",
            "  Objects: Key, Note, Ribbon",
            "  Example: set <person> <room> <object>",
        ]
        CaseId.Bell => [
            "CAST & ITEMS (Case 2: The Bell at Midnight):",
            "  People : Edda, Faris, Lio, Uma",
            "  Watches: Dawn -> Midday -> Dusk -> Midnight (ordered)",
            "  Objects: Compass, Quill, BellClapper (clapper), Ledger",
            "  Example: set <person> <watch> <object>",
        ]
        CaseId.Seal => [
            "CAST & ITEMS (Case 3: The Misplaced Seal):",
            "  People : Ivo, Nera, Sol, Tavi",
            "  Rooms  : Vault, Roof, Archive, Cellar",
            "  Objects: Lens, SealStamp (stamp), Map, Chalk",
            "  Example: set <person> <room> <object>",
        ]
    }
    clamp_lines(List.concat(header_lines(m), List.concat(body, footer_lines(m))))
}

view_rooms : Model -> Str
view_rooms = |m| {
    body = match m.active_case {
        CaseId.Folio => {
            rows = List.map([Case.Room.Dock, Case.Room.Loft, Case.Room.Gallery], |room| {
                rname = folio_room_name(room)
                occupant = match List.find_first(m.folio_rows, |r| folio_room_name(r.room) == rname) {
                    Ok(r) => "${folio_person_name(r.person)} (${folio_item_name(r.item)})"
                    Err(_) => "(unassigned)"
                }
                "  ${RocText.pad_right(rname, 9)}: ${occupant}"
            })
            List.concat(["ROOMS (Case 1: The Missing Folio):"], rows)
        }
        CaseId.Bell => render_bell_chronology(m)
        CaseId.Seal => {
            rows = List.map([Seal.Room.Vault, Seal.Room.Roof, Seal.Room.Archive, Seal.Room.Cellar], |room| {
                rname = seal_room_name(room)
                occupant = match List.find_first(m.seal_rows, |r| seal_room_name(r.room) == rname) {
                    Ok(r) => "${seal_person_name(r.person)} (${seal_item_name(r.item)})"
                    Err(_) => "(unassigned)"
                }
                "  ${RocText.pad_right(rname, 9)}: ${occupant}"
            })
            List.concat(["ROOMS (Case 3: The Misplaced Seal):"], rows)
        }
    }
    clamp_lines(List.concat(header_lines(m), List.concat(body, footer_lines(m))))
}

render_bell_chronology : Model -> List(Str)
render_bell_chronology = |m| {
    match Bell.chronology(m.bell_rows) {
        Ok(entries) => {
            rows = List.map(entries, |entry| {
                wname = bell_watch_name(entry.watch)
                slot = match entry.hypotheses {
                    [] => "(empty)"
                    [r] => "${bell_person_name(r.person)} (${bell_item_name(r.item)})"
                    _ => "(conflict)"
                }
                "  ${RocText.pad_right(wname, 9)}: ${slot}"
            })
            List.concat(["CHRONOLOGY (Dawn -> Midnight via Bell.chronology):"], rows)
        }
        Err(_) => ["CHRONOLOGY: ambiguous duplicate assignments in Bell notebook."]
    }
}

view_timeline : Model -> Str
view_timeline = |m| {
    body = match m.active_case {
        CaseId.Bell => render_bell_chronology(m)
        _ => List.concat(
            ["NOTE: Ordered watch timeline is for Case 2 (Bell)."],
            render_bell_chronology(m),
        )
    }
    clamp_lines(List.concat(header_lines(m), List.concat(body, footer_lines(m))))
}

view_graph : Model -> Str
view_graph = |m| {
    triples = List.take_first(graph_triples(m), 18)
    rows = List.map(triples, |t| "  ${t.s} | ${t.p} | ${t.o}")
    clamp_lines(
        List.concat(
            header_lines(m),
            List.concat(["ID GRAPH RECORDS (id.archivists-conspiracy/v1):"], List.concat(rows, footer_lines(m))),
        ),
    )
}

view_help : Model -> Str
view_help = |m| {
    body = [
        "COMMANDS:",
        "  case 1|2|3 (folio|bell|seal)  Switch active mystery case",
        "  cases / progress              Overview of all 3 cases",
        "  clues / evidence              Read witness dossier for active case",
        "  read <id> / inspect <target>  Inspect clue, witness, or room/watch",
        "  rooms / timeline / options    Inspect board, Bell chronology, cast",
        "  set <who> <where> <item>      Record or revise a hypothesis row",
        "  clear <who> | undo            Remove row or revert last edit",
        "  hint                          Non-spoiling contradiction hint",
        "  submit / check / accuse       Verify active case grid",
        "  next                          Next case, or seed+1 archive when won",
        "  Score: +1000/case +10/clue -25/hint -50/extra submit (grade S/A/B/C)",
        "  save | load <AC1:...>         Case notebook AC1 token",
        "  graph | records               Toggle graph triples or JSON export",
        "  seed <n> | restart | reset    Set seed, clear case, or reset all",
    ]
    clamp_lines(List.concat(header_lines(m), List.concat(body, footer_lines(m))))
}

# ---------------------------------------------------------------------------
# Canonical Versioned Snapshot / Restore (AC1:<seed>:<count>:<tape>)
# ---------------------------------------------------------------------------

snapshot : Model -> Str
snapshot = |m| {
    count = List.len(m.command_log)
    tape = Str.join_with(m.command_log, ";")
    "AC1:${m.seed.to_str()}:${count.to_str()}:${tape}"
}

split_header3 : Str -> Try((Str, Str, Str, Str), [Invalid])
split_header3 = |raw| {
    bytes = Str.to_utf8(raw)
    colons = List.fold(bytes, { idx: 0, found: [] }, |st, b| {
        next_found = if b == 58 and List.len(st.found) < 3 {
            List.append(st.found, st.idx)
        } else {
            st.found
        }
        { idx: st.idx + 1, found: next_found }
    }).found
    match colons {
        [c0, c1, c2] => {
            s0 = slice_str(bytes, 0, c0)
            s1 = slice_str(bytes, c0 + 1, c1)
            s2 = slice_str(bytes, c1 + 1, c2)
            s3 = slice_str(bytes, c2 + 1, List.len(bytes))
            match (s0, s1, s2, s3) {
                (Ok(a), Ok(b), Ok(c), Ok(d)) => Ok((a, b, c, d))
                _ => Err(Invalid)
            }
        }
        _ => Err(Invalid)
    }
}

slice_str : List(U8), U64, U64 -> Try(Str, [Invalid])
slice_str = |bytes, start, end| {
    if start > end or end > List.len(bytes) {
        Err(Invalid)
    } else {
        part = List.take_first(List.drop_first(bytes, start), end - start)
        match Str.from_utf8(part) {
            Ok(s) => Ok(s)
            Err(_) => Err(Invalid)
        }
    }
}

restore : Str -> Model
restore = |raw| {
    match split_header3(raw) {
        Ok(("AC1", seed_str, count_str, tape)) => {
            match (RocText.canonical_u64(seed_str), RocText.canonical_u64(count_str)) {
                (Ok(seed), Ok(count)) => {
                    if seed >= max_seed or count > max_command_log {
                        init(0)
                    } else if count == 0 {
                        if tape == "" { init(seed) } else { init(0) }
                    } else {
                        cmds = Str.split_on(tape, ";")
                        if List.len(cmds) != count or List.any(cmds, |c| c == "") {
                            init(0)
                        } else {
                            replayed = List.fold(cmds, init(seed), |acc, cmd| update(acc, 1, cmd))
                            if snapshot(replayed) == raw { replayed } else { init(0) }
                        }
                    }
                }
                _ => init(0)
            }
        }
        _ => init(0)
    }
}

# ---------------------------------------------------------------------------
# Test Helpers & Authored Tests
# ---------------------------------------------------------------------------

play : Model, List(Str) -> Model
play = |start, cmds| List.fold(cmds, start, |acc, c| update(acc, 1, c))

same_model : Model, Model -> Bool
same_model = |a, b| {
    snapshot(a) == snapshot(b) and
        records(a) == records(b) and
        view(a) == view(b) and
        a.seed == b.seed and
        a.attempts == b.attempts and
        a.hints_used == b.hints_used and
        a.phase == b.phase and
        cases_solved_count(a) == cases_solved_count(b)
}

all_lines_fit : Str -> Bool
all_lines_fit = |text| {
    List.all(Str.split_on(text, "\n"), |line| List.len(Str.to_utf8(line)) <= max_line_cols)
}

no_escape_bytes : Str -> Bool
no_escape_bytes = |text| !List.any(Str.to_utf8(text), |b| b == 27)

solve_folio : Model -> Model
solve_folio = |m| play(m, [
    "case 1",
    "set Mara Loft Note",
    "set Orin Gallery Key",
    "set Rhea Dock Ribbon",
    "submit",
])

solve_bell : Model -> Model
solve_bell = |m| play(m, [
    "case 2",
    "set Edda Dawn Compass",
    "set Faris Midday Quill",
    "set Lio Dusk BellClapper",
    "set Uma Midnight Ledger",
    "submit",
])

solve_seal : Model -> Model
solve_seal = |m| play(m, [
    "case 3",
    "set Ivo Vault Map",
    "set Nera Roof SealStamp",
    "set Sol Archive Lens",
    "set Tavi Cellar Chalk",
    "submit",
])

# 1. init(0) starts on Case 1 with empty notebooks, 0 solved, valid AC1 tokens.
expect {
    m = init(0)
    case_slug(m.active_case) == "folio" and
        m.seed == 0 and
        cases_solved_count(m) == 0 and
        m.attempts == 0 and
        m.phase == "playing" and
        case_token(m, CaseId.Folio) == "AC1:folio:--,--,--:0" and
        case_token(m, CaseId.Bell) == "AC1:bell:--,--,--,--:0" and
        case_token(m, CaseId.Seal) == "AC1:seal:--,--,--,--:0"
}

# 2. Deterministic seed support rotates clue order and updates dossier code.
expect {
    m0 = init(0)
    m1 = init(42)
    m2 = update(m0, 1, "seed 42")
    same_model(m1, m2) and
        dossier_code(m0.seed) != dossier_code(m1.seed) and
        List.map(case_evidence_for_seed(CaseId.Folio, 0), |e| e.id) != List.map(case_evidence_for_seed(CaseId.Folio, 1), |e| e.id) and
        Str.contains(records(m1), "\"seed\":42")
}

# 3. seed rejects malformed, leading-zero, and out-of-range inputs.
expect {
    m0 = init(5)
    m1 = update(m0, 1, "seed abc")
    m2 = update(m0, 1, "seed 1000000")
    m3 = update(m0, 1, "seed 01")
    m1.seed == 5 and m2.seed == 5 and m3.seed == 5
}

# 4. Case switching preserves each case notebook in memory.
expect {
    m = play(init(0), [
        "set Mara Loft Note",
        "case 2",
        "set Uma Midnight Ledger",
        "case 3",
        "set Tavi Cellar Chalk",
        "case 1",
    ])
    List.len(m.folio_rows) == 1 and
        List.len(m.bell_rows) == 1 and
        List.len(m.seal_rows) == 1 and
        case_slug(m.active_case) == "folio"
}

# 5. Inspecting clues, witnesses, and rooms tracks inspected entries without dupes.
expect {
    m = play(init(0), [
        "read watch",
        "read watch",
        "witness orin",
        "room dock",
        "clues",
    ])
    is_inspected(m, CaseId.Folio, "watch") and
        is_inspected(m, CaseId.Folio, "register") and
        is_inspected(m, CaseId.Folio, "ribbon") and
        List.len(m.inspected) == 4 and
        Str.contains(view(m), "[x] watch:")
}

# 6. Case 1 set records and revises a hypothesis for the same person.
expect {
    m1 = update(init(0), 1, "set Mara Dock Key")
    m2 = update(m1, 1, "set Mara Loft Note")
    List.len(m2.folio_rows) == 1 and
        Str.contains(view(m2), "Loft") and
        Str.contains(view(m2), "Note")
}

# 7. Case 1 set rejects room and object collisions cleanly.
expect {
    m0 = update(init(0), 1, "set Mara Loft Note")
    m1 = update(m0, 1, "set Orin Loft Key")
    m2 = update(m0, 1, "set Orin Gallery Note")
    List.len(m1.folio_rows) == 1 and
        List.len(m2.folio_rows) == 1 and
        Str.contains(m1.notice, "already uses Loft") and
        Str.contains(m2.notice, "already holds Note")
}

# 8. Case 1 clear removes only the targeted person.
expect {
    m = play(init(0), [
        "set Mara Loft Note",
        "set Orin Gallery Key",
        "clear Mara",
    ])
    List.len(m.folio_rows) == 1 and
        Str.contains(m.notice, "Cleared hypothesis for Mara")
}

# 9. Case 1 incomplete submit reports IncompleteGrid and increments attempts.
expect {
    m = play(init(0), ["set Mara Loft Note", "submit"])
    m.attempts == 1 and
        !m.folio_solved and
        Str.contains(m.notice, "Incomplete grid (1/3)")
}

# 10. Case 1 wrong-deduction feedback names watch, register, ribbon, key.
expect {
    bad_watch = play(init(0), ["set Mara Gallery Note", "set Orin Loft Key", "set Rhea Dock Ribbon", "submit"])
    bad_reg = play(init(0), ["set Mara Loft Note", "set Orin Dock Ribbon", "set Rhea Gallery Key", "submit"])
    bad_rib = play(init(0), ["set Mara Loft Key", "set Orin Gallery Note", "set Rhea Dock Ribbon", "submit"])
    bad_rib2 = play(init(0), ["set Mara Loft Note", "set Orin Gallery Ribbon", "set Rhea Dock Key", "submit"])
    bad_key = play(init(0), ["set Mara Loft Key", "set Orin Gallery Note", "set Rhea Dock Ribbon", "submit"])
    Str.contains(bad_watch.notice, "[watch]") and
        Str.contains(bad_reg.notice, "[register]") and
        Str.contains(bad_rib.notice, "[key]") and
        Str.contains(bad_rib2.notice, "[ribbon]") and
        Str.contains(bad_key.notice, "[key]")
}

# 11. Case 1 full deduction solves The Missing Folio with canonical AC1 token.
expect {
    m = solve_folio(init(0))
    m.folio_solved and
        cases_solved_count(m) == 1 and
        m.attempts == 1 and
        case_token(m, CaseId.Folio) == "AC1:folio:ln,gk,dr:1"
}

# 12. Case 2 set, collision guard, and Bell.chronology timeline view.
expect {
    m0 = play(init(0), ["case 2", "set Edda Dawn Compass", "set Uma Midnight Ledger"])
    clash = update(m0, 1, "set Faris Dawn Quill")
    tl = view(update(m0, 1, "timeline"))
    List.len(clash.bell_rows) == 2 and
        Str.contains(tl, "Dawn") and
        Str.contains(tl, "Midday   : (empty)") and
        Str.contains(tl, "Dusk     : (empty)") and
        Str.contains(tl, "Midnight : Uma (Ledger)")
}

# 13. Case 2 wrong-deduction feedback names midnight, relief, handover, ledger, compass, clapper.
expect {
    c_mid = play(init(0), ["bell", "set Edda Dawn Compass", "set Faris Midday Quill", "set Lio Midnight BellClapper", "set Uma Dusk Ledger", "submit"])
    c_rel = play(init(0), ["bell", "set Edda Dawn Compass", "set Faris Dusk Quill", "set Lio Midday BellClapper", "set Uma Midnight Ledger", "submit"])
    c_hand = play(init(0), ["bell", "set Edda Midday Compass", "set Faris Dawn Quill", "set Lio Dusk BellClapper", "set Uma Midnight Ledger", "submit"])
    c_led = play(init(0), ["bell", "set Edda Dawn Compass", "set Faris Midday Quill", "set Lio Dusk Ledger", "set Uma Midnight BellClapper", "submit"])
    c_comp = play(init(0), ["bell", "set Edda Dawn Quill", "set Faris Midday Compass", "set Lio Dusk BellClapper", "set Uma Midnight Ledger", "submit"])
    c_clap = play(init(0), ["bell", "set Edda Dawn Compass", "set Faris Midday BellClapper", "set Lio Dusk Quill", "set Uma Midnight Ledger", "submit"])
    Str.contains(c_mid.notice, "[midnight]") and
        Str.contains(c_rel.notice, "[relief]") and
        Str.contains(c_hand.notice, "[handover]") and
        Str.contains(c_led.notice, "[ledger]") and
        Str.contains(c_comp.notice, "[compass]") and
        Str.contains(c_clap.notice, "[clapper]")
}

# 14. Case 2 full deduction solves The Bell at Midnight with canonical AC1 token.
expect {
    m = solve_bell(init(0))
    m.bell_solved and
        cases_solved_count(m) == 1 and
        case_token(m, CaseId.Bell) == "AC1:bell:dc,mq,ub,nl:1"
}

# 15. Case 3 set, collision guard, and rooms view.
expect {
    m0 = play(init(0), ["case 3", "set Ivo Vault Map", "set Nera Roof stamp"])
    clash = update(m0, 1, "set Sol Vault Lens")
    rv = view(update(m0, 1, "rooms"))
    List.len(clash.seal_rows) == 2 and
        Str.contains(rv, "Vault    : Ivo (Map)") and
        Str.contains(rv, "Roof     : Nera (SealStamp)") and
        Str.contains(rv, "Cellar   : (unassigned)")
}

# 16. Case 3 wrong-deduction feedback names roof-watch, tavi-route, sol-note, map-light, chalk, lens.
expect {
    c_rw = play(init(0), ["seal", "set Ivo Roof Map", "set Nera Vault SealStamp", "set Sol Archive Lens", "set Tavi Cellar Chalk", "submit"])
    c_tr = play(init(0), ["seal", "set Ivo Cellar Map", "set Nera Roof SealStamp", "set Sol Archive Lens", "set Tavi Vault Chalk", "submit"])
    c_sn = play(init(0), ["seal", "set Ivo Archive Map", "set Nera Roof SealStamp", "set Sol Vault Lens", "set Tavi Cellar Chalk", "submit"])
    c_ml = play(init(0), ["seal", "set Ivo Vault Lens", "set Nera Roof SealStamp", "set Sol Archive Map", "set Tavi Cellar Chalk", "submit"])
    c_ch = play(init(0), ["seal", "set Ivo Vault Map", "set Nera Roof SealStamp", "set Sol Archive Chalk", "set Tavi Cellar Lens", "submit"])
    c_ln = play(init(0), ["seal", "set Ivo Vault Map", "set Nera Roof Lens", "set Sol Archive SealStamp", "set Tavi Cellar Chalk", "submit"])
    Str.contains(c_rw.notice, "[roof-watch]") and
        Str.contains(c_tr.notice, "[tavi-route]") and
        Str.contains(c_sn.notice, "[sol-note]") and
        Str.contains(c_ml.notice, "[map-light]") and
        Str.contains(c_ch.notice, "[chalk]") and
        Str.contains(c_ln.notice, "[lens]")
}

# 17. Case 3 full deduction solves The Misplaced Seal with canonical AC1 token.
expect {
    m = solve_seal(init(0))
    m.seal_solved and
        cases_solved_count(m) == 1 and
        case_token(m, CaseId.Seal) == "AC1:seal:vm,rs,al,cc:1"
}

# 18. Solving all 3 cases marks archive won with completion outcome & score.
expect {
    m = solve_seal(solve_bell(solve_folio(init(0))))
    rec = records(m)
    cases_solved_count(m) == 3 and
        m.phase == "won" and
        score_of(m) >= 3000 and
        Str.contains(m.notice, "CONSPIRACY SOLVED") and
        Str.contains(rec, "\"outcome\":\"won\"") and
        Str.contains(rec, "\"cases_solved\":3")
}

# 19. hint on empty case points to next unread clue without spoiling solution.
expect {
    m = update(init(0), 1, "hint")
    m.hints_used == 1 and
        Str.contains(m.notice, "Read clue [watch]") and
        !Str.contains(m.notice, "Note")
}

# 20. hint flags contradictions on partial hypotheses for all 3 cases.
expect {
    h1 = play(init(0), ["set Mara Dock Ribbon", "hint"])
    h2 = play(init(0), ["case 2", "set Uma Dawn Compass", "hint"])
    h3 = play(init(0), ["case 3", "set Tavi Vault Chalk", "hint"])
    Str.contains(h1.notice, "[watch]") and
        Str.contains(h2.notice, "[midnight]") and
        Str.contains(h3.notice, "[tavi-route]")
}

# 21. hint on full contradicting grid names first conflict without spoiling.
expect {
    m = play(init(0), ["set Mara Loft Key", "set Orin Gallery Note", "set Rhea Dock Ribbon", "hint"])
    Str.contains(m.notice, "[key]") and !Str.contains(m.notice, "Orin Gallery Key")
}

# 22. hint on solved case points to next unsolved case or victory.
expect {
    m1 = update(solve_folio(init(0)), 1, "hint")
    m2 = update(solve_seal(solve_bell(solve_folio(init(0)))), 1, "hint")
    Str.contains(m1.notice, "case 2") and
        Str.contains(m2.notice, "All 3 cases are solved")
}

# 23. undo reverses set, clear, and restart cleanly and is safe when empty.
expect {
    m0 = update(init(0), 1, "undo")
    m1 = update(m0, 1, "set Mara Loft Note")
    m2 = update(m1, 1, "clear Mara")
    m3 = update(m2, 1, "undo")
    m4 = update(m3, 1, "restart")
    m5 = update(m4, 1, "undo")
    Str.contains(m0.notice, "Nothing to undo") and
        List.len(m2.folio_rows) == 0 and
        List.len(m3.folio_rows) == 1 and
        List.len(m4.folio_rows) == 0 and
        List.len(m5.folio_rows) == 1
}

# 24. restart clears only active case; reset resets all cases keeping seed.
expect {
    m0 = solve_bell(solve_folio(init(7)))
    m1 = update(m0, 1, "restart")
    m2 = update(m1, 1, "reset")
    m1.folio_solved and !m1.bell_solved and
        !m2.folio_solved and !m2.bell_solved and m2.seed == 7
}

# 25. Case 1 save/load round-trips valid partial and solved AC1:folio tokens.
expect {
    m0 = play(init(0), ["save", "load AC1:folio:ln,--,--:0"])
    m1 = update(init(0), 1, "load AC1:folio:ln,gk,dr:1")
    List.len(m0.folio_rows) == 1 and !m0.folio_solved and
        m1.folio_solved and cases_solved_count(m1) == 1
}

# 26. Case 2 save/load round-trips valid partial and solved AC1:bell tokens.
expect {
    m0 = play(init(0), ["case 2", "load AC1:bell:dc,--,--,--:0"])
    m1 = play(init(0), ["case 2", "load AC1:bell:dc,mq,ub,nl:1"])
    List.len(m0.bell_rows) == 1 and !m0.bell_solved and
        m1.bell_solved and cases_solved_count(m1) == 1
}

# 27. Case 3 save/load round-trips valid partial and solved AC1:seal tokens.
expect {
    m0 = play(init(0), ["case 3", "load AC1:seal:vm,--,--,--:0"])
    m1 = play(init(0), ["case 3", "load AC1:seal:vm,rs,al,cc:1"])
    List.len(m0.seal_rows) == 1 and !m0.seal_solved and
        m1.seal_solved and cases_solved_count(m1) == 1
}

# 28. Case load rejects wrong-case, false-completion, and malformed tokens.
expect {
    m0 = update(init(0), 1, "set Mara Loft Note")
    bad_case = update(m0, 1, "load AC1:seal:vm,rs,al,cc:1")
    false_win = update(m0, 1, "load AC1:folio:dn,gk,lr:1")
    garbage = update(m0, 1, "load not-a-token")
    List.len(bad_case.folio_rows) == 1 and
        List.len(false_win.folio_rows) == 1 and
        List.len(garbage.folio_rows) == 1 and
        !bad_case.folio_solved and !false_win.folio_solved
}

# 29. Top-level snapshot/restore round-trips empty, seeded multi-case, and load cmds.
expect {
    empty = init(0)
    played = play(init(19), [
        "read watch",
        "load AC1:folio:ln,gk,dr:1",
        "case 2",
        "set Edda Dawn Compass",
        "hint",
    ])
    tok_empty = snapshot(empty)
    tok_played = snapshot(played)
    same_model(restore(tok_empty), empty) and
        same_model(restore(tok_played), played) and
        Str.contains(tok_played, "AC1:19:5:")
}

# 30. Top-level restore falls back cleanly to init(0) on malformed inputs.
expect {
    fresh = init(0)
    same_model(restore(""), fresh) and
        same_model(restore("AC2:0:0:"), fresh) and
        same_model(restore("AC1:01:0:"), fresh) and
        same_model(restore("AC1:0:2:help"), fresh) and
        same_model(restore("AC1:0:0:extra"), fresh) and
        same_model(restore("AC1:1000000:0:"), fresh) and
        same_model(restore("AC1:folio:ln,gk,dr:1"), fresh)
}

# 31. records JSON emits app_result, cases_solved, attempts, and graph_records.
expect {
    m = play(init(0), ["read watch", "set Mara Loft Note", "submit"])
    rec = records(m)
    Str.contains(rec, "\"app_id\":\"archivists-conspiracy\"") and
        Str.contains(rec, "\"app_result\"") and
        Str.contains(rec, "\"result_kind\":\"completion\"") and
        Str.contains(rec, "\"cases_solved\":0") and
        Str.contains(rec, "\"attempts\":1") and
        Str.contains(rec, "\"graph_records\"") and
        Str.contains(rec, "id.archivists-conspiracy/v1:evidence:folio:watch") and
        Str.contains(rec, "id.archivists-conspiracy/v1:deduction:folio:mara")
}

# 32. stdio_program toggles raw JSON records and returns to normal view.
expect {
    m0 = stdio_init(0)
    m1 = stdio_update(m0, "records")
    m2 = stdio_update(m1, "help")
    Str.contains(stdio_view(m1), "\"app_result\"") and
        Str.contains(stdio_view(m2), "COMMANDS:")
}

# 33. Escape-free ASCII (0x1B-free, <= 78 cols) across all views & all 3 cases.
expect {
    screens = ["board", "help", "cases", "clues", "options", "rooms", "timeline", "graph"]
    cases = ["case 1", "case 2", "case 3"]
    all_ok = List.all(cases, |cc| {
        base = update(init(0), 1, cc)
        List.all(screens, |sc| {
            rendered = view(update(base, 1, sc))
            no_escape_bytes(rendered) and all_lines_fit(rendered)
        })
    })
    s = init(0)
    all_ok and layout(s, 80, 24) == view(s) and Str.starts_with(wants(s), "{")
}

# 34. Command aliases and case-insensitivity work across verbs and object names.
expect {
    m = play(init(0), [
        "SET MARA LOFT NOTE",
        "CASE 2",
        "SET LIO DUSK CLAPPER",
        "CHRONOLOGY",
        "EVIDENCE",
        "ROSTER",
        "PROGRESS",
        "?",
        "status",
    ])
    List.len(m.folio_rows) == 1 and
        List.len(m.bell_rows) == 1 and
        m.inspect == ""
}

# 35. Quarter-test regressions: options view spoils no solution row, and
# repeated submits cost score (brute force is not free).
expect {
    v1 = view(update(init(0), 1, "options"))
    v2 = view(play(init(0), ["case 2", "options"]))
    v3 = view(play(init(0), ["case 3", "options"]))
    !Str.contains(v1, "Mara Loft") and !Str.contains(v2, "Lio Dusk") and
        !Str.contains(v3, "Nera Roof")
}
expect {
    s0 = { ..init(0), folio_solved: Bool.True }
    s1 = play(s0, List.repeat("submit", 8))
    score_of(s1) < score_of(play(s0, List.repeat("submit", 3)))
}

# 36. Button row is declared in the footer and the header is live: solved,
# score, rows filled/required, and clues inspected track play.
expect {
    v0 = view(init(0))
    m1 = play(init(0), ["read watch", "set Mara Loft Note"])
    v1 = view(m1)
    Str.contains(v0, "[Clues clues]") and
        Str.contains(v0, "[Hint hint]") and
        Str.contains(v0, "[Submit submit]") and
        Str.contains(v0, "[Undo undo]") and
        Str.contains(v0, "[Cases cases]") and
        Str.contains(v0, "[Help help]") and
        Str.contains(v0, "Solved 0/3") and
        Str.contains(v0, "Score 0") and
        Str.contains(v0, "Rows 0/3") and
        Str.contains(v0, "Clues inspected 0") and
        Str.contains(v1, "Rows 1/3") and
        Str.contains(v1, "Clues inspected 1") and
        Str.contains(v1, "Score 10") and
        all_lines_fit(v0) and
        all_lines_fit(v1)
}

# 37. Incomplete submit names the missing people in every case (and still
# counts as an attempt, per test 9).
expect {
    f = play(init(0), ["set Mara Loft Note", "submit"])
    b = play(init(0), ["case 2", "set Edda Dawn Compass", "submit"])
    s = play(init(0), ["case 3", "submit"])
    Str.contains(f.notice, "Incomplete grid (1/3): missing Orin, Rhea") and
        Str.contains(b.notice, "Incomplete grid (1/4): missing Faris, Lio, Uma") and
        Str.contains(s.notice, "Incomplete grid (0/4): missing Ivo, Nera, Sol, Tavi") and
        Str.contains(view(f), "missing Orin, Rhea")
}

# 38. Case-solved prompt advances with `next`; `next` with only the active
# case left stays put and says so.
expect {
    m1 = solve_folio(init(0))
    m2 = update(m1, 1, "next")
    only = play(init(0), ["case 2", "load AC1:bell:dc,mq,ub,nl:1", "case 3", "load AC1:seal:vm,rs,al,cc:1", "case 1", "next"])
    Str.contains(m1.notice, "Type next for Case 2") and
        case_slug(m2.active_case) == "bell" and
        case_slug(only.active_case) == "folio" and
        Str.contains(only.notice, "Only Case 1")
}

# 39. All-solved win moment: banner with grade/score in view, grade steps
# down with hints, and `next` opens the seed+1 archive snapshot-cleanly.
expect {
    won = solve_seal(solve_bell(solve_folio(init(0))))
    v = view(won)
    fresh = update(won, 1, "next")
    Str.contains(v, "CONSPIRACY SOLVED!") and
        Str.contains(v, "Grade S") and
        Str.contains(v, "Score 3000") and
        Str.contains(won.notice, "Grade S") and
        Str.contains(won.notice, "Type next for a new archive") and
        all_lines_fit(v) and
        final_grade({ ..won, hints_used: 4 }) == "A" and
        final_grade({ ..won, hints_used: 20 }) == "B" and
        final_grade({ ..won, hints_used: 40 }) == "C" and
        fresh.seed == 1 and
        cases_solved_count(fresh) == 0 and
        fresh.phase == "playing" and
        same_model(restore(snapshot(fresh)), fresh)
}
