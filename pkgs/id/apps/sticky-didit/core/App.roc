import primitives.Primitives
import transclude.Transclude
import lib.RocNum
import lib.Line
import lib.RocJson
import lib.Ui
import lib.RocText
import kit.Commands
import primitives.OptionalCap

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
##   within a move budget whose slack tightens as rounds escalate. Points
##   only for capped quest progress (first note / needed Did-Its per round,
##   first expectation ever), never after won/lost, so farming and
##   restart-loops cannot mint score: restart forfeits this round's points
##   plus a 10 fee (shortfall after a loss becomes debt repaid from
##   future earnings). Hints cost 5, max 3/round, refused when
##   unaffordable or after won/lost. Seed picks the challenge shape;
##   S-F grade derives from wins/losses/hints/debt.
##   Winning pays 50*R and `next` escalates; running out of moves loses.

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
    local_only : Bool,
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
    round_points : U64,
    hints : U64,
    quest_state : Str,
    variant : U64,
    debt : U64,
    wins : U64,
    losses : U64,
    round_hints : U64,
    refused_caps : List(Str),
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
init = |seed| {
    # A replay cannot request a host stream even before the first input.
    local_only: seed == 18446744073709551615,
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
    round_points: 0,
    hints: 0,
    quest_state: "playing",
    # Seed picks the challenge shape (0/1 = classic for legacy compat):
    # 0: R+1 Did-Its + 1 note, 1: R+1 Did-Its + 2 notes, 2: R+2 Did-Its + 1 note.
    variant: if seed <= 1 { 0 } else { seed % 3 },
    debt: 0,
    wins: 0,
    losses: 0,
    round_hints: 0,
    refused_caps: [],
}

stdio_init : U64 -> Model
stdio_init = |seed| init(seed)

# --- WASM / World update ---------------------------------------------------

update : Model, U64, Str -> Model
update = |model, pid, ev| {
    cap_res = OptionalCap.handle_cap_event(model.refused_caps, ev)
    if cap_res.handled {
        { ..model, refused_caps: cap_res.refused_caps, stdio_reply: cap_res.notice }
    } else {
        m_cap = { ..model, refused_caps: cap_res.refused_caps }
        if m_cap.local_only and pid == 0 {
            m_cap
        } else {
            Commands.route_event(m_cap, pid, canonical_event(ev), { json: apply_json_cmd, line: apply_line_cmd })
        }
    }
}

