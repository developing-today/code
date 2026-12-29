# ABI drift audit note (Refs #20792, Refs #20785): pure, platform-agnostic
# Roc application core shared across `pkgs/id/apps/html-viewer/program/main.roc`
# (`pkgs/id/examples/roc-world/ABI.md`, `platform.roc`),
# `pkgs/id/apps/html-viewer/web/main.roc` (`pkgs/id/examples/roc-web-wasm/ABI.md`,
# `platform.roc`), and `pkgs/id/apps/html-viewer/stdio/main.roc`
# (`pkgs/id/examples/roc-stdio/platform.roc`). Declares no direct FFI exports
# and exhibits zero ABI or platform-binding drift.

import lib.Ui
import lib.Line
import lib.RocJson
import lib.RocText

## Lynx/w3m-Style Semantic TUI & Sanitized HTML Viewer.
##
## - Sanitizes untrusted HTML: strips `<script>...</script>`, `<style>...</style>`,
##   and inline `on*=` event handlers; neutralizes `javascript:`, `vbscript:`,
##   `data:text/html`, protocol-relative `//`, and backslash `/\` URLs.
## - Preserves safe text and numbered links `[1]..[9]` (`follow <N>` -> `NAVIGATED: <target>`).
## - Supports `<embed-slot kind="wasm">` (rendered via `Ui.embed_slot`) + `<noscript>` fallback.
## - Semantic markup validator (`validate`): checks `!important` (`CSS_IMPORTANT_FORBIDDEN`),
##   unnamed controls (`UNNAMED_INTERACTIVE_CONTROL`), banned presentation attrs `class=`/`style=`
##   (`BANNED_PRESENTATION_ATTR`), dangerous URL schemes (`DANGEROUS_URL_SCHEME`), and
##   contrast clamping (`< 4.5` -> `4.5`).
## - Arcade challenge ("Link Quest", `challenge`/`play`/`quest`): 6 sanitizer/
##   sample-page questions (seed rotates the order; seed 0 = original order),
##   3 lives, streak scoring, paid hints (debt at score 0, carried across
##   off/restart/reset), verbatim state-aware `Buttons:` row; browsing and the
##   sanitize/validate oracle are locked while a quest round is live.

HtmlLink : {
    index : U64,
    label : Str,
    href : Str,
    blocked : Bool,
}

EmbedSpec : {
    kind : Str,
    app_id : Str,
    slot : Str,
    src : Str,
    fallback : Str,
}

SanitizedDoc : {
    title : Str,
    text_lines : List(Str),
    links : List(HtmlLink),
    embeds : List(EmbedSpec),
    noscript_fallback : Str,
    stripped_scripts : U64,
    stripped_handlers : U64,
    neutralized_urls : U64,
}

ValidationReport : {
    ok : Bool,
    codes : List(Str),
    contrast_clamped : Bool,
    contrast_requested : Str,
    contrast_effective : Str,
}

Model : {
    current_path : Str,
    raw_html : Str,
    doc : SanitizedDoc,
    history : List(Str),
    show_links_only : Bool,
    validation : ValidationReport,
    has_validation : Bool,
    steps : U64,
    last_msg : Str,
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
    stdio_program = {
        init: init,
        update: |m, line| update(m, 1, line),
        view: stdio_view,
    }
}

empty_validation : ValidationReport
empty_validation = {
    ok: Bool.True,
    codes: [],
    contrast_clamped: Bool.False,
    contrast_requested: "",
    contrast_effective: "",
}

sample_html_for_path : Str -> Str
sample_html_for_path = |path| {
    norm = lowercase_ascii(trim_str(path))
    if norm == "/sample" or norm == "" or norm == "/" {
        "<main><h1>ID Sample Portal</h1><p>Clean semantic HTML viewer with numbered Lynx/w3m links.</p><ul><li><a href=\"/apps/docs-viewer\">Docs Viewer</a></li><li><a href=\"/apps/graph-explorer\">Graph Explorer</a></li><li><a href=\"/apps/qr\">QR Tool</a></li><li><a href=\"/apps/gopher-viewer\">Gopher Viewer</a></li><li><a href=\"/apps/gemini-viewer\">Gemini Viewer</a></li></ul></main>"
    } else if norm == "/embed" {
        "<main><h1>Embedded WASM Containment</h1><p>Bounded WASM embed slot with closed fallback.</p><embed-slot kind=\"wasm\" app=\"html-viewer\" slot=\"widget\" src=\"/html-viewer/html-viewer-web.wasm\" fallback=\"WASM embed disabled; static fallback active.\"></embed-slot><noscript>Static fallback: HTML Viewer content without WebAssembly.</noscript><p><a href=\"/sample\">Back to Sample</a></p></main>"
    } else if norm == "/xss" {
        "<main><h1>Untrusted XSS Test</h1><script>window.__xss=1;alert(1)</script><p>Safe text survives sanitization.</p><button id=\"bad-btn\" onclick=\"window.__xss=1\" onerror=\"evil()\">Safe Button</button><ul><li><a href=\"javascript:alert(1)\">JS Scheme</a></li><li><a href=\"vbscript:msgbox(1)\">VBS Scheme</a></li><li><a href=\"data:text/html,&lt;script&gt;alert(1)&lt;/script&gt;\">Data HTML</a></li><li><a href=\"//evil.example/phish\">Proto Relative</a></li><li><a href=\"/\\evil.example/phish\">Backslash URL</a></li><li><a href=\"/apps/docs-viewer\">Docs Viewer</a></li></ul></main>"
    } else if norm == "/apps/docs-viewer" {
        "<main><h1>Docs Viewer</h1><p>Clean Article: Multiplatform semantic documentation reader.</p><p><a href=\"/sample\">Return to Sample Portal</a></p></main>"
    } else if norm == "/apps/graph-explorer" {
        "<main><h1>Graph Explorer</h1><p>D5 polar radial graph explorer.</p><p><a href=\"/sample\">Return to Sample Portal</a></p></main>"
    } else if norm == "/apps/qr" {
        "<main><h1>QR Tool</h1><p>ISO/IEC 18004 QR &amp; D1 URI tool.</p><p><a href=\"/sample\">Return to Sample Portal</a></p></main>"
    } else if norm == "/apps/gopher-viewer" {
        "<main><h1>Gopher Viewer</h1><p>RFC 1436 Gopher menu client.</p><p><a href=\"/sample\">Return to Sample Portal</a></p></main>"
    } else if norm == "/apps/gemini-viewer" {
        "<main><h1>Gemini Viewer</h1><p>Gemtext &amp; TOFU TLS viewer.</p><p><a href=\"/sample\">Return to Sample Portal</a></p></main>"
    } else {
        clean_p = Line.sanitize(path)
        "<main><h1>Page: ${clean_p}</h1><p>Loaded route ${clean_p}.</p><p><a href=\"/sample\">Return to Sample Portal</a></p></main>"
    }
}

init : U64 -> Model
init = |seed| {
    raw = sample_html_for_path("/sample")
    doc = sanitize_html(raw)
    {
        current_path: "/sample",
        raw_html: raw,
        doc: doc,
        history: [],
        show_links_only: Bool.False,
        validation: empty_validation,
        has_validation: Bool.False,
        steps: 0,
        game: ch_idle_encode(1, 0, seed),
        last_msg: "READY /sample links=${U64.to_str(List.len(doc.links))}",
    }
}

wants : Model -> Str
wants = |_model| "{}"

help_text : Str
help_text = "COMMANDS: open <path> | follow <1..9> | back | links | embed | sanitize <html> | validate <markup> | reset | clear | challenge | challenge seed <n> | answer <n> | hint | next | help | usage | quit"


update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    split = split_command_and_rest(raw_ev)
    cmd = canonical_cmd(split.cmd)
    rest = split.rest
    if split.cmd == "" {
        model
    } else if cmd == "" {
        notice(model, "empty command; type help for commands")
    } else if cmd == "challenge" {
        ch_handle_start(model, rest)
    } else if ch_playing(model.game) and is_tool_cmd(cmd) {
        notice(model, "'${cmd}' is locked during Link Quest (it would reveal answers); answer the question, hint, or challenge off to browse")
    } else if ch_active(model.game) and (cmd == "hint" or cmd == "next" or cmd == "answer" or cmd == "help" or ch_is_digits(cmd)) {
        ch_handle_active(model, cmd, rest)
    } else if cmd == "hint" or cmd == "next" or cmd == "answer" or ch_is_digits(cmd) {
        notice(model, "no Link Quest is active; type challenge to play")
    } else {
        match cmd {
            "open" =>
                if rest == "" {
                    notice(model, "open needs a path: open <path>")
                } else if has_space_or_tab(rest) {
                    notice(model, "open takes one path only: open <path> (extra words ignored, nothing opened)")
                } else {
                    cmd_open(model, rest)
                }
            "follow" =>
                if rest == "" {
                    notice(model, "follow needs a link number: follow <1..9>")
                } else if has_space_or_tab(trim_str(rest)) {
                    notice(model, "follow takes one link number only: follow <1..9> (extra words ignored, nothing followed)")
                } else {
                    cmd_follow(model, strip_brackets(trim_str(rest)))
                }
            "back" => no_extra(model, cmd, rest, cmd_back(model))
            "links" => no_extra(model, cmd, rest, cmd_links(model))
            "embed" => no_extra(model, cmd, rest, cmd_embed(model))
            "sanitize" =>
                if rest == "" {
                    notice(model, "sanitize needs HTML input: sanitize <html>")
                } else {
                    cmd_sanitize(model, rest)
                }
            "validate" =>
                if rest == "" {
                    notice(model, "validate needs markup input: validate <markup>")
                } else {
                    cmd_validate(model, rest)
                }
            "reset" => if rest == "" { cmd_reset(model) } else { notice(model, "'reset' takes no extra words") }
            "clear" => if rest == "" { cmd_reset(model) } else { notice(model, "'clear' takes no extra words") }
            "help" => no_extra(model, cmd, rest, with_msg(model, help_text))
            "usage" => no_extra(model, cmd, rest, with_msg(model, help_text))
            "quit" => no_extra(model, cmd, rest, with_msg(model, "BYE"))
            _ => notice(model, "unknown command '${Line.format_line(cmd)}'; type help for commands")
        }
    }
}

# Canonicalisation: case already folded by split_command_and_rest; strip
# surrounding brackets ("[Hint]" -> "hint") and fold aliases to the canonical
# command before anything acts on it.
canonical_cmd : Str -> Str
canonical_cmd = |raw| {
    c = strip_brackets(raw)
    if c == "play" or c == "quest" {
        "challenge"
    } else if c == "guess" {
        "answer"
    } else if c == "usage" {
        "help"
    } else {
        c
    }
}

strip_brackets : Str -> Str
strip_brackets = |s| {
    bytes = Str.to_utf8(s)
    len = List.len(bytes)
    start = if len > 0 and RocText.byte_at(bytes, 0) == 91 { 1 } else { 0 }
    end = if len > start and RocText.byte_at(bytes, len - 1) == 93 { len - 1 } else { len }
    if start == 0 and end == len {
        s
    } else if end <= start {
        ""
    } else {
        RocText.text_of(List.sublist(bytes, { start: start, len: end - start }))
    }
}

has_space_or_tab : Str -> Bool
has_space_or_tab = |s| {
    bytes = Str.to_utf8(s)
    find_space_or_tab(bytes, 0, List.len(bytes)) < List.len(bytes)
}

notice : Model, Str -> Model
notice = |model, msg| with_msg(model, "NOTICE: ${msg}")

no_extra : Model, Str, Str, Model -> Model
no_extra = |model, cmd, rest, acted| {
    if rest == "" {
        acted
    } else {
        notice(model, "'${cmd}' takes no extra words (nothing done)")
    }
}

is_tool_cmd : Str -> Bool
is_tool_cmd = |cmd| {
    cmd == "open" or cmd == "follow" or cmd == "back" or cmd == "links"
    or cmd == "embed" or cmd == "sanitize" or cmd == "validate"
}

# Reset/clear preserve quest setup (level/seed) and any hint debt/hints, so
# resetting cannot wipe a debt or reroll a seed. Idle with no setup is the
# original init(0) exactly.
cmd_reset : Model -> Model
cmd_reset = |model| {
    parsed = ch_parse(model.game)
    idle = ch_idle_parse(model.game)
    if parsed.ok {
        st = ch_fresh_state(parsed.st.level, parsed.st.seed, parsed.st.debt)
        ch_start_model(model, st, "RESET (Lv${U64.to_str(st.level)} setup, seed and hint debt preserved) | ${ch_start_msg(st)}")
    } else if idle.ok {
        base = init(0)
        {
            current_path: base.current_path,
            raw_html: base.raw_html,
            doc: base.doc,
            history: base.history,
            show_links_only: base.show_links_only,
            validation: base.validation,
            has_validation: base.has_validation,
            steps: model.steps + 1,
            game: model.game,
            last_msg: "RESET (quest setup preserved: Lv${U64.to_str(idle.level)} seed=${U64.to_str(idle.seed)}; type challenge to play)",
        }
    } else {
        init(0)
    }
}

cmd_open : Model, Str -> Model
cmd_open = |model, raw_path| {
    target = trim_str(Line.sanitize(raw_path))
    eff_path = if target == "" { "/sample" } else { target }
    if !is_safe_url(eff_path) {
        with_msg(model, "ERR blocked_url=${eff_path}")
    } else {
        raw = sample_html_for_path(eff_path)
        doc = sanitize_html(raw)
        next_hist = if model.current_path != "" and model.current_path != eff_path {
            List.append(model.history, model.current_path)
        } else {
            model.history
        }
        {
            current_path: eff_path,
            raw_html: raw,
            doc: doc,
            history: next_hist,
            show_links_only: Bool.False,
            validation: model.validation,
            has_validation: model.has_validation,
            steps: model.steps + 1,
            game: model.game,
            last_msg: "OPENED: ${eff_path} links=${U64.to_str(List.len(doc.links))}",
        }
    }
}

cmd_follow : Model, Str -> Model
cmd_follow = |model, raw_idx| {
    n = RocText.digits_u64_or(trim_str(Line.sanitize(raw_idx)), 19, 0)
    if n < 1 or n > 9 or n > List.len(model.doc.links) {
        with_msg(model, "ERR invalid_link_index=${U64.to_str(n)}")
    } else {
        match List.get(model.doc.links, n - 1) {
            Err(_) => with_msg(model, "ERR invalid_link_index=${U64.to_str(n)}")
            Ok(lnk) =>
                if lnk.blocked or !is_safe_url(lnk.href) {
                    with_msg(model, "BLOCKED: unsafe link [${U64.to_str(n)}]")
                } else {
                    raw = sample_html_for_path(lnk.href)
                    doc = sanitize_html(raw)
                    next_hist = List.append(model.history, model.current_path)
                    {
                        current_path: lnk.href,
                        raw_html: raw,
                        doc: doc,
                        history: next_hist,
                        show_links_only: Bool.False,
                        validation: model.validation,
                        has_validation: model.has_validation,
                        steps: model.steps + 1,
                        game: model.game,
                        last_msg: "NAVIGATED: ${lnk.href}",
                    }
                }
        }
    }
}

