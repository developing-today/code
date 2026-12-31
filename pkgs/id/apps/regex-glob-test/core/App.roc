import lib.RocNum
import kit.Commands
import kit.Panel
import graph.Graph
import lib.Line
import lib.RocJson
import primitives.OptionalCap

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
    program = Panel.keep_status({ init, update, view, layout, records, wants, snapshot, restore })

    stdio_program : {
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }
    stdio_program = {
        init: init,
        update: |m, line| update(m, 1, line),
        view: stdio_view,
    }
}

## A parsed pattern. Regular expressions and globs both become a `Node`,
## which compiles to one small backtracking program.
Node := [
    Empty,
    Lit(U8),
    OneOf(Class, Str),
    Start,
    End,
    Edge(Bool),
    Group(U64, Node),
    Concat(List(Node)),
    Alt(List(Node)),
    Repeat(Node, U64, U64, Bool),
]

ByteSpan : { lo : U8, hi : U8 }

## A set of bytes: the listed ranges, or every byte outside them.
Class : { ranges : List(ByteSpan), negate : Bool }

Inst : [Test(Class), Split(U64, U64), Jump(U64), Save(U64), AtStart, AtEnd, AtEdge(Bool), Done, Fail]

Job : [Visit(U64, U64), Undo(U64, U64)]

Parsed : { node : Node, at : U64, groups : U64 }

Problem : { at : U64, why : Str }

Preset : { name : Str, command : Str }

SuiteCase : { text : Str, want : Bool }

GamePhase : [NoGame, Playing, Won, Lost]

ChallengeSpec : { label : Str, pattern : Str, text : Str, suite : List(SuiteCase), hint_one : Str, hint_two : Str }

## `lines` holds the last result and `command` the input that made it.
Model : {
    lines : List(Str),
    command : Str,
    message : Str,
    ok : Bool,
    wb_kind : [NoPat, RegexPat, GlobPat],
    wb_pattern : Str,
    wb_text : Str,
    suite : List(SuiteCase),
    presets : List(Preset),
    pinned : Bool,
    ws_rev : U64,
    ws_history : List(Str),
    game_seed : U64,
    game_step : U64,
    game_lap : U64,
    game_phase : GamePhase,
    attempts_left : U64,
    hints_used : U64,
    score : U64,
    campaign_score : U64,
    debt : U64,
    round_started : Bool,
}

title = "Regex & Glob Tester"
app_id = "regex-glob-test"
help = "Enter match, glob, explain, set-pattern, set-glob, set-text, add-line, clear-text, run, replace <tpl>, expect-match, expect-no-match, clear-suite, run-suite, challenge, next, hint (alias clue), quit (alias giveup), save, load, presets, unsave, history, pin or unpin. Commands are case-insensitive. challenge starts a 3-round campaign: the suite, one-shot tools, presets and history lock during a round and while it is paused, each run-suite spends a try, hints spend a try and 15 points (unpaid points become debt taken from the next win, and used hints stay used across retries), next only works after a win, and reset restarts a round for a try (or retries a lost round for 50 points, as debt if you cannot pay)."

max_command_bytes : U64
max_command_bytes = 4096

max_pattern_bytes : U64
max_pattern_bytes = 160

max_presets : U64
max_presets = 16

max_history : U64
max_history = 16

max_suite : U64
max_suite = 24

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: model.lines, message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| {
    data = panel(m)
    extra = Panel.with_lines(data, List.concat(data.lines, status_rows(m)))
    actions = List.map(action_tokens(m), |c| { id: c, action: c, label: c })
    Panel.render(extra, actions)
}

stdio_view : Model -> Str
stdio_view = |model| "${Panel.text(panel(model))}\n${status_lines(model)}"

grade_of : U64 -> Str
grade_of = |campaign| if campaign >= 500 { "S" } else if campaign >= 400 { "A" } else if campaign >= 300 { "B" } else if campaign >= 200 { "C" } else { "D" }

max_attempts : U64, U64 -> U64
max_attempts = |step, lap| {
    capped_step = if step > 2 { 2 } else { step }
    lap_cost = if lap > 1 { 1 } else { lap }
    6 - capped_step - lap_cost
}

## A round quit mid-play (or abandoned after a loss) is paused, not over:
## tools stay locked so pausing cannot become free trials or an oracle.
paused : Model -> Bool
paused = |model| model.game_phase == NoGame and model.round_started

in_campaign : Model -> Bool
in_campaign = |model| model.game_phase != NoGame or paused(model)

status_rows : Model -> List(Str)
status_rows = |model| {
    goal = match model.game_phase {
        Playing => "Goal: round ${(model.game_step + 1).to_str()}/3 lap ${(model.game_lap + 1).to_str()} - pass all ${List.len(model.suite).to_str()} suite cases with set-pattern, then run-suite."
        Won => if model.game_step == 2 { "Goal met: campaign complete. Grade ${grade_of(model.campaign_score)}. next starts a harder lap." } else { "Goal met: round ${(model.game_step + 1).to_str()}/3 won. next loads the harder round." }
        Lost => "Goal missed: round ${(model.game_step + 1).to_str()}/3 lost. reset retries it for 50 points (debt if unpaid); used hints stay used."
        NoGame => if model.round_started { "Goal: challenge resumes round ${(model.game_step + 1).to_str()}/3 with ${model.attempts_left.to_str()} tries kept (starter restored). Tools stay locked while paused." } else { "Goal: challenge starts a 3-round campaign; or build a suite (${List.len(model.suite).to_str()} loaded) and run-suite it." }
    }
    danger = match model.game_phase {
        Playing => "Danger: ${model.attempts_left.to_str()} tries left; run-suite, hint and reset each spend one. Suite, one-shot tools, presets and history are locked."
        Won => "Danger: none this round - score is banked and cannot be farmed by re-running; tools stay locked until next or quit."
        Lost => "Danger: no tries left; retrying costs 50 points (debt if unpaid) and used hints stay used."
        NoGame => if model.round_started { "Danger: paused round - tries, hints and debt are kept and tools stay locked; challenge resumes it." } else { "Danger: starting a round locks the suite, one-shot tools, presets and history until the campaign is banked." }
    }
    debt_note = if model.debt > 0 { ", debt ${model.debt.to_str()} taken from the next win" } else { "" }
    [goal, danger, "Score: ${model.score.to_str()} (campaign ${model.campaign_score.to_str()}, grade ${grade_of(model.campaign_score)}${debt_note})"]
}

action_tokens : Model -> List(Str)
action_tokens = |model| match model.game_phase {
        Playing => {
            base = ["run-suite"]
            with_hint = if model.hints_used < 2 and model.attempts_left > 1 { List.append(base, "hint") } else { base }
            with_reset = if model.attempts_left > 1 { List.append(with_hint, "reset") } else { with_hint }
            List.concat(with_reset, ["quit", "help"])
        }
        Won => ["next", "quit", "help"]
        Lost => ["reset", "quit", "help"]
        NoGame =>
            if model.round_started {
                ["challenge", "help"]
            } else if !List.is_empty(model.suite) and ((model.wb_kind == RegexPat and pattern_parses(model)) or (model.wb_kind == GlobPat and glob_parses(model))) {
                ["example", "challenge", "run-suite", "presets", "history", "help", "reset"]
            } else {
                ["example", "challenge", "presets", "history", "help", "reset"]
            }
    }

status_lines : Model -> Str
status_lines = |m| {
    labels = List.map(action_tokens(m), |token| "[${token}]")
    Str.join_with(List.append(status_rows(m), "Buttons: ${Str.join_with(labels, " ")}"), "\n")
}

init : U64 -> Model
init = |seed| {
    lines: [],
    command: "",
    message: help,
    ok: Bool.True,
    wb_kind: NoPat,
    wb_pattern: "",
    wb_text: "",
    suite: [],
    presets: [],
    pinned: Bool.False,
    ws_rev: 0,
    ws_history: [],
    game_seed: seed % 3,
    game_step: 0,
    game_lap: 0,
    game_phase: NoGame,
    attempts_left: 0,
    hints_used: 0,
    score: 0,
    campaign_score: 0,
    debt: 0,
    round_started: Bool.False,
}

has_ws : Model -> Bool
has_ws = |model| model.wb_kind != NoPat or model.wb_pattern != "" or model.wb_text != "" or !List.is_empty(model.suite) or !List.is_empty(model.presets) or model.pinned or model.ws_rev > 0 or !List.is_empty(model.ws_history) or model.game_seed != 0 or model.game_step != 0 or model.game_lap != 0 or model.game_phase != NoGame or model.attempts_left != 0 or model.hints_used != 0 or model.score != 0 or model.campaign_score != 0 or model.debt != 0 or model.round_started

push_history : List(Str), Str -> List(Str)
push_history = |hist, entry| {
    if entry == "" {
        hist
    } else {
        appended = List.append(hist, entry)
        len = List.len(appended)
        if len > max_history { List.drop_first(appended, len - max_history) } else { appended }
    }
}

bump_ws : Model, Str -> Model
bump_ws = |model, cmd| {
    ..model,
    ws_rev: if model.ws_rev < 18446744073709551615 { model.ws_rev + 1 } else { model.ws_rev },
    ws_history: push_history(model.ws_history, cmd),
}

update : Model, U64, Str -> Model
update = |model, _pid, raw| run_raw(model, raw, 0)

lower_ascii : Str -> Str
lower_ascii = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

## First space-delimited word (lowercased) and whether anything follows it.
first_word : Str -> { word : Str, has_extra : Bool }
first_word = |line| {
    trimmed = drop_sp(Str.to_utf8(line))
    rest = drop_non_sp(trimmed)
    taken = List.len(trimmed) - List.len(rest)
    { word: lower_ascii(Str.from_utf8_lossy(List.take_first(trimmed, taken))), has_extra: !List.is_empty(drop_sp(rest)) }
}

help_model : Model -> Model
help_model = |model| { ..model, ok: Bool.True, message: "Offsets count bytes from 0, and the end offset is not included. Runs of spaces in the text count as one space. ${help}" }

run_raw : Model, Str, U64 -> Model
run_raw = |model, raw, depth| {
    line = line_of(raw)
    internal_break = List.any(Str.to_utf8(line), |b| b == 10 or b == 13)
    head = first_word(line)
    if Str.count_utf8_bytes(raw) > max_command_bytes or internal_break {
        match Commands.read(raw, max_command_bytes) {
            TooLong => { ..model, ok: Bool.False, message: "Use at most 4096 UTF-8 bytes. Enter help for an example." }
            Multiline => { ..model, ok: Bool.False, message: Commands.multiline_message }
            Help => help_model(model)
            Reset => reset_model(model)
            Example => example(model)
            Submit(words) => apply_cmd(model, line, words, depth)
        }
    } else if head.word == "" {
        Commands.fail(model, "Enter a command, like challenge, match a+ banana, or help.")
    } else if head.word == "help" or head.word == "reset" or head.word == "example" {
        if head.has_extra {
            Commands.fail(model, "Enter ${head.word} on its own - extra words were ignored and nothing changed.")
        } else if head.word == "help" {
            help_model(model)
        } else if head.word == "reset" {
            reset_model(model)
        } else {
            example(model)
        }
    } else {
        match Commands.read(raw, max_command_bytes) {
            TooLong => { ..model, ok: Bool.False, message: "Use at most 4096 UTF-8 bytes. Enter help for an example." }
            Multiline => { ..model, ok: Bool.False, message: Commands.multiline_message }
            Help => help_model(model)
            Reset => reset_model(model)
            Example => example(model)
            Submit(words) => apply_cmd(model, line, words, depth)
        }
    }
}

## Reset never drops presets, pin, seed or banked score. In a round it
## restarts the starter for one try; after a loss it retries for 50 points.
reset_model : Model -> Model
reset_model = |model| match model.game_phase {
    Playing =>
        if model.attempts_left <= 1 {
            Commands.fail(model, "Reset spends a try and only 1 is left - run-suite, hint is locked too, or quit to pause.")
        } else {
            spec = round_spec(model)
            bump_ws({ ..model, wb_kind: RegexPat, wb_pattern: spec.pattern, wb_text: spec.text, suite: spec.suite, attempts_left: model.attempts_left - 1, lines: ["Round restarted: starter pattern restored.", "Tries left: ${(model.attempts_left - 1).to_str()} (reset spent one; hints and score unchanged)."], ok: Bool.True, message: "Round restarted for one try. ${spec.label}" }, "reset")
        }
    Won => Commands.fail(model, "Round already won and banked - enter next for the harder round or quit to keep progress.")
    Lost => retry_lost(model)
    NoGame =>
        if model.round_started {
            Commands.fail(model, "Round is paused - reset cannot wipe it or its tries, hints and debt. Enter challenge to resume it.")
        } else if !has_ws(model) {
            init(model.game_seed)
        } else {
            bump_ws({ ..model, lines: [], command: "", wb_kind: NoPat, wb_pattern: "", wb_text: "", suite: [], ok: Bool.True, message: "Workbench cleared. Presets, pin, seed, score and campaign progress kept." }, "reset")
        }
}

example : Model -> Model
example = |model|
    if in_campaign(model) {
        Commands.fail(model, "Example is locked during a campaign round (paused rounds included) - it would be a free trial. Use set-pattern, then run-suite, or bank progress with quit after a win.")
    } else {
        apply_plain(model, ["match", "^(\\w+)@(\\w+)\\.com$", "sam@mail.com"])
    }

done_plain : Model, List(Str), List(Str), Str -> Model
done_plain = |model, words, result, message| {
    canonical = List.set(words, 0, lower_ascii(Commands.arg(words, 0))) ?? words
    cmd = Str.join_with(canonical, " ")
    next = { ..model, lines: result, command: cmd, ok: Bool.True, message }
    if has_ws(model) { bump_ws(next, cmd) } else { next }
}

apply_plain : Model, List(Str) -> Model
apply_plain = |model, words| match lower_ascii(Commands.arg(words, 0)) {
    "match" => regex_match(model, words)
    "glob" => glob(model, words)
    "explain" => explain_command(model, words)
    _ => Commands.fail(model, "Unknown command '${Commands.arg(words, 0)}'. Enter help for the command list.")
}

locked_fail : Model, Str -> Model
locked_fail = |model, what| Commands.fail(model, "${what} is locked during a challenge round (paused rounds included) - the suite is fixed, trials cost a try, and presets/history could leak an earlier solution. Use set-pattern, run-suite, hint, challenge or quit.")