## Canonicalise word/button aliases BEFORE the event is recorded on the
## tape/command log (route_event) or in last_payload/snapshot. JSON events
## pass through untouched; only the first word of a line is rewritten, so
## note bodies and titles keep their exact case.
canonical_event : Str -> Str
canonical_event = |ev| {
    bytes = Str.to_utf8(ev)
    i = skip_spaces(bytes, 0, List.len(bytes))
    if i < List.len(bytes) and RocText.byte_at(bytes, i) == 123 {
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
    start = if len > 0 and RocText.byte_at(word_bytes, 0) == 91 { 1 } else { 0 }
    end = if len > start and RocText.byte_at(word_bytes, len - 1) == 93 { len - 1 } else { len }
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
        { ..model, outcome: "unknown-kind", stdio_reply: "ERR: unknown_kind ${kind} DANGER: nothing changed" }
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
    if model.outcome == "quit" {
        { ..model, stdio_reply: "ERR: session_ended DANGER: quit already sent; start a new session" }
    } else if is_no_arg_command(cmd.command) and tail_after_first_space(cmd.raw) != "" {
        { ..model, stdio_reply: "ERR: usage ${cmd.command} (no extra words) DANGER: nothing changed" }
    } else {
    match cmd.command {
        "" => { ..model, stdio_reply: "ERR: empty_command try help" }
        "quit" => { ..model, outcome: "quit", stdio_reply: "BYE" }
        "note" => {
            rest = tail_after_first_space(cmd.raw)
            sp = RocText.split_first_word(rest)
            if rest == "" {
                # Bare [Note]: pin the quest sticky (setup-preserving).
                rev_id = next_rev_id(model.revs, List.len(model.revs) + 1)
                m1 = add_note_rev(model, "quest", rev_id, "", "A", "Pinned it")
                { ..m1, stdio_reply: "NOTE_SAVED id=quest heads=${U64.to_str(List.len(heads_for_note(m1.revs, "quest")))}${quest_announce(model, m1)}" }
            } else if sp.first == "" or sp.rest == "" {
                { ..model, stdio_reply: "ERR: usage note <id> <body>" }
            } else {
                rev_id = next_rev_id(model.revs, List.len(model.revs) + 1)
                m1 = add_note_rev(model, sp.first, rev_id, "", "A", sp.rest)
                heads = heads_for_note(m1.revs, sp.first)
                { ..m1, stdio_reply: "NOTE_SAVED id=${sp.first} heads=${U64.to_str(List.len(heads))}${quest_announce(model, m1)}" }
            }
        }
        "expect" => {
            rest = tail_after_first_space(cmd.raw)
            sp1 = RocText.split_first_word(rest)
            sp2 = RocText.split_first_word(sp1.rest)
            target = match U64.from_str(sp2.first) {
                Ok(n) => n
                Err(_) => 0
            }
            if rest == "" {
                # Bare [Expect]: create this seed's focus expectation once.
                if List.is_empty(model.expectations) {
                    focus = focus_expectation(model)
                    m1 = add_expectation(model, focus.id, focus.title, "daily", focus.target)
                    { ..m1, stdio_reply: "EXPECT_CREATED id=${focus.id} target=${U64.to_str(focus.target)}${quest_announce(model, m1)}" }
                } else {
                    { ..model, stdio_reply: "ERR: expectation_exists (didit ${first_due_id(model)} instead) DANGER: nothing changed" }
                }
            } else if sp1.first == "" or sp2.rest == "" or target == 0 or target > 100 {
                { ..model, stdio_reply: "ERR: usage expect <id> <target 1-100> <title> DANGER: nothing changed" }
            } else if List.any(model.expectations, |e| e.id == sp1.first) {
                { ..model, stdio_reply: "ERR: expectation_exists id=${sp1.first} (didit ${sp1.first} instead)" }
            } else {
                m1 = add_expectation(model, sp1.first, sp2.rest, "daily", target)
                { ..m1, stdio_reply: "EXPECT_CREATED id=${sp1.first} target=${U64.to_str(target)}${quest_announce(model, m1)}" }
            }
        }
        "didit" => {
            # Bare [Done] / `done` picks the first due expectation.
            exp_arg = Line.arg(cmd, 0) ?? ""
            exp_id = if exp_arg == "" { first_due_id(model) } else { exp_arg }
            author = Line.arg(cmd, 1) ?? "A"
            didit_tail = RocText.split_first_word(tail_after_first_space(cmd.raw))
            didit_extra = RocText.split_first_word(didit_tail.rest)
            if didit_extra.rest != "" {
                { ..model, stdio_reply: "ERR: usage didit [exp_id] [author] (no extra words) DANGER: nothing changed" }
            } else if exp_id == "" {
                { ..model, stdio_reply: "ERR: no_expectation_yet try expect <id> <target> <title>" }
            } else if !List.any(model.expectations, |e| e.id == exp_id) {
                { ..model, stdio_reply: "ERR: unknown_expectation id=${exp_id} (expect ${exp_id} 1 <title> first)" }
            } else {
                m1 = add_completion(model, "", exp_id, author)
                ev = evaluate_expectation(m1, exp_id)
                untrusted_note = if List.any(model.trusted_writers, |w| w == author) { "" } else { " untrusted_no_credit trust ${author}" }
                { ..m1, stdio_reply: "DIDIT exp=${exp_id} listed=${U64.to_str(ev.listed)} trusted=${U64.to_str(ev.trusted)} verdict=${ev.verdict}${untrusted_note}${quest_announce(model, m1)}" }
            }
        }
        "trust" => {
            w = Line.arg(cmd, 0) ?? ""
            trust_tail = RocText.split_first_word(tail_after_first_space(cmd.raw))
            if trust_tail.rest != "" {
                { ..model, stdio_reply: "ERR: usage trust <writer> (no extra words) DANGER: nothing changed" }
            } else if w == "" {
                { ..model, stdio_reply: "ERR: usage trust <writer>" }
            } else if List.any(model.trusted_writers, |x| x == w) {
                { ..model, stdio_reply: "TRUSTED count=${U64.to_str(List.len(model.trusted_writers))} already_trusted=${w}" }
            } else {
                m1 = add_trusted(model, w)
                { ..m1, stdio_reply: "TRUSTED count=${U64.to_str(List.len(m1.trusted_writers))}${quest_announce(model, m1)}" }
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
                stdio_reply: "STATUS revs=${U64.to_str(List.len(model.revs))} expectations=${U64.to_str(List.len(model.expectations))} completions=${U64.to_str(List.len(model.completions))} round=${U64.to_str(model.round)} score=${U64.to_str(model.score)} quest=${model.quest_state} grade=${grade_letter(model)} debt=${U64.to_str(model.debt)} didits=${U64.to_str(model.round_didits)}/${U64.to_str(quest_need_didits(model))} notes=${U64.to_str(model.round_notes)}/${U64.to_str(quest_need_notes(model))} moves=${U64.to_str(model.round_moves)}/${U64.to_str(quest_budget(model))}",
            }
        }
        "help" => {
            ..model,
            stdio_reply: "COMMANDS: note <id> <body> | expect <id> <target> <title> | didit [exp_id] [author] | trust <writer> | hint | next | restart | score | goal | status | quit | ${button_row(model)}",
        }
        other => { ..model, stdio_reply: "ERR: unknown_command ${other} try help" }
    }
    }
}

is_no_arg_command : Str -> Bool
is_no_arg_command = |word|
    word == "quit" or word == "hint" or word == "next" or word == "restart" or word == "score" or word == "goal" or word == "status" or word == "help"

# --- Quest rounds ----------------------------------------------------------
# Round R: R+1 trusted Did-Its + 1 sticky note. Move slack over the bare
# minimum (need + 1 note) tightens 6,5,4,3,2,... as rounds escalate.
# Points, capped so they cannot be farmed: first note of a round 5,
# trusted Did-Its 15 each up to the need, first expectation ever 10
# (banked). Untrusted/orphan Did-Its, extra notes/Did-Its, extra
# expectations and trusting a writer earn 0 but still spend a move.
# No points or moves are earned/spent after won/lost. Hint -5 (refused
# if unaffordable), restart forfeits round_points + 10, win bonus 50*R.

quest_need_didits : Model -> U64
quest_need_didits = |model| model.round + 1 + (if model.variant == 2 { 1 } else { 0 })

quest_need_notes : Model -> U64
quest_need_notes = |model| if model.variant == 1 { 2 } else { 1 }

focus_expectation : Model -> { id : Str, title : Str, target : U64 }
focus_expectation = |model|
    if model.variant == 1 {
        { id: "stretch", title: "Stretch break", target: 2 }
    } else if model.variant == 2 {
        { id: "read", title: "Read a page", target: 3 }
    } else {
        { id: "water", title: "Drink water", target: 2 }
    }

## S-F run grade from record, hints and unpaid debt (derived, never stored).
grade_letter : Model -> Str
grade_letter = |model|
    if model.wins >= 2 and model.losses == 0 and model.hints <= 1 and model.debt == 0 {
        "S"
    } else if model.wins >= 1 and model.losses == 0 and model.hints <= 2 and model.debt == 0 {
        "A"
    } else if model.wins >= 1 and model.losses <= 1 {
        "B"
    } else if model.wins >= 1 or model.score >= 40 {
        "C"
    } else if model.score >= 15 or model.losses > 0 {
        "D"
    } else if model.score > 0 {
        "E"
    } else {
        "F"
    }

quest_announce : Model, Model -> Str
quest_announce = |before, after|
    if before.quest_state == "playing" and after.quest_state == "won" {
        " QUEST_WON grade=${grade_letter(after)} press [Next]"
    } else if before.quest_state == "playing" and after.quest_state == "lost" {
        " QUEST_LOST grade=${grade_letter(after)} press [Restart]"
    } else {
        ""
    }

quest_slack : U64 -> U64
quest_slack = |rnd| if rnd >= 5 { 2 } else { 7 - rnd }

quest_budget : Model -> U64
quest_budget = |model| quest_need_didits(model) + quest_need_notes(model) - 1 + quest_slack(model.round)

## State-aware declared buttons; every label is an exact typed command.
button_row : Model -> Str
button_row = |model| {
    hint_btn = if model.round_hints >= 3 { "" } else { " [Hint]" }
    if model.quest_state == "won" {
        "Buttons: [Next] [Status]"
    } else if model.quest_state == "lost" {
        "Buttons: [Restart] [Status]"
    } else if List.is_empty(model.expectations) {
        "Buttons: [Expect]${hint_btn} [Restart] [Status]"
    } else if model.round_notes < quest_need_notes(model) {
        "Buttons: [Done] [Note]${hint_btn} [Restart] [Status]"
    } else {
        "Buttons: [Done]${hint_btn} [Restart] [Status]"
    }
}

goal_line : Model -> Str
goal_line = |model| "GOAL R${U64.to_str(model.round)}: ${U64.to_str(quest_need_didits(model))} trusted Did-Its + ${U64.to_str(quest_need_notes(model))} sticky ${note_word(model)} (win +${U64.to_str(50 * model.round)})"

note_word : Model -> Str
note_word = |model| if quest_need_notes(model) > 1 { "notes" } else { "note" }

debt_suffix : Model -> Str
debt_suffix = |model| if model.debt > 0 { " Debt ${U64.to_str(model.debt)}" } else { "" }

score_line : Model -> Str
score_line = |model| "Score ${U64.to_str(model.score)} | Grade ${grade_letter(model)} | Quest ${model.quest_state} | Did-Its ${U64.to_str(model.round_didits)}/${U64.to_str(quest_need_didits(model))} Notes ${U64.to_str(model.round_notes)}/${U64.to_str(quest_need_notes(model))} Moves ${U64.to_str(model.round_moves)}/${U64.to_str(quest_budget(model))}${debt_suffix(model)}"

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
        "Moves left: ${U64.to_str(left)}. A hint costs 5 score (max 3/round)."
    }
}

