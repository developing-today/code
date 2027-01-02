import lib.Line
import lib.RocJson
import lib.Ui
import layout.Layout
import lib.RocText
import kit.Commands
import widgets.AutoHints
import widgets.GraphExplorer
import primitives.Primitives
import transclude.Transclude
import workspace_pages_api.WorkspacePagesApi
import vault_api.VaultApi
import issue_board_api.IssueBoardApi
import primitives.OptionalCap

## Workspace Pages & Structured Database Pages.
##
## Features:
## - Hierarchical workspace pages with typed content blocks (`heading`, `todo`,
##   `bullet`, `text`).
## - Structured typed database rows with status filtering and numeric rollup.
## - Idempotent markdown/external-ID import (deduplicating by `external_id`).
## - Composable `id-layout` sidebar + workspace canvas adapting across breakpoints.
## - Escape-free `roc-stdio` line protocol (`page`, `block`, `row`, `filter`, `import`, `list`, `quit`).
## - Challenge mode (`challenge`): a 6-round escalating quiz derived from this
##   app's own commands/behaviour; `answer <n>` or bare `1`-`4`, `hint` (-25,
##   once per round), 3 lives, streak scoring, win at >=4/6 with an S/A/B/C
##   grade, `next` after game over banks the score into a harder run, and
##   `challenge off` / `quit` exits. Idle records/snapshots are byte-identical
##   to the pre-challenge format; legacy snapshots restore exactly.

Block : {
    kind : Str,
    text : Str,
}

Page : {
    id : Str,
    external_id : Str,
    title : Str,
    policy : Str,
    blocks : List(Block),
}

DbRow : {
    id : Str,
    title : Str,
    status : Str,
    points : U64,
}

Model : {
    local_only : Bool,
    pages : List(Page),
    active_page : Str,
    rows : List(DbRow),
    filter_status : Str,
    events : U64,
    last_participant : U64,
    last_payload : Str,
    outcome : Str,
    stdio_reply : Str,
    current_date : Str,
    ch_active : Bool,
    ch_over : Bool,
    ch_won : Bool,
    ch_round : U64,
    ch_level : U64,
    ch_score : I64,
    ch_banked : I64,
    ch_lives : U64,
    ch_streak : U64,
    ch_correct : U64,
    ch_hint_used : Bool,
    ch_msg : Str,
    refused_caps : List(Str),
}

ChalQuestion : {
    prompt : Str,
    options : List(Str),
    answer : U64,
    hint : Str,
    points : U64,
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
    local_only: seed == 18446744073709551615,
    pages: [],
    active_page: "",
    rows: [],
    filter_status: "",
    events: 0,
    last_participant: 0,
    last_payload: "",
    outcome: "init",
    stdio_reply: "READY workspace-pages",
    current_date: ws_date_for_seed(if seed == 18446744073709551615 { 0 } else { seed }),
    ch_active: Bool.False,
    ch_over: Bool.False,
    ch_won: Bool.False,
    ch_round: 0,
    ch_level: 1,
    ch_score: 0,
    ch_banked: 0,
    ch_lives: 3,
    ch_streak: 0,
    ch_correct: 0,
    ch_hint_used: Bool.False,
    ch_msg: "",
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
            Commands.route_event(m_cap, pid, ev, { json: apply_json_cmd, line: apply_line_cmd })
        }
    }
}

apply_json_cmd : Model, RocJson -> Model
apply_json_cmd = |model, doc| {
    kind = RocJson.get_string_or(doc, "kind", "")
    # Bare choices parse as JSON numbers in the browser.
    payload = model.last_payload
    if model.ch_active and (payload == "1" or payload == "2" or payload == "3" or payload == "4") {
        apply_line_cmd(model, payload)
    } else if kind == "CreatePage" or kind == "page" {
        title = RocJson.get_string_or(doc, "title", "")
        ext_id = RocJson.get_string_or(doc, "external_id", "")
        pol = RocJson.get_string_or(doc, "policy", "")
        add_page_idempotent(model, ext_id, if title == "" { "Untitled" } else { title }, if pol == "private" { "private" } else { "public" }, [])
    } else if kind == "OpenPage" or kind == "open" {
        open_page(model, RocJson.get_string_or(doc, "page_id", ""))
    } else if kind == "AddBlock" or kind == "block" {
        pid_str = RocJson.get_string_or(doc, "page_id", "")
        target_id = if pid_str == "" { model.active_page } else { pid_str }
        bkind = normalize_block_kind(RocJson.get_string_or(doc, "block_kind", ""))
        btext = RocJson.get_string_or(doc, "text", "")
        add_block(model, target_id, { kind: bkind, text: btext })
    } else if kind == "AddRow" or kind == "row" {
        title = RocJson.get_string_or(doc, "title", "")
        status = RocJson.get_string_or(doc, "status", "")
        pts = RocJson.get_number_u64_or(doc, "points", 0)
        add_row(model, title, if status == "" { "open" } else { status }, pts)
    } else if kind == "Filter" or kind == "filter" {
        { ..model, filter_status: RocJson.get_string_or(doc, "status", ""), outcome: "filtered" }
    } else if kind == "challenge" {
        if RocJson.get_string_or(doc, "arg", "") == "off" { chal_exit(model) } else { chal_start_cmd(model) }
    } else if kind == "answer" {
        if model.ch_active { chal_answer(model, RocJson.get_digits_u64_or(doc, "n", 19, 0)) } else { chal_no_challenge(model) }
    } else if kind == "hint" {
        if model.ch_active { chal_hint(model) } else { chal_no_challenge(model) }
    } else if kind == "next" {
        if model.ch_active { chal_next(model) } else { chal_no_challenge(model) }
    } else if kind == "ImportMarkdown" or kind == "import_md" {
        title = RocJson.get_string_or(doc, "title", "")
        ext_id = RocJson.get_string_or(doc, "external_id", "")
        md = RocJson.get_string_or(doc, "markdown", "")
        blocks = parse_md_blocks(md)
        add_page_idempotent(model, ext_id, if title == "" { "Imported" } else { title }, "public", blocks)
    } else {
        model
    }
}

stdio_update : Model, Str -> Model
stdio_update = |model, raw_line| {
    base = {
        ..model,
        events: model.events + 1,
        last_payload: raw_line,
    }
    apply_line_cmd(base, raw_line)
}

stdio_view : Model -> Str
stdio_view = |model| Line.format_line(model.stdio_reply)