cmd_back : Model -> Model
cmd_back = |model| {
    hlen = List.len(model.history)
    if hlen == 0 {
        with_msg(model, "BACK: history empty")
    } else {
        prev = List.get(model.history, hlen - 1) ?? "/sample"
        next_hist = List.sublist(model.history, { start: 0, len: hlen - 1 })
        raw = sample_html_for_path(prev)
        doc = sanitize_html(raw)
        {
            current_path: prev,
            raw_html: raw,
            doc: doc,
            history: next_hist,
            show_links_only: Bool.False,
            validation: model.validation,
            has_validation: model.has_validation,
            steps: model.steps + 1,
            game: model.game,
            last_msg: "NAVIGATED: ${prev}",
        }
    }
}

cmd_links : Model -> Model
cmd_links = |model| {
    {
        current_path: model.current_path,
        raw_html: model.raw_html,
        doc: model.doc,
        history: model.history,
        show_links_only: Bool.True,
        validation: model.validation,
        has_validation: model.has_validation,
        steps: model.steps + 1,
        game: model.game,
        last_msg: "LINKS count=${U64.to_str(List.len(model.doc.links))}",
    }
}

cmd_embed : Model -> Model
cmd_embed = |model| {
    raw = sample_html_for_path("/embed")
    doc = sanitize_html(raw)
    next_hist = if model.current_path != "/embed" {
        List.append(model.history, model.current_path)
    } else {
        model.history
    }
    {
        current_path: "/embed",
        raw_html: raw,
        doc: doc,
        history: next_hist,
        show_links_only: Bool.False,
        validation: model.validation,
        has_validation: model.has_validation,
        steps: model.steps + 1,
        game: model.game,
        last_msg: "EMBED slots=${U64.to_str(List.len(doc.embeds))} fallback=${doc.noscript_fallback}",
    }
}

cmd_sanitize : Model, Str -> Model
cmd_sanitize = |model, raw_html| {
    doc = sanitize_html(raw_html)
    {
        current_path: "/sanitized",
        raw_html: raw_html,
        doc: doc,
        history: model.history,
        show_links_only: Bool.False,
        validation: model.validation,
        has_validation: model.has_validation,
        steps: model.steps + 1,
        game: model.game,
        last_msg: "SANITIZED scripts=${U64.to_str(doc.stripped_scripts)} handlers=${U64.to_str(doc.stripped_handlers)} urls=${U64.to_str(doc.neutralized_urls)} links=${U64.to_str(List.len(doc.links))}",
    }
}

cmd_validate : Model, Str -> Model
cmd_validate = |model, raw_input| {
    rep = validate_markup(raw_input)
    codes_s = if List.is_empty(rep.codes) { "none" } else { Str.join_with(rep.codes, ",") }
    clamp_s = if rep.contrast_clamped {
        " clamp=${rep.contrast_requested}->${rep.contrast_effective}"
    } else {
        ""
    }
    {
        current_path: model.current_path,
        raw_html: model.raw_html,
        doc: model.doc,
        history: model.history,
        show_links_only: model.show_links_only,
        validation: rep,
        has_validation: Bool.True,
        steps: model.steps + 1,
        game: model.game,
        last_msg: "VALIDATE ok=${bool_to_str(rep.ok)} codes=${codes_s}${clamp_s}",
    }
}

with_msg : Model, Str -> Model
with_msg = |model, msg| {
    current_path: model.current_path,
    raw_html: model.raw_html,
    doc: model.doc,
    history: model.history,
    show_links_only: model.show_links_only,
    validation: model.validation,
    has_validation: model.has_validation,
    steps: model.steps + 1,
    game: model.game,
    last_msg: msg,
}

# --- Link Quest arcade challenge (additive; idle behaviour unchanged) ---
#
# State lives in Model.game: "" = idle with no setup, otherwise either
# "ch1:<level>:<round 0..6>:<lives>:<score>:<streak>:<correct>:<hints>:<hinted 0/1>:<phase p|w|l>"
# (additive ":<debt>:<seed>" suffix only when either is nonzero, so legacy
# snapshots stay byte-identical) or an idle setup marker
# "chidle:<level>:<debt>:<seed>" preserving level/debt/seed
# across challenge off and reset. Questions are a fixed table
# (ch_question/ch_answer/ch_hint_text) whose answers are verified against
# sample_html_for_path/sanitize_html/validate_markup above; the seed (and
# levels above 2) rotate the question order, seed 0 at Lv1/Lv2 is the
# original order. While a round is live the viewer/sanitizer/validator are
# locked (they are the answer oracle) and the page is pinned to /sample.

ChState : {
    level : U64,
    round : U64,
    lives : U64,
    score : U64,
    streak : U64,
    correct : U64,
    hints : U64,
    hinted : Bool,
    phase : Str,
    debt : U64,
    seed : U64,
}

ch_goal_text : Str
ch_goal_text = "GOAL: Answer 6 sanitizer questions before your 3 lives run out; correct streaks earn bonus points, hints cost points."

ch_idle_state : ChState
ch_idle_state = { level: 1, round: 0, lives: 3, score: 0, streak: 0, correct: 0, hints: 0, hinted: Bool.False, phase: "p", debt: 0, seed: 0 }

ch_fresh_state : U64, U64, U64 -> ChState
ch_fresh_state = |level, seed, debt| {
    level: ch_clamp(level, 1, 99),
    round: 0,
    lives: 3,
    score: 0,
    streak: 0,
    correct: 0,
    hints: 0,
    hinted: Bool.False,
    phase: "p",
    debt: debt,
    seed: seed,
}

ch_clamp : U64, U64, U64 -> U64
ch_clamp = |n, lo, hi| if n < lo { lo } else if n > hi { hi } else { n }

ch_encode : ChState -> Str
ch_encode = |st| {
    hinted_s = if st.hinted { "1" } else { "0" }
    base = "ch1:${U64.to_str(st.level)}:${U64.to_str(st.round)}:${U64.to_str(st.lives)}:${U64.to_str(st.score)}:${U64.to_str(st.streak)}:${U64.to_str(st.correct)}:${U64.to_str(st.hints)}:${hinted_s}:${st.phase}"
    if st.debt > 0 or st.seed > 0 {
        "${base}:${U64.to_str(st.debt)}:${U64.to_str(st.seed)}"
    } else {
        base
    }
}

# Parse + normalise to a reachable state: phase is derived from round/lives
# (never trusted), correct must equal round (each correct answer advances
# both), streak/hints are capped by what the round allows, score is capped
# at the maximum earnable by this round, and score/debt cannot both be
# positive (gains pay debt first). Forged snapshots clamp, never grant.
ch_parse : Str -> { ok : Bool, st : ChState }
ch_parse = |game| {
    if game == "" {
        { ok: Bool.False, st: ch_idle_state }
    } else {
        parts = ch_split_colon(Str.to_utf8(game))
        phase_raw = List.get(parts, 9) ?? ""
        if (List.get(parts, 0) ?? "") != "ch1" or (List.len(parts) != 10 and List.len(parts) != 12) or (phase_raw != "p" and phase_raw != "w" and phase_raw != "l") {
            { ok: Bool.False, st: ch_idle_state }
        } else {
            level_c = ch_clamp(ch_field_num(parts, 1), 1, 99)
            lives_c = ch_clamp(ch_field_num(parts, 3), 0, 3)
            round_raw = ch_clamp(ch_field_num(parts, 2), 0, 6)
            round_c = if lives_c == 0 and round_raw > 5 { 5 } else { round_raw }
            phase_c = if lives_c == 0 {
                "l"
            } else if round_c >= 6 {
                "w"
            } else {
                "p"
            }
            # A loss ends the current round without advancing it, so a hint
            # paid for on that round remains part of the reachable state.
            # Wins have advanced through all six rounds and have no current
            # hint marker to preserve.
            hinted_c = (phase_c == "p" or phase_c == "l") and (List.get(parts, 8) ?? "") == "1"
            hints_cap = if phase_c == "w" { round_c } else { round_c + 1 }
            hints_raw = ch_clamp(ch_field_num(parts, 7), 0, hints_cap)
            hints_c = if hinted_c and hints_raw == 0 { 1 } else { hints_raw }
            streak_cap = if phase_c == "l" { 0 } else { round_c }
            streak_raw = ch_clamp(ch_field_num(parts, 5), 0, streak_cap)
            streak_c = if phase_c == "w" and streak_raw == 0 { 1 } else { streak_raw }
            debt_raw = if List.len(parts) == 12 { ch_clamp(ch_field_num(parts, 10), 0, 100000) } else { 0 }
            seed_c = if List.len(parts) == 12 { ch_field_num(parts, 11) } else { 0 }
            score_raw = ch_clamp(ch_field_num(parts, 4), 0, ch_max_score(level_c, round_c))
            score_c = if score_raw > debt_raw { score_raw - debt_raw } else { 0 }
            debt_c = if debt_raw > score_raw { debt_raw - score_raw } else { 0 }
            {
                ok: Bool.True,
                st: {
                    level: level_c,
                    round: round_c,
                    lives: lives_c,
                    score: score_c,
                    streak: streak_c,
                    correct: round_c,
                    hints: hints_c,
                    hinted: hinted_c,
                    phase: phase_c,
                    debt: debt_c,
                    seed: seed_c,
                },
            }
        }
    }
}

# Maximum score earnable after `round` correct answers at `level`:
# sum over i<round of base(level, i) + i*25 (best-case streak bonus).
ch_max_score : U64, U64 -> U64
ch_max_score = |level, round| ch_max_score_loop(level, 0, round, 0)

ch_max_score_loop : U64, U64, U64, U64 -> U64
ch_max_score_loop = |level, i, round, acc| {
    if i >= round {
        acc
    } else {
        ch_max_score_loop(level, i + 1, round, acc + ch_base_points(level, i) + i * 25)
    }
}

# Idle setup marker: preserves level/debt/seed while no quest runs (hints
# are per-run; the debt is what survives). All-default setup encodes as ""
# so idle snapshots stay legacy-identical.
ch_idle_encode : U64, U64, U64 -> Str
ch_idle_encode = |level, debt, seed| {
    if level <= 1 and debt == 0 and seed == 0 {
        ""
    } else {
        "chidle:${U64.to_str(ch_clamp(level, 1, 99))}:${U64.to_str(debt)}:${U64.to_str(seed)}"
    }
}

ch_idle_parse : Str -> { ok : Bool, level : U64, debt : U64, seed : U64 }
ch_idle_parse = |game| {
    parts = ch_split_colon(Str.to_utf8(game))
    if game == "" or (List.get(parts, 0) ?? "") != "chidle" or List.len(parts) != 4 {
        { ok: Bool.False, level: 1, debt: 0, seed: 0 }
    } else {
        {
            ok: Bool.True,
            level: ch_clamp(ch_field_num(parts, 1), 1, 99),
            debt: ch_clamp(ch_field_num(parts, 2), 0, 100000),
            seed: ch_field_num(parts, 3),
        }
    }
}

ch_playing : Str -> Bool
ch_playing = |game| {
    parsed = ch_parse(game)
    parsed.ok and parsed.st.phase == "p"
}

# Effective question-table index: seed rotates the order (seed 0 = original),
# levels above 2 rotate further so harder runs are not identical replays.
ch_qidx : ChState -> U64
ch_qidx = |st| {
    level_rot = if st.level > 2 { (st.level - 2) % 6 } else { 0 }
    (st.round + st.seed % 6 + level_rot) % 6
}

ch_split_colon : List(U8) -> List(Str)
ch_split_colon = |bytes| ch_split_loop(bytes, 0, List.len(bytes), [], [])

ch_split_loop : List(U8), U64, U64, List(U8), List(Str) -> List(Str)
ch_split_loop = |bytes, idx, len, cur, acc| {
    if idx >= len {
        List.append(acc, RocText.text_of(cur))
    } else if RocText.byte_at(bytes, idx) == 58 {
        ch_split_loop(bytes, idx + 1, len, [], List.append(acc, RocText.text_of(cur)))
    } else {
        ch_split_loop(bytes, idx + 1, len, List.append(cur, RocText.byte_at(bytes, idx)), acc)
    }
}

ch_field_num : List(Str), U64 -> U64
ch_field_num = |parts, idx| RocText.digits_u64_or(List.get(parts, idx) ?? "", 19, 0)

ch_active : Str -> Bool
ch_active = |game| game != "" and ch_parse(game).ok

# Restored game string, normalised through ch_parse/ch_idle_parse so forged
# values clamp to reachable states. `malformed` distinguishes a present but
# unreadable game field from an absent/legacy one.
ch_restored_game : RocJson -> { game : Str, malformed : Bool }
ch_restored_game = |obj| {
    raw_game = RocJson.get_string_or(obj, "game", "")
    parsed = ch_parse(raw_game)
    idle = ch_idle_parse(raw_game)
    if raw_game == "" {
        { game: "", malformed: Bool.False }
    } else if parsed.ok {
        { game: ch_encode(parsed.st), malformed: Bool.False }
    } else if idle.ok {
        { game: ch_idle_encode(idle.level, idle.debt, idle.seed), malformed: Bool.False }
    } else {
        { game: "", malformed: Bool.True }
    }
}

# Starting a quest pins the page to /sample and clears any validation panel,
# so counts from a previously-open /xss page cannot answer questions.
ch_start_model : Model, ChState, Str -> Model
ch_start_model = |model, st, msg| {
    raw = sample_html_for_path("/sample")
    {
        current_path: "/sample",
        raw_html: raw,
        doc: sanitize_html(raw),
        history: model.history,
        show_links_only: Bool.False,
        validation: empty_validation,
        has_validation: Bool.False,
        steps: model.steps + 1,
        game: ch_encode(st),
        last_msg: msg,
    }
}

ch_with : Model, Str, Str -> Model
ch_with = |model, game, msg| {
    current_path: model.current_path,
    raw_html: model.raw_html,
    doc: model.doc,
    history: model.history,
    show_links_only: model.show_links_only,
    validation: model.validation,
    has_validation: model.has_validation,
    steps: model.steps + 1,
    game: game,
    last_msg: msg,
}

ch_is_digits : Str -> Bool
ch_is_digits = |s| {
    bytes = Str.to_utf8(s)
    List.len(bytes) > 0 and ch_digits_loop(bytes, 0, List.len(bytes))
}

ch_digits_loop : List(U8), U64, U64 -> Bool
ch_digits_loop = |bytes, idx, len| {
    if idx >= len {
        Bool.True
    } else {
        b = RocText.byte_at(bytes, idx)
        if b >= 48 and b <= 57 { ch_digits_loop(bytes, idx + 1, len) } else { Bool.False }
    }
}