## Apply points + one move, then settle win/lose. A winning move that also
## spends the last move still wins; the bonus is paid once, on transition.
quest_step : Model, U64 -> Model
quest_step = |model, points| quest_step_mode(model, points, 1)

## track=1: points are this round's and are forfeited on restart.
## track=0: banked setup points (first expectation ever; it cannot be
## re-created, so banking it cannot be farmed).
quest_step_mode : Model, U64, U64 -> Model
quest_step_mode = |model, points, track| {
    if model.quest_state != "playing" {
        # Tool records still land, but a finished round mints no score
        # and spends no moves: no post-win/post-loss farming.
        model
    } else {
    # Earnings first repay carried debt (e.g. hint/restart shortfall from
    # a lost round), so retrying can never refund hints or misses.
    repaid = RocNum.min_u64(model.debt, points)
    net = points - repaid
    m1 = { ..model, score: model.score + net, debt: model.debt - repaid, round_points: model.round_points + net * track, round_moves: model.round_moves + 1 }
    if m1.round_didits >= quest_need_didits(m1) and m1.round_notes >= quest_need_notes(m1) {
        bonus_repaid = RocNum.min_u64(m1.debt, 50 * m1.round)
        { ..m1, quest_state: "won", wins: m1.wins + 1, score: m1.score + 50 * m1.round - bonus_repaid, debt: m1.debt - bonus_repaid, outcome: "quest-won" }
    } else if m1.round_moves > quest_budget(m1) {
        { ..m1, quest_state: "lost", losses: m1.losses + 1, outcome: "quest-lost" }
    } else {
        m1
    }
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
    if model.quest_state != "playing" {
        { ..model, stdio_reply: "ERR: quest_${model.quest_state} DANGER: no hint needed; ${button_row(model)}" }
    } else if model.round_hints >= 3 {
        { ..model, stdio_reply: "ERR: hint_cap_3_per_round DANGER: no more hints this round; nothing charged" }
    } else if model.score < 5 {
        { ..model, stdio_reply: "ERR: hint_costs_5 score=${U64.to_str(model.score)} DANGER: earn score first (expect/didit/note) or type help" }
    } else {
    paid = model.score - 5
    m1 = { ..model, score: paid, hints: model.hints + 1, round_hints: model.round_hints + 1 }
    text = if model.quest_state == "won" {
        "HINT: press [Next] to start the harder round"
    } else if model.quest_state == "lost" {
        "HINT: press [Restart] to retry this round"
    } else if List.is_empty(model.expectations) {
        "HINT: press [Expect] to create the focus habit, then [Done]"
    } else if model.round_didits < quest_need_didits(model) {
        "HINT: didit ${first_due_id(model)} counts toward the quest"
    } else if model.round_notes < quest_need_notes(model) {
        "HINT: press [Note] to pin a sticky (${U64.to_str(model.round_notes)}/${U64.to_str(quest_need_notes(model))})"
    } else {
        "HINT: goal met - press [Next]"
    }
    { ..m1, stdio_reply: "${text} (-5 score) score=${U64.to_str(paid)}" }
    }
}

next_round : Model -> Model
next_round = |model|
    if model.quest_state == "won" {
        m1 = { ..model, round: model.round + 1, round_didits: 0, round_notes: 0, round_moves: 0, round_points: 0, round_hints: 0, quest_state: "playing", outcome: "quest-next" }
        { ..m1, stdio_reply: "NEXT round=${U64.to_str(m1.round)} score=${U64.to_str(m1.score)} ${goal_line(m1)}" }
    } else if model.quest_state == "lost" {
        { ..model, stdio_reply: "ERR: quest_lost press [Restart] to retry round ${U64.to_str(model.round)}" }
    } else {
        { ..model, stdio_reply: "ERR: not_won_yet ${score_line(model)}" }
    }

restart_round : Model -> Model
restart_round = |model|
    if model.quest_state == "won" {
        # Replaying a won round would re-mint its win bonus forever.
        { ..model, stdio_reply: "ERR: quest_won press [Next] for a harder round DANGER: restart would replay this round" }
    } else if model.quest_state == "playing" and model.score < model.round_points + 10 {
        # A voluntary reset must be paid for in full; a lost round can
        # always restart (below), so this never dead-ends the game.
        { ..model, stdio_reply: "ERR: restart_costs_${U64.to_str(model.round_points + 10)} score=${U64.to_str(model.score)} DANGER: finish or lose the round first" }
    } else {
        due = model.round_points + 10
        paid = if model.score >= due { model.score - due } else { 0 }
        # Shortfall (only reachable after a loss) becomes debt repaid
        # from future earnings: hints/misses are never refunded by retry.
        shortfall = if model.score >= due { 0 } else { due - model.score }
        m1 = { ..model, score: paid, debt: model.debt + shortfall, round_didits: 0, round_notes: 0, round_moves: 0, round_points: 0, round_hints: 0, quest_state: "playing", outcome: "quest-restart" }
        { ..m1, stdio_reply: "RESTART round=${U64.to_str(m1.round)} score=${U64.to_str(paid)} ${goal_line(m1)}" }
    }

# --- Domain operations -----------------------------------------------------

add_note_rev : Model, Str, Str, Str, Str, Str -> Model
add_note_rev = |model, note_id, rev_id, supersedes, author, body| {
    if rev_id != "" and List.any(model.revs, |r| r.rev_id == rev_id) {
        # Sync replay of a known revision: idempotent, no points/move.
        { ..model, outcome: "note-already-recorded" }
    } else {
    nid = if note_id == "" { "note-${U64.to_str(List.len(model.revs) + 1)}" } else { note_id }
    rid = if rev_id == "" { "rev-${U64.to_str(List.len(model.revs) + 1)}" } else { rev_id }
    entry = {
        note_id: nid,
        rev_id: rid,
        supersedes: supersedes,
        author: if author == "" { "A" } else { author },
        body: body,
    }
    points = if model.round_notes < quest_need_notes(model) { 5 } else { 0 }
    quest_notes = if model.quest_state == "playing" { RocNum.min_u64(model.round_notes + 1, quest_need_notes(model)) } else { model.round_notes }
    quest_step({ ..model, revs: List.append(model.revs, entry), round_notes: quest_notes, outcome: "note-saved" }, points)
    }
}

next_rev_id : List(NoteRev), U64 -> Str
next_rev_id = |revs, candidate| {
    rid = "r${U64.to_str(candidate)}"
    if List.any(revs, |r| r.rev_id == rid) {
        next_rev_id(revs, candidate + 1)
    } else {
        rid
    }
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
    tc = if target == 0 { 1 } else if target > 100 { 100 } else { target }
    entry = { id: eid, title: t, cadence: cad, target_count: tc, streak: 0 }
    if List.any(model.expectations, |e| e.id == eid) {
        { ..model, outcome: "expectation-exists" }
    } else if List.is_empty(model.expectations) {
        quest_step_mode({ ..model, expectations: List.append(model.expectations, entry), outcome: "expectation-created" }, 10, 0)
    } else {
        quest_step({ ..model, expectations: List.append(model.expectations, entry), outcome: "expectation-created" }, 0)
    }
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
        progress = counts and model.quest_state == "playing" and model.round_didits < quest_need_didits(model)
        m_done = {
            ..m_mid,
            expectations: next_exps,
            round_didits: if progress { model.round_didits + 1 } else { model.round_didits },
            outcome: "completed",
        }
        quest_step(m_done, if progress { 15 } else { 0 })
    }
}

