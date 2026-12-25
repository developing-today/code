import lib.Line
import lib.RocJson
import lib.Ui
import layout.Layout
import lib.RocText
import kit.Commands

## Notion Workspace & Structured Database Pages.
##
## Features:
## - Hierarchical workspace pages with typed content blocks (`heading`, `todo`,
##   `bullet`, `text`).
## - Structured typed database rows with status filtering and numeric rollup.
## - Idempotent markdown/external-ID import (deduplicating by `external_id`).
## - Composable `id-layout` sidebar + workspace canvas adapting across breakpoints.
## - Escape-free `roc-stdio` line protocol (`page`, `block`, `row`, `filter`, `import`, `list`, `quit`).
## - Opt-in `challenge` mode: 6 escalating workspace rounds derived from
##   this app's own logic (first page id, block-kind normalization, markdown
##   heading import, filter rollup, idempotent external-id skip, JSON
##   AddBlock active-page fallback), 3 lives, `hint` -25 once/round, streak
##   scoring, win at 4/6 with grade, `next` banks the score into a harder
##   run. Workspace behaviour is untouched while the challenge is off;
##   state rides in the additive `game` field.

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
    pages : List(Page),
    active_page : Str,
    rows : List(DbRow),
    filter_status : Str,
    events : U64,
    last_participant : U64,
    last_payload : Str,
    outcome : Str,
    stdio_reply : Str,
    game : Str,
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
    pages: [],
    active_page: "",
    rows: [],
    filter_status: "",
    events: 0,
    last_participant: 0,
    last_payload: "",
    outcome: "init",
    stdio_reply: "READY notion",
    game: "",
}

stdio_init : U64 -> Model
stdio_init = |seed| init(seed)

# --- WASM / World update ---------------------------------------------------

update : Model, U64, Str -> Model
update = |model, pid, ev| Commands.route_event(model, pid, ev, { json: apply_json_cmd, line: apply_line_cmd })

