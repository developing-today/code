import lib.Line
import lib.RocJson
import lib.Ui
import lib.RocText
import kit.Commands

## Sticky Notes + Did-It Habit & Expectation Tracker.
##
## Features:
## - Sticky note revision DAG preserving concurrent heads (no silent LWW overwrite).
## - Recurring expectations with target counts, completion records, and streaks.
## - Viewer-scoped WriterSet trust oracle: `listed` returns all stored records,
##   `counts_for_me` counts only trusted writers, and `verdict` is `"satisfied"`
##   iff `counts_for_me >= target_count` (else `"due"`).
## - Semantic JSON v1 (`Ui.render_json`) and escape-free `roc-stdio` line CLI.
## - Quest rounds on top: round R needs R+1 trusted Did-Its + 1 sticky note
##   within a move budget. Score for notes/expectations/trusted Did-Its/trust,
##   hints cost 5, winning pays 50*R and `next` escalates to round R+1;
##   running out of moves loses the round and `restart` retries it (-10).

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
    round : U64,
    score : U64,
    round_didits : U64,
    round_notes : U64,
    round_moves : U64,
    hints : U64,
    quest_state : Str,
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
    round: 1,
    score: 0,
    round_didits: 0,
    round_notes: 0,
    round_moves: 0,
    hints: 0,
    quest_state: "playing",
}

stdio_init : U64 -> Model
stdio_init = |seed| init(seed)

# --- WASM / World update ---------------------------------------------------

update : Model, U64, Str -> Model
update = |model, pid, ev| Commands.route_event(model, pid, canonical_event(ev), { json: apply_json_cmd, line: apply_line_cmd })

## Canonicalise word/button aliases BEFORE the event is recorded on the
## tape/command log (route_event) or in last_payload/snapshot. JSON events
## pass through untouched; only the first word of a line is rewritten, so
## note bodies and titles keep their exact case.
canonical_event : Str -> Str
canonical_event = |ev| {
    bytes = Str.to_utf8(ev)
    i = skip_spaces(bytes, 0, List.len(bytes))
    if i < List.len(bytes) and byte_at(bytes, i) == 123 {
        ev
    } else {
        canonical_line(ev)
    }
}

canonical_line : Str -> Str
canonical_line = |raw| {
    bytes = Str.to_utf8(raw)
    len = List.len(bytes)
    i0 = skip_spaces(bytes, 0, len)
    i1 = skip_non_spaces(bytes, i0, len)
    if i0 >= len {
        ""
    } else {
        word = clean_command_word(List.sublist(bytes, { start: i0, len: i1 - i0 }))
        rest = if i1 >= len { "" } else { RocText.text_of(List.sublist(bytes, { start: i1, len: len - i1 })) }
        "${canonical_command(word)}${rest}"
    }
}

## Strip one pair of button brackets and ASCII-lowercase: "[Done]" -> "done".
clean_command_word : List(U8) -> Str
clean_command_word = |word_bytes| {
    len = List.len(word_bytes)
    start = if len > 0 and byte_at(word_bytes, 0) == 91 { 1 } else { 0 }
    end = if len > start and byte_at(word_bytes, len - 1) == 93 { len - 1 } else { len }
    inner = if end > start { List.sublist(word_bytes, { start: start, len: end - start }) } else { [] }
    RocText.text_of(List.map(inner, |b| if b >= 65 and b <= 90 { b + 32 } else { b }))
}

canonical_command : Str -> Str
canonical_command = |word|
    if word == "done" or word == "did" or word == "did-it" {
        "didit"
    } else if word == "pin" or word == "sticky" {
        "note"
    } else if word == "habit" {
        "expect"
    } else if word == "h" or word == "?" {
        "hint"
    } else if word == "continue" or word == "n" {
        "next"
    } else if word == "retry" or word == "r" {
        "restart"
    } else {
        word
    }