apply_cmd : Model, Str, List(Str), U64 -> Model
apply_cmd = |model, line, words, depth| match lower_ascii(Commands.arg(words, 0)) {
    "match" | "glob" | "explain" =>
        if in_campaign(model) { locked_fail(model, "One-shot testing") } else { apply_plain(model, words) }
    "set-pattern" =>
        if model.game_phase == Won or model.game_phase == Lost { Commands.fail(model, "Pattern is locked after the round ends - enter next, reset or quit.") } else if paused(model) { locked_fail(model, "set-pattern") } else { set_pattern(model, words) }
    "set-glob" => if in_campaign(model) { locked_fail(model, "set-glob") } else { set_glob(model, words) }
    "set-text" => if in_campaign(model) { locked_fail(model, "set-text") } else { set_text(model, line) }
    "add-line" => if in_campaign(model) { locked_fail(model, "add-line") } else { add_line(model, line) }
    "clear-text" =>
        if in_campaign(model) { locked_fail(model, "clear-text") } else if List.len(words) == 1 { bump_ws({ ..model, wb_text: "", lines: ["Subject text cleared."], ok: Bool.True, message: "Cleared workbench subject text." }, "clear-text") } else { Commands.fail(model, "Enter clear-text on its own.") }
    "run" =>
        if in_campaign(model) { locked_fail(model, "run") } else { run_workbench(model, words) }
    "replace" =>
        if in_campaign(model) { locked_fail(model, "replace") } else { run_replace(model, line, words) }
    "expect-match" => if in_campaign(model) { locked_fail(model, "Editing the suite") } else { add_suite_case(model, line, Bool.True) }
    "expect-no-match" => if in_campaign(model) { locked_fail(model, "Editing the suite") } else { add_suite_case(model, line, Bool.False) }
    "clear-suite" =>
        if in_campaign(model) { locked_fail(model, "Editing the suite") } else if List.len(words) == 1 { bump_ws({ ..model, suite: [], lines: ["Test suite cleared."], ok: Bool.True, message: "Cleared regression test suite." }, "clear-suite") } else { Commands.fail(model, "Enter clear-suite on its own.") }
    "run-suite" | "test-suite" => run_suite(model, words)
    "challenge" => if List.len(words) == 1 { challenge(model) } else { Commands.fail(model, "Enter challenge on its own.") }
    "next" => if List.len(words) == 1 { next_round(model) } else { Commands.fail(model, "Enter next on its own.") }
    "hint" | "clue" => if List.len(words) == 1 { give_hint(model) } else { Commands.fail(model, "Enter hint on its own.") }
    "quit" | "giveup" | "give-up" => if List.len(words) == 1 { quit_game(model) } else { Commands.fail(model, "Enter quit on its own.") }
    "save" => if in_campaign(model) { locked_fail(model, "save") } else { save_preset(model, words) }
    "load" => if in_campaign(model) { locked_fail(model, "load") } else { load_preset(model, words, depth) }
    "presets" => if in_campaign(model) { locked_fail(model, "presets") } else { list_presets(model, words) }
    "unsave" => if in_campaign(model) { locked_fail(model, "unsave") } else { unsave_preset(model, words) }
    "history" => if in_campaign(model) { locked_fail(model, "history") } else { show_history(model, words) }
    "pin" => if in_campaign(model) { locked_fail(model, "pin") } else if List.len(words) == 1 { bump_ws({ ..model, pinned: Bool.True, ok: Bool.True, message: "Workspace pinned for permanent backup." }, "pin") } else { Commands.fail(model, "Enter pin on its own.") }
    "unpin" => if in_campaign(model) { locked_fail(model, "unpin") } else if List.len(words) == 1 { bump_ws({ ..model, pinned: Bool.False, ok: Bool.True, message: "Workspace unpinned (auto_saved)." }, "unpin") } else { Commands.fail(model, "Enter unpin on its own.") }
    _ => Commands.fail(model, "Unknown command '${Commands.arg(words, 0)}'. Enter help for the command list; nothing changed.")
}

regex_match : Model, List(Str) -> Model
regex_match = |model, words| {
    pattern = Commands.arg(words, 1)
    if List.len(words) < 2 {
        Commands.fail(model, "Enter a pattern and the text to search, like match a+ banana")
    } else if Str.count_utf8_bytes(pattern) > max_pattern_bytes {
        Commands.fail(model, "Pattern must be at most 160 UTF-8 bytes.")
    } else {
        match parse(pattern) {
            Err(problem) => Commands.fail(model, problem_message("Pattern", problem))
            Ok(parsed) => done_plain(model, words, match_lines(parsed, pattern, Str.join_with(List.drop_first(words, 2), " ")), "Offsets count bytes from 0, and the end offset is not included.")
        }
    }
}

glob : Model, List(Str) -> Model
glob = |model, words| {
    pattern = Commands.arg(words, 1)
    paths = List.drop_first(words, 2)
    count = List.len(paths)
    if count == 0 {
        Commands.fail(model, "Enter a glob and at least one path, like glob *.roc main.roc main.rs")
    } else if count > 10 {
        Commands.fail(model, "Test at most 10 paths at once.")
    } else if Str.count_utf8_bytes(pattern) > max_pattern_bytes {
        Commands.fail(model, "Glob pattern must be at most 160 UTF-8 bytes.")
    } else {
        match glob_node(pattern) {
            Err(problem) => Commands.fail(model, problem_message("Glob", problem))
            Ok(node) => {
                prog = assemble(node)
                hits = List.count_if(paths, |path| globbed(prog, path))
                verdicts = List.map(paths, |path| if globbed(prog, path) { "${path} matches ${pattern}" } else { "${path} does not match ${pattern}" })
                noun = if count == 1 { "path" } else { "paths" }
                done_plain(model, words, verdicts, "${hits.to_str()} of ${count.to_str()} ${noun} matched. * and ? stay inside one folder, and ** crosses folders.")
            }
        }
    }
}

explain_command : Model, List(Str) -> Model
explain_command = |model, words| {
    pattern = Commands.arg(words, 1)
    if List.len(words) != 2 {
        Commands.fail(model, "Enter explain and one pattern, like explain ^(\\w+)@(\\w+)\\.com$")
    } else if Str.count_utf8_bytes(pattern) > max_pattern_bytes {
        Commands.fail(model, "Pattern must be at most 160 UTF-8 bytes.")
    } else {
        match parse(pattern) {
            Err(problem) => Commands.fail(model, problem_message("Pattern", problem))
            Ok(parsed) => done_plain(model, words, List.concat(["${pattern} means:"], capped(explain(parsed.node, 0))), "A pattern can match anywhere in the text unless ^ or $ anchors it.")
        }
    }
}

## ---- Workbench, Replace & Regression Suite ----------------------------------

line_of : Str -> Str
line_of = |raw| {
    bs = Str.to_utf8(raw)
    no_lf = if List.last(bs) == Ok(10) { List.drop_last(bs, 1) } else { bs }
    Str.from_utf8_lossy(if List.last(no_lf) == Ok(13) { List.drop_last(no_lf, 1) } else { no_lf })
}

after_one_word : Str -> Str
after_one_word = |line| Str.from_utf8_lossy(skip_first_word(Str.to_utf8(line)))

skip_first_word : List(U8) -> List(U8)
skip_first_word = |bs| {
    s = drop_sp(bs)
    r = drop_non_sp(s)
    match List.first(r) {
        Ok(32) => List.drop_first(r, 1)
        _ => r
    }
}

drop_sp : List(U8) -> List(U8)
drop_sp = |bs| match List.first(bs) {
    Ok(32) => drop_sp(List.drop_first(bs, 1))
    _ => bs
}

drop_non_sp : List(U8) -> List(U8)
drop_non_sp = |bs| match List.first(bs) {
    Ok(32) => bs
    Ok(_) => drop_non_sp(List.drop_first(bs, 1))
    Err(_) => bs
}

is_valid_name : Str -> Bool
is_valid_name = |name| {
    bs = Str.to_utf8(name)
    len = List.len(bs)
    len >= 1 and len <= 40 and List.all(bs, |b| (b >= 97 and b <= 122) or (b >= 65 and b <= 90) or (b >= 48 and b <= 57) or b == 45 or b == 95 or b == 46)
}

set_pattern : Model, List(Str) -> Model
set_pattern = |model, words| {
    pat = Commands.arg(words, 1)
    if List.len(words) != 2 {
        Commands.fail(model, "Use set-pattern <regex>.")
    } else if Str.count_utf8_bytes(pat) > max_pattern_bytes {
        Commands.fail(model, "Pattern must be at most 160 UTF-8 bytes.")
    } else {
        match parse(pat) {
            Err(problem) => Commands.fail(model, problem_message("Pattern", problem))
            Ok(_) => bump_ws({ ..model, wb_kind: RegexPat, wb_pattern: pat, lines: ["Pattern: ${pat}"], ok: Bool.True, message: if model.game_phase == Playing { "Pattern set. run-suite spends one of ${model.attempts_left.to_str()} tries." } else { "Workbench regex pattern set." } }, "set-pattern ${pat}")
        }
    }
}

set_glob : Model, List(Str) -> Model
set_glob = |model, words| {
    pat = Commands.arg(words, 1)
    if List.len(words) != 2 {
        Commands.fail(model, "Use set-glob <glob>.")
    } else if Str.count_utf8_bytes(pat) > max_pattern_bytes {
        Commands.fail(model, "Glob pattern must be at most 160 UTF-8 bytes.")
    } else {
        match glob_node(pat) {
            Err(problem) => Commands.fail(model, problem_message("Glob", problem))
            Ok(_) => bump_ws({ ..model, wb_kind: GlobPat, wb_pattern: pat, lines: ["Glob: ${pat}"], ok: Bool.True, message: "Workbench glob pattern set." }, "set-glob ${pat}")
        }
    }
}

set_text : Model, Str -> Model
set_text = |model, line| {
    text = after_one_word(line)
    bump_ws({ ..model, wb_text: text, lines: ["Subject (${Str.count_utf8_bytes(text).to_str()} bytes): \"${text}\""], ok: Bool.True, message: "Workbench subject text updated verbatim." }, line)
}

add_line : Model, Str -> Model
add_line = |model, line| {
    part = after_one_word(line)
    next_text = if model.wb_text == "" { part } else { "${model.wb_text}\n${part}" }
    line_count = List.len(Str.split_on(next_text, "\n"))
    if line_count > 32 or Str.count_utf8_bytes(next_text) > max_command_bytes {
        Commands.fail(model, "Subject buffer holds at most 32 lines and 4096 bytes.")
    } else {
        bump_ws({ ..model, wb_text: next_text, lines: ["Subject now has ${line_count.to_str()} line(s) (${Str.count_utf8_bytes(next_text).to_str()} bytes)."], ok: Bool.True, message: "Appended line to subject buffer." }, line)
    }
}

run_workbench : Model, List(Str) -> Model
run_workbench = |model, words| {
    if List.len(words) != 1 {
        Commands.fail(model, "Enter run on its own.")
    } else {
        match model.wb_kind {
            NoPat => Commands.fail(model, "Set a pattern first with set-pattern <regex> or set-glob <glob>.")
            RegexPat => match parse(model.wb_pattern) {
                Err(problem) => Commands.fail(model, problem_message("Pattern", problem))
                Ok(parsed) => bump_ws({ ..model, lines: match_lines(parsed, model.wb_pattern, model.wb_text), ok: Bool.True, message: "Ran regex workbench against subject." }, "run")
            }
            GlobPat => match glob_node(model.wb_pattern) {
                Err(problem) => Commands.fail(model, problem_message("Glob", problem))
                Ok(node) => {
                    prog = assemble(node)
                    paths = if model.wb_text == "" { [""] } else { Str.split_on(model.wb_text, "\n") }
                    hits = List.count_if(paths, |p| globbed(prog, p))
                    verdicts = List.map(paths, |p| if globbed(prog, p) { "${p} matches ${model.wb_pattern}" } else { "${p} does not match ${model.wb_pattern}" })
                    bump_ws({ ..model, lines: verdicts, ok: Bool.True, message: "${hits.to_str()} of ${List.len(paths).to_str()} line(s) matched glob." }, "run")
                }
            }
        }
    }
}

expand_tpl : List(U8), U64, List(U64), List(U8), List(U8) -> List(U8)
expand_tpl = |tpl, i, caps, src, out| {
    if i >= List.len(tpl) {
        out
    } else {
        c = byte(tpl, i)
        if c == 36 and i + 1 < List.len(tpl) {
            nxt = byte(tpl, i + 1)
            if nxt == 36 {
                expand_tpl(tpl, i + 2, caps, src, List.append(out, 36))
            } else if nxt >= 48 and nxt <= 57 {
                g = (nxt - 48).to_u64()
                start = List.get(caps, 2 * g) ?? unset
                end = List.get(caps, 2 * g + 1) ?? unset
                piece = if start != unset and end != unset and end >= start { List.sublist(src, { start, len: end - start }) } else { [] }
                expand_tpl(tpl, i + 2, caps, src, List.concat(out, piece))
            } else {
                expand_tpl(tpl, i + 1, caps, src, List.append(out, c))
            }
        } else {
            expand_tpl(tpl, i + 1, caps, src, List.append(out, c))
        }
    }
}

replace_loop : List(Inst), List(U8), U64, List(U8), U64, U64, List(U8) -> { out : List(U8), count : U64 }
replace_loop = |prog, src, slots, tpl, cursor, count, acc| {
    if count >= 64 or cursor > List.len(src) {
        rest = if cursor < List.len(src) { List.drop_first(src, cursor) } else { [] }
        { out: List.concat(acc, rest), count }
    } else {
        match run(prog, src, cursor, slots) {
            Err(_) => {
                rest = if cursor < List.len(src) { List.drop_first(src, cursor) } else { [] }
                { out: List.concat(acc, rest), count }
            }
            Ok(caps) => {
                start = List.get(caps, 0) ?? cursor
                end = List.get(caps, 1) ?? start
                prefix = if start > cursor { List.sublist(src, { start: cursor, len: start - cursor }) } else { [] }
                rep = expand_tpl(tpl, 0, caps, src, [])
                next_acc = List.concat(List.concat(acc, prefix), rep)
                if end == start {
                    if end < List.len(src) {
                        replace_loop(prog, src, slots, tpl, end + 1, count + 1, List.append(next_acc, byte(src, end)))
                    } else {
                        { out: next_acc, count: count + 1 }
                    }
                } else {
                    replace_loop(prog, src, slots, tpl, end, count + 1, next_acc)
                }
            }
        }
    }
}

run_replace : Model, Str, List(Str) -> Model
run_replace = |model, line, words| {
    if List.len(words) < 2 {
        Commands.fail(model, "Use replace <template> (supports $0, $1..$9, $$) after set-pattern and set-text.")
    } else if model.wb_kind != RegexPat or model.wb_pattern == "" {
        Commands.fail(model, "Set a regex pattern first with set-pattern <regex> before replace.")
    } else {
        tpl = after_one_word(line)
        match parse(model.wb_pattern) {
            Err(problem) => Commands.fail(model, problem_message("Pattern", problem))
            Ok(parsed) => {
                res = replace_loop(assemble(parsed.node), Str.to_utf8(model.wb_text), 2 * (parsed.groups + 1), Str.to_utf8(tpl), 0, 0, [])
                replaced = Str.from_utf8_lossy(res.out)
                bump_ws({ ..model, lines: ["Replaced (${res.count.to_str()} match(es)):", replaced], ok: Bool.True, message: "Applied replace template (${res.count.to_str()} substitution(s))." }, line)
            }
        }
    }
}

add_suite_case : Model, Str, Bool -> Model
add_suite_case = |model, line, want| {
    text = after_one_word(line)
    if List.len(model.suite) >= max_suite {
        Commands.fail(model, "Test suite holds at most 24 cases. Use clear-suite first.")
    } else {
        next_suite = List.append(model.suite, { text, want })
        kind = if want { "expect-match" } else { "expect-no-match" }
        bump_ws({ ..model, suite: next_suite, lines: ["Added ${kind} case #${List.len(next_suite).to_str()}: \"${text}\""], ok: Bool.True, message: "Suite now has ${List.len(next_suite).to_str()} case(s)." }, line)
    }
}