# Fixed question table. Level 1 answers: 5, 3, 5, 2, 45, 6.
# Level 2+ (harder) answers: 6, 5, 3, 2, 4, 12.
ch_question : U64, U64 -> Str
ch_question = |level, round| {
    if level <= 1 {
        if round == 0 {
            "How many numbered links are on /sample?"
        } else if round == 1 {
            "Which link number on /sample goes to the QR Tool (/apps/qr)?"
        } else if round == 2 {
            "On /xss, how many dangerous URLs does the sanitizer neutralize?"
        } else if round == 3 {
            "On /xss, how many inline event handlers (on*=) are stripped?"
        } else if round == 4 {
            "The validator clamps contrast below its floor up to that floor; what is the floor times 10?"
        } else {
            "On /xss, which link number is the only safe (unblocked) link?"
        }
    } else {
        if round == 0 {
            "How many links in total (blocked plus safe) are on /xss?"
        } else if round == 1 {
            "Which link number on /sample goes to the Gemini Viewer (/apps/gemini-viewer)?"
        } else if round == 2 {
            "On /xss, stripped scripts plus stripped event handlers equals what?"
        } else if round == 3 {
            "On /embed, embed slots plus numbered links equals what?"
        } else if round == 4 {
            "How many distinct violation codes can the markup validator emit?"
        } else {
            "Links on /sample plus neutralized URLs on /xss plus stripped handlers on /xss equals what?"
        }
    }
}

ch_answer : U64, U64 -> U64
ch_answer = |level, round| {
    if level <= 1 {
        if round == 0 { 5 } else if round == 1 { 3 } else if round == 2 { 5 } else if round == 3 { 2 } else if round == 4 { 45 } else { 6 }
    } else {
        if round == 0 { 6 } else if round == 1 { 5 } else if round == 2 { 3 } else if round == 3 { 2 } else if round == 4 { 4 } else { 12 }
    }
}

ch_hint_text : U64, U64 -> Str
ch_hint_text = |level, round| {
    if level <= 1 {
        if round == 0 {
            "Count the [N] links on the pinned /sample page: Docs, Graph, QR, Gopher, Gemini."
        } else if round == 1 {
            "On /sample the order is Docs [1], Graph [2], then QR."
        } else if round == 2 {
            "javascript:, vbscript:, data:text/html, // and the backslash URL."
        } else if round == 3 {
            "The button on /xss carries onclick= and onerror=."
        } else if round == 4 {
            "Contrast below 4.5 is clamped to 4.5."
        } else {
            "Five /xss links are blocked; the Docs Viewer link after them is safe."
        }
    } else {
        if round == 0 {
            "Five blocked links plus one safe Docs Viewer link."
        } else if round == 1 {
            "Gemini is the last of the five /sample links."
        } else if round == 2 {
            "One script element plus onclick= and onerror=."
        } else if round == 3 {
            "One wasm embed-slot and one Back to Sample link."
        } else if round == 4 {
            "CSS_IMPORTANT_FORBIDDEN, UNNAMED_INTERACTIVE_CONTROL, BANNED_PRESENTATION_ATTR, DANGEROUS_URL_SCHEME."
        } else {
            "5 sample links + 5 neutralized URLs + 2 stripped handlers."
        }
    }
}

ch_base_points : U64, U64 -> U64
ch_base_points = |level, round| 100 + round * 50 + (ch_clamp(level, 1, 99) - 1) * 50

ch_hint_cost : U64 -> U64
ch_hint_cost = |level| 30 + (ch_clamp(level, 1, 99) - 1) * 10

ch_grade : ChState -> Str
ch_grade = |st| {
    if st.phase == "l" {
        "F"
    } else if st.lives == 3 and st.hints == 0 {
        "S"
    } else if st.lives >= 2 and st.hints <= 1 {
        "A"
    } else if st.hints <= 3 {
        "B"
    } else {
        "C"
    }
}

ch_round_disp : ChState -> U64
ch_round_disp = |st| if st.round >= 6 { 6 } else { st.round + 1 }

ch_hud : Str -> Str
ch_hud = |game| {
    parsed = ch_parse(game)
    if !parsed.ok {
        ""
    } else {
        st = parsed.st
        danger = if st.phase == "p" and st.lives == 1 { " DANGER: last life!" } else { "" }
        grade_s = if st.phase == "p" { "" } else { " Grade:${ch_grade(st)}" }
        debt_s = if st.debt > 0 { " Debt:${U64.to_str(st.debt)}" } else { "" }
        "LINK QUEST Lv${U64.to_str(st.level)} Round ${U64.to_str(ch_round_disp(st))}/6 Lives:${U64.to_str(st.lives)} Score:${U64.to_str(st.score)} Streak:${U64.to_str(st.streak)} Correct:${U64.to_str(st.correct)}/6 Hints:${U64.to_str(st.hints)}${debt_s}${grade_s}${danger}"
    }
}

ch_question_line : Str -> Str
ch_question_line = |game| {
    parsed = ch_parse(game)
    if !parsed.ok {
        ""
    } else if parsed.st.phase == "w" {
        "QUEST COMPLETE! Type next for a harder run, challenge restart for Lv1, or challenge off to exit."
    } else if parsed.st.phase == "l" {
        "QUEST FAILED. Type next to retry this level, challenge restart for Lv1, or challenge off to exit."
    } else {
        "Q${U64.to_str(ch_round_disp(parsed.st))}/6: ${ch_question(parsed.st.level, ch_qidx(parsed.st))} (answer <n>)"
    }
}

# Verbatim state-aware Buttons row: every label is exactly a command that
# works when typed in this state (the default-controls deck parses these).
buttons_line : Model -> Str
buttons_line = |model| "Buttons: ${Str.join_with(buttons_list(model), " | ")}"

buttons_list : Model -> List(Str)
buttons_list = |model| {
    parsed = ch_parse(model.game)
    if parsed.ok {
        ch_buttons_for_state(parsed.st)
    } else {
        follow_btn = first_safe_link(model, 0)
        base = ["challenge", "open /sample"]
        with_follow = if follow_btn > 0 {
            List.append(base, "follow ${U64.to_str(follow_btn)}")
        } else {
            base
        }
        with_back = if List.is_empty(model.history) {
            with_follow
        } else {
            List.append(with_follow, "back")
        }
        List.concat(with_back, ["links", "embed", "help", "reset"])
    }
}

first_safe_link : Model, U64 -> U64
first_safe_link = |model, idx| {
    if idx >= List.len(model.doc.links) {
        0
    } else {
        match List.get(model.doc.links, idx) {
            Ok(lnk) => if lnk.blocked { first_safe_link(model, idx + 1) } else { lnk.index }
            Err(_) => 0
        }
    }
}

ch_buttons_for_state : ChState -> List(Str)
ch_buttons_for_state = |st| {
    if st.phase == "p" {
        List.concat(ch_answer_options(st), ["hint", "challenge help", "challenge off"])
    } else {
        ["next", "challenge restart", "challenge off", "help"]
    }
}

ch_buttons_line_for_state : ChState -> Str
ch_buttons_line_for_state = |st| "Buttons: ${Str.join_with(ch_buttons_for_state(st), " | ")}"

# Four answer buttons per round (correct value plus near misses, rotated by
# round+seed so the correct slot moves); typing any number still works.
ch_answer_options : ChState -> List(Str)
ch_answer_options = |st| {
    ans = ch_answer(st.level, ch_qidx(st))
    step = if ans >= 10 { 5 } else { 1 }
    cands = [ans, ans + step, ans + step * 2, ans - step]
    rot = (st.round + st.seed) % 4
    rotated = if rot == 0 {
        cands
    } else if rot == 1 {
        [ans + step, ans + step * 2, ans - step, ans]
    } else if rot == 2 {
        [ans + step * 2, ans - step, ans, ans + step]
    } else {
        [ans - step, ans, ans + step, ans + step * 2]
    }
    List.map(rotated, |n| "answer ${U64.to_str(n)}")
}

ch_start_msg : ChState -> Str
ch_start_msg = |st| {
    harder = if st.level > 1 { " HARDER" } else { "" }
    seed_s = if st.seed > 0 { " Seed:${U64.to_str(st.seed)}" } else { "" }
    debt_s = if st.debt > 0 { " Debt:${U64.to_str(st.debt)} (gains pay debt first)" } else { "" }
    "LINK QUEST START Lv${U64.to_str(st.level)}${harder} Round 1/6 Lives:3 Score:0 Streak:0${seed_s}${debt_s} | ${ch_goal_text} | Q1/6: ${ch_question(st.level, ch_qidx(st))} (answer <n>) | hint (-${U64.to_str(ch_hint_cost(st.level))}, debt if score is short) | ${ch_buttons_line_for_state(st)}"
}

ch_handle_start : Model, Str -> Model
ch_handle_start = |model, rest| {
    sub = lowercase_ascii(trim_str(rest))
    parsed = ch_parse(model.game)
    idle = ch_idle_parse(model.game)
    setup_level = if parsed.ok { parsed.st.level } else if idle.ok { idle.level } else { 1 }
    setup_debt = if parsed.ok { parsed.st.debt } else if idle.ok { idle.debt } else { 0 }
    setup_seed = if parsed.ok { parsed.st.seed } else if idle.ok { idle.seed } else { 0 }
    if sub == "off" or sub == "quit" or sub == "stop" or sub == "exit" {
        if parsed.ok {
            marker = ch_idle_encode(parsed.st.level, parsed.st.debt, parsed.st.seed)
            ch_with(model, marker, "LINK QUEST OFF Score:${U64.to_str(parsed.st.score)} Correct:${U64.to_str(parsed.st.correct)}/6 (Lv${U64.to_str(parsed.st.level)} setup preserved; challenge resumes it)")
        } else {
            ch_with(model, model.game, "LINK QUEST OFF (already idle; type challenge to play)")
        }
    } else if sub == "help" {
        if parsed.ok {
            ch_with(model, model.game, ch_help_msg(parsed.st))
        } else {
            ch_with(model, model.game, "LINK QUEST HELP: type challenge to start 6 sanitizer questions with 3 lives; answer <n> or a bare number; hint costs points (debt at score 0); challenge seed <n> rotates question order; challenge off exits. | ${buttons_line(model)}")
        }
    } else if sub == "restart" {
        st = ch_fresh_state(1, setup_seed, setup_debt)
        ch_start_model(model, st, ch_start_msg(st))
    } else if sub == "seed" or Str.starts_with(sub, "seed ") {
        seed_rest = trim_str(split_command_and_rest(sub).rest)
        if parsed.ok and parsed.st.phase == "p" {
            ch_with(model, model.game, "NOTICE: seed is locked during a quest round; challenge off first, then challenge seed <n>")
        } else if !ch_is_digits(seed_rest) {
            ch_with(model, model.game, "NOTICE: challenge seed needs one number: challenge seed <n>")
        } else {
            new_seed = RocText.digits_u64_or(seed_rest, 19, 0)
            if parsed.ok {
                nxt = {
                    level: parsed.st.level,
                    round: parsed.st.round,
                    lives: parsed.st.lives,
                    score: parsed.st.score,
                    streak: parsed.st.streak,
                    correct: parsed.st.correct,
                    hints: parsed.st.hints,
                    hinted: parsed.st.hinted,
                    phase: parsed.st.phase,
                    debt: parsed.st.debt,
                    seed: new_seed,
                }
                ch_with(model, ch_encode(nxt), "LINK QUEST SEED ${U64.to_str(new_seed)} set for the next run; type next to play it")
            } else {
                marker = ch_idle_encode(setup_level, setup_debt, new_seed)
                ch_with(model, marker, "LINK QUEST SEED ${U64.to_str(new_seed)} set (question order rotates); type challenge to play")
            }
        }
    } else if sub == "" {
        if parsed.ok {
            ch_with(model, model.game, "${ch_hud(model.game)} | ${ch_question_line(model.game)} | ${buttons_line(model)}")
        } else {
            st = ch_fresh_state(setup_level, setup_seed, setup_debt)
            ch_start_model(model, st, ch_start_msg(st))
        }
    } else {
        ch_with(model, model.game, "NOTICE: challenge usage: challenge | challenge restart | challenge off | challenge help | challenge seed <n>")
    }
}

ch_help_msg : ChState -> Str
ch_help_msg = |st| {
    next_s = if st.phase == "w" {
        "next after a win = harder level"
    } else if st.phase == "l" {
        "next after a loss = retry this level"
    } else {
        "next unlocks when the quest finishes"
    }
    "LINK QUEST HELP: answer <n> or bare number | hint (-${U64.to_str(ch_hint_cost(st.level))} pts once per round, debt if score is short) | ${next_s} | challenge restart = Lv1 (debt/seed kept) | challenge off = exit (setup kept) | browsing/sanitize/validate locked while a round is live | ${ch_buttons_line_for_state(st)} | ${ch_hud(ch_encode(st))} | ${ch_question_line(ch_encode(st))}"
}

ch_handle_active : Model, Str, Str -> Model
ch_handle_active = |model, cmd, rest| {
    parsed = ch_parse(model.game)
    if !parsed.ok {
        ch_with(model, "", "NOTICE: saved quest was unreadable and discarded; type challenge to play")
    } else if (cmd == "help" or cmd == "hint" or cmd == "next") and rest != "" {
        ch_with(model, model.game, "NOTICE: '${cmd}' takes no extra words (nothing done) | ${ch_question_line(model.game)}")
    } else if cmd == "help" {
        ch_with(model, model.game, ch_help_msg(parsed.st))
    } else if cmd == "hint" {
        ch_do_hint(model, parsed.st)
    } else if cmd == "next" {
        ch_do_next(model, parsed.st)
    } else {
        ch_do_answer(model, parsed.st, cmd, rest)
    }
}

ch_do_next : Model, ChState -> Model
ch_do_next = |model, st| {
    if st.phase == "p" {
        ch_with(model, model.game, "NOTICE: next is locked: finish this quest first (Round ${U64.to_str(ch_round_disp(st))}/6), or challenge off to exit | ${ch_question_line(model.game)}")
    } else if st.phase == "w" {
        nxt = ch_fresh_state(st.level + 1, st.seed, 0)
        ch_start_model(model, nxt, ch_start_msg(nxt))
    } else {
        nxt = ch_fresh_state(st.level, st.seed, st.debt)
        ch_start_model(model, nxt, "RETRY Lv${U64.to_str(st.level)} (same level after a loss) | ${ch_start_msg(nxt)}")
    }
}

ch_do_hint : Model, ChState -> Model
ch_do_hint = |model, st| {
    if st.phase != "p" {
        ch_with(model, model.game, "NOTICE: hint unavailable: quest finished | ${ch_question_line(model.game)}")
    } else if st.hinted {
        ch_with(model, model.game, "HINT (already paid) Score:${U64.to_str(st.score)}: ${ch_hint_text(st.level, ch_qidx(st))} | ${ch_question_line(model.game)}")
    } else {
        cost = ch_hint_cost(st.level)
        new_score = if st.score >= cost { st.score - cost } else { 0 }
        new_debt = if st.score >= cost { st.debt } else { st.debt + (cost - st.score) }
        nxt = {
            level: st.level,
            round: st.round,
            lives: st.lives,
            score: new_score,
            streak: st.streak,
            correct: st.correct,
            hints: st.hints + 1,
            hinted: Bool.True,
            phase: st.phase,
            debt: new_debt,
            seed: st.seed,
        }
        debt_s = if new_debt > 0 { " Debt:${U64.to_str(new_debt)}" } else { "" }
        ch_with(model, ch_encode(nxt), "HINT (-${U64.to_str(cost)}) Score:${U64.to_str(new_score)}${debt_s}: ${ch_hint_text(st.level, ch_qidx(st))} | ${ch_question_line(ch_encode(nxt))}")
    }
}