apply_json_cmd : Model, RocJson -> Model
apply_json_cmd = |model, doc| {
    kind = RocJson.get_string_or(doc, "kind", "")
    if kind == "note" {
        add_note_rev(
            model,
            RocJson.get_string_or(doc, "note_id", ""),
            RocJson.get_string_or(doc, "rev_id", ""),
            RocJson.get_string_or(doc, "supersedes", ""),
            RocJson.get_string_or(doc, "author", ""),
            RocJson.get_string_or(doc, "body", ""),
        )
    } else if kind == "expectation" {
        add_expectation(
            model,
            RocJson.get_string_or(doc, "id", ""),
            RocJson.get_string_or(doc, "title", ""),
            RocJson.get_string_or(doc, "cadence", ""),
            RocJson.get_number_u64_or(doc, "target_count", 0),
        )
    } else if kind == "record" or kind == "didit" {
        add_completion(model, RocJson.get_string_or(doc, "id", ""), RocJson.get_string_or(doc, "expectation_id", ""), RocJson.get_string_or(doc, "author", ""))
    } else if kind == "trust" {
        add_trusted(model, RocJson.get_string_or(doc, "writer", ""))
    } else {
        model
    }
}

stdio_update : Model, Str -> Model
stdio_update = |model, raw_line| {
    canon = canonical_line(raw_line)
    base = { ..model, events: model.events + 1, last_payload: canon }
    apply_line_cmd(base, canon)
}

stdio_view : Model -> Str
stdio_view = |model| Line.format_line(model.stdio_reply)

