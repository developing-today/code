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
## - Arcade challenge ("Link Quest", `challenge`/`play`): 6 deterministic
##   sanitizer/sample-page questions, 3 lives, streak scoring, paid hints;
##   idle behaviour is unchanged (see `ch_` helpers below).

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
init = |_seed| {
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
        game: "",
        last_msg: "READY /sample links=${U64.to_str(List.len(doc.links))}",
    }
}

wants : Model -> Str
wants = |_model| "{}"

help_text : Str
help_text = "COMMANDS: open <path> | follow <1..9> | back | links | embed | sanitize <html> | validate <markup> | reset | clear | challenge | help | usage | quit"

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    split = split_command_and_rest(raw_ev)
    if split.cmd == "" {
        model
    } else if split.cmd == "challenge" or split.cmd == "play" {
        ch_handle_start(model, split.rest)
    } else if model.game != "" and (split.cmd == "hint" or split.cmd == "next" or split.cmd == "answer" or split.cmd == "help" or ch_is_digits(split.cmd)) {
        ch_handle_active(model, split.cmd, split.rest)
    } else {
        match split.cmd {
            "open" => cmd_open(model, split.rest)
            "follow" => cmd_follow(model, split.rest)
            "back" => cmd_back(model)
            "links" => cmd_links(model)
            "embed" => cmd_embed(model)
            "sanitize" => cmd_sanitize(model, split.rest)
            "validate" => cmd_validate(model, split.rest)
            "reset" => init(0)
            "clear" => init(0)
            "help" => with_msg(model, help_text)
            "usage" => with_msg(model, help_text)
            "quit" => with_msg(model, "BYE")
            _ => with_msg(model, "OK ev=${Line.format_line(split.cmd)}")
        }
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
# State lives in Model.game: "" = idle, otherwise
# "ch1:<level>:<round 0..6>:<lives>:<score>:<streak>:<correct>:<hints>:<hinted 0/1>:<phase p|w|l>".
# Questions are a deterministic fixed table (ch_question/ch_answer/ch_hint_text)
# whose answers are verified against sample_html_for_path/sanitize_html/
# validate_markup above. Browsing (open/follow/...) stays available mid-quest
# and preserves the game; reset/clear return to idle via init(0).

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
}

ch_goal_text : Str
ch_goal_text = "GOAL: Answer 6 sanitizer questions before your 3 lives run out; correct streaks earn bonus points, hints cost points."

ch_idle_state : ChState
ch_idle_state = { level: 1, round: 0, lives: 3, score: 0, streak: 0, correct: 0, hints: 0, hinted: Bool.False, phase: "p" }

ch_fresh_state : U64 -> ChState
ch_fresh_state = |level| {
    level: ch_clamp(level, 1, 99),
    round: 0,
    lives: 3,
    score: 0,
    streak: 0,
    correct: 0,
    hints: 0,
    hinted: Bool.False,
    phase: "p",
}

ch_clamp : U64, U64, U64 -> U64
ch_clamp = |n, lo, hi| if n < lo { lo } else if n > hi { hi } else { n }

ch_encode : ChState -> Str
ch_encode = |st| {
    hinted_s = if st.hinted { "1" } else { "0" }
    "ch1:${U64.to_str(st.level)}:${U64.to_str(st.round)}:${U64.to_str(st.lives)}:${U64.to_str(st.score)}:${U64.to_str(st.streak)}:${U64.to_str(st.correct)}:${U64.to_str(st.hints)}:${hinted_s}:${st.phase}"
}