apply_line_cmd : Model, Str -> Model
apply_line_cmd = |model, raw_line| {
    cmd = Line.parse_line(raw_line)
    arg0 = Line.arg(cmd, 0) ?? ""
    if cmd.command == "challenge" {
        if arg0 == "off" {
            chal_exit(model)
        } else {
            chal_start_cmd(model)
        }
    } else if model.ch_active and cmd.command == "quit" {
        chal_exit(model)
    } else if model.ch_active and cmd.command == "answer" {
        chal_answer(model, chal_parse_choice(arg0))
    } else if model.ch_active and (cmd.command == "1" or cmd.command == "2" or cmd.command == "3" or cmd.command == "4") {
        chal_answer(model, chal_parse_choice(cmd.command))
    } else if cmd.command == "answer" or cmd.command == "hint" or cmd.command == "next" {
        if !model.ch_active {
            chal_no_challenge(model)
        } else if cmd.command == "hint" {
            chal_hint(model)
        } else {
            chal_next(model)
        }
    } else match cmd.command {
        "" => model
        "quit" => { ..model, outcome: "quit", stdio_reply: "BYE" }
        "page" => {
            title = RocText.split_first_word(cmd.raw).rest
            if title == "" {
                { ..model, outcome: "bad_args", stdio_reply: "ERR: missing_title" }
            } else {
                next_id = "p${U64.to_str(List.len(model.pages) + 1)}"
                p = { id: next_id, external_id: "", title: title, policy: "public", blocks: [] }
                {
                    ..model,
                    pages: List.append(model.pages, p),
                    active_page: next_id,
                    outcome: "created",
                    stdio_reply: "PAGE_CREATED id=${next_id} title=${title}",
                }
            }
        }
        "open" => {
            id = first_word_of(RocText.split_first_word(cmd.raw).rest)
            if id == "" {
                { ..model, outcome: "bad_args", stdio_reply: "ERR: usage open <page_id>" }
            } else {
                opened = open_page(model, id)
                if opened.outcome == "page-opened" {
                    { ..opened, stdio_reply: "PAGE_OPENED id=${id}" }
                } else {
                    { ..opened, stdio_reply: "ERR: page_not_found" }
                }
            }
        }
        "block" => {
            rest = RocText.split_first_word(cmd.raw).rest
            sp1 = RocText.split_first_word(rest)
            sp2 = RocText.split_first_word(sp1.rest)
            if sp1.first == "" or sp2.first == "" {
                { ..model, outcome: "bad_args", stdio_reply: "ERR: usage block <page_id> <kind> <text>" }
            } else {
                m1 = add_block(model, sp1.first, { kind: normalize_block_kind(sp2.first), text: sp2.rest })
                if m1.outcome == "block-added" {
                    { ..m1, stdio_reply: "BLOCK_ADDED page=${sp1.first}" }
                } else {
                    { ..m1, stdio_reply: "ERR: page_not_found" }
                }
            }
        }
        "row" => {
            rest = RocText.split_first_word(cmd.raw).rest
            sp1 = RocText.split_first_word(rest)
            sp2 = RocText.split_first_word(sp1.rest)
            pts = match U64.from_str(first_word_of(sp2.rest)) {
                Ok(n) => n
                Err(_) => 0
            }
            if sp1.first == "" {
                { ..model, outcome: "bad_args", stdio_reply: "ERR: usage row <title> <status> <points>" }
            } else {
                st = if sp2.first == "" { "open" } else { sp2.first }
                m1 = add_row(model, sp1.first, st, pts)
                { ..m1, stdio_reply: "ROW_ADDED count=${U64.to_str(List.len(m1.rows))}" }
            }
        }
        "filter" => {
            st = first_word_of(RocText.split_first_word(cmd.raw).rest)
            m1 = { ..model, filter_status: st, outcome: "filtered" }
            matched = filtered_rows(m1.rows, st)
            total = rollup_points(matched)
            { ..m1, stdio_reply: "FILTER status=${st} matched=${U64.to_str(List.len(matched))} rollup=${U64.to_str(total)}" }
        }
        "import" => {
            rest = RocText.split_first_word(cmd.raw).rest
            sp = RocText.split_first_word(rest)
            if sp.first == "" {
                { ..model, outcome: "bad_args", stdio_reply: "ERR: usage import <external_id> <markdown>" }
            } else {
                blocks = parse_md_blocks(sp.rest)
                m1 = add_page_idempotent(model, sp.first, sp.first, "public", blocks)
                { ..m1, stdio_reply: "IMPORTED id=${sp.first} pages=${U64.to_str(List.len(m1.pages))}" }
            }
        }
        "list" => {
            { ..model, outcome: "listed", stdio_reply: "PAGES count=${U64.to_str(List.len(model.pages))}" }
        }
        "graph" => {
            sub = RocText.split_first_word(cmd.raw).rest
            if sub == "export" {
                exported = workspace_graph_records(model.pages)
                { ..model, outcome: "graph_exported", stdio_reply: if exported == "" { "GRAPH_EXPORT empty" } else { exported } }
            } else if sub == "" {
                refs = workspace_all_refs(model.pages)
                { ..model, outcome: "graph", stdio_reply: "GRAPH pages=${U64.to_str(List.len(model.pages))} refs=${U64.to_str(List.len(refs))}" }
            } else {
                { ..model, outcome: "bad_args", stdio_reply: "ERR: usage: graph [export]" }
            }
        }
        "links" => {
            refs = workspace_all_refs(model.pages)
            { ..model, outcome: "links", stdio_reply: "LINKS count=${U64.to_str(List.len(refs))} refs=${Str.join_with(refs, ",")}" }
        }
        "explore" => {
            arg = RocText.split_first_word(cmd.raw).rest
            { ..model, outcome: "explored", stdio_reply: explore_workspace_graph(model.pages, arg) }
        }
        "hints" => {
            arg = RocText.split_first_word(cmd.raw).rest
            { ..model, outcome: "hints", stdio_reply: workspace_auto_hints(model.pages, arg) }
        }
        "date" => {
            arg = Primitives.trim_ascii(RocText.split_first_word(cmd.raw).rest)
            if arg == "" {
                { ..model, outcome: "date", stdio_reply: "DATE ${model.current_date}" }
            } else {
                { ..model, current_date: arg, outcome: "date", stdio_reply: "OK date ${arg}" }
            }
        }
        "transclude" => {
            arg = Primitives.trim_ascii(RocText.split_first_word(cmd.raw).rest)
            body = if Str.contains(arg, "@ref(") or Str.contains(arg, "[[") {
                arg
            } else {
                uri = WorkspacePagesApi.page_uri(if arg == "" { if model.active_page == "" { "home" } else { model.active_page } } else { arg })
                "@ref(target=\"${uri}\")"
            }
            refs = resolve_workspace_refs(model, body)
            snap = Transclude.instantiate(body, model.current_date, "v1", refs)
            { ..model, outcome: "transclude", stdio_reply: "TRANSCLUDE sha=${snap.manifest.instantiation_sha} date=${model.current_date} refs=${U64.to_str(List.len(refs))} body=${snap.rendered_body}" }
        }
        "pin" => {
            arg = Primitives.trim_ascii(RocText.split_first_word(cmd.raw).rest)
            source = if Str.contains(arg, "@ref(") or Str.contains(arg, "[[") {
                arg
            } else {
                pid = if arg == "" { "p1" } else { arg }
                "@ref(target=\"${WorkspacePagesApi.page_uri(pid)}\")"
            }
            refs = resolve_workspace_refs(model, source)
            snap = Transclude.pin_snapshot(Transclude.instantiate(source, model.current_date, "v1", refs))
            { ..model, outcome: "pinned", stdio_reply: "PINNED sha=${snap.manifest.instantiation_sha} date=${model.current_date} source=${snap.source_body}" }
        }
        "reset" => {
            fresh = init(if model.local_only { 18446744073709551615 } else { 0 })
            { ..fresh, local_only: model.local_only, outcome: "reset", stdio_reply: "OK reset" }
        }
        "help" => {
            ..model,
            outcome: "help",
            stdio_reply: if model.ch_active { chal_hud_text(model) } else { "COMMANDS: page <title> | open <page_id> | block <id> <kind> <text> | row <title> <status> <pts> | filter <status> | import <ext_id> <md> | list | challenge | quit" },
        }
        _ => { ..model, outcome: "unknown", stdio_reply: "ERR: unknown_command" }
    }
}

# --- Challenge mode --------------------------------------------------------
# 6 escalating rounds about this app's own behaviour. Correct: base points
# (100/150/200/250/300/400, +50 per extra level) + 25 per current streak.
# Wrong: -1 of 3 lives and advance. Hint: -25 once per round. Win at >=4/6.
# `next` after game over banks the score into a harder run (level+1: more
# points, answer positions rotated). Idle state adds nothing to records or
# snapshots, so both stay byte-identical to the pre-challenge format.