ch_do_answer : Model, ChState, Str, Str -> Model
ch_do_answer = |model, st, cmd, rest| {
    ans_raw = if cmd == "answer" { trim_str(rest) } else { cmd }
    ans_s = strip_brackets(ans_raw)
    if cmd != "answer" and rest != "" {
        ch_with(model, model.game, "NOTICE: a bare answer takes no extra words: answer <n> (nothing done) | ${ch_question_line(model.game)}")
    } else if has_space_or_tab(ans_raw) {
        ch_with(model, model.game, "NOTICE: answer takes one number only: answer <n> (nothing done) | ${ch_question_line(model.game)}")
    } else if st.phase != "p" {
        ch_with(model, model.game, "NOTICE: quest already finished Score:${U64.to_str(st.score)} Grade:${ch_grade(st)} | ${ch_question_line(model.game)}")
    } else if !ch_is_digits(ans_s) {
        ch_with(model, model.game, "NOTICE: answer needs a number: answer <n> | ${ch_question_line(model.game)}")
    } else {
        guess = RocText.digits_u64_or(ans_s, 19, 0)
        wanted = ch_answer(st.level, ch_qidx(st))
        if guess == wanted {
            gain = ch_base_points(st.level, st.round) + st.streak * 25
            new_round = st.round + 1
            won = new_round >= 6
            new_score = if gain >= st.debt { st.score + (gain - st.debt) } else { st.score }
            new_debt = if gain >= st.debt { 0 } else { st.debt - gain }
            nxt = {
                level: st.level,
                round: new_round,
                lives: st.lives,
                score: new_score,
                streak: st.streak + 1,
                correct: st.correct + 1,
                hints: st.hints,
                hinted: Bool.False,
                phase: if won { "w" } else { "p" },
                debt: new_debt,
                seed: st.seed,
            }
            debt_s = if new_debt > 0 { " Debt:${U64.to_str(new_debt)}" } else { "" }
            if won {
                ch_with(model, ch_encode(nxt), "CORRECT +${U64.to_str(gain)} QUEST COMPLETE! WIN Score:${U64.to_str(nxt.score)}${debt_s} Lives:${U64.to_str(nxt.lives)} Streak:${U64.to_str(nxt.streak)} Grade:${ch_grade(nxt)} | next = harder Lv${U64.to_str(st.level + 1)} | challenge off = exit | ${ch_buttons_line_for_state(nxt)}")
            } else {
                ch_with(model, ch_encode(nxt), "CORRECT +${U64.to_str(gain)} Score:${U64.to_str(nxt.score)}${debt_s} Streak:${U64.to_str(nxt.streak)} Lives:${U64.to_str(nxt.lives)} | ${ch_question_line(ch_encode(nxt))}")
            }
        } else {
            new_lives = if st.lives > 0 { st.lives - 1 } else { 0 }
            lost = new_lives == 0
            nxt = {
                level: st.level,
                round: st.round,
                lives: new_lives,
                score: st.score,
                streak: 0,
                correct: st.correct,
                hints: st.hints,
                hinted: st.hinted,
                phase: if lost { "l" } else { "p" },
                debt: st.debt,
                seed: st.seed,
            }
            if lost {
                ch_with(model, ch_encode(nxt), "WRONG QUEST FAILED LOSE Lives:0 Score:${U64.to_str(nxt.score)} Grade:F Answer was ${U64.to_str(wanted)} | next = retry Lv${U64.to_str(st.level)} | challenge restart = Lv1 | challenge off = exit | ${ch_buttons_line_for_state(nxt)}")
            } else {
                danger = if new_lives == 1 { " DANGER: last life!" } else { "" }
                ch_with(model, ch_encode(nxt), "WRONG -1 life Lives:${U64.to_str(new_lives)} Streak:0${danger} | retry: ${ch_question_line(ch_encode(nxt))}")
            }
        }
    }
}

ch_record_fields : Model -> List({ key : Str, value : RocJson })
ch_record_fields = |model| {
    if ch_active(model.game) {
        [
            { key: "challenge", value: RocJson.String(model.game) },
            { key: "challenge_hud", value: RocJson.String(ch_hud(model.game)) },
            { key: "challenge_goal", value: RocJson.String(ch_goal_text) },
            { key: "challenge_question", value: RocJson.String(ch_question_line(model.game)) },
            { key: "challenge_buttons", value: RocJson.String(buttons_line(model)) },
        ]
    } else {
        []
    }
}

ch_snapshot_fields : Model -> List({ key : Str, value : RocJson })
ch_snapshot_fields = |model| {
    if model.game == "" {
        []
    } else {
        [{ key: "game", value: RocJson.String(model.game) }]
    }
}

# --- Real Byte-Level HTML Sanitizer ---

AttrPair : { name : Str, value : Str }

SanitizeAcc : {
    title : Str,
    lines : List(Str),
    cur_line : List(U8),
    links : List(HtmlLink),
    embeds : List(EmbedSpec),
    noscript_fallback : Str,
    in_anchor : Bool,
    anchor_href : Str,
    anchor_blocked : Bool,
    anchor_buf : List(U8),
    in_h1 : Bool,
    h1_buf : List(U8),
    stripped_scripts : U64,
    stripped_handlers : U64,
    neutralized_urls : U64,
}

sanitize_html : Str -> SanitizedDoc
sanitize_html = |raw| {
    bytes = Str.to_utf8(raw)
    init_acc : SanitizeAcc
    init_acc = {
        title: "",
        lines: [],
        cur_line: [],
        links: [],
        embeds: [],
        noscript_fallback: "",
        in_anchor: Bool.False,
        anchor_href: "",
        anchor_blocked: Bool.False,
        anchor_buf: [],
        in_h1: Bool.False,
        h1_buf: [],
        stripped_scripts: 0,
        stripped_handlers: 0,
        neutralized_urls: 0,
    }
    res = sanitize_walk(bytes, 0, List.len(bytes), init_acc)
    final_lines = flush_line(res.lines, res.cur_line)
    {
        title: if res.title == "" { "HTML Document" } else { res.title },
        text_lines: final_lines,
        links: res.links,
        embeds: res.embeds,
        noscript_fallback: res.noscript_fallback,
        stripped_scripts: res.stripped_scripts,
        stripped_handlers: res.stripped_handlers,
        neutralized_urls: res.neutralized_urls,
    }
}

sanitize_walk : List(U8), U64, U64, SanitizeAcc -> SanitizeAcc
sanitize_walk = |bytes, idx, len, acc| {
    if idx >= len {
        acc
    } else {
        b = RocText.byte_at(bytes, idx)
        if b == 60 {
            # '<'
            gt = find_tag_end(bytes, idx + 1, len)
            tag_inner = if gt > idx + 1 {
                List.sublist(bytes, { start: idx + 1, len: gt - idx - 1 })
            } else {
                []
            }
            next_pos = if gt < len { gt + 1 } else { len }
            parsed = parse_tag(tag_inner)
            if parsed.is_close {
                next_acc = handle_close_tag(parsed.name, acc)
                sanitize_walk(bytes, next_pos, len, next_acc)
            } else if parsed.name == "script" {
                after_script = skip_until_close_tag(bytes, next_pos, len, [115, 99, 114, 105, 112, 116])
                sanitize_walk(bytes, after_script, len, {
                    title: acc.title,
                    lines: acc.lines,
                    cur_line: acc.cur_line,
                    links: acc.links,
                    embeds: acc.embeds,
                    noscript_fallback: acc.noscript_fallback,
                    in_anchor: acc.in_anchor,
                    anchor_href: acc.anchor_href,
                    anchor_blocked: acc.anchor_blocked,
                    anchor_buf: acc.anchor_buf,
                    in_h1: acc.in_h1,
                    h1_buf: acc.h1_buf,
                    stripped_scripts: acc.stripped_scripts + 1,
                    stripped_handlers: acc.stripped_handlers,
                    neutralized_urls: acc.neutralized_urls,
                })
            } else if parsed.name == "style" {
                after_style = skip_until_close_tag(bytes, next_pos, len, [115, 116, 121, 108, 101])
                sanitize_walk(bytes, after_style, len, acc)
            } else if parsed.name == "noscript" {
                close_info = extract_until_close_tag(bytes, next_pos, len, [110, 111, 115, 99, 114, 105, 112, 116])
                fb = trim_str(Line.sanitize(decode_entities_to_str(close_info.inner)))
                sanitize_walk(bytes, close_info.next, len, {
                    title: acc.title,
                    lines: acc.lines,
                    cur_line: acc.cur_line,
                    links: acc.links,
                    embeds: acc.embeds,
                    noscript_fallback: fb,
                    in_anchor: acc.in_anchor,
                    anchor_href: acc.anchor_href,
                    anchor_blocked: acc.anchor_blocked,
                    anchor_buf: acc.anchor_buf,
                    in_h1: acc.in_h1,
                    h1_buf: acc.h1_buf,
                    stripped_scripts: acc.stripped_scripts,
                    stripped_handlers: acc.stripped_handlers,
                    neutralized_urls: acc.neutralized_urls,
                })
            } else {
                next_acc = handle_open_tag(parsed.name, parsed.attrs, acc)
                sanitize_walk(bytes, next_pos, len, next_acc)
            }
        } else {
            # Text run until next '<'
            next_lt = find_byte_from(bytes, 60, idx, len)
            seg = List.sublist(bytes, { start: idx, len: next_lt - idx })
            decoded = decode_entities_bytes(seg)
            next_acc = append_text_bytes(acc, decoded)
            sanitize_walk(bytes, next_lt, len, next_acc)
        }
    }
}

handle_open_tag : Str, List(AttrPair), SanitizeAcc -> SanitizeAcc
handle_open_tag = |tag, attrs, acc| {
    handler_drops = List.count_if(attrs, |a| Str.starts_with(a.name, "on"))
    acc1 = {
        title: acc.title,
        lines: acc.lines,
        cur_line: acc.cur_line,
        links: acc.links,
        embeds: acc.embeds,
        noscript_fallback: acc.noscript_fallback,
        in_anchor: acc.in_anchor,
        anchor_href: acc.anchor_href,
        anchor_blocked: acc.anchor_blocked,
        anchor_buf: acc.anchor_buf,
        in_h1: acc.in_h1,
        h1_buf: acc.h1_buf,
        stripped_scripts: acc.stripped_scripts,
        stripped_handlers: acc.stripped_handlers + handler_drops,
        neutralized_urls: acc.neutralized_urls,
    }
    if tag == "a" {
        raw_href = find_attr(attrs, "href", "")
        safe = is_safe_url(raw_href)
        href_out = if safe { trim_str(Line.sanitize(raw_href)) } else { "#blocked" }
        url_drops = if raw_href != "" and !safe { 1 } else { 0 }
        {
            title: acc1.title,
            lines: acc1.lines,
            cur_line: acc1.cur_line,
            links: acc1.links,
            embeds: acc1.embeds,
            noscript_fallback: acc1.noscript_fallback,
            in_anchor: Bool.True,
            anchor_href: href_out,
            anchor_blocked: !safe,
            anchor_buf: [],
            in_h1: acc1.in_h1,
            h1_buf: acc1.h1_buf,
            stripped_scripts: acc1.stripped_scripts,
            stripped_handlers: acc1.stripped_handlers,
            neutralized_urls: acc1.neutralized_urls + url_drops,
        }
    } else if tag == "embed-slot" or tag == "roc-wasm-app" {
        kind = find_attr(attrs, "kind", "wasm")
        app_id = find_attr(attrs, "app", "html-viewer")
        slot = find_attr(attrs, "slot", "main")
        raw_src = find_attr(attrs, "src", "")
        safe_src = if is_safe_url(raw_src) { trim_str(Line.sanitize(raw_src)) } else { "" }
        fb = Line.sanitize(find_attr(attrs, "fallback", "Embedded content unavailable"))
        emb : EmbedSpec
        emb = { kind: kind, app_id: app_id, slot: slot, src: safe_src, fallback: fb }
        flushed = flush_line(acc1.lines, acc1.cur_line)
        {
            title: acc1.title,
            lines: List.append(flushed, "[EMBED-SLOT kind=${kind} app=${app_id} slot=${slot}]"),
            cur_line: [],
            links: acc1.links,
            embeds: List.append(acc1.embeds, emb),
            noscript_fallback: if acc1.noscript_fallback == "" { fb } else { acc1.noscript_fallback },
            in_anchor: acc1.in_anchor,
            anchor_href: acc1.anchor_href,
            anchor_blocked: acc1.anchor_blocked,
            anchor_buf: acc1.anchor_buf,
            in_h1: acc1.in_h1,
            h1_buf: acc1.h1_buf,
            stripped_scripts: acc1.stripped_scripts,
            stripped_handlers: acc1.stripped_handlers,
            neutralized_urls: acc1.neutralized_urls,
        }
    } else if tag == "h1" {
        flushed = flush_line(acc1.lines, acc1.cur_line)
        {
            title: acc1.title,
            lines: flushed,
            cur_line: [],
            links: acc1.links,
            embeds: acc1.embeds,
            noscript_fallback: acc1.noscript_fallback,
            in_anchor: acc1.in_anchor,
            anchor_href: acc1.anchor_href,
            anchor_blocked: acc1.anchor_blocked,
            anchor_buf: acc1.anchor_buf,
            in_h1: Bool.True,
            h1_buf: [],
            stripped_scripts: acc1.stripped_scripts,
            stripped_handlers: acc1.stripped_handlers,
            neutralized_urls: acc1.neutralized_urls,
        }
    } else if is_block_tag(tag) {
        flushed = flush_line(acc1.lines, acc1.cur_line)
        {
            title: acc1.title,
            lines: flushed,
            cur_line: [],
            links: acc1.links,
            embeds: acc1.embeds,
            noscript_fallback: acc1.noscript_fallback,
            in_anchor: acc1.in_anchor,
            anchor_href: acc1.anchor_href,
            anchor_blocked: acc1.anchor_blocked,
            anchor_buf: acc1.anchor_buf,
            in_h1: acc1.in_h1,
            h1_buf: acc1.h1_buf,
            stripped_scripts: acc1.stripped_scripts,
            stripped_handlers: acc1.stripped_handlers,
            neutralized_urls: acc1.neutralized_urls,
        }
    } else {
        acc1
    }
}