ch_parse : Str -> { ok : Bool, st : ChState }
ch_parse = |game| {
    if game == "" {
        { ok: Bool.False, st: ch_idle_state }
    } else {
        parts = ch_split_colon(Str.to_utf8(game))
        phase_raw = List.get(parts, 9) ?? ""
        if (List.get(parts, 0) ?? "") != "ch1" or List.len(parts) != 10 or (phase_raw != "p" and phase_raw != "w" and phase_raw != "l") {
            { ok: Bool.False, st: ch_idle_state }
        } else {
            lives_c = ch_clamp(ch_field_num(parts, 3), 0, 3)
            round_raw = ch_clamp(ch_field_num(parts, 2), 0, 6)
            {
                ok: Bool.True,
                st: {
                    level: ch_clamp(ch_field_num(parts, 1), 1, 99),
                    round: if phase_raw == "p" and round_raw > 5 { 5 } else { round_raw },
                    lives: lives_c,
                    score: ch_field_num(parts, 4),
                    streak: ch_clamp(ch_field_num(parts, 5), 0, 6),
                    correct: ch_clamp(ch_field_num(parts, 6), 0, 6),
                    hints: ch_clamp(ch_field_num(parts, 7), 0, 99),
                    hinted: (List.get(parts, 8) ?? "") == "1",
                    phase: if lives_c == 0 { "l" } else { phase_raw },
                },
            }
        }
    }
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

ch_restored_game : RocJson -> Str
ch_restored_game = |obj| {
    raw_game = RocJson.get_string_or(obj, "game", "")
    if ch_parse(raw_game).ok { raw_game } else { "" }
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
            "open /sample and count the [N] links: Docs, Graph, QR, Gopher, Gemini."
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
        "LINK QUEST Lv${U64.to_str(st.level)} Round ${U64.to_str(ch_round_disp(st))}/6 Lives:${U64.to_str(st.lives)} Score:${U64.to_str(st.score)} Streak:${U64.to_str(st.streak)} Correct:${U64.to_str(st.correct)}/6${grade_s}${danger}"
    }
}

ch_question_line : Str -> Str
ch_question_line = |game| {
    parsed = ch_parse(game)
    if !parsed.ok {
        ""
    } else if parsed.st.phase == "w" {
        "QUEST COMPLETE! Type next for a harder run or challenge off to exit."
    } else if parsed.st.phase == "l" {
        "QUEST FAILED. Type next for a harder run, challenge restart to retry Lv1, or challenge off to exit."
    } else {
        "Q${U64.to_str(ch_round_disp(parsed.st))}/6: ${ch_question(parsed.st.level, parsed.st.round)} (answer <n>)"
    }
}

ch_start_msg : ChState -> Str
ch_start_msg = |st| {
    harder = if st.level > 1 { " HARDER" } else { "" }
    "LINK QUEST START Lv${U64.to_str(st.level)}${harder} Round 1/6 Lives:3 Score:0 Streak:0 | ${ch_goal_text} | Q1/6: ${ch_question(st.level, 0)} (answer <n>) | hint (-${U64.to_str(ch_hint_cost(st.level))}) | [Challenge] [Hint] [Next] [Help]"
}

ch_handle_start : Model, Str -> Model
ch_handle_start = |model, rest| {
    sub = lowercase_ascii(trim_str(rest))
    parsed = ch_parse(model.game)
    if sub == "off" or sub == "quit" or sub == "stop" or sub == "exit" {
        if parsed.ok {
            ch_with(model, "", "LINK QUEST OFF Score:${U64.to_str(parsed.st.score)} Correct:${U64.to_str(parsed.st.correct)}/6")
        } else {
            ch_with(model, "", "LINK QUEST OFF (already idle; type challenge to play)")
        }
    } else if sub == "help" {
        if parsed.ok {
            ch_with(model, model.game, ch_help_msg(parsed.st))
        } else {
            ch_with(model, "", "LINK QUEST HELP: type challenge or play to start 6 sanitizer questions with 3 lives; answer <n> or a bare number; hint costs points; challenge off exits.")
        }
    } else if sub == "restart" {
        st = ch_fresh_state(1)
        ch_with(model, ch_encode(st), ch_start_msg(st))
    } else if sub == "" {
        if parsed.ok and parsed.st.phase == "p" {
            ch_with(model, model.game, "${ch_hud(model.game)} | ${ch_question_line(model.game)} | [Challenge] [Hint] [Next] [Help]")
        } else {
            st = ch_fresh_state(1)
            ch_with(model, ch_encode(st), ch_start_msg(st))
        }
    } else {
        ch_with(model, model.game, "ERR challenge usage: challenge | challenge restart | challenge off | challenge help")
    }
}