apply_json_cmd : Model, RocJson -> Model
apply_json_cmd = |model, doc| {
    kind = RocJson.get_string_or(doc, "kind", "")
    if kind == "CreatePage" or kind == "page" {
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
    # Challenge commands are intercepted before the workspace dispatch
    # below. `challenge`/`answer`/`hint`/`next` are new commands; bare
    # `1`-`4`, `help`, and `quit` are only intercepted while a game is
    # running, so existing workspace behaviour is untouched when off.
    if cmd.command == "challenge" or cmd.command == "answer" or cmd.command == "hint" or cmd.command == "next" or (model.game != "" and (cmd.command == "quit" or cmd.command == "help" or cmd.command == "1" or cmd.command == "2" or cmd.command == "3" or cmd.command == "4")) {
        apply_challenge_cmd(model, cmd.command, cmd.raw)
    } else {
    match cmd.command {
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
        "help" => {
            ..model,
            outcome: "help",
            stdio_reply: "COMMANDS: page <title> | open <page_id> | block <id> <kind> <text> | row <title> <status> <pts> | filter <status> | import <ext_id> <md> | list | quit",
        }
        _ => { ..model, outcome: "unknown", stdio_reply: "ERR: unknown_command" }
    }
    }
}

# --- Challenge mode --------------------------------------------------------
#
# Additive game state in Model.game: "" when off, otherwise pipe-encoded
# "run|round|score|lives|streak|correct|hint_used|over" (round is the
# 0-based next question, 6 once all rounds are answered). Legacy snapshots
# without a game field restore game="" and behave exactly as before.
# Rules: 6 escalating rounds, 3 lives (wrong = -1 life and advance),
# hint costs 25 once per round (score floors at 0), correct answers score
# (100 + round*25 + streak*10) * run, win at >=4/6 with an S/A/B/C grade,
# DANGER shown on the last life, and `next` after game over banks the
# score into a harder run (fewer lives, rotated choices, scaled points).

GameState : {
    run : U64,
    round : U64,
    score : U64,
    lives : U64,
    streak : U64,
    correct : U64,
    hint_used : U64,
    over : U64,
}

ChallengeQuestion : {
    prompt : Str,
    choices : List(Str),
    correct : U64,
    hint : Str,
}

challenge_buttons_text = "[Challenge] [Answer 1] [Answer 2] [Answer 3] [Answer 4] [Hint] [Next] [Help]"

encode_game : GameState -> Str
encode_game = |gs| "${U64.to_str(gs.run)}|${U64.to_str(gs.round)}|${U64.to_str(gs.score)}|${U64.to_str(gs.lives)}|${U64.to_str(gs.streak)}|${U64.to_str(gs.correct)}|${U64.to_str(gs.hint_used)}|${U64.to_str(gs.over)}"

game_part : List(Str), U64 -> U64
game_part = |parts, idx| match U64.from_str(List.get(parts, idx) ?? "0") {
    Ok(n) => n
    Err(_) => 0
}

valid_game : Str -> Bool
valid_game = |text| {
    parts = Str.split_on(text, "|")
    numeric = List.fold(parts, 0.U64, |acc, p| match U64.from_str(p) {
        Ok(_) => acc + 1
        Err(_) => acc
    })
    List.len(parts) == 8 and numeric == 8
}

parse_game : Str -> GameState
parse_game = |text| {
    parts = Str.split_on(text, "|")
    run_raw = game_part(parts, 0)
    round_raw = game_part(parts, 1)
    lives_raw = game_part(parts, 3)
    correct_raw = game_part(parts, 5)
    hint_raw = game_part(parts, 6)
    over_raw = game_part(parts, 7)
    {
        run: if run_raw == 0 { 1 } else { run_raw },
        round: if round_raw > 6 { 6 } else { round_raw },
        score: game_part(parts, 2),
        lives: if lives_raw > 3 { 3 } else { lives_raw },
        streak: game_part(parts, 4),
        correct: if correct_raw > 6 { 6 } else { correct_raw },
        hint_used: if hint_raw > 1 { 1 } else { hint_raw },
        over: if over_raw > 1 { 1 } else { over_raw },
    }
}

mod4 : U64 -> U64
mod4 = |n| if n < 4 { n } else { mod4(n - 4) }

lives_for_run : U64 -> U64
lives_for_run = |run| if run >= 3 { 1 } else { 4 - run }

question_for : U64 -> ChallengeQuestion
question_for = |round|
    if round == 0 {
        {
            prompt: "In an empty workspace you run: page Architecture Spec. What reply and page id do you get?",
            choices: ["PAGE_CREATED id=p0 title=Architecture Spec", "PAGE_CREATED id=p1 title=Architecture Spec", "PAGE_CREATED id=page-1 title=Architecture Spec", "ERR: missing_title"],
            correct: 2,
            hint: "Page ids are p followed by the current page count plus one, and the new page becomes active.",
        }
    } else if round == 1 {
        {
            prompt: "Page p1 exists and you run: block p1 widget hello. Widget is not a known block kind, so what kind is stored?",
            choices: ["heading", "bullet", "text", "None: the block is rejected as unknown"],
            correct: 3,
            hint: "Only heading, todo, and bullet pass through normalization unchanged; everything else falls back.",
        }
    } else if round == 2 {
        {
            prompt: "You import markdown whose first line is # Welcome and second line is - item. What is the first stored block?",
            choices: ["heading block with text Welcome", "text block with text # Welcome", "bullet block with text Welcome", "todo block with text Welcome"],
            correct: 1,
            hint: "Markdown lines starting with hash-space are parsed before the bullet and plain-text cases.",
        }
    } else if round == 3 {
        {
            prompt: "Rows are Alpha open 3, Beta open 5, and Done done 8. You filter status open. What rollup is reported?",
            choices: ["16, every row counts", "5, only the last open row", "3, only the first open row", "8, the two open rows sum"],
            correct: 4,
            hint: "Filtering keeps rows whose status matches, then the rollup sums points over just those rows.",
        }
    } else if round == 4 {
        {
            prompt: "The same ImportMarkdown command with external_id ext-1 is sent twice. What happens on the second send?",
            choices: ["It overwrites the first page in place", "It is skipped idempotently: outcome idempotent-skip and still one page", "A duplicate second page p2 is created", "It fails with ERR: page_not_found"],
            correct: 2,
            hint: "Page creation first checks whether any existing page already carries that external_id.",
        }
    } else {
        {
            prompt: "Page p1 is the active page. A JSON AddBlock arrives with text but no page_id. Where does the block go?",
            choices: ["Nowhere: outcome page-not-found", "A newly created Untitled page", "It is appended to the active page p1: outcome block-added", "It is stored unattached until a page is opened"],
            correct: 3,
            hint: "For JSON AddBlock an empty page_id defaults the target to the model active_page.",
        }
    }

displayed_choice : GameState, ChallengeQuestion, U64 -> Str
displayed_choice = |gs, q, slot| {
    idx_raw = slot + mod4(gs.run - 1)
    idx = if idx_raw >= 4 { idx_raw - 4 } else { idx_raw }
    List.get(q.choices, idx) ?? ""
}

correct_display : GameState, ChallengeQuestion -> U64
correct_display = |gs, q| {
    rot = mod4(gs.run - 1)
    base = q.correct - 1
    shown = if base >= rot { base - rot } else { base + 4 - rot }
    shown + 1
}

hud_text : GameState -> Str
hud_text = |gs| {
    danger = if gs.lives == 1 and gs.over == 0 { " DANGER last life!" } else { "" }
    round_disp = if gs.round >= 6 { 6 } else { gs.round + 1 }
    "HUD run=${U64.to_str(gs.run)} round=${U64.to_str(round_disp)}/6 score=${U64.to_str(gs.score)} lives=${U64.to_str(gs.lives)} streak=${U64.to_str(gs.streak)} correct=${U64.to_str(gs.correct)}/6${danger}"
}

question_text : GameState -> Str
question_text = |gs| {
    q = question_for(gs.round)
    c1 = displayed_choice(gs, q, 0)
    c2 = displayed_choice(gs, q, 1)
    c3 = displayed_choice(gs, q, 2)
    c4 = displayed_choice(gs, q, 3)
    round_disp = gs.round + 1
    "Q${U64.to_str(round_disp)}/6 ${q.prompt} | 1) ${c1} 2) ${c2} 3) ${c3} 4) ${c4} | answer <n> or bare 1-4, hint -25, challenge off quits"
}

is_win : GameState -> Bool
is_win = |gs| gs.correct >= 4 and gs.round >= 6

grade_text : GameState -> Str
grade_text = |gs|
    if gs.correct >= 6 {
        "S"
    } else if gs.correct == 5 {
        "A"
    } else if gs.correct == 4 and gs.score >= 500 {
        "B"
    } else if gs.correct == 4 {
        "C"
    } else {
        "-"
    }

final_text : GameState -> Str
final_text = |gs| {
    grade = grade_text(gs)
    next_run = gs.run + 1
    if is_win(gs) {
        "WIN grade=${grade} correct=${U64.to_str(gs.correct)}/6 score=${U64.to_str(gs.score)} lives=${U64.to_str(gs.lives)} | next banks score into harder run ${U64.to_str(next_run)}, challenge off exits"
    } else {
        "LOSE correct=${U64.to_str(gs.correct)}/6 (need 4) score=${U64.to_str(gs.score)} lives=${U64.to_str(gs.lives)} | next banks score into harder run ${U64.to_str(next_run)}, challenge off exits"
    }
}

start_challenge_run : Model, U64, U64, Str -> Model
start_challenge_run = |model, run, score, banner| {
    gs = { run: run, round: 0, score: score, lives: lives_for_run(run), streak: 0, correct: 0, hint_used: 0, over: 0 }
    hud = hud_text(gs)
    question = question_text(gs)
    { ..model, game: encode_game(gs), outcome: "challenge-start", stdio_reply: "${banner} | ${hud} | ${question} | ${challenge_buttons_text}" }
}

exit_challenge : Model -> Model
exit_challenge = |model|
    if model.game == "" {
        { ..model, outcome: "challenge-off", stdio_reply: "CHALLENGE already off - type challenge to start | ${challenge_buttons_text}" }
    } else {
        gs = parse_game(model.game)
        { ..model, game: "", outcome: "challenge-off", stdio_reply: "CHALLENGE OFF final_score=${U64.to_str(gs.score)} forfeited | back to workspace pages=${U64.to_str(List.len(model.pages))} active=${model.active_page} | ${challenge_buttons_text}" }
    }

answer_challenge : Model, U64 -> Model
answer_challenge = |model, n| {
    gs = parse_game(model.game)
    if gs.over == 1 {
        hud = hud_text(gs)
        final = final_text(gs)
        { ..model, outcome: "challenge-over", stdio_reply: "ERR: game_over | ${hud} | ${final} | ${challenge_buttons_text}" }
    } else {
        q = question_for(gs.round)
        want = correct_display(gs, q)
        right_text = displayed_choice(gs, q, want - 1)
        points = (100 + gs.round * 25 + gs.streak * 10) * gs.run
        gs2 = if n == want {
            { ..gs, round: gs.round + 1, score: gs.score + points, streak: gs.streak + 1, correct: gs.correct + 1, hint_used: 0, over: if gs.round + 1 >= 6 { 1 } else { 0 } }
        } else {
            lives2 = if gs.lives == 0 { 0 } else { gs.lives - 1 }
            { ..gs, round: gs.round + 1, lives: lives2, streak: 0, hint_used: 0, over: if gs.round + 1 >= 6 or lives2 == 0 { 1 } else { 0 } }
        }
        prefix = if n == want {
            "CORRECT +${U64.to_str(points)} streak=${U64.to_str(gs2.streak)}"
        } else {
            "WRONG correct was ${U64.to_str(want)}) ${right_text} lives=${U64.to_str(gs2.lives)}"
        }
        outcome = if gs2.over == 1 {
            if is_win(gs2) { "challenge-win" } else { "challenge-lose" }
        } else if n == want {
            "challenge-correct"
        } else {
            "challenge-wrong"
        }
        hud = hud_text(gs2)
        tail = if gs2.over == 1 { final_text(gs2) } else { question_text(gs2) }
        { ..model, game: encode_game(gs2), outcome: outcome, stdio_reply: "${prefix} | ${hud} | ${tail} | ${challenge_buttons_text}" }
    }
}

hint_challenge : Model -> Model
hint_challenge = |model| {
    gs = parse_game(model.game)
    if gs.over == 1 {
        hud = hud_text(gs)
        final = final_text(gs)
        { ..model, outcome: "challenge-over", stdio_reply: "ERR: game_over | ${hud} | ${final} | ${challenge_buttons_text}" }
    } else if gs.hint_used == 1 {
        hud = hud_text(gs)
        question = question_text(gs)
        { ..model, outcome: "challenge-hint", stdio_reply: "ERR: hint already used this round | ${hud} | ${question} | ${challenge_buttons_text}" }
    } else {
        q = question_for(gs.round)
        score2 = if gs.score >= 25 { gs.score - 25 } else { 0 }
        gs2 = { ..gs, score: score2, hint_used: 1 }
        hud = hud_text(gs2)
        question = question_text(gs2)
        { ..model, game: encode_game(gs2), outcome: "challenge-hint", stdio_reply: "HINT -25 score=${U64.to_str(score2)} | ${q.hint} | ${hud} | ${question} | ${challenge_buttons_text}" }
    }
}

apply_challenge_cmd : Model, Str, Str -> Model
apply_challenge_cmd = |model, command, raw| {
    arg = first_word_of(RocText.split_first_word(raw).rest)
    if command == "challenge" {
        if arg == "off" or arg == "quit" {
            exit_challenge(model)
        } else if model.game == "" {
            start_challenge_run(model, 1, 0, "CHALLENGE notion workspace - 6 rounds, 3 lives, win 4/6")
        } else {
            gs = parse_game(model.game)
            hud = hud_text(gs)
            tail = if gs.over == 1 { final_text(gs) } else { question_text(gs) }
            { ..model, outcome: "challenge-status", stdio_reply: "CHALLENGE already running | ${hud} | ${tail} | ${challenge_buttons_text}" }
        }
    } else if command == "quit" {
        exit_challenge(model)
    } else if model.game == "" {
        { ..model, outcome: "challenge-off", stdio_reply: "ERR: no_challenge - type challenge to start | ${challenge_buttons_text}" }
    } else if command == "help" {
        gs = parse_game(model.game)
        hud = hud_text(gs)
        tail = if gs.over == 1 { final_text(gs) } else { question_text(gs) }
        { ..model, outcome: "challenge-help", stdio_reply: "CHALLENGE COMMANDS: challenge, answer <1-4> or bare 1-4, hint (-25 once/round), next (after game over), challenge off/quit | ${hud} | ${tail} | ${challenge_buttons_text}" }
    } else if command == "hint" {
        hint_challenge(model)
    } else if command == "next" {
        gs = parse_game(model.game)
        if gs.over == 1 {
            start_challenge_run(model, gs.run + 1, gs.score, "BANKED score=${U64.to_str(gs.score)} into harder run ${U64.to_str(gs.run + 1)} (fewer lives, rotated choices, scaled points)")
        } else {
            hud = hud_text(gs)
            question = question_text(gs)
            { ..model, outcome: "challenge-status", stdio_reply: "ERR: finish this run first | ${hud} | ${question} | ${challenge_buttons_text}" }
        }
    } else {
        n_str = if command == "answer" { arg } else { command }
        n = match U64.from_str(n_str) {
            Ok(v) => v
            Err(_) => 0
        }
        if n < 1 or n > 4 {
            gs = parse_game(model.game)
            hud = hud_text(gs)
            question = question_text(gs)
            { ..model, outcome: "challenge-error", stdio_reply: "ERR: usage answer <1-4> | ${hud} | ${question} | ${challenge_buttons_text}" }
        } else {
            answer_challenge(model, n)
        }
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
    db_table = Ui.table("Database (rollup=${U64.to_str(rollup)})", List.concat([header_row], data_rows))

    canvas = Ui.panel("Workspace Page ${model.active_page}", List.concat(active_blocks, [db_table]))

    body = match bp {
        SM => Ui.section("Notion Compact", [canvas, sidebar_node])
        _ => Ui.split("h", [25, 75], [sidebar_node, canvas])
    }
    status = Ui.status_bar_text(
        "notion",
        "pages=${U64.to_str(List.len(model.pages))} rows=${U64.to_str(List.len(matched))} rollup=${U64.to_str(rollup)} panes=${U64.to_str(List.len(slots))} bp=${bp_str}",
    )
    challenge_buttons = [
        Ui.button("challenge", "Challenge"),
        Ui.button("answer_1", "Answer 1"),
        Ui.button("answer_2", "Answer 2"),
        Ui.button("answer_3", "Answer 3"),
        Ui.button("answer_4", "Answer 4"),
        Ui.button("hint", "Hint"),
        Ui.button("next", "Next"),
        Ui.button("help", "Help"),
    ]
    challenge_panel = if model.game == "" {
        Ui.panel("Challenge", [
            Ui.note("HUD challenge off - [Challenge] [Answer 1] [Answer 2] [Answer 3] [Answer 4] [Hint] [Next] [Help] 6 notion workspace rounds, 3 lives, win 4/6; type challenge to start"),
            Ui.form("challenge_controls", challenge_buttons),
        ])
    } else {
        gs = parse_game(model.game)
        challenge_body = if gs.over == 1 { final_text(gs) } else { question_text(gs) }
        Ui.panel("Challenge", [
            Ui.note(hud_text(gs)),
            Ui.note(challenge_body),
            Ui.note(challenge_buttons_text),
            Ui.form("challenge_controls", challenge_buttons),
        ])
    }
    doc = Ui.doc(
        "Notion Workspace",
        Ui.document([Ui.page("Notion Workspace", [body, challenge_panel, status])]),
        [
            Ui.action("new_page", "page", "New Page"),
            Ui.action("add_row", "row", "Add Row"),
            Ui.action("challenge", "challenge", "Challenge"),
            Ui.action("answer_1", "answer 1", "Answer 1"),
            Ui.action("answer_2", "answer 2", "Answer 2"),
            Ui.action("answer_3", "answer 3", "Answer 3"),
            Ui.action("answer_4", "answer 4", "Answer 4"),
            Ui.action("hint", "hint", "Hint"),
            Ui.action("next", "next", "Next"),
            Ui.action("help", "help", "Help"),
        ],
    )
    Ui.render_json(doc)
}

# --- Records, Wants, Snapshot / Restore ------------------------------------

wants : Model -> Str
wants = |_model| "{\"v\":1,\"subscribe\":[\"notes\"],\"requests\":[]}"

records : Model -> Str
records = |model| {
    matched = filtered_rows(model.rows, model.filter_status)
    rollup = rollup_points(matched)
    pages_j = Str.join_with(List.map(model.pages, encode_page), ",")
    rows_j = Str.join_with(List.map(matched, encode_row), ",")
    "{\"app_id\":\"notion\",\"events\":${U64.to_str(model.events)},\"last_participant\":${U64.to_str(model.last_participant)},\"last_payload\":${Line.json_quote(model.last_payload)},\"active_page\":${Line.json_quote(model.active_page)},\"filter_status\":${Line.json_quote(model.filter_status)},\"rollup_total\":${U64.to_str(rollup)},\"outcome\":${Line.json_quote(model.outcome)},\"game\":${Line.json_quote(model.game)},\"pages\":[${pages_j}],\"rows\":[${rows_j}]}"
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
    pages_j = Str.join_with(List.map(model.pages, encode_page), ",")
    rows_j = Str.join_with(List.map(model.rows, encode_row), ",")
    "{\"v\":\"NOT1\",\"events\":${U64.to_str(model.events)},\"lp\":${U64.to_str(model.last_participant)},\"pl\":${Line.json_quote(model.last_payload)},\"active\":${Line.json_quote(model.active_page)},\"filter\":${Line.json_quote(model.filter_status)},\"outcome\":${Line.json_quote(model.outcome)},\"game\":${Line.json_quote(model.game)},\"pages\":[${pages_j}],\"rows\":[${rows_j}]}"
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
            # Legacy snapshots have no game field: restore game="" (off).
            # A malformed game value is dropped rather than resurrected.
            game_raw = RocJson.get_string_or(doc, "game", "")
            {
                pages: pages,
                active_page: RocJson.get_string_or(doc, "active", ""),
                rows: rows,
                filter_status: RocJson.get_string_or(doc, "filter", ""),
                events: RocJson.get_number_u64_or(doc, "events", 0),
                last_participant: RocJson.get_number_u64_or(doc, "lp", 0),
                last_payload: RocJson.get_string_or(doc, "pl", ""),
                outcome: RocJson.get_string_or(doc, "outcome", ""),
                stdio_reply: "READY notion",
                game: if game_raw == "" or valid_game(game_raw) { game_raw } else { "" },
            }
        }
}

# --- Shared helpers --------------------------------------------------------

first_word_of : Str -> Str
first_word_of = |s| RocText.split_first_word(s).first

clamp_u32 : U64, U32 -> U32
clamp_u32 = |n, fallback|
    if n == 0 { fallback } else if n > 65535 { 65535.U32 } else { n.to_u32_wrap() }

byte_at : List(U8), U64 -> U8
byte_at = |bytes, idx| List.get(bytes, idx) ?? 0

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
    # Win path: all six correct (answers 2,3,1,4,2,3; mix of answer <n>
    # and bare digits). Idle view advertises the challenge; bare digits
    # and quit keep their existing behaviour while the game is off.
    m0 = stdio_init(0)
    bare_off = stdio_update(m0, "1")
    quit_off = stdio_update(m0, "quit")
    m1 = stdio_update(m0, "challenge")
    m2 = stdio_update(m1, "answer 2")
    m3 = stdio_update(m2, "3")
    m4 = stdio_update(m3, "answer 1")
    m5 = stdio_update(m4, "4")
    m6 = stdio_update(m5, "answer 2")
    m7 = stdio_update(m6, "3")
    bare_off.outcome == "unknown"
    and stdio_view(quit_off) == "BYE"
    and Str.contains(stdio_view(m1), "CHALLENGE notion workspace")
    and Str.contains(stdio_view(m1), "[Challenge] [Answer 1]")
    and Str.contains(view(m0), "HUD challenge off")
    and Str.contains(view(m1), "HUD run=1")
    and Str.contains(view(m1), "Answer 1")
    and m7.outcome == "challenge-win"
    and Str.contains(stdio_view(m7), "WIN grade=S correct=6/6 score=1125")
    and m7.game == "1|6|1125|3|6|6|0|1"
}

