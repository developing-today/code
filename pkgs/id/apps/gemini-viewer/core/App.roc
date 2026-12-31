import lib.Ui
import lib.Line
import lib.RocJson
import lib.RocText
import primitives.OptionalCap

## Gemini Protocol Viewer with Gemtext Parser, TLS SHA-256 TOFU Pinning & Full Status Handling.
##
## - Parses full Gemtext: `#`/`##`/`###` headings, `=> url [label]` links, `* ` list items,
##   `> ` block quotes, ```` ``` ```` preformatted toggle blocks, and text paragraphs.
## - Maintains a TLS TOFU SHA-256 certificate trust store (`host:port -> sha256`):
##   `first_use`, `matched`, and loud halt on `tofu_mismatch` (`halted: true`).
## - Handles all Gemini status families:
##   10 (input), 11 (sensitive input — masked with `*`, zero cleartext echo),
##   20 (success + Gemtext), 30/31 (redirect with strict loop cap of 5 -> `too_many_redirects`),
##   40..49 (temporary failure, empty body), 50..59 (permanent failure, empty body),
##   60..69 (client cert required, empty body).
## - Arcade CHALLENGE mode (additive, `challenge` to start): 6 escalating
##   multiple-choice rounds on the Gemini protocol as implemented above,
##   3 lives, streak scoring, `hint`/`next`/`answer <n>`/bare `1`-`4`
##   (or bare `one`-`four`); button labels are verbatim commands.
##   The init seed rotates question order and option positions, and each
##   won level rotates them again with fewer lives and pricier hints.
##   Hints are never free (denied when the score cannot pay), only a WIN
##   banks its score (a loss or mid-run exit forfeits it, and `next`
##   after a loss retries the same level instead of escalating), and
##   `challenge off`/`quit` exits back to the viewer, banking a win.
##   Resetting never drops difficulty: exiting or restarting preserves
##   the level (a banked win preserves the next, harder level), so
##   level 1 cannot be farmed for banked score. Wrong answers never
##   reveal the correct slot, and options carry no self-labelling tells.
##   Every state declares a verbatim `Buttons: [...]` row matching the
##   semantic action deck exactly (idle includes open/back/follow).
##   Idle viewer behaviour and legacy snapshots are unchanged; banked
##   score and a non-zero seed survive snapshot/restore.

GemBlock : {
    kind : Str,
    level : U64,
    text : Str,
    url : Str,
    alt : Str,
}

GemLink : {
    index : U64,
    url : Str,
    label : Str,
}

TofuPin : {
    host_port : Str,
    fingerprint : Str,
}

## Arcade challenge state (additive; idle = active Bool.False, over Bool.False).
ChalState : {
    active : Bool,
    over : Bool,
    won : Bool,
    round : U64,
    score : U64,
    banked : U64,
    lives : U64,
    streak : U64,
    correct : U64,
    level : U64,
    hint_used : Bool,
    grade : Str,
    seed : U64,
}

Model : {
    current_url : Str,
    status_code : U64,
    status_category : Str,
    status_meta : Str,
    raw_body : Str,
    has_empty_body : Bool,
    blocks : List(GemBlock),
    links : List(GemLink),
    tofu_pins : List(TofuPin),
    tofu_status : Str,
    halted : Bool,
    last_error : Str,
    redirect_hops : U64,
    input_masked : Bool,
    display_echo : Str,
    history : List(Str),
    steps : U64,
    chal : ChalState,
    seed : U64,
    last_msg : Str,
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

max_redirects : U64
max_redirects = 5

default_capsule_url : Str
default_capsule_url = "gemini://capsule.local:1965/"

default_capsule_fp : Str
default_capsule_fp = "sha256:capsule-local-v1"

sample_root_gemtext : Str
sample_root_gemtext = Str.join_with(
    [
        "# ID Gemini Capsule",
        "Welcome to the multi-platform Gemini viewer.",
        "## Protocol Features",
        "### Security & Syntax",
        "* Full Gemtext block parsing",
        "* TLS SHA-256 TOFU pinning",
        "> Privacy-preserving capsule browsing with zero ANSI escapes.",
        "```roc",
        "status = 20 # text/gemini",
        "```",
        "=> gemini://capsule.local:1965/about About this Capsule",
        "=> gemini://capsule.local:1965/redirect Redirect Demo",
        "=> gemini://capsule.local:1965/input Search Prompt (Status 10)",
        "=> gemini://capsule.local:1965/secret Passphrase Prompt (Status 11)",
        "=> gemini://capsule.local:1965/missing Missing Page (Status 51)",
    ],
    "\n",
)

sample_about_gemtext : Str
sample_about_gemtext = Str.join_with(
    [
        "# About ID Gemini Capsule",
        "Pure Roc Gemtext state machine with strict TOFU verification.",
        "=> gemini://capsule.local:1965/ Back to Home",
    ],
    "\n",
)

sample_redirect_target_gemtext : Str
sample_redirect_target_gemtext = Str.join_with(
    [
        "# Redirect Destination",
        "You arrived via a 30 Temporary Redirect (1 hop).",
        "=> gemini://capsule.local:1965/ Back to Home",
    ],
    "\n",
)

init : U64 -> Model
init = |seed| {
    parsed = parse_gemtext(sample_root_gemtext)
    {
        current_url: default_capsule_url,
        status_code: 20,
        status_category: "success",
        status_meta: "text/gemini",
        raw_body: sample_root_gemtext,
        has_empty_body: Bool.False,
        blocks: parsed.blocks,
        links: parsed.links,
        tofu_pins: [{ host_port: "capsule.local:1965", fingerprint: default_capsule_fp }],
        tofu_status: "first_use",
        halted: Bool.False,
        last_error: "",
        redirect_hops: 0,
        input_masked: Bool.False,
        display_echo: "",
        history: [],
        steps: 0,
        chal: chal_idle,
        seed: seed % 1000003,
        last_msg: "READY 20 text/gemini url=${default_capsule_url}",
    }
}

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    split = split_command_and_rest(raw_ev)
    if split.cmd == "" {
        with_msg(model, "ERR empty command - type 'help'")
    } else {
        match split.cmd {
            "open" => cmd_open(model, split.rest)
            "pin" => cmd_pin(model, split.rest)
            "verify_tofu" => cmd_verify_tofu(model, split.rest)
            "redirect" => cmd_redirect(model, split.rest)
            "status" => cmd_status(model, split.rest)
            "input" => cmd_input(model, split.rest)
            "parse" => cmd_parse(model, split.rest)
            "follow" => cmd_follow(model, split.rest)
            "back" => cmd_back(model, split.rest)
            "challenge" => cmd_challenge(model, split.rest)
            "answer" => cmd_answer(model, split.rest)
            "1" => cmd_bare_answer(model, 1, split.rest)
            "2" => cmd_bare_answer(model, 2, split.rest)
            "3" => cmd_bare_answer(model, 3, split.rest)
            "4" => cmd_bare_answer(model, 4, split.rest)
            "one" => cmd_bare_word(model, 1, "one", split.rest)
            "two" => cmd_bare_word(model, 2, "two", split.rest)
            "three" => cmd_bare_word(model, 3, "three", split.rest)
            "four" => cmd_bare_word(model, 4, "four", split.rest)
            "hint" => cmd_hint(model, split.rest)
            "next" => cmd_next(model, split.rest)
            "help" => cmd_help(model, split.rest)
            "reset" => cmd_reset(model, split.rest)
            "quit" => cmd_quit(model, split.rest)
            _ => with_msg(model, "ERR unknown command '${Line.format_line(split.cmd)}' - type 'help'")
        }
    }
}

# --- TOFU Certificate Trust Store ---

check_tofu : List(TofuPin), Str, Str -> { status : Str, pins : List(TofuPin), expected : Str }
check_tofu = |pins, host_port, fp| {
    existing = find_tofu_pin(pins, host_port)
    if existing == "" {
        {
            status: "first_use",
            pins: List.append(pins, { host_port: host_port, fingerprint: fp }),
            expected: fp,
        }
    } else if existing == fp {
        {
            status: "matched",
            pins: pins,
            expected: existing,
        }
    } else {
        # Mismatch: NEVER overwrite existing pin!
        {
            status: "tofu_mismatch",
            pins: pins,
            expected: existing,
        }
    }
}

find_tofu_pin : List(TofuPin), Str -> Str
find_tofu_pin = |pins, host_port| {
    List.fold(pins, "", |found, p| if found != "" { found } else if p.host_port == host_port { p.fingerprint } else { "" })
}

upsert_tofu_pin : List(TofuPin), Str, Str -> List(TofuPin)
upsert_tofu_pin = |pins, host_port, fp| {
    if List.any(pins, |p| p.host_port == host_port) {
        List.map(pins, |p| if p.host_port == host_port { { host_port: host_port, fingerprint: fp } } else { p })
    } else {
        List.append(pins, { host_port: host_port, fingerprint: fp })
    }
}

cmd_pin : Model, Str -> Model
cmd_pin = |model, rest| {
    tokens = split_spaces(Str.to_utf8(Line.sanitize(rest)))
    hp = RocText.text_of(List.get(tokens, 0) ?? [])
    fp = RocText.text_of(List.get(tokens, 1) ?? [])
    if hp == "" or fp == "" or List.len(tokens) > 2 {
        with_msg(model, "ERR pin requires exactly <host:port> <fp>")
    } else {
        next_pins = upsert_tofu_pin(model.tofu_pins, hp, fp)
        {
            current_url: model.current_url,
            status_code: model.status_code,
            status_category: model.status_category,
            status_meta: model.status_meta,
            raw_body: model.raw_body,
            has_empty_body: model.has_empty_body,
            blocks: model.blocks,
            links: model.links,
            tofu_pins: next_pins,
            tofu_status: "pinned",
            halted: Bool.False,
            last_error: "",
            redirect_hops: model.redirect_hops,
            input_masked: model.input_masked,
            display_echo: model.display_echo,
            history: model.history,
            steps: model.steps + 1,
            chal: model.chal,
            seed: model.seed,
            last_msg: "TOFU_PINNED host=${hp} fp=${fp}",
        }
    }
}

cmd_verify_tofu : Model, Str -> Model
cmd_verify_tofu = |model, rest| {
    tokens = split_spaces(Str.to_utf8(Line.sanitize(rest)))
    hp = RocText.text_of(List.get(tokens, 0) ?? [])
    fp = RocText.text_of(List.get(tokens, 1) ?? [])
    if hp == "" or fp == "" or List.len(tokens) > 2 {
        with_msg(model, "ERR verify_tofu requires exactly <host:port> <fp>")
    } else {
        res = check_tofu(model.tofu_pins, hp, fp)
        if res.status == "tofu_mismatch" {
            {
                current_url: model.current_url,
                status_code: model.status_code,
                status_category: model.status_category,
                status_meta: model.status_meta,
                raw_body: "",
                has_empty_body: Bool.True,
                blocks: [],
                links: [],
                tofu_pins: res.pins,
                tofu_status: "tofu_mismatch",
                halted: Bool.True,
                last_error: "tofu_mismatch",
                redirect_hops: model.redirect_hops,
                input_masked: model.input_masked,
                display_echo: model.display_echo,
                history: model.history,
                steps: model.steps + 1,
                chal: model.chal,
                seed: model.seed,
                last_msg: "HALT: tofu_mismatch host=${hp} expected=${res.expected} actual=${fp}",
            }
        } else {
            {
                current_url: model.current_url,
                status_code: model.status_code,
                status_category: model.status_category,
                status_meta: model.status_meta,
                raw_body: model.raw_body,
                has_empty_body: model.has_empty_body,
                blocks: model.blocks,
                links: model.links,
                tofu_pins: res.pins,
                tofu_status: res.status,
                halted: Bool.False,
                last_error: "",
                redirect_hops: model.redirect_hops,
                input_masked: model.input_masked,
                display_echo: model.display_echo,
                history: model.history,
                steps: model.steps + 1,
                chal: model.chal,
                seed: model.seed,
                last_msg: "TOFU ${res.status} host=${hp} fp=${fp}",
            }
        }
    }
}

# --- Open, Redirect, Status, Input, Parse, Follow, Back ---

cmd_open : Model, Str -> Model
cmd_open = |model, rest| {
    tokens = split_spaces(Str.to_utf8(Line.sanitize(rest)))
    raw_url = RocText.text_of(List.get(tokens, 0) ?? [])
    opt_fp = RocText.text_of(List.get(tokens, 1) ?? [])
    if List.len(tokens) > 2 {
        with_msg(model, "ERR open takes <url> [fp] - type 'help'")
    } else {
        url = if raw_url == "" { default_capsule_url } else { normalize_gemini_url(raw_url) }
        hp = extract_host_port(url)
        eff_fp = if opt_fp != "" {
            opt_fp
        } else if hp == "capsule.local:1965" {
            default_capsule_fp
        } else {
            "sha256:auto-${hp}"
        }
        tofu = check_tofu(model.tofu_pins, hp, eff_fp)
        if tofu.status == "tofu_mismatch" {
            {
                current_url: url,
                status_code: 0,
                status_category: "halted",
                status_meta: "tofu_mismatch",
                raw_body: "",
                has_empty_body: Bool.True,
                blocks: [],
                links: [],
                tofu_pins: tofu.pins,
                tofu_status: "tofu_mismatch",
                halted: Bool.True,
                last_error: "tofu_mismatch",
                redirect_hops: 0,
                input_masked: Bool.False,
                display_echo: "",
                history: model.history,
                steps: model.steps + 1,
                chal: model.chal,
                seed: model.seed,
                last_msg: "HALT: tofu_mismatch host=${hp} expected=${tofu.expected} actual=${eff_fp}",
            }
        } else {
            open_trusted_url(model, url, tofu.pins, tofu.status, Bool.True)
    }
    }
}