add_trusted : Model, Str -> Model
add_trusted = |model, writer|
    if writer == "" or List.any(model.trusted_writers, |w| w == writer) {
        model
    } else {
        quest_step({ ..model, trusted_writers: List.append(model.trusted_writers, writer), outcome: "trusted-added" }, 0)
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
                    Ui.text("Hint: [Hint] costs 5 score, max 3 per round; debt survives restart."),
                    Ui.text(button_row(model)),
                ]),
                Ui.section("Sticky Notes", note_cards),
                Ui.section("Did-It Expectations", [Ui.table_with_caps("Habits & Expectations", Ui.default_table_caps, List.concat([header], exp_rows))]),
                Ui.status_bar_text(
                    "sticky-didit",
                    "revs=${U64.to_str(List.len(model.revs))} expectations=${U64.to_str(List.len(model.expectations))} completions=${U64.to_str(List.len(model.completions))}",
                ),
            ]),
        ]),
        [Ui.action("note", "add_note", "Add Sticky"), Ui.action("didit", "record_didit", "Did-It!"), Ui.action("hint", "quest_hint", "Hint"), Ui.action("next", "quest_next", "Next Round"), Ui.action("restart", "quest_restart", "Restart"), Ui.action("status", "quest_status", "Status")],
    )
    Ui.render_json(doc)
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

# --- Records, Wants, Snapshot / Restore ------------------------------------

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |model|
    if model.local_only {
        "{\"v\":1,\"subscribe\":[],\"requests\":[]}"
    } else {
        "{\"v\":1,\"subscribe\":[\"notes\"],\"requests\":[]}"
    }