expect {
    # Next banking: after a win, next banks the score into harder run 2
    # (2 lives, choices rotated so Q1 correct moves 2 -> 1, points x2);
    # challenge off then exits and workspace commands work again.
    m1 = stdio_update(stdio_init(0), "challenge")
    m2 = stdio_update(m1, "answer 2")
    m3 = stdio_update(m2, "answer 3")
    m4 = stdio_update(m3, "answer 1")
    m5 = stdio_update(m4, "answer 4")
    m6 = stdio_update(m5, "answer 2")
    m7 = stdio_update(m6, "answer 3")
    m8 = stdio_update(m7, "next")
    m9 = stdio_update(m8, "answer 1")
    helped = stdio_update(m9, "help")
    off = stdio_update(helped, "challenge off")
    paged = stdio_update(off, "page Back Again")
    Str.contains(stdio_view(m8), "BANKED score=1125 into harder run 2")
    and m8.game == "2|0|1125|2|0|0|0|0"
    and m9.outcome == "challenge-correct"
    and m9.game == "2|1|1325|2|1|1|0|0"
    and Str.contains(stdio_view(helped), "CHALLENGE COMMANDS")
    and off.game == "" and off.outcome == "challenge-off"
    and stdio_view(paged) == "PAGE_CREATED id=p1 title=Back Again"
}