handle_close_tag : Str, SanitizeAcc -> SanitizeAcc
handle_close_tag = |tag, acc| {
    if tag == "a" and acc.in_anchor {
        label = collapse_spaces(Line.sanitize(RocText.text_of(acc.anchor_buf)))
        final_label = if label == "" { acc.anchor_href } else { label }
        next_idx = List.len(acc.links) + 1
        lnk : HtmlLink
        lnk = {
            index: next_idx,
            label: final_label,
            href: acc.anchor_href,
            blocked: acc.anchor_blocked,
        }
        badge = "[${U64.to_str(next_idx)}] ${final_label}"
        next_cur = if List.is_empty(acc.cur_line) {
            Str.to_utf8(badge)
        } else {
            List.concat(List.append(acc.cur_line, 32), Str.to_utf8(badge))
        }
        {
            title: acc.title,
            lines: acc.lines,
            cur_line: next_cur,
            links: List.append(acc.links, lnk),
            embeds: acc.embeds,
            noscript_fallback: acc.noscript_fallback,
            in_anchor: Bool.False,
            anchor_href: "",
            anchor_blocked: Bool.False,
            anchor_buf: [],
            in_h1: acc.in_h1,
            h1_buf: acc.h1_buf,
            stripped_scripts: acc.stripped_scripts,
            stripped_handlers: acc.stripped_handlers,
            neutralized_urls: acc.neutralized_urls,
        }
    } else if tag == "h1" and acc.in_h1 {
        h1_text = collapse_spaces(Line.sanitize(RocText.text_of(acc.h1_buf)))
        next_title = if acc.title == "" and h1_text != "" { h1_text } else { acc.title }
        next_lines = if h1_text == "" { acc.lines } else { List.append(acc.lines, "# ${h1_text}") }
        {
            title: next_title,
            lines: next_lines,
            cur_line: [],
            links: acc.links,
            embeds: acc.embeds,
            noscript_fallback: acc.noscript_fallback,
            in_anchor: acc.in_anchor,
            anchor_href: acc.anchor_href,
            anchor_blocked: acc.anchor_blocked,
            anchor_buf: acc.anchor_buf,
            in_h1: Bool.False,
            h1_buf: [],
            stripped_scripts: acc.stripped_scripts,
            stripped_handlers: acc.stripped_handlers,
            neutralized_urls: acc.neutralized_urls,
        }
    } else if is_block_tag(tag) {
        {
            title: acc.title,
            lines: flush_line(acc.lines, acc.cur_line),
            cur_line: [],
            links: acc.links,
            embeds: acc.embeds,
            noscript_fallback: acc.noscript_fallback,
            in_anchor: acc.in_anchor,
            anchor_href: acc.anchor_href,
            anchor_blocked: acc.anchor_blocked,
            anchor_buf: acc.anchor_buf,
            in_h1: acc.in_h1,
            h1_buf: acc.h1_buf,
            stripped_scripts: acc.stripped_scripts,
            stripped_handlers: acc.stripped_handlers,
            neutralized_urls: acc.neutralized_urls,
        }
    } else {
        acc
    }
}

append_text_bytes : SanitizeAcc, List(U8) -> SanitizeAcc
append_text_bytes = |acc, seg| {
    if acc.in_anchor {
        {
            title: acc.title,
            lines: acc.lines,
            cur_line: acc.cur_line,
            links: acc.links,
            embeds: acc.embeds,
            noscript_fallback: acc.noscript_fallback,
            in_anchor: acc.in_anchor,
            anchor_href: acc.anchor_href,
            anchor_blocked: acc.anchor_blocked,
            anchor_buf: List.concat(acc.anchor_buf, seg),
            in_h1: acc.in_h1,
            h1_buf: acc.h1_buf,
            stripped_scripts: acc.stripped_scripts,
            stripped_handlers: acc.stripped_handlers,
            neutralized_urls: acc.neutralized_urls,
        }
    } else if acc.in_h1 {
        {
            title: acc.title,
            lines: acc.lines,
            cur_line: acc.cur_line,
            links: acc.links,
            embeds: acc.embeds,
            noscript_fallback: acc.noscript_fallback,
            in_anchor: acc.in_anchor,
            anchor_href: acc.anchor_href,
            anchor_blocked: acc.anchor_blocked,
            anchor_buf: acc.anchor_buf,
            in_h1: acc.in_h1,
            h1_buf: List.concat(acc.h1_buf, seg),
            stripped_scripts: acc.stripped_scripts,
            stripped_handlers: acc.stripped_handlers,
            neutralized_urls: acc.neutralized_urls,
        }
    } else {
        {
            title: acc.title,
            lines: acc.lines,
            cur_line: List.concat(acc.cur_line, seg),
            links: acc.links,
            embeds: acc.embeds,
            noscript_fallback: acc.noscript_fallback,
            in_anchor: acc.in_anchor,
            anchor_href: acc.anchor_href,
            anchor_blocked: acc.anchor_blocked,
            anchor_buf: acc.anchor_buf,
            in_h1: acc.in_h1,
            h1_buf: acc.h1_buf,
            stripped_scripts: acc.stripped_scripts,
            stripped_handlers: acc.stripped_handlers,
            neutralized_urls: acc.neutralized_urls,
        }
    }
}

flush_line : List(Str), List(U8) -> List(Str)
flush_line = |lines, cur| {
    text = collapse_spaces(Line.sanitize(RocText.text_of(cur)))
    if text == "" { lines } else { List.append(lines, text) }
}

is_block_tag : Str -> Bool
is_block_tag = |t| {
    t == "p"
    or t == "div"
    or t == "li"
    or t == "ul"
    or t == "ol"
    or t == "br"
    or t == "h1"
    or t == "h2"
    or t == "h3"
    or t == "h4"
    or t == "h5"
    or t == "h6"
    or t == "main"
    or t == "article"
    or t == "section"
    or t == "header"
    or t == "footer"
    or t == "button"
}

find_tag_end : List(U8), U64, U64 -> U64
find_tag_end = |bytes, idx, len| find_tag_end_loop(bytes, idx, len, 0)

find_tag_end_loop : List(U8), U64, U64, U8 -> U64
find_tag_end_loop = |bytes, idx, len, quote| {
    if idx >= len {
        len
    } else {
        b = RocText.byte_at(bytes, idx)
        if quote != 0 {
            if b == quote {
                find_tag_end_loop(bytes, idx + 1, len, 0)
            } else {
                find_tag_end_loop(bytes, idx + 1, len, quote)
            }
        } else if b == 34 or b == 39 {
            find_tag_end_loop(bytes, idx + 1, len, b)
        } else if b == 62 {
            idx
        } else {
            find_tag_end_loop(bytes, idx + 1, len, 0)
        }
    }
}

parse_tag : List(U8) -> { is_close : Bool, name : Str, attrs : List(AttrPair) }
parse_tag = |raw_bytes| {
    trimmed = trim_ascii_bytes(raw_bytes)
    tlen = List.len(trimmed)
    if tlen == 0 {
        { is_close: Bool.False, name: "", attrs: [] }
    } else {
        is_close = RocText.byte_at(trimmed, 0) == 47
        start = if is_close { 1 } else { 0 }
        name_start = skip_ws(trimmed, start, tlen)
        name_end = scan_tag_name(trimmed, name_start, tlen)
        name_bytes = List.sublist(trimmed, { start: name_start, len: name_end - name_start })
        attrs = if is_close { [] } else { parse_attrs(trimmed, name_end, tlen, []) }
        {
            is_close: is_close,
            name: RocText.text_of(RocText.lowercase_bytes(name_bytes)),
            attrs: attrs,
        }
    }
}

scan_tag_name : List(U8), U64, U64 -> U64
scan_tag_name = |bytes, idx, len| {
    if idx >= len {
        len
    } else {
        b = RocText.byte_at(bytes, idx)
        if b == 32 or b == 9 or b == 10 or b == 13 or b == 47 or b == 62 {
            idx
        } else {
            scan_tag_name(bytes, idx + 1, len)
        }
    }
}

parse_attrs : List(U8), U64, U64, List(AttrPair) -> List(AttrPair)
parse_attrs = |bytes, idx, len, acc| {
    s = skip_ws(bytes, idx, len)
    if s >= len {
        acc
    } else if RocText.byte_at(bytes, s) == 47 {
        acc
    } else {
        k_end = scan_attr_key(bytes, s, len)
        if k_end == s {
            parse_attrs(bytes, s + 1, len, acc)
        } else {
            key_s = RocText.text_of(RocText.lowercase_bytes(List.sublist(bytes, { start: s, len: k_end - s })))
            after_k = skip_ws(bytes, k_end, len)
            if after_k < len and RocText.byte_at(bytes, after_k) == 61 {
                v_start = skip_ws(bytes, after_k + 1, len)
                if v_start >= len {
                    List.append(acc, { name: key_s, value: "" })
                } else {
                    q = RocText.byte_at(bytes, v_start)
                    if q == 34 or q == 39 {
                        v_end = find_byte_from(bytes, q, v_start + 1, len)
                        val_b = List.sublist(bytes, { start: v_start + 1, len: v_end - v_start - 1 })
                        next_i = if v_end < len { v_end + 1 } else { len }
                        parse_attrs(bytes, next_i, len, List.append(acc, { name: key_s, value: decode_entities_to_str(val_b) }))
                    } else {
                        v_end = scan_unquoted_val(bytes, v_start, len)
                        val_b = List.sublist(bytes, { start: v_start, len: v_end - v_start })
                        parse_attrs(bytes, v_end, len, List.append(acc, { name: key_s, value: decode_entities_to_str(val_b) }))
                    }
                }
            } else {
                parse_attrs(bytes, after_k, len, List.append(acc, { name: key_s, value: "" }))
            }
        }
    }
}

scan_attr_key : List(U8), U64, U64 -> U64
scan_attr_key = |bytes, idx, len| {
    if idx >= len {
        len
    } else {
        b = RocText.byte_at(bytes, idx)
        if b == 61 or b == 32 or b == 9 or b == 10 or b == 13 or b == 47 or b == 62 {
            idx
        } else {
            scan_attr_key(bytes, idx + 1, len)
        }
    }
}

scan_unquoted_val : List(U8), U64, U64 -> U64
scan_unquoted_val = |bytes, idx, len| {
    if idx >= len {
        len
    } else {
        b = RocText.byte_at(bytes, idx)
        if b == 32 or b == 9 or b == 10 or b == 13 or b == 62 {
            idx
        } else {
            scan_unquoted_val(bytes, idx + 1, len)
        }
    }
}

find_attr : List(AttrPair), Str, Str -> Str
find_attr = |attrs, wanted, fallback| {
    List.fold(attrs, fallback, |found, a| if a.name == wanted { a.value } else { found })
}

skip_until_close_tag : List(U8), U64, U64, List(U8) -> U64
skip_until_close_tag = |bytes, idx, len, target_lower| {
    extract_until_close_tag(bytes, idx, len, target_lower).next
}

extract_until_close_tag : List(U8), U64, U64, List(U8) -> { inner : List(U8), next : U64 }
extract_until_close_tag = |bytes, start, len, target_lower| {
    pos = find_close_tag_pos(bytes, start, len, target_lower)
    if pos >= len {
        { inner: List.sublist(bytes, { start: start, len: len - start }), next: len }
    } else {
        gt = find_byte_from(bytes, 62, pos, len)
        after = if gt < len { gt + 1 } else { len }
        { inner: List.sublist(bytes, { start: start, len: pos - start }), next: after }
    }
}

find_close_tag_pos : List(U8), U64, U64, List(U8) -> U64
find_close_tag_pos = |bytes, idx, len, target_lower| {
    tlen = List.len(target_lower)
    if idx + 2 + tlen > len {
        len
    } else if RocText.byte_at(bytes, idx) == 60 and RocText.byte_at(bytes, idx + 1) == 47 and matches_ci(bytes, idx + 2, target_lower, 0, tlen) {
        idx
    } else {
        find_close_tag_pos(bytes, idx + 1, len, target_lower)
    }
}

decode_entities_to_str : List(U8) -> Str
decode_entities_to_str = |bytes| RocText.text_of(decode_entities_bytes(bytes))

decode_entities_bytes : List(U8) -> List(U8)
decode_entities_bytes = |bytes| decode_ent_loop(bytes, 0, List.len(bytes), [])

decode_ent_loop : List(U8), U64, U64, List(U8) -> List(U8)
decode_ent_loop = |bytes, idx, len, acc| {
    if idx >= len {
        acc
    } else if RocText.byte_at(bytes, idx) == 38 {
        if matches_ci(bytes, idx, [38, 97, 109, 112, 59], 0, 5) {
            decode_ent_loop(bytes, idx + 5, len, List.append(acc, 38))
        } else if matches_ci(bytes, idx, [38, 108, 116, 59], 0, 4) {
            decode_ent_loop(bytes, idx + 4, len, List.append(acc, 60))
        } else if matches_ci(bytes, idx, [38, 103, 116, 59], 0, 4) {
            decode_ent_loop(bytes, idx + 4, len, List.append(acc, 62))
        } else if matches_ci(bytes, idx, [38, 113, 117, 111, 116, 59], 0, 6) {
            decode_ent_loop(bytes, idx + 6, len, List.append(acc, 34))
        } else if matches_ci(bytes, idx, [38, 35, 51, 57, 59], 0, 5) {
            decode_ent_loop(bytes, idx + 5, len, List.append(acc, 39))
        } else {
            decode_ent_loop(bytes, idx + 1, len, List.append(acc, 38))
        }
    } else {
        decode_ent_loop(bytes, idx + 1, len, List.append(acc, RocText.byte_at(bytes, idx)))
    }
}

# --- URL Safety Check (blocks javascript:, vbscript:, data:text/html, //, /\) ---

is_safe_url : Str -> Bool
is_safe_url = |raw_url| {
    bytes = Str.to_utf8(raw_url)
    trimmed = trim_ascii_bytes(bytes)
    tlen = List.len(trimmed)
    if tlen == 0 or has_control_byte(trimmed, 0, tlen) {
        Bool.False
    } else {
        b0 = RocText.byte_at(trimmed, 0)
        if b0 == 47 {
            # '/' — forbid protocol-relative '//' and backslash '/\'
            if tlen >= 2 {
                b1 = RocText.byte_at(trimmed, 1)
                b1 != 47 and b1 != 92
            } else {
                Bool.True
            }
        } else if b0 == 35 {
            Bool.True
        } else if b0 == 46 and tlen >= 2 and RocText.byte_at(trimmed, 1) == 47 {
            Bool.True
        } else if b0 == 46 and tlen >= 3 and RocText.byte_at(trimmed, 1) == 46 and RocText.byte_at(trimmed, 2) == 47 {
            Bool.True
        } else {
            low = RocText.lowercase_bytes(trimmed)
            bytes_starts_with(low, [104, 116, 116, 112, 115, 58, 47, 47])
            or bytes_starts_with(low, [104, 116, 116, 112, 58, 47, 47])
            or bytes_starts_with(low, [105, 100, 58])
        }
    }
}

has_control_byte : List(U8), U64, U64 -> Bool
has_control_byte = |bytes, idx, len| {
    if idx >= len {
        Bool.False
    } else {
        b = RocText.byte_at(bytes, idx)
        if b <= 31 or b == 127 { Bool.True } else { has_control_byte(bytes, idx + 1, len) }
    }
}