chal_questions : List(ChalQuestion)
chal_questions = [
    {
        prompt: "Which block kinds does this workspace preserve as typed blocks?",
        options: ["heading, todo, bullet and code", "heading, todo, bullet and text", "heading, quote, table and text", "todo, bullet, text and image"],
        answer: 2,
        hint: "Any other block_kind is normalized to plain text.",
        points: 100,
    },
    {
        prompt: "A JSON CreatePage command with an empty title creates a page titled what?",
        options: ["Untitled", "Imported", "p1", "It is rejected with ERR: missing_title"],
        answer: 1,
        hint: "Imported is the fallback for markdown import, not CreatePage.",
        points: 150,
    },
    {
        prompt: "Rows Alpha (open, 3), Beta (open, 5) and Done (done, 8) are filtered to status open. What is the rollup?",
        options: ["3", "16", "5", "8"],
        answer: 4,
        hint: "Only the two open rows count toward the filtered rollup.",
        points: 200,
    },
    {
        prompt: "The same ImportMarkdown external_id is imported twice. What happens?",
        options: ["Two pages are created", "The first page is replaced", "The second import is an idempotent-skip and one page remains", "The second import errors"],
        answer: 3,
        hint: "Import deduplicates by external_id.",
        points: 250,
    },
    {
        prompt: "After open p1, an AddBlock JSON command with no page_id writes its block where?",
        options: ["To a newly created page", "To the active page p1", "Nowhere, it is page-not-found", "To every page"],
        answer: 2,
        hint: "A missing JSON page_id falls back to the selected page.",
        points: 300,
    },
    {
        prompt: "Markdown import of a heading line followed by a dash item line creates which blocks?",
        options: ["text then todo", "heading then todo", "heading then text", "heading then bullet"],
        answer: 4,
        hint: "A dash alone is a bullet; a dash with a checkbox is a todo.",
        points: 400,
    },
]

chal_parse_choice : Str -> U64
chal_parse_choice = |s| match s {
    "1" => 1
    "2" => 2
    "3" => 3
    "4" => 4
    _ => 0
}

chal_level_question = |model| {
    if model.ch_level % 2 == 0 and model.ch_round == 1 {
        {
            prompt: "In an empty workspace you run: page Architecture Spec. What reply and page id do you get?",
            options: ["PAGE_CREATED id=p0 title=Architecture Spec", "PAGE_CREATED id=p1 title=Architecture Spec", "PAGE_CREATED id=page-1 title=Architecture Spec", "ERR: missing_title"],
            answer: 2,
            hint: "Page ids are p followed by the current page count plus one, and the new page becomes active.",
            points: 100,
        }
    } else if model.ch_level % 2 == 0 and model.ch_round == 2 {
        {
            prompt: "Page p1 exists and you run: block p1 widget hello. Widget is not a known block kind, so what kind is stored?",
            options: ["heading", "bullet", "text", "None: the block is rejected as unknown"],
            answer: 3,
            hint: "Only heading, todo, and bullet pass through normalization unchanged; everything else falls back.",
            points: 150,
        }
    } else { chal_question_at(model.ch_round) }
}

chal_question_at : U64 -> ChalQuestion
chal_question_at = |round| {
    fallback = { prompt: "", options: ["", "", "", ""], answer: 1, hint: "", points: 0 }
    if round >= 1 and round <= 6 { List.get(chal_questions, round - 1) ?? fallback } else { fallback }
}

chal_shift_of : U64 -> U64
chal_shift_of = |level| {
    raw = if level == 0 { 0 } else { level - 1 }
    if raw >= 12 { 0 } else if raw >= 8 { raw - 8 } else if raw >= 4 { raw - 4 } else { raw }
}

chal_correct_pos : ChalQuestion, U64 -> U64
chal_correct_pos = |q, shift| if q.answer > shift { q.answer - shift } else { q.answer + 4 - shift }

chal_option_at : ChalQuestion, U64, U64 -> Str
chal_option_at = |q, pos, shift| {
    idx = if pos + shift > 4 { pos + shift - 4 } else { pos + shift }
    List.get(q.options, idx - 1) ?? ""
}

chal_grade_of : U64, I64 -> Str
chal_grade_of = |correct, score|
    if correct >= 6 { "S" } else if correct == 5 { "A" } else if score >= 600 { "B" } else { "C" }

chal_button_row : Str
chal_button_row = "[Answer 1] [Answer 2] [Answer 3] [Answer 4] [Hint] [Next] [Help]"

chal_hud_text : Model -> Str
chal_hud_text = |model| {
    shown_round = if model.ch_round > 6 { 6 } else { model.ch_round }
    head = "CHALLENGE Lv${U64.to_str(model.ch_level)} Round ${U64.to_str(shown_round)}/6 Score ${I64.to_str(model.ch_score)} Banked ${I64.to_str(model.ch_banked)} Lives ${U64.to_str(model.ch_lives)} Streak ${U64.to_str(model.ch_streak)} Correct ${U64.to_str(model.ch_correct)}/6"
    danger = if model.ch_lives == 1 and !model.ch_over { " DANGER: last life!" } else { "" }
    msg = if model.ch_msg == "" { "" } else { "${model.ch_msg} " }
    if model.ch_over {
        banner = if model.ch_won {
            grade = chal_grade_of(model.ch_correct, model.ch_score)
            "*** CHALLENGE WON *** Grade: ${grade} Correct ${U64.to_str(model.ch_correct)}/6 Score ${I64.to_str(model.ch_score)} Lives left ${U64.to_str(model.ch_lives)}. Type next to bank your score into a harder run, or challenge off to exit."
        } else {
            "*** CHALLENGE LOST *** Correct ${U64.to_str(model.ch_correct)}/6 (need 4) Score ${I64.to_str(model.ch_score)}. Type next to bank your score into a harder run, or challenge off to exit."
        }
        "${msg}${head} ${banner} ${chal_button_row}"
    } else {
        q = chal_level_question(model)
        shift = chal_shift_of(model.ch_level)
        o1 = chal_option_at(q, 1, shift)
        o2 = chal_option_at(q, 2, shift)
        o3 = chal_option_at(q, 3, shift)
        o4 = chal_option_at(q, 4, shift)
        "${msg}${head}${danger} Q${U64.to_str(model.ch_round)}: ${q.prompt} 1) ${o1} 2) ${o2} 3) ${o3} 4) ${o4} ${chal_button_row}"
    }
}

chal_no_challenge : Model -> Model
chal_no_challenge = |model| { ..model, outcome: "challenge-idle", stdio_reply: "ERR: no_challenge (type challenge to start) [Challenge]" }

chal_start_cmd : Model -> Model
chal_start_cmd = |model| {
    if model.ch_active and !model.ch_over {
        { ..model, stdio_reply: chal_hud_text(model) }
    } else if model.ch_over {
        chal_start(model, 1, model.ch_banked + model.ch_score)
    } else {
        chal_start(model, 1, 0)
    }
}

chal_start : Model, U64, I64 -> Model
chal_start = |model, level, banked| {
    m1 = {
        ..model,
        ch_active: Bool.True,
        ch_over: Bool.False,
        ch_won: Bool.False,
        ch_round: 1,
        ch_level: level,
        ch_score: 0,
        ch_banked: banked,
        ch_lives: 3,
        ch_streak: 0,
        ch_correct: 0,
        ch_hint_used: Bool.False,
        ch_msg: if level > 1 { "Harder run! Answers rotated, +50 pts per question." } else { "Challenge started! Win with at least 4/6." },
        outcome: "challenge-started",
    }
    { ..m1, stdio_reply: chal_hud_text(m1) }
}

chal_exit : Model -> Model
chal_exit = |model| {
    ..model,
    ch_active: Bool.False,
    ch_over: Bool.False,
    ch_won: Bool.False,
    ch_round: 0,
    ch_level: 1,
    ch_score: 0,
    ch_banked: 0,
    ch_lives: 3,
    ch_streak: 0,
    ch_correct: 0,
    ch_hint_used: Bool.False,
    ch_msg: "",
    outcome: "challenge-off",
    stdio_reply: "CHALLENGE_OFF [Challenge]",
}

chal_answer : Model, U64 -> Model
chal_answer = |model, n| {
    if model.ch_over {
        { ..model, stdio_reply: chal_hud_text(model) }
    } else if n < 1 or n > 4 {
        { ..model, outcome: "challenge-bad-answer", stdio_reply: "ERR: answer 1-4 ${chal_button_row}" }
    } else {
        q = chal_level_question(model)
        shift = chal_shift_of(model.ch_level)
        right = chal_correct_pos(q, shift)
        if n == right {
            gained = (q.points + (model.ch_level - 1) * 50 + model.ch_streak * 25).to_i64_wrap()
            chal_advance({
                ..model,
                ch_score: model.ch_score + gained,
                ch_streak: model.ch_streak + 1,
                ch_correct: model.ch_correct + 1,
                ch_msg: "Correct! +${I64.to_str(gained)}.",
                outcome: "challenge-correct",
            })
        } else {
            chal_advance({
                ..model,
                ch_lives: if model.ch_lives == 0 { 0 } else { model.ch_lives - 1 },
                ch_streak: 0,
                ch_msg: "Wrong. Correct answer was ${U64.to_str(right)}. -1 life.",
                outcome: "challenge-wrong",
            })
        }
    }
}