ch_help_msg : ChState -> Str
ch_help_msg = |st| {
    "LINK QUEST HELP: answer <n> or bare number | hint (-${U64.to_str(ch_hint_cost(st.level))} pts, once per round) | next after finish = harder run | challenge off = exit | open/follow/browse freely, quest is preserved | [Challenge] [Hint] [Next] [Help] | ${ch_hud(ch_encode(st))} | ${ch_question_line(ch_encode(st))}"
}

ch_handle_active : Model, Str, Str -> Model
ch_handle_active = |model, cmd, rest| {
    parsed = ch_parse(model.game)
    if !parsed.ok {
        ch_with(model, "", "LINK QUEST OFF (saved quest was unreadable; type challenge to play)")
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
        ch_with(model, model.game, "NEXT locked: finish this quest first (Round ${U64.to_str(ch_round_disp(st))}/6), or challenge off to exit | ${ch_question_line(model.game)}")
    } else {
        nxt = ch_fresh_state(st.level + 1)
        ch_with(model, ch_encode(nxt), ch_start_msg(nxt))
    }
}

ch_do_hint : Model, ChState -> Model
ch_do_hint = |model, st| {
    if st.phase != "p" {
        ch_with(model, model.game, "HINT unavailable: quest finished | ${ch_question_line(model.game)}")
    } else if st.hinted {
        ch_with(model, model.game, "HINT (already paid) Score:${U64.to_str(st.score)}: ${ch_hint_text(st.level, st.round)} | ${ch_question_line(model.game)}")
    } else {
        cost = ch_hint_cost(st.level)
        new_score = if st.score > cost { st.score - cost } else { 0 }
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
        }
        ch_with(model, ch_encode(nxt), "HINT (-${U64.to_str(cost)}) Score:${U64.to_str(new_score)}: ${ch_hint_text(st.level, st.round)} | ${ch_question_line(ch_encode(nxt))}")
    }
}