# --- Semantic Markup & CSS Validator (#5679 / #5849) ---

validate_markup : Str -> ValidationReport
validate_markup = |raw| {
    bytes = Str.to_utf8(raw)
    low = RocText.lowercase_bytes(bytes)
    c0 = []
    c1 = if contains_subseq(low, [33, 105, 109, 112, 111, 114, 116, 97, 110, 116]) {
        # "!important"
        List.append(c0, "CSS_IMPORTANT_FORBIDDEN")
    } else {
        c0
    }
    c2 = if has_unnamed_interactive_control(bytes) {
        List.append(c1, "UNNAMED_INTERACTIVE_CONTROL")
    } else {
        c1
    }
    c3 = if has_banned_presentation_attr(low) {
        List.append(c2, "BANNED_PRESENTATION_ATTR")
    } else {
        c2
    }
    c4 = if has_dangerous_url_scheme(low) {
        List.append(c3, "DANGEROUS_URL_SCHEME")
    } else {
        c3
    }
    contrast = extract_contrast_clamp(low)
    {
        ok: List.is_empty(c4),
        codes: c4,
        contrast_clamped: contrast.clamped,
        contrast_requested: contrast.requested,
        contrast_effective: contrast.effective,
    }
}

has_banned_presentation_attr : List(U8) -> Bool
has_banned_presentation_attr = |low| {
    contains_subseq(low, [99, 108, 97, 115, 115, 61]) # "class="
    or contains_subseq(low, [115, 116, 121, 108, 101, 61]) # "style="
    or contains_subseq(low, [34, 99, 108, 97, 115, 115, 34]) # "\"class\""
    or contains_subseq(low, [34, 115, 116, 121, 108, 101, 34]) # "\"style\""
}

has_dangerous_url_scheme : List(U8) -> Bool
has_dangerous_url_scheme = |low| {
    contains_subseq(low, [106, 97, 118, 97, 115, 99, 114, 105, 112, 116, 58]) # "javascript:"
    or contains_subseq(low, [118, 98, 115, 99, 114, 105, 112, 116, 58]) # "vbscript:"
    or contains_subseq(low, [100, 97, 116, 97, 58, 116, 101, 120, 116, 47, 104, 116, 109, 108]) # "data:text/html"
    or contains_subseq(low, [104, 114, 101, 102, 61, 34, 47, 47]) # href="//
    or contains_subseq(low, [104, 114, 101, 102, 61, 34, 47, 92]) # href="/\
}

has_unnamed_interactive_control : List(U8) -> Bool
has_unnamed_interactive_control = |bytes| scan_unnamed_loop(bytes, 0, List.len(bytes))

scan_unnamed_loop : List(U8), U64, U64 -> Bool
scan_unnamed_loop = |bytes, idx, len| {
    if idx >= len {
        Bool.False
    } else if RocText.byte_at(bytes, idx) == 60 {
        gt = find_tag_end(bytes, idx + 1, len)
        tag_inner = if gt > idx + 1 {
            List.sublist(bytes, { start: idx + 1, len: gt - idx - 1 })
        } else {
            []
        }
        next_pos = if gt < len { gt + 1 } else { len }
        parsed = parse_tag(tag_inner)
        if !parsed.is_close and parsed.name == "button" {
            aria = trim_str(find_attr(parsed.attrs, "aria-label", ""))
            lbl = trim_str(find_attr(parsed.attrs, "label", ""))
            extracted = extract_until_close_tag(bytes, next_pos, len, [98, 117, 116, 116, 111, 110])
            inner_txt = collapse_spaces(Line.sanitize(RocText.text_of(extracted.inner)))
            if aria == "" and lbl == "" and inner_txt == "" {
                Bool.True
            } else {
                scan_unnamed_loop(bytes, next_pos, len)
            }
        } else {
            scan_unnamed_loop(bytes, next_pos, len)
        }
    } else {
        scan_unnamed_loop(bytes, idx + 1, len)
    }
}

extract_contrast_clamp : List(U8) -> { clamped : Bool, requested : Str, effective : Str }
extract_contrast_clamp = |low| {
    c_idx = find_subseq_end(low, [99, 111, 110, 116, 114, 97, 115, 116, 61]) # "contrast="
    r_idx = if c_idx < List.len(low) {
        c_idx
    } else {
        find_subseq_end(low, [114, 97, 116, 105, 111, 61]) # "ratio="
    }
    if r_idx >= List.len(low) {
        { clamped: Bool.False, requested: "", effective: "" }
    } else {
        num_bytes = scan_decimal_token(low, r_idx, List.len(low), [])
        if List.is_empty(num_bytes) {
            { clamped: Bool.False, requested: "", effective: "" }
        } else {
            tenths = parse_tenths(num_bytes)
            req_s = RocText.text_of(num_bytes)
            if tenths < 45 {
                { clamped: Bool.True, requested: req_s, effective: "4.5" }
            } else {
                { clamped: Bool.False, requested: req_s, effective: req_s }
            }
        }
    }
}

scan_decimal_token : List(U8), U64, U64, List(U8) -> List(U8)
scan_decimal_token = |bytes, idx, len, acc| {
    if idx >= len {
        acc
    } else {
        b = RocText.byte_at(bytes, idx)
        if (b >= 48 and b <= 57) or b == 46 {
            scan_decimal_token(bytes, idx + 1, len, List.append(acc, b))
        } else {
            acc
        }
    }
}

parse_tenths : List(U8) -> U64
parse_tenths = |bytes| {
    dot = find_byte_from(bytes, 46, 0, List.len(bytes))
    whole = parse_u64_bytes(List.sublist(bytes, { start: 0, len: dot }), 0, 0)
    frac = if dot + 1 < List.len(bytes) {
        b = RocText.byte_at(bytes, dot + 1)
        if b >= 48 and b <= 57 { (b - 48).to_u64() } else { 0 }
    } else {
        0
    }
    whole * 10 + frac
}

parse_u64_bytes : List(U8), U64, U64 -> U64
parse_u64_bytes = |bytes, idx, acc| {
    if idx >= List.len(bytes) {
        acc
    } else {
        b = RocText.byte_at(bytes, idx)
        if b >= 48 and b <= 57 {
            parse_u64_bytes(bytes, idx + 1, acc * 10 + (b - 48).to_u64())
        } else {
            acc
        }
    }
}

# --- Views (Semantic JSON v1 & Escape-Free Stdio) ---

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| {
    text_nodes = List.map(model.doc.text_lines, |ln| Ui.text(ln))
    link_items = List.map(model.doc.links, |lnk| {
        lbl = "[${U64.to_str(lnk.index)}] ${lnk.label}"
        if lnk.blocked {
            Ui.item_text("${lbl} (blocked)")
        } else {
            Ui.item([Ui.link_action(lnk.href, lbl, "follow ${U64.to_str(lnk.index)}")])
        }
    })
    embed_nodes = List.map(model.doc.embeds, |e| {
        Ui.embed_slot({
            kind: e.kind,
            app_id: e.app_id,
            slot: e.slot,
            mode: "embed",
            src: e.src,
            caps: [],
            fallback: e.fallback,
        })
    })
    fallback_nodes = if model.doc.noscript_fallback == "" {
        []
    } else {
        [Ui.note("noscript fallback: ${model.doc.noscript_fallback}")]
    }
    val_nodes = if !model.has_validation {
        []
    } else {
        codes_str = if List.is_empty(model.validation.codes) { "none" } else { Str.join_with(model.validation.codes, ", ") }
        clamp_str = if model.validation.contrast_clamped {
            " contrast=${model.validation.contrast_requested}->${model.validation.contrast_effective}"
        } else {
            ""
        }
        [Ui.panel("Markup Validation", [Ui.text("ok=${bool_to_str(model.validation.ok)} violations=[${codes_str}]${clamp_str}")])]
    }

    ch_parsed = ch_parse(model.game)
    ch_nodes = if ch_parsed.ok {
        [Ui.panel("Link Quest", [Ui.text(ch_hud(model.game)), Ui.text(ch_goal_text), Ui.text(ch_question_line(model.game)), Ui.text(buttons_line(model))])]
    } else {
        [Ui.note(buttons_line(model))]
    }
    follow_idx = first_safe_link(model, 0)
    idle_actions = List.concat(
        List.concat(
            [
                Ui.action("challenge", "challenge", "challenge"),
                Ui.action("open_sample", "open /sample", "open /sample"),
            ],
            if follow_idx > 0 {
                [Ui.action("follow_${U64.to_str(follow_idx)}", "follow ${U64.to_str(follow_idx)}", "follow ${U64.to_str(follow_idx)}")]
            } else {
                []
            },
        ),
        List.concat(
            if List.is_empty(model.history) { [] } else { [Ui.action("back", "back", "back")] },
            [
                Ui.action("links", "links", "links"),
                Ui.action("embed", "embed", "embed"),
                Ui.action("help", "help", "help"),
                Ui.action("reset", "reset", "reset"),
            ],
        ),
    )
    quest_actions = if ch_parsed.ok and ch_parsed.st.phase == "p" {
        List.concat(
            List.map(ch_answer_options(ch_parsed.st), |c| Ui.action(c, c, c)),
            [
                Ui.action("hint", "hint", "hint"),
                Ui.action("challenge_help", "challenge help", "challenge help"),
                Ui.action("challenge_off", "challenge off", "challenge off"),
            ],
        )
    } else if ch_parsed.ok {
        [
            Ui.action("next", "next", "next"),
            Ui.action("challenge_restart", "challenge restart", "challenge restart"),
            Ui.action("challenge_off", "challenge off", "challenge off"),
            Ui.action("help", "help", "help"),
        ]
    } else {
        idle_actions
    }
    page_children = List.concat(
        List.concat(
            [
                Ui.heading(1, model.doc.title),
                Ui.status_bar_text(
                    "HTML Viewer",
                    "path=${model.current_path} links=${U64.to_str(List.len(model.doc.links))} stripped_scripts=${U64.to_str(model.doc.stripped_scripts)} stripped_handlers=${U64.to_str(model.doc.stripped_handlers)} neutralized_urls=${U64.to_str(model.doc.neutralized_urls)}",
                ),
            ],
            ch_nodes,
        ),
        List.concat(
            [
                Ui.section("Sanitized Content", text_nodes),
                Ui.section("Numbered Links", [Ui.list("ordered", link_items)]),
            ],
            List.concat(
                if List.is_empty(embed_nodes) { [] } else { [Ui.section("Embedded Slots", List.concat(embed_nodes, fallback_nodes))] },
                List.concat(val_nodes, [Ui.note(model.last_msg)]),
            ),
        ),
    )

    doc = Ui.doc(
        "HTML Viewer (${model.current_path})",
        Ui.document([Ui.page(model.doc.title, page_children)]),
        quest_actions,
    )
    Ui.render_json(doc)
}

stdio_view : Model -> Str
stdio_view = |model| {
    header = [
        "HTML-VIEWER path=${model.current_path} links=${U64.to_str(List.len(model.doc.links))} stripped_scripts=${U64.to_str(model.doc.stripped_scripts)} stripped_handlers=${U64.to_str(model.doc.stripped_handlers)} neutralized_urls=${U64.to_str(model.doc.neutralized_urls)}",
        model.last_msg,
    ]
    body = if model.show_links_only { [] } else { model.doc.text_lines }
    link_lines = List.map(model.doc.links, |lnk| {
        "[${U64.to_str(lnk.index)}] ${lnk.label} -> ${lnk.href}"
    })
    fb_lines = if model.doc.noscript_fallback == "" {
        []
    } else {
        ["NOSCRIPT-FALLBACK: ${model.doc.noscript_fallback}"]
    }
    ch_lines = if ch_active(model.game) {
        [ch_hud(model.game), ch_goal_text, ch_question_line(model.game), buttons_line(model)]
    } else {
        [buttons_line(model)]
    }
    Line.format_lines(List.concat(List.concat(List.concat(header, ch_lines), body), List.concat(link_lines, fb_lines)))
}