## Arcade campaign: three seeded-order rounds of broken starter patterns.
## The suite is locked, every run-suite spends a try, hints and in-round
## reset spend a try too, and later laps add cases and cut tries. Seed
## rotates which round comes first, so replays are not identical.
spec_for : U64, U64, U64 -> ChallengeSpec
spec_for = |seed, step, lap| {
    content = (seed + step) % 3
    base =
        if content == 0 {
            {
                label: "email",
                pattern: "^\\w+@\\w+$",
                text: "sam@mail.com",
                suite: [
                    { text: "sam@mail.com", want: Bool.True },
                    { text: "sam@mail", want: Bool.False },
                    { text: "sam.mail.com", want: Bool.False },
                    { text: "@mail.com", want: Bool.False },
                ],
                hint_one: "Hint: anchor both ends, and require a dot plus the domain ending after the @.",
                hint_two: "Hint: shape is word characters, @, word characters, an escaped dot, then the ending - anchored ^ to $.",
            }
        } else if content == 1 {
            {
                label: "hex colour (3 or 6 digits)",
                pattern: "^#[0-9a-f]+$",
                text: "#a1b2c3",
                suite: [
                    { text: "#a1b2c3", want: Bool.True },
                    { text: "#abc", want: Bool.True },
                    { text: "#abcd", want: Bool.False },
                    { text: "#ggg", want: Bool.False },
                    { text: "a1b2c3", want: Bool.False },
                ],
                hint_one: "Hint: only two lengths are legal - use alternation for exactly 3 or exactly 6 hex digits.",
                hint_two: "Hint: group the two lengths with (?:...|...) and {3} / {6} counts after the #, anchored.",
            }
        } else {
            {
                label: "slug (words joined by single hyphens)",
                pattern: "^[a-z-]+$",
                text: "hello-world",
                suite: [
                    { text: "hello-world", want: Bool.True },
                    { text: "hello", want: Bool.True },
                    { text: "hello--world", want: Bool.False },
                    { text: "-hello", want: Bool.False },
                    { text: "hello-", want: Bool.False },
                    { text: "Hello", want: Bool.False },
                ],
                hint_one: "Hint: a hyphen may only sit between two word chunks - never leading, trailing or doubled.",
                hint_two: "Hint: one lowercase chunk, then zero or more hyphen-plus-chunk groups, anchored.",
            }
        }
    ## Later laps change what passes, not just the try count, so a
    ## memorised earlier-lap pattern fails: lap 2 admits plus/dot local
    ## parts, uppercase hex and digits in slugs; lap 3 admits subdomains,
    ## 8-digit hex and underscore slug joins; lap 4+ demands both twists.
    extra =
        if lap == 0 {
            []
        } else if lap == 1 {
            if content == 0 {
                [{ text: "a.b@mail.com", want: Bool.False }, { text: "sam@mail.com.evil", want: Bool.False }]
            } else if content == 1 {
                [{ text: "#ABC", want: Bool.False }, { text: "#a1b2c34", want: Bool.False }]
            } else {
                [{ text: "a-b-c", want: Bool.True }, { text: "hello_world", want: Bool.False }]
            }
        } else if lap == 2 {
            if content == 0 {
                [{ text: "sam+tag@mail.com", want: Bool.True }, { text: "a.b@mail.com", want: Bool.True }, { text: "sam@mail.com.evil", want: Bool.False }]
            } else if content == 1 {
                [{ text: "#ABC", want: Bool.True }, { text: "#ABCDEF", want: Bool.True }, { text: "#a1b2c34", want: Bool.False }]
            } else {
                [{ text: "hello2-world", want: Bool.True }, { text: "2hello", want: Bool.False }, { text: "hello_world", want: Bool.False }]
            }
        } else if lap == 3 {
            if content == 0 {
                [{ text: "sam@sub.mail.com", want: Bool.True }, { text: "sam@mail.com.evil", want: Bool.False }, { text: "sam+tag@mail.com", want: Bool.False }]
            } else if content == 1 {
                [{ text: "#a1b2c3d4", want: Bool.True }, { text: "#a1b2c34", want: Bool.False }, { text: "#ABC", want: Bool.False }]
            } else {
                [{ text: "hello_world", want: Bool.True }, { text: "hello__world", want: Bool.False }, { text: "_hello", want: Bool.False }]
            }
        } else if content == 0 {
            [{ text: "sam+tag@sub.mail.com", want: Bool.True }, { text: "a.b@mail.com", want: Bool.True }, { text: "sam@mail.com.evil", want: Bool.False }, { text: "sam..tag@mail.com", want: Bool.False }]
        } else if content == 1 {
            [{ text: "#ABC", want: Bool.True }, { text: "#A1B2C3D4", want: Bool.True }, { text: "#a1b2c34", want: Bool.False }, { text: "#abcd", want: Bool.False }]
        } else {
            [{ text: "hello2_world", want: Bool.True }, { text: "hello__world", want: Bool.False }, { text: "2hello", want: Bool.False }, { text: "hello-", want: Bool.False }]
        }
    lap_note = if lap == 0 { "" } else { " lap ${(lap + 1).to_str()}" }
    hint_one =
        if lap == 0 {
            base.hint_one
        } else if lap == 1 {
            if content == 0 { "Hint: this lap also rejects dotted local parts and anything trailing after the ending." } else if content == 1 { "Hint: this lap is lowercase-only and rejects 7 digits - exactly 3 or 6." } else { "Hint: this lap allows several hyphen joins but never underscores." }
        } else if lap == 2 {
            if content == 0 { "Hint: this lap admits plus tags and dotted local parts, but nothing trailing after the ending." } else if content == 1 { "Hint: this lap admits uppercase hex too - still exactly 3 or 6 digits." } else { "Hint: this lap admits digits inside chunks, but a slug still starts with a letter and never uses underscores." }
        } else if lap == 3 {
            if content == 0 { "Hint: this lap admits subdomains before the ending, but plus tags are out again." } else if content == 1 { "Hint: this lap admits 8-digit hex as a third length, lowercase only." } else { "Hint: this lap admits single underscores as joins too - never leading or doubled." }
        } else if content == 0 {
            "Hint: this lap admits plus/dot local parts and subdomains together; doubled dots and trailing junk still fail."
        } else if content == 1 {
            "Hint: this lap admits uppercase hex at 3, 6 or 8 digits - no other length."
        } else {
            "Hint: this lap admits digits and single underscore or hyphen joins; it still starts with a letter."
        }
    hint_two =
        if lap == 0 {
            base.hint_two
        } else if lap == 1 {
            if content == 0 { "Hint: plain word characters, @, word characters, escaped dot, ending - anchored, nothing after." } else if content == 1 { "Hint: (?:[0-9a-f]{3}|[0-9a-f]{6}) after the #, anchored." } else { "Hint: lowercase chunks joined by single hyphens, anchored." }
        } else if lap == 2 {
            if content == 0 { "Hint: local part is word chunks joined by single + or . separators, then @ and the anchored ending." } else if content == 1 { "Hint: widen the class to [0-9a-fA-F] inside the {3} / {6} alternation." } else { "Hint: first chunk starts [a-z] then may carry digits; hyphen joins follow." }
        } else if lap == 3 {
            if content == 0 { "Hint: domain is word chunks joined by dots and must still end with the ending, anchored." } else if content == 1 { "Hint: add a {8} branch to the (?:...|...) length alternation." } else { "Hint: joins are single [-_] separators between lowercase chunks." }
        } else if content == 0 {
            "Hint: separator-joined local chunks, @, dot-joined domain chunks ending in the ending - anchored."
        } else if content == 1 {
            "Hint: [0-9a-fA-F] with a {3} / {6} / {8} alternation after the #, anchored."
        } else {
            "Hint: letter-led alphanumeric chunks joined by single [-_] separators, anchored."
        }
    { ..base, label: "Challenge ${(step + 1).to_str()}/3${lap_note}: ${base.label}", suite: List.concat(base.suite, extra), hint_one, hint_two }
}

round_spec : Model -> ChallengeSpec
round_spec = |model| spec_for(model.game_seed, model.game_step, model.game_lap)

start_round : Model, Str -> Model
start_round = |model, note| {
    spec = round_spec(model)
    bump_ws(
        {
            ..model,
            game_phase: Playing,
            round_started: Bool.True,
            wb_kind: RegexPat,
            wb_pattern: spec.pattern,
            wb_text: spec.text,
            suite: spec.suite,
            lines: ["${spec.label}", "Starter pattern: ${spec.pattern}", "Goal: pass all ${List.len(spec.suite).to_str()} cases. Fix it with set-pattern, then run-suite.", "Danger: ${model.attempts_left.to_str()} tries; run-suite, hint and reset each spend one."],
            ok: Bool.True,
            message: "${spec.label}: starter pattern loaded with ${List.len(spec.suite).to_str()} suite cases. ${note}",
        },
        "challenge",
    )
}

challenge : Model -> Model
challenge = |model| match model.game_phase {
    Playing => Commands.fail(model, "Round already in play - challenge cannot skip it. Win it, lose it, or quit to pause (tries are kept).")
    Won => next_round(model)
    Lost => retry_lost(model)
    NoGame =>
        if model.round_started and model.attempts_left == 0 {
            retry_lost(model)
        } else if model.round_started {
            start_round(model, "Resumed: starter restored, ${model.attempts_left.to_str()} tries and ${model.hints_used.to_str()} hint(s) kept - no refund.")
        } else {
            fresh = { ..model, attempts_left: max_attempts(model.game_step, model.game_lap), hints_used: 0, campaign_score: if model.game_step == 0 { 0 } else { model.campaign_score } }
            start_round(fresh, "Suite and one-shot tools lock until the round ends.")
        }
}

next_round : Model -> Model
next_round = |model| {
    if model.game_phase != Won {
        Commands.fail(model, "next only works after a win - finish this round first (no skipping).")
    } else if model.game_step < 2 {
        step = model.game_step + 1
        start_round({ ..model, game_step: step, attempts_left: max_attempts(step, model.game_lap), hints_used: 0 }, "Harder round: fewer tries.")
    } else {
        lap = if model.game_lap >= 999 { 999 } else { model.game_lap + 1 }
        start_round({ ..model, game_step: 0, game_lap: lap, attempts_left: max_attempts(0, lap), hints_used: 0, campaign_score: 0 }, "New lap: extra suite cases and fewer tries. Campaign score reset, total kept.")
    }
}

## Pay a point cost from score first; anything unpaid becomes debt that
## the next win pays off, so hints and retries are never free at score 0
## and the debt survives reset, quit and retry.
pay_cost : Model, U64 -> Model
pay_cost = |model, amount| {
    if model.score >= amount {
        { ..model, score: model.score - amount, campaign_score: RocNum.sub_floor(model.campaign_score, amount) }
    } else {
        { ..model, score: 0, campaign_score: 0, debt: model.debt + (amount - model.score) }
    }
}

retry_lost : Model -> Model
retry_lost = |model| {
    paid = pay_cost(model, 50)
    charged = { ..paid, attempts_left: max_attempts(model.game_step, model.game_lap) }
    start_round(charged, "Retry after a loss: 50 points charged (debt ${charged.debt.to_str()}), tries restored, used hints stay used.")
}

give_hint : Model -> Model
give_hint = |model| {
    if model.game_phase != Playing {
        Commands.fail(model, "hint only works during a round - enter challenge first.")
    } else if model.hints_used >= 2 {
        Commands.fail(model, "Both hints already used this round - no charge. Trust the suite failures.")
    } else if model.attempts_left <= 1 {
        Commands.fail(model, "Only 1 try left - a hint would spend it, so it is locked. Run the suite or quit to pause.")
    } else {
        spec = round_spec(model)
        text = if model.hints_used == 0 { spec.hint_one } else { spec.hint_two }
        left = model.attempts_left - 1
        paid = pay_cost(model, 15)
        bump_ws({ ..paid, attempts_left: left, hints_used: model.hints_used + 1, lines: [text, "Hint cost: 1 try and 15 points (debt ${paid.debt.to_str()}). Tries left: ${left.to_str()}."], ok: Bool.True, message: "${text} Tries left: ${left.to_str()}." }, "hint")
    }
}

quit_game : Model -> Model
quit_game = |model| match model.game_phase {
    NoGame => if model.round_started { Commands.fail(model, "Round is already paused - enter challenge to resume it; tries, hints and debt are kept.") } else { Commands.fail(model, "No round to quit - enter challenge to start one.") }
    Playing => bump_ws({ ..model, game_phase: NoGame, lines: ["Round paused."], ok: Bool.True, message: "Paused. challenge resumes this round with ${model.attempts_left.to_str()} tries, ${model.hints_used.to_str()} hint(s) and debt ${model.debt.to_str()} kept; the starter is restored and tools stay locked while paused." }, "quit")
    Won => {
        advanced =
            if model.game_step < 2 {
                { ..model, game_step: model.game_step + 1 }
            } else {
                { ..model, game_step: 0, game_lap: if model.game_lap >= 999 { 999 } else { model.game_lap + 1 } }
            }
        bump_ws({ ..advanced, game_phase: NoGame, round_started: Bool.False, attempts_left: 0, hints_used: 0, lines: ["Progress banked."], ok: Bool.True, message: "Progress banked at score ${model.score.to_str()}. challenge starts the next round - the won round cannot be farmed." }, "quit")
    }
    Lost => bump_ws({ ..model, game_phase: NoGame, lines: ["Round abandoned after a loss."], ok: Bool.True, message: "Abandoned. challenge retries this round and charges the 50-point loss penalty then (as debt if unpaid); used hints stay used and tools stay locked." }, "quit")
}

run_suite_game : Model -> Model
run_suite_game = |model| match parse(model.wb_pattern) {
    Err(problem) => Commands.fail(model, problem_message("Pattern", problem))
    Ok(parsed) => {
        prog = assemble(parsed.node)
        slots = 2 * (parsed.groups + 1)
        results = List.map(model.suite, |tc| {
            matched = match run(prog, Str.to_utf8(tc.text), 0, slots) { Ok(_) => Bool.True, Err(_) => Bool.False }
            pass = matched == tc.want
            tag = if pass { "PASS" } else { "FAIL" }
            exp_str = if tc.want { "match" } else { "no-match" }
            { line: "${tag} [${exp_str}]: \"${tc.text}\"", pass }
        })
        passed = List.count_if(results, |r| r.pass)
        total = List.len(results)
        all_ok = passed == total
        left = RocNum.sub_floor(model.attempts_left, 1)
        gain = if all_ok { 100 + 25 * left } else { 0 }
        debt_paid = if gain < model.debt { gain } else { model.debt }
        net_gain = gain - debt_paid
        new_score = model.score + net_gain
        new_campaign = model.campaign_score + net_gain
        new_debt = model.debt - debt_paid
        phase = if all_ok { Won } else if left == 0 { Lost } else { Playing }
        debt_note = if debt_paid > 0 { " (${debt_paid.to_str()} paid hint/retry debt; debt left ${new_debt.to_str()})" } else { "" }
        verdict =
            if all_ok {
                if model.game_step == 2 { "Campaign complete! +${net_gain.to_str()} points${debt_note}. Grade ${grade_of(new_campaign)}. Enter next for a harder lap or quit to bank progress." } else { "Round won! +${net_gain.to_str()} points${debt_note}. Enter next for the harder round." }
            } else if left == 0 {
                "Round lost - no tries left. reset retries for 50 points (debt if unpaid), or quit and pay the penalty on return."
            } else {
                "Not yet: ${left.to_str()} tries left. Each run-suite spends one."
            }
        out = List.concat(List.map(results, |r| r.line), ["Suite: ${passed.to_str()}/${total.to_str()} passed", verdict, "Score: ${new_score.to_str()} (campaign ${new_campaign.to_str()})"])
        bump_ws({ ..model, game_phase: phase, attempts_left: left, score: new_score, campaign_score: new_campaign, debt: new_debt, lines: out, ok: all_ok, message: verdict }, "run-suite")
    }
}