apply_line_cmd : Model, Str -> Model
apply_line_cmd = |model, raw_line| {
    cmd = Line.parse_line(canonical_line(raw_line))
    match cmd.command {
        "" => { ..model, stdio_reply: "ERR: empty_command try help" }
        "quit" => { ..model, outcome: "quit", stdio_reply: "BYE" }
        "note" => {
            rest = tail_after_first_space(cmd.raw)
            sp = RocText.split_first_word(rest)
            if sp.first == "" or sp.rest == "" {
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
            sp1 = RocText.split_first_word(rest)
            sp2 = RocText.split_first_word(sp1.rest)
            target = match U64.from_str(sp2.first) {
                Ok(n) => if n == 0 { 1 } else { n }
                Err(_) => 1
            }
            if sp1.first == "" {
                { ..model, stdio_reply: "ERR: usage expect <id> <target> <title>" }
            } else if List.any(model.expectations, |e| e.id == sp1.first) {
                { ..model, stdio_reply: "ERR: expectation_exists id=${sp1.first} (didit ${sp1.first} instead)" }
            } else {
                m1 = add_expectation(model, sp1.first, sp2.rest, "daily", target)
                { ..m1, stdio_reply: "EXPECT_CREATED id=${sp1.first} target=${U64.to_str(target)}" }
            }
        }
        "didit" => {
            # Bare [Done] / `done` picks the first due expectation.
            exp_arg = Line.arg(cmd, 0) ?? ""
            exp_id = if exp_arg == "" { first_due_id(model) } else { exp_arg }
            author = Line.arg(cmd, 1) ?? "A"
            if exp_id == "" {
                { ..model, stdio_reply: "ERR: no_expectation_yet try expect <id> <target> <title>" }
            } else if !List.any(model.expectations, |e| e.id == exp_id) {
                { ..model, stdio_reply: "ERR: unknown_expectation id=${exp_id} (expect ${exp_id} 1 <title> first)" }
            } else {
                m1 = add_completion(model, "", exp_id, author)
                ev = evaluate_expectation(m1, exp_id)
                { ..m1, stdio_reply: "DIDIT exp=${exp_id} listed=${U64.to_str(ev.listed)} trusted=${U64.to_str(ev.trusted)} verdict=${ev.verdict}" }
            }
        }
        "trust" => {
            w = Line.arg(cmd, 0) ?? ""
            if w == "" {
                { ..model, stdio_reply: "ERR: usage trust <writer>" }
            } else if List.any(model.trusted_writers, |x| x == w) {
                { ..model, stdio_reply: "TRUSTED count=${U64.to_str(List.len(model.trusted_writers))} already_trusted=${w}" }
            } else {
                m1 = add_trusted(model, w)
                { ..m1, stdio_reply: "TRUSTED count=${U64.to_str(List.len(m1.trusted_writers))}" }
            }
        }
        "hint" => hint_reply(model)
        "next" => next_round(model)
        "restart" => restart_round(model)
        "score" => { ..model, stdio_reply: score_line(model) }
        "goal" => { ..model, stdio_reply: goal_line(model) }
        "status" => {
            {
                ..model,
                stdio_reply: "STATUS revs=${U64.to_str(List.len(model.revs))} expectations=${U64.to_str(List.len(model.expectations))} completions=${U64.to_str(List.len(model.completions))} round=${U64.to_str(model.round)} score=${U64.to_str(model.score)} quest=${model.quest_state} didits=${U64.to_str(model.round_didits)}/${U64.to_str(quest_need_didits(model))} notes=${U64.to_str(model.round_notes)}/1 moves=${U64.to_str(model.round_moves)}/${U64.to_str(quest_budget(model))}",
            }
        }
        "help" => {
            ..model,
            stdio_reply: "COMMANDS: note <id> <body> | expect <id> <target> <title> | didit [exp_id] [author] | trust <writer> | hint | next | restart | score | goal | status | quit",
        }
        other => { ..model, stdio_reply: "ERR: unknown_command ${other} try help" }
    }
}

# --- Quest rounds ----------------------------------------------------------
# Round R: R+1 trusted Did-Its + 1 sticky note within R+7 moves.
# Points: note 5, expectation 10, trusted Did-It 15 (untrusted/orphan 2),
# new trusted writer 5, hint -5, restart -10, win bonus 50*R (once).

quest_need_didits : Model -> U64
quest_need_didits = |model| model.round + 1

quest_budget : Model -> U64
quest_budget = |model| quest_need_didits(model) + 6

button_row : Str
button_row = "[Done] [Hint] [Next] [Restart] [Status]"

goal_line : Model -> Str
goal_line = |model| "Goal R${U64.to_str(model.round)}: ${U64.to_str(quest_need_didits(model))} trusted Did-Its + 1 sticky note (win +${U64.to_str(50 * model.round)})"

score_line : Model -> Str
score_line = |model| "Score ${U64.to_str(model.score)} | Quest ${model.quest_state} | Did-Its ${U64.to_str(model.round_didits)}/${U64.to_str(quest_need_didits(model))} Notes ${U64.to_str(model.round_notes)}/1 Moves ${U64.to_str(model.round_moves)}/${U64.to_str(quest_budget(model))}"

untrusted_count : Model -> U64
untrusted_count = |model| List.len(List.keep_if(model.completions, |c| !List.any(model.trusted_writers, |w| w == c.author)))

danger_line : Model -> Str
danger_line = |model| {
    budget = quest_budget(model)
    left = if model.round_moves >= budget { 0 } else { budget - model.round_moves }
    if model.quest_state == "won" {
        "Won round ${U64.to_str(model.round)}! Press [Next] for a harder round."
    } else if model.quest_state == "lost" {
        "Out of moves! Press [Restart] to retry round ${U64.to_str(model.round)}."
    } else if left <= 2 {
        "DANGER: only ${U64.to_str(left)} moves left this round!"
    } else if untrusted_count(model) > 0 {
        "Warning: untrusted Did-Its do not count - trust <writer>."
    } else {
        "Moves left: ${U64.to_str(left)}. A hint costs 5 score."
    }
}

## Apply points + one move, then settle win/lose. A winning move that also
## spends the last move still wins; the bonus is paid once, on transition.
quest_step : Model, U64 -> Model
quest_step = |model, points| {
    m1 = { ..model, score: model.score + points, round_moves: model.round_moves + 1 }
    if m1.quest_state != "playing" {
        m1
    } else if m1.round_didits >= quest_need_didits(m1) and m1.round_notes >= 1 {
        { ..m1, quest_state: "won", score: m1.score + 50 * m1.round, outcome: "quest-won" }
    } else if m1.round_moves > quest_budget(m1) {
        { ..m1, quest_state: "lost", outcome: "quest-lost" }
    } else {
        m1
    }
}

first_due_id : Model -> Str
first_due_id = |model|
    match List.find_first(model.expectations, |e| evaluate_expectation(model, e.id).verdict == "due") {
        Ok(e) => e.id
        Err(_) =>
            match List.first(model.expectations) {
                Ok(e) => e.id
                Err(_) => ""
            }
    }

hint_reply : Model -> Model
hint_reply = |model| {
    paid = if model.score >= 5 { model.score - 5 } else { 0 }
    m1 = { ..model, score: paid, hints: model.hints + 1 }
    text = if model.quest_state == "won" {
        "HINT: press [Next] to start the harder round"
    } else if model.quest_state == "lost" {
        "HINT: press [Restart] to retry this round"
    } else if List.is_empty(model.expectations) {
        "HINT: expect water 2 Drink water, then didit water"
    } else if model.round_didits < quest_need_didits(model) {
        "HINT: didit ${first_due_id(model)} counts toward the quest"
    } else if model.round_notes < 1 {
        "HINT: note quest Pinned it - one sticky wins the round"
    } else {
        "HINT: goal met - press [Next]"
    }
    { ..m1, stdio_reply: "${text} (-5 score) score=${U64.to_str(paid)}" }
}

next_round : Model -> Model
next_round = |model|
    if model.quest_state == "won" {
        m1 = { ..model, round: model.round + 1, round_didits: 0, round_notes: 0, round_moves: 0, quest_state: "playing", outcome: "quest-next" }
        { ..m1, stdio_reply: "NEXT round=${U64.to_str(m1.round)} score=${U64.to_str(m1.score)} ${goal_line(m1)}" }
    } else if model.quest_state == "lost" {
        { ..model, stdio_reply: "ERR: quest_lost press [Restart] to retry round ${U64.to_str(model.round)}" }
    } else {
        { ..model, stdio_reply: "ERR: not_won_yet ${score_line(model)}" }
    }

restart_round : Model -> Model
restart_round = |model| {
    paid = if model.score >= 10 { model.score - 10 } else { 0 }
    m1 = { ..model, score: paid, round_didits: 0, round_notes: 0, round_moves: 0, quest_state: "playing", outcome: "quest-restart" }
    { ..m1, stdio_reply: "RESTART round=${U64.to_str(m1.round)} score=${U64.to_str(paid)} ${goal_line(m1)}" }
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
    quest_step({ ..model, revs: List.append(model.revs, entry), round_notes: model.round_notes + 1, outcome: "note-saved" }, 5)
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
    quest_step({ ..model, expectations: List.append(model.expectations, entry), outcome: "expectation-created" }, 10)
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
        ev_before = evaluate_expectation(model, exp_id)
        ev = evaluate_expectation(m_mid, exp_id)
        # Streak counts crossing the target once, not every later Did-It.
        crossed = ev_before.verdict == "due" and ev.verdict == "satisfied"
        next_exps = List.map(model.expectations, |e| {
            if e.id == exp_id and crossed {
                { ..e, streak: e.streak + 1 }
            } else {
                e
            }
        })
        known = List.any(model.expectations, |e| e.id == exp_id)
        trusted_author = List.any(model.trusted_writers, |w| w == rec.author)
        counts = known and trusted_author
        m_done = {
            ..m_mid,
            expectations: next_exps,
            round_didits: if counts { model.round_didits + 1 } else { model.round_didits },
            outcome: "completed",
        }
        quest_step(m_done, if counts { 15 } else { 2 })
    }
}