expect {
    # Lose path: three wrong answers spend all lives and end the run
    # early; the second wrong leaves one life and raises DANGER.
    m1 = stdio_update(stdio_init(0), "challenge")
    m2 = stdio_update(m1, "1")
    m3 = stdio_update(m2, "answer 2")
    m4 = stdio_update(m3, "2")
    m2.outcome == "challenge-wrong"
    and Str.contains(stdio_view(m3), "DANGER last life!")
    and m4.outcome == "challenge-lose"
    and Str.contains(stdio_view(m4), "LOSE correct=0/6 (need 4)")
    and m4.game == "1|3|0|0|0|0|0|1"
}

expect {
    # Hint costs 25 once per round (floored at 0); a repeat hint in the
    # same round is refused without charge.
    m1 = stdio_update(stdio_init(0), "challenge")
    m2 = stdio_update(m1, "hint")
    m3 = stdio_update(m2, "answer 2")
    m4 = stdio_update(m3, "hint")
    m5 = stdio_update(m4, "hint")
    m2.game == "1|0|0|3|0|0|1|0"
    and Str.contains(stdio_view(m2), "HINT -25 score=0")
    and Str.contains(stdio_view(m4), "HINT -25 score=75")
    and Str.contains(stdio_view(m5), "hint already used this round")
    and m5.game == "1|1|75|3|1|1|1|0"
}