records : Model -> Str
records = |model| {
    r_j = Str.join_with(List.map(model.revs, encode_rev), ",")
    e_j = Str.join_with(List.map(model.expectations, |e| encode_exp(model, e)), ",")
    c_j = Str.join_with(List.map(model.completions, encode_comp), ",")
    t_j = Str.join_with(List.map(model.trusted_writers, Line.json_quote), ",")
    trefs_j = Str.join_with(List.map(sticky_transclude_refs(model), Line.json_quote), ",")
    "{\"app_id\":\"sticky-didit\",\"events\":${U64.to_str(model.events)},\"last_participant\":${U64.to_str(model.last_participant)},\"last_payload\":${Line.json_quote(model.last_payload)},\"outcome\":${Line.json_quote(model.outcome)},\"notes\":[${r_j}],\"expectations\":[${e_j}],\"completions\":[${c_j}],\"trusted_writers\":[${t_j}],\"transclude_refs\":[${trefs_j}],\"round\":${U64.to_str(model.round)},\"score\":${U64.to_str(model.score)},\"quest_state\":${Line.json_quote(model.quest_state)},\"hints\":${U64.to_str(model.hints)},\"round_points\":${U64.to_str(model.round_points)},\"grade\":${Line.json_quote(grade_letter(model))},\"variant\":${U64.to_str(model.variant)},\"debt\":${U64.to_str(model.debt)},\"wins\":${U64.to_str(model.wins)},\"losses\":${U64.to_str(model.losses)}}"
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
    local_j = if model.local_only { ",\"local_only\":1" } else { "" }
    r_j = Str.join_with(List.map(model.revs, encode_rev), ",")
    e_j = Str.join_with(List.map(model.expectations, |e| "{\"id\":${Line.json_quote(e.id)},\"title\":${Line.json_quote(e.title)},\"cadence\":${Line.json_quote(e.cadence)},\"target_count\":${U64.to_str(e.target_count)},\"streak\":${U64.to_str(e.streak)}}"), ",")
    c_j = Str.join_with(List.map(model.completions, encode_comp), ",")
    t_j = Str.join_with(List.map(model.trusted_writers, Line.json_quote), ",")
    "{\"v\":\"SD1\",\"events\":${U64.to_str(model.events)},\"lp\":${U64.to_str(model.last_participant)},\"pl\":${Line.json_quote(model.last_payload)},\"outcome\":${Line.json_quote(model.outcome)},\"revs\":[${r_j}],\"exps\":[${e_j}],\"comps\":[${c_j}],\"trusted\":[${t_j}],\"round\":${U64.to_str(model.round)},\"score\":${U64.to_str(model.score)},\"rdidits\":${U64.to_str(model.round_didits)},\"rnotes\":${U64.to_str(model.round_notes)},\"rmoves\":${U64.to_str(model.round_moves)},\"rpoints\":${U64.to_str(model.round_points)},\"hints\":${U64.to_str(model.hints)},\"qstate\":${Line.json_quote(model.quest_state)},\"variant\":${U64.to_str(model.variant)},\"debt\":${U64.to_str(model.debt)},\"wins\":${U64.to_str(model.wins)},\"losses\":${U64.to_str(model.losses)},\"rhints\":${U64.to_str(model.round_hints)}${local_j}}"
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
                target_count: clamp_target(RocJson.get_number_u64_or(i, "target_count", 0)),
                streak: RocJson.get_number_u64_or(i, "streak", 0),
            })
            comps = List.map(RocJson.get_array_or(doc, "comps", []), |i| {
                id: RocJson.get_string_or(i, "id", ""),
                expectation_id: RocJson.get_string_or(i, "expectation_id", ""),
                author: RocJson.get_string_or(i, "author", ""),
            })
            trusted = List.map(RocJson.get_array_or(doc, "trusted", []), as_str_or_empty)
            # Snapshots are player-editable, so quest fields are clamped
            # to what play can actually reach and qstate is re-derived
            # from the counters instead of trusted as written.
            safe_round = clamp_round(RocJson.get_number_u64_or(doc, "round", 1))
            raw_variant = RocJson.get_number_u64_or(doc, "variant", 0)
            safe_variant = if raw_variant > 2 { 0 } else { raw_variant }
            safe_need = safe_round + 1 + (if safe_variant == 2 { 1 } else { 0 })
            safe_need_notes = if safe_variant == 1 { 2 } else { 1 }
            safe_budget = safe_need + safe_need_notes - 1 + quest_slack(safe_round)
            safe_didits = RocNum.min_u64(RocJson.get_number_u64_or(doc, "rdidits", 0), safe_need)
            safe_notes = RocNum.min_u64(RocJson.get_number_u64_or(doc, "rnotes", 0), safe_need_notes)
            safe_moves = RocNum.min_u64(RocJson.get_number_u64_or(doc, "rmoves", 0), safe_budget + 1)
            safe_score = RocNum.min_u64(RocJson.get_number_u64_or(doc, "score", 0), 100 * safe_round * safe_round + 100)
            # Hint purchases can lower score below earned round points, so
            # clamp this counter to the round's reachable earnings only.
            safe_rpoints = RocNum.min_u64(RocJson.get_number_u64_or(doc, "rpoints", 0), 15 * safe_need + 5 * safe_need_notes)
            safe_qstate = if safe_didits >= safe_need and safe_notes >= safe_need_notes {
                "won"
            } else if safe_moves > safe_budget {
                "lost"
            } else {
                "playing"
            }
            {
                local_only: RocJson.get_number_u64_or(doc, "local_only", 0) == 1,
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
                round: safe_round,
                score: safe_score,
                round_didits: safe_didits,
                round_notes: safe_notes,
                round_moves: safe_moves,
                round_points: safe_rpoints,
                hints: RocNum.min_u64(RocJson.get_number_u64_or(doc, "hints", 0), 10000),
                quest_state: safe_qstate,
                variant: safe_variant,
                debt: RocNum.min_u64(RocJson.get_number_u64_or(doc, "debt", 0), 500),
                wins: RocNum.min_u64(RocJson.get_number_u64_or(doc, "wins", 0), if safe_qstate == "won" { safe_round } else { safe_round - 1 }),
                losses: RocNum.min_u64(RocJson.get_number_u64_or(doc, "losses", 0), 10000),
                round_hints: RocNum.min_u64(RocJson.get_number_u64_or(doc, "rhints", 0), 3),
                refused_caps: [],
            }
        }
}

clamp_round : U64 -> U64
clamp_round = |n| if n == 0 { 1 } else if n > 100 { 100 } else { n }

clamp_target : U64 -> U64
clamp_target = |n| if n == 0 { 1 } else if n > 100 { 100 } else { n }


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
    if idx >= len { len } else if RocText.byte_at(bytes, idx) == 32 { skip_spaces(bytes, idx + 1, len) } else { idx }