open_trusted_url : Model, Str, List(TofuPin), Str, Bool -> Model
open_trusted_url = |model, url, pins, tofu_st, push_hist| {
    next_hist = if push_hist and model.current_url != "" and model.current_url != url {
        List.append(model.history, model.current_url)
    } else {
        model.history
    }
    path = extract_url_path(url)
    if path == "/loop" {
        # Simulated redirect loop exceeding max_redirects (5)
        {
            current_url: url,
            status_code: 30,
            status_category: "redirect",
            status_meta: url,
            raw_body: "",
            has_empty_body: Bool.True,
            blocks: [],
            links: [],
            tofu_pins: pins,
            tofu_status: tofu_st,
            halted: Bool.True,
            last_error: "too_many_redirects",
            redirect_hops: max_redirects + 1,
            input_masked: Bool.False,
            display_echo: "",
            history: next_hist,
            steps: model.steps + 1,
            chal: model.chal,
            seed: model.seed,
            last_msg: "ABORT: too_many_redirects (limit=5)",
        }
    } else if path == "/redirect" {
        target = "gemini://${extract_host_port(url)}/target"
        parsed = parse_gemtext(sample_redirect_target_gemtext)
        {
            current_url: target,
            status_code: 20,
            status_category: "success",
            status_meta: "text/gemini",
            raw_body: sample_redirect_target_gemtext,
            has_empty_body: Bool.False,
            blocks: parsed.blocks,
            links: parsed.links,
            tofu_pins: pins,
            tofu_status: tofu_st,
            halted: Bool.False,
            last_error: "",
            redirect_hops: 1,
            input_masked: Bool.False,
            display_echo: "",
            history: next_hist,
            steps: model.steps + 1,
            chal: model.chal,
            seed: model.seed,
            last_msg: "OPENED 20 (via 30 hops=1) url=${target}",
        }
    } else if path == "/input" {
        apply_status_transition(model, url, 10, "Enter search query", "", pins, tofu_st, next_hist, 0)
    } else if path == "/secret" {
        apply_status_transition(model, url, 11, "Enter passphrase", "", pins, tofu_st, next_hist, 0)
    } else if path == "/temp-fail" {
        apply_status_transition(model, url, 40, "Temporary failure", "", pins, tofu_st, next_hist, 0)
    } else if path == "/missing" {
        apply_status_transition(model, url, 51, "Not found", "", pins, tofu_st, next_hist, 0)
    } else if path == "/cert-required" {
        apply_status_transition(model, url, 60, "Client certificate required", "", pins, tofu_st, next_hist, 0)
    } else if path == "/about" {
        apply_status_transition(model, url, 20, "text/gemini", sample_about_gemtext, pins, tofu_st, next_hist, 0)
    } else if path == "/target" {
        apply_status_transition(model, url, 20, "text/gemini", sample_redirect_target_gemtext, pins, tofu_st, next_hist, 0)
    } else if path == "/" or path == "" {
        apply_status_transition(model, url, 20, "text/gemini", sample_root_gemtext, pins, tofu_st, next_hist, 0)
    } else {
        body = "# Capsule Page ${path}\nLoaded ${url}\n=> ${default_capsule_url} Home"
        apply_status_transition(model, url, 20, "text/gemini", body, pins, tofu_st, next_hist, 0)
    }
}

cmd_redirect : Model, Str -> Model
cmd_redirect = |model, raw_target| {
    target = trim_str(Line.sanitize(raw_target))
    if List.len(split_spaces(Str.to_utf8(target))) > 1 {
        with_msg(model, "ERR redirect takes exactly one <url> - type 'help'")
    } else {
        eff_target = if target == "" { model.current_url } else { normalize_gemini_url(target) }
        next_hops = model.redirect_hops + 1
        if next_hops > max_redirects {
            {
                current_url: eff_target,
                status_code: 30,
                status_category: "redirect",
                status_meta: eff_target,
                raw_body: "",
                has_empty_body: Bool.True,
                blocks: [],
                links: [],
                tofu_pins: model.tofu_pins,
                tofu_status: model.tofu_status,
                halted: Bool.True,
                last_error: "too_many_redirects",
                redirect_hops: next_hops,
                input_masked: Bool.False,
                display_echo: "",
                history: model.history,
                steps: model.steps + 1,
                chal: model.chal,
                seed: model.seed,
                last_msg: "ABORT: too_many_redirects (hops=${U64.to_str(next_hops)} > 5)",
            }
        } else {
            {
                current_url: eff_target,
                status_code: 30,
                status_category: "redirect",
                status_meta: eff_target,
                raw_body: "",
                has_empty_body: Bool.True,
                blocks: [],
                links: [],
                tofu_pins: model.tofu_pins,
                tofu_status: model.tofu_status,
                halted: Bool.False,
                last_error: "",
                redirect_hops: next_hops,
                input_masked: Bool.False,
                display_echo: "",
                history: model.history,
                steps: model.steps + 1,
                chal: model.chal,
                seed: model.seed,
                last_msg: "REDIRECT hop=${U64.to_str(next_hops)}/5 -> ${eff_target}",
            }
        }
    }
}

cmd_status : Model, Str -> Model
cmd_status = |model, rest| {
    sub = split_command_and_rest(rest)
    code = RocText.digits_u64_or(sub.cmd, 19, 0)
    meta = trim_str(Line.sanitize(sub.rest))
    eff_meta = if meta != "" { meta } else { default_meta_for_status(code) }
    if code == 30 or code == 31 {
        next_hops = model.redirect_hops + 1
        if next_hops > max_redirects {
            {
                current_url: model.current_url,
                status_code: code,
                status_category: "redirect",
                status_meta: eff_meta,
                raw_body: "",
                has_empty_body: Bool.True,
                blocks: [],
                links: [],
                tofu_pins: model.tofu_pins,
                tofu_status: model.tofu_status,
                halted: Bool.True,
                last_error: "too_many_redirects",
                redirect_hops: next_hops,
                input_masked: Bool.False,
                display_echo: "",
                history: model.history,
                steps: model.steps + 1,
                chal: model.chal,
                seed: model.seed,
                last_msg: "ABORT: too_many_redirects (hops=${U64.to_str(next_hops)} > 5)",
            }
        } else {
            apply_status_transition(model, model.current_url, code, eff_meta, "", model.tofu_pins, model.tofu_status, model.history, next_hops)
        }
    } else if code >= 20 and code <= 29 {
        body = if model.raw_body == "" { sample_root_gemtext } else { model.raw_body }
        apply_status_transition(model, model.current_url, code, eff_meta, body, model.tofu_pins, model.tofu_status, model.history, 0)
    } else if code >= 10 and code <= 69 {
        # Non-2x Gemini statuses MUST have an empty body!
        apply_status_transition(model, model.current_url, code, eff_meta, "", model.tofu_pins, model.tofu_status, model.history, 0)
    } else {
        with_msg(model, "ERR invalid_gemini_status=${sub.cmd}")
    }
}

apply_status_transition : Model, Str, U64, Str, Str, List(TofuPin), Str, List(Str), U64 -> Model
apply_status_transition = |model, url, code, meta, body, pins, tofu_st, hist, hops| {
    cat = status_category_for(code)
    is_success = code >= 20 and code <= 29
    parsed = if is_success { parse_gemtext(body) } else { { blocks: [], links: [] } }
    {
        current_url: url,
        status_code: code,
        status_category: cat,
        status_meta: meta,
        raw_body: if is_success { body } else { "" },
        has_empty_body: !is_success,
        blocks: parsed.blocks,
        links: parsed.links,
        tofu_pins: pins,
        tofu_status: tofu_st,
        halted: Bool.False,
        last_error: "",
        redirect_hops: hops,
        input_masked: Bool.False,
        display_echo: "",
        history: hist,
        steps: model.steps + 1,
        chal: model.chal,
        seed: model.seed,
        last_msg: "STATUS ${U64.to_str(code)} (${cat}) ${meta}",
    }
}

cmd_input : Model, Str -> Model
cmd_input = |model, raw_input| {
    clean = trim_str(Line.sanitize(raw_input))
    if model.status_code == 11 {
        # Status 11 sensitive input: mask every character with `*`, NEVER store or echo cleartext!
        char_len = utf8_char_count(Str.to_utf8(clean))
        stars_n = if char_len == 0 { 0 } else { char_len }
        masked = Str.join_with(List.repeat("*", stars_n), "")
        {
            current_url: model.current_url,
            status_code: model.status_code,
            status_category: "sensitive_input",
            status_meta: model.status_meta,
            raw_body: "",
            has_empty_body: Bool.True,
            blocks: [],
            links: [],
            tofu_pins: model.tofu_pins,
            tofu_status: model.tofu_status,
            halted: Bool.False,
            last_error: "",
            redirect_hops: model.redirect_hops,
            input_masked: Bool.True,
            display_echo: masked,
            history: model.history,
            steps: model.steps + 1,
            chal: model.chal,
            seed: model.seed,
            last_msg: "INPUT_MASKED ${masked}",
        }
    } else {
        {
            current_url: model.current_url,
            status_code: model.status_code,
            status_category: model.status_category,
            status_meta: model.status_meta,
            raw_body: model.raw_body,
            has_empty_body: model.has_empty_body,
            blocks: model.blocks,
            links: model.links,
            tofu_pins: model.tofu_pins,
            tofu_status: model.tofu_status,
            halted: Bool.False,
            last_error: "",
            redirect_hops: model.redirect_hops,
            input_masked: Bool.False,
            display_echo: clean,
            history: model.history,
            steps: model.steps + 1,
            chal: model.chal,
            seed: model.seed,
            last_msg: "INPUT ${clean}",
        }
    }
}

cmd_parse : Model, Str -> Model
cmd_parse = |model, raw_gemtext| {
    expanded = unescape_newlines(raw_gemtext)
    parsed = parse_gemtext(expanded)
    {
        current_url: model.current_url,
        status_code: 20,
        status_category: "success",
        status_meta: "text/gemini",
        raw_body: expanded,
        has_empty_body: Bool.False,
        blocks: parsed.blocks,
        links: parsed.links,
        tofu_pins: model.tofu_pins,
        tofu_status: model.tofu_status,
        halted: Bool.False,
        last_error: "",
        redirect_hops: 0,
        input_masked: Bool.False,
        display_echo: "",
        history: model.history,
        steps: model.steps + 1,
        chal: model.chal,
        seed: model.seed,
        last_msg: "PARSED blocks=${U64.to_str(List.len(parsed.blocks))} links=${U64.to_str(List.len(parsed.links))}",
    }
}

cmd_follow : Model, Str -> Model
cmd_follow = |model, raw_idx| {
    idx = RocText.digits_u64_or(trim_str(Line.sanitize(raw_idx)), 19, 0)
    if List.len(split_spaces(Str.to_utf8(trim_str(Line.sanitize(raw_idx))))) != 1 {
        with_msg(model, "ERR follow takes exactly one <idx> - type 'help'")
    } else if idx < 1 or idx > List.len(model.links) {
        with_msg(model, "ERR invalid_link_index=${U64.to_str(idx)}")
    } else {
        match List.get(model.links, idx - 1) {
            Err(_) => with_msg(model, "ERR invalid_link_index=${U64.to_str(idx)}")
            Ok(lnk) => cmd_open(model, lnk.url)
        }
    }
}

cmd_back : Model, Str -> Model
cmd_back = |model, rest| {
    hlen = List.len(model.history)
    if trim_str(Line.sanitize(rest)) != "" {
        with_msg(model, "ERR back takes no arguments - type 'help'")
    } else if hlen == 0 {
        with_msg(model, "BACK: history empty")
    } else {
        prev = List.get(model.history, hlen - 1) ?? default_capsule_url
        rest_hist = List.sublist(model.history, { start: 0, len: hlen - 1 })
        m_trim = {
            current_url: model.current_url,
            status_code: model.status_code,
            status_category: model.status_category,
            status_meta: model.status_meta,
            raw_body: model.raw_body,
            has_empty_body: model.has_empty_body,
            blocks: model.blocks,
            links: model.links,
            tofu_pins: model.tofu_pins,
            tofu_status: model.tofu_status,
            halted: Bool.False,
            last_error: "",
            redirect_hops: 0,
            input_masked: Bool.False,
            display_echo: "",
            history: rest_hist,
            steps: model.steps,
            chal: model.chal,
            seed: model.seed,
            last_msg: model.last_msg,
        }
        open_trusted_url(m_trim, prev, model.tofu_pins, model.tofu_status, Bool.False)
    }
}