chal_advance : Model -> Model
chal_advance = |model| {
    next_round = model.ch_round + 1
    dead = model.ch_lives == 0
    done = dead or next_round > 6
    won = !dead and model.ch_correct >= 4
    m1 = {
        ..model,
        ch_round: next_round,
        ch_hint_used: Bool.False,
        ch_over: done,
        ch_won: if done { won } else { Bool.False },
        outcome: if done and won { "challenge-won" } else if done { "challenge-lost" } else { model.outcome },
    }
    { ..m1, stdio_reply: chal_hud_text(m1) }
}

chal_hint : Model -> Model
chal_hint = |model| {
    if model.ch_over {
        { ..model, stdio_reply: chal_hud_text(model) }
    } else if model.ch_hint_used {
        m1 = { ..model, ch_msg: "Hint already used this round (no charge).", outcome: "challenge-hint" }
        { ..m1, stdio_reply: chal_hud_text(m1) }
    } else {
        q = chal_level_question(model)
        m1 = {
            ..model,
            ch_score: model.ch_score - 25,
            ch_hint_used: Bool.True,
            ch_msg: "Hint (-25): ${q.hint}",
            outcome: "challenge-hint",
        }
        { ..m1, stdio_reply: chal_hud_text(m1) }
    }
}

chal_next : Model -> Model
chal_next = |model| {
    if model.ch_over {
        banked = model.ch_banked + model.ch_score
        m1 = chal_start(model, model.ch_level + 1, banked)
        m2 = { ..m1, ch_msg: "Banked ${I64.to_str(model.ch_score)} (total ${I64.to_str(banked)}). Harder run Lv${U64.to_str(model.ch_level + 1)}!", outcome: "challenge-next" }
        { ..m2, stdio_reply: chal_hud_text(m2) }
    } else {
        m1 = { ..model, ch_msg: "Answer the current question first.", outcome: "challenge-next" }
        { ..m1, stdio_reply: chal_hud_text(m1) }
    }
}

chal_suffix : Model -> Str
chal_suffix = |model| {
    if !model.ch_active {
        ""
    } else {
        over = if model.ch_over { "true" } else { "false" }
        won = if model.ch_won { "true" } else { "false" }
        hint_used = if model.ch_hint_used { "true" } else { "false" }
        score_j = Line.json_quote(I64.to_str(model.ch_score))
        banked_j = Line.json_quote(I64.to_str(model.ch_banked))
        msg_j = Line.json_quote(model.ch_msg)
        ",\"ch_active\":true,\"ch_over\":${over},\"ch_won\":${won},\"ch_round\":${U64.to_str(model.ch_round)},\"ch_level\":${U64.to_str(model.ch_level)},\"ch_score\":${score_j},\"ch_banked\":${banked_j},\"ch_lives\":${U64.to_str(model.ch_lives)},\"ch_streak\":${U64.to_str(model.ch_streak)},\"ch_correct\":${U64.to_str(model.ch_correct)},\"ch_hint_used\":${hint_used},\"ch_msg\":${msg_j}"
    }
}

chal_digit_i64 : U8 -> I64
chal_digit_i64 = |b| match b {
    48 => 0
    49 => 1
    50 => 2
    51 => 3
    52 => 4
    53 => 5
    54 => 6
    55 => 7
    56 => 8
    _ => 9
}

chal_parse_i64_digits : List(U8) -> I64
chal_parse_i64_digits = |bytes|
    List.fold(bytes, 0, |acc, b| if b >= 48 and b <= 57 and acc <= 999999999 { acc * 10 + chal_digit_i64(b) } else { acc })

chal_parse_i64 : Str -> I64
chal_parse_i64 = |text| {
    if Str.starts_with(text, "-") {
        0 - chal_parse_i64_digits(List.drop_first(Str.to_utf8(text), 1))
    } else {
        chal_parse_i64_digits(Str.to_utf8(text))
    }
}

# --- Domain operations -----------------------------------------------------

add_page_idempotent : Model, Str, Str, Str, List(Block) -> Model
add_page_idempotent = |model, ext_id, title, policy, blocks| {
    if ext_id != "" and List.any(model.pages, |p| p.external_id == ext_id) {
        { ..model, outcome: "idempotent-skip" }
    } else {
        next_id = "p${U64.to_str(List.len(model.pages) + 1)}"
        entry = { id: next_id, external_id: ext_id, title: title, policy: policy, blocks: blocks }
        { ..model, pages: List.append(model.pages, entry), active_page: next_id, outcome: "created" }
    }
}

open_page : Model, Str -> Model
open_page = |model, id|
    if id != "" and List.any(model.pages, |p| p.id == id) {
        { ..model, active_page: id, outcome: "page-opened" }
    } else {
        { ..model, outcome: "page-not-found" }
    }

add_block : Model, Str, Block -> Model
add_block = |model, page_id, blk| {
    if List.any(model.pages, |p| p.id == page_id) {
        pages = List.map(model.pages, |p| {
            if p.id == page_id {
                { ..p, blocks: List.append(p.blocks, blk) }
            } else {
                p
            }
        })
        { ..model, pages: pages, outcome: "block-added" }
    } else {
        { ..model, outcome: "page-not-found" }
    }
}

add_row : Model, Str, Str, U64 -> Model
add_row = |model, title, status, points| {
    rid = "r${U64.to_str(List.len(model.rows) + 1)}"
    { ..model, rows: List.append(model.rows, { id: rid, title: title, status: status, points: points }), outcome: "row-added" }
}

filtered_rows : List(DbRow), Str -> List(DbRow)
filtered_rows = |rows, status|
    if status == "" {
        rows
    } else {
        List.keep_if(rows, |r| r.status == status)
    }

rollup_points : List(DbRow) -> U64
rollup_points = |rows| List.fold(rows, 0, |acc, r| acc + r.points)

normalize_block_kind : Str -> Str
normalize_block_kind = |k| match k {
    "heading" => "heading"
    "todo" => "todo"
    "bullet" => "bullet"
    _ => "text"
}

## Parse newline-separated markdown lines into typed blocks without Str.split_on.
parse_md_blocks : Str -> List(Block)
parse_md_blocks = |md| {
    lines = Line.split_newlines_bytes(Str.to_utf8(md))
    List.fold(lines, [], |acc, lbytes| {
        s = RocText.text_of(lbytes)
        if s == "" {
            acc
        } else if Str.starts_with(s, "# ") {
            List.append(acc, { kind: "heading", text: RocText.split_first_word(s).rest })
        } else if Str.starts_with(s, "- [ ] ") or Str.starts_with(s, "[ ] ") {
            List.append(acc, { kind: "todo", text: s })
        } else if Str.starts_with(s, "- ") {
            List.append(acc, { kind: "bullet", text: RocText.split_first_word(s).rest })
        } else {
            List.append(acc, { kind: "text", text: s })
        }
    })
}

# --- Composable id-layout & Semantic UI view -------------------------------

workspace_layout_tree = Layout.preset_side_panel

view : Model -> Str
view = |model| layout(model, 1280, 800)