add_trusted : Model, Str -> Model
add_trusted = |model, writer|
    if writer == "" or List.any(model.trusted_writers, |w| w == writer) {
        model
    } else {
        quest_step({ ..model, trusted_writers: List.append(model.trusted_writers, writer), outcome: "trusted-added" }, 5)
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
                Ui.section("Quest", [
                    Ui.text(goal_line(model)),
                    Ui.text(score_line(model)),
                    Ui.text(danger_line(model)),
                    Ui.text("Hint: type hint (or [Hint]) for the next best move."),
                    Ui.text(button_row),
                ]),
                Ui.section("Sticky Notes", note_cards),
                Ui.section("Did-It Expectations", [Ui.table("Habits & Expectations", List.concat([header], exp_rows))]),
                Ui.status_bar_text(
                    "sticky-didit",
                    "revs=${U64.to_str(List.len(model.revs))} expectations=${U64.to_str(List.len(model.expectations))} completions=${U64.to_str(List.len(model.completions))}",
                ),
            ]),
        ]),
        [Ui.action("note", "add_note", "Add Sticky"), Ui.action("didit", "record_didit", "Did-It!"), Ui.action("hint", "quest_hint", "Hint"), Ui.action("next", "quest_next", "Next Round")],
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
    "{\"app_id\":\"sticky-didit\",\"events\":${U64.to_str(model.events)},\"last_participant\":${U64.to_str(model.last_participant)},\"last_payload\":${Line.json_quote(model.last_payload)},\"outcome\":${Line.json_quote(model.outcome)},\"notes\":[${r_j}],\"expectations\":[${e_j}],\"completions\":[${c_j}],\"trusted_writers\":[${t_j}],\"round\":${U64.to_str(model.round)},\"score\":${U64.to_str(model.score)},\"quest_state\":${Line.json_quote(model.quest_state)},\"hints\":${U64.to_str(model.hints)}}"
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
    "{\"v\":\"SD1\",\"events\":${U64.to_str(model.events)},\"lp\":${U64.to_str(model.last_participant)},\"pl\":${Line.json_quote(model.last_payload)},\"outcome\":${Line.json_quote(model.outcome)},\"revs\":[${r_j}],\"exps\":[${e_j}],\"comps\":[${c_j}],\"trusted\":[${t_j}],\"round\":${U64.to_str(model.round)},\"score\":${U64.to_str(model.score)},\"rdidits\":${U64.to_str(model.round_didits)},\"rnotes\":${U64.to_str(model.round_notes)},\"rmoves\":${U64.to_str(model.round_moves)},\"hints\":${U64.to_str(model.hints)},\"qstate\":${Line.json_quote(model.quest_state)}}"
}

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Err(_) => init(0)
    Ok(doc) =>
        if RocJson.get_string_or(doc, "v", "") != "SD1" {
            init(0)
        } else {
            revs = List.map(RocJson.get_array_or(doc, "revs", []), |i| {
                note_id: RocJson.get_string_or(i, "note_id", ""),
                rev_id: RocJson.get_string_or(i, "rev_id", ""),
                supersedes: RocJson.get_string_or(i, "supersedes", ""),
                author: RocJson.get_string_or(i, "author", ""),
                body: RocJson.get_string_or(i, "body", ""),
            })
            exps = List.map(RocJson.get_array_or(doc, "exps", []), |i| {
                id: RocJson.get_string_or(i, "id", ""),
                title: RocJson.get_string_or(i, "title", ""),
                cadence: RocJson.get_string_or(i, "cadence", ""),
                target_count: RocJson.get_number_u64_or(i, "target_count", 0),
                streak: RocJson.get_number_u64_or(i, "streak", 0),
            })
            comps = List.map(RocJson.get_array_or(doc, "comps", []), |i| {
                id: RocJson.get_string_or(i, "id", ""),
                expectation_id: RocJson.get_string_or(i, "expectation_id", ""),
                author: RocJson.get_string_or(i, "author", ""),
            })
            trusted = List.map(RocJson.get_array_or(doc, "trusted", []), as_str_or_empty)
            {
                revs: revs,
                expectations: exps,
                completions: comps,
                trusted_writers: if List.is_empty(trusted) { ["A", "B"] } else { trusted },
                events: RocJson.get_number_u64_or(doc, "events", 0),
                last_participant: RocJson.get_number_u64_or(doc, "lp", 0),
                last_payload: RocJson.get_string_or(doc, "pl", ""),
                outcome: RocJson.get_string_or(doc, "outcome", ""),
                stdio_reply: "READY sticky-didit",
                # Additive quest fields; legacy SD1 snapshots default to a
                # fresh round 1 with score 0.
                round: clamp_round(RocJson.get_number_u64_or(doc, "round", 1)),
                score: RocJson.get_number_u64_or(doc, "score", 0),
                round_didits: RocJson.get_number_u64_or(doc, "rdidits", 0),
                round_notes: RocJson.get_number_u64_or(doc, "rnotes", 0),
                round_moves: RocJson.get_number_u64_or(doc, "rmoves", 0),
                hints: RocJson.get_number_u64_or(doc, "hints", 0),
                quest_state: valid_quest_state(RocJson.get_string_or(doc, "qstate", "")),
            }
        }
}