skip_non_spaces : List(U8), U64, U64 -> U64
skip_non_spaces = |bytes, idx, len|
    if idx >= len { len } else if RocText.byte_at(bytes, idx) != 32 { skip_non_spaces(bytes, idx + 1, len) } else { idx }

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
    won_restart = stdio_update(m4, "[Restart]")
    won_farm = stdio_update(m4, "note extra Farm")
    won_status = stdio_update(m4, "[Status]")
    m5 = stdio_update(m4, "[Next]")
    restored = restore(snapshot(m5))
    m4.quest_state == "won" and m4.score == 95 and m4.round_moves == 4
    and m4.last_payload == "note quest Pinned It"
    and m5.round == 2 and m5.quest_state == "playing" and m5.score == 95
    and m5.round_didits == 0 and m5.round_notes == 0 and quest_need_didits(m5) == 3
    and won_restart.quest_state == "won" and won_restart.score == 95
    and Str.contains(won_restart.stdio_reply, "ERR: quest_won")
    and won_farm.score == 95 and won_farm.round_moves == 4 and List.len(won_farm.revs) == 2
    and Str.contains(won_status.stdio_reply, "STATUS")
    and quest_budget(m5) == 8
    and m5.stdio_reply == "NEXT round=2 score=95 GOAL R2: 3 trusted Did-Its + 1 sticky note (win +100)"
    and restored.round == 2 and restored.score == 95 and restored.quest_state == "playing"
}

expect {
    # Hint is contextual and costs 5; at score 0 it is refused, not free.
    # Next before winning is refused too.
    fresh_hint = stdio_update(stdio_init(0), "?")
    m1 = stdio_update(stdio_init(0), "expect water 2 Drink water")
    refused = stdio_update(m1, "next")
    m2 = stdio_update(refused, "[Hint]")
    m3 = stdio_update(m2, "hint")
    m4 = stdio_update(m3, "hint")
    fresh_hint.last_payload == "hint" and fresh_hint.hints == 0 and fresh_hint.score == 0
    and Str.contains(fresh_hint.stdio_reply, "ERR: hint_costs_5")
    and refused.round == 1 and refused.quest_state == "playing"
    and m2.score == 5 and m2.last_payload == "hint"
    and m2.stdio_reply == "HINT: didit water counts toward the quest (-5 score) score=5"
    and m4.score == 0 and m4.hints == 2
    and Str.contains(m4.stdio_reply, "ERR: hint_costs_5")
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
    extra_hint = stdio_update(bare_note, "hint please")
    extra_didit = stdio_update(extra_hint, "didit water A extra")
    extra_trust = stdio_update(extra_didit, "trust C D")
    bad_target = stdio_update(extra_trust, "expect other abc Title")
    zero_target = stdio_update(bad_target, "expect other 0 Title")
    no_title = stdio_update(zero_target, "expect other 2")
    m1.last_payload == "expect water 1 Drink" and m2.last_payload == "didit water"
    and m2.score == 25 and List.len(ghost.completions) == 1 and ghost.score == 25
    and ghost.stdio_reply == "ERR: unknown_expectation id=ghost (expect ghost 1 <title> first)"
    and unknown.stdio_reply == "ERR: unknown_command frobnicate try help"
    and bare_trust.stdio_reply == "ERR: usage trust <writer>"
    and List.len(dup.expectations) == 1
    and empty.stdio_reply == "ERR: empty_command try help"
    and bare_note.stdio_reply == "ERR: usage note <id> <body>" and List.len(bare_note.revs) == 0
    and Str.contains(extra_hint.stdio_reply, "ERR: usage hint")
    and Str.contains(extra_didit.stdio_reply, "ERR: usage didit")
    and Str.contains(extra_trust.stdio_reply, "ERR: usage trust")
    and List.len(extra_didit.completions) == 1 and List.len(extra_trust.trusted_writers) == 2
    and Str.contains(bad_target.stdio_reply, "ERR: usage expect")
    and Str.contains(zero_target.stdio_reply, "ERR: usage expect")
    and Str.contains(no_title.stdio_reply, "ERR: usage expect")
    and List.len(no_title.expectations) == 1 and no_title.score == 25
}

expect {
    # Play to a loss: didits done but no note, then waste the budget on
    # trusts (0 points each). Restart forfeits round points (30) + 10.
    # Score: expect 10 (banked) + didit 15 + didit 15 = 40; restart -> 0.
    e1 = stdio_update(stdio_init(0), "expect water 2 Drink water")
    d1 = stdio_update(e1, "[Done]")
    d2 = stdio_update(d1, "done")
    t1 = stdio_update(d2, "trust C")
    t2 = stdio_update(t1, "trust D")
    t3 = stdio_update(t2, "trust E")
    t4 = stdio_update(t3, "trust F")
    t5 = stdio_update(t4, "trust G")
    t6 = stdio_update(t5, "trust H")
    refused = stdio_update(t6, "next")
    lost_farm = stdio_update(t6, "note late Too late")
    retried = stdio_update(refused, "[Restart]")
    danger_line(t3) == "DANGER: only 2 moves left this round!"
    and t6.quest_state == "lost" and t6.score == 40 and t6.round_moves == 9
    and t6.round_points == 30
    and refused.quest_state == "lost"
    and lost_farm.score == 40 and lost_farm.round_moves == 9 and List.len(lost_farm.revs) == 1
    and lost_farm.round_notes == 0 and restore(snapshot(lost_farm)).quest_state == "lost"
    and retried.quest_state == "playing" and retried.round == 1
    and retried.round_moves == 0 and retried.round_points == 0 and retried.score == 0
    and retried.stdio_reply == "RESTART round=1 score=0 GOAL R1: 2 trusted Did-Its + 1 sticky note (win +50)"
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
    # Streak counts crossing the target once; untrusted Did-Its earn 0
    # and no quest credit; Did-Its past the need earn 0 too.
    m0 = add_expectation(init(0), "x", "X", "daily", 1)
    m1 = add_completion(m0, "c1", "x", "A")
    m2 = add_completion(m1, "c2", "x", "A")
    m3 = add_completion(m2, "c3", "x", "A")
    u0 = add_expectation(init(0), "y", "Y", "daily", 1)
    u1 = add_completion(u0, "c9", "y", "C")
    List.map(m3.expectations, |e| e.streak) == [1]
    and m3.score == 40 and m3.round_didits == 2
    and u1.round_didits == 0 and u1.score == 10
    and evaluate_expectation(u1, "y") == { listed: 1, trusted: 0, verdict: "due" }
}