run_suite : Model, List(Str) -> Model
run_suite = |model, words| {
    if List.len(words) != 1 {
        Commands.fail(model, "Enter run-suite on its own.")
    } else if paused(model) {
        locked_fail(model, "run-suite")
    } else if model.game_phase == Playing {
        run_suite_game(model)
    } else if model.game_phase == Won or model.game_phase == Lost {
        Commands.fail(model, "Round already decided and banked - re-running cannot farm score. Enter next, reset or quit.")
    } else if List.is_empty(model.suite) {
        Commands.fail(model, "Add test cases first with expect-match or expect-no-match.")
    } else {
        match model.wb_kind {
            NoPat => Commands.fail(model, "Set a pattern first with set-pattern <regex> or set-glob <glob>.")
            RegexPat => match parse(model.wb_pattern) {
                Err(problem) => Commands.fail(model, problem_message("Pattern", problem))
                Ok(parsed) => {
                    prog = assemble(parsed.node)
                    slots = 2 * (parsed.groups + 1)
                    results = List.map(model.suite, |tc| {
                        matched = match run(prog, Str.to_utf8(tc.text), 0, slots) { Ok(_) => Bool.True, Err(_) => Bool.False }
                        pass = matched == tc.want
                        tag = if pass { "PASS" } else { "FAIL" }
                        exp_str = if tc.want { "match" } else { "no-match" }
                        { line: "${tag} [${exp_str}]: \"${tc.text}\"", pass }
                    })
                    passed = List.count_if(results, |r| r.pass)
                    total = List.len(results)
                    all_ok = passed == total
                    out = List.append(List.map(results, |r| r.line), "Suite: ${passed.to_str()}/${total.to_str()} passed")
                    bump_ws({ ..model, lines: out, ok: all_ok, message: if all_ok { "All ${total.to_str()} suite cases passed." } else { "Suite failed: ${passed.to_str()}/${total.to_str()} passed." } }, "run-suite")
                }
            }
            GlobPat => match glob_node(model.wb_pattern) {
                Err(problem) => Commands.fail(model, problem_message("Glob", problem))
                Ok(node) => {
                    prog = assemble(node)
                    results = List.map(model.suite, |tc| {
                        matched = globbed(prog, tc.text)
                        pass = matched == tc.want
                        tag = if pass { "PASS" } else { "FAIL" }
                        exp_str = if tc.want { "match" } else { "no-match" }
                        { line: "${tag} [${exp_str}]: \"${tc.text}\"", pass }
                    })
                    passed = List.count_if(results, |r| r.pass)
                    total = List.len(results)
                    all_ok = passed == total
                    out = List.append(List.map(results, |r| r.line), "Suite: ${passed.to_str()}/${total.to_str()} passed")
                    bump_ws({ ..model, lines: out, ok: all_ok, message: if all_ok { "All ${total.to_str()} suite cases passed." } else { "Suite failed: ${passed.to_str()}/${total.to_str()} passed." } }, "run-suite")
                }
            }
        }
    }
}

save_preset : Model, List(Str) -> Model
save_preset = |model, words| {
    pname = Commands.arg(words, 1)
    saved_cmd = if model.wb_pattern != "" {
        match model.wb_kind {
            GlobPat => "set-glob ${model.wb_pattern}"
            _ => "set-pattern ${model.wb_pattern}"
        }
    } else {
        model.command
    }
    if List.len(words) != 2 or !is_valid_name(pname) {
        Commands.fail(model, "Use save <name> with 1 to 40 letters, digits, -, _ or ..")
    } else if saved_cmd == "" {
        Commands.fail(model, "Run a match, glob, explain or set-pattern command before saving a preset.")
    } else if !List.any(model.presets, |p| p.name == pname) and List.len(model.presets) >= max_presets {
        Commands.fail(model, "At most 16 presets can be saved. Use unsave <name> first.")
    } else {
        presets = if List.any(model.presets, |p| p.name == pname) {
            List.map(model.presets, |p| if p.name == pname { { name: pname, command: saved_cmd } } else { p })
        } else {
            List.append(model.presets, { name: pname, command: saved_cmd })
        }
        bump_ws({ ..model, presets, ok: Bool.True, message: "Saved preset '${pname}'." }, "save ${pname}")
    }
}

load_preset : Model, List(Str), U64 -> Model
load_preset = |model, words, depth| {
    pname = Commands.arg(words, 1)
    if List.len(words) != 2 {
        Commands.fail(model, "Use load <name> to load a saved preset.")
    } else if depth > 0 {
        Commands.fail(model, "Nested load is not allowed.")
    } else {
        match List.find_first(model.presets, |p| p.name == pname) {
            Err(_) => Commands.fail(model, "No saved preset named '${pname}'.")
            Ok(found) => {
                head = first_word(found.command).word
                if head != "match" and head != "glob" and head != "explain" and head != "set-pattern" and head != "set-glob" {
                    Commands.fail(model, "Preset '${pname}' is not a pattern command and will not be replayed.")
                } else {
                    replayed = run_raw(model, found.command, depth + 1)
                    if replayed.ok { { ..replayed, message: "Loaded preset '${pname}': ${replayed.message}" } } else { replayed }
                }
            }
        }
    }
}

list_presets : Model, List(Str) -> Model
list_presets = |model, words| {
    if List.len(words) != 1 {
        Commands.fail(model, "Enter presets on its own.")
    } else if List.is_empty(model.presets) {
        { ..model, lines: ["No saved presets."], ok: Bool.True, message: "No saved presets yet. Use save <name>." }
    } else {
        rows = List.map(model.presets, |p| "${p.name}: ${p.command}")
        { ..model, lines: rows, ok: Bool.True, message: "Listing ${List.len(model.presets).to_str()} saved preset(s)." }
    }
}

unsave_preset : Model, List(Str) -> Model
unsave_preset = |model, words| {
    pname = Commands.arg(words, 1)
    if List.len(words) != 2 {
        Commands.fail(model, "Use unsave <name> to remove a preset.")
    } else if !List.any(model.presets, |p| p.name == pname) {
        Commands.fail(model, "No saved preset named '${pname}'.")
    } else {
        next_presets = List.keep_if(model.presets, |p| p.name != pname)
        bump_ws({ ..model, presets: next_presets, ok: Bool.True, message: "Removed preset '${pname}'." }, "unsave ${pname}")
    }
}

show_history : Model, List(Str) -> Model
show_history = |model, words| {
    if List.len(words) != 1 {
        Commands.fail(model, "Enter history on its own.")
    } else {
        hist = effective_history(model)
        if List.is_empty(hist) {
            { ..model, lines: ["No command history yet."], ok: Bool.True, message: "No commands recorded yet." }
        } else {
            rows = List.map_with_index(hist, |entry, i| "${(i + 1).to_str()}. ${entry}")
            { ..model, lines: rows, ok: Bool.True, message: "Showing ${List.len(hist).to_str()} history entries." }
        }
    }
}

problem_message : Str, Problem -> Str
problem_message = |kind, problem| "${kind} problem at character ${(problem.at + 1).to_str()}: ${problem.why}"

## At most 30 explanation lines, so one pattern cannot flood the panel.
capped : List(Str) -> List(Str)
capped = |rows| {
    count = List.len(rows)
    if count <= 30 {
        rows
    } else {
        List.append(List.take_first(rows, 29), "... and ${(count - 29).to_str()} more lines")
    }
}

# ---- Byte sets --------------------------------------------------------------

digit : Class
digit = { ranges: [{ lo: 48, hi: 57 }], negate: Bool.False }

word : Class
word = { ranges: [{ lo: 48, hi: 57 }, { lo: 65, hi: 90 }, { lo: 95, hi: 95 }, { lo: 97, hi: 122 }], negate: Bool.False }

space : Class
space = { ranges: [{ lo: 9, hi: 13 }, { lo: 32, hi: 32 }], negate: Bool.False }

dot : Class
dot = { ranges: [{ lo: 10, hi: 10 }], negate: Bool.True }

any_byte : Class
any_byte = { ranges: [{ lo: 0, hi: 255 }], negate: Bool.False }

not_slash : Class
not_slash = { ranges: [{ lo: 47, hi: 47 }], negate: Bool.True }

flip : Class -> Class
flip = |class| { ..class, negate: !class.negate }

test_class : Class, U8 -> Bool
test_class = |class, b| List.any(class.ranges, |r| b >= r.lo and b <= r.hi) != class.negate

is_word : U8 -> Bool
is_word = |b| test_class(word, b)

is_alnum : U8 -> Bool
is_alnum = |b| (b >= 48 and b <= 57) or (b >= 65 and b <= 90) or (b >= 97 and b <= 122)

byte : List(U8), U64 -> U8
byte = |bytes, at| List.get(bytes, at) ?? 0

## True when `at` is inside `bytes` and holds `b`.
is_at : List(U8), U64, U8 -> Bool
is_at = |bytes, at, b| at < List.len(bytes) and byte(bytes, at) == b

show_byte : U8 -> Str
show_byte = |b| Str.from_utf8_lossy([b])

# ---- Regular expression parser ----------------------------------------------

forever : U64
forever = 1000000

max_steps : U64
max_steps = 2000

parse : Str -> Try({ node : Node, groups : U64 }, Problem)
parse = |pattern| {
    bytes = Str.to_utf8(pattern)
    parsed = parse_alt(bytes, 0, 0, 0)?
    if parsed.at < List.len(bytes) {
        Err({ at: parsed.at, why: "This ) has no matching (." })
    } else if size(parsed.node) > max_steps {
        Err({ at: 0, why: "The pattern expands to more than ${max_steps.to_str()} steps. Use smaller repeat counts." })
    } else {
        Ok({ node: parsed.node, groups: parsed.groups })
    }
}

parse_alt : List(U8), U64, U64, U64 -> Try(Parsed, Problem)
parse_alt = |bytes, at, groups, depth| {
    first = parse_concat(bytes, at, groups, depth, [])?
    more_choices(bytes, first, [first.node], depth)
}

more_choices : List(U8), Parsed, List(Node), U64 -> Try(Parsed, Problem)
more_choices = |bytes, last, choices, depth| {
    if is_at(bytes, last.at, 124) {
        next = parse_concat(bytes, last.at + 1, last.groups, depth, [])?
        more_choices(bytes, next, List.append(choices, next.node), depth)
    } else if List.len(choices) == 1 {
        Ok(last)
    } else {
        Ok({ node: Alt(choices), at: last.at, groups: last.groups })
    }
}

joined : List(Node) -> Node
joined = |items| {
    if List.len(items) == 0 {
        Empty
    } else if List.len(items) == 1 {
        List.first(items) ?? Empty
    } else {
        Concat(items)
    }
}

parse_concat : List(U8), U64, U64, U64, List(Node) -> Try(Parsed, Problem)
parse_concat = |bytes, at, groups, depth, items| {
    if at >= List.len(bytes) or byte(bytes, at) == 124 or byte(bytes, at) == 41 {
        Ok({ node: joined(items), at, groups })
    } else {
        atom = parse_atom(bytes, at, groups, depth)?
        repeated = parse_repeat(bytes, atom)?
        parse_concat(bytes, repeated.at, repeated.groups, depth, List.append(items, repeated.node))
    }
}

parse_atom : List(U8), U64, U64, U64 -> Try(Parsed, Problem)
parse_atom = |bytes, at, groups, depth| {
    b = byte(bytes, at)
    if b == 40 {
        parse_group(bytes, at, groups, depth)
    } else if b == 91 {
        parse_class(bytes, at, groups)
    } else if b == 46 {
        Ok({ node: OneOf(dot, "any character except a line break"), at: at + 1, groups })
    } else if b == 94 {
        Ok({ node: Start, at: at + 1, groups })
    } else if b == 36 {
        Ok({ node: End, at: at + 1, groups })
    } else if b == 92 {
        parse_escape(bytes, at, groups)
    } else if is_quantifier(b) {
        Err({ at, why: "Nothing comes before ${show_byte(b)} for it to repeat." })
    } else {
        Ok({ node: Lit(b), at: at + 1, groups })
    }
}

is_quantifier : U8 -> Bool
is_quantifier = |b| b == 42 or b == 43 or b == 63 or b == 123

parse_group : List(U8), U64, U64, U64 -> Try(Parsed, Problem)
parse_group = |bytes, at, groups, depth| {
    if depth >= 20 {
        Err({ at, why: "Groups nest more than 20 deep." })
    } else if is_at(bytes, at + 1, 63) {
        if is_at(bytes, at + 2, 58) {
            inner = parse_alt(bytes, at + 3, groups, depth + 1)?
            close_group(bytes, at, inner, 0)
        } else {
            Err({ at: at + 1, why: "Only (?: groups are supported after (?." })
        }
    } else if groups >= 9 {
        Err({ at, why: "Use at most 9 capturing groups." })
    } else {
        inner = parse_alt(bytes, at + 1, groups + 1, depth + 1)?
        close_group(bytes, at, inner, groups + 1)
    }
}

close_group : List(U8), U64, Parsed, U64 -> Try(Parsed, Problem)
close_group = |bytes, open_at, inner, number| {
    if is_at(bytes, inner.at, 41) {
        Ok({ node: Group(number, inner.node), at: inner.at + 1, groups: inner.groups })
    } else {
        Err({ at: open_at, why: "This ( is never closed." })
    }
}

parse_escape : List(U8), U64, U64 -> Try(Parsed, Problem)
parse_escape = |bytes, at, groups| {
    if at + 1 >= List.len(bytes) {
        Err({ at, why: "The pattern ends with a lone \\." })
    } else {
        e = byte(bytes, at + 1)
        match escape_node(e) {
            Ok(node) => Ok({ node, at: at + 2, groups })
            Err(_) => Err({ at, why: "\\${show_byte(e)} is not a supported escape." })
        }
    }
}

escape_node : U8 -> Try(Node, [Unknown])
escape_node = |e| {
    if e == 100 {
        Ok(OneOf(digit, "a digit (0-9)"))
    } else if e == 68 {
        Ok(OneOf(flip(digit), "any character that is not a digit"))
    } else if e == 119 {
        Ok(OneOf(word, "a word character (letter, digit or _)"))
    } else if e == 87 {
        Ok(OneOf(flip(word), "any character that is not a word character"))
    } else if e == 115 {
        Ok(OneOf(space, "a space character (space, tab or line break)"))
    } else if e == 83 {
        Ok(OneOf(flip(space), "any character that is not a space character"))
    } else if e == 98 {
        Ok(Edge(Bool.True))
    } else if e == 66 {
        Ok(Edge(Bool.False))
    } else if e == 110 {
        Ok(Lit(10))
    } else if e == 116 {
        Ok(Lit(9))
    } else if e == 114 {
        Ok(Lit(13))
    } else if is_alnum(e) {
        Err(Unknown)
    } else {
        Ok(Lit(e))
    }
}

parse_class : List(U8), U64, U64 -> Try(Parsed, Problem)
parse_class = |bytes, at, groups| {
    negate = is_at(bytes, at + 1, 94)
    first = if negate { at + 2 } else { at + 1 }
    if is_at(bytes, first, 93) {
        Err({ at, why: "Put at least one character between [ and ]." })
    } else {
        items = class_items(bytes, first, at, [])?
        source = Str.from_utf8_lossy(List.sublist(bytes, { start: at, len: items.next - at }))
        words = if negate { "one character not listed in ${source}" } else { "one character from ${source}" }
        Ok({ node: OneOf({ ranges: items.ranges, negate }, words), at: items.next, groups })
    }
}

## The members of a [ ] class up to and past its closing ].
class_items : List(U8), U64, U64, List(ByteSpan) -> Try({ ranges : List(ByteSpan), next : U64 }, Problem)
class_items = |bytes, at, open_at, ranges| {
    if at >= List.len(bytes) {
        Err({ at: open_at, why: "This [ is never closed." })
    } else if byte(bytes, at) == 93 {
        Ok({ ranges, next: at + 1 })
    } else {
        low = class_char(bytes, at, open_at)?
        match low.item {
            Shorthand(more) => class_items(bytes, low.next, open_at, List.concat(ranges, more))
            Single(lo) =>
                if is_at(bytes, low.next, 45) and low.next + 1 < List.len(bytes) and byte(bytes, low.next + 1) != 93 {
                    high = class_char(bytes, low.next + 1, open_at)?
                    match high.item {
                        Shorthand(_) => Err({ at: low.next + 1, why: "A range cannot end with \\d, \\w or \\s." })
                        Single(hi) =>
                            if hi < lo {
                                Err({ at, why: "The range ${show_byte(lo)}-${show_byte(hi)} goes backwards." })
                            } else {
                                class_items(bytes, high.next, open_at, List.append(ranges, { lo, hi }))
                            }
                    }
                } else {
                    class_items(bytes, low.next, open_at, List.append(ranges, { lo, hi: lo }))
                }
        }
    }
}