with_msg : Model, Str -> Model
with_msg = |model, msg| {
    current_url: model.current_url,
    status_code: model.status_code,
    status_category: model.status_category,
    status_meta: model.status_meta,
    raw_body: model.raw_body,
    has_empty_body: model.has_empty_body,
    blocks: model.blocks,
    links: model.links,
    tofu_pins: model.tofu_pins,
    tofu_status: model.tofu_status,
    halted: model.halted,
    last_error: model.last_error,
    redirect_hops: model.redirect_hops,
    input_masked: model.input_masked,
    display_echo: model.display_echo,
    history: model.history,
    steps: model.steps + 1,
    chal: model.chal,
    seed: model.seed,
    last_msg: msg,
}

# --- Arcade Challenge Mode (additive; idle viewer behaviour unchanged) ---
#
# Rules (also in README): 6 escalating multiple-choice rounds on the Gemini
# protocol as implemented/documented in this app. One answer per round:
# a wrong answer costs 1 of 3 lives, resets the streak, and advances.
# Correct = 100 pts + 25 per current streak. `hint` costs 25 pts (times
# level), once per round, and is DENIED when the score cannot pay - there
# are no free hints (re-reading an already-paid hint is free). `next`
# mid-game SKIPS the round at the cost of 1 life; `next` after a WIN banks
# the score and starts a harder run (level +1: fewer lives, pricier hints,
# question order and options rotated), while `next` after a LOSS forfeits
# the score and retries the same level. Only a win ever banks: quitting
# mid-run or after a loss forfeits the run score, quitting after a win
# banks it. Win = at least 4/6 correct when round 6 ends; running out of
# lives loses at once. Grade on a win, by score: S >= 800, A >= 600,
# B >= 450, else C. The init seed rotates question order/options, so a
# memorised answer sequence only works for seed 0 at level 1.
# `challenge off` / `quit` while playing exits back to the viewer.
# Reset preserves setup: exit/restart keeps the current level (a banked
# win keeps level+1), so quitting to re-farm level 1 is impossible.
# A wrong answer never reveals the correct slot (that would leak the
# rotated answer key for the retry), and no option labels itself wrong.
# When no challenge is active, `answer`/`1`-`4`/`one`-`four`/`hint`/`next`
# keep their legacy idle reply ("OK ev=<cmd>") and `quit` still replies
# "BYE"; unknown or empty commands are loud ERRs, never silent OKs.

chal_idle : ChalState
chal_idle = {
    active: Bool.False,
    over: Bool.False,
    won: Bool.False,
    round: 1,
    score: 0,
    banked: 0,
    lives: 3,
    streak: 0,
    correct: 0,
    level: 1,
    hint_used: Bool.False,
    grade: "-",
    seed: 0,
}

chal_clamp_level : U64 -> U64
chal_clamp_level = |level| {
    if level < 1 { 1 } else if level > 20 { 20 } else { level }
}

# Banked score is capped at the snapshot ceiling so banking can never
# overflow or mint a value restore would silently truncate.
chal_bank_add : U64, U64 -> U64
chal_bank_add = |banked, score| {
    total = banked + score
    if total > 999999 { 999999 } else { total }
}

# Highest score reachable with `correct` correct answers (all consecutive,
# no hint bought); used to clamp forged snapshots to reachable states.
chal_max_score : U64 -> U64
chal_max_score = |correct| match correct {
    0 => 0
    1 => 100
    2 => 225
    3 => 375
    4 => 550
    5 => 750
    _ => 975
}

chal_fresh : U64, U64, U64 -> ChalState
chal_fresh = |banked, level, seed| {
    active: Bool.True,
    over: Bool.False,
    won: Bool.False,
    round: 1,
    score: 0,
    banked: if banked > 999999 { 999999 } else { banked },
    lives: chal_lives_for_level(chal_clamp_level(level)),
    streak: 0,
    correct: 0,
    level: chal_clamp_level(level),
    hint_used: Bool.False,
    grade: "-",
    seed: seed % 1000003,
}

chal_lives_for_level : U64 -> U64
chal_lives_for_level = |level| {
    if level <= 1 { 3 } else if level == 2 { 2 } else { 1 }
}

chal_hint_cost : U64 -> U64
chal_hint_cost = |level| {
    if level == 0 { 25 } else { 25 * level }
}

chal_grade_for : U64, U64 -> Str
chal_grade_for = |score, correct| {
    if correct < 4 {
        "-"
    } else if score >= 800 {
        "S"
    } else if score >= 600 {
        "A"
    } else if score >= 450 {
        "B"
    } else {
        "C"
    }
}

ChalQuestion : {
    prompt : Str,
    opt1 : Str,
    opt2 : Str,
    opt3 : Str,
    opt4 : Str,
    correct : U64,
    hint_text : Str,
}

# Questions are derived from this app's own code/README (default capsule URL
# and port, gemtext parser line types, status families, redirect cap, TOFU).
# Seed 0 at level 1 is the identity rotation (documented answer sequence);
# any other seed, and every won level, rotates both the question order and
# the option positions so memorised sequences stop working.
chal_question : ChalState -> ChalQuestion
chal_question = |c| {
    level = if c.level < 1 { 1 } else { c.level }
    round = if c.round < 1 { 1 } else if c.round > 6 { 6 } else { c.round }
    q_shift = (c.seed % 6 + (level - 1) % 6) % 6
    opt_rot = (c.seed % 4 + (level - 1) % 4) % 4
    base = chal_question_base((round - 1 + q_shift) % 6 + 1)
    {
        prompt: base.prompt,
        opt1: chal_opt(base, opt_rot % 4 + 1),
        opt2: chal_opt(base, (opt_rot + 1) % 4 + 1),
        opt3: chal_opt(base, (opt_rot + 2) % 4 + 1),
        opt4: chal_opt(base, (opt_rot + 3) % 4 + 1),
        correct: (base.correct + 3 - opt_rot) % 4 + 1,
        hint_text: base.hint_text,
    }
}

chal_opt : ChalQuestion, U64 -> Str
chal_opt = |q, idx| match idx {
    1 => q.opt1
    2 => q.opt2
    3 => q.opt3
    _ => q.opt4
}

chal_question_base : U64 -> ChalQuestion
chal_question_base = |round| match round {
    1 => {
        prompt: "A Gemini URL looks like gemini://capsule.local:1965/ - what is the default port?",
        opt1: "70",
        opt2: "1965",
        opt3: "443",
        opt4: "23",
        correct: 2,
        hint_text: "It is right there in this viewer's default capsule URL.",
    }
    2 => {
        prompt: "Which gemtext line type starts a link?",
        opt1: "* url label",
        opt2: "> url label",
        opt3: "=> url label",
        opt4: "# url label",
        correct: 3,
        hint_text: "Link lines are the only gemtext lines carrying a URL; they start with an arrow.",
    }
    3 => {
        prompt: "Status 20 (the 2x family) means what?",
        opt1: "Success - meta is the MIME type and a body follows (e.g. text/gemini)",
        opt2: "Input required from the user",
        opt3: "Permanent failure",
        opt4: "Client certificate required",
        correct: 1,
        hint_text: "20 text/gemini is what this viewer shows for the home capsule.",
    }
    4 => {
        prompt: "Which status asks for sensitive input, masked with * and never echoed in cleartext?",
        opt1: "10",
        opt2: "40",
        opt3: "60",
        opt4: "11",
        correct: 4,
        hint_text: "It is in the 1x input family, one past plain input 10.",
    }
    5 => {
        prompt: "Statuses 30/31 are redirects. This viewer follows at most how many hops before aborting with too_many_redirects?",
        opt1: "3 hops",
        opt2: "5 hops",
        opt3: "10 hops",
        opt4: "No limit - it follows forever",
        correct: 2,
        hint_text: "max_redirects in this app; the next hop past the cap aborts.",
    }
    _ => {
        prompt: "The server certificate fingerprint does not match the pinned TOFU fingerprint (tofu_mismatch). What does this viewer do?",
        opt1: "Overwrites the pin with the new fingerprint and continues",
        opt2: "Halts loudly and keeps the old pin",
        opt3: "Ignores it as long as the status is 20",
        opt4: "Treats it as a 30 redirect and follows it",
        correct: 2,
        hint_text: "TOFU is trust on first use; a changed cert is never silently accepted.",
    }
}

chal_hud : ChalState -> Str
chal_hud = |c| {
    "CHALLENGE goal=answer at least 4/6 correct score=${U64.to_str(c.score)} banked=${U64.to_str(c.banked)} round=${U64.to_str(c.round)}/6 correct=${U64.to_str(c.correct)}/6 lives=${U64.to_str(c.lives)} streak=${U64.to_str(c.streak)} level=${U64.to_str(c.level)} grade=${c.grade} hint_cost=${U64.to_str(chal_hint_cost(c.level))}"
}

chal_over_next : Bool -> Str
chal_over_next = |won| {
    if won { "banks the score into a harder run" } else { "retries this level (score forfeited)" }
}

chal_exit_phrase : Bool -> Str
chal_exit_phrase = |won| {
    if won { "banks the win" } else { "forfeits the score" }
}

chal_banner : ChalState -> Str
chal_banner = |c| {
    if c.won {
        "CHALLENGE WIN grade=${c.grade} correct=${U64.to_str(c.correct)}/6 score=${U64.to_str(c.score)} banked=${U64.to_str(c.banked)}"
    } else {
        "CHALLENGE LOSE correct=${U64.to_str(c.correct)}/6 score=${U64.to_str(c.score)} banked=${U64.to_str(c.banked)} - the capsule keeps its secrets"
    }
}

# Declared button row + HUD/question text shared by the semantic view and
# the stdio view while a challenge is active (empty when idle).
# Declared verbatim button row, state-aware and matching the semantic
# action deck exactly in every state (idle includes the viewer actions
# and one follow button per actual link; playing/game-over list only
# the challenge commands offered there). Labels are verbatim commands:
# the same text works in the text box, the Quake terminal (any case,
# optional leading `/`), and stdio.
chal_buttons : Model -> Str
chal_buttons = |model| {
    c = model.chal
    if c.active and !c.over {
        "Buttons: [answer 1] [answer 2] [answer 3] [answer 4] [hint] [next] [help] [challenge off]"
    } else if c.active {
        "Buttons: [next] [challenge] [help] [challenge off]"
    } else {
        follows = Str.join_with(List.map(model.links, |lnk| "[follow ${U64.to_str(lnk.index)}]"), " ")
        suffix = if follows == "" { "" } else { " ${follows}" }
        "Buttons: [challenge] [help] [open ${default_capsule_url}] [back]${suffix}"
    }
}

chal_lines : Model -> List(Str)
chal_lines = |model| {
    c = model.chal
    if !c.active {
        [chal_buttons(model), "type 'challenge' to play the Gemini protocol quiz"]
    } else if c.over {
        [
            chal_hud(c),
            chal_banner(c),
            "GAME OVER - 'next' ${chal_over_next(c.won)}, 'challenge' restarts at the preserved level, 'quit' or 'challenge off' returns to the viewer.",
            chal_buttons(model),
        ]
    } else {
        q = chal_question(c)
        danger = if c.lives == 1 {
            ["DANGER: last life - one more wrong answer ends the run!"]
        } else {
            []
        }
        List.concat(
            List.concat([chal_hud(c)], danger),
            [
                "Q${U64.to_str(c.round)}: ${q.prompt}",
                "1) ${q.opt1}",
                "2) ${q.opt2}",
                "3) ${q.opt3}",
                "4) ${q.opt4}",
                chal_buttons(model),
            ],
        )
    }
}

chal_with : Model, ChalState, Str -> Model
chal_with = |model, chal, msg| {
    current_url: model.current_url,
    status_code: model.status_code,
    status_category: model.status_category,
    status_meta: model.status_meta,
    raw_body: model.raw_body,
    has_empty_body: model.has_empty_body,
    blocks: model.blocks,
    links: model.links,
    tofu_pins: model.tofu_pins,
    tofu_status: model.tofu_status,
    halted: model.halted,
    last_error: model.last_error,
    redirect_hops: model.redirect_hops,
    input_masked: model.input_masked,
    display_echo: model.display_echo,
    history: model.history,
    steps: model.steps + 1,
    chal: chal,
    seed: model.seed,
    last_msg: msg,
}

chal_exit : Model, Str -> Model
chal_exit = |model, how| {
    c = model.chal
    # Only a finished WIN banks; leaving mid-run or after a loss forfeits.
    banked = chal_bank_add(c.banked, if c.over and c.won { c.score } else { 0 })
    forfeited = if c.over and c.won { 0 } else { c.score }
    # Preserve setup: a banked win keeps the next harder level, any
    # other exit keeps the current level - never a drop to level 1.
    keep_level = chal_clamp_level(if c.over and c.won { c.level + 1 } else { c.level })
    chal_with(
        model,
        {
            active: Bool.False,
            over: Bool.False,
            won: Bool.False,
            round: 1,
            score: 0,
            banked: banked,
            lives: chal_lives_for_level(keep_level),
            streak: 0,
            correct: 0,
            level: keep_level,
            hint_used: Bool.False,
            grade: "-",
            seed: c.seed,
        },
        "CHALLENGE OFF (${how}) back to viewer banked=${U64.to_str(banked)} forfeited=${U64.to_str(forfeited)} level=${U64.to_str(keep_level)}",
    )
}