expect {
    # View declares goal, live score, danger/hint lines and the button row.
    v = view(init(0))
    Str.contains(v, "Buttons: [Expect] [Hint] [Restart] [Status]")
    and Str.contains(v, "GOAL R1: 2 trusted Did-Its + 1 sticky note (win +50)")
    and Str.contains(v, "Score 0")
    and Str.contains(v, "Moves left: 8. A hint costs 5 score (max 3/round).")
    and Str.contains(v, "Hint: [Hint] costs 5 score, max 3 per round; debt survives restart.")
    and Str.contains(v, "Grade F")
}

expect {
    # JSON oracle path is preserved and still earns quest credit only for
    # trusted Did-Its; canonicalisation never rewrites JSON or note bodies.
    m1 = update(init(0), 1, "{\"kind\":\"expectation\",\"id\":\"reading\",\"target_count\":2}")
    m2 = update(m1, 1, "{\"kind\":\"record\",\"id\":\"c1\",\"expectation_id\":\"reading\",\"author\":\"A\"}")
    m3 = update(m2, 1, "{\"kind\":\"record\",\"id\":\"c2\",\"expectation_id\":\"reading\",\"author\":\"C\"}")
    evaluate_expectation(m3, "reading") == { listed: 2, trusted: 1, verdict: "due" }
    and m3.round_didits == 1 and m3.score == 25
    and canonical_line("[Done]") == "didit"
    and canonical_line("PIN n1 Hello World") == "note n1 Hello World"
    and canonical_event("{\"kind\":\"record\"}") == "{\"kind\":\"record\"}"
}

expect {
    # Anti-farm caps: extra expectations/notes earn 0, and restart
    # forfeits round_points + 10, so progress cannot be re-minted.
    e1 = stdio_update(stdio_init(0), "expect water 2 Drink water")
    e2 = stdio_update(e1, "expect read 1 Read")
    n1 = stdio_update(e2, "note a First")
    n2 = stdio_update(n1, "note b Second")
    d1 = stdio_update(n2, "done")
    # score 10 + 0 + 5 + 0 + 15 = 30, round_points 20, restart costs 30.
    paid = stdio_update(d1, "[Restart]")
    e2.score == 10 and n2.score == 15 and d1.score == 30
    and d1.round_points == 20 and d1.round_notes == 1
    and paid.score == 0 and paid.round_points == 0 and paid.round_moves == 0
    and List.len(paid.expectations) == 2 and List.len(paid.revs) == 2
}

expect {
    # Voluntary restart refusal when the fee cannot be covered, and
    # quit locks the session against further scoring.
    e1 = stdio_update(stdio_init(0), "expect water 2 Drink water")
    d1 = stdio_update(e1, "done")
    h1 = stdio_update(d1, "hint")
    refused = stdio_update(h1, "restart")
    q1 = stdio_update(h1, "quit")
    after_quit = stdio_update(q1, "done")
    h1.score == 20 and h1.round_points == 15
    and Str.contains(refused.stdio_reply, "ERR: restart_costs_25")
    and refused.quest_state == "playing" and refused.round_moves == h1.round_moves
    and q1.stdio_reply == "BYE"
    and Str.contains(after_quit.stdio_reply, "ERR: session_ended")
    and after_quit.score == 20 and List.len(after_quit.completions) == 1
}

expect {
    # Hints reduce the live score without changing this round's earned
    # points. A snapshot taken after hints must preserve both counters.
    e1 = stdio_update(stdio_init(0), "expect water 2 Drink water")
    d1 = stdio_update(e1, "done")
    h1 = stdio_update(d1, "hint")
    h2 = stdio_update(h1, "hint")
    h3 = stdio_update(h2, "hint")
    restored = restore(snapshot(h3))
    h3.score == 10 and h3.round_points == 15
    and restored.score == h3.score and restored.round_points == h3.round_points
    and snapshot(restored) == snapshot(h3)
}

expect {
    # Forged snapshots are clamped to reachable values and qstate is
    # re-derived from counters, not trusted as written.
    forged = "{\"v\":\"SD1\",\"round\":1,\"score\":999999,\"rdidits\":99,\"rnotes\":99,\"rmoves\":99,\"rpoints\":999,\"qstate\":\"playing\",\"revs\":[],\"exps\":[],\"comps\":[],\"trusted\":[\"A\"]}"
    restored = restore(forged)
    fake_lost = restore("{\"v\":\"SD1\",\"round\":1,\"score\":0,\"rdidits\":0,\"rnotes\":0,\"rmoves\":0,\"qstate\":\"lost\",\"revs\":[],\"exps\":[],\"comps\":[],\"trusted\":[\"A\"]}")
    restored.score == 200 and restored.round_didits == 2 and restored.round_notes == 1
    and restored.round_moves == 9 and restored.round_points == 35
    and restored.quest_state == "won"
    and fake_lost.quest_state == "playing"
}

expect {
    # Button-only win to completion: [Expect] [Done] [Done] [Note],
    # state-aware buttons at each phase, grade A, then [Next] escalates.
    m1 = stdio_update(stdio_init(0), "[Expect]")
    m2 = stdio_update(m1, "[Done]")
    m3 = stdio_update(m2, "[Done]")
    m4 = stdio_update(m3, "[Note]")
    m5 = stdio_update(m4, "[Next]")
    button_row(stdio_init(0)) == "Buttons: [Expect] [Hint] [Restart] [Status]"
    and button_row(m1) == "Buttons: [Done] [Note] [Hint] [Restart] [Status]"
    and m4.quest_state == "won" and m4.score == 95 and m4.wins == 1
    and Str.contains(m4.stdio_reply, "QUEST_WON grade=A")
    and button_row(m4) == "Buttons: [Next] [Status]"
    and grade_letter(m4) == "A" and m5.round == 2 and m5.quest_state == "playing"
}