class_char : List(U8), U64, U64 -> Try({ item : [Single(U8), Shorthand(List(ByteSpan))], next : U64 }, Problem)
class_char = |bytes, at, open_at| {
    b = byte(bytes, at)
    if b != 92 {
        Ok({ item: Single(b), next: at + 1 })
    } else if at + 1 >= List.len(bytes) {
        Err({ at: open_at, why: "This [ is never closed." })
    } else {
        e = byte(bytes, at + 1)
        if e == 100 {
            Ok({ item: Shorthand(digit.ranges), next: at + 2 })
        } else if e == 119 {
            Ok({ item: Shorthand(word.ranges), next: at + 2 })
        } else if e == 115 {
            Ok({ item: Shorthand(space.ranges), next: at + 2 })
        } else if e == 110 {
            Ok({ item: Single(10), next: at + 2 })
        } else if e == 116 {
            Ok({ item: Single(9), next: at + 2 })
        } else if e == 114 {
            Ok({ item: Single(13), next: at + 2 })
        } else if is_alnum(e) {
            Err({ at, why: "\\${show_byte(e)} is not supported inside [ ]." })
        } else {
            Ok({ item: Single(e), next: at + 2 })
        }
    }
}

parse_repeat : List(U8), Parsed -> Try(Parsed, Problem)
parse_repeat = |bytes, atom| {
    at = atom.at
    if at >= List.len(bytes) {
        Ok(atom)
    } else {
        b = byte(bytes, at)
        if b == 42 {
            with_repeat(bytes, atom, at, at + 1, 0, forever)
        } else if b == 43 {
            with_repeat(bytes, atom, at, at + 1, 1, forever)
        } else if b == 63 {
            with_repeat(bytes, atom, at, at + 1, 0, 1)
        } else if b == 123 {
            counts = parse_counts(bytes, at)?
            with_repeat(bytes, atom, at, counts.next, counts.min, counts.max)
        } else {
            Ok(atom)
        }
    }
}

repeatable : Node -> Bool
repeatable = |node| match node {
    Start => Bool.False
    End => Bool.False
    Edge(_) => Bool.False
    _ => Bool.True
}

with_repeat : List(U8), Parsed, U64, U64, U64, U64 -> Try(Parsed, Problem)
with_repeat = |bytes, atom, op_at, at, min, max| {
    lazy = is_at(bytes, at, 63)
    next = if lazy { at + 1 } else { at }
    if !repeatable(atom.node) {
        Err({ at: op_at, why: "Nothing comes before ${show_byte(byte(bytes, op_at))} that can repeat." })
    } else if next < List.len(bytes) and is_quantifier(byte(bytes, next)) {
        Err({ at: next, why: "Two repeats in a row. Wrap the first in (?: ) to repeat it again." })
    } else {
        Ok({ node: Repeat(atom.node, min, max, !lazy), at: next, groups: atom.groups })
    }
}

## A {n}, {n,} or {n,m} count starting at the {.
parse_counts : List(U8), U64 -> Try({ min : U64, max : U64, next : U64 }, Problem)
parse_counts = |bytes, at| {
    bad = Err({ at, why: "Write a repeat count like {2}, {2,} or {2,5}." })
    low = digits(bytes, at + 1, 0, 0)
    if low.count == 0 {
        bad
    } else if is_at(bytes, low.next, 125) {
        check_counts(at, low.value, low.value, low.next + 1)
    } else if is_at(bytes, low.next, 44) {
        high = digits(bytes, low.next + 1, 0, 0)
        if !is_at(bytes, high.next, 125) {
            bad
        } else if high.count == 0 {
            check_counts(at, low.value, forever, high.next + 1)
        } else {
            check_counts(at, low.value, high.value, high.next + 1)
        }
    } else {
        bad
    }
}

check_counts : U64, U64, U64, U64 -> Try({ min : U64, max : U64, next : U64 }, Problem)
check_counts = |at, min, max, next| {
    if min > 100 or (max != forever and max > 100) {
        Err({ at, why: "Repeat counts go up to 100." })
    } else if max < min {
        Err({ at, why: "The count {${min.to_str()},${max.to_str()}} goes backwards." })
    } else {
        Ok({ min, max, next })
    }
}

digits : List(U8), U64, U64, U64 -> { value : U64, next : U64, count : U64 }
digits = |bytes, at, value, count| {
    b = byte(bytes, at)
    if at < List.len(bytes) and b >= 48 and b <= 57 and count < 4 {
        digits(bytes, at + 1, value * 10 + (b - 48).to_u64(), count + 1)
    } else {
        { value, next: at, count }
    }
}

## Program size, capped so nested counts cannot overflow.
size : Node -> U64
size = |node| match node {
    Empty => 0
    Lit(_) => 1
    OneOf(_, _) => 1
    Start => 1
    End => 1
    Edge(_) => 1
    Group(number, inner) => cap(size(inner) + (if number == 0 { 0 } else { 2 }))
    Concat(items) => List.fold(items, 0, |total, item| cap(total + size(item)))
    Alt(choices) => List.fold(choices, 0, |total, choice| cap(total + size(choice) + 2))
    Repeat(inner, min, max, _) => {
        one = size(inner)
        if max == forever { cap(min * one + one + 2) } else { cap(max * one + max - min) }
    }
}

cap : U64 -> U64
cap = |n| if n > 100000 { 100000 } else { n }

# ---- Globs ------------------------------------------------------------------

glob_node : Str -> Try(Node, Problem)
glob_node = |pattern| {
    bytes = Str.to_utf8(pattern)
    parsed = glob_items(bytes, 0, [], Bool.False)?
    Ok(Concat([Start, parsed.node, End]))
}

## Glob pieces up to the end, or inside { } up to the next , or }.
glob_items : List(U8), U64, List(Node), Bool -> Try({ node : Node, at : U64 }, Problem)
glob_items = |bytes, at, items, in_brace| {
    b = byte(bytes, at)
    if at >= List.len(bytes) or (in_brace and (b == 44 or b == 125)) {
        Ok({ node: joined(items), at })
    } else if b == 42 and is_at(bytes, at + 1, 42) {
        if is_at(bytes, at + 2, 47) {
            folders = Repeat(Concat([Repeat(OneOf(any_byte, "any characters"), 0, forever, Bool.True), Lit(47)]), 0, 1, Bool.True)
            glob_items(bytes, at + 3, List.append(items, folders), in_brace)
        } else {
            glob_items(bytes, at + 2, List.append(items, Repeat(OneOf(any_byte, "any characters"), 0, forever, Bool.True)), in_brace)
        }
    } else if b == 42 {
        glob_items(bytes, at + 1, List.append(items, Repeat(OneOf(not_slash, "any characters but /"), 0, forever, Bool.True)), in_brace)
    } else if b == 63 {
        glob_items(bytes, at + 1, List.append(items, OneOf(not_slash, "one character but /")), in_brace)
    } else if b == 91 {
        negate = is_at(bytes, at + 1, 33) or is_at(bytes, at + 1, 94)
        first = if negate { at + 2 } else { at + 1 }
        if is_at(bytes, first, 93) {
            Err({ at, why: "Put at least one character between [ and ]." })
        } else {
            members = class_items(bytes, first, at, [])?
            glob_items(bytes, members.next, List.append(items, OneOf({ ranges: members.ranges, negate }, "a listed character")), in_brace)
        }
    } else if b == 123 {
        if in_brace {
            Err({ at, why: "Braces inside braces are not supported." })
        } else {
            choices = glob_choices(bytes, at + 1, at, [])?
            glob_items(bytes, choices.at, List.append(items, choices.node), in_brace)
        }
    } else if b == 92 {
        if at + 1 >= List.len(bytes) {
            Err({ at, why: "The glob ends with a lone \\." })
        } else {
            glob_items(bytes, at + 2, List.append(items, Lit(byte(bytes, at + 1))), in_brace)
        }
    } else {
        glob_items(bytes, at + 1, List.append(items, Lit(b)), in_brace)
    }
}

glob_choices : List(U8), U64, U64, List(Node) -> Try({ node : Node, at : U64 }, Problem)
glob_choices = |bytes, at, open_at, choices| {
    choice = glob_items(bytes, at, [], Bool.True)?
    all = List.append(choices, choice.node)
    if is_at(bytes, choice.at, 44) {
        glob_choices(bytes, choice.at + 1, open_at, all)
    } else if is_at(bytes, choice.at, 125) {
        Ok({ node: Alt(all), at: choice.at + 1 })
    } else {
        Err({ at: open_at, why: "This { is never closed." })
    }
}

globbed : List(Inst), Str -> Bool
globbed = |prog, path| match run(prog, Str.to_utf8(path), 0, 2) {
    Ok(_) => Bool.True
    Err(_) => Bool.False
}

# ---- Compiler -----------------------------------------------------------------

## Slot 2n and 2n+1 hold where group n starts and ends; group 0 is the match.
assemble : Node -> List(Inst)
assemble = |node| List.append(List.append(compile(node, [Save(0)]), Save(1)), Done)

put : List(a), U64, a -> List(a)
put = |list, at, value| List.set(list, at, value) ?? list

compile : Node, List(Inst) -> List(Inst)
compile = |node, prog| match node {
    Empty => prog
    Lit(b) => List.append(prog, Test({ ranges: [{ lo: b, hi: b }], negate: Bool.False }))
    OneOf(class, _) => List.append(prog, Test(class))
    Start => List.append(prog, AtStart)
    End => List.append(prog, AtEnd)
    Edge(wanted) => List.append(prog, AtEdge(wanted))
    Group(number, inner) =>
        if number == 0 {
            compile(inner, prog)
        } else {
            List.append(compile(inner, List.append(prog, Save(2 * number))), Save(2 * number + 1))
        }
    Concat(items) => List.fold(items, prog, |acc, item| compile(item, acc))
    Alt(choices) => alternate(choices, prog)
    Repeat(inner, min, max, greedy) => repeat(inner, min, max, greedy, prog)
}

## Earlier choices are tried first.
alternate : List(Node), List(Inst) -> List(Inst)
alternate = |choices, prog| {
    if List.len(choices) <= 1 {
        compile(List.first(choices) ?? Empty, prog)
    } else {
        split_at = List.len(prog)
        body = compile(List.first(choices) ?? Empty, List.append(prog, Split(0, 0)))
        jump_at = List.len(body)
        rest = alternate(List.drop_first(choices, 1), List.append(body, Jump(0)))
        put(put(rest, split_at, Split(split_at + 1, jump_at + 1)), jump_at, Jump(List.len(rest)))
    }
}

copies : Node, U64, List(Inst) -> List(Inst)
copies = |inner, count, prog| if count == 0 { prog } else { copies(inner, count - 1, compile(inner, prog)) }

choose : Bool, U64, U64 -> Inst
choose = |greedy, body, skip| if greedy { Split(body, skip) } else { Split(skip, body) }

repeat : Node, U64, U64, Bool, List(Inst) -> List(Inst)
repeat = |inner, min, max, greedy, prog| {
    required = copies(inner, min, prog)
    if max == forever {
        loop_at = List.len(required)
        body = compile(inner, List.append(required, Split(0, 0)))
        put(List.append(body, Jump(loop_at)), loop_at, choose(greedy, loop_at + 1, List.len(body) + 1))
    } else {
        optional(inner, max - min, greedy, required, [])
    }
}

## Each optional copy may skip straight to the end of the repeat.
optional : Node, U64, Bool, List(Inst), List(U64) -> List(Inst)
optional = |inner, left, greedy, prog, splits| {
    if left == 0 {
        end = List.len(prog)
        List.fold(splits, prog, |acc, at| put(acc, at, choose(greedy, at + 1, end)))
    } else {
        at = List.len(prog)
        optional(inner, left - 1, greedy, compile(inner, List.append(prog, Split(0, 0))), List.append(splits, at))
    }
}

# ---- Matcher ------------------------------------------------------------------

unset : U64
unset = 1000000000

## Leftmost match at or after `from`. A backtracking search that never
## repeats an instruction at the same text position, so its work is at most
## the program length times the text length.
run : List(Inst), List(U8), U64, U64 -> Try(List(U64), [NoMatch])
run = |prog, text, from, slots| {
    seen = List.repeat(Bool.False, List.len(prog) * (List.len(text) + 1))
    attempt(prog, text, from, List.repeat(unset, slots), seen)
}

attempt : List(Inst), List(U8), U64, List(U64), List(Bool) -> Try(List(U64), [NoMatch])
attempt = |prog, text, start, caps, seen| {
    if start > List.len(text) {
        Err(NoMatch)
    } else {
        match explore(prog, text, [Visit(0, start)], caps, seen) {
            Found(found) => Ok(found)
            Failed(after) => attempt(prog, text, start + 1, caps, after)
        }
    }
}

explore : List(Inst), List(U8), List(Job), List(U64), List(Bool) -> [Found(List(U64)), Failed(List(Bool))]
explore = |prog, text, stack, caps, seen| match List.last(stack) {
    Err(_) => Failed(seen)
    Ok(Undo(slot, old)) => explore(prog, text, List.drop_last(stack, 1), put(caps, slot, old), seen)
    Ok(Visit(pc, sp)) => {
        rest = List.drop_last(stack, 1)
        key = pc * (List.len(text) + 1) + sp
        if List.get(seen, key) ?? Bool.True {
            explore(prog, text, rest, caps, seen)
        } else {
            marked = put(seen, key, Bool.True)
            match List.get(prog, pc) ?? Fail {
                Test(class) =>
                    if sp < List.len(text) and test_class(class, byte(text, sp)) {
                        explore(prog, text, List.append(rest, Visit(pc + 1, sp + 1)), caps, marked)
                    } else {
                        explore(prog, text, rest, caps, marked)
                    }
                Split(first, second) => explore(prog, text, List.append(List.append(rest, Visit(second, sp)), Visit(first, sp)), caps, marked)
                Jump(target) => explore(prog, text, List.append(rest, Visit(target, sp)), caps, marked)
                Save(slot) => explore(prog, text, List.append(List.append(rest, Undo(slot, List.get(caps, slot) ?? unset)), Visit(pc + 1, sp)), put(caps, slot, sp), marked)
                AtStart =>
                    if sp == 0 {
                        explore(prog, text, List.append(rest, Visit(pc + 1, sp)), caps, marked)
                    } else {
                        explore(prog, text, rest, caps, marked)
                    }
                AtEnd =>
                    if sp == List.len(text) {
                        explore(prog, text, List.append(rest, Visit(pc + 1, sp)), caps, marked)
                    } else {
                        explore(prog, text, rest, caps, marked)
                    }
                AtEdge(wanted) =>
                    if boundary(text, sp) == wanted {
                        explore(prog, text, List.append(rest, Visit(pc + 1, sp)), caps, marked)
                    } else {
                        explore(prog, text, rest, caps, marked)
                    }
                Done => Found(caps)
                Fail => explore(prog, text, rest, caps, marked)
            }
        }
    }
}

boundary : List(U8), U64 -> Bool
boundary = |text, sp| {
    before = if sp == 0 { Bool.False } else { is_word(byte(text, sp - 1)) }
    after = sp < List.len(text) and is_word(byte(text, sp))
    before != after
}

## Up to 11 matches, so the view can say when there are more than 10. After
## an empty match the next search starts one byte later.
find_all : List(Inst), List(U8), U64, U64, List(List(U64)) -> List(List(U64))
find_all = |prog, text, slots, from, found| {
    if List.len(found) > 10 or from > List.len(text) {
        found
    } else {
        match run(prog, text, from, slots) {
            Err(_) => found
            Ok(caps) => {
                start = List.get(caps, 0) ?? 0
                end = List.get(caps, 1) ?? 0
                next = if end == start { end + 1 } else { end }
                find_all(prog, text, slots, next, List.append(found, caps))
            }
        }
    }
}