cmd_challenge : Model, Str -> Model
cmd_challenge = |model, rest| {
    sub = RocText.text_of(RocText.lowercase_bytes(Str.to_utf8(trim_str(Line.sanitize(rest)))))
    c = model.chal
    if sub == "off" {
        if c.active {
            chal_exit(model, "challenge off")
        } else {
            with_msg(model, "CHALLENGE already off - type 'challenge' to start")
        }
    } else if sub == "" or sub == "on" or sub == "start" {
        if c.active and !c.over {
            with_msg(model, "CHALLENGE already active round=${U64.to_str(c.round)}/6 - answer 1-4, hint, next (skip, -1 life), quit to exit")
        } else {
            banked = chal_bank_add(c.banked, if c.over and c.won { c.score } else { 0 })
            level = chal_clamp_level(if c.over and c.won { c.level + 1 } else { c.level })
            seed = if c.seed != 0 { c.seed } else { model.seed }
            chal_with(
                model,
                chal_fresh(banked, level, seed),
                "CHALLENGE START level=${U64.to_str(level)} lives=${U64.to_str(chal_lives_for_level(level))} goal=4/6 correct - answer 1-4 (or one-four), hint costs ${U64.to_str(chal_hint_cost(level))} pts (never free), next skips (-1 life), only a win banks score",
            )
        }
    } else {
        with_msg(model, "ERR challenge usage: 'challenge' to start, 'challenge off' to exit")
    }
}

cmd_quit : Model, Str -> Model
cmd_quit = |model, rest| {
    if trim_str(Line.sanitize(rest)) != "" {
        with_msg(model, "ERR quit takes no arguments - type 'help'")
    } else if model.chal.active {
        chal_exit(model, "quit")
    } else {
        with_msg(model, "BYE")
    }
}

cmd_help : Model, Str -> Model
cmd_help = |model, rest| {
    if trim_str(Line.sanitize(rest)) != "" {
        with_msg(model, "ERR help takes no arguments - type 'help'")
    } else if model.chal.active and model.chal.over {
        with_msg(model, "HELP challenge game over: next ${chal_over_next(model.chal.won)}, challenge (restart at preserved level), challenge off / quit exits to viewer (${chal_exit_phrase(model.chal.won)})")
    } else if model.chal.active {
        with_msg(model, "HELP challenge: answer 1-4 (or bare 1-4 / one-four), hint (-${U64.to_str(chal_hint_cost(model.chal.level))} pts, once per round, denied if you cannot pay), next (skip round, -1 life), challenge off / quit exits to viewer (forfeits run score)")
    } else {
        with_msg(model, "HELP viewer: open <url> [fp], follow <idx>, back, pin <host:port> <fp>, verify_tofu <host:port> <fp>, redirect <url>, status <code> [meta], input <text>, parse <gemtext>, challenge (arcade quiz), reset, quit")
    }
}

cmd_reset : Model, Str -> Model
cmd_reset = |model, rest| {
    if trim_str(Line.sanitize(rest)) != "" {
        with_msg(model, "ERR reset takes no arguments - type 'help'")
    } else {
        fresh = init(model.seed)
        # Preserve challenge difficulty and banked score so resetting never drops level.
        kept_level = if model.chal.level > fresh.chal.level { model.chal.level } else { fresh.chal.level }
        chal = { ..fresh.chal, banked: model.chal.banked, level: kept_level, seed: model.seed }
        { ..fresh, chal: chal, last_msg: "RESET 20 text/gemini url=${default_capsule_url}" }
    }
}

cmd_answer : Model, Str -> Model
cmd_answer = |model, rest| {
    if !model.chal.active {
        with_msg(model, "OK ev=answer")
    } else {
        chal_answer(model, parse_answer_token(rest))
    }
}

# Exactly one token: 1-4, one-four, or a-d. Anything else ("2 extra",
# "2junk", "22", "") is 0 and chal_answer rejects it loudly.
parse_answer_token : Str -> U64
parse_answer_token = |rest| {
    tok = RocText.text_of(RocText.lowercase_bytes(Str.to_utf8(trim_str(Line.sanitize(rest)))))
    match tok {
        "1" => 1
        "one" => 1
        "a" => 1
        "2" => 2
        "two" => 2
        "b" => 2
        "3" => 3
        "three" => 3
        "c" => 3
        "4" => 4
        "four" => 4
        "d" => 4
        _ => 0
    }
}

cmd_bare_answer : Model, U64, Str -> Model
cmd_bare_answer = |model, n, rest| {
    if trim_str(Line.sanitize(rest)) != "" {
        with_msg(model, "ERR bare answer takes no arguments - use 'answer ${U64.to_str(n)}'")
    } else if !model.chal.active {
        with_msg(model, "OK ev=${U64.to_str(n)}")
    } else {
        chal_answer(model, n)
    }
}

cmd_bare_word : Model, U64, Str, Str -> Model
cmd_bare_word = |model, n, word, rest| {
    if trim_str(Line.sanitize(rest)) != "" {
        with_msg(model, "ERR bare answer takes no arguments - use 'answer ${U64.to_str(n)}'")
    } else if !model.chal.active {
        with_msg(model, "OK ev=${word}")
    } else {
        chal_answer(model, n)
    }
}

chal_answer : Model, U64 -> Model
chal_answer = |model, n| {
    c = model.chal
    if c.over {
        with_msg(model, "CHALLENGE game over - 'next' ${chal_over_next(c.won)}, 'challenge' to restart, 'quit' to exit")
    } else if n < 1 or n > 4 {
        with_msg(model, "ERR answer must be exactly one of 1-4 (or one-four / a-d)")
    } else {
        q = chal_question(c)
        if n == q.correct {
            gained = 100 + 25 * c.streak
            chal_advance(
                model,
                {
                    active: Bool.True,
                    over: Bool.False,
                    won: Bool.False,
                    round: c.round,
                    score: c.score + gained,
                    banked: c.banked,
                    lives: c.lives,
                    streak: c.streak + 1,
                    correct: c.correct + 1,
                    level: c.level,
                    hint_used: c.hint_used,
                    grade: c.grade,
                    seed: c.seed,
                },
                "CORRECT +${U64.to_str(gained)} pts",
            )
        } else {
            chal_advance(
                model,
                {
                    active: Bool.True,
                    over: Bool.False,
                    won: Bool.False,
                    round: c.round,
                    score: c.score,
                    banked: c.banked,
                    lives: if c.lives == 0 { 0 } else { c.lives - 1 },
                    streak: 0,
                    correct: c.correct,
                    level: c.level,
                    hint_used: c.hint_used,
                    grade: c.grade,
                    seed: c.seed,
                },
                "WRONG -1 life (correct slot not revealed)",
            )
        }
    }
}

cmd_hint : Model, Str -> Model
cmd_hint = |model, rest| {
    c = model.chal
    if trim_str(Line.sanitize(rest)) != "" {
        with_msg(model, "ERR hint takes no arguments - type 'help'")
    } else if !c.active {
        with_msg(model, "OK ev=hint")
    } else if c.over {
        with_msg(model, "CHALLENGE game over - 'next' ${chal_over_next(c.won)}, 'challenge' to restart, 'quit' to exit")
    } else {
        q = chal_question(c)
        cost = chal_hint_cost(c.level)
        if c.hint_used {
            with_msg(model, "HINT (already paid this round) ${q.hint_text}")
        } else if c.score < cost {
            with_msg(model, "ERR hint costs ${U64.to_str(cost)} pts but score=${U64.to_str(c.score)} - no free hints, earn points first")
        } else {
            new_score = c.score - cost
            chal_with(
                model,
                {
                    active: Bool.True,
                    over: Bool.False,
                    won: Bool.False,
                    round: c.round,
                    score: new_score,
                    banked: c.banked,
                    lives: c.lives,
                    streak: c.streak,
                    correct: c.correct,
                    level: c.level,
                    hint_used: Bool.True,
                    grade: c.grade,
                    seed: c.seed,
                },
                "HINT -${U64.to_str(cost)} pts score=${U64.to_str(new_score)}: ${q.hint_text}",
            )
        }
    }
}

cmd_next : Model, Str -> Model
cmd_next = |model, rest| {
    c = model.chal
    if trim_str(Line.sanitize(rest)) != "" {
        with_msg(model, "ERR next takes no arguments - type 'help'")
    } else if !c.active {
        with_msg(model, "OK ev=next")
    } else if c.over and c.won {
        next_level = chal_clamp_level(c.level + 1)
        chal_with(
            model,
            chal_fresh(chal_bank_add(c.banked, c.score), next_level, c.seed),
            "CHALLENGE NEXT level=${U64.to_str(next_level)} banked=${U64.to_str(chal_bank_add(c.banked, c.score))} lives=${U64.to_str(chal_lives_for_level(next_level))} hint costs ${U64.to_str(chal_hint_cost(next_level))} pts - harder run, questions and options rotated, goal=4/6 correct",
        )
    } else if c.over {
        chal_with(
            model,
            chal_fresh(c.banked, c.level, c.seed),
            "CHALLENGE RETRY level=${U64.to_str(c.level)} banked=${U64.to_str(c.banked)} forfeited=${U64.to_str(c.score)} lives=${U64.to_str(chal_lives_for_level(c.level))} hint costs ${U64.to_str(chal_hint_cost(c.level))} pts - only a win banks score or escalates, goal=4/6 correct",
        )
    } else {
        # Mid-game `next` skips the round at the cost of 1 life.
        chal_advance(
            model,
            {
                active: Bool.True,
                over: Bool.False,
                won: Bool.False,
                round: c.round,
                score: c.score,
                banked: c.banked,
                lives: if c.lives == 0 { 0 } else { c.lives - 1 },
                streak: 0,
                correct: c.correct,
                level: c.level,
                hint_used: c.hint_used,
                grade: c.grade,
                seed: c.seed,
            },
            "SKIPPED round ${U64.to_str(c.round)} (-1 life)",
        )
    }
}

# Advance after an answer/skip: death loses at once; ending round 6 with
# lives left wins iff at least 4/6 were correct.
chal_advance : Model, ChalState, Str -> Model
chal_advance = |model, c, prefix| {
    if c.lives == 0 {
        final = {
            active: Bool.True,
            over: Bool.True,
            won: Bool.False,
            round: c.round,
            score: c.score,
            banked: c.banked,
            lives: 0,
            streak: c.streak,
            correct: c.correct,
            level: c.level,
            hint_used: c.hint_used,
            grade: "-",
            seed: c.seed,
        }
        chal_with(model, final, "${prefix} lives=0 GAME OVER ${chal_banner(final)} - 'next' retries this level (score forfeited) or 'quit' to exit")
    } else if c.round >= 6 {
        won = c.correct >= 4
        final = {
            active: Bool.True,
            over: Bool.True,
            won: won,
            round: c.round,
            score: c.score,
            banked: c.banked,
            lives: c.lives,
            streak: c.streak,
            correct: c.correct,
            level: c.level,
            hint_used: c.hint_used,
            grade: chal_grade_for(c.score, c.correct),
            seed: c.seed,
        }
        chal_with(model, final, "${prefix} GAME OVER ${chal_banner(final)} - 'next' ${chal_over_next(won)}, 'quit' exits")
    } else {
        next_c = {
            active: Bool.True,
            over: Bool.False,
            won: Bool.False,
            round: c.round + 1,
            score: c.score,
            banked: c.banked,
            lives: c.lives,
            streak: c.streak,
            correct: c.correct,
            level: c.level,
            hint_used: Bool.False,
            grade: c.grade,
            seed: c.seed,
        }
        danger = if c.lives == 1 { " DANGER: last life!" } else { "" }
        chal_with(model, next_c, "${prefix} score=${U64.to_str(c.score)} lives=${U64.to_str(c.lives)} streak=${U64.to_str(c.streak)} round=${U64.to_str(next_c.round)}/6${danger}")
    }
}

status_category_for : U64 -> Str
status_category_for = |code| {
    if code == 11 {
        "sensitive_input"
    } else if code >= 10 and code <= 19 {
        "input"
    } else if code >= 20 and code <= 29 {
        "success"
    } else if code >= 30 and code <= 39 {
        "redirect"
    } else if code >= 40 and code <= 49 {
        "temporary_failure"
    } else if code >= 50 and code <= 59 {
        "permanent_failure"
    } else if code >= 60 and code <= 69 {
        "client_cert_required"
    } else {
        "unknown"
    }
}

default_meta_for_status : U64 -> Str
default_meta_for_status = |code| match code {
    10 => "Input required"
    11 => "Sensitive input required"
    20 => "text/gemini"
    30 => default_capsule_url
    31 => default_capsule_url
    40 => "Temporary failure"
    51 => "Not found"
    60 => "Client certificate required"
    _ => status_category_for(code)
}

# --- Full Gemtext Parser ---

GemParseAcc : {
    blocks : List(GemBlock),
    links : List(GemLink),
    in_pre : Bool,
    pre_alt : Str,
    pre_lines : List(Str),
}