ch_do_answer : Model, ChState, Str, Str -> Model
ch_do_answer = |model, st, cmd, rest| {
    ans_s = if cmd == "answer" { trim_str(rest) } else { cmd }
    if st.phase != "p" {
        ch_with(model, model.game, "QUEST already finished Score:${U64.to_str(st.score)} Grade:${ch_grade(st)} | ${ch_question_line(model.game)}")
    } else if !ch_is_digits(ans_s) {
        ch_with(model, model.game, "ERR answer needs a number: answer <n> | ${ch_question_line(model.game)}")
    } else {
        guess = RocText.digits_u64_or(ans_s, 19, 0)
        wanted = ch_answer(st.level, st.round)
        if guess == wanted {
            gain = ch_base_points(st.level, st.round) + st.streak * 25
            new_round = st.round + 1
            won = new_round >= 6
            nxt = {
                level: st.level,
                round: new_round,
                lives: st.lives,
                score: st.score + gain,
                streak: st.streak + 1,
                correct: st.correct + 1,
                hints: st.hints,
                hinted: Bool.False,
                phase: if won { "w" } else { "p" },
            }
            if won {
                ch_with(model, ch_encode(nxt), "CORRECT +${U64.to_str(gain)} QUEST COMPLETE! WIN Score:${U64.to_str(nxt.score)} Lives:${U64.to_str(nxt.lives)} Streak:${U64.to_str(nxt.streak)} Grade:${ch_grade(nxt)} | next = harder Lv${U64.to_str(st.level + 1)} | challenge off = exit | [Challenge] [Hint] [Next] [Help]")
            } else {
                ch_with(model, ch_encode(nxt), "CORRECT +${U64.to_str(gain)} Score:${U64.to_str(nxt.score)} Streak:${U64.to_str(nxt.streak)} Lives:${U64.to_str(nxt.lives)} | ${ch_question_line(ch_encode(nxt))}")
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
            }
            if lost {
                ch_with(model, ch_encode(nxt), "WRONG QUEST FAILED LOSE Lives:0 Score:${U64.to_str(nxt.score)} Grade:F Answer was ${U64.to_str(wanted)} | next = harder Lv${U64.to_str(st.level + 1)} | challenge restart = retry Lv1 | challenge off = exit")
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
            { key: "challenge_buttons", value: RocJson.String("[Challenge] [Hint] [Next] [Help]") },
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
            name: RocText.text_of(lowercase_bytes(name_bytes)),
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
            key_s = RocText.text_of(lowercase_bytes(List.sublist(bytes, { start: s, len: k_end - s })))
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
            low = lowercase_bytes(trimmed)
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
    low = lowercase_bytes(bytes)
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

    ch_nodes = if ch_active(model.game) {
        [Ui.panel("Link Quest", [Ui.text(ch_hud(model.game)), Ui.text(ch_goal_text), Ui.text(ch_question_line(model.game)), Ui.text("[Challenge] [Hint] [Next] [Help]")])]
    } else {
        []
    }
    ch_actions = if ch_active(model.game) {
        [
            Ui.action("challenge", "challenge", "Challenge"),
            Ui.action("hint", "hint", "Hint"),
            Ui.action("next", "next", "Next"),
        ]
    } else {
        []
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
        List.concat(
            [
            Ui.action("open_sample", "open /sample", "Sample"),
            Ui.action("follow_1", "follow 1", "Follow [1]"),
            Ui.action("back", "back", "Back"),
            Ui.action("embed", "embed", "Embed"),
            Ui.action("reset", "reset", "Reset"),
            Ui.action("help", "help", "Help"),
            ],
            ch_actions,
        ),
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
        [ch_hud(model.game), ch_goal_text, ch_question_line(model.game), "[Challenge] [Hint] [Next] [Help]"]
    } else {
        []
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
        Err(_) => init(0)
        Ok(obj) => {
            app_tag = RocJson.get_string_or(obj, "app", "")
            path = RocJson.get_string_or(obj, "current_path", "")
            if app_tag != "html-viewer" or path == "" {
                init(0)
            } else {
                raw_html = RocJson.get_string_or(obj, "raw_html", sample_html_for_path(path))
                {
                    current_path: path,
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
                    has_validation: RocJson.get_bool_or(obj, "has_validation", Bool.False),
                    steps: RocJson.get_digits_u64_or(obj, "steps", 19, 0),
                    game: ch_restored_game(obj),
                    last_msg: RocJson.get_string_or(obj, "last_msg", "READY"),
                }
            }
        }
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
            cmd: RocText.text_of(lowercase_bytes(cmd_clean)),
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
lowercase_ascii = |s| RocText.text_of(lowercase_bytes(Str.to_utf8(s)))

lowercase_bytes : List(U8) -> List(U8)
lowercase_bytes = |bytes| List.map(bytes, |b| if b >= 65 and b <= 90 { b + 32 } else { b })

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

# 8. Link Quest win path: 6 verified answers (5,3,5,2,45,6), streak scoring,
# grade S, then next starts the harder Lv2 run; idle hint/bare number untouched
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
    and Str.contains(idle_hint.last_msg, "OK ev=hint")
    and Str.contains(idle_bare.last_msg, "OK ev=5")
    and Str.contains(m0.last_msg, "LINK QUEST START Lv1")
    and Str.contains(stdio_view(m0), "[Challenge] [Hint] [Next] [Help]")
    and Str.contains(view(m0), "Link Quest")
    and Str.contains(records(m0), "challenge_hud")
    and browsed.game == m0.game
    and Str.contains(won.last_msg, "QUEST COMPLETE! WIN")
    and Str.contains(won.last_msg, "Score:1725")
    and Str.contains(won.last_msg, "Grade:S")
    and Str.contains(harder.last_msg, "LINK QUEST START Lv2 HARDER")
    and Str.contains(update(harder, 1, "answer 6").last_msg, "CORRECT")
    and off.game == ""
    and !Str.contains(snapshot(off), "\"game\"")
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
    and Str.contains(bad.last_msg, "ERR answer needs a number")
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
