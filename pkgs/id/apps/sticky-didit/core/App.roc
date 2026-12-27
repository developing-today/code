import lib.Line
import lib.RocJson
import lib.Ui

## Sticky Notes + Did-It Habit & Expectation Tracker.
##
## Features:
## - Sticky note revision DAG preserving concurrent heads (no silent LWW overwrite).
## - Recurring expectations with target counts, completion records, and streaks.
## - Viewer-scoped WriterSet trust oracle: `listed` returns all stored records,
##   `counts_for_me` counts only trusted writers, and `verdict` is `"satisfied"`
##   iff `counts_for_me >= target_count` (else `"due"`).
## - Semantic JSON v1 (`Ui.render_json`) and escape-free `roc-stdio` line CLI.

NoteRev : {
    note_id : Str,
    rev_id : Str,
    supersedes : Str,
    author : Str,
    body : Str,
}

Expectation : {
    id : Str,
    title : Str,
    cadence : Str,
    target_count : U64,
    streak : U64,
}

CompletionRec : {
    id : Str,
    expectation_id : Str,
    author : Str,
}

Model : {
    revs : List(NoteRev),
    expectations : List(Expectation),
    completions : List(CompletionRec),
    trusted_writers : List(Str),
    events : U64,
    last_participant : U64,
    last_payload : Str,
    outcome : Str,
    stdio_reply : Str,
}