match_lines : { node : Node, groups : U64 }, Str, Str -> List(Str)
match_lines = |parsed, pattern, text| {
    bytes = Str.to_utf8(text)
    found = find_all(assemble(parsed.node), bytes, 2 * (parsed.groups + 1), 0, [])
    count = List.len(found)
    subject = "${pattern} in \"${text}\""
    header =
        if count == 0 {
            "No match of ${subject}"
        } else if count == 1 {
            "1 match of ${subject}"
        } else if count > 10 {
            "More than 10 matches of ${subject}; the first 10 follow"
        } else {
            "${count.to_str()} matches of ${subject}"
        }
    details = List.map_with_index(List.take_first(found, 10), |caps, index| match_detail(caps, index, parsed.groups, bytes))
    List.fold(details, [header], |acc, part| List.concat(acc, part))
}

match_detail : List(U64), U64, U64, List(U8) -> List(Str)
match_detail = |caps, index, groups, bytes| {
    head = "Match ${(index + 1).to_str()} ${span(caps, 0, bytes)}"
    others = List.map_with_index(List.repeat(0, groups), |_zero, g| {
        number = g + 1
        start = List.get(caps, 2 * number) ?? unset
        end = List.get(caps, 2 * number + 1) ?? unset
        if start == unset or end == unset or end < start {
            "  Group ${number.to_str()} did not take part"
        } else {
            "  Group ${number.to_str()} ${span(caps, number, bytes)}"
        }
    })
    List.concat([head], others)
}

span : List(U64), U64, List(U8) -> Str
span = |caps, number, bytes| {
    start = List.get(caps, 2 * number) ?? 0
    end = List.get(caps, 2 * number + 1) ?? 0
    piece = Str.from_utf8_lossy(List.sublist(bytes, { start, len: end - start }))
    "at ${start.to_str()}-${end.to_str()}: \"${piece}\""
}

# ---- Plain-language explanation ---------------------------------------------

bullet : U64, Str -> Str
bullet = |depth, text| "${Str.join_with(List.repeat("  ", depth), "")}- ${text}"

explain : Node, U64 -> List(Str)
explain = |node, depth| match node {
    Empty => [bullet(depth, "nothing, an empty match")]
    Lit(b) => [bullet(depth, literal_text([b]))]
    OneOf(_, words) => [bullet(depth, words)]
    Start => [bullet(depth, "the start of the text")]
    End => [bullet(depth, "the end of the text")]
    Edge(wanted) =>
        if wanted {
            [bullet(depth, "a word boundary, where a word character meets anything else")]
        } else {
            [bullet(depth, "a place that is not a word boundary")]
        }
    Group(number, inner) => {
        heading = if number == 0 { "a group, not captured:" } else { "group ${number.to_str()}, captured:" }
        List.concat([bullet(depth, heading)], explain(inner, depth + 1))
    }
    Concat(items) => explain_items(items, depth, [], [])
    Alt(choices) => {
        parts = List.map_with_index(choices, |choice, index| List.concat([bullet(depth + 1, "choice ${(index + 1).to_str()}:")], explain(choice, depth + 2)))
        List.fold(parts, [bullet(depth, "one of ${List.len(choices).to_str()} choices:")], |acc, part| List.concat(acc, part))
    }
    Repeat(inner, min, max, greedy) => {
        lazy = if greedy { "" } else { ", as few as possible" }
        List.concat([bullet(depth, "${times(min, max)}${lazy}:")], explain(inner, depth + 1))
    }
}

## Neighbouring literal characters read as one piece of text.
explain_items : List(Node), U64, List(U8), List(Str) -> List(Str)
explain_items = |items, depth, pending, out| match List.first(items) {
    Err(_) => flush(pending, depth, out)
    Ok(item) =>
        match item {
            Lit(b) => explain_items(List.drop_first(items, 1), depth, List.append(pending, b), out)
            _ => explain_items(List.drop_first(items, 1), depth, [], List.concat(flush(pending, depth, out), explain(item, depth)))
        }
}

flush : List(U8), U64, List(Str) -> List(Str)
flush = |pending, depth, out| if List.len(pending) == 0 { out } else { List.append(out, bullet(depth, literal_text(pending))) }

literal_text : List(U8) -> Str
literal_text = |bytes| {
    shown = Str.from_utf8_lossy(List.fold(bytes, [], |acc, b| List.concat(acc, visible(b))))
    if List.len(bytes) == 1 { "the character \"${shown}\"" } else { "the text \"${shown}\"" }
}

visible : U8 -> List(U8)
visible = |b| {
    if b == 10 {
        [92, 110]
    } else if b == 9 {
        [92, 116]
    } else if b == 13 {
        [92, 114]
    } else {
        [b]
    }
}

times : U64, U64 -> Str
times = |min, max| {
    if max == forever {
        if min == 0 {
            "zero or more times"
        } else if min == 1 {
            "one or more times"
        } else {
            "${min.to_str()} or more times"
        }
    } else if min == 0 and max == 1 {
        "optionally"
    } else if min == max {
        if min == 1 { "once" } else { "exactly ${min.to_str()} times" }
    } else {
        "between ${min.to_str()} and ${max.to_str()} times"
    }
}

# ---- Records, Graph Plan & Dual-Mode Snapshots --------------------------------

json_bool_str : Bool -> Str
json_bool_str = |b| if b { "true" } else { "false" }

json_str_list : List(Str) -> Str
json_str_list = |items| "[${Str.join_with(List.map(items, Line.json_quote), ",")}]"

json_presets : List(Preset) -> Str
json_presets = |presets| "[${Str.join_with(List.map(presets, |p| "{\"name\":${Line.json_quote(p.name)},\"command\":${Line.json_quote(p.command)}}"), ",")}]"

json_suite : List(SuiteCase) -> Str
json_suite = |cases| "[${Str.join_with(List.map(cases, |tc| "{\"text\":${Line.json_quote(tc.text)},\"want\":${json_bool_str(tc.want)}}"), ",")}]"

wb_kind_str : [NoPat, RegexPat, GlobPat] -> Str
wb_kind_str = |k| match k {
    RegexPat => "regex"
    GlobPat => "glob"
    NoPat => "none"
}

effective_rev : Model -> U64
effective_rev = |model| if model.ws_rev > 0 { model.ws_rev } else if model.command != "" { 1 } else { 0 }

effective_history : Model -> List(Str)
effective_history = |model| {
    if !List.is_empty(model.ws_history) {
        model.ws_history
    } else if model.command != "" {
        [model.command]
    } else {
        []
    }
}

persistence_hint : Model -> Str
persistence_hint = |model| {
    if model.pinned {
        "pinned_permanent"
    } else if model.command == "" and !has_ws(model) {
        "ephemeral"
    } else {
        "auto_saved"
    }
}

workspace_export_str : Model -> Str
workspace_export_str = |model| {
    hist = effective_history(model)
    "{\"schema\":\"id.workspace/v1\",\"app_id\":${Line.json_quote(app_id)},\"rev\":${effective_rev(model).to_str()},\"pinned\":${json_bool_str(model.pinned)},\"preset_count\":${List.len(model.presets).to_str()},\"history_count\":${List.len(hist).to_str()},\"presets\":${json_presets(model.presets)},\"history\":${json_str_list(hist)}}"
}

graph_proposal_str : Model -> Str
graph_proposal_str = |model|
    Graph.workspace_proposal({ app_id, snapshot: snapshot(model), persistence_hint: persistence_hint(model), rev: effective_rev(model), pinned: model.pinned, presets: model.presets })

records : Model -> Str
records = |model| {
    "{\"app_id\":${Line.json_quote(app_id)},\"message\":${Line.json_quote(model.message)},\"ok\":${json_bool_str(model.ok)},\"score\":${model.score.to_str()},\"campaign_score\":${model.campaign_score.to_str()},\"game_phase\":${Line.json_quote(phase_str(model.game_phase))},\"attempts_left\":${model.attempts_left.to_str()},\"lines\":${json_str_list(model.lines)},\"workspace_schema\":\"id.workspace/v1\",\"persistence_hint\":${Line.json_quote(persistence_hint(model))},\"workspace_export\":${workspace_export_str(model)},\"graph_proposal\":${Line.json_quote(graph_proposal_str(model))}}"
}

phase_str : GamePhase -> Str
phase_str = |phase| match phase {
    NoGame => "none"
    Playing => "playing"
    Won => "won"
    Lost => "lost"
}

## Tamper-evident checksum over the game fields (additive snapshot field;
## legacy snapshots without game fields restore with game defaults).
game_check : Model -> U64
game_check = |model| {
    suite_part = Str.join_with(List.map(model.suite, |tc| "${tc.text}=${json_bool_str(tc.want)}"), ",")
    base_payload = "${model.game_seed.to_str()}|${model.game_step.to_str()}|${model.game_lap.to_str()}|${phase_str(model.game_phase)}|${model.attempts_left.to_str()}|${model.hints_used.to_str()}|${model.score.to_str()}|${model.campaign_score.to_str()}|${json_bool_str(model.round_started)}|${model.wb_pattern}|${model.wb_text}|${suite_part}"
    ## Debt joins the checksum only when nonzero, so snapshots written
    ## before the debt field existed still verify exactly as before.
    payload = if model.debt > 0 { "${base_payload}|debt=${model.debt.to_str()}" } else { base_payload }
    List.fold(Str.to_utf8(payload), 5381, |acc, b| (acc * 31 + b.to_u64()) % 1000000007)
}

pattern_all_pass : Model -> Bool
pattern_all_pass = |model| match parse(model.wb_pattern) {
    Err(_) => Bool.False
    Ok(parsed) => {
        prog = assemble(parsed.node)
        slots = 2 * (parsed.groups + 1)
        List.all(model.suite, |tc| (match run(prog, Str.to_utf8(tc.text), 0, slots) { Ok(_) => Bool.True, Err(_) => Bool.False }) == tc.want)
    }
}

game_bounds_ok : Model -> Bool
game_bounds_ok = |model| model.game_seed <= 2 and model.game_step <= 2 and model.game_lap <= 999 and model.hints_used <= 2 and model.attempts_left <= 6 and model.score <= 100000000 and model.campaign_score <= model.score and model.debt <= 100000000 and (model.score == 0 or model.debt == 0) and model.score % 5 == 0 and model.campaign_score % 5 == 0 and model.debt % 5 == 0

## Best possible gain for winning a round on the first try, and the
## best campaign/lifetime totals reachable at a given lap. A restored
## score above these caps cannot have been earned, checksum or not.
round_gain_cap : U64, U64 -> U64
round_gain_cap = |step, lap| 100 + 25 * (max_attempts(step, lap) - 1)

lap_gain_cap : U64 -> U64
lap_gain_cap = |lap| round_gain_cap(0, lap) + round_gain_cap(1, lap) + round_gain_cap(2, lap)

prev_laps_cap : U64 -> U64
prev_laps_cap = |lap| if lap == 0 { 0 } else { lap_gain_cap(0) + 525 * (lap - 1) }

steps_before_cap : U64, U64 -> U64
steps_before_cap = |step, lap|
    if step == 0 {
        0
    } else if step == 1 {
        round_gain_cap(0, lap)
    } else {
        round_gain_cap(0, lap) + round_gain_cap(1, lap)
    }

score_caps_ok : Model -> Bool
score_caps_ok = |model| {
    campaign_cap =
        match model.game_phase {
            Won => steps_before_cap(model.game_step, model.game_lap) + round_gain_cap(model.game_step, model.game_lap)
            Playing => steps_before_cap(model.game_step, model.game_lap)
            Lost => steps_before_cap(model.game_step, model.game_lap)
            NoGame =>
                if model.round_started {
                    steps_before_cap(model.game_step, model.game_lap)
                } else if model.game_step > 0 {
                    steps_before_cap(model.game_step, model.game_lap)
                } else if model.game_lap > 0 {
                    lap_gain_cap(model.game_lap - 1)
                } else {
                    0
                }
        }
    total_cap =
        if model.game_phase == NoGame and !model.round_started and model.game_step == 0 {
            prev_laps_cap(model.game_lap)
        } else {
            prev_laps_cap(model.game_lap) + campaign_cap
        }
    model.campaign_score <= campaign_cap and model.score <= total_cap
}

pattern_parses : Model -> Bool
pattern_parses = |model| match parse(model.wb_pattern) {
    Ok(_) => Bool.True
    Err(_) => Bool.False
}

glob_parses : Model -> Bool
glob_parses = |model| match glob_node(model.wb_pattern) {
    Ok(_) => Bool.True
    Err(_) => Bool.False
}

## A restored in-round state must be the canonical round for its
## seed/step/lap: fixed suite and subject, plausible tries, and a won
## pattern that really passes (a lost one that really fails). Paused
## rounds are canonical too; a banked NoGame state carries no tries or
## hints. Lap 2+ suites from before the lap twists (the lap-1 extra
## cases) still restore and upgrade on resume.
canonical_game : Model -> Bool
canonical_game = |model| {
    spec = round_spec(model)
    legacy_spec = spec_for(model.game_seed, model.game_step, 1)
    legacy_suite = legacy_spec.suite
    suite_ok = model.suite == spec.suite or (model.game_lap >= 2 and model.suite == legacy_suite)
    base_ok = model.round_started and model.wb_kind == RegexPat and suite_ok and model.wb_text == spec.text and model.attempts_left <= max_attempts(model.game_step, model.game_lap) and pattern_parses(model)
    phase_ok =
        match model.game_phase {
            NoGame => if model.round_started { base_ok and (model.attempts_left >= 1 or !pattern_all_pass(model)) } else { model.attempts_left == 0 and model.hints_used == 0 }
            Playing => base_ok and model.attempts_left >= 1
            Won => base_ok and model.attempts_left < max_attempts(model.game_step, model.game_lap) and pattern_all_pass(model)
            Lost => base_ok and model.attempts_left == 0 and !pattern_all_pass(model)
        }
    phase_ok and score_caps_ok(model)
}

preset_command_ok : Str -> Bool
preset_command_ok = |cmd| {
    head = first_word(cmd).word
    head == "match" or head == "glob" or head == "explain" or head == "set-pattern" or head == "set-glob"
}

snapshot : Model -> Str
snapshot = |model| {
    if !has_ws(model) {
        model.command
    } else {
        "{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":${Line.json_quote(app_id)},\"command\":${Line.json_quote(model.command)},\"lines\":${json_str_list(model.lines)},\"message\":${Line.json_quote(model.message)},\"ok\":${json_bool_str(model.ok)},\"wb_kind\":${Line.json_quote(wb_kind_str(model.wb_kind))},\"wb_pattern\":${Line.json_quote(model.wb_pattern)},\"wb_text\":${Line.json_quote(model.wb_text)},\"suite\":${json_suite(model.suite)},\"pinned\":${json_bool_str(model.pinned)},\"ws_rev\":${model.ws_rev.to_str()},\"presets\":${json_presets(model.presets)},\"history\":${json_str_list(model.ws_history)},\"game_seed\":${model.game_seed.to_str()},\"game_step\":${model.game_step.to_str()},\"game_lap\":${model.game_lap.to_str()},\"game_phase\":${Line.json_quote(phase_str(model.game_phase))},\"attempts_left\":${model.attempts_left.to_str()},\"hints_used\":${model.hints_used.to_str()},\"score\":${model.score.to_str()},\"campaign_score\":${model.campaign_score.to_str()},\"debt\":${model.debt.to_str()},\"round_started\":${json_bool_str(model.round_started)},\"game_check\":${game_check(model).to_str()}}"
    }
}

json_str : RocJson, Str -> Str
json_str = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_string(v) {
        Ok(s) => s
        Err(_) => ""
    }
    Err(_) => ""
}

json_arr : RocJson, Str -> List(RocJson)
json_arr = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_array(v) {
        Ok(items) => items
        Err(_) => []
    }
    Err(_) => []
}