layout : Model, U64, U64 -> Str
layout = |model, width, _height| {
    w_u32 = clamp_u32(width, 80)
    bp = Layout.breakpoint_px(w_u32)
    bp_str = match bp {
        SM => "sm"
        MD => "md"
        LG => "lg"
        XL => "xl"
    }
    slots = Layout.collect_slots(workspace_layout_tree)

    page_items = if List.is_empty(model.pages) {
        [Ui.item_text("(no pages)")]
    } else {
        List.map(model.pages, |p| {
            mark = if p.id == model.active_page { "* " } else { "  " }
            Ui.item_text("${mark}${p.id}: ${p.title}")
        })
    }
    sidebar_node = Ui.sidebar("Workspace", [
        Ui.heading(2, "Pages (${U64.to_str(List.len(model.pages))})"),
        Ui.list("unordered", page_items),
    ])

    active_blocks = match List.find_first(model.pages, |p| p.id == model.active_page) {
        Ok(p) => List.map(p.blocks, |b| Ui.text("[${b.kind}] ${b.text}"))
        Err(_) => [Ui.text("Create a page or add rows to the workspace database.")]
    }

    matched = filtered_rows(model.rows, model.filter_status)
    rollup = rollup_points(matched)
    header_row = Ui.row([Ui.header_cell("ID"), Ui.header_cell("Title"), Ui.header_cell("Status"), Ui.header_cell("Points")])
    data_rows = List.map(matched, |r| Ui.row([
        Ui.data_cell(r.id),
        Ui.data_cell(r.title),
        Ui.data_cell(r.status),
        Ui.data_cell(U64.to_str(r.points)),
    ]))
    db_table = Ui.table_with_caps("Database (rollup=${U64.to_str(rollup)})", Ui.default_table_caps, List.concat([header_row], data_rows))

    canvas = Ui.panel("Workspace Page ${model.active_page}", List.concat(active_blocks, [db_table]))
    chal_section = if model.ch_active {
        Ui.section("Challenge", [Ui.text(chal_hud_text(model)), Ui.note(chal_button_row)])
    } else {
        Ui.section("Challenge", [Ui.note("[Challenge] Type challenge for a 6-round quiz about this workspace: answer <n> or 1-4, hint -25, 3 lives, win at 4/6.")])
    }
    chal_actions = if model.ch_active and !model.ch_over {
        [
            Ui.action("answer_1", "answer 1", "Answer 1"),
            Ui.action("answer_2", "answer 2", "Answer 2"),
            Ui.action("answer_3", "answer 3", "Answer 3"),
            Ui.action("answer_4", "answer 4", "Answer 4"),
            Ui.action("hint", "hint", "Hint"),
            Ui.action("next", "next", "Next"),
            Ui.action("help", "help", "Help"),
        ]
    } else if model.ch_active {
        [
            Ui.action("next", "next", "Next"),
            Ui.action("challenge", "challenge", "Challenge"),
            Ui.action("help", "help", "Help"),
        ]
    } else {
        [
            Ui.action("new_page", "page", "New Page"),
            Ui.action("add_row", "row", "Add Row"),
            Ui.action("challenge", "challenge", "Challenge"),
            Ui.action("help", "help", "Help"),
        ]
    }

    body = match bp {
        SM => Ui.section("Workspace Compact", [canvas, sidebar_node])
        _ => Ui.split("h", [25, 75], [sidebar_node, canvas])
    }
    status = Ui.status_bar_text(
        "workspace-pages",
        "pages=${U64.to_str(List.len(model.pages))} rows=${U64.to_str(List.len(matched))} rollup=${U64.to_str(rollup)} panes=${U64.to_str(List.len(slots))} bp=${bp_str}",
    )
    doc = Ui.doc(
        "Workspace Pages",
        Ui.document([Ui.page("Workspace Pages", [body, chal_section, status])]),
        chal_actions,
    )
    Ui.render_json(doc)
}

# --- Records, Wants, Snapshot / Restore ------------------------------------

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |model|
    if model.local_only {
        "{\"v\":1,\"subscribe\":[],\"requests\":[]}"
    } else {
        workspace_host_wants_json(model.last_payload)
    }

records : Model -> Str
records = |model| {
    matched = filtered_rows(model.rows, model.filter_status)
    rollup = rollup_points(matched)
    pages_j = Str.join_with(List.map(model.pages, encode_page), ",")
    rows_j = Str.join_with(List.map(matched, encode_row), ",")
    graph_j = Line.json_quote(workspace_graph_records(model.pages))
    suffix = chal_suffix(model)
    "{\"app_id\":\"workspace-pages\",\"events\":${U64.to_str(model.events)},\"last_participant\":${U64.to_str(model.last_participant)},\"last_payload\":${Line.json_quote(model.last_payload)},\"active_page\":${Line.json_quote(model.active_page)},\"filter_status\":${Line.json_quote(model.filter_status)},\"rollup_total\":${U64.to_str(rollup)},\"outcome\":${Line.json_quote(model.outcome)},\"pages\":[${pages_j}],\"rows\":[${rows_j}],\"graph_records\":${graph_j}${suffix}}"
}

encode_block : Block -> Str
encode_block = |b| "{\"kind\":${Line.json_quote(b.kind)},\"text\":${Line.json_quote(b.text)}}"

encode_page : Page -> Str
encode_page = |p| {
    blks = Str.join_with(List.map(p.blocks, encode_block), ",")
    "{\"id\":${Line.json_quote(p.id)},\"external_id\":${Line.json_quote(p.external_id)},\"title\":${Line.json_quote(p.title)},\"policy\":${Line.json_quote(p.policy)},\"blocks\":[${blks}]}"
}

encode_row : DbRow -> Str
encode_row = |r| {
    "{\"id\":${Line.json_quote(r.id)},\"title\":${Line.json_quote(r.title)},\"status\":${Line.json_quote(r.status)},\"points\":${U64.to_str(r.points)}}"
}

snapshot : Model -> Str
snapshot = |model| {
    mode_field = if model.local_only { ",\"local_only\":true" } else { "" }
    pages_j = Str.join_with(List.map(model.pages, encode_page), ",")
    rows_j = Str.join_with(List.map(model.rows, encode_row), ",")
    suffix = chal_suffix(model)
    date_field = if model.current_date != ws_date_for_seed(0) { ",\"current_date\":${Line.json_quote(model.current_date)}" } else { "" }
    "{\"v\":\"NOT1\"${mode_field}${date_field},\"events\":${U64.to_str(model.events)},\"lp\":${U64.to_str(model.last_participant)},\"pl\":${Line.json_quote(model.last_payload)},\"active\":${Line.json_quote(model.active_page)},\"filter\":${Line.json_quote(model.filter_status)},\"outcome\":${Line.json_quote(model.outcome)},\"pages\":[${pages_j}],\"rows\":[${rows_j}]${suffix}}"
}

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Err(_) => init(0)
    Ok(doc) =>
        if RocJson.get_string_or(doc, "v", "") != "NOT1" {
            init(0)
        } else {
            pages = List.map(RocJson.get_array_or(doc, "pages", []), |item| {
                id: RocJson.get_string_or(item, "id", ""),
                external_id: RocJson.get_string_or(item, "external_id", ""),
                title: RocJson.get_string_or(item, "title", ""),
                policy: RocJson.get_string_or(item, "policy", ""),
                blocks: List.map(RocJson.get_array_or(item, "blocks", []), |b| {
                    kind: RocJson.get_string_or(b, "kind", ""),
                    text: RocJson.get_string_or(b, "text", ""),
                }),
            })
            rows = List.map(RocJson.get_array_or(doc, "rows", []), |item| {
                id: RocJson.get_string_or(item, "id", ""),
                title: RocJson.get_string_or(item, "title", ""),
                status: RocJson.get_string_or(item, "status", ""),
                points: RocJson.get_number_u64_or(item, "points", 0),
            })
            restored_base = {
                pages: pages,
                active_page: RocJson.get_string_or(doc, "active", ""),
                rows: rows,
                filter_status: RocJson.get_string_or(doc, "filter", ""),
                local_only: RocJson.get_bool_or(doc, "local_only", Bool.False),
                events: RocJson.get_number_u64_or(doc, "events", 0),
                last_participant: RocJson.get_number_u64_or(doc, "lp", 0),
                last_payload: RocJson.get_string_or(doc, "pl", ""),
                outcome: RocJson.get_string_or(doc, "outcome", ""),
                stdio_reply: "READY workspace-pages",
                current_date: RocJson.get_string_or(doc, "current_date", ws_date_for_seed(0)),
                ch_active: RocJson.get_bool_or(doc, "ch_active", Bool.False),
                ch_over: RocJson.get_bool_or(doc, "ch_over", Bool.False),
                ch_won: RocJson.get_bool_or(doc, "ch_won", Bool.False),
                ch_round: RocJson.get_digits_u64_or(doc, "ch_round", 19, 0),
                ch_level: RocJson.get_digits_u64_or(doc, "ch_level", 19, 1),
                ch_score: chal_parse_i64(RocJson.get_string_or(doc, "ch_score", "")),
                ch_banked: chal_parse_i64(RocJson.get_string_or(doc, "ch_banked", "")),
                ch_lives: RocJson.get_digits_u64_or(doc, "ch_lives", 19, 3),
                ch_streak: RocJson.get_digits_u64_or(doc, "ch_streak", 19, 0),
                ch_correct: RocJson.get_digits_u64_or(doc, "ch_correct", 19, 0),
                ch_hint_used: RocJson.get_bool_or(doc, "ch_hint_used", Bool.False),
                ch_msg: RocJson.get_string_or(doc, "ch_msg", ""),
                refused_caps: [],
            }
            if restored_base.ch_active {
                { ..restored_base, stdio_reply: chal_hud_text(restored_base) }
            } else {
                restored_base
            }
        }
}