parse_gemtext : Str -> { blocks : List(GemBlock), links : List(GemLink) }
parse_gemtext = |raw| {
    lines = Line.split_newlines_bytes(Str.to_utf8(raw))
    init_acc : GemParseAcc
    init_acc = { blocks: [], links: [], in_pre: Bool.False, pre_alt: "", pre_lines: [] }
    res = parse_gem_lines(lines, 0, List.len(lines), init_acc)
    final_blocks = if res.in_pre {
        List.append(res.blocks, {
            kind: "preformatted",
            level: 0,
            text: Str.join_with(res.pre_lines, "\n"),
            url: "",
            alt: res.pre_alt,
        })
    } else {
        res.blocks
    }
    { blocks: final_blocks, links: res.links }
}

parse_gem_lines : List(List(U8)), U64, U64, GemParseAcc -> GemParseAcc
parse_gem_lines = |lines, idx, len, acc| {
    if idx >= len {
        acc
    } else {
        lb = List.get(lines, idx) ?? []
        if bytes_starts_with(lb, [96, 96, 96]) {
            # Toggle preformatted block ```
            if acc.in_pre {
                blk : GemBlock
                blk = {
                    kind: "preformatted",
                    level: 0,
                    text: Str.join_with(acc.pre_lines, "\n"),
                    url: "",
                    alt: acc.pre_alt,
                }
                parse_gem_lines(lines, idx + 1, len, {
                    blocks: List.append(acc.blocks, blk),
                    links: acc.links,
                    in_pre: Bool.False,
                    pre_alt: "",
                    pre_lines: [],
                })
            } else {
                alt_b = List.sublist(lb, { start: 3, len: List.len(lb) - 3 })
                alt_s = trim_str(Line.sanitize(RocText.text_of(alt_b)))
                parse_gem_lines(lines, idx + 1, len, {
                    blocks: acc.blocks,
                    links: acc.links,
                    in_pre: Bool.True,
                    pre_alt: alt_s,
                    pre_lines: [],
                })
            }
        } else if acc.in_pre {
            clean_pre = Line.sanitize(RocText.text_of(lb))
            parse_gem_lines(lines, idx + 1, len, {
                blocks: acc.blocks,
                links: acc.links,
                in_pre: Bool.True,
                pre_alt: acc.pre_alt,
                pre_lines: List.append(acc.pre_lines, clean_pre),
            })
        } else if bytes_starts_with(lb, [35, 35, 35]) {
            txt = trim_str(Line.sanitize(RocText.text_of(List.sublist(lb, { start: 3, len: List.len(lb) - 3 }))))
            parse_gem_lines(lines, idx + 1, len, append_block(acc, { kind: "heading", level: 3, text: txt, url: "", alt: "" }))
        } else if bytes_starts_with(lb, [35, 35]) {
            txt = trim_str(Line.sanitize(RocText.text_of(List.sublist(lb, { start: 2, len: List.len(lb) - 2 }))))
            parse_gem_lines(lines, idx + 1, len, append_block(acc, { kind: "heading", level: 2, text: txt, url: "", alt: "" }))
        } else if bytes_starts_with(lb, [35]) {
            txt = trim_str(Line.sanitize(RocText.text_of(List.sublist(lb, { start: 1, len: List.len(lb) - 1 }))))
            parse_gem_lines(lines, idx + 1, len, append_block(acc, { kind: "heading", level: 1, text: txt, url: "", alt: "" }))
        } else if bytes_starts_with(lb, [61, 62]) {
            # Link line: => url [label]
            rest_b = trim_ascii_bytes(List.sublist(lb, { start: 2, len: List.len(lb) - 2 }))
            rlen = List.len(rest_b)
            if rlen == 0 {
                parse_gem_lines(lines, idx + 1, len, acc)
            } else {
                sp = find_space_or_tab(rest_b, 0, rlen)
                url_s = Line.sanitize(RocText.text_of(List.sublist(rest_b, { start: 0, len: sp })))
                lbl_start = skip_space_or_tab(rest_b, sp, rlen)
                lbl_raw = if lbl_start < rlen {
                    trim_str(Line.sanitize(RocText.text_of(List.sublist(rest_b, { start: lbl_start, len: rlen - lbl_start }))))
                } else {
                    ""
                }
                lbl_s = if lbl_raw == "" { url_s } else { lbl_raw }
                next_idx = List.len(acc.links) + 1
                lnk : GemLink
                lnk = { index: next_idx, url: url_s, label: lbl_s }
                blk : GemBlock
                blk = { kind: "link", level: next_idx, text: lbl_s, url: url_s, alt: "" }
                parse_gem_lines(lines, idx + 1, len, {
                    blocks: List.append(acc.blocks, blk),
                    links: List.append(acc.links, lnk),
                    in_pre: acc.in_pre,
                    pre_alt: acc.pre_alt,
                    pre_lines: acc.pre_lines,
                })
            }
        } else if bytes_starts_with(lb, [42, 32]) {
            txt = trim_str(Line.sanitize(RocText.text_of(List.sublist(lb, { start: 2, len: List.len(lb) - 2 }))))
            parse_gem_lines(lines, idx + 1, len, append_block(acc, { kind: "list_item", level: 0, text: txt, url: "", alt: "" }))
        } else if bytes_starts_with(lb, [62]) {
            txt = trim_str(Line.sanitize(RocText.text_of(List.sublist(lb, { start: 1, len: List.len(lb) - 1 }))))
            parse_gem_lines(lines, idx + 1, len, append_block(acc, { kind: "quote", level: 0, text: txt, url: "", alt: "" }))
        } else {
            txt = Line.sanitize(RocText.text_of(lb))
            if trim_str(txt) == "" {
                parse_gem_lines(lines, idx + 1, len, acc)
            } else {
                parse_gem_lines(lines, idx + 1, len, append_block(acc, { kind: "text", level: 0, text: txt, url: "", alt: "" }))
            }
        }
    }
}

append_block : GemParseAcc, GemBlock -> GemParseAcc
append_block = |acc, blk| {
    blocks: List.append(acc.blocks, blk),
    links: acc.links,
    in_pre: acc.in_pre,
    pre_alt: acc.pre_alt,
    pre_lines: acc.pre_lines,
}

# --- URL Parsing Helpers ---

normalize_gemini_url : Str -> Str
normalize_gemini_url = |raw| {
    clean = trim_str(Line.sanitize(raw))
    if Str.starts_with(clean, "gemini://") {
        clean
    } else if Str.starts_with(clean, "/") {
        "gemini://capsule.local:1965${clean}"
    } else {
        "gemini://${clean}"
    }
}

extract_host_port : Str -> Str
extract_host_port = |url| {
    bytes = Str.to_utf8(url)
    len = List.len(bytes)
    start = if bytes_starts_with(bytes, [103, 101, 109, 105, 110, 105, 58, 47, 47]) { 9 } else { 0 }
    slash = find_byte_from(bytes, 47, start, len)
    auth = List.sublist(bytes, { start: start, len: slash - start })
    if List.is_empty(auth) {
        "capsule.local:1965"
    } else {
        colon = find_byte_from(auth, 58, 0, List.len(auth))
        if colon < List.len(auth) {
            RocText.text_of(auth)
        } else {
            "${RocText.text_of(auth)}:1965"
        }
    }
}

extract_url_path : Str -> Str
extract_url_path = |url| {
    bytes = Str.to_utf8(url)
    len = List.len(bytes)
    start = if bytes_starts_with(bytes, [103, 101, 109, 105, 110, 105, 58, 47, 47]) { 9 } else { 0 }
    slash = find_byte_from(bytes, 47, start, len)
    if slash >= len {
        "/"
    } else {
        RocText.text_of(List.sublist(bytes, { start: slash, len: len - slash }))
    }
}

# --- Views (Semantic JSON v1 & Escape-Free Stdio) ---

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| {
    block_nodes = if model.halted {
        [Ui.alert("error", "HALTED: ${model.last_error} (${model.last_msg})")]
    } else if model.has_empty_body {
        [Ui.alert("info", "Status ${U64.to_str(model.status_code)} (${model.status_category}): ${model.status_meta}")]
    } else {
        List.map(model.blocks, |blk| match blk.kind {
            "heading" => Ui.heading(blk.level.to_u8_wrap(), blk.text)
            "link" => Ui.link_action(blk.url, "[${U64.to_str(blk.level)}] ${blk.text}", "follow ${U64.to_str(blk.level)}")
            "list_item" => Ui.item_text("* ${blk.text}")
            "quote" => Ui.note("> ${blk.text}")
            "preformatted" => Ui.panel("Preformatted (${blk.alt})", [Ui.text(blk.text)])
            _ => Ui.text(blk.text)
        })
    }

    input_nodes = if model.display_echo != "" {
        [Ui.text("input_echo=${model.display_echo} masked=${bool_to_str(model.input_masked)}")]
    } else {
        []
    }

    # Challenge HUD/question/button row while active; idle advertises it.
    # Button labels are verbatim commands, identical in the text box,
    # the Quake-style terminal (leading "/" and any case also work),
    # the semantic action row below, and the stdio button row.
    chal_nodes = List.map(chal_lines(model), |ln| Ui.text(ln))

    actions = if model.chal.active and !model.chal.over {
        [
            Ui.action("answer_1", "answer 1", "answer 1"),
            Ui.action("answer_2", "answer 2", "answer 2"),
            Ui.action("answer_3", "answer 3", "answer 3"),
            Ui.action("answer_4", "answer 4", "answer 4"),
            Ui.action("hint", "hint", "hint"),
            Ui.action("next", "next", "next"),
            Ui.action("help", "help", "help"),
            Ui.action("challenge_off", "challenge off", "challenge off"),
        ]
    } else if model.chal.active {
        [
            Ui.action("next", "next", "next"),
            Ui.action("challenge", "challenge", "challenge"),
            Ui.action("help", "help", "help"),
            Ui.action("challenge_off", "challenge off", "challenge off"),
        ]
    } else {
        follow_action = List.map(model.links, |lnk| Ui.action("follow_${U64.to_str(lnk.index)}", "follow ${U64.to_str(lnk.index)}", "follow ${U64.to_str(lnk.index)}"))
        List.concat(
            [
                Ui.action("challenge", "challenge", "challenge"),
                Ui.action("help", "help", "help"),
                Ui.action("open_home", "open ${default_capsule_url}", "open ${default_capsule_url}"),
                Ui.action("back", "back", "back"),
            ],
            follow_action,
        )
    }

    doc = Ui.doc(
        "Gemini Viewer (${model.current_url})",
        Ui.document([
            Ui.page("Gemini Viewer", List.concat(
                [
                    Ui.heading(1, "Gemini Protocol Viewer"),
                    Ui.status_bar_text(
                        "Gemini",
                        "status=${U64.to_str(model.status_code)} (${model.status_category}) tofu=${model.tofu_status} halted=${bool_to_str(model.halted)} hops=${U64.to_str(model.redirect_hops)}",
                    ),
                    Ui.section("Capsule (${model.current_url})", block_nodes),
                ],
                List.concat(chal_nodes, List.concat(input_nodes, [Ui.note(model.last_msg)])),
            )),
        ]),
        actions,
    )
    Ui.render_json(doc)
}

stdio_view : Model -> Str
stdio_view = |model| {
    header = [
        "GEMINI url=${model.current_url} status=${U64.to_str(model.status_code)} category=${model.status_category} tofu=${model.tofu_status} halted=${bool_to_str(model.halted)} hops=${U64.to_str(model.redirect_hops)}",
        model.last_msg,
    ]
    body = if model.halted {
        ["HALTED error=${model.last_error}"]
    } else if model.has_empty_body {
        echo_line = if model.display_echo != "" {
            ["INPUT_ECHO masked=${bool_to_str(model.input_masked)} value=${model.display_echo}"]
        } else {
            []
        }
        List.concat(["EMPTY_BODY status=${U64.to_str(model.status_code)} meta=${model.status_meta}"], echo_line)
    } else {
        List.fold(model.blocks, [], |acc, blk| match blk.kind {
            "heading" => {
                hashes = Str.join_with(List.repeat("#", blk.level), "")
                List.append(acc, "${hashes} ${blk.text}")
            }
            "link" => List.append(acc, "[${U64.to_str(blk.level)}] => ${blk.url} (${blk.text})")
            "list_item" => List.append(acc, "* ${blk.text}")
            "quote" => List.append(acc, "> ${blk.text}")
            "preformatted" => {
                pre_lns = List.map(Line.split_newlines_bytes(Str.to_utf8(blk.text)), RocText.text_of)
                List.concat(List.append(acc, "```${blk.alt}"), List.append(pre_lns, "```"))
            }
            _ => List.append(acc, blk.text)
        })
    }
    Line.format_lines(List.concat(List.concat(header, body), chal_lines(model)))
}

# Challenge state as JSON; emitted while a challenge is active (including
# the game-over screen) or while banked score is held, so a win banked by
# quitting is not dropped by snapshot/records. Idle with nothing banked
# (and legacy snapshots) stay byte-identical to the pre-challenge format;
# the seed key is likewise omitted at seed 0.
chal_json : ChalState -> RocJson
chal_json = |c| {
    seed_field = if c.seed == 0 {
        []
    } else {
        [{ key: "seed", value: RocJson.Number(U64.to_str(c.seed)) }]
    }
    RocJson.Object(List.concat([
        { key: "active", value: RocJson.Bool(c.active) },
        { key: "over", value: RocJson.Bool(c.over) },
        { key: "won", value: RocJson.Bool(c.won) },
        { key: "round", value: RocJson.Number(U64.to_str(c.round)) },
        { key: "score", value: RocJson.Number(U64.to_str(c.score)) },
        { key: "banked", value: RocJson.Number(U64.to_str(c.banked)) },
        { key: "lives", value: RocJson.Number(U64.to_str(c.lives)) },
        { key: "streak", value: RocJson.Number(U64.to_str(c.streak)) },
        { key: "correct", value: RocJson.Number(U64.to_str(c.correct)) },
        { key: "level", value: RocJson.Number(U64.to_str(c.level)) },
        { key: "hint_used", value: RocJson.Bool(c.hint_used) },
        { key: "grade", value: RocJson.String(c.grade) },
    ], seed_field))
}