json_str_items : RocJson, Str, U64 -> List(Str)
json_str_items = |doc, key, limit_n| List.fold(List.take_first(json_arr(doc, key), limit_n), [], |acc, item| match RocJson.as_string(item) {
    Ok(s) if Str.count_utf8_bytes(s) <= max_command_bytes => List.append(acc, s)
    _ => acc
})

json_u64 : RocJson, Str, U64 -> U64
json_u64 = |doc, key, limit_n| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_number(v) {
        Ok(text) => match U64.from_str(text) {
            Ok(n) if n <= limit_n => n
            _ => 0
        }
        Err(_) => 0
    }
    Err(_) => 0
}

json_bool_field : RocJson, Str -> Bool
json_bool_field = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_bool(v) { Ok(b) => b, Err(_) => Bool.False }
    Err(_) => Bool.False
}

has_key : RocJson, Str -> Bool
has_key = |doc, key| match RocJson.get(doc, key) {
    Ok(_) => Bool.True
    Err(_) => Bool.False
}

restore_json : Str -> Model
restore_json = |text| match RocJson.decode_bounded(text, 65536) {
    Err(_) => init(0)
    Ok(doc) => {
        if json_str(doc, "schema") != "id.workspace/v1" or json_str(doc, "app_id") != app_id {
            init(0)
        } else {
            command = json_str(doc, "command")
            restored_lines = json_str_items(doc, "lines", 64)
            msg = json_str(doc, "message")
            ok_val = match RocJson.get(doc, "ok") {
                Ok(v) => match RocJson.as_bool(v) { Ok(b) => b, Err(_) => Bool.True }
                Err(_) => Bool.True
            }
            wb_kind = match json_str(doc, "wb_kind") {
                "regex" => RegexPat
                "glob" => GlobPat
                _ => NoPat
            }
            wb_pattern = json_str(doc, "wb_pattern")
            wb_text = json_str(doc, "wb_text")
            pinned = match RocJson.get(doc, "pinned") {
                Ok(v) => match RocJson.as_bool(v) { Ok(b) => b, Err(_) => Bool.False }
                Err(_) => Bool.False
            }
            ws_rev = match RocJson.get(doc, "ws_rev") {
                Ok(v) => match RocJson.as_number(v) {
                    Ok(s) => match U64.from_str(s) {
                        Ok(n) if n <= 999999999999999999 => n
                        _ => 0
                    }
                    Err(_) => 0
                }
                Err(_) => 0
            }
            suite = List.fold(List.take_first(json_arr(doc, "suite"), max_suite), [], |acc, item| {
                t = json_str(item, "text")
                w = match RocJson.get(item, "want") {
                    Ok(v) => match RocJson.as_bool(v) { Ok(b) => b, Err(_) => Bool.True }
                    Err(_) => Bool.True
                }
                if Str.count_utf8_bytes(t) <= max_command_bytes { List.append(acc, { text: t, want: w }) } else { acc }
            })
            presets = List.fold(List.take_first(json_arr(doc, "presets"), max_presets), [], |acc, item| {
                pname = json_str(item, "name")
                pcmd = json_str(item, "command")
                if is_valid_name(pname) and preset_command_ok(pcmd) and Str.count_utf8_bytes(pcmd) <= max_command_bytes and !List.any(acc, |p| p.name == pname) {
                    List.append(acc, { name: pname, command: pcmd })
                } else {
                    acc
                }
            })
            ws_history = json_str_items(doc, "history", max_history)
            candidate = {
                lines: restored_lines,
                command,
                message: if msg == "" { help } else { msg },
                ok: ok_val,
                wb_kind,
                wb_pattern,
                wb_text,
                suite,
                presets,
                pinned,
                ws_rev,
                ws_history,
                game_seed: json_u64(doc, "game_seed", 2),
                game_step: json_u64(doc, "game_step", 2),
                game_lap: json_u64(doc, "game_lap", 999),
                game_phase: match json_str(doc, "game_phase") {
                    "playing" => Playing
                    "won" => Won
                    "lost" => Lost
                    _ => NoGame
                },
                attempts_left: json_u64(doc, "attempts_left", 6),
                hints_used: json_u64(doc, "hints_used", 2),
                score: json_u64(doc, "score", 100000000),
                campaign_score: json_u64(doc, "campaign_score", 100000000),
                debt: json_u64(doc, "debt", 100000000),
                round_started: json_bool_field(doc, "round_started"),
            }
            has_game_fields = List.any(["game_seed", "game_step", "game_lap", "game_phase", "attempts_left", "hints_used", "score", "campaign_score", "debt", "round_started", "game_check"], |key| has_key(doc, key))
            check_ok = if has_game_fields { has_key(doc, "game_check") and json_u64(doc, "game_check", 1000000006) == game_check(candidate) } else { Bool.True }
            if Str.count_utf8_bytes(wb_pattern) > max_pattern_bytes or Str.count_utf8_bytes(wb_text) > max_command_bytes or !check_ok or !game_bounds_ok(candidate) or !canonical_game(candidate) {
                init(0)
            } else {
                candidate
            }
        }
    }
}

restore : Str -> Model
restore = |text| {
    if text == "" or Str.count_utf8_bytes(text) > 65536 {
        init(0)
    } else if Str.starts_with(text, "{") {
        restore_json(text)
    } else if preset_command_ok(text) and first_word(text).word != "set-pattern" and first_word(text).word != "set-glob" {
        match Commands.read(text, max_command_bytes) {
            Submit(words) => {
                restored = apply_plain(init(0), words)
                if restored.ok { restored } else { init(0) }
            }
            _ => init(0)
        }
    } else {
        init(0)
    }
}

lines : Model -> List(Str)
lines = |model| model.lines

run_lines : Str -> List(Str)
run_lines = |command| lines(update(init(0), 1, command))

message_of : Str -> Str
message_of = |command| update(init(0), 1, command).message

play_from : Model, List(Str) -> Model
play_from = |model, cmds| List.fold(cmds, model, |acc, cmd| update(acc, 1, cmd))

# The golden fixture, checked by hand: in sam@mail.com, \w+ before @ takes
# bytes 0-3 and \w+ after it takes bytes 4-8, so the groups are sam and mail.
expect lines(example(init(0))) == ["1 match of ^(\\w+)@(\\w+)\\.com$ in \"sam@mail.com\"", "Match 1 at 0-12: \"sam@mail.com\"", "  Group 1 at 0-3: \"sam\"", "  Group 2 at 4-8: \"mail\""]
expect run_lines("glob *.roc main.roc main.rs") == ["main.roc matches *.roc", "main.rs does not match *.roc"]
expect message_of("glob *.roc main.roc main.rs") == "1 of 2 paths matched. * and ? stay inside one folder, and ** crosses folders."
# Matches are leftmost, repeat as written, and continue after each match.
expect run_lines("match a+ bbb") == ["No match of a+ in \"bbb\""]
expect run_lines("match a+ baaa a") == ["2 matches of a+ in \"baaa a\"", "Match 1 at 1-4: \"aaa\"", "Match 2 at 5-6: \"a\""]
expect run_lines("match a* ba") == ["3 matches of a* in \"ba\"", "Match 1 at 0-0: \"\"", "Match 2 at 1-2: \"a\"", "Match 3 at 2-2: \"\""]
expect run_lines("match <.+?> <a><b>") == ["2 matches of <.+?> in \"<a><b>\"", "Match 1 at 0-3: \"<a>\"", "Match 2 at 3-6: \"<b>\""]
expect run_lines("match <.+> <a><b>") == ["1 match of <.+> in \"<a><b>\"", "Match 1 at 0-6: \"<a><b>\""]
expect run_lines("match cat|category category") == ["1 match of cat|category in \"category\"", "Match 1 at 0-3: \"cat\""]
expect run_lines("match (a)|(b) b") == ["1 match of (a)|(b) in \"b\"", "Match 1 at 0-1: \"b\"", "  Group 1 did not take part", "  Group 2 at 0-1: \"b\""]
expect run_lines("match \\d{2,3} 12345") == ["2 matches of \\d{2,3} in \"12345\"", "Match 1 at 0-3: \"123\"", "Match 2 at 3-5: \"45\""]
expect run_lines("match a{2,3}? aaaa") == ["2 matches of a{2,3}? in \"aaaa\"", "Match 1 at 0-2: \"aa\"", "Match 2 at 2-4: \"aa\""]
expect run_lines("match \\bcat\\b cat concat cat.") == ["2 matches of \\bcat\\b in \"cat concat cat.\"", "Match 1 at 0-3: \"cat\"", "Match 2 at 11-14: \"cat\""]
expect run_lines("match \\Bcat concat") == ["1 match of \\Bcat in \"concat\"", "Match 1 at 3-6: \"cat\""]
expect run_lines("match [^aeiou\\s]+ hi you") == ["2 matches of [^aeiou\\s]+ in \"hi you\"", "Match 1 at 0-1: \"h\"", "Match 2 at 3-4: \"y\""]
expect run_lines("match [a-c-]+ ab-cd") == ["1 match of [a-c-]+ in \"ab-cd\"", "Match 1 at 0-4: \"ab-c\""]
expect run_lines("match \\.\\* a.*b") == ["1 match of \\.\\* in \"a.*b\"", "Match 1 at 1-3: \".*\""]
expect run_lines("match (?:ab)+(c) ababc") == ["1 match of (?:ab)+(c) in \"ababc\"", "Match 1 at 0-5: \"ababc\"", "  Group 1 at 4-5: \"c\""]
expect run_lines("match x{0} ab") == ["3 matches of x{0} in \"ab\"", "Match 1 at 0-0: \"\"", "Match 2 at 1-1: \"\"", "Match 3 at 2-2: \"\""]
expect run_lines("match ()* a") == ["2 matches of ()* in \"a\"", "Match 1 at 0-0: \"\"", "  Group 1 did not take part", "Match 2 at 1-1: \"\"", "  Group 1 did not take part"]
# Byte offsets: é is two bytes in UTF-8.
expect run_lines("match é café") == ["1 match of é in \"café\"", "Match 1 at 3-5: \"é\""]
# Empty text and more than ten matches.
expect run_lines("match ^$") == ["1 match of ^$ in \"\"", "Match 1 at 0-0: \"\""]
expect run_lines("match a+ ") == ["No match of a+ in \"\""]
expect List.len(run_lines("match a aaaaaaaaaaaa")) == 11 and List.first(run_lines("match a aaaaaaaaaaaa")) == Ok("More than 10 matches of a in \"aaaaaaaaaaaa\"; the first 10 follow")
expect List.len(run_lines("match a aaaaaaaaaa")) == 11 and List.first(run_lines("match a aaaaaaaaaa")) == Ok("10 matches of a in \"aaaaaaaaaa\"")
# Globs.
expect run_lines("glob src/**/*.roc src/main.roc src/a/b/main.roc src/main.rs lib/main.roc") == ["src/main.roc matches src/**/*.roc", "src/a/b/main.roc matches src/**/*.roc", "src/main.rs does not match src/**/*.roc", "lib/main.roc does not match src/**/*.roc"]
expect run_lines("glob *.{js,ts} app.js app.ts app.css") == ["app.js matches *.{js,ts}", "app.ts matches *.{js,ts}", "app.css does not match *.{js,ts}"]
expect run_lines("glob ?.txt a.txt ab.txt") == ["a.txt matches ?.txt", "ab.txt does not match ?.txt"]
expect run_lines("glob [!a]* bob alice") == ["bob matches [!a]*", "alice does not match [!a]*"]
expect run_lines("glob * a/b") == ["a/b does not match *"]
expect run_lines("glob ** a/b") == ["a/b matches **"]
expect run_lines("glob \\*.roc *.roc x.roc") == ["*.roc matches \\*.roc", "x.roc does not match \\*.roc"]
expect message_of("glob * a") == "1 of 1 path matched. * and ? stay inside one folder, and ** crosses folders."
# Explanations.
expect run_lines("explain ^(\\w+)@(\\w+)\\.com$") == [
    "^(\\w+)@(\\w+)\\.com$ means:",
    "- the start of the text",
    "- group 1, captured:",
    "  - one or more times:",
    "    - a word character (letter, digit or _)",
    "- the character \"@\"",
    "- group 2, captured:",
    "  - one or more times:",
    "    - a word character (letter, digit or _)",
    "- the text \".com\"",
    "- the end of the text",
]
expect run_lines("explain cat|dog") == ["cat|dog means:", "- one of 2 choices:", "  - choice 1:", "    - the text \"cat\"", "  - choice 2:", "    - the text \"dog\""]
expect run_lines("explain [^0-9]{2,5}?") == ["[^0-9]{2,5}? means:", "- between 2 and 5 times, as few as possible:", "  - one character not listed in [^0-9]"]
expect run_lines("explain \\t?x{3}") == ["\\t?x{3} means:", "- optionally:", "  - the character \"\\t\"", "- exactly 3 times:", "  - the character \"x\""]
expect List.len(run_lines("explain abcdefghijklmnopqrstuvwxyz|a|b|c|d|e|f|g|h|i|j|k|l|m|n|o|p")) == 31
# Typed errors name the character where the problem is.
expect message_of("match (ab x") == "Pattern problem at character 1: This ( is never closed."
expect message_of("match ab) x") == "Pattern problem at character 3: This ) has no matching (."
expect message_of("match *a x") == "Pattern problem at character 1: Nothing comes before * for it to repeat."
expect message_of("match a** x") == "Pattern problem at character 3: Two repeats in a row. Wrap the first in (?: ) to repeat it again."
expect message_of("match [z-a] x") == "Pattern problem at character 2: The range z-a goes backwards."
expect message_of("match [abc x") == "Pattern problem at character 1: This [ is never closed."
expect message_of("match [] x") == "Pattern problem at character 1: Put at least one character between [ and ]."
expect message_of("match a{3,1} x") == "Pattern problem at character 2: The count {3,1} goes backwards."
expect message_of("match a{101} x") == "Pattern problem at character 2: Repeat counts go up to 100."
expect message_of("match a{x} x") == "Pattern problem at character 2: Write a repeat count like {2}, {2,} or {2,5}."
expect message_of("match abc\\ x") == "Pattern problem at character 4: The pattern ends with a lone \\."
expect message_of("match \\q x") == "Pattern problem at character 1: \\q is not a supported escape."
expect message_of("match (?=a) x") == "Pattern problem at character 2: Only (?: groups are supported after (?."
expect message_of("match ^* x") == "Pattern problem at character 2: Nothing comes before * that can repeat."
expect run_lines("match [\\d-z]+ 5-z!") == ["1 match of [\\d-z]+ in \"5-z!\"", "Match 1 at 0-3: \"5-z\""]
expect message_of("match [a-\\d] x") == "Pattern problem at character 4: A range cannot end with \\d, \\w or \\s."
expect !update(init(0), 1, "match (a)(b)(c)(d)(e)(f)(g)(h)(i)(j) x").ok
expect !update(init(0), 1, "match (a{100}){100} x").ok
expect update(init(0), 1, "match (a{10}){10} x").ok
expect message_of("glob [abc x") == "Glob problem at character 1: This [ is never closed."
expect message_of("glob {a,b x") == "Glob problem at character 1: This { is never closed."
expect message_of("glob {a,{b}} x") == "Glob problem at character 4: Braces inside braces are not supported."
expect message_of("glob a\\ x") == "Glob problem at character 2: The glob ends with a lone \\."
expect !update(init(0), 1, "match").ok
expect !update(init(0), 1, "glob *.roc").ok
expect !update(init(0), 1, "glob * a b c d e f g h i j k").ok
expect !update(init(0), 1, "explain").ok
expect !update(init(0), 1, "explain a b").ok
expect !update(init(0), 1, "find a b").ok
expect lines(update(example(init(0)), 1, "match ( x")) == lines(example(init(0)))
expect lines(init(0)) == [] and init(0).ok
# Snapshots restore the same state and view.
expect snapshot(example(init(0))) == "match ^(\\w+)@(\\w+)\\.com$ sam@mail.com"
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore("glob *.roc main.roc main.rs") == update(init(0), 1, "glob *.roc main.roc main.rs")
expect restore("explain a+") == update(init(0), 1, "explain a+")
expect restore("") == init(0) and restore("find a") == init(0) and snapshot(init(0)) == ""
expect view(restore("match a+ banana")) == view(update(init(0), 1, "match a+ banana"))
semantic_document_ok : Model -> Bool
semantic_document_ok = |m| {
    rendered = view(m)
    match RocJson.decode(rendered) {
        Ok(doc) => RocJson.get_string_or(doc, "kind", "") == "semantic" and Str.contains(rendered, "Goal:") and Str.contains(rendered, "Danger:") and !Str.contains(rendered, "Buttons:")
        Err(_) => Bool.False
    }
}