# --- Shared helpers --------------------------------------------------------

first_word_of : Str -> Str
first_word_of = |s| RocText.split_first_word(s).first

clamp_u32 : U64, U32 -> U32
clamp_u32 = |n, fallback|
    if n == 0 { fallback } else if n > 65535 { 65535.U32 } else { n.to_u32_wrap() }

# --- Expect tests ----------------------------------------------------------

expect {
    m0 = stdio_init(0)
    m1 = stdio_update(m0, "page Architecture Spec")
    m2 = stdio_update(m1, "list")
    stdio_view(m1) == "PAGE_CREATED id=p1 title=Architecture Spec" and stdio_view(m2) == "PAGES count=1"
}

expect {
    m0 = update(init(0), 1, "{\"kind\":\"AddRow\",\"title\":\"Alpha\",\"status\":\"open\",\"points\":3}")
    m1 = update(m0, 1, "{\"kind\":\"AddRow\",\"title\":\"Beta\",\"status\":\"open\",\"points\":5}")
    m2 = update(m1, 1, "{\"kind\":\"AddRow\",\"title\":\"Done\",\"status\":\"done\",\"points\":8}")
    m3 = update(m2, 1, "{\"kind\":\"Filter\",\"status\":\"open\"}")
    rollup_points(filtered_rows(m3.rows, m3.filter_status)) == 8
}

expect {
    cmd = "{\"kind\":\"ImportMarkdown\",\"external_id\":\"ext-1\",\"title\":\"Home\",\"markdown\":\"# Welcome\\n- item\"}"
    m1 = update(init(0), 1, cmd)
    m2 = update(m1, 1, cmd)
    List.len(m1.pages) == 1 and List.len(m2.pages) == 1 and m2.outcome == "idempotent-skip"
}

expect {
    m1 = update(init(0), 1, "page Spec")
    restored = restore(snapshot(m1))
    List.len(restored.pages) == 1 and restore("broken").events == 0
}

expect {
    empty = init(0)
    no_active = update(empty, 1, "{\"kind\":\"AddBlock\",\"text\":\"no page yet\"}")
    page = stdio_update(empty, "page Inbox")
    bad_line = stdio_update(page, "block nowhere todo missing from line")
    bad_json = update(page, 1, "{\"kind\":\"AddBlock\",\"page_id\":\"nowhere\",\"text\":\"missing from JSON\"}")
    active = update(page, 1, "{\"kind\":\"AddBlock\",\"text\":\"saved in Inbox\"}")
    valid_line = stdio_update(active, "block p1 todo saved in Inbox too")
    no_active.outcome == "page-not-found" and no_active.pages == empty.pages
    and bad_line.outcome == "page-not-found" and bad_line.pages == page.pages
    and bad_line.stdio_reply == "ERR: page_not_found"
    and bad_json.outcome == "page-not-found" and bad_json.pages == page.pages
    and active.outcome == "block-added" and List.len(active.pages) == 1
    and valid_line.stdio_reply == "BLOCK_ADDED page=p1"
    and List.map(valid_line.pages, |p| List.map(p.blocks, |b| b.text)) == [["saved in Inbox", "saved in Inbox too"]]
}

expect {
    first = stdio_update(init(0), "page Inbox")
    filled_first = stdio_update(first, "block p1 text first-page-content")
    second = stdio_update(filled_first, "page Archive")
    filled_second = stdio_update(second, "block p2 text second-page-content")
    invalid = stdio_update(filled_second, "open p99")
    reopened = stdio_update(invalid, "open p1")
    appended = update(reopened, 1, "{\"kind\":\"AddBlock\",\"text\":\"after-reopen-content\"}")
    back = update(appended, 1, "{\"kind\":\"OpenPage\",\"page_id\":\"p2\"}")
    invalid.active_page == "p2" and invalid.stdio_reply == "ERR: page_not_found"
    and reopened.active_page == "p1" and reopened.pages == filled_second.pages
    and reopened.stdio_reply == "PAGE_OPENED id=p1"
    and Str.contains(view(appended), "first-page-content")
    and Str.contains(view(appended), "after-reopen-content")
    and !Str.contains(view(appended), "second-page-content")
    and back.active_page == "p2" and back.pages == appended.pages
    and Str.contains(view(back), "second-page-content")
    and !Str.contains(view(back), "after-reopen-content")
    and restore(snapshot(appended)).active_page == "p1"
}

expect {
    # Challenge WIN: hint (-25 once/round) + all 6 correct = grade S;
    # next banks into a harder rotated run.
    m0 = stdio_update(stdio_init(0), "challenge")
    m1 = stdio_update(m0, "answer 2")
    m2 = stdio_update(m1, "hint")
    m2b = stdio_update(m2, "hint")
    m3 = stdio_update(m2b, "1")
    m4 = stdio_update(m3, "answer 4")
    m5 = stdio_update(m4, "3")
    m6 = stdio_update(m5, "answer 2")
    m7 = stdio_update(m6, "4")
    m8 = stdio_update(m7, "next")
    m9 = stdio_update(m8, "answer 1")
    Str.contains(stdio_view(m0), "[Answer 1] [Answer 2] [Answer 3] [Answer 4] [Hint] [Next] [Help]")
    and Str.contains(view(m0), "[Answer 1] [Answer 2] [Answer 3] [Answer 4] [Hint] [Next] [Help]")
    and Str.contains(stdio_view(m0), "CHALLENGE Lv1 Round 1/6")
    and m1.ch_score == 100 and m2.ch_score == 75 and m2b.ch_score == 75
    and m7.ch_over and m7.ch_won and m7.ch_correct == 6 and m7.ch_score == 1750
    and Str.contains(stdio_view(m7), "CHALLENGE WON")
    and Str.contains(stdio_view(m7), "Grade: S")
    and m8.ch_level == 2 and m8.ch_banked == 1750 and m8.ch_round == 1 and m8.ch_lives == 3
    and m9.ch_correct == 1 and m9.ch_score == 150
}