clamp_round : U64 -> U64
clamp_round = |n| if n == 0 { 1 } else { n }

valid_quest_state : Str -> Str
valid_quest_state = |s| if s == "won" or s == "lost" { s } else { "playing" }

# --- Shared helpers --------------------------------------------------------

as_str_or_empty : RocJson -> Str
as_str_or_empty = |val| match RocJson.as_string(val) {
    Ok(s) => s
    Err(_) => ""
}

tail_after_first_space : Str -> Str
tail_after_first_space = |s| {
    bytes = Str.to_utf8(s)
    len = List.len(bytes)
    i0 = skip_spaces(bytes, 0, len)
    i1 = skip_non_spaces(bytes, i0, len)
    i2 = skip_spaces(bytes, i1, len)
    if i2 >= len { "" } else { RocText.text_of(List.sublist(bytes, { start: i2, len: len - i2 })) }
}

skip_spaces : List(U8), U64, U64 -> U64
skip_spaces = |bytes, idx, len|
    if idx >= len { len } else if byte_at(bytes, idx) == 32 { skip_spaces(bytes, idx + 1, len) } else { idx }

skip_non_spaces : List(U8), U64, U64 -> U64
skip_non_spaces = |bytes, idx, len|
    if idx >= len { len } else if byte_at(bytes, idx) != 32 { skip_non_spaces(bytes, idx + 1, len) } else { idx }