expect {
    # Snapshot/records carry the game field and restore resumes mid-run.
    m1 = stdio_update(stdio_init(0), "challenge")
    m2 = stdio_update(m1, "answer 2")
    restored = restore(snapshot(m2))
    resumed = stdio_update(restored, "answer 3")
    m2.game == "1|1|100|3|1|1|0|0"
    and Str.contains(snapshot(m2), "\"game\":\"1|1|100|3|1|1|0|0\"")
    and Str.contains(records(m2), "\"game\":\"1|1|100|3|1|1|0|0\"")
    and restored.game == m2.game
    and resumed.outcome == "challenge-correct"
    and resumed.game == "1|2|235|3|2|2|0|0"
}

expect {
    # Legacy snapshot without a game field restores game="" (off) with
    # the rest of the state intact, and a fresh challenge can start;
    # quit while on exits to the workspace instead of BYE.
    legacy = "{\"v\":\"NOT1\",\"events\":2,\"lp\":1,\"pl\":\"page Spec\",\"active\":\"p1\",\"filter\":\"\",\"outcome\":\"created\",\"pages\":[{\"id\":\"p1\",\"external_id\":\"\",\"title\":\"Spec\",\"policy\":\"public\",\"blocks\":[]}],\"rows\":[]}"
    restored = restore(legacy)
    started = stdio_update(restored, "challenge")
    quit_on = stdio_update(started, "quit")
    answer_off = stdio_update(quit_on, "answer 1")
    restored.game == ""
    and restored.active_page == "p1"
    and List.len(restored.pages) == 1
    and started.game == "1|0|0|3|0|0|0|0"
    and quit_on.game == "" and quit_on.outcome == "challenge-off"
    and Str.contains(stdio_view(answer_off), "ERR: no_challenge")
}