App := {}.{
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

init : U64 -> Model
init = |_seed| {
    revs: [],
    expectations: [],
    completions: [],
    trusted_writers: ["A", "B"],
    events: 0,
    last_participant: 0,
    last_payload: "",
    outcome: "init",
    stdio_reply: "READY sticky-didit notes=0 expectations=0",
}

stdio_init : U64 -> Model
stdio_init = |seed| init(seed)

# --- WASM / World update ---------------------------------------------------

update : Model, U64, Str -> Model
update = |model, pid, ev| {
    base = {
        ..model,
        events: model.events + 1,
        last_participant: pid,
        last_payload: ev,
    }
    if pid == 0 {
        base
    } else {
        match RocJson.decode(ev) {
            Ok(doc) => apply_json_cmd(base, doc)
            Err(_) => apply_line_cmd(base, ev)
        }
    }
}

apply_json_cmd : Model, RocJson -> Model
apply_json_cmd = |model, doc| {
    kind = str_field(doc, "kind")
    if kind == "note" {
        add_note_rev(
            model,
            str_field(doc, "note_id"),
            str_field(doc, "rev_id"),
            str_field(doc, "supersedes"),
            str_field(doc, "author"),
            str_field(doc, "body"),
        )
    } else if kind == "expectation" {
        add_expectation(
            model,
            str_field(doc, "id"),
            str_field(doc, "title"),
            str_field(doc, "cadence"),
            u64_field(doc, "target_count"),
        )
    } else if kind == "record" or kind == "didit" {
        add_completion(model, str_field(doc, "id"), str_field(doc, "expectation_id"), str_field(doc, "author"))
    } else if kind == "trust" {
        add_trusted(model, str_field(doc, "writer"))
    } else {
        model
    }
}

stdio_update : Model, Str -> Model
stdio_update = |model, raw_line| {
    base = { ..model, events: model.events + 1, last_payload: raw_line }
    apply_line_cmd(base, raw_line)
}

stdio_view : Model -> Str
stdio_view = |model| Line.format_line(model.stdio_reply)

apply_line_cmd : Model, Str -> Model
apply_line_cmd = |model, raw_line| {
    cmd = Line.parse_line(raw_line)
    match cmd.command {
        "" => model
        "quit" => { ..model, outcome: "quit", stdio_reply: "BYE" }
        "note" => {
            rest = tail_after_first_space(cmd.raw)
            sp = split_first_word(rest)
            if sp.first == "" {
                { ..model, stdio_reply: "ERR: usage note <id> <body>" }
            } else {
                rev_id = "r${U64.to_str(List.len(model.revs) + 1)}"
                m1 = add_note_rev(model, sp.first, rev_id, "", "A", sp.rest)
                heads = heads_for_note(m1.revs, sp.first)
                { ..m1, stdio_reply: "NOTE_SAVED id=${sp.first} heads=${U64.to_str(List.len(heads))}" }
            }
        }
        "expect" => {
            rest = tail_after_first_space(cmd.raw)
            sp1 = split_first_word(rest)
            sp2 = split_first_word(sp1.rest)
            target = match U64.from_str(sp2.first) {
                Ok(n) => if n == 0 { 1 } else { n }
                Err(_) => 1
            }
            if sp1.first == "" {
                { ..model, stdio_reply: "ERR: usage expect <id> <target> <title>" }
            } else {
                m1 = add_expectation(model, sp1.first, sp2.rest, "daily", target)
                { ..m1, stdio_reply: "EXPECT_CREATED id=${sp1.first} target=${U64.to_str(target)}" }
            }
        }
        "didit" => {
            exp_id = Line.arg(cmd, 0) ?? ""
            author = Line.arg(cmd, 1) ?? "A"
            if exp_id == "" {
                { ..model, stdio_reply: "ERR: usage didit <exp_id> [author]" }
            } else {
                m1 = add_completion(model, "", exp_id, author)
                ev = evaluate_expectation(m1, exp_id)
                { ..m1, stdio_reply: "DIDIT exp=${exp_id} listed=${U64.to_str(ev.listed)} trusted=${U64.to_str(ev.trusted)} verdict=${ev.verdict}" }
            }
        }
        "trust" => {
            w = Line.arg(cmd, 0) ?? ""
            m1 = add_trusted(model, w)
            { ..m1, stdio_reply: "TRUSTED count=${U64.to_str(List.len(m1.trusted_writers))}" }
        }
        "status" => {
            {
                ..model,
                stdio_reply: "STATUS revs=${U64.to_str(List.len(model.revs))} expectations=${U64.to_str(List.len(model.expectations))} completions=${U64.to_str(List.len(model.completions))}",
            }
        }
        "help" => {
            ..model,
            stdio_reply: "COMMANDS: note <id> <body> | expect <id> <target> <title> | didit <exp_id> [author] | trust <writer> | status | quit",
        }
        _ => { ..model, stdio_reply: "ERR: unknown_command" }
    }
}

# --- Domain operations -----------------------------------------------------

add_note_rev : Model, Str, Str, Str, Str, Str -> Model
add_note_rev = |model, note_id, rev_id, supersedes, author, body| {
    nid = if note_id == "" { "note-${U64.to_str(List.len(model.revs) + 1)}" } else { note_id }
    rid = if rev_id == "" { "rev-${U64.to_str(List.len(model.revs) + 1)}" } else { rev_id }
    entry = {
        note_id: nid,
        rev_id: rid,
        supersedes: supersedes,
        author: if author == "" { "A" } else { author },
        body: body,
    }
    { ..model, revs: List.append(model.revs, entry), outcome: "note-saved" }
}

## Concurrent heads for `note_id`: all revisions not superseded by another revision.
heads_for_note : List(NoteRev), Str -> List(NoteRev)
heads_for_note = |revs, note_id| {
    mine = List.keep_if(revs, |r| r.note_id == note_id)
    List.keep_if(mine, |r| !List.any(mine, |other| other.supersedes == r.rev_id))
}

add_expectation : Model, Str, Str, Str, U64 -> Model
add_expectation = |model, id, title, cadence, target| {
    eid = if id == "" { "exp-${U64.to_str(List.len(model.expectations) + 1)}" } else { id }
    t = if title == "" { eid } else { title }
    cad = if cadence == "" { "daily" } else { cadence }
    tc = if target == 0 { 1 } else { target }
    entry = { id: eid, title: t, cadence: cad, target_count: tc, streak: 0 }
    { ..model, expectations: List.append(model.expectations, entry), outcome: "expectation-created" }
}

next_completion_id : List(CompletionRec), U64 -> Str
next_completion_id = |completions, candidate| {
    cid = "rec-${U64.to_str(candidate)}"
    if List.any(completions, |c| c.id == cid) {
        # The collision path builds one index rather than rescanning the
        # completions list for every reserved numeric suffix.
        used = Dict.from_list(List.map_with_index(completions, |c, idx| (c.id, idx)))
        first_unused_completion_id(used, candidate + 1)
    } else {
        cid
    }
}

first_unused_completion_id : Dict(Str, U64), U64 -> Str
first_unused_completion_id = |used, candidate| {
    cid = "rec-${U64.to_str(candidate)}"
    if Dict.contains(used, cid) {
        first_unused_completion_id(used, candidate + 1)
    } else {
        cid
    }
}

add_completion : Model, Str, Str, Str -> Model
add_completion = |model, raw_id, exp_id, author| {
    if raw_id != "" and List.any(model.completions, |c| c.id == raw_id) {
        { ..model, outcome: "completion-already-recorded" }
    } else {
        cid = if raw_id == "" { next_completion_id(model.completions, List.len(model.completions) + 1) } else { raw_id }
        rec = { id: cid, expectation_id: exp_id, author: if author == "" { "A" } else { author } }
        next_comps = List.append(model.completions, rec)
        m_mid = { ..model, completions: next_comps }
        ev = evaluate_expectation(m_mid, exp_id)
        next_exps = List.map(model.expectations, |e| {
            if e.id == exp_id and ev.verdict == "satisfied" {
                { ..e, streak: e.streak + 1 }
            } else {
                e
            }
        })
        { ..m_mid, expectations: next_exps, outcome: "completed" }
    }
}

add_trusted : Model, Str -> Model
add_trusted = |model, writer|
    if writer == "" or List.any(model.trusted_writers, |w| w == writer) {
        model
    } else {
        { ..model, trusted_writers: List.append(model.trusted_writers, writer), outcome: "trusted-added" }
    }

evaluate_expectation : Model, Str -> { listed : U64, trusted : U64, verdict : Str }
evaluate_expectation = |model, exp_id| {
    target = match List.find_first(model.expectations, |e| e.id == exp_id) {
        Ok(e) => e.target_count
        Err(_) => 1
    }
    matching = List.keep_if(model.completions, |c| c.expectation_id == exp_id)
    trusted = List.keep_if(matching, |c| List.any(model.trusted_writers, |w| w == c.author))
    t_cnt = List.len(trusted)
    verdict = if t_cnt >= target { "satisfied" } else { "due" }
    { listed: List.len(matching), trusted: t_cnt, verdict: verdict }
}

# --- Semantic UI view ------------------------------------------------------

view : Model -> Str
view = |model| {
    note_cards = if List.is_empty(model.revs) {
        [Ui.note("No sticky notes yet.")]
    } else {
        List.map(model.revs, |r| Ui.card("${r.note_id}@${r.rev_id} (${r.author})", [Ui.text(r.body)]))
    }
    header = Ui.row([Ui.header_cell("ID"), Ui.header_cell("Title"), Ui.header_cell("Cadence"), Ui.header_cell("Trusted/Target"), Ui.header_cell("Streak"), Ui.header_cell("Verdict")])
    exp_rows = List.map(model.expectations, |e| {
        ev = evaluate_expectation(model, e.id)
        Ui.row([
            Ui.data_cell(e.id),
            Ui.data_cell(e.title),
            Ui.data_cell(e.cadence),
            Ui.data_cell("${U64.to_str(ev.trusted)}/${U64.to_str(e.target_count)}"),
            Ui.data_cell(U64.to_str(e.streak)),
            Ui.data_cell(ev.verdict),
        ])
    })
    doc = Ui.doc(
        "Sticky Did-It",
        Ui.document([
            Ui.page("Sticky Did-It", [
                Ui.section("Sticky Notes", note_cards),
                Ui.section("Did-It Expectations", [Ui.table("Habits & Expectations", List.concat([header], exp_rows))]),
                Ui.status_bar_text(
                    "sticky-didit",
                    "revs=${U64.to_str(List.len(model.revs))} expectations=${U64.to_str(List.len(model.expectations))} completions=${U64.to_str(List.len(model.completions))}",
                ),
            ]),
        ]),
        [Ui.action("note", "add_note", "Add Sticky"), Ui.action("didit", "record_didit", "Did-It!")],
    )
    Ui.render_json(doc)
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

# --- Records, Wants, Snapshot / Restore ------------------------------------

wants : Model -> Str
wants = |_model| "{\"v\":1,\"subscribe\":[\"notes\"],\"requests\":[]}"

records : Model -> Str
records = |model| {
    r_j = Str.join_with(List.map(model.revs, encode_rev), ",")
    e_j = Str.join_with(List.map(model.expectations, |e| encode_exp(model, e)), ",")
    c_j = Str.join_with(List.map(model.completions, encode_comp), ",")
    t_j = Str.join_with(List.map(model.trusted_writers, Line.json_quote), ",")
    "{\"app_id\":\"sticky-didit\",\"events\":${U64.to_str(model.events)},\"last_participant\":${U64.to_str(model.last_participant)},\"last_payload\":${Line.json_quote(model.last_payload)},\"outcome\":${Line.json_quote(model.outcome)},\"notes\":[${r_j}],\"expectations\":[${e_j}],\"completions\":[${c_j}],\"trusted_writers\":[${t_j}]}"
}

encode_rev : NoteRev -> Str
encode_rev = |r| "{\"note_id\":${Line.json_quote(r.note_id)},\"rev_id\":${Line.json_quote(r.rev_id)},\"supersedes\":${Line.json_quote(r.supersedes)},\"author\":${Line.json_quote(r.author)},\"body\":${Line.json_quote(r.body)}}"

encode_exp : Model, Expectation -> Str
encode_exp = |model, e| {
    ev = evaluate_expectation(model, e.id)
    "{\"id\":${Line.json_quote(e.id)},\"title\":${Line.json_quote(e.title)},\"cadence\":${Line.json_quote(e.cadence)},\"target_count\":${U64.to_str(e.target_count)},\"streak\":${U64.to_str(e.streak)},\"listed\":${U64.to_str(ev.listed)},\"counts_for_me\":${U64.to_str(ev.trusted)},\"verdict\":${Line.json_quote(ev.verdict)}}"
}

encode_comp : CompletionRec -> Str
encode_comp = |c| "{\"id\":${Line.json_quote(c.id)},\"expectation_id\":${Line.json_quote(c.expectation_id)},\"author\":${Line.json_quote(c.author)}}"

snapshot : Model -> Str
snapshot = |model| {
    r_j = Str.join_with(List.map(model.revs, encode_rev), ",")
    e_j = Str.join_with(List.map(model.expectations, |e| "{\"id\":${Line.json_quote(e.id)},\"title\":${Line.json_quote(e.title)},\"cadence\":${Line.json_quote(e.cadence)},\"target_count\":${U64.to_str(e.target_count)},\"streak\":${U64.to_str(e.streak)}}"), ",")
    c_j = Str.join_with(List.map(model.completions, encode_comp), ",")
    t_j = Str.join_with(List.map(model.trusted_writers, Line.json_quote), ",")
    "{\"v\":\"SD1\",\"events\":${U64.to_str(model.events)},\"lp\":${U64.to_str(model.last_participant)},\"pl\":${Line.json_quote(model.last_payload)},\"outcome\":${Line.json_quote(model.outcome)},\"revs\":[${r_j}],\"exps\":[${e_j}],\"comps\":[${c_j}],\"trusted\":[${t_j}]}"
}

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Err(_) => init(0)
    Ok(doc) =>
        if str_field(doc, "v") != "SD1" {
            init(0)
        } else {
            revs = List.map(arr_field(doc, "revs"), |i| {
                note_id: str_field(i, "note_id"),
                rev_id: str_field(i, "rev_id"),
                supersedes: str_field(i, "supersedes"),
                author: str_field(i, "author"),
                body: str_field(i, "body"),
            })
            exps = List.map(arr_field(doc, "exps"), |i| {
                id: str_field(i, "id"),
                title: str_field(i, "title"),
                cadence: str_field(i, "cadence"),
                target_count: u64_field(i, "target_count"),
                streak: u64_field(i, "streak"),
            })
            comps = List.map(arr_field(doc, "comps"), |i| {
                id: str_field(i, "id"),
                expectation_id: str_field(i, "expectation_id"),
                author: str_field(i, "author"),
            })
            trusted = List.map(arr_field(doc, "trusted"), as_str_or_empty)
            {
                revs: revs,
                expectations: exps,
                completions: comps,
                trusted_writers: if List.is_empty(trusted) { ["A", "B"] } else { trusted },
                events: u64_field(doc, "events"),
                last_participant: u64_field(doc, "lp"),
                last_payload: str_field(doc, "pl"),
                outcome: str_field(doc, "outcome"),
                stdio_reply: "READY sticky-didit",
            }
        }
}

# --- Shared helpers --------------------------------------------------------

field : RocJson, Str -> RocJson
field = |val, key| match RocJson.get(val, key) {
    Ok(found) => found
    Err(_) => RocJson.Null
}

str_field : RocJson, Str -> Str
str_field = |val, key| match RocJson.as_string(field(val, key)) {
    Ok(s) => s
    Err(_) => ""
}

as_str_or_empty : RocJson -> Str
as_str_or_empty = |val| match RocJson.as_string(val) {
    Ok(s) => s
    Err(_) => ""
}

u64_field : RocJson, Str -> U64
u64_field = |val, key| match RocJson.as_number(field(val, key)) {
    Ok(s) => match U64.from_str(s) {
        Ok(n) => n
        Err(_) => 0
    }
    Err(_) => 0
}

arr_field : RocJson, Str -> List(RocJson)
arr_field = |val, key| match RocJson.as_array(field(val, key)) {
    Ok(xs) => xs
    Err(_) => []
}

tail_after_first_space : Str -> Str
tail_after_first_space = |s| {
    bytes = Str.to_utf8(s)
    len = List.len(bytes)
    i0 = skip_spaces(bytes, 0, len)
    i1 = skip_non_spaces(bytes, i0, len)
    i2 = skip_spaces(bytes, i1, len)
    if i2 >= len { "" } else { bytes_to_str(List.sublist(bytes, { start: i2, len: len - i2 })) }
}

split_first_word : Str -> { first : Str, rest : Str }
split_first_word = |s| {
    bytes = Str.to_utf8(s)
    len = List.len(bytes)
    i0 = skip_spaces(bytes, 0, len)
    i1 = skip_non_spaces(bytes, i0, len)
    first = if i1 > i0 { bytes_to_str(List.sublist(bytes, { start: i0, len: i1 - i0 })) } else { "" }
    i2 = skip_spaces(bytes, i1, len)
    rest = if i2 < len { bytes_to_str(List.sublist(bytes, { start: i2, len: len - i2 })) } else { "" }
    { first: first, rest: rest }
}

skip_spaces : List(U8), U64, U64 -> U64
skip_spaces = |bytes, idx, len|
    if idx >= len { len } else if byte_at(bytes, idx) == 32 { skip_spaces(bytes, idx + 1, len) } else { idx }

skip_non_spaces : List(U8), U64, U64 -> U64
skip_non_spaces = |bytes, idx, len|
    if idx >= len { len } else if byte_at(bytes, idx) != 32 { skip_non_spaces(bytes, idx + 1, len) } else { idx }

byte_at : List(U8), U64 -> U8
byte_at = |bytes, idx| List.get(bytes, idx) ?? 0

bytes_to_str : List(U8) -> Str
bytes_to_str = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

# --- Expect tests ----------------------------------------------------------

expect {
    # Concurrent heads preserved on forked supersede
    m0 = add_note_rev(init(1), "n1", "r1", "", "A", "base")
    m1 = add_note_rev(m0, "n1", "r2a", "r1", "A", "branch A")
    m2 = add_note_rev(m1, "n1", "r2b", "r1", "B", "branch B")
    List.len(heads_for_note(m2.revs, "n1")) == 2
}

expect {
    # WriterSet oracle: trusts {A, B} by default, excludes untrusted C
    m0 = add_expectation(init(1), "exp-3", "Hydrate", "daily", 3)
    m1 = add_completion(m0, "c1", "exp-3", "A")
    m2 = add_completion(m1, "c2", "exp-3", "B")
    m3 = add_completion(m2, "c3", "exp-3", "C")
    ev_ab = evaluate_expectation(m3, "exp-3")
    m4 = add_trusted(m3, "C")
    ev_abc = evaluate_expectation(m4, "exp-3")
    ev_ab.listed == 3 and ev_ab.trusted == 2 and ev_ab.verdict == "due" and ev_abc.trusted == 3 and ev_abc.verdict == "satisfied"
}

expect {
    m1 = stdio_update(stdio_init(0), "note n1 Buy milk")
    restored = restore(snapshot(m1))
    List.len(restored.revs) == 1 and restore("bad").events == 0
}

expect {
    started = update(init(0), 1, "{\"kind\":\"expectation\",\"id\":\"reading\",\"target_count\":2}")
    command = "{\"kind\":\"record\",\"id\":\"rec-2\",\"expectation_id\":\"reading\",\"author\":\"A\"}"
    once = update(started, 1, command)
    restored = restore(snapshot(once))
    repeated = update(restored, 1, command)
    generated = stdio_update(repeated, "didit reading A")
    conflicting = update(generated, 1, "{\"kind\":\"record\",\"id\":\"rec-3\",\"expectation_id\":\"elsewhere\",\"author\":\"B\"}")
    evaluate_expectation(once, "reading") == { listed: 1, trusted: 1, verdict: "due" }
    and repeated.outcome == "completion-already-recorded"
    and repeated.completions == once.completions and repeated.expectations == once.expectations
    and stdio_view(generated) == "DIDIT exp=reading listed=2 trusted=2 verdict=satisfied"
    and List.map(generated.completions, |c| c.id) == ["rec-2", "rec-3"]
    and List.map(generated.expectations, |e| e.streak) == [1]
    and conflicting.outcome == "completion-already-recorded"
    and conflicting.completions == generated.completions and conflicting.expectations == generated.expectations
}

expect {
    started = update(init(0), 1, "{\"kind\":\"expectation\",\"id\":\"reading\",\"target_count\":5}")
    a = update(started, 1, "{\"kind\":\"record\",\"id\":\"rec-4\",\"expectation_id\":\"reading\",\"author\":\"A\"}")
    b = update(a, 1, "{\"kind\":\"record\",\"id\":\"rec-5\",\"expectation_id\":\"reading\",\"author\":\"A\"}")
    c = update(b, 1, "{\"kind\":\"record\",\"id\":\"rec-6\",\"expectation_id\":\"reading\",\"author\":\"A\"}")
    d = stdio_update(c, "didit reading A")
    e = stdio_update(d, "didit reading A")
    List.map(e.completions, |r| r.id) == ["rec-4", "rec-5", "rec-6", "rec-7", "rec-8"]
    and evaluate_expectation(d, "reading") == { listed: 4, trusted: 4, verdict: "due" }
    and evaluate_expectation(e, "reading") == { listed: 5, trusted: 5, verdict: "satisfied" }
}