byte_at : List(U8), U64 -> U8
byte_at = |bytes, idx| List.get(bytes, idx) ?? 0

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

expect {
    # Play round 1 to a win with buttons/aliases, then escalate via [Next].
    # Score: expect 10 + didit 15 + didit 15 + note 5 + win bonus 50 = 95.
    m1 = stdio_update(stdio_init(0), "expect water 2 Drink water")
    m2 = stdio_update(m1, "[Done]")
    m3 = stdio_update(m2, "done")
    m4 = stdio_update(m3, "pin quest Pinned It")
    m5 = stdio_update(m4, "[Next]")
    restored = restore(snapshot(m5))
    m4.quest_state == "won" and m4.score == 95 and m4.round_moves == 4
    and m4.last_payload == "note quest Pinned It"
    and m5.round == 2 and m5.quest_state == "playing" and m5.score == 95
    and m5.round_didits == 0 and m5.round_notes == 0 and quest_need_didits(m5) == 3
    and m5.stdio_reply == "NEXT round=2 score=95 Goal R2: 3 trusted Did-Its + 1 sticky note (win +100)"
    and restored.round == 2 and restored.score == 95 and restored.quest_state == "playing"
}

expect {
    # Hint is contextual, costs 5 (floored at 0); next before winning is refused.
    fresh_hint = stdio_update(stdio_init(0), "?")
    m1 = stdio_update(stdio_init(0), "expect water 2 Drink water")
    refused = stdio_update(m1, "next")
    m2 = stdio_update(refused, "[Hint]")
    m3 = stdio_update(m2, "hint")
    m4 = stdio_update(m3, "hint")
    fresh_hint.last_payload == "hint"
    and fresh_hint.stdio_reply == "HINT: expect water 2 Drink water, then didit water (-5 score) score=0"
    and refused.round == 1 and refused.quest_state == "playing"
    and m2.score == 5 and m2.last_payload == "hint"
    and m2.stdio_reply == "HINT: didit water counts toward the quest (-5 score) score=5"
    and m4.score == 0 and m4.hints == 3
}

expect {
    # Aliases canonicalise before recording; illegal input gets feedback
    # and changes nothing (no orphan Did-It, no duplicate expectation).
    m1 = stdio_update(stdio_init(0), "habit water 1 Drink")
    m2 = stdio_update(m1, "DONE water")
    ghost = stdio_update(m2, "didit ghost")
    unknown = stdio_update(ghost, "frobnicate")
    bare_trust = stdio_update(unknown, "trust")
    dup = stdio_update(bare_trust, "expect water 1 Again")
    empty = stdio_update(dup, "")
    bare_note = stdio_update(empty, "note onlyid")
    m1.last_payload == "expect water 1 Drink" and m2.last_payload == "didit water"
    and m2.score == 25 and List.len(ghost.completions) == 1 and ghost.score == 25
    and ghost.stdio_reply == "ERR: unknown_expectation id=ghost (expect ghost 1 <title> first)"
    and unknown.stdio_reply == "ERR: unknown_command frobnicate try help"
    and bare_trust.stdio_reply == "ERR: usage trust <writer>"
    and List.len(dup.expectations) == 1
    and empty.stdio_reply == "ERR: empty_command try help"
    and bare_note.stdio_reply == "ERR: usage note <id> <body>" and List.len(bare_note.revs) == 0
}