records : Model -> Str
records = |model| {
    links_json = List.map(model.doc.links, |lnk| {
        RocJson.Object([
            { key: "index", value: RocJson.Number(U64.to_str(lnk.index)) },
            { key: "label", value: RocJson.String(lnk.label) },
            { key: "href", value: RocJson.String(lnk.href) },
            { key: "blocked", value: RocJson.Bool(lnk.blocked) },
        ])
    })
    embeds_json = List.map(model.doc.embeds, |e| {
        RocJson.Object([
            { key: "kind", value: RocJson.String(e.kind) },
            { key: "app_id", value: RocJson.String(e.app_id) },
            { key: "slot", value: RocJson.String(e.slot) },
            { key: "src", value: RocJson.String(e.src) },
            { key: "fallback", value: RocJson.String(e.fallback) },
        ])
    })
    codes_json = List.map(model.validation.codes, |c| RocJson.String(c))
    RocJson.encode_or(
        RocJson.Object(List.concat([
            { key: "app_id", value: RocJson.String("html-viewer") },
            { key: "path", value: RocJson.String(model.current_path) },
            { key: "title", value: RocJson.String(model.doc.title) },
            { key: "links", value: RocJson.Array(links_json) },
            { key: "embeds", value: RocJson.Array(embeds_json) },
            { key: "noscript_fallback", value: RocJson.String(model.doc.noscript_fallback) },
            { key: "stripped_scripts", value: RocJson.Number(U64.to_str(model.doc.stripped_scripts)) },
            { key: "stripped_handlers", value: RocJson.Number(U64.to_str(model.doc.stripped_handlers)) },
            { key: "neutralized_urls", value: RocJson.Number(U64.to_str(model.doc.neutralized_urls)) },
            { key: "validation_ok", value: RocJson.Bool(model.validation.ok) },
            { key: "validation_codes", value: RocJson.Array(codes_json) },
            { key: "contrast_clamped", value: RocJson.Bool(model.validation.contrast_clamped) },
            { key: "contrast_requested", value: RocJson.String(model.validation.contrast_requested) },
            { key: "contrast_effective", value: RocJson.String(model.validation.contrast_effective) },
            { key: "history_len", value: RocJson.Number(U64.to_str(List.len(model.history))) },
            { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
            { key: "last_msg", value: RocJson.String(model.last_msg) },
            { key: "buttons", value: RocJson.String(buttons_line(model)) },
            ],
            ch_record_fields(model),
        )),
    "{}")
}

snapshot : Model -> Str
snapshot = |model| {
    hist_json = List.map(model.history, |h| RocJson.String(h))
    codes_json = List.map(model.validation.codes, |c| RocJson.String(c))
    RocJson.encode_or(
        RocJson.Object(List.concat([
            { key: "v", value: RocJson.Number("1") },
            { key: "app", value: RocJson.String("html-viewer") },
            { key: "current_path", value: RocJson.String(model.current_path) },
            { key: "raw_html", value: RocJson.String(model.raw_html) },
            { key: "history", value: RocJson.Array(hist_json) },
            { key: "show_links_only", value: RocJson.Bool(model.show_links_only) },
            { key: "has_validation", value: RocJson.Bool(model.has_validation) },
            { key: "val_ok", value: RocJson.Bool(model.validation.ok) },
            { key: "val_codes", value: RocJson.Array(codes_json) },
            { key: "val_clamped", value: RocJson.Bool(model.validation.contrast_clamped) },
            { key: "val_requested", value: RocJson.String(model.validation.contrast_requested) },
            { key: "val_effective", value: RocJson.String(model.validation.contrast_effective) },
            { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
            { key: "last_msg", value: RocJson.String(model.last_msg) },
            ],
            ch_snapshot_fields(model),
        )),
    "{}")
}

restore : Str -> Model
restore = |raw| {
    match RocJson.decode(raw) {
        Err(_) => malformed_restore("save was not readable JSON")
        Ok(obj) => {
            app_tag = RocJson.get_string_or(obj, "app", "")
            path = RocJson.get_string_or(obj, "current_path", "")
            if app_tag != "html-viewer" or path == "" {
                malformed_restore("save was for a different app or missing its path")
            } else {
                restored = ch_restored_game(obj)
                playing = ch_playing(restored.game)
                # A live quest round pins the page to /sample (oracle lock);
                # legit mid-quest snapshots are already there, so their
                # round-trip stays byte-identical.
                eff_path = if playing { "/sample" } else { path }
                raw_html = if playing {
                    sample_html_for_path("/sample")
                } else {
                    RocJson.get_string_or(obj, "raw_html", sample_html_for_path(path))
                }
                {
                    current_path: eff_path,
                    raw_html: raw_html,
                    doc: sanitize_html(raw_html),
                    history: json_str_list_or(obj, "history"),
                    show_links_only: RocJson.get_bool_or(obj, "show_links_only", Bool.False),
                    validation: {
                        ok: RocJson.get_bool_or(obj, "val_ok", Bool.True),
                        codes: json_str_list_or(obj, "val_codes"),
                        contrast_clamped: RocJson.get_bool_or(obj, "val_clamped", Bool.False),
                        contrast_requested: RocJson.get_string_or(obj, "val_requested", ""),
                        contrast_effective: RocJson.get_string_or(obj, "val_effective", ""),
                    },
                    has_validation: if playing { Bool.False } else { RocJson.get_bool_or(obj, "has_validation", Bool.False) },
                    steps: RocJson.get_digits_u64_or(obj, "steps", 19, 0),
                    game: restored.game,
                    last_msg: if restored.malformed {
                        "NOTICE: malformed quest save discarded; type challenge to play"
                    } else {
                        RocJson.get_string_or(obj, "last_msg", "READY")
                    },
                }
            }
        }
    }
}

malformed_restore : Str -> Model
malformed_restore = |why| {
    base = init(0)
    {
        current_path: base.current_path,
        raw_html: base.raw_html,
        doc: base.doc,
        history: base.history,
        show_links_only: base.show_links_only,
        validation: base.validation,
        has_validation: base.has_validation,
        steps: base.steps,
        game: base.game,
        last_msg: "NOTICE: malformed save ignored (${why}); fresh start on /sample",
    }
}

# --- Wasm32-Safe Byte & JSON Helpers ---

split_command_and_rest : Str -> { cmd : Str, rest : Str }
split_command_and_rest = |raw| {
    bytes = trim_ascii_bytes(Str.to_utf8(raw))
    len = List.len(bytes)
    if len == 0 {
        { cmd: "", rest: "" }
    } else {
        sp = find_space_or_tab(bytes, 0, len)
        cmd_raw = List.sublist(bytes, { start: 0, len: sp })
        cmd_clean = if List.len(cmd_raw) > 0 and RocText.byte_at(cmd_raw, 0) == 47 {
            List.sublist(cmd_raw, { start: 1, len: List.len(cmd_raw) - 1 })
        } else {
            cmd_raw
        }
        rest_start = skip_space_or_tab(bytes, sp, len)
        rest_bytes = if rest_start >= len {
            []
        } else {
            List.sublist(bytes, { start: rest_start, len: len - rest_start })
        }
        {
            cmd: RocText.text_of(RocText.lowercase_bytes(cmd_clean)),
            rest: RocText.text_of(rest_bytes),
        }
    }
}

find_space_or_tab : List(U8), U64, U64 -> U64
find_space_or_tab = |bytes, idx, len| {
    if idx >= len {
        len
    } else {
        b = RocText.byte_at(bytes, idx)
        if b == 32 or b == 9 { idx } else { find_space_or_tab(bytes, idx + 1, len) }
    }
}

skip_space_or_tab : List(U8), U64, U64 -> U64
skip_space_or_tab = |bytes, idx, len| {
    if idx >= len {
        len
    } else {
        b = RocText.byte_at(bytes, idx)
        if b == 32 or b == 9 { skip_space_or_tab(bytes, idx + 1, len) } else { idx }
    }
}

skip_ws : List(U8), U64, U64 -> U64
skip_ws = |bytes, idx, len| {
    if idx >= len {
        len
    } else {
        b = RocText.byte_at(bytes, idx)
        if b == 32 or b == 9 or b == 10 or b == 13 { skip_ws(bytes, idx + 1, len) } else { idx }
    }
}

find_byte_from : List(U8), U8, U64, U64 -> U64
find_byte_from = |bytes, needle, idx, len| {
    if idx >= len {
        len
    } else if RocText.byte_at(bytes, idx) == needle {
        idx
    } else {
        find_byte_from(bytes, needle, idx + 1, len)
    }
}

bytes_starts_with : List(U8), List(U8) -> Bool
bytes_starts_with = |hay, prefix| {
    plen = List.len(prefix)
    if List.len(hay) < plen { Bool.False } else { bytes_match_at(hay, prefix, 0, plen) }
}

bytes_match_at : List(U8), List(U8), U64, U64 -> Bool
bytes_match_at = |hay, prefix, idx, plen| {
    if idx >= plen {
        Bool.True
    } else if RocText.byte_at(hay, idx) == RocText.byte_at(prefix, idx) {
        bytes_match_at(hay, prefix, idx + 1, plen)
    } else {
        Bool.False
    }
}

matches_ci : List(U8), U64, List(U8), U64, U64 -> Bool
matches_ci = |hay, off, needle_lower, idx, nlen| {
    if idx >= nlen {
        Bool.True
    } else if off + idx >= List.len(hay) {
        Bool.False
    } else {
        hb = RocText.byte_at(hay, off + idx)
        lb = if hb >= 65 and hb <= 90 { hb + 32 } else { hb }
        if lb == RocText.byte_at(needle_lower, idx) {
            matches_ci(hay, off, needle_lower, idx + 1, nlen)
        } else {
            Bool.False
        }
    }
}

contains_subseq : List(U8), List(U8) -> Bool
contains_subseq = |hay, needle| find_subseq_end(hay, needle) <= List.len(hay) and find_subseq_start(hay, needle, 0) < List.len(hay)

find_subseq_end : List(U8), List(U8) -> U64
find_subseq_end = |hay, needle| {
    pos = find_subseq_start(hay, needle, 0)
    if pos >= List.len(hay) { List.len(hay) } else { pos + List.len(needle) }
}

find_subseq_start : List(U8), List(U8), U64 -> U64
find_subseq_start = |hay, needle, idx| {
    hlen = List.len(hay)
    nlen = List.len(needle)
    if nlen == 0 or idx + nlen > hlen {
        hlen
    } else if bytes_match_offset(hay, idx, needle, 0, nlen) {
        idx
    } else {
        find_subseq_start(hay, needle, idx + 1)
    }
}

bytes_match_offset : List(U8), U64, List(U8), U64, U64 -> Bool
bytes_match_offset = |hay, off, needle, idx, nlen| {
    if idx >= nlen {
        Bool.True
    } else if RocText.byte_at(hay, off + idx) == RocText.byte_at(needle, idx) {
        bytes_match_offset(hay, off, needle, idx + 1, nlen)
    } else {
        Bool.False
    }
}

collapse_spaces : Str -> Str
collapse_spaces = |s| {
    bytes = Str.to_utf8(s)
    out = collapse_loop(bytes, 0, List.len(bytes), Bool.True, [])
    RocText.text_of(trim_ascii_bytes(out))
}

collapse_loop : List(U8), U64, U64, Bool, List(U8) -> List(U8)
collapse_loop = |bytes, idx, len, prev_sp, acc| {
    if idx >= len {
        acc
    } else {
        b = RocText.byte_at(bytes, idx)
        is_sp = b == 32 or b == 9 or b == 10 or b == 13
        if is_sp {
            if prev_sp {
                collapse_loop(bytes, idx + 1, len, Bool.True, acc)
            } else {
                collapse_loop(bytes, idx + 1, len, Bool.True, List.append(acc, 32))
            }
        } else {
            collapse_loop(bytes, idx + 1, len, Bool.False, List.append(acc, b))
        }
    }
}

trim_str : Str -> Str
trim_str = |s| RocText.text_of(trim_ascii_bytes(Str.to_utf8(s)))

trim_ascii_bytes : List(U8) -> List(U8)
trim_ascii_bytes = |bytes| {
    len = List.len(bytes)
    start = skip_ws(bytes, 0, len)
    end = trim_end_idx(bytes, len)
    if start >= end { [] } else { List.sublist(bytes, { start: start, len: end - start }) }
}

trim_end_idx : List(U8), U64 -> U64
trim_end_idx = |bytes, end| {
    if end == 0 {
        0
    } else {
        b = RocText.byte_at(bytes, end - 1)
        if b == 32 or b == 9 or b == 10 or b == 13 { trim_end_idx(bytes, end - 1) } else { end }
    }
}

lowercase_ascii : Str -> Str
lowercase_ascii = |s| RocText.text_of(RocText.lowercase_bytes(Str.to_utf8(s)))

bool_to_str : Bool -> Str
bool_to_str = |b| if b { "true" } else { "false" }

json_str_list_or : RocJson, Str -> List(Str)
json_str_list_or = |obj, key| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_array(v) {
        Ok(items) => List.fold(items, [], |acc, it| match RocJson.as_string(it) {
            Ok(s) => List.append(acc, s)
            Err(_) => acc
        })
        Err(_) => []
    }
    Err(_) => []
}

# --- Inline expect tests ---

# 1. open /sample renders numbered links [1] Docs Viewer, [2] Graph Explorer, [3] QR Tool; follow 1 -> NAVIGATED: /apps/docs-viewer
expect {
    m1 = update(init(0), 1, "open /sample")
    s1 = stdio_view(m1)
    m2 = update(m1, 1, "follow 1")
    s2 = stdio_view(m2)
    m3 = update(m2, 1, "back")
    Str.contains(s1, "[1] Docs Viewer")
    and Str.contains(s1, "[2] Graph Explorer")
    and Str.contains(s1, "[3] QR Tool")
    and Str.contains(s2, "NAVIGATED: /apps/docs-viewer")
    and m2.current_path == "/apps/docs-viewer"
    and m3.current_path == "/sample"
    and !Line.has_escape(s1)
    and !Line.has_escape(s2)
    and Str.contains(view(m1), "\"kind\":\"semantic\"")
    and wants(m1) == "{}"
}

# 2. XSS sanitization strips <script>, onclick=, onerror=, javascript:, vbscript:, data:text/html, //, /\
expect {
    xss_payload = "<main><h1>XSS</h1><script>window.__xss=1;alert(1)</script><button onclick=\"alert(1)\" onerror=\"bad()\">SafeText</button><a href=\"javascript:alert(1)\">JS</a><a href=\"vbscript:msgbox(1)\">VBS</a><a href=\"data:text/html,<b>x</b>\">DATA</a><a href=\"//evil.example/x\">PROTO</a><a href=\"/\\evil.example/x\">SLASH</a><a href=\"/apps/qr\">QR</a></main>"
    m1 = update(init(0), 1, "sanitize ${xss_payload}")
    out_stdio = lowercase_ascii(stdio_view(m1))
    out_sem = lowercase_ascii(view(m1))
    m1.doc.stripped_scripts == 1
    and m1.doc.stripped_handlers == 2
    and m1.doc.neutralized_urls == 5
    and List.len(m1.doc.links) == 6
    and !Str.contains(out_stdio, "<script")
    and !Str.contains(out_stdio, "onclick=")
    and !Str.contains(out_stdio, "javascript:")
    and !Str.contains(out_stdio, "vbscript:")
    and !Str.contains(out_stdio, "data:text/html")
    and !Str.contains(out_sem, "javascript:")
    and !Str.contains(out_sem, "vbscript:")
    and Str.contains(stdio_view(m1), "SafeText")
    and Str.contains(stdio_view(m1), "[6] QR -> /apps/qr")
}

# 3. embed-slot kind="wasm" rendered via Ui.embed_slot + noscript fallback preserved
expect {
    m1 = update(init(0), 1, "embed")
    v = view(m1)
    s = stdio_view(m1)
    List.len(m1.doc.embeds) == 1
    and Str.contains(v, "\"kind\":\"embed-slot\"")
    and Str.contains(v, "\"kind\":\"wasm\"")
    and Str.contains(s, "NOSCRIPT-FALLBACK:")
    and Str.contains(s, "Static fallback")
    and !Line.has_escape(s)
}

# 4. Semantic markup validator detects !important, unnamed controls, class/style, dangerous URL & clamps contrast < 4.5 to 4.5
expect {
    bad_markup = "a { color: red !important; } <button class=\"raw\" style=\"color:red\"></button> <a href=\"javascript:alert(1)\">Bad</a> contrast=2.1"
    m1 = update(init(0), 1, "validate ${bad_markup}")
    !m1.validation.ok
    and List.any(m1.validation.codes, |c| c == "CSS_IMPORTANT_FORBIDDEN")
    and List.any(m1.validation.codes, |c| c == "UNNAMED_INTERACTIVE_CONTROL")
    and List.any(m1.validation.codes, |c| c == "BANNED_PRESENTATION_ATTR")
    and List.any(m1.validation.codes, |c| c == "DANGEROUS_URL_SCHEME")
    and m1.validation.contrast_clamped
    and m1.validation.contrast_requested == "2.1"
    and m1.validation.contrast_effective == "4.5"
}

# 5. Clean markup passes validator without contrast clamp when >= 4.5
expect {
    good_markup = "<main><h1>Clean</h1><button aria-label=\"Submit\">Submit</button><a href=\"/sample\">Home</a> contrast=7.0</main>"
    m1 = update(init(0), 1, "validate ${good_markup}")
    m1.validation.ok
    and List.is_empty(m1.validation.codes)
    and !m1.validation.contrast_clamped
    and m1.validation.contrast_effective == "7.0"
}

# 6. Snapshot / restore round-trip and total malformed restore
expect {
    m1 = update(update(init(0), 1, "open /sample"), 1, "follow 1")
    rt = restore(snapshot(m1))
    bad = restore("<<<not-json>>>")
    snapshot(rt) == snapshot(m1)
    and records(rt) == records(m1)
    and view(rt) == view(m1)
    and bad.current_path == "/sample"
}

# 7. Interactive help/usage enumerate real commands, reset/clear return init(0), invalid inputs report error safely
expect {
    m1 = update(update(init(0), 1, "open /sample"), 1, "follow 1")
    helped = update(m1, 1, "help")
    used = update(m1, 1, "usage")
    bad_follow = update(m1, 1, "follow 99")
    bad_url = update(m1, 1, "open javascript:alert(1)")
    Str.starts_with(helped.last_msg, "COMMANDS:")
    and Str.contains(helped.last_msg, "open <path>")
    and Str.contains(helped.last_msg, "reset")
    and Str.contains(helped.last_msg, "clear")
    and used.last_msg == helped.last_msg
    and helped.current_path == m1.current_path
    and update(m1, 1, "reset") == init(0)
    and update(m1, 1, "clear") == init(0)
    and Str.starts_with(bad_follow.last_msg, "ERR ")
    and Str.starts_with(bad_url.last_msg, "ERR ")
    and Str.contains(view(init(0)), "\"help\"")
    and Str.contains(view(init(0)), "\"reset\"")
}

# 8. Link Quest win path: 6 verified answers (5,3,5,2,45,6), streak scoring
# (bases 100+150+200+250+300+350=1350, streak bonuses 0+25+50+75+100+125=375,
# total 1725), grade S, then next starts the harder Lv2 run; idle hint/bare
# number get a NOTICE, browsing is locked mid-quest (oracle), and challenge
# off preserves the Lv2 setup in the snapshot
expect {
    idle_hint = update(init(0), 1, "hint")
    idle_bare = update(init(0), 1, "5")
    m0 = update(init(0), 1, "challenge")
    browsed = update(m0, 1, "open /xss")
    m1 = update(browsed, 1, "answer 5")
    m2 = update(m1, 1, "3")
    m3 = update(m2, 1, "answer 5")
    m4 = update(m3, 1, "answer 2")
    m5 = update(m4, 1, "answer 45")
    won = update(m5, 1, "answer 6")
    harder = update(won, 1, "next")
    off = update(harder, 1, "challenge off")
    idle_hint.game == ""
    and Str.contains(idle_hint.last_msg, "NOTICE: no Link Quest is active")
    and Str.contains(idle_bare.last_msg, "NOTICE: no Link Quest is active")
    and Str.contains(m0.last_msg, "LINK QUEST START Lv1")
    and Str.contains(m0.last_msg, "GOAL:")
    and Str.contains(stdio_view(m0), "Buttons: answer 5 | answer 6 | answer 7 | answer 4 | hint | challenge help | challenge off")
    and Str.contains(view(m0), "Link Quest")
    and Str.contains(view(m0), "Buttons: answer 5")
    and Str.contains(records(m0), "challenge_hud")
    and browsed.game == m0.game
    and browsed.current_path == "/sample"
    and Str.contains(browsed.last_msg, "NOTICE: 'open' is locked during Link Quest")
    and Str.contains(won.last_msg, "QUEST COMPLETE! WIN")
    and Str.contains(won.last_msg, "Score:1725")
    and Str.contains(won.last_msg, "Grade:S")
    and Str.contains(harder.last_msg, "LINK QUEST START Lv2 HARDER")
    and Str.contains(update(harder, 1, "answer 6").last_msg, "CORRECT")
    and off.game == "chidle:2:0:0"
    and Str.contains(snapshot(off), "\"game\"")
    and Str.contains(update(off, 1, "challenge").last_msg, "LINK QUEST START Lv2")
}

# 9. Link Quest lose path: 3 wrong answers burn 3 lives (DANGER at last life)
expect {
    m0 = update(init(0), 1, "play")
    m1 = update(m0, 1, "answer 99")
    m2 = update(m1, 1, "answer 99")
    lost = update(m2, 1, "answer 99")
    Str.contains(m1.last_msg, "WRONG -1 life Lives:2")
    and Str.contains(m2.last_msg, "DANGER: last life!")
    and Str.contains(lost.last_msg, "QUEST FAILED LOSE")
    and Str.contains(lost.last_msg, "Grade:F")
    and Str.contains(lost.last_msg, "Answer was 5")
    and Str.contains(ch_hud(lost.game), "Lives:0")
    and Str.contains(update(lost, 1, "next").last_msg, "RETRY Lv1")
    and Str.contains(update(lost, 1, "challenge restart").last_msg, "LINK QUEST START Lv1")
}

# 10. Link Quest hint: costs 30 once per round, second hint is free, invalid
# answer costs no life
expect {
    m0 = update(init(0), 1, "challenge")
    m1 = update(m0, 1, "answer 5")
    hinted = update(m1, 1, "hint")
    hinted2 = update(hinted, 1, "hint")
    bad = update(hinted2, 1, "answer banana")
    Str.contains(hinted.last_msg, "HINT (-30) Score:70")
    and Str.contains(hinted2.last_msg, "HINT (already paid) Score:70")
    and Str.contains(bad.last_msg, "NOTICE: answer needs a number")
    and Str.contains(ch_hud(bad.game), "Lives:3")
    and Str.contains(update(bad, 1, "answer 3").last_msg, "CORRECT")
}

# 11. Link Quest snapshot round-trip mid-quest and legacy restore without game
expect {
    m1 = update(update(init(0), 1, "challenge"), 1, "answer 5")
    rt = restore(snapshot(m1))
    legacy = restore("{\"v\":1,\"app\":\"html-viewer\",\"current_path\":\"/sample\",\"raw_html\":\"<main><h1>ID Sample Portal</h1></main>\",\"history\":[],\"steps\":2,\"last_msg\":\"READY\"}")
    Str.contains(snapshot(m1), "\"game\"")
    and rt.game == m1.game
    and snapshot(rt) == snapshot(m1)
    and records(rt) == records(m1)
    and view(rt) == view(m1)
    and legacy.game == ""
    and legacy.current_path == "/sample"
    and !Str.contains(snapshot(legacy), "\"game\"")
    and !Str.contains(records(legacy), "challenge_hud")
}

# 12. Button-only win and lose: every pressed label appears verbatim in the
# Buttons row of the state it is pressed in. Win score 1725 as in #8.
# Lose: Q1 options are answer 5/6/7/4; pressing the wrong button "answer 6"
# three times burns all 3 lives on the same round.
expect {
    m0 = update(init(0), 1, "challenge")
    m1 = update(m0, 1, "answer 5")
    m2 = update(m1, 1, "answer 3")
    m3 = update(m2, 1, "answer 5")
    m4 = update(m3, 1, "answer 2")
    m5 = update(m4, 1, "answer 45")
    won = update(m5, 1, "answer 6")
    l1 = update(m0, 1, "answer 6")
    l2 = update(l1, 1, "answer 6")
    lost = update(l2, 1, "answer 6")
    Str.contains(buttons_line(m0), "answer 5")
    and Str.contains(buttons_line(m1), "answer 3")
    and Str.contains(buttons_line(m2), "answer 5")
    and Str.contains(buttons_line(m3), "answer 2")
    and Str.contains(buttons_line(m4), "answer 45")
    and Str.contains(buttons_line(m5), "answer 6")
    and Str.contains(won.last_msg, "QUEST COMPLETE! WIN")
    and Str.contains(won.last_msg, "Score:1725")
    and Str.contains(won.last_msg, "Grade:S")
    and Str.contains(buttons_line(won), "Buttons: next | challenge restart | challenge off | help")
    and Str.contains(l2.last_msg, "DANGER: last life!")
    and Str.contains(lost.last_msg, "QUEST FAILED LOSE")
    and Str.contains(lost.last_msg, "Grade:F")
}

# 13. Hint debt: hinting at score 0 costs 30 as debt (never free), the next
# gain pays it first (100-30=70), and debt survives reset and challenge
# off/on so it cannot be wiped.
expect {
    m0 = update(init(0), 1, "challenge")
    hinted = update(m0, 1, "hint")
    hinted2 = update(hinted, 1, "hint")
    paid = update(hinted, 1, "answer 5")
    reset = update(hinted, 1, "reset")
    off = update(hinted, 1, "challenge off")
    back_on = update(off, 1, "challenge")
    Str.contains(hinted.last_msg, "HINT (-30) Score:0 Debt:30")
    and Str.contains(hinted2.last_msg, "HINT (already paid) Score:0")
    and Str.contains(paid.last_msg, "CORRECT +100 Score:70")
    and Str.contains(ch_hud(reset.game), "Debt:30")
    and Str.contains(ch_hud(reset.game), "Round 1/6")
    and off.game == "chidle:1:30:0"
    and Str.contains(ch_hud(back_on.game), "Debt:30")
    and Str.contains(update(back_on, 1, "answer 5").last_msg, "Score:70")
}

# 14. Seed rotates question order (seed 0 = original Q1 links-on-/sample;
# seed 1 starts at table index 1, the QR link number, answer 3; seed 2 at
# index 2, neutralized URLs, answer 5), is locked mid-round, and survives
# reset. challenge seed <n> sets it while idle.
expect {
    s1 = update(init(1), 1, "challenge")
    s2 = update(update(init(0), 1, "challenge seed 2"), 1, "challenge")
    locked = update(s1, 1, "challenge seed 5")
    reset = update(s1, 1, "reset")
    Str.contains(s1.last_msg, "Seed:1")
    and Str.contains(s1.last_msg, "QR Tool")
    and Str.contains(update(s1, 1, "answer 3").last_msg, "CORRECT +100")
    and Str.contains(s2.last_msg, "neutralize")
    and Str.contains(update(s2, 1, "answer 5").last_msg, "CORRECT +100")
    and Str.contains(locked.last_msg, "NOTICE: seed is locked")
    and locked.game == s1.game
    and Str.contains(reset.last_msg, "Seed:1")
    and Str.contains(reset.last_msg, "QR Tool")
    and Str.contains(update(init(0), 1, "challenge seed banana").last_msg, "NOTICE: challenge seed needs one number")
}

# 15. Canonicalisation and stray words: brackets/case/aliases fold to the
# canonical command, extra words are refused with a NOTICE and no effect,
# unknown and idle quest commands explain themselves.
expect {
    m0 = update(init(0), 1, "quest")
    hinted = update(m0, 1, "[HINT]")
    stray_hint = update(m0, 1, "hint please")
    guessed = update(m0, 1, "guess [5]")
    stray_answer = update(m0, 1, "answer 5 6")
    Str.contains(m0.last_msg, "LINK QUEST START Lv1")
    and Str.contains(hinted.last_msg, "HINT (-30)")
    and Str.contains(stray_hint.last_msg, "NOTICE: 'hint' takes no extra words")
    and stray_hint.game == m0.game
    and Str.contains(guessed.last_msg, "CORRECT +100")
    and Str.contains(stray_answer.last_msg, "NOTICE: answer takes one number only")
    and stray_answer.game == m0.game
    and Str.contains(update(init(0), 1, "frobnicate").last_msg, "NOTICE: unknown command 'frobnicate'")
    and Str.contains(update(init(0), 1, "next").last_msg, "NOTICE: no Link Quest is active")
    and Str.contains(update(init(0), 1, "back now").last_msg, "NOTICE: 'back' takes no extra words")
    and Str.contains(update(init(0), 1, "open").last_msg, "NOTICE: open needs a path")
    and Str.contains(update(init(0), 1, "open /sample extra").last_msg, "NOTICE: open takes one path only")
    and Str.contains(update(init(0), 1, "sanitize").last_msg, "NOTICE: sanitize needs HTML input")
}

# 16. Forged/malformed snapshots clamp to reachable states with feedback:
# a forged round-0 "win" with score 999999 normalises to a fresh round
# (score cap at round 0 is 0, correct=round=0, hints capped at 1); a forged
# round-6 score clamps to the 1725 maximum; malformed game/save is reported.
expect {
    forged = restore("{\"v\":1,\"app\":\"html-viewer\",\"current_path\":\"/xss\",\"history\":[],\"steps\":9,\"last_msg\":\"READY\",\"game\":\"ch1:1:0:3:999999:6:6:99:1:w\"}")
    forged_win = restore("{\"v\":1,\"app\":\"html-viewer\",\"current_path\":\"/sample\",\"history\":[],\"steps\":9,\"last_msg\":\"READY\",\"game\":\"ch1:1:6:3:999999:6:6:0:0:w\"}")
    bad_game = restore("{\"v\":1,\"app\":\"html-viewer\",\"current_path\":\"/sample\",\"history\":[],\"steps\":1,\"last_msg\":\"READY\",\"game\":\"ch1:bogus\"}")
    bad_json = restore("<<<not-json>>>")
    forged.current_path == "/sample"
    and Str.contains(ch_hud(forged.game), "Round 1/6")
    and Str.contains(ch_hud(forged.game), "Score:0")
    and Str.contains(ch_hud(forged.game), "Correct:0/6")
    and Str.contains(ch_hud(forged.game), "Hints:1")
    and Str.contains(ch_hud(forged_win.game), "Score:1725")
    and Str.contains(ch_hud(forged_win.game), "Grade:S")
    and bad_game.game == ""
    and Str.contains(bad_game.last_msg, "NOTICE: malformed quest save discarded")
    and Str.contains(bad_json.last_msg, "NOTICE: malformed save ignored")
    and bad_json.current_path == "/sample"
}

# 17. A self-generated lost state round-trips after paying for a hint.
# The snapshot oracle is byte equality after restore; losing on the first
# question must retain its one hint and debt instead of normalising them away.
expect {
    hinted = update(update(init(0), 1, "challenge"), 1, "hint")
    wrong1 = update(hinted, 1, "answer 1")
    wrong2 = update(wrong1, 1, "answer 1")
    lost = update(wrong2, 1, "answer 1")
    restored = restore(snapshot(lost))
    Str.contains(lost.game, "ch1:1:0:0:0:0:0:1:1:l:30:0")
    and snapshot(restored) == snapshot(lost)
    and Str.contains(ch_hud(restored.game), "Hints:1")
}

# 18. Oracle lock: while a round is live, open/follow/embed/sanitize/
# validate are refused (they would reveal counts/clamp answers), starting
# from /xss pins the page to /sample, and challenge off unlocks browsing.
expect {
    from_xss = update(update(init(0), 1, "open /xss"), 1, "challenge")
    locked_validate = update(from_xss, 1, "validate contrast=1")
    locked_sanitize = update(from_xss, 1, "sanitize <a href=\"javascript:x\">y</a>")
    locked_follow = update(from_xss, 1, "follow 1")
    locked_embed = update(from_xss, 1, "embed")
    unlocked = update(update(from_xss, 1, "challenge off"), 1, "open /xss")
    from_xss.current_path == "/sample"
    and Str.contains(locked_validate.last_msg, "NOTICE: 'validate' is locked during Link Quest")
    and Str.contains(locked_sanitize.last_msg, "NOTICE: 'sanitize' is locked during Link Quest")
    and Str.contains(locked_follow.last_msg, "NOTICE: 'follow' is locked during Link Quest")
    and Str.contains(locked_embed.last_msg, "NOTICE: 'embed' is locked during Link Quest")
    and locked_validate.game == from_xss.game
    and unlocked.current_path == "/xss"
}