expect semantic_document_ok(init(0))
expect semantic_document_ok(example(init(0)))
expect semantic_document_ok(update(init(0), 1, "challenge"))

expect Str.contains(view(example(init(0))), "Regex & Glob Tester") and Str.contains(records(example(init(0))), "Group 2 at 4-8")

# M4 Hardened Oracles: 160 B pattern cap (test-web.mjs:275) + long subject, workbench, replace, suite, Graph.plan, Dual-Mode snapshot.
expect !update(init(0), 1, "match ${Str.from_utf8_lossy(List.repeat(97, 200))}").ok
expect {
    long_subject = Str.from_utf8_lossy(List.repeat(98, 250))
    m = update(init(0), 1, "match b+ ${long_subject}")
    m.ok and List.contains(lines(m), "1 match of b+ in \"${long_subject}\"")
}
expect {
    m1 = update(init(0), 1, "set-pattern (\\w+)=(\\d+)")
    m2 = update(m1, 1, "set-text a=1  b=2")
    m3 = update(m2, 1, "replace $2:$1($$)")
    m3.ok and List.contains(lines(m3), "1:a($)  2:b($)")
}
expect {
    m1 = update(init(0), 1, "set-pattern ^\\d+$")
    m2 = update(m1, 1, "expect-match 12345")
    m3 = update(m2, 1, "expect-no-match abc")
    m4 = update(m3, 1, "run-suite")
    m5 = update(m4, 1, "save digits")
    m6 = update(m5, 1, "pin")
    snap = snapshot(m6)
    restored = restore(snap)
    rec = records(m6)
    m4.ok
    and List.contains(lines(m4), "Suite: 2/2 passed")
    and Str.starts_with(snap, "{")
    and restored == m6
    and Str.contains(rec, "\"workspace_schema\":\"id.workspace/v1\"")
    and Str.contains(rec, "\"persistence_hint\":\"pinned_permanent\"")
    and Str.contains(rec, "\"graph_proposal\":")
    and Str.contains(records(init(0)), "\"persistence_hint\":\"ephemeral\"")
    and restore("{broken") == init(0)
}

# Regression (F5): U64::MAX ws_rev snapshot restores cleanly and pin does not overflow.
expect {
    m = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"regex-glob-test\",\"command\":\"\",\"lines\":[],\"message\":\"\",\"ok\":true,\"wb_kind\":\"none\",\"wb_pattern\":\"\",\"wb_text\":\"\",\"suite\":[],\"pinned\":false,\"ws_rev\":18446744073709551615,\"presets\":[],\"history\":[]}")
    after = update(m, 1, "pin")
    after.ok and after.pinned
}

# Challenge rounds: starter fails, known solution passes, next round rotates.
expect {
    c1 = update(init(0), 1, "challenge")
    starter = update(c1, 1, "run-suite")
    solved = update(update(c1, 1, "set-pattern ^\\w+@\\w+\\.com$"), 1, "run-suite")
    c2 = update(solved, 1, "challenge")
    solved2 = update(update(c2, 1, "set-pattern ^#(?:[0-9a-f]{3}|[0-9a-f]{6})$"), 1, "run-suite")
    c3 = update(solved2, 1, "next")
    solved3 = update(update(c3, 1, "set-pattern ^[a-z]+(?:-[a-z]+)*$"), 1, "run-suite")
    !starter.ok and solved.ok and solved2.ok and solved3.ok and
        Str.contains(c2.message, "Challenge 2/3") and
        Str.contains(c3.message, "Challenge 3/3") and
        Str.contains(stdio_view(c1), "Buttons: [run-suite] [hint] [reset]") and
        restore(snapshot(c1)).wb_pattern == c1.wb_pattern and
        List.len(restore(snapshot(c1)).suite) == 4
}

# Second pass: buttons are lowercase commands, input is case-insensitive,
# extra words never wipe, and unknown/empty input fails loudly.
expect Str.contains(stdio_view(init(0)), "Buttons: [example] [challenge]") and Str.contains(view(init(0)), "Goal:") and Str.contains(view(init(0)), "Danger:")
expect {
    c1 = update(init(0), 1, "CHALLENGE")
    wiped = update(c1, 1, "reset now")
    helped = update(c1, 1, "help please")
    unknown = update(c1, 1, "frobnicate x")
    empty = update(c1, 1, "   ")
    c1.game_phase == Playing and !wiped.ok and wiped.game_phase == Playing and wiped.attempts_left == c1.attempts_left and
        !helped.ok and !unknown.ok and Str.contains(unknown.message, "Unknown command") and !empty.ok and
        update(init(0), 1, "Match a+ banana").ok and
        restore(snapshot(update(init(0), 1, "MATCH a+ banana"))) == update(init(0), 1, "match a+ banana")
}

# Locked suite/tools: no fake wins, no free trials, no skipping.
expect {
    c1 = update(init(0), 1, "challenge")
    cleared = update(c1, 1, "clear-suite")
    added = update(c1, 1, "expect-match sam@mail.com")
    trial = update(c1, 1, "match ^\\w+@\\w+\\.com$ sam@mail.com")
    skipped = update(c1, 1, "next")
    again = update(c1, 1, "challenge")
    !cleared.ok and List.len(cleared.suite) == 4 and !added.ok and !trial.ok and !skipped.ok and !again.ok and
        c1.attempts_left == 6 and update(c1, 1, "run-suite").attempts_left == 5
}

# Hints cost a try (never free at score 0), cap at two, and quit/resume
# keeps tries and hints instead of refunding them.
expect {
    c1 = update(init(0), 1, "challenge")
    h1 = update(c1, 1, "hint")
    h2 = update(h1, 1, "CLUE")
    h3 = update(h2, 1, "hint")
    paused_model = update(h2, 1, "quit")
    resumed = update(paused_model, 1, "challenge")
    h1.ok and h1.attempts_left == 5 and h2.attempts_left == 4 and h2.hints_used == 2 and
        !h3.ok and h3.attempts_left == 4 and paused_model.game_phase == NoGame and
        resumed.game_phase == Playing and resumed.attempts_left == 4 and resumed.hints_used == 2 and
        resumed.wb_pattern == c1.wb_pattern
}

# Lose to completion: six failed tries lose the round, re-runs and next
# are locked, reset retries for 50 points, then the round can be won and
# the banked score cannot be farmed by running the suite again.
expect {
    lost = play_from(init(0), ["challenge", "run-suite", "run-suite", "run-suite", "run-suite", "run-suite", "run-suite"])
    rerun = update(lost, 1, "run-suite")
    skipped = update(lost, 1, "next")
    retried = update(lost, 1, "reset")
    won = play_from(retried, ["set-pattern ^\\w+@\\w+\\.com$", "run-suite"])
    farmed = update(won, 1, "run-suite")
    lost.game_phase == Lost and lost.attempts_left == 0 and Str.contains(lost.message, "Round lost") and
        !rerun.ok and !skipped.ok and retried.game_phase == Playing and retried.attempts_left == 6 and
        won.game_phase == Won and won.score == 175 and won.debt == 0 and retried.debt == 50 and !farmed.ok and farmed.score == 175 and
        Str.contains(stdio_view(lost), "Buttons: [reset] [quit]") and Str.contains(stdio_view(won), "Buttons: [next]")
}

# Win to completion: grade S on a clean campaign, then next starts a
# harder lap (extra cases, fewer tries) instead of an identical replay.
expect {
    done = play_from(init(0), ["challenge", "set-pattern ^\\w+@\\w+\\.com$", "run-suite", "next", "set-pattern ^#(?:[0-9a-f]{3}|[0-9a-f]{6})$", "run-suite", "next", "set-pattern ^[a-z]+(?:-[a-z]+)*$", "run-suite"])
    lap2 = update(done, 1, "next")
    done.game_phase == Won and done.score == 600 and Str.contains(done.message, "Grade S") and
        lap2.game_phase == Playing and lap2.game_lap == 1 and lap2.game_step == 0 and
        lap2.attempts_left == 5 and List.len(lap2.suite) == 6 and lap2.campaign_score == 0 and lap2.score == 600
}

# Seed rotates the opening round; reset keeps presets and banked setup.
expect {
    seeded = update(init(1), 1, "challenge")
    tool = play_from(init(0), ["set-pattern ^\\d+$", "save digits", "pin"])
    cleared = update(tool, 1, "reset")
    Str.contains(seeded.message, "hex colour") and restore(snapshot(init(1))) == init(1) and
        cleared.wb_pattern == "" and List.len(cleared.presets) == 1 and cleared.pinned
}

# Snapshots: legacy JSON restores with game defaults; game fields without
# a matching checksum (forged win/score) are rejected outright.
expect {
    legacy = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"regex-glob-test\",\"command\":\"\",\"lines\":[],\"message\":\"kept\",\"ok\":true,\"wb_kind\":\"regex\",\"wb_pattern\":\"^\\\\d+$\",\"wb_text\":\"42\",\"suite\":[{\"text\":\"42\",\"want\":true}],\"pinned\":true,\"ws_rev\":3,\"presets\":[],\"history\":[]}")
    forged = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"regex-glob-test\",\"command\":\"\",\"lines\":[],\"message\":\"won\",\"ok\":true,\"wb_kind\":\"regex\",\"wb_pattern\":\"^\\\\w+@\\\\w+\\\\.com$\",\"wb_text\":\"sam@mail.com\",\"suite\":[],\"pinned\":false,\"ws_rev\":9,\"presets\":[],\"history\":[],\"game_phase\":\"won\",\"score\":9999,\"campaign_score\":9999}")
    legacy.wb_pattern == "^\\d+$" and legacy.pinned and legacy.game_phase == NoGame and legacy.score == 0 and
        forged == init(0)
}

# Pausing is not an oracle: quit keeps tries/hints/debt and every tool,
# preset and history stays locked until challenge resumes the round.
expect {
    c1 = update(init(0), 1, "challenge")
    h1 = update(c1, 1, "hint")
    paused_m = update(h1, 1, "quit")
    trial = update(paused_m, 1, "match ^\\w+@\\w+\\.com$ sam@mail.com")
    resumed = update(paused_m, 1, "challenge")
    won = play_from(resumed, ["set-pattern ^\\w+@\\w+\\.com$", "run-suite"])
    h1.debt == 15 and h1.score == 0 and paused_m.game_phase == NoGame and
        !trial.ok and !update(paused_m, 1, "presets").ok and !update(paused_m, 1, "history").ok and
        !update(paused_m, 1, "reset").ok and !update(paused_m, 1, "example").ok and
        !update(paused_m, 1, "run-suite").ok and !update(paused_m, 1, "set-pattern ^\\w+@\\w+\\.com$").ok and
        Str.contains(stdio_view(paused_m), "Buttons: [challenge] [help]") and
        resumed.attempts_left == 5 and resumed.hints_used == 1 and resumed.debt == 15 and
        won.game_phase == Won and won.score == 185 and won.debt == 0 and
        restore(snapshot(paused_m)) == paused_m
}

# Presets/history saved before a round cannot leak its solution during
# the round or after the win; banking with quit unlocks them again.
expect {
    tool = play_from(init(0), ["set-pattern ^\\w+@\\w+\\.com$", "save sol"])
    c1 = update(tool, 1, "challenge")
    won = play_from(c1, ["set-pattern ^\\w+@\\w+\\.com$", "run-suite"])
    banked = update(won, 1, "quit")
    !update(c1, 1, "presets").ok and !update(c1, 1, "history").ok and !update(c1, 1, "load sol").ok and
        !update(won, 1, "presets").ok and !update(won, 1, "match a+ banana").ok and !update(won, 1, "example").ok and
        Str.contains(stdio_view(won), "Buttons: [next] [quit] [help]") and
        update(banked, 1, "presets").ok and restore(snapshot(won)) == won
}

# Hint debt and used hints survive losing and retrying: the retry adds
# its 50 to the debt, no third hint is sold, and the win pays it all off.
expect {
    lost = play_from(init(0), ["challenge", "hint", "hint", "run-suite", "run-suite", "run-suite", "run-suite"])
    retried = update(lost, 1, "reset")
    third = update(retried, 1, "hint")
    won = play_from(retried, ["set-pattern ^\\w+@\\w+\\.com$", "run-suite"])
    lost.game_phase == Lost and lost.debt == 30 and retried.debt == 80 and retried.hints_used == 2 and
        retried.attempts_left == 6 and !third.ok and third.debt == 80 and
        won.game_phase == Won and won.score == 145 and won.debt == 0
}

# Later laps change what passes: the memorised lap-0/1 email pattern
# fails lap 2 (plus/dot local parts now pass), the twist pattern wins.
expect {
    lap2 = play_from(init(0), ["challenge", "set-pattern ^\\w+@\\w+\\.com$", "run-suite", "next", "set-pattern ^#(?:[0-9a-f]{3}|[0-9a-f]{6})$", "run-suite", "next", "set-pattern ^[a-z]+(?:-[a-z]+)*$", "run-suite", "next", "set-pattern ^\\w+@\\w+\\.com$", "run-suite", "next", "set-pattern ^#(?:[0-9a-f]{3}|[0-9a-f]{6})$", "run-suite", "next", "set-pattern ^[a-z]+(?:-[a-z]+)*$", "run-suite", "next"])
    memorised = play_from(lap2, ["set-pattern ^\\w+@\\w+\\.com$", "run-suite"])
    twisted = play_from(memorised, ["set-pattern ^\\w+(?:[.+]\\w+)*@\\w+\\.com$", "run-suite"])
    lap2.game_lap == 2 and List.len(lap2.suite) == 7 and memorised.game_phase == Playing and
        twisted.game_phase == Won
}

# Reachable-state snapshot validation: even with a recomputed checksum,
# unearned scores, banked tries/hints and non-canonical paused suites
# are not states play can reach; the pre-twist lap suite still is.
expect {
    won = play_from(init(0), ["challenge", "set-pattern ^\\w+@\\w+\\.com$", "run-suite"])
    paused_m = update(update(init(0), 1, "challenge"), 1, "quit")
    lap2 = { ..update(init(0), 1, "challenge"), game_lap: 2, attempts_left: 5 }
    legacy_spec = spec_for(0, 0, 1)
    canonical_game(won) and !canonical_game({ ..won, score: 9995, campaign_score: 9995 }) and
        !canonical_game({ ..won, game_phase: NoGame, round_started: Bool.False, attempts_left: 3 }) and
        !canonical_game({ ..paused_m, suite: [] }) and !canonical_game({ ..paused_m, score: 100, campaign_score: 100 }) and
        canonical_game({ ..lap2, suite: legacy_spec.suite }) and
        restore(snapshot(won)) == won
}

# Button-only play reaches a loss: challenge, then run-suite until the
# starter pattern burns every try; the deck then offers only reset/quit.
expect {
    lost = play_from(init(0), ["challenge", "run-suite", "run-suite", "run-suite", "run-suite", "run-suite", "run-suite"])
    lost.game_phase == Lost and Str.contains(stdio_view(lost), "Buttons: [reset] [quit] [help]")
}