expect {
    # Spending the move budget loses the round; restart retries it for -10.
    # Six trusts: moves 6/8 (danger), score 30. Three more: moves 9, lost, 45.
    t1 = stdio_update(stdio_init(0), "trust C")
    t2 = stdio_update(t1, "trust D")
    t3 = stdio_update(t2, "trust E")
    t4 = stdio_update(t3, "trust F")
    t5 = stdio_update(t4, "trust G")
    t6 = stdio_update(t5, "trust H")
    t7 = stdio_update(t6, "trust I")
    t8 = stdio_update(t7, "trust J")
    t9 = stdio_update(t8, "trust K")
    refused = stdio_update(t9, "next")
    retried = stdio_update(refused, "[Restart]")
    danger_line(t6) == "DANGER: only 2 moves left this round!"
    and t9.quest_state == "lost" and t9.score == 45 and t9.round_moves == 9
    and refused.quest_state == "lost"
    and retried.quest_state == "playing" and retried.round == 1
    and retried.round_moves == 0 and retried.score == 35
    and retried.stdio_reply == "RESTART round=1 score=35 Goal R1: 2 trusted Did-Its + 1 sticky note (win +50)"
}

expect {
    # Legacy SD1 snapshot (no quest fields) restores to a fresh round 1.
    legacy = "{\"v\":\"SD1\",\"events\":3,\"lp\":0,\"pl\":\"note n1 hi\",\"outcome\":\"note-saved\",\"revs\":[{\"note_id\":\"n1\",\"rev_id\":\"r1\",\"supersedes\":\"\",\"author\":\"A\",\"body\":\"hi\"}],\"exps\":[{\"id\":\"water\",\"title\":\"Drink\",\"cadence\":\"daily\",\"target_count\":2,\"streak\":0}],\"comps\":[],\"trusted\":[\"A\",\"B\"]}"
    restored = restore(legacy)
    played = stdio_update(restored, "done")
    restored.round == 1 and restored.score == 0 and restored.quest_state == "playing"
    and List.len(restored.revs) == 1 and List.len(restored.expectations) == 1
    and played.round_didits == 1 and played.score == 15
}

expect {
    # Streak counts crossing the target once; untrusted Did-Its earn only 2
    # and no quest credit.
    m0 = add_expectation(init(0), "x", "X", "daily", 1)
    m1 = add_completion(m0, "c1", "x", "A")
    m2 = add_completion(m1, "c2", "x", "A")
    m3 = add_completion(m2, "c3", "x", "A")
    u0 = add_expectation(init(0), "y", "Y", "daily", 1)
    u1 = add_completion(u0, "c9", "y", "C")
    List.map(m3.expectations, |e| e.streak) == [1]
    and u1.round_didits == 0 and u1.score == 12
    and evaluate_expectation(u1, "y") == { listed: 1, trusted: 0, verdict: "due" }
}

expect {
    # View declares goal, live score, danger/hint lines and the button row.
    v = view(init(0))
    Str.contains(v, "[Done] [Hint] [Next] [Restart] [Status]")
    and Str.contains(v, "Goal R1: 2 trusted Did-Its + 1 sticky note (win +50)")
    and Str.contains(v, "Score 0")
    and Str.contains(v, "Moves left: 8. A hint costs 5 score.")
    and Str.contains(v, "Hint: type hint (or [Hint]) for the next best move.")
}

expect {
    # JSON oracle path is preserved and still earns quest credit only for
    # trusted Did-Its; canonicalisation never rewrites JSON or note bodies.
    m1 = update(init(0), 1, "{\"kind\":\"expectation\",\"id\":\"reading\",\"target_count\":2}")
    m2 = update(m1, 1, "{\"kind\":\"record\",\"id\":\"c1\",\"expectation_id\":\"reading\",\"author\":\"A\"}")
    m3 = update(m2, 1, "{\"kind\":\"record\",\"id\":\"c2\",\"expectation_id\":\"reading\",\"author\":\"C\"}")
    evaluate_expectation(m3, "reading") == { listed: 2, trusted: 1, verdict: "due" }
    and m3.round_didits == 1 and m3.score == 27
    and canonical_line("[Done]") == "didit"
    and canonical_line("PIN n1 Hello World") == "note n1 Hello World"
    and canonical_event("{\"kind\":\"record\"}") == "{\"kind\":\"record\"}"
}