expect {
    # Win at exactly 4/6 (grade B), and lose by running out of lives.
    w1 = stdio_update(stdio_init(0), "challenge")
    w2 = stdio_update(w1, "2")
    w3 = stdio_update(w2, "1")
    w4 = stdio_update(w3, "4")
    w5 = stdio_update(w4, "3")
    w6 = stdio_update(w5, "1")
    w7 = stdio_update(w6, "1")
    l1 = stdio_update(stdio_init(0), "challenge")
    l2 = stdio_update(l1, "answer 1")
    l3 = stdio_update(l2, "answer 2")
    l4 = stdio_update(l3, "answer 1")
    l5 = stdio_update(l4, "next")
    l6 = stdio_update(l5, "challenge off")
    l7 = stdio_update(stdio_update(stdio_init(0), "challenge"), "quit")
    w7.ch_won and w7.ch_correct == 4 and w7.ch_score == 850 and w7.ch_lives == 1
    and Str.contains(stdio_view(w7), "Grade: B")
    and l2.ch_lives == 2 and l3.ch_lives == 1
    and Str.contains(stdio_view(l3), "DANGER: last life!")
    and Str.contains(view(l3), "DANGER: last life!")
    and l4.ch_over and !l4.ch_won and l4.ch_lives == 0
    and Str.contains(stdio_view(l4), "CHALLENGE LOST")
    and l5.ch_level == 2 and l5.ch_round == 1 and l5.ch_lives == 3
    and !l6.ch_active and !l7.ch_active
    and stdio_view(stdio_update(stdio_init(0), "quit")) == "BYE"
    and stdio_view(stdio_update(stdio_init(0), "1")) == "ERR: unknown_command"
    and Str.contains(stdio_view(stdio_update(stdio_init(0), "answer 1")), "no_challenge")
    and Str.contains(stdio_view(stdio_update(stdio_init(0), "help")), "challenge")
}

expect {
    # Snapshot round-trip mid-challenge; idle + legacy formats byte-identical.
    legacy = "{\"v\":\"NOT1\",\"events\":0,\"lp\":0,\"pl\":\"\",\"active\":\"\",\"filter\":\"\",\"outcome\":\"init\",\"pages\":[],\"rows\":[]}"
    restored_legacy = restore(legacy)
    idle = stdio_update(stdio_init(0), "page Inbox")
    c1 = stdio_update(idle, "challenge")
    c2 = stdio_update(c1, "answer 2")
    c3 = stdio_update(c2, "hint")
    restored = restore(snapshot(c3))
    j1 = update(init(0), 1, "{\"kind\":\"challenge\"}")
    j2 = update(j1, 1, "{\"kind\":\"answer\",\"n\":2}")
    snapshot(restored_legacy) == legacy
    and !restored_legacy.ch_active
    and !(Str.contains(snapshot(idle), "ch_active"))
    and !(Str.contains(records(idle), "ch_active"))
    and Str.contains(view(idle), "[Challenge]")
    and restored.ch_active and restored.ch_round == 2 and restored.ch_score == 75
    and restored.ch_lives == 3 and restored.ch_correct == 1 and restored.ch_hint_used
    and List.len(restored.pages) == 1
    and Str.contains(view(restored), "[Answer 1] [Answer 2] [Answer 3] [Answer 4] [Hint] [Next] [Help]")
    and snapshot(restored) == snapshot(c3)
    and records(restored) == records(c3)
    and j2.ch_active and j2.ch_round == 2 and j2.ch_score == 100
}

expect {
    level = { ..init(1), ch_level: 2, ch_round: 1 }
    chal_level_question(level).answer == 2 and chal_level_question({ ..level, ch_round: 2 }).answer == 3
}

expect {
    started = update(init(1), 1, "challenge")
    answered = update(started, 1, "2")
    answered.ch_correct == 1
}

# The reserved launch uses the normal seed-zero rules without live inputs.
expect {
    live_start = init(0)
    local_start = init(18446744073709551615)
    join_event = "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":7,\"name\":\"Ann\"}}"
    played = update(local_start, 1, "page Spec")
    saved = snapshot(played)
    loaded = restore(saved)
    local_start == { ..live_start, local_only: Bool.True }
    and wants(live_start) == workspace_host_wants_json(live_start.last_payload)
    and wants(restore(snapshot(live_start))) == wants(live_start)
    and !(Str.contains(snapshot(live_start), "local_only"))
    and wants(local_start) == "{\"v\":1,\"subscribe\":[],\"requests\":[]}"
    and update(local_start, 0, join_event) == local_start
    and wants(played) == wants(local_start)
    and wants(loaded) == wants(local_start)
    and snapshot(loaded) == saved
    and records(loaded) == records(played)
    and List.len(loaded.pages) == 1
}

# Behavioral oracle: adding typed blocks attaches to the target page and unknown page IDs fail honestly.
expect {
    p0 = stdio_update(stdio_init(0), "page Design Doc")
    p1 = stdio_update(p0, "block p1 heading Overview")
    p2 = stdio_update(p1, "block p1 todo Ship feature")
    p3 = stdio_update(p2, "block p999 heading Ghost")
    List.len(p2.pages) == 1
        and Str.contains(records(p2), "Overview")
        and Str.contains(records(p2), "Ship feature")
        and Str.starts_with(p3.stdio_reply, "ERR:")
}

# Behavioral oracle: database rows update rollup_total and filter_status accurately.
expect {
    r0 = update(init(0), 1, "{\"kind\":\"AddRow\",\"title\":\"Alpha\",\"status\":\"open\",\"points\":10}")
    r1 = update(r0, 1, "{\"kind\":\"AddRow\",\"title\":\"Beta\",\"status\":\"done\",\"points\":25}")
    r2 = update(r1, 1, "{\"kind\":\"Filter\",\"status\":\"open\"}")
    List.len(r1.rows) == 2
        and Str.contains(records(r2), "\"filter_status\":\"open\"")
        and Str.contains(records(r2), "\"rollup_total\":10")
        and Str.contains(view(r2), "Alpha")
}

# Behavioral oracle: idempotent markdown import with the same external_id does not duplicate pages.
expect {
    imp = "{\"kind\":\"ImportMarkdown\",\"external_id\":\"ext-1\",\"title\":\"Imported\",\"markdown\":\"# Hello\\n- item\"}"
    m1 = update(init(0), 1, imp)
    m2 = update(m1, 1, imp)
    List.len(m1.pages) == 1
        and List.len(m2.pages) == 1
        and Str.contains(records(m2), "Imported")
}

# --- Cross-app graph export, GraphExplorer & AutoHints (id-ui-widgets) -----

workspace_graph_records : List(Page) -> Str
workspace_graph_records = |pages| {
    lines = List.fold(pages, [], |acc, p| {
        subject = "id.workspace-pages/v1:page:${p.id}"
        base = [
            "${subject}\ttype\t\"page\"",
            "${subject}\tref\t${Line.json_quote("page:${p.id}")}",
            "${subject}\ttitle\t${Line.json_quote(p.title)}",
            "${subject}\tpolicy\t${Line.json_quote(p.policy)}",
        ]
        refs = page_refs(p)
        edge_lines = List.map(refs, |r| "${subject}\tlinks_to\t${Line.json_quote(r)}")
        List.concat(acc, List.concat(base, edge_lines))
    })
    Str.join_with(lines, "\n")
}

page_refs : Page -> List(Str)
page_refs = |p| {
    title_refs = extract_ws_refs(p.title)
    block_refs = List.fold(p.blocks, [], |acc, b| List.concat(acc, extract_ws_refs(b.text)))
    List.concat(title_refs, block_refs)
}

workspace_all_refs : List(Page) -> List(Str)
workspace_all_refs = |pages|
    List.fold(pages, [], |acc, p| List.concat(acc, page_refs(p)))

explore_workspace_graph : List(Page), Str -> Str
explore_workspace_graph = |pages, arg| {
    nodes = List.map(pages, |p| {
        { id: "page:${p.id}", kind: "page", label: p.title, source_app: "workspace-pages" }
    })
    edges = List.fold(pages, [], |acc, p| {
        from = "page:${p.id}"
        pe = List.map(page_refs(p), |r| {
            to = if Str.contains(r, ":") { r } else { "page:${r}" }
            rel = if Str.starts_with(r, "issue:") or Str.starts_with(r, "note:") { "cross_ref" } else { "links_to" }
            { from, to, relation: rel }
        })
        List.concat(acc, pe)
    })
    focus = if arg != "" {
        if Str.contains(arg, ":") { arg } else { "page:${arg}" }
    } else {
        match List.first(nodes) {
            Ok(n) => n.id
            Err(_) => ""
        }
    }
    GraphExplorer.render(GraphExplorer.explore(nodes, edges, focus))
}