expect {
    # Lose to completion after buying a hint: restart shortfall becomes
    # debt, so the hint is not refunded by retrying. Score path:
    # expect 10, done +15, hint -5 = 20; waste trusts to lose;
    # restart due 15+10=25 -> debt 5; next done nets 15-5=10.
    e1 = stdio_update(stdio_init(0), "[Expect]")
    d1 = stdio_update(e1, "[Done]")
    h1 = stdio_update(d1, "[Hint]")
    t1 = stdio_update(h1, "trust C")
    t2 = stdio_update(t1, "trust D")
    t3 = stdio_update(t2, "trust E")
    t4 = stdio_update(t3, "trust F")
    t5 = stdio_update(t4, "trust G")
    t6 = stdio_update(t5, "trust H")
    t7 = stdio_update(t6, "trust I")
    retried = stdio_update(t7, "[Restart]")
    repaid = stdio_update(retried, "[Done]")
    h1.score == 20 and t7.quest_state == "lost" and t7.losses == 1
    and Str.contains(t7.stdio_reply, "QUEST_LOST")
    and button_row(t7) == "Buttons: [Restart] [Status]"
    and retried.score == 0 and retried.debt == 5 and retried.hints == 1
    and List.len(retried.expectations) == 1
    and repaid.score == 10 and repaid.debt == 0 and repaid.round_didits == 1
}

expect {
    # Seed varies the challenge shape; snapshot preserves the variant,
    # legacy snapshots (no variant field) stay classic.
    classic = stdio_init(0)
    sticky = stdio_init(4)
    didit_heavy = stdio_init(2)
    restored = restore(snapshot(sticky))
    classic.variant == 0 and quest_need_didits(classic) == 2 and quest_need_notes(classic) == 1
    and sticky.variant == 1 and quest_need_notes(sticky) == 2 and quest_budget(sticky) == 9
    and Str.contains(goal_line(sticky), "+ 2 sticky notes")
    and didit_heavy.variant == 2 and quest_need_didits(didit_heavy) == 3 and quest_budget(didit_heavy) == 9
    and restored.variant == 1 and quest_need_notes(restored) == 2
}

expect {
    # Hints cap at 3 per round (4th refused, nothing charged, button
    # disappears) and are refused after the round is won.
    e1 = stdio_update(stdio_init(0), "[Expect]")
    d1 = stdio_update(e1, "[Done]")
    d2 = stdio_update(d1, "[Done]")
    h1 = stdio_update(d2, "hint")
    h2 = stdio_update(h1, "hint")
    h3 = stdio_update(h2, "hint")
    h4 = stdio_update(h3, "hint")
    won = stdio_update(h3, "[Note]")
    won_hint = stdio_update(won, "hint")
    h3.score == 25 and h3.round_hints == 3
    and Str.contains(h4.stdio_reply, "ERR: hint_cap_3_per_round") and h4.score == 25
    and button_row(h3) == "Buttons: [Done] [Note] [Restart] [Status]"
    and won.quest_state == "won" and won_hint.score == won.score
    and Str.contains(won_hint.stdio_reply, "ERR: quest_won")
}

expect {
    # Forged additive fields are clamped to reachable values.
    forged = restore("{\"v\":\"SD1\",\"round\":1,\"score\":0,\"variant\":99,\"debt\":99999,\"wins\":99,\"losses\":99999,\"rhints\":99,\"hints\":99999,\"revs\":[],\"exps\":[],\"comps\":[],\"trusted\":[\"A\"]}")
    forged.variant == 0 and forged.debt == 500 and forged.wins == 0
    and forged.losses == 10000 and forged.round_hints == 3 and forged.hints == 10000
    and grade_letter(forged) == "D"
}

# Oracle: the preset suppresses only the stream. Save and restore preserve
# that choice and the actual participant edit. Ordinary saves stay unmarked.
expect {
    normal = init(13)
    offline = init(18446744073709551615)
    edited = update(offline, 1, "note home Water the plants")
    saved = snapshot(edited)
    loaded = restore(saved)
    wants(normal) == "{\"v\":1,\"subscribe\":[\"notes\"],\"requests\":[]}"
    and wants(init(18446744073709551614)) == wants(normal)
    and !(Str.contains(snapshot(normal), "local_only"))
    and wants(restore(snapshot(normal))) == wants(normal)
    and wants(offline) == "{\"v\":1,\"subscribe\":[],\"requests\":[]}"
    and wants(edited) == wants(offline)
    and wants(loaded) == wants(offline)
    and List.len(loaded.revs) == 1
    and Str.contains(saved, "Water the plants")
    and snapshot(loaded) == saved
    and snapshot(update(loaded, 0, "{\"cap\":\"notes\"}")) == saved
}

# --- Shared Primitives & Transclude integration -----------------------------

canonical_item_uri : Str -> Str
canonical_item_uri = |id| Primitives.canonical_uri("sticky-didit", "sticky", id)

expect {
    u = canonical_item_uri("s-1")
    u == "id.sticky-didit/v1:sticky:s-1"
        and Primitives.extract_refs("See [[note:index]]") == ["note:index"]
        and (match Transclude.parse_directives("@ref(target=\"${u}\")") { Ok(d) => List.len(d) == 1, Err(_) => Bool.False })
}

sticky_transclude_refs : Model -> List(Str)
sticky_transclude_refs = |model|
    List.fold(model.revs, [], |acc, r| {
        match Transclude.parse_directives(r.body) {
            Ok(dirs) => List.concat(acc, List.map(dirs, |d| d.target))
            Err(_) => acc
        }
    })

expect Str.contains(records(init(0)), "\"transclude_refs\":")

# Oracle: OptionalCap refusal suppresses notes subscription in wants and degrades cleanly.
expect {
    m0 = init(0)
    refused = update(m0, 0, "{\"cap\":\"subscription\",\"spec\":\"notes\",\"ok\":false,\"error\":\"cap_denied\"}")
    granted = update(refused, 0, "{\"cap\":\"subscription\",\"spec\":\"notes\",\"ok\":true}")
    Str.contains(wants(m0), "\"notes\"")
        and wants(refused) == "{}"
        and OptionalCap.is_refused(refused.refused_caps, "notes")
        and Str.contains(wants(granted), "\"notes\"")
}