records : Model -> Str
records = |model| {
    blocks_json = List.map(model.blocks, |blk| {
        RocJson.Object([
            { key: "kind", value: RocJson.String(blk.kind) },
            { key: "level", value: RocJson.Number(U64.to_str(blk.level)) },
            { key: "text", value: RocJson.String(blk.text) },
            { key: "url", value: RocJson.String(blk.url) },
            { key: "alt", value: RocJson.String(blk.alt) },
        ])
    })
    pins_json = List.map(model.tofu_pins, |p| {
        RocJson.Object([
            { key: "host_port", value: RocJson.String(p.host_port) },
            { key: "fingerprint", value: RocJson.String(p.fingerprint) },
        ])
    })
    chal_field = if model.chal.active or model.chal.banked != 0 or model.chal.level != 1 or (model.chal.seed != 0 and model.chal.seed != model.seed) {
        [{ key: "challenge", value: chal_json(model.chal) }]
    } else {
        []
    }
    RocJson.encode_or(
        RocJson.Object(List.concat([
            { key: "app_id", value: RocJson.String("gemini-viewer") },
            { key: "url", value: RocJson.String(model.current_url) },
            { key: "status", value: RocJson.Number(U64.to_str(model.status_code)) },
            { key: "category", value: RocJson.String(model.status_category) },
            { key: "meta", value: RocJson.String(model.status_meta) },
            { key: "has_empty_body", value: RocJson.Bool(model.has_empty_body) },
            { key: "tofu_status", value: RocJson.String(model.tofu_status) },
            { key: "tofu_pins", value: RocJson.Array(pins_json) },
            { key: "halted", value: RocJson.Bool(model.halted) },
            { key: "last_error", value: RocJson.String(model.last_error) },
            { key: "redirect_hops", value: RocJson.Number(U64.to_str(model.redirect_hops)) },
            { key: "masked", value: RocJson.Bool(model.input_masked) },
            { key: "display_echo", value: RocJson.String(model.display_echo) },
            { key: "blocks", value: RocJson.Array(blocks_json) },
            { key: "link_count", value: RocJson.Number(U64.to_str(List.len(model.links))) },
            { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
            { key: "last_msg", value: RocJson.String(model.last_msg) },
        ], chal_field)),
    "{}")
}

snapshot : Model -> Str
snapshot = |model| {
    pins_json = List.map(model.tofu_pins, |p| {
        RocJson.Object([
            { key: "host_port", value: RocJson.String(p.host_port) },
            { key: "fingerprint", value: RocJson.String(p.fingerprint) },
        ])
    })
    hist_json = List.map(model.history, |h| RocJson.String(h))
    seed_field = if model.seed == 0 {
        []
    } else {
        [{ key: "seed", value: RocJson.Number(U64.to_str(model.seed)) }]
    }
    chal_field = if model.chal.active or model.chal.banked != 0 or model.chal.level != 1 or (model.chal.seed != 0 and model.chal.seed != model.seed) {
        [{ key: "challenge", value: chal_json(model.chal) }]
    } else {
        []
    }
    RocJson.encode_or(
        RocJson.Object(List.concat([
            { key: "v", value: RocJson.Number("1") },
            { key: "app", value: RocJson.String("gemini-viewer") },
            { key: "current_url", value: RocJson.String(model.current_url) },
            { key: "status_code", value: RocJson.Number(U64.to_str(model.status_code)) },
            { key: "status_category", value: RocJson.String(model.status_category) },
            { key: "status_meta", value: RocJson.String(model.status_meta) },
            { key: "raw_body", value: RocJson.String(model.raw_body) },
            { key: "has_empty_body", value: RocJson.Bool(model.has_empty_body) },
            { key: "tofu_pins", value: RocJson.Array(pins_json) },
            { key: "tofu_status", value: RocJson.String(model.tofu_status) },
            { key: "halted", value: RocJson.Bool(model.halted) },
            { key: "last_error", value: RocJson.String(model.last_error) },
            { key: "redirect_hops", value: RocJson.Number(U64.to_str(model.redirect_hops)) },
            { key: "input_masked", value: RocJson.Bool(model.input_masked) },
            { key: "display_echo", value: RocJson.String(model.display_echo) },
            { key: "history", value: RocJson.Array(hist_json) },
            { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
            { key: "last_msg", value: RocJson.String(model.last_msg) },
        ], List.concat(seed_field, chal_field))),
    "{}")
}

restore : Str -> Model
restore = |raw| {
    match RocJson.decode(raw) {
        Err(_) => init(0)
        Ok(obj) => {
            app_tag = RocJson.get_string_or(obj, "app", "")
            url = RocJson.get_string_or(obj, "current_url", "")
            if app_tag != "gemini-viewer" or url == "" {
                init(0)
            } else {
                has_empty = RocJson.get_bool_or(obj, "has_empty_body", Bool.False)
                raw_body = RocJson.get_string_or(obj, "raw_body", "")
                parsed = if has_empty { { blocks: [], links: [] } } else { parse_gemtext(raw_body) }
                {
                    current_url: url,
                    status_code: RocJson.get_digits_u64_or(obj, "status_code", 19, 20),
                    status_category: RocJson.get_string_or(obj, "status_category", "success"),
                    status_meta: RocJson.get_string_or(obj, "status_meta", "text/gemini"),
                    raw_body: raw_body,
                    has_empty_body: has_empty,
                    blocks: parsed.blocks,
                    links: parsed.links,
                    tofu_pins: decode_tofu_pins(obj),
                    tofu_status: RocJson.get_string_or(obj, "tofu_status", "first_use"),
                    halted: RocJson.get_bool_or(obj, "halted", Bool.False),
                    last_error: RocJson.get_string_or(obj, "last_error", ""),
                    redirect_hops: RocJson.get_digits_u64_or(obj, "redirect_hops", 19, 0),
                    input_masked: RocJson.get_bool_or(obj, "input_masked", Bool.False),
                    display_echo: RocJson.get_string_or(obj, "display_echo", ""),
                    history: RocJson.get_strings(obj, "history"),
                    steps: RocJson.get_digits_u64_or(obj, "steps", 19, 0),
                    chal: decode_chal(obj),
                    seed: RocJson.get_digits_u64_or(obj, "seed", 19, 0) % 1000003,
                    last_msg: RocJson.get_string_or(obj, "last_msg", "READY"),
                }
            }
        }
    }
}

decode_tofu_pins : RocJson -> List(TofuPin)
decode_tofu_pins = |obj| match RocJson.get(obj, "tofu_pins") {
    Ok(arr) => match RocJson.as_array(arr) {
        Ok(items) => List.fold(items, [], |acc, it| {
            hp = RocJson.get_string_or(it, "host_port", "")
            fp = RocJson.get_string_or(it, "fingerprint", "")
            if hp == "" or fp == "" { acc } else { List.append(acc, { host_port: hp, fingerprint: fp }) }
        })
        Err(_) => []
    }
    Err(_) => []
}

# Legacy snapshots have no "challenge" key and restore exactly as before.
# A present-but-inactive challenge object carries banked score (and seed)
# across snapshot/restore instead of dropping it (preserved level too).
# All fields are clamped/derived to reachable states so a tampered
# snapshot cannot mint lives, levels, streaks, score, a win, or a grade.
decode_chal : RocJson -> ChalState
decode_chal = |obj| match RocJson.get(obj, "challenge") {
    Ok(cobj) => {
        banked_raw = RocJson.get_digits_u64_or(cobj, "banked", 19, 0)
        banked = if banked_raw > 999999 { 999999 } else { banked_raw }
        seed = RocJson.get_digits_u64_or(cobj, "seed", 19, 0) % 1000003
        if RocJson.get_bool_or(cobj, "active", Bool.False) {
            raw_round = RocJson.get_digits_u64_or(cobj, "round", 19, 1)
            round = if raw_round < 1 { 1 } else if raw_round > 6 { 6 } else { raw_round }
            level = chal_clamp_level(RocJson.get_digits_u64_or(cobj, "level", 19, 1))
            raw_over = RocJson.get_bool_or(cobj, "over", Bool.False)
            # Consistency clamps: a forged snapshot can only restore a
            # reachable state. Correct cannot exceed rounds answered,
            # streak cannot exceed correct, score cannot exceed the
            # streak maximum for that many correct, lives cannot exceed
            # the level maximum minus the wrong answers implied, and
            # won/grade are derived, never trusted from the snapshot.
            raw_won = RocJson.get_bool_or(cobj, "won", Bool.False)
            completed = (raw_over or raw_won) and round >= 6
            answered = if raw_over or completed { round } else { round - 1 }
            raw_correct = RocJson.get_digits_u64_or(cobj, "correct", 19, 0)
            correct = if raw_correct > answered { answered } else { raw_correct }
            raw_streak = RocJson.get_digits_u64_or(cobj, "streak", 19, 0)
            streak = if raw_streak > correct { correct } else { raw_streak }
            raw_score = RocJson.get_digits_u64_or(cobj, "score", 19, 0)
            max_score = chal_max_score(correct)
            score = if raw_score > max_score { max_score } else { raw_score }
            wrongs = answered - correct
            max_lives = chal_lives_for_level(level)
            lives_cap = if wrongs >= max_lives { 0 } else { max_lives - wrongs }
            raw_lives = RocJson.get_digits_u64_or(cobj, "lives", 19, 3)
            lives = if raw_lives > lives_cap { lives_cap } else { raw_lives }
            over = lives == 0 or completed
            won = over and lives > 0 and round >= 6 and correct >= 4
            {
                active: Bool.True,
                over: over,
                won: won,
                round: round,
                score: score,
                banked: banked,
                lives: lives,
                streak: streak,
                correct: correct,
                level: level,
                hint_used: RocJson.get_bool_or(cobj, "hint_used", Bool.False),
                grade: if won { chal_grade_for(score, correct) } else { "-" },
                seed: seed,
            }
        } else {
            level = chal_clamp_level(RocJson.get_digits_u64_or(cobj, "level", 19, 1))
            if banked != 0 or seed != 0 or level != 1 {
                {
                    active: Bool.False,
                    over: Bool.False,
                    won: Bool.False,
                    round: 1,
                    score: 0,
                    banked: banked,
                    lives: chal_lives_for_level(level),
                    streak: 0,
                    correct: 0,
                    level: level,
                    hint_used: Bool.False,
                    grade: "-",
                    seed: seed,
                }
            } else {
                chal_idle
            }
        }
    }
    Err(_) => chal_idle
}

# --- Wasm32-Safe Byte & JSON Helpers ---

split_command_and_rest : Str -> { cmd : Str, rest : Str }
split_command_and_rest = |raw| {
    bytes = Str.to_utf8(raw)
    len = List.len(bytes)
    start = skip_leading_ws(bytes, 0, len)
    if start >= len {
        { cmd: "", rest: "" }
    } else {
        sp = find_cmd_end(bytes, start, len)
        cmd_raw = List.sublist(bytes, { start: start, len: sp - start })
        cmd_clean = if List.len(cmd_raw) > 0 and RocText.byte_at(cmd_raw, 0) == 47 {
            List.sublist(cmd_raw, { start: 1, len: List.len(cmd_raw) - 1 })
        } else {
            cmd_raw
        }
        rest_start = if sp < len and (RocText.byte_at(bytes, sp) == 32 or RocText.byte_at(bytes, sp) == 9) { sp + 1 } else { sp }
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

skip_leading_ws : List(U8), U64, U64 -> U64
skip_leading_ws = |bytes, idx, len| {
    if idx >= len {
        len
    } else {
        b = RocText.byte_at(bytes, idx)
        if b == 32 or b == 9 or b == 10 or b == 13 { skip_leading_ws(bytes, idx + 1, len) } else { idx }
    }
}

find_cmd_end : List(U8), U64, U64 -> U64
find_cmd_end = |bytes, idx, len| {
    if idx >= len {
        len
    } else {
        b = RocText.byte_at(bytes, idx)
        if b == 32 or b == 9 or b == 10 or b == 13 { idx } else { find_cmd_end(bytes, idx + 1, len) }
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

split_spaces : List(U8) -> List(List(U8))
split_spaces = |bytes| split_spaces_loop(bytes, 0, List.len(bytes), [])

split_spaces_loop : List(U8), U64, U64, List(List(U8)) -> List(List(U8))
split_spaces_loop = |bytes, idx, len, acc| {
    s = skip_space_or_tab(bytes, idx, len)
    if s >= len {
        acc
    } else {
        e = find_space_or_tab(bytes, s, len)
        tok = List.sublist(bytes, { start: s, len: e - s })
        split_spaces_loop(bytes, e, len, List.append(acc, tok))
    }
}

unescape_newlines : Str -> Str
unescape_newlines = |raw| {
    bytes = Str.to_utf8(raw)
    RocText.text_of(unescape_nl_loop(bytes, 0, List.len(bytes), []))
}

unescape_nl_loop : List(U8), U64, U64, List(U8) -> List(U8)
unescape_nl_loop = |bytes, idx, len, acc| {
    if idx >= len {
        acc
    } else {
        b = RocText.byte_at(bytes, idx)
        if b == 92 and idx + 1 < len and RocText.byte_at(bytes, idx + 1) == 110 {
            unescape_nl_loop(bytes, idx + 2, len, List.append(acc, 10))
        } else {
            unescape_nl_loop(bytes, idx + 1, len, List.append(acc, b))
        }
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

trim_str : Str -> Str
trim_str = |s| RocText.text_of(trim_ascii_bytes(Str.to_utf8(s)))

trim_ascii_bytes : List(U8) -> List(U8)
trim_ascii_bytes = |bytes| {
    len = List.len(bytes)
    start = skip_leading_ws(bytes, 0, len)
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

utf8_char_count : List(U8) -> U64
utf8_char_count = |bytes| List.count_if(bytes, |b| b < 128 or b >= 192)

bool_to_str : Bool -> Str
bool_to_str = |b| if b { "true" } else { "false" }

# --- Inline expect tests ---

# 1. Full Gemtext parsing: #/##/### headings, => links, * list items, > quotes, ``` pre blocks, text paragraphs
expect {
    m0 = init(0)
    h1 = List.any(m0.blocks, |b| b.kind == "heading" and b.level == 1)
    h2 = List.any(m0.blocks, |b| b.kind == "heading" and b.level == 2)
    h3 = List.any(m0.blocks, |b| b.kind == "heading" and b.level == 3)
    lnk = List.any(m0.blocks, |b| b.kind == "link")
    li = List.any(m0.blocks, |b| b.kind == "list_item")
    qt = List.any(m0.blocks, |b| b.kind == "quote")
    pre = List.any(m0.blocks, |b| b.kind == "preformatted" and b.alt == "roc")
    txt = List.any(m0.blocks, |b| b.kind == "text")
    h1 and h2 and h3 and lnk and li and qt and pre and txt
    and List.len(m0.links) >= 5
    and Str.contains(view(m0), "\"kind\":\"semantic\"")
    and !Line.has_escape(stdio_view(m0))
    and wants(m0) == "{}"
}

# 2. TLS TOFU SHA-256 pinning: first_use -> matched -> loud tofu_mismatch halt without overwriting pin
expect {
    m0 = init(0)
    m1 = update(m0, 1, "verify_tofu peer.example:1965 sha256:aaa111")
    m2 = update(m1, 1, "verify_tofu peer.example:1965 sha256:aaa111")
    m3 = update(m2, 1, "verify_tofu peer.example:1965 sha256:rotated999")
    m1.tofu_status == "first_use"
    and !m1.halted
    and m2.tofu_status == "matched"
    and !m2.halted
    and m3.tofu_status == "tofu_mismatch"
    and m3.halted
    and m3.last_error == "tofu_mismatch"
    and find_tofu_pin(m3.tofu_pins, "peer.example:1965") == "sha256:aaa111"
}

# 3. Complete Gemini status handling: 10, 11 (masked, ZERO cleartext!), 20, 30, 40, 51, 60
expect {
    m0 = init(0)
    s10 = update(m0, 1, "status 10 Enter query")
    s10_in = update(s10, 1, "input hello-query")
    s11 = update(m0, 1, "status 11 Enter passphrase")
    s11_in = update(s11, 1, "input ultra-secret-passphrase")
    s40 = update(m0, 1, "status 40 Temp fail")
    s51 = update(m0, 1, "status 51 Not found")
    s60 = update(m0, 1, "status 60 Cert required")

    s10.status_code == 10
    and s10.has_empty_body
    and s10_in.display_echo == "hello-query"
    and !s10_in.input_masked
    and s11.status_code == 11
    and s11.status_category == "sensitive_input"
    and s11.has_empty_body
    and s11_in.input_masked
    and !Str.contains(s11_in.display_echo, "ultra-secret-passphrase")
    and !Str.contains(stdio_view(s11_in), "ultra-secret-passphrase")
    and !Str.contains(view(s11_in), "ultra-secret-passphrase")
    and !Str.contains(records(s11_in), "ultra-secret-passphrase")
    and !Str.contains(snapshot(s11_in), "ultra-secret-passphrase")
    and Str.starts_with(s11_in.display_echo, "***")
    and s40.status_code == 40 and s40.has_empty_body
    and s51.status_code == 51 and s51.has_empty_body
    and s60.status_code == 60 and s60.has_empty_body
}

# 4. Redirect loop cap: 5 hops allowed, 6th hop aborts with `too_many_redirects` (and /loop aborts)
expect {
    m0 = init(0)
    r1 = update(m0, 1, "redirect gemini://capsule.local:1965/r1")
    r2 = update(r1, 1, "redirect gemini://capsule.local:1965/r2")
    r3 = update(r2, 1, "redirect gemini://capsule.local:1965/r3")
    r4 = update(r3, 1, "redirect gemini://capsule.local:1965/r4")
    r5 = update(r4, 1, "redirect gemini://capsule.local:1965/r5")
    r6 = update(r5, 1, "redirect gemini://capsule.local:1965/r6")
    loop_res = update(m0, 1, "open gemini://capsule.local:1965/loop")
    r5.redirect_hops == 5
    and !r5.halted
    and r6.halted
    and r6.last_error == "too_many_redirects"
    and loop_res.halted
    and loop_res.last_error == "too_many_redirects"
}

# 5. Direct Gemtext parse + follow + back + zero ESC
expect {
    raw_g = "# Title\n## Sub\n### Leaf\n=> gemini://capsule.local:1965/about About\n* item1\n> quote1\n```txt\nline1\n```\nParagraph"
    m1 = update(init(0), 1, "parse ${raw_g}")
    m2 = update(m1, 1, "follow 1")
    m3 = update(m2, 1, "back")
    List.len(m1.blocks) == 8
    and m2.current_url == "gemini://capsule.local:1965/about"
    and m3.current_url == default_capsule_url
    and !Line.has_escape(stdio_view(m1))
}

# 6. Snapshot / restore round-trip and total malformed restore
expect {
    m1 = update(update(init(0), 1, "pin peer.example:1965 sha256:pin123"), 1, "follow 1")
    rt = restore(snapshot(m1))
    bad = restore("<<<not-json>>>")
    snapshot(rt) == snapshot(m1)
    and records(rt) == records(m1)
    and view(rt) == view(m1)
    and bad.current_url == default_capsule_url
}

# 7. Challenge WIN path: bare digits + `answer <n>`, streak scoring, grade S
expect {
    c0 = update(init(0), 1, "challenge")
    c1 = update(c0, 1, "2")
    c2 = update(c1, 1, "answer 3")
    c3 = update(c2, 1, "1")
    c4 = update(c3, 1, "answer 4")
    c5 = update(c4, 1, "2")
    c6 = update(c5, 1, "answer 2")
    c0.chal.active
    and c0.chal.round == 1 and c0.chal.lives == 3
    and Str.contains(view(c0), "[answer 1] [answer 2] [answer 3] [answer 4] [hint] [next] [help] [challenge off]")
    and Str.contains(view(c0), "CHALLENGE goal=answer at least 4/6 correct")
    and Str.contains(stdio_view(c0), "Q1:")
    and c1.chal.score == 100 and c1.chal.streak == 1 and c1.chal.round == 2
    and c6.chal.over and c6.chal.won
    and c6.chal.correct == 6 and c6.chal.lives == 3
    and c6.chal.score == 975 and c6.chal.grade == "S"
    and Str.contains(c6.last_msg, "CHALLENGE WIN grade=S")
    and Str.contains(view(c6), "[next] [challenge] [help] [challenge off]")
    and Str.contains(records(c6), "\"challenge\"")
}

# 8. Challenge LOSE path: 3 wrong answers spend 3 lives, DANGER on last life
expect {
    c0 = update(init(0), 1, "challenge")
    c1 = update(c0, 1, "answer 1")
    c2 = update(c1, 1, "1")
    c3 = update(c2, 1, "answer 2")
    c1.chal.lives == 2 and c1.chal.streak == 0 and c1.chal.round == 2
    and c2.chal.lives == 1 and !c2.chal.over
    and Str.contains(view(c2), "DANGER: last life")
    and Str.contains(stdio_view(c2), "DANGER: last life")
    and c3.chal.over and !c3.chal.won
    and c3.chal.lives == 0 and c3.chal.correct == 0
    and Str.contains(c3.last_msg, "CHALLENGE LOSE")
    and Str.contains(view(c3), "CHALLENGE LOSE")
}

# 9. Hint costs 25 pts once per round; at score 0 it is DENIED (no free
# hints, hint not consumed), re-reading a paid hint does not re-charge
expect {
    c0 = update(init(0), 1, "challenge")
    h0 = update(c0, 1, "hint")
    c1 = update(c0, 1, "2")
    h1 = update(c1, 1, "hint")
    h2 = update(h1, 1, "hint")
    c2 = update(h2, 1, "3")
    h0.chal.score == 0 and !h0.chal.hint_used and h0.chal.round == 1
    and Str.contains(h0.last_msg, "ERR hint costs 25 pts")
    and Str.contains(h0.last_msg, "no free hints")
    and c1.chal.score == 100
    and h1.chal.score == 75 and h1.chal.round == 2
    and h2.chal.score == 75
    and c2.chal.score == 200 and !c2.chal.hint_used
}

# 10. `next` after a WIN banks score into a harder, rotated run (level 2
# round 1 is base Q2 with options rotated, so `2` is correct); mid-game
# `next` skips at the cost of 1 life
expect {
    w = update(update(update(update(update(update(update(init(0), 1, "challenge"), 1, "2"), 1, "3"), 1, "1"), 1, "4"), 1, "2"), 1, "2")
    n1 = update(w, 1, "next")
    n2 = update(n1, 1, "2")
    s0 = update(init(0), 1, "challenge")
    s1 = update(s0, 1, "next")
    w.chal.over and w.chal.won and w.chal.score == 975
    and n1.chal.active and !n1.chal.over
    and n1.chal.level == 2 and n1.chal.banked == 975 and n1.chal.score == 0
    and n1.chal.round == 1 and n1.chal.lives == 2
    and n2.chal.score == 100 and n2.chal.round == 2
    and s1.chal.round == 2 and s1.chal.lives == 2 and s1.chal.correct == 0
    and Str.contains(s1.last_msg, "SKIPPED")
}

# 11. Snapshot round-trip mid-challenge (challenge state only when active)
expect {
    c0 = update(init(0), 1, "challenge")
    c1 = update(c0, 1, "2")
    c2 = update(c1, 1, "hint")
    rt = restore(snapshot(c2))
    Str.contains(snapshot(c2), "\"challenge\"")
    and rt.chal.active and !rt.chal.over
    and rt.chal.round == 2 and rt.chal.score == 75 and rt.chal.hint_used
    and rt.chal.lives == 3 and rt.chal.streak == 1 and rt.chal.correct == 1
    and snapshot(rt) == snapshot(c2)
    and records(rt) == records(c2)
    and view(rt) == view(c2)
}

# 12. Legacy snapshot (pre-challenge format) restores exactly, idle records
# carry no challenge key, and idle challenge commands keep legacy replies
expect {
    legacy = "{\"v\":1,\"app\":\"gemini-viewer\",\"current_url\":\"gemini://capsule.local:1965/\",\"status_code\":20,\"status_category\":\"success\",\"status_meta\":\"text/gemini\",\"raw_body\":\"\",\"has_empty_body\":false,\"tofu_pins\":[],\"tofu_status\":\"first_use\",\"halted\":false,\"last_error\":\"\",\"redirect_hops\":0,\"input_masked\":false,\"display_echo\":\"\",\"history\":[],\"steps\":7,\"last_msg\":\"READY\"}"
    m = restore(legacy)
    idle = init(0)
    m.current_url == default_capsule_url
    and m.steps == 7 and m.last_msg == "READY"
    and !m.chal.active and !m.chal.over
    and !Str.contains(snapshot(m), "\"challenge\"")
    and !Str.contains(records(idle), "\"challenge\"")
    and !Str.contains(snapshot(idle), "\"challenge\"")
    and Str.contains(view(idle), "[challenge] [help]")
    and Str.contains(stdio_view(idle), "[challenge] [help]")
    and update(idle, 1, "two").last_msg == "OK ev=two"
    and update(idle, 1, "hint").last_msg == "OK ev=hint"
    and update(idle, 1, "next").last_msg == "OK ev=next"
    and update(idle, 1, "answer 2").last_msg == "OK ev=answer"
    and update(idle, 1, "2").last_msg == "OK ev=2"
    and update(idle, 1, "quit").last_msg == "BYE"
}

# 13. `challenge off` and `quit` while playing exit back to the viewer
expect {
    c0 = update(init(0), 1, "challenge")
    off = update(c0, 1, "challenge off")
    qt = update(c0, 1, "quit")
    again = update(off, 1, "challenge")
    !off.chal.active and Str.contains(off.last_msg, "CHALLENGE OFF")
    and !qt.chal.active and Str.contains(qt.last_msg, "CHALLENGE OFF")
    and !Str.contains(records(off), "\"challenge\"")
    and again.chal.active and again.chal.round == 1 and again.chal.lives == 3
    and Str.contains(update(init(0), 1, "help").last_msg, "challenge (arcade quiz)")
}

# 14. LOSS banks nothing and does not escalate: score earned in a lost run
# is forfeited by `next` (retry same level), by `challenge`, and by `quit`
expect {
    c0 = update(init(0), 1, "challenge")
    c1 = update(c0, 1, "2")
    c2 = update(c1, 1, "1")
    c3 = update(c2, 1, "2")
    lost = update(c3, 1, "1")
    retry = update(lost, 1, "next")
    fresh = update(lost, 1, "challenge")
    quit_lost = update(lost, 1, "quit")
    c1.chal.score == 100
    and lost.chal.over and !lost.chal.won and lost.chal.lives == 0
    and lost.chal.score == 100 and lost.chal.banked == 0
    and Str.contains(lost.last_msg, "CHALLENGE LOSE")
    and retry.chal.active and !retry.chal.over
    and retry.chal.level == 1 and retry.chal.banked == 0 and retry.chal.score == 0
    and retry.chal.lives == 3 and retry.chal.round == 1
    and Str.contains(retry.last_msg, "CHALLENGE RETRY")
    and fresh.chal.level == 1 and fresh.chal.banked == 0
    and !quit_lost.chal.active and quit_lost.chal.banked == 0
    and Str.contains(quit_lost.last_msg, "forfeited=100")
}

# 15. WIN quit/off banks the score (not wiped), and banked score plus seed
# survive snapshot/restore and records while idle in the viewer
expect {
    w = update(update(update(update(update(update(update(init(7), 1, "challenge"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    # seed 7 rotates order/options; whatever the outcome, use a seed-0 win:
    w0 = update(update(update(update(update(update(update(init(0), 1, "challenge"), 1, "2"), 1, "3"), 1, "1"), 1, "4"), 1, "2"), 1, "2")
    quit_win = update(w0, 1, "quit")
    rt = restore(snapshot(quit_win))
    again = update(rt, 1, "challenge")
    seeded = restore(snapshot(init(7)))
    w.chal.seed == 7
    and w0.chal.over and w0.chal.won and w0.chal.score == 975
    and !quit_win.chal.active and quit_win.chal.banked == 975
    and Str.contains(quit_win.last_msg, "banked=975")
    and Str.contains(records(quit_win), "\"challenge\"")
    and Str.contains(snapshot(quit_win), "\"banked\":975")
    and rt.chal.banked == 975 and !rt.chal.active
    and snapshot(rt) == snapshot(quit_win)
    and records(rt) == records(quit_win)
    and again.chal.active and again.chal.banked == 975 and again.chal.level == 2 and again.chal.lives == 2
    and seeded.seed == 7
    and snapshot(seeded) == snapshot(init(7))
}

# 16. Seed rotation: seed 1 starts on base Q2 with options rotated by one,
# so the memorised seed-0 opener `2` is still the displayed correct slot
# for a different question; the prompt proves the order really changed
expect {
    c0 = update(init(1), 1, "challenge")
    c1 = update(c0, 1, "2")
    c0.chal.seed == 1 and c0.chal.round == 1
    and Str.contains(stdio_view(c0), "Which gemtext line type starts a link?")
    and !Str.contains(stdio_view(c0), "what is the default port?")
    and c1.chal.correct == 1 and c1.chal.score == 100 and c1.chal.round == 2
    and Str.contains(snapshot(c0), "\"seed\":1")
    and restore(snapshot(c0)).chal.seed == 1
    and snapshot(restore(snapshot(c0))) == snapshot(c0)
}

# 17. Same commands everywhere: uppercase, Quake-style leading slash, word
# answers; invalid input is a loud ERR that changes no game state
expect {
    c0 = update(init(0), 1, "/CHALLENGE")
    bad1 = update(c0, 1, "answr 2")
    bad2 = update(c0, 1, "")
    bad3 = update(c0, 1, "answer 2 extra")
    bad4 = update(c0, 1, "answer 22")
    bad5 = update(c0, 1, "hint please")
    bad6 = update(c0, 1, "next now")
    c1 = update(c0, 1, "ANSWER TWO")
    c2 = update(c1, 1, "three")
    c3 = update(c2, 1, "answer a")
    c0.chal.active and c0.chal.round == 1
    and Str.contains(bad1.last_msg, "ERR unknown command 'answr'")
    and Str.contains(bad2.last_msg, "ERR empty command")
    and Str.contains(bad3.last_msg, "ERR answer must be")
    and Str.contains(bad4.last_msg, "ERR answer must be")
    and Str.contains(bad5.last_msg, "ERR hint takes no arguments")
    and Str.contains(bad6.last_msg, "ERR next takes no arguments")
    and bad1.chal.round == 1 and bad3.chal.round == 1 and bad3.chal.lives == 3
    and bad5.chal.score == 0 and !bad5.chal.hint_used
    and bad6.chal.round == 1 and bad6.chal.lives == 3
    and c1.chal.correct == 1 and c1.chal.round == 2
    and c2.chal.correct == 2 and c2.chal.round == 3
    and c3.chal.correct == 3 and c3.chal.round == 4
    and Str.contains(update(init(0), 1, "bogus").last_msg, "ERR unknown command 'bogus'")
}

# 18. Viewer tool use mid-challenge (open/back/parse) neither drops nor
# resets the challenge, and verbatim action buttons are in the semantic view
expect {
    c0 = update(init(0), 1, "challenge")
    c1 = update(c0, 1, "2")
    opened = update(c1, 1, "open gemini://capsule.local:1965/about")
    backed = update(opened, 1, "back")
    parsed = update(backed, 1, "parse # Elsewhere")
    c2 = update(parsed, 1, "3")
    opened.current_url == "gemini://capsule.local:1965/about"
    and opened.chal.active and opened.chal.round == 2 and opened.chal.score == 100
    and backed.chal.active and backed.chal.round == 2
    and parsed.chal.active and parsed.chal.round == 2 and parsed.chal.correct == 1
    and c2.chal.correct == 2 and c2.chal.round == 3
    and Str.contains(view(c1), "\"answer 1\"")
    and Str.contains(view(c1), "\"challenge off\"")
    and Str.contains(stdio_view(c1), "[answer 1] [answer 2] [answer 3] [answer 4] [hint] [next] [help] [challenge off]")
}

# 19. Tampered challenge snapshot is clamped/derived to a reachable state
# (no minted lives/level/score/win/grade), dead run restores as game over
expect {
    tampered = "{\"v\":1,\"app\":\"gemini-viewer\",\"current_url\":\"gemini://capsule.local:1965/\",\"status_code\":20,\"status_category\":\"success\",\"status_meta\":\"text/gemini\",\"raw_body\":\"\",\"has_empty_body\":false,\"tofu_pins\":[],\"tofu_status\":\"first_use\",\"halted\":false,\"last_error\":\"\",\"redirect_hops\":0,\"input_masked\":false,\"display_echo\":\"\",\"history\":[],\"steps\":3,\"last_msg\":\"READY\",\"challenge\":{\"active\":true,\"over\":false,\"won\":true,\"round\":99,\"score\":99999999,\"banked\":99999999,\"lives\":99,\"streak\":99,\"correct\":99,\"level\":99,\"hint_used\":false,\"grade\":\"Z\",\"seed\":5}}"
    m = restore(tampered)
    dead = restore("{\"v\":1,\"app\":\"gemini-viewer\",\"current_url\":\"gemini://capsule.local:1965/\",\"raw_body\":\"\",\"has_empty_body\":false,\"challenge\":{\"active\":true,\"over\":false,\"won\":true,\"round\":2,\"score\":100,\"banked\":0,\"lives\":0,\"streak\":1,\"correct\":1,\"level\":1,\"hint_used\":false,\"grade\":\"-\"}}")
    m.chal.active and m.chal.level == 20 and m.chal.lives == 1
    and m.chal.round == 6 and m.chal.correct == 6 and m.chal.streak == 6
    and m.chal.score == 975 and m.chal.banked == 999999
    and m.chal.over and m.chal.won and m.chal.grade == "S" and m.chal.seed == 5
    and dead.chal.over and !dead.chal.won and dead.chal.lives == 0
}

# 20. Button-only WIN to completion: every command is a verbatim label
# from the declared state-aware Buttons row (idle row also declares the
# viewer actions + one follow per link), then `next` escalates
expect {
    idle = init(0)
    c0 = update(idle, 1, "challenge")
    c1 = update(c0, 1, "answer 2")
    c2 = update(c1, 1, "answer 3")
    c3 = update(c2, 1, "answer 1")
    c4 = update(c3, 1, "answer 4")
    c5 = update(c4, 1, "answer 2")
    c6 = update(c5, 1, "answer 2")
    n1 = update(c6, 1, "next")
    Str.contains(stdio_view(idle), "Buttons: [challenge] [help] [open gemini://capsule.local:1965/] [back] [follow 1] [follow 2] [follow 3] [follow 4] [follow 5]")
    and Str.contains(view(idle), "Buttons: [challenge] [help]")
    and Str.contains(view(idle), "\"follow 5\"")
    and Str.contains(stdio_view(c0), "Buttons: [answer 1] [answer 2] [answer 3] [answer 4] [hint] [next] [help] [challenge off]")
    and Str.contains(view(c0), "grade=-")
    and c6.chal.over and c6.chal.won and c6.chal.grade == "S"
    and Str.contains(stdio_view(c6), "Buttons: [next] [challenge] [help] [challenge off]")
    and Str.contains(view(c6), "CHALLENGE WIN grade=S")
    and n1.chal.level == 2 and n1.chal.banked == 975 and n1.chal.lives == 2
    and Str.contains(stdio_view(n1), "Buttons: [answer 1]")
}

# 21. Button-only LOSE to completion + reset preserves setup (no level-1
# farming), wrong answers leak no correct slot, bare-answer junk is ERR
expect {
    c0 = update(init(0), 1, "challenge")
    c1 = update(c0, 1, "answer 1")
    c2 = update(c1, 1, "answer 1")
    c3 = update(c2, 1, "answer 2")
    retry = update(c3, 1, "next")
    off = update(retry, 1, "challenge off")
    again = update(off, 1, "challenge")
    w0 = update(update(update(update(update(update(update(init(0), 1, "challenge"), 1, "answer 2"), 1, "answer 3"), 1, "answer 1"), 1, "answer 4"), 1, "answer 2"), 1, "answer 2")
    quit_win = update(w0, 1, "challenge off")
    harder = update(quit_win, 1, "challenge")
    rt = restore(snapshot(quit_win))
    junk = update(c0, 1, "2 extra")
    c3.chal.over and !c3.chal.won and c3.chal.lives == 0
    and Str.contains(c3.last_msg, "CHALLENGE LOSE")
    and !Str.contains(c1.last_msg, "correct was")
    and retry.chal.level == 1 and retry.chal.banked == 0
    and again.chal.level == 1 and again.chal.round == 1
    and quit_win.chal.banked == 975 and quit_win.chal.level == 2
    and harder.chal.level == 2 and harder.chal.lives == 2 and harder.chal.banked == 975
    and rt.chal.level == 2 and rt.chal.banked == 975
    and snapshot(rt) == snapshot(quit_win)
    and Str.contains(junk.last_msg, "ERR bare answer takes no arguments")
    and junk.chal.round == 1 and junk.chal.lives == 3
    and Str.contains(update(init(0), 1, "open gemini://capsule.local:1965/ fp extra").last_msg, "ERR open takes")
}

# 22. reset restores viewer state cleanly while preserving challenge banked
# score and difficulty level; extra arguments are rejected loudly.
expect {
    moved = update(update(init(7), 1, "open gemini://capsule.local:1965/about"), 1, "pin other.local:1965 sha256:abc")
    halted = update(moved, 1, "verify_tofu capsule.local:1965 sha256:wrong")
    r_bad = update(halted, 1, "reset now")
    r_ok = update(halted, 1, "reset")
    w0 = update(update(update(update(update(update(update(init(0), 1, "challenge"), 1, "answer 2"), 1, "answer 3"), 1, "answer 1"), 1, "answer 4"), 1, "answer 2"), 1, "answer 2")
    quit_win = update(w0, 1, "challenge off")
    r_chal = update(quit_win, 1, "reset")
    rt = restore(snapshot(r_chal))
    halted.halted
    and Str.contains(r_bad.last_msg, "ERR reset takes no arguments") and r_bad.halted
    and !r_ok.halted and r_ok.current_url == default_capsule_url
    and r_ok.status_code == 20 and List.is_empty(r_ok.history)
    and List.len(r_ok.tofu_pins) == 1 and r_ok.seed == 7
    and Str.contains(r_ok.last_msg, "RESET 20")
    and Str.contains(update(init(0), 1, "help").last_msg, "reset")
    and !r_chal.chal.active and r_chal.chal.banked == 975 and r_chal.chal.level == 2
    and rt.chal.banked == 975 and rt.chal.level == 2
}