workspace_auto_hints : List(Page), Str -> Str
workspace_auto_hints = |pages, query| {
    page_hints = List.map(pages, |p| {
        { ref: "page:${p.id}", label: p.title, source: AutoHints.Source.Graph, detail: "local page" }
    })
    ref_hints = List.fold(pages, [], |acc, p| {
        mapped = List.map(page_refs(p), |r| {
            { ref: r, label: r, source: AutoHints.Source.Graph, detail: "local ref in ${p.id}" }
        })
        List.concat(acc, mapped)
    })
    candidates = List.concat(page_hints, ref_hints)
    suggestion = if Str.contains(query, "[[") {
        AutoHints.suggest(query, candidates, 8)
    } else {
        AutoHints.suggest_query("", query, candidates, 8)
    }
    AutoHints.render_popup(suggestion)
}

## Build a WANTS_PROTOCOL.md §6.2 host request envelope for live graph joins,
## cached/activity/Atlas auto-hints, cross-device activity logs, and Atlas Search.
workspace_host_wants_json : Str -> Str
workspace_host_wants_json = |prefix| {
    q = Line.json_quote(prefix)
    "{\"v\":1,\"subscribe\":[\"notes\"],\"requests\":[{\"id\":\"h0\",\"cap\":\"hints.suggest\",\"args\":{\"prefix\":${q},\"kind\":\"page\",\"limit\":8}},{\"id\":\"g0\",\"cap\":\"graph.query\",\"args\":{\"join\":\"vault_page\",\"limit\":16}},{\"id\":\"a0\",\"cap\":\"activity.recent\",\"args\":{\"limit\":16}},{\"id\":\"s0\",\"cap\":\"search.atlas\",\"args\":{\"query\":${q},\"limit\":8}}]}"
}

extract_ws_refs : Str -> List(Str)
extract_ws_refs = |text| Primitives.extract_refs(text)

expect {
    m0 = stdio_init(0)
    m1 = stdio_update(m0, "page Roadmap")
    m2 = stdio_update(m1, "block p1 text Track [[issue:ID-42]] and [[note:arch]]")
    m_exp = stdio_update(m2, "graph export")
    m_links = stdio_update(m2, "links")
    m_explore = stdio_update(m2, "explore p1")
    m_hints = stdio_update(m2, "hints [[page:p1")
    hw = workspace_host_wants_json("p1")
    Str.contains(m_exp.stdio_reply, "id.workspace-pages/v1:page:p1\tref\t\"page:p1\"")
        and Str.contains(m_exp.stdio_reply, "id.workspace-pages/v1:page:p1\tlinks_to\t\"issue:ID-42\"")
        and Str.contains(m_links.stdio_reply, "issue:ID-42")
        and Str.contains(m_links.stdio_reply, "note:arch")
        and Str.contains(m_explore.stdio_reply, "--[cross_ref]--> [[issue:ID-42]]")
        and Str.contains(m_hints.stdio_reply, "[[page:p1]]")
        and Str.contains(m_hints.stdio_reply, "[graph]")
        and !Str.contains(m_hints.stdio_reply, "[cache]")
        and Str.contains(hw, "\"hints.suggest\"")
        and Str.contains(hw, "\"graph.query\"")
        and Str.contains(hw, "\"activity.recent\"")
        and Str.contains(hw, "\"search.atlas\"")
}

ws_date_for_seed : U64 -> Str
ws_date_for_seed = |seed| {
    day = (seed % 28) + 1
    day_s = if day < 10 { "0${U64.to_str(day)}" } else { U64.to_str(day) }
    "2026-11-${day_s}"
}

ws_arg_val : List(Transclude.Arg), Str, Str -> Str
ws_arg_val = |args, key, fallback|
    List.fold(args, fallback, |acc, a| if a.key == key { a.value } else { acc })

find_page_summary : List(Page), Str -> Str
find_page_summary = |pages, pid|
    List.fold(pages, "", |acc, p| {
        if p.id == pid {
            blks = Str.join_with(List.map(p.blocks, |b| b.text), " | ")
            if blks == "" { p.title } else { "${p.title}: ${blks}" }
        } else {
            acc
        }
    })

resolve_workspace_refs : Model, Str -> List(Transclude.ResolvedRef)
resolve_workspace_refs = |model, body|
    match Transclude.parse_directives(body) {
        Err(_) => []
        Ok(dirs) =>
            List.map(dirs, |d| {
                eff_date = ws_arg_val(d.args, "date", model.current_date)
                match WorkspacePagesApi.parse_page_ref(d.target) {
                    Ok(pid) => {
                        found = find_page_summary(model.pages, pid)
                        content = if found == "" { "[page ${pid}]" } else { found }
                        { ref: d.target, target_sha: Transclude.digest_str("${content}|${eff_date}"), args: d.args, content: content }
                    }
                    Err(_) => match VaultApi.parse_note_ref(d.target) {
                        Ok(nname) => {
                            uri = VaultApi.note_uri(nname)
                            content = "[note ${nname}] (${uri})"
                            { ref: d.target, target_sha: Transclude.digest_str("${uri}|${eff_date}"), args: d.args, content: content }
                        }
                        Err(_) => match IssueBoardApi.parse_issue_ref(d.target) {
                            Ok(ikey) => {
                                uri = IssueBoardApi.issue_uri(ikey)
                                content = "[issue ${ikey}] (${uri})"
                                { ref: d.target, target_sha: Transclude.digest_str("${uri}|${eff_date}"), args: d.args, content: content }
                            }
                            Err(_) => {
                                { ref: d.target, target_sha: Transclude.digest_str("${d.target}|${eff_date}"), args: d.args, content: d.target }
                            }
                        }
                    }
                }
            })
    }

expect {
    m0 = stdio_init(0)
    m1 = stdio_update(m0, "page Roadmap")
    m_d1 = stdio_update(m1, "date 2027-01-02")
    m_d2 = stdio_update(m1, "date 2027-01-03")
    cross_cmd = "transclude @ref(target=\"${VaultApi.note_uri("arch")}\") @ref(target=\"${IssueBoardApi.issue_uri("ID-42")}\")"
    Str.contains(stdio_update(m_d1, "transclude p1").stdio_reply, "TRANSCLUDE sha=")
        and Str.contains(stdio_update(m_d1, "transclude p1").stdio_reply, "Roadmap")
        and stdio_update(m_d1, "transclude p1").stdio_reply != stdio_update(m_d2, "transclude p1").stdio_reply
        and Str.contains(stdio_update(m_d1, cross_cmd).stdio_reply, "[note arch]")
        and Str.contains(stdio_update(m_d1, cross_cmd).stdio_reply, "[issue ID-42]")
        and Str.contains(stdio_update(m_d1, "pin p1").stdio_reply, "PINNED sha=")
        and Str.contains(records(m1), "\"graph_records\":")
        and Str.contains(records(m1), "id.workspace-pages/v1:page:p1")
        and Str.contains(stdio_update(m1, "reset").stdio_reply, "reset")
}

# Oracle: OptionalCap refusal suppresses refused graph/notes capabilities in wants and degrades cleanly.
expect {
    m0 = init(0)
    refused = update(m0, 0, "{\"cap\":\"subscription\",\"spec\":\"notes\",\"ok\":false,\"error\":\"cap_denied\"}")
    granted = update(refused, 0, "{\"cap\":\"subscription\",\"spec\":\"notes\",\"ok\":true}")
    Str.contains(wants(m0), "\"notes\"")
        and !Str.contains(wants(refused), "\"notes\"")
        and OptionalCap.is_refused(refused.refused_caps, "notes")
        and Str.contains(wants(granted), "\"notes\"")
}

# Oracle (R2.08): current_date persists across snapshot/restore round-trip.
expect {
    m0 = init(0)
    m_dated = stdio_update(m0, "date 2027-01-02")
    restored = restore(snapshot(m_dated))
    restored.current_date == "2027-01-02"
        and !Str.contains(snapshot(m0), "\"current_date\"")
}


