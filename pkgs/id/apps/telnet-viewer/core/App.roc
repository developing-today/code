import lib.RocNum
import lib.Ui
import lib.Line
import lib.RocJson
import lib.RocText

## Telnet Viewer — RFC 854 / 857 / 858 / 1073 / 1091 IAC state machine.
##
## Features:
## - RFC 854 IAC command negotiation tracking ECHO (1), SGA (3), NAWS (31),
##   and TTYPE (24), plus terminal geometry (`cols x rows`), `term_type`,
##   and bounded IAC command log (`WILL`, `WONT`, `DO`, `DONT`, `SB NAWS`, `SB TTYPE`).
## - `#13929 Q4` plaintext non-loopback security gate: permits loopback
##   (`127.0.0.0/8` numeric dotted quad, `::1`, `localhost`) in plaintext; refuses remote
##   non-loopback hosts with `plaintext_gate_refused` / `plaintext_non_loopback_refused`
##   unless `overlay=true` is explicitly enabled.
## - Clean NVT echo (`ECHO:<text>`) with zero `0x1B` ANSI escape bytes.
## - Semantic JSON v1 (`Ui.render_json`), structured JSON records (`RocJson.encode`),
##   total `snapshot`/`restore`, and escape-free `roc-stdio` line interface.
## - Arcade CHALLENGE mode (additive): `challenge` starts 6 escalating
##   multiple-choice rounds on the Telnet protocol as implemented here;
##   `answer <1-4>` / bare `1`-`4`, `hint` (-25 pts, once per round; any
##   part the run score cannot pay becomes debt repaid from the next
##   correct answer, so a hint is never free), `next` after game over
##   starts a harder run banking the score (mid-game `next` is refused),
##   `challenge off` / `quit` exits to the viewer. 3 lives, one answer
##   per round, a wrong answer costs 1 life and advances; win with
##   >= 4/6 correct, graded S-F by run score. Question order and
##   option positions rotate with the init seed and the level, so a
##   memorized digit sequence does not farm later levels or fresh
##   retries (attempt count + unpaid hint debt survive quit/reset).
##   While a round is live the viewer oracle (option codes, port,
##   geometry, IAC log) is masked/locked in view, stdio, and records.
##   Extra words after a command are refused, never silently ignored.

ChallengeQuestion : {
    prompt : Str,
    opt1 : Str,
    opt2 : Str,
    opt3 : Str,
    opt4 : Str,
    correct : U64,
    hint : Str,
}

Model : {
    connected : Bool,
    host : Str,
    port : U64,
    overlay : Bool,
    gate_allowed : Bool,
    gate_error : Str,
    gate_reason : Str,
    echo : Bool,
    sga : Bool,
    naws : Bool,
    ttype : Bool,
    cols : U64,
    rows : U64,
    term_type : Str,
    iac_log : List(Str),
    echo_log : List(Str),
    steps : U64,
    last_msg : Str,
    seed : U64,
    chal_active : Bool,
    chal_over : Bool,
    chal_won : Bool,
    chal_level : U64,
    chal_round : U64,
    chal_score : U64,
    chal_run_score : U64,
    chal_lives : U64,
    chal_streak : U64,
    chal_correct : U64,
    chal_hint_used : Bool,
    chal_debt : U64,
    chal_attempt : U64,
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

init : U64 -> Model
init = |seed| {
    connected: Bool.False,
    host: "",
    port: 23,
    overlay: Bool.False,
    gate_allowed: Bool.True,
    gate_error: "",
    gate_reason: "",
    echo: Bool.False,
    sga: Bool.False,
    naws: Bool.False,
    ttype: Bool.False,
    cols: 80,
    rows: 24,
    term_type: "xterm-256color",
    iac_log: [],
    echo_log: [],
    steps: 0,
    last_msg: "READY telnet-viewer NAWS=80x24 TTYPE=xterm-256color",
    seed: seed,
    chal_active: Bool.False,
    chal_over: Bool.False,
    chal_won: Bool.False,
    chal_level: 1,
    chal_round: 1,
    chal_score: 0,
    chal_run_score: 0,
    chal_lives: 3,
    chal_streak: 0,
    chal_correct: 0,
    chal_hint_used: Bool.False,
    chal_debt: 0,
    chal_attempt: 0,
}

wants : Model -> Str
wants = |_model| "{}"

# --- Command Dispatch ------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    cmd = Line.parse_line(raw_ev)
    match cmd.command {
        "" => {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: empty_command (type help for commands; nothing changed)",
        }
        "connect" => if oracle_locked(model) { reject_oracle(model, "connect") } else { handle_connect(model, cmd) }
        "iac" => if oracle_locked(model) { reject_oracle(model, "iac") } else { handle_iac(model, cmd) }
        "resize" => if oracle_locked(model) { reject_oracle(model, "resize") } else { handle_resize(model, cmd) }
        "ttype" => if oracle_locked(model) { reject_oracle(model, "ttype") } else { handle_ttype(model, cmd) }
        "send" => handle_send(model, cmd)
        "disconnect" => handle_disconnect(model, cmd)
        "status" => if oracle_locked(model) { reject_oracle(model, "status") } else { handle_status(model, cmd) }
        "reset" => handle_reset(model, cmd)
        "challenge" => handle_challenge(model, cmd)
        "start" => handle_challenge(model, cmd)
        "answer" => handle_answer_cmd(model, cmd)
        "1" => handle_bare_answer(model, cmd, 1)
        "2" => handle_bare_answer(model, cmd, 2)
        "3" => handle_bare_answer(model, cmd, 3)
        "4" => handle_bare_answer(model, cmd, 4)
        "hint" => handle_hint(model, cmd)
        "next" => handle_next(model, cmd)
        "help" => handle_help(model, cmd)
        "usage" => handle_help(model, cmd)
        "quit" => handle_quit(model, cmd)
        "exit" => handle_quit(model, cmd)
        _ => {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: unknown_command ${cmd.command} (type help for commands; nothing changed)",
        }
    }
}

help_text : Str
help_text = "COMMANDS: connect <host> [port] [overlay=true|false] | iac <will|wont|do|dont> <echo|sga|naws|ttype> | resize <cols> <rows> | ttype <name> | send <text> | disconnect | status | reset | help | usage | quit | challenge | answer <1-4> | hint | next | challenge off"

# Extra words after a command are refused with feedback, never silently
# ignored: `answer 2 junk` must not score, `reset junk` must not wipe.
extra_words : Line.Command, U64 -> Bool
extra_words = |cmd, max_args| List.len(cmd.args) > max_args or !List.is_empty(cmd.params)

reject_extra : Model, Str -> Model
reject_extra = |model, usage| {
    ..model,
    steps: model.steps + 1,
    last_msg: "ERROR: extra_words_refused (use exactly: ${usage}; nothing changed)",
}

# Mid-round the viewer is an oracle: the option table / status / IAC
# replies spell out option codes, the default port, and window size -
# exactly what several questions ask. Those commands (and the view
# panels below) are locked/masked while a round is live; they unlock
# at game over. No state changes on a locked command.
oracle_locked : Model -> Bool
oracle_locked = |model| model.chal_active and !model.chal_over

reject_oracle : Model, Str -> Model
reject_oracle = |model, verb| {
    ..model,
    steps: model.steps + 1,
    last_msg: "ERROR: ${verb}_locked_during_challenge (viewer oracle commands unlock at game over; nothing changed) | ${challenge_hud(model)}",
}

handle_disconnect : Model, Line.Command -> Model
handle_disconnect = |model, cmd| if extra_words(cmd, 0) {
    reject_extra(model, "disconnect")
} else if !model.connected {
    {
        ..model,
        steps: model.steps + 1,
        last_msg: "ERROR: not_connected (nothing to disconnect; type connect <host> first)",
    }
} else {
    { ..model, connected: Bool.False, steps: model.steps + 1, last_msg: "DISCONNECTED" }
}

handle_status : Model, Line.Command -> Model
handle_status = |model, cmd| if extra_words(cmd, 0) {
    reject_extra(model, "status")
} else {
    conn_str = if model.connected { "true" } else { "false" }
    {
        ..model,
        steps: model.steps + 1,
        last_msg: "STATUS connected=${conn_str} host=${model.host} port=${U64.to_str(model.port)} NAWS=${U64.to_str(model.cols)}x${U64.to_str(model.rows)} TTYPE=${model.term_type}",
    }
}

handle_reset : Model, Line.Command -> Model
handle_reset = |model, cmd| if extra_words(cmd, 0) {
    reject_extra(model, "reset")
} else {
    # Reset clears connection/logs/challenge but keeps the session seed,
    # the fresh-run attempt count, and any unpaid hint debt: resetting
    # must not refund hints or replay a memorised rotation for score.
    { ..init(model.seed), chal_debt: model.chal_debt, chal_attempt: model.chal_attempt }
}

handle_quit : Model, Line.Command -> Model
handle_quit = |model, cmd| if extra_words(cmd, 0) {
    reject_extra(model, "quit")
} else if model.chal_active {
    handle_challenge_off(model)
} else {
    {
        ..model,
        connected: Bool.False,
        steps: model.steps + 1,
        last_msg: "BYE telnet-viewer",
    }
}

handle_help : Model, Line.Command -> Model
handle_help = |model, cmd| if extra_words(cmd, 0) {
    reject_extra(model, "help")
} else if model.chal_active {
    {
        ..model,
        steps: model.steps + 1,
        last_msg: "CHALLENGE HELP: answer <1-4> or bare 1-4 | hint (-25 pts, once per round) | next (only after game over: harder run banking score; refused mid-game) | challenge off or quit exits to viewer | ${challenge_hud(model)}",
    }
} else {
    { ..model, steps: model.steps + 1, last_msg: help_text }
}

handle_connect : Model, Line.Command -> Model
handle_connect = |model, cmd| {
    host = match Line.arg(cmd, 0) {
        Ok(h) => Line.format_line(h)
        Err(_) => ""
    }
    if host == "" {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: missing_host (use connect <host> [port] [overlay=true|false])",
        }
    } else if List.len(cmd.args) > 2 or !connect_params_ok(cmd) {
        reject_extra(model, "connect <host> [port] [overlay=true|false]")
    } else if overlay_param_state(cmd) == 2 {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: invalid_overlay (use overlay=true or overlay=false; not connected)",
        }
    } else if !connect_port_ok(cmd) {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: invalid_port (use a port from 1 to 65535, or omit it for 23; not connected)",
        }
    } else {
        port = match Line.arg(cmd, 1) {
            Ok(p_str) => parse_u64_or(p_str, 23)
            Err(_) => 23
        }
        overlay = overlay_param_state(cmd) == 1
        loopback = is_loopback_host(host)
        if !loopback and !overlay {
            {
                ..model,
                connected: Bool.False,
                host: host,
                port: port,
                overlay: Bool.False,
                gate_allowed: Bool.False,
                gate_error: "plaintext_gate_refused",
                gate_reason: "plaintext_non_loopback_refused",
                steps: model.steps + 1,
                last_msg: "ERROR: plaintext_gate_refused reason=plaintext_non_loopback_refused host=${host}",
            }
        } else {
            reason = if loopback { "loopback_permitted" } else { "overlay_tunnel_permitted" }
            naws_entry = "SB NAWS ${U64.to_str(model.cols)}x${U64.to_str(model.rows)}"
            ttype_entry = "SB TTYPE ${model.term_type}"
            log1 = append_capped(model.iac_log, "WILL NAWS", 32)
            log2 = append_capped(log1, naws_entry, 32)
            log3 = append_capped(log2, "WILL TTYPE", 32)
            log4 = append_capped(log3, ttype_entry, 32)
            ov_str = if overlay { "true" } else { "false" }
            {
                ..model,
                connected: Bool.True,
                host: host,
                port: port,
                overlay: overlay,
                gate_allowed: Bool.True,
                gate_error: "",
                gate_reason: reason,
                naws: Bool.True,
                ttype: Bool.True,
                iac_log: log4,
                steps: model.steps + 1,
                last_msg: "CONNECTED ${host}:${U64.to_str(port)} overlay=${ov_str} NAWS=${U64.to_str(model.cols)}x${U64.to_str(model.rows)} TTYPE=${model.term_type}",
            }
        }
    }
}

# 0 = absent/false, 1 = true, 2 = present but not a boolean (refused
# instead of silently treating a typo as overlay=false).
overlay_param_state : Line.Command -> U64
overlay_param_state = |cmd| {
    raw_val = match Line.param(cmd, "overlay") {
        Ok(v) => v
        Err(_) => match Line.param(cmd, "overlay_tunnel") {
            Ok(v2) => v2
            Err(_) => ""
        }
    }
    low = lowercase_ascii(raw_val)
    if low == "" or low == "false" or low == "0" or low == "no" or low == "off" {
        0
    } else if low == "true" or low == "1" or low == "yes" or low == "on" {
        1
    } else {
        2
    }
}

# At most one parameter, and it must be overlay / overlay_tunnel.
connect_params_ok : Line.Command -> Bool
connect_params_ok = |cmd|
    List.len(cmd.params) <= 1
    and List.all(cmd.params, |prm| prm.key == "overlay" or prm.key == "overlay_tunnel")

connect_port_ok : Line.Command -> Bool
connect_port_ok = |cmd| match Line.arg(cmd, 1) {
    Err(_) => Bool.True
    Ok(p_str) => {
        parsed_p = parse_u64_or(p_str, 0)
        parsed_p >= 1 and parsed_p <= 65535
    }
}

handle_iac : Model, Line.Command -> Model
handle_iac = |model, cmd| if extra_words(cmd, 2) {
    reject_extra(model, "iac <will|wont|do|dont> <echo|sga|naws|ttype>")
} else {
    verb_raw = match Line.arg(cmd, 0) {
        Ok(v) => lowercase_ascii(v)
        Err(_) => ""
    }
    opt_raw = match Line.arg(cmd, 1) {
        Ok(o) => lowercase_ascii(o)
        Err(_) => ""
    }
    verb_info = match verb_raw {
        "will" => Ok({ label: "WILL", enable: Bool.True })
        "wont" => Ok({ label: "WONT", enable: Bool.False })
        "do" => Ok({ label: "DO", enable: Bool.True })
        "dont" => Ok({ label: "DONT", enable: Bool.False })
        _ => Err(InvalidVerb)
    }
    opt_info = match opt_raw {
        "echo" => Ok({ key: "echo", label: "ECHO", code: "1" })
        "1" => Ok({ key: "echo", label: "ECHO", code: "1" })
        "sga" => Ok({ key: "sga", label: "SGA", code: "3" })
        "3" => Ok({ key: "sga", label: "SGA", code: "3" })
        "ttype" => Ok({ key: "ttype", label: "TTYPE", code: "24" })
        "24" => Ok({ key: "ttype", label: "TTYPE", code: "24" })
        "naws" => Ok({ key: "naws", label: "NAWS", code: "31" })
        "31" => Ok({ key: "naws", label: "NAWS", code: "31" })
        _ => Err(InvalidOpt)
    }
    match verb_info {
        Err(_) => {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: invalid_iac_verb",
        }
        Ok(v) => match opt_info {
            Err(_) => {
                ..model,
                steps: model.steps + 1,
                last_msg: "ERROR: invalid_iac_option",
            }
            Ok(o) => {
                entry = "${v.label} ${o.label}"
                log1 = append_capped(model.iac_log, entry, 32)
                log2 = if o.key == "naws" and v.enable {
                    append_capped(log1, "SB NAWS ${U64.to_str(model.cols)}x${U64.to_str(model.rows)}", 32)
                } else if o.key == "ttype" and v.enable {
                    append_capped(log1, "SB TTYPE ${model.term_type}", 32)
                } else {
                    log1
                }
                next_echo = if o.key == "echo" { v.enable } else { model.echo }
                next_sga = if o.key == "sga" { v.enable } else { model.sga }
                next_naws = if o.key == "naws" { v.enable } else { model.naws }
                next_ttype = if o.key == "ttype" { v.enable } else { model.ttype }
                en_str = if v.enable { "true" } else { "false" }
                {
                    ..model,
                    echo: next_echo,
                    sga: next_sga,
                    naws: next_naws,
                    ttype: next_ttype,
                    iac_log: log2,
                    steps: model.steps + 1,
                    last_msg: "IAC ${v.label} ${o.label}(${o.code}) enabled=${en_str}",
                }
            }
        }
    }
}

handle_resize : Model, Line.Command -> Model
handle_resize = |model, cmd| if extra_words(cmd, 2) {
    reject_extra(model, "resize <cols> <rows>")
} else {
    cols_raw = match Line.arg(cmd, 0) {
        Ok(s) => s
        Err(_) => ""
    }
    rows_raw = match Line.arg(cmd, 1) {
        Ok(s) => s
        Err(_) => ""
    }
    cols = parse_u64_or(cols_raw, 0)
    rows = parse_u64_or(rows_raw, 0)
    if cols == 0 or rows == 0 {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: invalid_resize",
        }
    } else {
        c_clamped = if cols > 1000 { 1000 } else { cols }
        r_clamped = if rows > 1000 { 1000 } else { rows }
        dim_str = "${U64.to_str(c_clamped)}x${U64.to_str(r_clamped)}"
        next_log = append_capped(model.iac_log, "SB NAWS ${dim_str}", 32)
        {
            ..model,
            naws: Bool.True,
            cols: c_clamped,
            rows: r_clamped,
            iac_log: next_log,
            steps: model.steps + 1,
            last_msg: "NAWS=${dim_str}",
        }
    }
}

handle_ttype : Model, Line.Command -> Model
handle_ttype = |model, cmd| {
    name = Line.format_line(RocText.split_first_word(cmd.raw).rest)
    if name == "" {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: missing_ttype",
        }
    } else {
        next_log = append_capped(model.iac_log, "SB TTYPE ${name}", 32)
        {
            ..model,
            ttype: Bool.True,
            term_type: name,
            iac_log: next_log,
            steps: model.steps + 1,
            last_msg: "TTYPE=${name}",
        }
    }
}

handle_send : Model, Line.Command -> Model
handle_send = |model, cmd| {
    payload = Line.sanitize(RocText.split_first_word(cmd.raw).rest)
    if payload == "" {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: missing_text (use send <text>; nothing echoed)",
        }
    } else {
    echo_line = "ECHO:${payload}"
    next_echo = append_capped(model.echo_log, echo_line, 32)
    {
        ..model,
        echo_log: next_echo,
        steps: model.steps + 1,
        last_msg: echo_line,
    }
    }
}

# --- Arcade Challenge Mode -------------------------------------------------
#
# 6 escalating multiple-choice rounds about the Telnet protocol as
# implemented/documented in this app. Rules (also in README):
# - `challenge` starts a fresh run (level 1, score 0, attempt+1 rotating
#   the questions, unpaid hint debt kept); starting mid-game is refused.
# - `answer <1-4>` or bare `1`-`4`: one answer per round. Correct scores
#   (100 + 50*(round-1) + 25*streak) * level points and builds the streak;
#   wrong costs 1 of 3 lives, resets the streak, and advances a round.
# - `hint` costs 25 pts, once per round; the part the run score cannot
#   pay becomes debt repaid from the next correct answer (never free).
# - Question order and option positions rotate with the init seed and
#   the level (seed 0, level 1 is the original order), so repeating a
#   memorized digit sequence does not farm `next` levels.
# - Win by finishing round 6 with >= 4/6 correct (grade S-F by run
#   score); lose when lives reach 0 (or < 4/6 at the end). DANGER warning
#   shows on the last life.
# - `next` after game over starts a harder run banking the total score:
#   level +1 (cap 9), points multiplied by level, lives 3 -> 2 -> 1.
#   Mid-game `next` is refused (no skip, no life cost).
# - `challenge off` / `quit` while active exits to the viewer, leaving the
#   viewer state (connection, options, logs) untouched.

# Declared button rows: every label is an exact command the parser
# accepts, so the default-controls deck, the text box, and the Quake
# terminal all drive the same commands.
idle_button_row : Str
idle_button_row = "Buttons: [challenge] [connect 127.0.0.1] [status] [help] [reset] [quit]"

challenge_button_row : Str
challenge_button_row = "Buttons: [answer 1] [answer 2] [answer 3] [answer 4] [hint] [help] [challenge off]"

challenge_over_button_row : Str
challenge_over_button_row = "Buttons: [next] [challenge] [challenge off] [help] [reset]"

challenge_buttons : Model -> Str
challenge_buttons = |model| if model.chal_over { challenge_over_button_row } else { challenge_button_row }

lives_for_level : U64 -> U64
lives_for_level = |level| if level <= 1 { 3 } else if level == 2 { 2 } else { 1 }

start_challenge : Model, U64, U64, U64, Str -> Model
start_challenge = |model, level, banked_score, carried_debt, lead| {
    started = {
        ..model,
        chal_active: Bool.True,
        chal_over: Bool.False,
        chal_won: Bool.False,
        chal_level: level,
        chal_round: 1,
        chal_score: banked_score,
        chal_run_score: 0,
        chal_lives: lives_for_level(level),
        chal_streak: 0,
        chal_correct: 0,
        chal_hint_used: Bool.False,
        chal_debt: carried_debt,
        steps: model.steps + 1,
        last_msg: "",
    }
    { ..started, last_msg: "${lead} | ${challenge_hud(started)}" }
}

handle_challenge : Model, Line.Command -> Model
handle_challenge = |model, cmd| if extra_words(cmd, 1) {
    reject_extra(model, "challenge (or challenge off)")
} else {
    arg = match Line.arg(cmd, 0) {
        Ok(a) => lowercase_ascii(a)
        Err(_) => ""
    }
    if arg == "off" {
        handle_challenge_off(model)
    } else if arg != "" and arg != "on" {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: invalid_challenge_arg (use challenge, or challenge off)",
        }
    } else if model.chal_active and !model.chal_over {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: challenge_already_active (challenge off to exit) | ${challenge_hud(model)}",
        }
    } else {
        # A fresh run (first, after game over, or after quitting/reset)
        # bumps the attempt count, rotating questions/options so a
        # memorised digit sequence cannot be replayed for score, and
        # carries any unpaid hint debt - quitting never refunds hints.
        fresh = { ..model, chal_attempt: model.chal_attempt + 1 }
        lead = if model.chal_active {
            "CHALLENGE START fresh run (next after game over would bank your score instead) goal=win>=4/6, 3 lives, one answer per round, wrong answer=-1 life and advances, hint=-25 pts"
        } else {
            "CHALLENGE START goal=win>=4/6, 3 lives, one answer per round, wrong answer=-1 life and advances, hint=-25 pts"
        }
        start_challenge(fresh, 1, 0, model.chal_debt, lead)
    }
}

handle_challenge_off : Model -> Model
handle_challenge_off = |model| {
    lead = if model.chal_active {
        "CHALLENGE OFF back to telnet viewer (score=${U64.to_str(model.chal_score)} discarded)"
    } else {
        "CHALLENGE OFF back to telnet viewer (challenge was not active)"
    }
    {
        ..model,
        chal_active: Bool.False,
        chal_over: Bool.False,
        chal_won: Bool.False,
        chal_level: 1,
        chal_round: 1,
        chal_score: 0,
        chal_run_score: 0,
        chal_lives: 3,
        chal_streak: 0,
        chal_correct: 0,
        chal_hint_used: Bool.False,
        steps: model.steps + 1,
        last_msg: if model.chal_debt > 0 {
            "${lead} | hint_debt=${U64.to_str(model.chal_debt)} still owed on your next run"
        } else {
            lead
        },
    }
}

handle_answer_cmd : Model, Line.Command -> Model
handle_answer_cmd = |model, cmd| if extra_words(cmd, 1) {
    reject_extra(model, "answer <1-4>")
} else {
    pick = match Line.arg(cmd, 0) {
        Ok(a) => parse_u64_or(a, 0)
        Err(_) => 0
    }
    handle_answer(model, pick)
}

handle_bare_answer : Model, Line.Command, U64 -> Model
handle_bare_answer = |model, cmd, pick| if extra_words(cmd, 0) {
    reject_extra(model, "answer <1-4>")
} else {
    handle_answer(model, pick)
}

handle_answer : Model, U64 -> Model
handle_answer = |model, pick| {
    if !model.chal_active {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: challenge_not_active (type challenge to start)",
        }
    } else if model.chal_over {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: challenge_over (type next for a harder run banking your score, or challenge off/quit) | ${challenge_hud(model)}",
        }
    } else if pick < 1 or pick > 4 {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: invalid_answer (use answer <1-4> or bare 1-4; no life lost) | ${challenge_hud(model)}",
        }
    } else {
        question = challenge_question_for(model)
        is_correct = pick == question.correct
        gross_points = if is_correct { challenge_points(model) } else { 0 }
        debt_repaid = if gross_points >= model.chal_debt { model.chal_debt } else { gross_points }
        points = gross_points - debt_repaid
        new_lives = if is_correct {
            model.chal_lives
        } else if model.chal_lives > 0 {
            model.chal_lives - 1
        } else {
            0
        }
        new_correct = if is_correct { model.chal_correct + 1 } else { model.chal_correct }
        new_streak = if is_correct { model.chal_streak + 1 } else { 0 }
        finished = new_lives == 0 or model.chal_round >= 6
        won = finished and new_lives > 0 and new_correct >= 4
        advanced = {
            ..model,
            chal_over: finished,
            chal_won: won,
            chal_round: if finished { model.chal_round } else { model.chal_round + 1 },
            chal_score: model.chal_score + points,
            chal_run_score: model.chal_run_score + points,
            chal_lives: new_lives,
            chal_streak: new_streak,
            chal_correct: new_correct,
            chal_hint_used: if finished { model.chal_hint_used } else { Bool.False },
            chal_debt: model.chal_debt - debt_repaid,
            steps: model.steps + 1,
            last_msg: "",
        }
        feedback = if is_correct and debt_repaid > 0 {
            "CORRECT +${U64.to_str(points)} pts (${U64.to_str(gross_points)} earned, ${U64.to_str(debt_repaid)} repaid hint debt)"
        } else if is_correct {
            "CORRECT +${U64.to_str(points)} pts"
        } else {
            "WRONG correct answer was ${U64.to_str(question.correct)}) ${choice_text(question, question.correct)} (-1 life)"
        }
        banner_suffix = if finished { " | ${challenge_banner(advanced)}" } else { "" }
        { ..advanced, last_msg: "${feedback}${banner_suffix} | ${challenge_hud(advanced)}" }
    }
}

handle_hint : Model, Line.Command -> Model
handle_hint = |model, cmd| {
    if extra_words(cmd, 0) {
        reject_extra(model, "hint")
    } else if !model.chal_active {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: challenge_not_active (type challenge to start)",
        }
    } else if model.chal_over {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: challenge_over (type next for a harder run banking your score, or challenge off/quit) | ${challenge_hud(model)}",
        }
    } else if model.chal_hint_used {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: hint_already_used this round (no extra cost) | ${challenge_hud(model)}",
        }
    } else {
        question = challenge_question_for(model)
        # The run score pays what it can; the rest is debt against the
        # next correct answer, so a hint at 0 pts is never free. The
        # banked score is untouched (score == banked + run_score).
        paid = if model.chal_run_score >= 25 { 25 } else { model.chal_run_score }
        new_debt = model.chal_debt + (25 - paid)
        hinted = {
            ..model,
            chal_score: RocNum.sub_floor(model.chal_score, paid),
            chal_run_score: model.chal_run_score - paid,
            chal_hint_used: Bool.True,
            chal_debt: new_debt,
            steps: model.steps + 1,
            last_msg: "",
        }
        cost_note = if new_debt > model.chal_debt {
            "HINT (-25 pts, ${U64.to_str(25 - paid)} on credit repaid from your next correct answer):"
        } else {
            "HINT (-25 pts):"
        }
        { ..hinted, last_msg: "${cost_note} ${question.hint} | ${challenge_hud(hinted)}" }
    }
}

handle_next : Model, Line.Command -> Model
handle_next = |model, cmd| {
    if extra_words(cmd, 0) {
        reject_extra(model, "next")
    } else if !model.chal_active {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: challenge_not_active (type challenge to start)",
        }
    } else if !model.chal_over {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: next_refused_mid_game (next is only after game over; no skip, no life lost) | ${challenge_hud(model)}",
        }
    } else {
        level = if model.chal_level >= 9 { 9 } else { model.chal_level + 1 }
        lead = "CHALLENGE NEXT level=${U64.to_str(level)} harder run: lives=${U64.to_str(lives_for_level(level))}, points x${U64.to_str(level)}, banked score=${U64.to_str(model.chal_score)} carried over"
        start_challenge(model, level, model.chal_score, model.chal_debt, lead)
    }
}

challenge_points : Model -> U64
challenge_points = |model|
    (100 + 50 * (model.chal_round - 1) + 25 * model.chal_streak) * model.chal_level


challenge_hud : Model -> Str
challenge_hud = |model| {
    danger = if model.chal_active and !model.chal_over and model.chal_lives == 1 {
        " | DANGER: last life!"
    } else {
        ""
    }
    debt = if model.chal_active and model.chal_debt > 0 {
        " | hint_debt=${U64.to_str(model.chal_debt)}"
    } else {
        ""
    }
    "CHALLENGE HUD goal=win>=4/6 | level=${U64.to_str(model.chal_level)} | round=${U64.to_str(model.chal_round)}/6 | score=${U64.to_str(model.chal_score)} | run_score=${U64.to_str(model.chal_run_score)} | lives=${U64.to_str(model.chal_lives)} | streak=${U64.to_str(model.chal_streak)} | correct=${U64.to_str(model.chal_correct)}/6${debt}${danger}"
}

challenge_prompt : Model -> Str
challenge_prompt = |model| {
    question = challenge_question_for(model)
    "Round ${U64.to_str(model.chal_round)}/6: ${question.prompt} | 1) ${question.opt1} | 2) ${question.opt2} | 3) ${question.opt3} | 4) ${question.opt4}"
}

challenge_prompt_or_banner : Model -> Str
challenge_prompt_or_banner = |model| if model.chal_over {
    challenge_banner(model)
} else {
    challenge_prompt(model)
}

challenge_grade : Model -> Str
challenge_grade = |model| if model.chal_run_score >= 1500 * model.chal_level {
    "S"
} else if model.chal_run_score >= 1150 * model.chal_level {
    "A"
} else if model.chal_run_score >= 900 * model.chal_level {
    "B"
} else if model.chal_run_score >= 650 * model.chal_level {
    "C"
} else if model.chal_run_score >= 350 * model.chal_level {
    "D"
} else {
    "F"
}

challenge_banner : Model -> Str
challenge_banner = |model| if model.chal_won {
    "CHALLENGE WIN grade=${challenge_grade(model)} correct=${U64.to_str(model.chal_correct)}/6 score=${U64.to_str(model.chal_score)} level=${U64.to_str(model.chal_level)} - type next for a harder run banking your score, or challenge off/quit to return to the viewer"
} else {
    "CHALLENGE LOSE game over grade=${challenge_grade(model)} correct=${U64.to_str(model.chal_correct)}/6 score=${U64.to_str(model.chal_score)} level=${U64.to_str(model.chal_level)} - type next for a harder run banking your score, or challenge off/quit to return to the viewer"
}

choice_text : ChallengeQuestion, U64 -> Str
choice_text = |question, pick| match pick {
    1 => question.opt1
    2 => question.opt2
    3 => question.opt3
    _ => question.opt4
}

# The question actually asked this round: the bank order rotates by
# seed and level, and the options rotate by seed and level, so the
# correct digit moves. Seed 0 at level 1 is the original order
# (correct digits 2,3,1,4,2,3); level 2 asks 2,4,3,1,2,1.
challenge_question_for : Model -> ChallengeQuestion
challenge_question_for = |model| {
    attempt_offset = if model.chal_attempt == 0 { 0 } else { model.chal_attempt - 1 }
    base_round = ((model.chal_round - 1 + (model.seed % 6) + (model.chal_level - 1) + (attempt_offset % 6)) % 6) + 1
    shift = ((model.seed % 4) + (model.chal_level - 1) + (attempt_offset % 4)) % 4
    rotate_question(challenge_question(base_round), shift)
}

rotate_question : ChallengeQuestion, U64 -> ChallengeQuestion
rotate_question = |question, shift| {
    opt_at = |pos| choice_text(question, ((pos - 1 + shift) % 4) + 1)
    {
        prompt: question.prompt,
        opt1: opt_at(1),
        opt2: opt_at(2),
        opt3: opt_at(3),
        opt4: opt_at(4),
        correct: ((question.correct + 3 - shift) % 4) + 1,
        hint: question.hint,
    }
}

challenge_question : U64 -> ChallengeQuestion
challenge_question = |round| match round {
    1 => {
        prompt: "connect with no port argument uses the default Telnet port, which is also this app's initial port. Which port is that?",
        opt1: "22 (SSH)",
        opt2: "23 (Telnet)",
        opt3: "25 (SMTP)",
        opt4: "80 (HTTP)",
        correct: 2,
        hint: "It sits one above SSH in the well-known ports.",
    }
    2 => {
        prompt: "Every Telnet command sequence starts with IAC (Interpret As Command). What byte value is IAC?",
        opt1: "240",
        opt2: "250",
        opt3: "255",
        opt4: "254",
        correct: 3,
        hint: "It is the highest byte value; a literal 255 in data is sent as IAC IAC.",
    }
    3 => {
        prompt: "A peer sends IAC WILL ECHO (option 1). What is it saying?",
        opt1: "It offers to perform ECHO itself; this app then marks echo enabled",
        opt2: "It asks this app to perform ECHO",
        opt3: "It refuses ECHO and disables it",
        opt4: "It starts an ECHO subnegotiation payload",
        correct: 1,
        hint: "WILL/WONT are about the sender; DO/DONT ask the other side.",
    }
    4 => {
        prompt: "This app defaults to an 80x24 terminal. Which option, negotiated by subnegotiation, reports that window size?",
        opt1: "ECHO (1)",
        opt2: "SGA (3)",
        opt3: "TTYPE (24)",
        opt4: "NAWS (31)",
        correct: 4,
        hint: "Its name abbreviates Negotiate About Window Size.",
    }
    5 => {
        prompt: "In this app's IAC log, SB NAWS 80x24 and SB TTYPE xterm-256color are subnegotiations. Which byte pair brackets a subnegotiation payload?",
        opt1: "WILL (251) and WONT (252)",
        opt2: "SB (250) begins it and SE (240) ends it",
        opt3: "DO (253) and DONT (254)",
        opt4: "IAC (255) twice in a row",
        correct: 2,
        hint: "SB is subnegotiation begin and SE is subnegotiation end.",
    }
    _ => {
        prompt: "Telnet's Synch signal, sent as urgent data so the receiver scans ahead to it, is which sequence?",
        opt1: "IAC WILL ECHO",
        opt2: "IAC SB TTYPE ... IAC SE",
        opt3: "IAC DM (Data Mark, 242), flagged with the TCP urgent pointer",
        opt4: "IAC DONT NAWS",
        correct: 3,
        hint: "DM is the data mark; on Synch the receiver discards data up to it.",
    }
}

# --- #13929 Q4 Plaintext Non-Loopback Security Gate ------------------------

is_loopback_host : Str -> Bool
is_loopback_host = |raw_host| {
    bytes = trim_spaces_bytes(Str.to_utf8(raw_host))
    unwrapped = strip_ipv6_brackets(bytes)
    low = RocText.text_of(RocText.lowercase_bytes(unwrapped))
    low == "::1"
    or low == "0:0:0:0:0:0:0:1"
    or low == "localhost"
    or low == "localhost."
    or is_loopback_ipv4(low)
}

# Only a numeric dotted quad in 127.0.0.0/8 is loopback: a hostname
# that merely starts with "127." (127.evil.example) is NOT, and must
# not slip through the plaintext gate on a prefix match.
is_loopback_ipv4 : Str -> Bool
is_loopback_ipv4 = |host| {
    bytes = Str.to_utf8(host)
    Str.starts_with(host, "127.")
    and loopback_scan(bytes, 4, 1, 0, 0)
}

# Scan the octets after "127.": digits and dots only, exactly 3 dots
# in total, every octet 1-3 digits with value <= 255.
loopback_scan : List(U8), U64, U64, U64, U64 -> Bool
loopback_scan = |bytes, idx, dots, seg_val, seg_len| {
    len = List.len(bytes)
    if idx >= len {
        dots == 3 and seg_len >= 1 and seg_len <= 3 and seg_val <= 255
    } else {
        b = RocText.byte_at(bytes, idx)
        if b == 46 {
            seg_len >= 1 and seg_len <= 3 and seg_val <= 255 and dots < 3
            and loopback_scan(bytes, idx + 1, dots + 1, 0, 0)
        } else if b >= 48 and b <= 57 {
            seg_len < 3 and loopback_scan(bytes, idx + 1, dots, seg_val * 10 + (b - 48).to_u64(), seg_len + 1)
        } else {
            Bool.False
        }
    }
}

strip_ipv6_brackets : List(U8) -> List(U8)
strip_ipv6_brackets = |bytes| {
    len = List.len(bytes)
    if len >= 2 and RocText.byte_at(bytes, 0) == 91 and RocText.byte_at(bytes, len - 1) == 93 {
        List.sublist(bytes, { start: 1, len: len - 2 })
    } else {
        bytes
    }
}

# --- Semantic JSON v1 View / Layout ----------------------------------------

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    w_str = U64.to_str(if width == 0 { 80 } else { width })
    h_str = U64.to_str(if height == 0 { 24 } else { height })
    conn_label = if oracle_locked(model) {
        "challenge"
    } else if model.connected {
        "connected (${model.host}:${U64.to_str(model.port)})"
    } else {
        "disconnected"
    }
    gate_alert = if oracle_locked(model) {
        Ui.alert("info", "Challenge in progress - viewer details masked until game over")
    } else if !model.gate_allowed {
        Ui.alert("error", "${model.gate_error}: ${model.gate_reason} (host=${model.host})")
    } else if model.overlay {
        Ui.alert("info", "Overlay tunnel enabled for ${model.host}")
    } else {
        Ui.alert("success", "Plaintext security gate active (#13929 Q4)")
    }

    live = oracle_locked(model)
    opt_table = if live {
        Ui.table("IAC Options (masked during challenge)", [
            Ui.row([Ui.header_cell("Option"), Ui.header_cell("Code"), Ui.header_cell("State")]),
            Ui.row([Ui.data_cell("masked"), Ui.data_cell("?"), Ui.data_cell("masked until game over")]),
        ])
    } else {
        Ui.table("RFC 854/857/858/1073/1091 IAC Options", [
            Ui.row([Ui.header_cell("Option"), Ui.header_cell("Code"), Ui.header_cell("State")]),
            Ui.row([Ui.data_cell("ECHO (RFC 857)"), Ui.data_cell("1"), Ui.data_cell(bool_str(model.echo))]),
            Ui.row([Ui.data_cell("SGA (RFC 858)"), Ui.data_cell("3"), Ui.data_cell(bool_str(model.sga))]),
            Ui.row([Ui.data_cell("TTYPE (RFC 1091)"), Ui.data_cell("24"), Ui.data_cell("${bool_str(model.ttype)} (${model.term_type})")]),
            Ui.row([Ui.data_cell("NAWS (RFC 1073)"), Ui.data_cell("31"), Ui.data_cell("${bool_str(model.naws)} (${U64.to_str(model.cols)}x${U64.to_str(model.rows)})")]),
        ])
    }

    iac_items = if live {
        [Ui.item_text("(IAC log masked during challenge)")]
    } else if List.is_empty(model.iac_log) {
        [Ui.item_text("(no IAC frames yet)")]
    } else {
        List.map(model.iac_log, |entry| Ui.item_text(entry))
    }

    echo_items = if List.is_empty(model.echo_log) {
        [Ui.item_text("(no NVT output yet)")]
    } else {
        List.map(model.echo_log, |entry| Ui.item_text(entry))
    }

    status_bar = Ui.status_bar_text(
        "telnet",
        if live {
            "state=challenge vp=${w_str}x${h_str} (viewer details masked until game over)"
        } else {
            "state=${conn_label} NAWS=${U64.to_str(model.cols)}x${U64.to_str(model.rows)} TTYPE=${model.term_type} vp=${w_str}x${h_str}"
        },
    )

    challenge_block = if model.chal_active {
        [
            Ui.panel("Telnet Challenge", [
                Ui.text(challenge_hud(model)),
                Ui.text(challenge_prompt_or_banner(model)),
                Ui.text(challenge_buttons(model)),
            ]),
        ]
    } else {
        [Ui.text(idle_button_row)]
    }

    root = Ui.document([
        Ui.page(
            "Telnet Viewer",
            List.concat(
                [
                    Ui.heading(1, "Telnet Viewer (RFC 854/857/858/1073/1091)"),
                    gate_alert,
                    Ui.text(model.last_msg),
                ],
                List.concat(challenge_block, [
                    Ui.panel("Negotiated Options", [opt_table]),
                    Ui.split("h", [50, 50], [
                        Ui.panel("IAC Log", [Ui.list("ordered", iac_items)]),
                        Ui.panel("NVT Echo Stream", [Ui.list("ordered", echo_items)]),
                    ]),
                    status_bar,
                ]),
            ),
        ),
    ])

    actions = if live {
        [
            Ui.action("answer_1", "answer 1", "Answer 1"),
            Ui.action("answer_2", "answer 2", "Answer 2"),
            Ui.action("answer_3", "answer 3", "Answer 3"),
            Ui.action("answer_4", "answer 4", "Answer 4"),
            Ui.action("hint", "hint", "Hint (-25 pts)"),
            Ui.action("help", "help", "Help"),
            Ui.action("challenge_off", "challenge off", "Challenge Off"),
        ]
    } else if model.chal_active {
        [
            Ui.action("next", "next", "Next Level"),
            Ui.action("challenge", "challenge", "Fresh Challenge"),
            Ui.action("challenge_off", "challenge off", "Challenge Off"),
            Ui.action("help", "help", "Help"),
            Ui.action("reset", "reset", "Reset"),
        ]
    } else {
        [
            Ui.action("connect_local", "connect 127.0.0.1", "Connect Loopback"),
            Ui.action("resize_wide", "resize 120 40", "Resize 120x40"),
            Ui.action("disconnect", "disconnect", "Disconnect"),
            Ui.action("reset", "reset", "Reset"),
            Ui.action("help", "help", "Help"),
            Ui.action("challenge", "challenge", "Challenge"),
        ]
    }
    doc = Ui.doc("Telnet Viewer", root, actions)
    Ui.render_json(doc)
}

# --- Escape-Free Stdio View ------------------------------------------------

stdio_view : Model -> Str
stdio_view = |model| {
    conn_s = if model.connected { "connected" } else { "disconnected" }
    host_s = if model.host == "" { "-" } else { model.host }
    header = if oracle_locked(model) {
        "TELNET state=challenge (viewer details masked until game over)"
    } else {
        "TELNET state=${conn_s} host=${host_s}:${U64.to_str(model.port)} overlay=${bool_str(model.overlay)} echo=${bool_str(model.echo)} sga=${bool_str(model.sga)} naws=${bool_str(model.naws)} ttype=${bool_str(model.ttype)} dim=${U64.to_str(model.cols)}x${U64.to_str(model.rows)} term=${model.term_type}"
    }
    if model.chal_active {
        Line.format_lines([
            header,
            challenge_hud(model),
            challenge_prompt_or_banner(model),
            challenge_buttons(model),
            model.last_msg,
        ])
    } else {
        Line.format_lines([header, idle_button_row, model.last_msg])
    }
}

# --- Records, Snapshot, Restore --------------------------------------------

records : Model -> Str
records = |model| {
    # While a round is live the oracle fields (port, geometry, option
    # states, logs) are masked here too; snapshot keeps the real state.
    live = oracle_locked(model)
    base_fields = [
        { key: "app_id", value: RocJson.String("telnet-viewer") },
        { key: "connected", value: RocJson.Bool(model.connected) },
        { key: "host", value: RocJson.String(model.host) },
        { key: "port", value: RocJson.Number(if live { "0" } else { U64.to_str(model.port) }) },
        { key: "overlay", value: RocJson.Bool(model.overlay) },
        { key: "gate_allowed", value: RocJson.Bool(model.gate_allowed) },
        { key: "gate_error", value: RocJson.String(model.gate_error) },
        { key: "gate_reason", value: RocJson.String(model.gate_reason) },
        {
            key: "options",
            value: RocJson.Object([
                { key: "echo", value: RocJson.Bool(model.echo and !live) },
                { key: "sga", value: RocJson.Bool(model.sga and !live) },
                { key: "naws", value: RocJson.Bool(model.naws and !live) },
                { key: "ttype", value: RocJson.Bool(model.ttype and !live) },
            ]),
        },
        { key: "cols", value: RocJson.Number(if live { "0" } else { U64.to_str(model.cols) }) },
        { key: "rows", value: RocJson.Number(if live { "0" } else { U64.to_str(model.rows) }) },
        { key: "term_type", value: RocJson.String(if live { "masked" } else { model.term_type }) },
        { key: "iac_log", value: RocJson.from_strings(if live { [] } else { model.iac_log }) },
        { key: "echo_log", value: RocJson.from_strings(model.echo_log) },
        { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
        { key: "last_msg", value: RocJson.String(model.last_msg) },
    ]
    # Challenge state is recorded only while a challenge is active, so idle
    # records stay byte-identical to the pre-challenge format.
    fields = if model.chal_active {
        List.concat(base_fields, [
            {
                key: "challenge",
                value: RocJson.Object([
                    { key: "active", value: RocJson.Bool(model.chal_active) },
                    { key: "over", value: RocJson.Bool(model.chal_over) },
                    { key: "won", value: RocJson.Bool(model.chal_won) },
                    { key: "level", value: RocJson.Number(U64.to_str(model.chal_level)) },
                    { key: "round", value: RocJson.Number(U64.to_str(model.chal_round)) },
                    { key: "score", value: RocJson.Number(U64.to_str(model.chal_score)) },
                    { key: "run_score", value: RocJson.Number(U64.to_str(model.chal_run_score)) },
                    { key: "lives", value: RocJson.Number(U64.to_str(model.chal_lives)) },
                    { key: "streak", value: RocJson.Number(U64.to_str(model.chal_streak)) },
                    { key: "correct", value: RocJson.Number(U64.to_str(model.chal_correct)) },
                    { key: "hint_used", value: RocJson.Bool(model.chal_hint_used) },
                    { key: "hint_debt", value: RocJson.Number(U64.to_str(model.chal_debt)) },
                    { key: "attempt", value: RocJson.Number(U64.to_str(model.chal_attempt)) },
                    { key: "hud", value: RocJson.String(challenge_hud(model)) },
                    { key: "question", value: RocJson.String(challenge_prompt_or_banner(model)) },
                ]),
            },
        ])
    } else {
        base_fields
    }
    RocJson.encode_or(RocJson.Object(fields), "{}")
}

snapshot : Model -> Str
snapshot = |model| {
    base_fields = [
        { key: "v", value: RocJson.String("TELNET1") },
        { key: "connected", value: RocJson.Bool(model.connected) },
        { key: "host", value: RocJson.String(model.host) },
        { key: "port", value: RocJson.Number(U64.to_str(model.port)) },
        { key: "overlay", value: RocJson.Bool(model.overlay) },
        { key: "gate_allowed", value: RocJson.Bool(model.gate_allowed) },
        { key: "gate_error", value: RocJson.String(model.gate_error) },
        { key: "gate_reason", value: RocJson.String(model.gate_reason) },
        { key: "echo", value: RocJson.Bool(model.echo) },
        { key: "sga", value: RocJson.Bool(model.sga) },
        { key: "naws", value: RocJson.Bool(model.naws) },
        { key: "ttype", value: RocJson.Bool(model.ttype) },
        { key: "cols", value: RocJson.Number(U64.to_str(model.cols)) },
        { key: "rows", value: RocJson.Number(U64.to_str(model.rows)) },
        { key: "term_type", value: RocJson.String(model.term_type) },
        { key: "iac_log", value: RocJson.from_strings(model.iac_log) },
        { key: "echo_log", value: RocJson.from_strings(model.echo_log) },
        { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
        { key: "last_msg", value: RocJson.String(model.last_msg) },
    ]
    # Challenge state is snapshotted only while a challenge is active, so an
    # idle snapshot is exactly the legacy TELNET1 format and legacy
    # snapshots restore unchanged (challenge fields default to inactive).
    with_seed = if model.seed == 0 {
        base_fields
    } else {
        List.concat(base_fields, [
            { key: "seed", value: RocJson.Number(U64.to_str(model.seed)) },
        ])
    }
    # Unpaid hint debt and the attempt count persist while idle too
    # (additive fields), so quit/reset/restore cannot refund hints or
    # reset the rotation; both are absent when zero (legacy format).
    with_session = List.concat(
        with_seed,
        List.concat(
            if model.chal_debt > 0 and !model.chal_active {
                [{ key: "chal_debt", value: RocJson.Number(U64.to_str(model.chal_debt)) }]
            } else {
                []
            },
            if model.chal_attempt > 0 and !model.chal_active {
                [{ key: "chal_attempt", value: RocJson.Number(U64.to_str(model.chal_attempt)) }]
            } else {
                []
            },
        ),
    )
    fields = if model.chal_active {
        List.concat(with_session, [
            { key: "chal_active", value: RocJson.Bool(model.chal_active) },
            { key: "chal_over", value: RocJson.Bool(model.chal_over) },
            { key: "chal_won", value: RocJson.Bool(model.chal_won) },
            { key: "chal_level", value: RocJson.Number(U64.to_str(model.chal_level)) },
            { key: "chal_round", value: RocJson.Number(U64.to_str(model.chal_round)) },
            { key: "chal_score", value: RocJson.Number(U64.to_str(model.chal_score)) },
            { key: "chal_run_score", value: RocJson.Number(U64.to_str(model.chal_run_score)) },
            { key: "chal_lives", value: RocJson.Number(U64.to_str(model.chal_lives)) },
            { key: "chal_streak", value: RocJson.Number(U64.to_str(model.chal_streak)) },
            { key: "chal_correct", value: RocJson.Number(U64.to_str(model.chal_correct)) },
            { key: "chal_hint_used", value: RocJson.Bool(model.chal_hint_used) },
            { key: "chal_debt", value: RocJson.Number(U64.to_str(model.chal_debt)) },
            { key: "chal_attempt", value: RocJson.Number(U64.to_str(model.chal_attempt)) },
        ])
    } else {
        with_session
    }
    RocJson.encode_or(RocJson.Object(fields), "{}")
}

# Restore validates instead of trusting the snapshot: strings are
# sanitized (no ANSI can ride in), geometry/log sizes are clamped to
# what the commands can produce, the plaintext gate is recomputed
# from host/overlay (a forged snapshot cannot connect plaintext to a
# remote host), and challenge state is normalized to a reachable
# state (won/over/correct/streak/lives/score mutually consistent).
# Legacy TELNET1 snapshots and every state the app itself snapshots
# restore exactly as before.
restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if RocJson.get_string_or(obj, "v", "") != "TELNET1" {
            init(0)
        } else {
            cols = json_u64_or(obj, "cols", 80)
            rows = json_u64_or(obj, "rows", 24)
            port = json_u64_or(obj, "port", 23)
            host = Line.format_line(RocJson.get_string_or(obj, "host", ""))
            overlay = RocJson.get_bool_or(obj, "overlay", Bool.False)
            loopback = is_loopback_host(host)
            gate_allowed = host == "" or loopback or overlay
            connected = RocJson.get_bool_or(obj, "connected", Bool.False) and gate_allowed
            term_raw = Line.format_line(RocJson.get_string_or(obj, "term_type", "xterm-256color"))
            chal_active = RocJson.get_bool_or(obj, "chal_active", Bool.False)
            level_raw = json_u64_or(obj, "chal_level", 1)
            chal_level = if !chal_active or level_raw == 0 { 1 } else if level_raw > 9 { 9 } else { level_raw }
            round_raw = json_u64_or(obj, "chal_round", 1)
            chal_round = if !chal_active or round_raw == 0 { 1 } else if round_raw > 6 { 6 } else { round_raw }
            lives_raw = json_u64_or(obj, "chal_lives", 3)
            over_raw = chal_active and RocJson.get_bool_or(obj, "chal_over", Bool.False)
            # Game over is only reachable at 0 lives or after round 6.
            chal_over = chal_active and (lives_raw == 0 or (over_raw and chal_round == 6))
            correct_raw = json_u64_or(obj, "chal_correct", 0)
            correct_cap = if chal_over { chal_round } else { chal_round - 1 }
            chal_correct = if !chal_active {
                0
            } else if correct_raw > correct_cap {
                correct_cap
            } else {
                correct_raw
            }
            # Lives are derived, not trusted: answered - correct wrong
            # answers have each cost exactly one of the level's lives.
            answered = if chal_over { chal_round } else { chal_round - 1 }
            wrong = RocNum.sub_floor(answered, chal_correct)
            chal_lives = if !chal_active {
                3
            } else {
                RocNum.sub_floor(lives_for_level(chal_level), wrong)
            }
            streak_raw = json_u64_or(obj, "chal_streak", 0)
            chal_streak = if !chal_active or streak_raw > chal_correct { chal_correct } else { streak_raw }
            run_raw = json_u64_or(obj, "chal_run_score", 0)
            run_cap = 1725 * chal_level
            chal_run_score = if !chal_active {
                0
            } else if run_raw > run_cap {
                run_cap
            } else {
                run_raw
            }
            score_raw = json_u64_or(obj, "chal_score", 0)
            # Banked score can only come from perfect earlier levels:
            # sum of 1725*k for k < level, plus this run's cap. At
            # level 1 score == run_score exactly.
            score_cap = 1725 * (chal_level - 1) * chal_level / 2 + chal_run_score
            score_capped = if score_raw > score_cap { score_cap } else { score_raw }
            chal_score = if !chal_active {
                0
            } else if score_capped < chal_run_score {
                chal_run_score
            } else {
                score_capped
            }
            debt_raw = json_u64_or(obj, "chal_debt", 0)
            attempt_raw = json_u64_or(obj, "chal_attempt", 0)
            {
                connected: connected,
                host: host,
                port: if port == 0 or port > 65535 { 23 } else { port },
                overlay: overlay,
                gate_allowed: gate_allowed,
                gate_error: if gate_allowed { "" } else { "plaintext_gate_refused" },
                gate_reason: if !gate_allowed {
                    "plaintext_non_loopback_refused"
                } else if host == "" {
                    ""
                } else if loopback {
                    "loopback_permitted"
                } else {
                    "overlay_tunnel_permitted"
                },
                echo: RocJson.get_bool_or(obj, "echo", Bool.False),
                sga: RocJson.get_bool_or(obj, "sga", Bool.False),
                naws: RocJson.get_bool_or(obj, "naws", Bool.False),
                ttype: RocJson.get_bool_or(obj, "ttype", Bool.False),
                cols: if cols == 0 { 80 } else if cols > 1000 { 1000 } else { cols },
                rows: if rows == 0 { 24 } else if rows > 1000 { 1000 } else { rows },
                term_type: if term_raw == "" { "xterm-256color" } else { term_raw },
                iac_log: cap_log(List.map(json_str_list_or(obj, "iac_log"), |entry| Line.sanitize(entry))),
                echo_log: cap_log(List.map(json_str_list_or(obj, "echo_log"), |entry| Line.sanitize(entry))),
                steps: json_u64_or(obj, "steps", 0),
                last_msg: Line.sanitize(RocJson.get_string_or(obj, "last_msg", "READY telnet-viewer NAWS=80x24 TTYPE=xterm-256color")),
                seed: json_u64_or(obj, "seed", 0),
                chal_active: chal_active,
                chal_over: chal_over or (chal_active and chal_lives == 0),
                chal_won: (chal_over or (chal_active and chal_lives == 0)) and chal_lives > 0 and chal_correct >= 4,
                chal_level: chal_level,
                chal_round: chal_round,
                chal_score: chal_score,
                chal_run_score: chal_run_score,
                chal_lives: chal_lives,
                chal_streak: chal_streak,
                chal_correct: chal_correct,
                chal_hint_used: if chal_active { RocJson.get_bool_or(obj, "chal_hint_used", Bool.False) } else { Bool.False },
                chal_debt: if debt_raw > 1500 { 1500 } else { debt_raw },
                chal_attempt: if attempt_raw > 1000000 {
                    1000000
                } else if chal_active and attempt_raw == 0 {
                    1
                } else {
                    attempt_raw
                },
            }
        }
}

cap_log : List(Str) -> List(Str)
cap_log = |entries| {
    len = List.len(entries)
    if len > 32 {
        List.sublist(entries, { start: len - 32, len: 32 })
    } else {
        entries
    }
}

# --- Wasm32-Safe Helpers ---------------------------------------------------

bool_str : Bool -> Str
bool_str = |b| if b { "true" } else { "false" }

append_capped : List(Str), Str, U64 -> List(Str)
append_capped = |xs, item, cap| {
    appended = List.append(xs, item)
    len = List.len(appended)
    if len > cap {
        List.sublist(appended, { start: len - cap, len: cap })
    } else {
        appended
    }
}

json_u64_or : RocJson, Str, U64 -> U64
json_u64_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_number(v) {
        Ok(s) => parse_u64_or(s, fallback)
        Err(_) => fallback
    }
    Err(_) => fallback
}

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

parse_u64_or : Str, U64 -> U64
parse_u64_or = |s, fallback| {
    bytes = trim_spaces_bytes(Str.to_utf8(s))
    len = List.len(bytes)
    if len == 0 {
        fallback
    } else {
        parse_digits(bytes, 0, len, 0, fallback)
    }
}

parse_digits : List(U8), U64, U64, U64, U64 -> U64
parse_digits = |bytes, idx, len, acc, fallback| {
    if idx >= len {
        acc
    } else {
        b = RocText.byte_at(bytes, idx)
        if b >= 48 and b <= 57 {
            digit = (b - 48).to_u64()
            if acc > 1000000000000000000 {
                fallback
            } else {
                parse_digits(bytes, idx + 1, len, acc * 10 + digit, fallback)
            }
        } else {
            fallback
        }
    }
}

skip_spaces : List(U8), U64, U64 -> U64
skip_spaces = |bytes, idx, len|
    if idx >= len { len } else if RocText.byte_at(bytes, idx) == 32 { skip_spaces(bytes, idx + 1, len) } else { idx }

trim_spaces_bytes : List(U8) -> List(U8)
trim_spaces_bytes = |bytes| {
    len = List.len(bytes)
    start = skip_spaces(bytes, 0, len)
    end = trim_end_idx(bytes, len)
    if start >= end { [] } else { List.sublist(bytes, { start: start, len: end - start }) }
}

trim_end_idx : List(U8), U64 -> U64
trim_end_idx = |bytes, end|
    if end == 0 { 0 } else if RocText.byte_at(bytes, end - 1) == 32 { trim_end_idx(bytes, end - 1) } else { end }

lowercase_ascii : Str -> Str
lowercase_ascii = |s| RocText.text_of(RocText.lowercase_bytes(Str.to_utf8(s)))

# --- Unit Expect Tests -----------------------------------------------------

# 1. IAC ECHO / SGA / NAWS / TTYPE negotiation flags & log
expect {
    m0 = init(0)
    m1 = update(m0, 1, "iac will echo")
    m2 = update(m1, 1, "iac do sga")
    m3 = update(m2, 1, "iac will naws")
    m4 = update(m3, 1, "iac will ttype")
    m5 = update(m4, 1, "iac wont echo")
    m1.echo
    and m2.sga
    and m3.naws
    and m4.ttype
    and !m5.echo
    and List.any(m4.iac_log, |e| e == "WILL ECHO")
    and List.any(m4.iac_log, |e| e == "DO SGA")
    and List.any(m4.iac_log, |e| e == "SB NAWS 80x24")
    and List.any(m4.iac_log, |e| e == "SB TTYPE xterm-256color")
    and List.any(m5.iac_log, |e| e == "WONT ECHO")
}

# 2. Resize emits NAWS=120x40 and ttype emits TTYPE=vt100
expect {
    m0 = init(0)
    m1 = update(m0, 1, "resize 120 40")
    m2 = update(m1, 1, "ttype vt100")
    m1.cols == 120
    and m1.rows == 40
    and m1.last_msg == "NAWS=120x40"
    and m2.term_type == "vt100"
    and m2.last_msg == "TTYPE=vt100"
    and List.any(m2.iac_log, |e| e == "SB NAWS 120x40")
    and List.any(m2.iac_log, |e| e == "SB TTYPE vt100")
}

# 3. Clean NVT echo strips injected ANSI ESC bytes (zero 0x1B)
expect {
    m0 = init(0)
    m1 = update(m0, 1, "send \u(1b)[31mhello-telnet-nvt\u(1b)[0m")
    sv = stdio_view(m1)
    m1.last_msg == "ECHO:hello-telnet-nvt"
    and Str.contains(sv, "ECHO:hello-telnet-nvt")
    and !Line.has_escape(sv)
}

# 4. #13929 Q4 plaintext gate refuses remote non-loopback host 203.0.113.10 and example.com
expect {
    m0 = init(0)
    m_ip = update(m0, 1, "connect 203.0.113.10 23")
    m_dom = update(m0, 1, "connect example.com")
    !m_ip.connected
    and !m_ip.gate_allowed
    and m_ip.gate_error == "plaintext_gate_refused"
    and m_ip.gate_reason == "plaintext_non_loopback_refused"
    and Str.contains(m_ip.last_msg, "plaintext_gate_refused")
    and !m_dom.connected
    and m_dom.gate_error == "plaintext_gate_refused"
}

# 5. #13929 Q4 plaintext gate permits loopback (127.0.0.1, ::1, localhost, 127.0.0.2) and overlay=true
expect {
    m0 = init(0)
    m_v4 = update(m0, 1, "connect 127.0.0.1 2323")
    m_v6 = update(m0, 1, "connect ::1 23")
    m_lh = update(m0, 1, "connect localhost 23")
    m_net = update(m0, 1, "connect 127.0.0.2 23")
    m_ov = update(m0, 1, "connect 203.0.113.10 23 overlay=true")
    m_v4.connected
    and m_v4.gate_allowed
    and m_v6.connected
    and m_lh.connected
    and m_net.connected
    and m_ov.connected
    and m_ov.overlay
    and m_ov.gate_allowed
}

# 6. Semantic JSON v1 view/layout, valid JSON records, empty wants
expect {
    m0 = init(0)
    m1 = update(m0, 1, "connect 127.0.0.1 2323")
    v = view(m1)
    l = layout(m1, 120, 40)
    r = records(m1)
    Str.contains(v, "\"kind\":\"semantic\"")
    and Str.contains(l, "\"kind\":\"semantic\"")
    and Str.contains(r, "\"app_id\":\"telnet-viewer\"")
    and wants(m1) == "{}"
    and !Line.has_escape(v)
}

# 7. Snapshot / restore round-trip identity & malformed restore totality
expect {
    m0 = init(0)
    m1 = update(m0, 1, "connect 127.0.0.1 2323")
    m2 = update(m1, 1, "iac will echo")
    m3 = update(m2, 1, "resize 120 40")
    m4 = update(m3, 1, "send hello-world")
    s1 = snapshot(m4)
    rt = restore(s1)
    bad = restore("<<<not-json-garbage>>>")
    snapshot(rt) == s1
    and records(rt) == records(m4)
    and view(rt) == view(m4)
    and snapshot(bad) == snapshot(init(0))
}

# 8. Interactive help/usage enumerate real commands, reset returns init(0), invalid command reports error.
expect {
    m1 = update(update(init(0), 1, "connect 127.0.0.1 2323"), 1, "resize 120 40")
    helped = update(m1, 1, "help")
    used = update(m1, 1, "usage")
    bad = update(m1, 1, "bogus")
    Str.starts_with(helped.last_msg, "COMMANDS:")
    and Str.contains(helped.last_msg, "connect <host>")
    and Str.contains(helped.last_msg, "status")
    and Str.contains(helped.last_msg, "reset")
    and used.last_msg == helped.last_msg
    and helped.connected
    and helped.cols == 120
    and update(m1, 1, "reset") == init(0)
    and Str.starts_with(bad.last_msg, "ERROR:")
    and Str.contains(view(init(0)), "\"help\"")
    and Str.contains(view(init(0)), "\"reset\"")
}

# 9. Challenge WIN path to completion: 6/6 correct (answer <n> and bare
# digits mixed), streak scoring, grade S, HUD + button row in view,
# Buttons row advertised while idle.
expect {
    idle_view = view(init(0))
    m0 = update(init(0), 1, "challenge")
    m1 = update(m0, 1, "answer 2")
    m2 = update(m1, 1, "3")
    m3 = update(m2, 1, "answer 1")
    m4 = update(m3, 1, "4")
    m5 = update(m4, 1, "answer 2")
    active_view = view(m5)
    m6 = update(m5, 1, "3")
    Str.contains(idle_view, "Buttons: [challenge] [connect 127.0.0.1] [status] [help] [reset] [quit]")
    and m0.chal_active
    and m0.chal_round == 1
    and m0.chal_lives == 3
    and Str.contains(m0.last_msg, "CHALLENGE START")
    and Str.contains(active_view, "CHALLENGE HUD goal=win>=4/6")
    and Str.contains(active_view, "round=6/6")
    and Str.contains(active_view, "streak=5")
    and Str.contains(active_view, "Buttons: [answer 1] [answer 2] [answer 3] [answer 4] [hint] [help] [challenge off]")
    and Str.contains(stdio_view(m5), "Round 6/6:")
    and m6.chal_over
    and m6.chal_won
    and m6.chal_correct == 6
    and m6.chal_lives == 3
    and m6.chal_streak == 6
    and m6.chal_score == 1725
    and m6.chal_run_score == 1725
    and Str.contains(m6.last_msg, "CHALLENGE WIN grade=S")
    and Str.contains(records(m6), "\"challenge\"")
    and !Str.contains(records(init(0)), "\"challenge\"")
}

# 10. Challenge LOSE path to completion: wrong answers cost lives and
# advance, DANGER on the last life, lose banner at 0 lives, answering
# after game over is refused without changing score or lives.
expect {
    m0 = update(init(0), 1, "challenge")
    m1 = update(m0, 1, "answer 1")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "answer 2")
    after = update(m3, 1, "answer 1")
    m1.chal_lives == 2
    and m1.chal_round == 2
    and m1.chal_streak == 0
    and Str.contains(m1.last_msg, "WRONG correct answer was 2)")
    and m2.chal_lives == 1
    and m2.chal_round == 3
    and Str.contains(m2.last_msg, "DANGER: last life!")
    and Str.contains(view(m2), "DANGER: last life!")
    and m3.chal_lives == 0
    and m3.chal_over
    and !m3.chal_won
    and m3.chal_correct == 0
    and Str.contains(m3.last_msg, "CHALLENGE LOSE game over")
    and Str.contains(after.last_msg, "challenge_over")
    and after.chal_score == m3.chal_score
    and after.chal_lives == 0
}

# 11. Hint costs 25 pts once per round; invalid answers and mid-game
# next are refused with no life or score loss.
expect {
    m0 = update(init(0), 1, "challenge")
    m1 = update(m0, 1, "answer 2")
    hinted = update(m1, 1, "hint")
    hinted_again = update(hinted, 1, "hint")
    invalid = update(hinted, 1, "answer 9")
    refused_next = update(hinted, 1, "next")
    m1.chal_score == 100
    and hinted.chal_score == 75
    and hinted.chal_run_score == 75
    and hinted.chal_hint_used
    and Str.contains(hinted.last_msg, "HINT (-25 pts):")
    and hinted_again.chal_score == 75
    and Str.contains(hinted_again.last_msg, "hint_already_used")
    and invalid.chal_lives == 3
    and invalid.chal_round == 2
    and Str.contains(invalid.last_msg, "invalid_answer")
    and refused_next.chal_round == 2
    and refused_next.chal_lives == 3
    and refused_next.chal_score == 75
    and Str.contains(refused_next.last_msg, "next_refused_mid_game")
}

# 12. next after game over starts a harder run banking the score
# (level 2: 2 lives, points x2); challenge off / quit exit to the
# viewer without touching viewer state; idle quit still says BYE.
expect {
    w0 = update(init(0), 1, "challenge")
    w1 = update(w0, 1, "answer 2")
    w2 = update(w1, 1, "answer 3")
    w3 = update(w2, 1, "answer 1")
    w4 = update(w3, 1, "answer 4")
    w5 = update(w4, 1, "answer 2")
    w6 = update(w5, 1, "answer 3")
    n1 = update(w6, 1, "next")
    n2 = update(n1, 1, "answer 2")
    connected = update(init(0), 1, "connect 127.0.0.1 23")
    playing = update(connected, 1, "challenge")
    quit_to_viewer = update(playing, 1, "quit")
    off_to_viewer = update(playing, 1, "challenge off")
    idle_quit = update(connected, 1, "quit")
    w6.chal_won
    and n1.chal_active
    and !n1.chal_over
    and n1.chal_level == 2
    and n1.chal_round == 1
    and n1.chal_lives == 2
    and n1.chal_score == 1725
    and n1.chal_run_score == 0
    and Str.contains(n1.last_msg, "CHALLENGE NEXT level=2")
    and Str.contains(n1.last_msg, "banked score=1725")
    and n2.chal_score == 1925
    and n2.chal_run_score == 200
    and !quit_to_viewer.chal_active
    and quit_to_viewer.connected
    and Str.contains(quit_to_viewer.last_msg, "CHALLENGE OFF")
    and !off_to_viewer.chal_active
    and off_to_viewer.connected
    and !idle_quit.connected
    and idle_quit.last_msg == "BYE telnet-viewer"
}

# 13. Snapshot round-trip mid-challenge (hint spent) restores exactly
# and play continues; idle snapshot carries no challenge fields.
expect {
    m0 = update(init(0), 1, "connect 127.0.0.1 23")
    m1 = update(m0, 1, "challenge")
    m2 = update(m1, 1, "answer 2")
    m3 = update(m2, 1, "hint")
    s1 = snapshot(m3)
    rt = restore(s1)
    continued = update(rt, 1, "answer 3")
    Str.contains(s1, "\"chal_active\"")
    and !Str.contains(snapshot(init(0)), "chal_active")
    and rt == m3
    and snapshot(rt) == s1
    and records(rt) == records(m3)
    and view(rt) == view(m3)
    and continued.chal_round == 3
    and continued.chal_correct == 2
    and continued.chal_score == 250
}

# 14. Legacy TELNET1 snapshot (pre-challenge format, no chal_* fields)
# restores exactly to the idle model it describes.
expect {
    legacy = "{\"v\":\"TELNET1\",\"connected\":true,\"host\":\"127.0.0.1\",\"port\":2323,\"overlay\":false,\"gate_allowed\":true,\"gate_error\":\"\",\"gate_reason\":\"loopback_permitted\",\"echo\":true,\"sga\":false,\"naws\":true,\"ttype\":true,\"cols\":120,\"rows\":40,\"term_type\":\"vt100\",\"iac_log\":[\"WILL NAWS\",\"SB NAWS 120x40\"],\"echo_log\":[\"ECHO:hello-world\"],\"steps\":7,\"last_msg\":\"ECHO:hello-world\"}"
    rt = restore(legacy)
    rt.connected
    and rt.host == "127.0.0.1"
    and rt.port == 2323
    and rt.echo
    and rt.cols == 120
    and rt.rows == 40
    and rt.term_type == "vt100"
    and rt.steps == 7
    and rt.last_msg == "ECHO:hello-world"
    and !rt.chal_active
    and rt.chal_score == 0
    and rt.chal_lives == 3
    and !Str.contains(snapshot(rt), "chal_active")
    and restore(snapshot(init(0))) == init(0)
}

# 15. Hint is never free: at 0 pts the 25-pt cost becomes debt repaid
# from the next correct answer; with points banked it is paid at once.
expect {
    m0 = update(init(0), 1, "challenge")
    hinted = update(m0, 1, "hint")
    answered = update(hinted, 1, "answer 2")
    hinted_again = update(answered, 1, "hint")
    hinted.chal_score == 0
    and hinted.chal_run_score == 0
    and hinted.chal_debt == 25
    and Str.contains(hinted.last_msg, "on credit")
    and Str.contains(hinted.last_msg, "hint_debt=25")
    and answered.chal_score == 75
    and answered.chal_run_score == 75
    and answered.chal_debt == 0
    and Str.contains(answered.last_msg, "repaid hint debt")
    and hinted_again.chal_score == 50
    and hinted_again.chal_debt == 0
    and Str.contains(hinted_again.last_msg, "HINT (-25 pts):")
}

# 16. Question order/options rotate by level and seed: level 2 (via
# next after a win) is won with the rotated digits 2,4,3,1,2,1, not
# the level-1 sequence; a nonzero seed rotates round 1, survives
# snapshot/restore, and is kept by reset.
expect {
    w0 = update(init(0), 1, "challenge")
    w1 = update(w0, 1, "answer 2")
    w2 = update(w1, 1, "answer 3")
    w3 = update(w2, 1, "answer 1")
    w4 = update(w3, 1, "answer 4")
    w5 = update(w4, 1, "answer 2")
    w6 = update(w5, 1, "answer 3")
    n0 = update(w6, 1, "next")
    n1 = update(n0, 1, "answer 2")
    n2 = update(n1, 1, "answer 4")
    n3 = update(n2, 1, "answer 3")
    n4 = update(n3, 1, "answer 1")
    n5 = update(n4, 1, "answer 2")
    n6 = update(n5, 1, "answer 1")
    seeded = update(init(1), 1, "challenge")
    seeded_answered = update(seeded, 1, "answer 2")
    w6.chal_won
    and Str.contains(stdio_view(n0), "IAC (Interpret As Command)")
    and n6.chal_over
    and n6.chal_won
    and n6.chal_level == 2
    and n6.chal_correct == 6
    and n6.chal_run_score == 3450
    and n6.chal_score == 5175
    and Str.contains(stdio_view(seeded), "IAC (Interpret As Command)")
    and seeded_answered.chal_correct == 1
    and seeded_answered.chal_score == 100
    and Str.contains(snapshot(seeded_answered), "\"seed\"")
    and restore(snapshot(seeded_answered)) == seeded_answered
    and update(seeded_answered, 1, "reset").chal_attempt == 1
    and !update(seeded_answered, 1, "reset").chal_active
    and update(seeded_answered, 1, "reset").seed == 1
}

# 17. Capitalized commands work (parser lowercases the verb); extra
# words are refused with feedback and change nothing - they cannot
# score an answer, wipe the app via reset, or quit by accident.
expect {
    m0 = update(init(0), 1, "CHALLENGE")
    m1 = update(m0, 1, "ANSWER 2")
    extra_answer = update(m1, 1, "answer 3 junk")
    extra_bare = update(m1, 1, "3 junk")
    extra_reset = update(m1, 1, "reset junk")
    extra_quit = update(m1, 1, "quit junk")
    off = update(m1, 1, "CHALLENGE OFF")
    extra_status = update(init(0), 1, "status junk")
    extra_connect = update(init(0), 1, "connect 127.0.0.1 23 junk")
    idle_disconnect = update(init(0), 1, "disconnect")
    empty_send = update(init(0), 1, "send")
    m0.chal_active
    and m1.chal_correct == 1
    and m1.chal_score == 100
    and extra_answer.chal_round == 2
    and extra_answer.chal_score == 100
    and Str.contains(extra_answer.last_msg, "extra_words_refused")
    and extra_bare.chal_round == 2
    and Str.contains(extra_bare.last_msg, "extra_words_refused")
    and extra_reset.chal_active
    and extra_reset.chal_score == 100
    and extra_quit.chal_active
    and !off.chal_active
    and Str.contains(extra_status.last_msg, "extra_words_refused")
    and !extra_connect.connected
    and Str.contains(idle_disconnect.last_msg, "not_connected")
    and Str.contains(empty_send.last_msg, "missing_text")
    and List.is_empty(empty_send.echo_log)
}

# 18. Plaintext gate: only a numeric 127.0.0.0/8 dotted quad (or
# localhost / ::1) is loopback - hostnames starting with "127." are
# refused. Invalid port/overlay values are refused, not defaulted.
expect {
    m0 = init(0)
    fake_loopback = update(m0, 1, "connect 127.evil.example 23")
    bad_octet = update(m0, 1, "connect 127.0.0.999 23")
    short_form = update(m0, 1, "connect 127.1 23")
    dotted_localhost = update(m0, 1, "connect localhost. 23")
    bad_port = update(m0, 1, "connect 127.0.0.1 abc")
    big_port = update(m0, 1, "connect 127.0.0.1 99999")
    bad_overlay = update(m0, 1, "connect 203.0.113.10 23 overlay=maybe")
    loud_overlay = update(m0, 1, "connect 203.0.113.10 23 overlay=TRUE")
    !fake_loopback.connected
    and fake_loopback.gate_error == "plaintext_gate_refused"
    and !bad_octet.connected
    and !short_form.connected
    and dotted_localhost.connected
    and !bad_port.connected
    and Str.contains(bad_port.last_msg, "invalid_port")
    and !big_port.connected
    and Str.contains(big_port.last_msg, "invalid_port")
    and !bad_overlay.connected
    and Str.contains(bad_overlay.last_msg, "invalid_overlay")
    and loud_overlay.connected
    and loud_overlay.overlay
}

# 19. Forged snapshots are normalized to a reachable state: the gate
# is recomputed (no plaintext remote connect), ANSI is stripped,
# geometry is clamped, and impossible challenge state (early "win",
# 6/6 correct in round 3, huge scores) cannot be restored.
expect {
    forged = "{\"v\":\"TELNET1\",\"connected\":true,\"host\":\"203.0.113.10\",\"port\":23,\"overlay\":false,\"gate_allowed\":true,\"cols\":5000,\"rows\":24,\"last_msg\":\"bad\\u001b[31mred\",\"chal_active\":true,\"chal_over\":true,\"chal_won\":true,\"chal_level\":1,\"chal_round\":3,\"chal_score\":999999999,\"chal_run_score\":999999,\"chal_lives\":3,\"chal_streak\":6,\"chal_correct\":6,\"chal_debt\":9999}"
    rt = restore(forged)
    forged_win = restore("{\"v\":\"TELNET1\",\"chal_active\":true,\"chal_over\":true,\"chal_won\":true,\"chal_round\":6,\"chal_lives\":3,\"chal_correct\":0}")
    !rt.connected
    and !rt.gate_allowed
    and rt.gate_error == "plaintext_gate_refused"
    and rt.cols == 1000
    and !Line.has_escape(rt.last_msg)
    and !rt.chal_over
    and !rt.chal_won
    and rt.chal_correct == 2
    and rt.chal_streak == 2
    and rt.chal_run_score == 1725
    and rt.chal_score == 1725
    and rt.chal_debt == 1500
    and forged_win.chal_over
    and !forged_win.chal_won
}

# 20. No oracle leaks mid-round: view/stdio/records mask option codes,
# port, geometry and the IAC log while a round is live, and the viewer
# oracle commands are locked with feedback and no state change. They
# unlock at game over, whose button row offers next/fresh, not answers.
expect {
    connected = update(init(0), 1, "connect 127.0.0.1 2323")
    playing = update(connected, 1, "challenge")
    v = view(playing)
    sv = stdio_view(playing)
    rec = records(playing)
    iac_try = update(playing, 1, "iac will echo")
    status_try = update(playing, 1, "status")
    connect_try = update(playing, 1, "connect 127.0.0.1 23")
    lost1 = update(playing, 1, "answer 1")
    lost2 = update(lost1, 1, "answer 1")
    lost3 = update(lost2, 1, "answer 2")
    unlocked = update(lost3, 1, "status")
    Str.contains(v, "masked during challenge")
    and !Str.contains(v, "SB NAWS")
    and !Str.contains(v, "NAWS=80x24")
    and !Str.contains(sv, "2323")
    and !Str.contains(sv, "dim=80x24")
    and Str.contains(rec, "\"port\":0")
    and Str.contains(iac_try.last_msg, "iac_locked_during_challenge")
    and !iac_try.echo
    and iac_try.chal_round == 1
    and Str.contains(status_try.last_msg, "status_locked_during_challenge")
    and Str.contains(connect_try.last_msg, "connect_locked_during_challenge")
    and connect_try.port == 2323
    and lost3.chal_over
    and Str.contains(stdio_view(lost3), "Buttons: [next] [challenge] [challenge off] [help] [reset]")
    and Str.starts_with(unlocked.last_msg, "STATUS")
}

# 21. Anti-farming: quit/reset/fresh-start cannot refund hint debt or
# replay the memorised rotation - debt and attempt survive off, reset,
# and snapshot/restore while idle, and the retry asks a rotated set.
expect {
    m0 = update(init(0), 1, "challenge")
    hinted = update(m0, 1, "hint")
    quit = update(hinted, 1, "quit")
    retry = update(quit, 1, "challenge")
    repaid = update(retry, 1, "answer 2")
    reset = update(hinted, 1, "reset")
    restored = restore(snapshot(quit))
    hinted.chal_debt == 25
    and !quit.chal_active
    and quit.chal_debt == 25
    and quit.chal_attempt == 1
    and Str.contains(quit.last_msg, "still owed")
    and retry.chal_attempt == 2
    and retry.chal_debt == 25
    and Str.contains(stdio_view(retry), "IAC (Interpret As Command)")
    and repaid.chal_correct == 1
    and repaid.chal_debt == 0
    and repaid.chal_score == 75
    and !reset.chal_active
    and reset.chal_debt == 25
    and reset.chal_attempt == 1
    and Str.contains(snapshot(quit), "\"chal_debt\":25")
    and restored.chal_debt == 25
    and restored.chal_attempt == 1
    and !restored.chal_active
}

# 22. S-F grades on both banners (D for a 3/6 loss, F for a scoreless
# loss), empty input gets feedback, start/exit aliases work, and
# forged banked score / lives are normalized to reachable values.
expect {
    d0 = update(init(0), 1, "start")
    d1 = update(d0, 1, "answer 2")
    d2 = update(d1, 1, "answer 3")
    d3 = update(d2, 1, "answer 1")
    d4 = update(d3, 1, "answer 1")
    d5 = update(d4, 1, "answer 1")
    d6 = update(d5, 1, "answer 1")
    f0 = update(init(0), 1, "challenge")
    f1 = update(f0, 1, "answer 1")
    f2 = update(f1, 1, "answer 1")
    f3 = update(f2, 1, "answer 2")
    empty = update(f0, 1, "")
    exited = update(f0, 1, "exit")
    forged = restore("{\"v\":\"TELNET1\",\"chal_active\":true,\"chal_level\":1,\"chal_round\":3,\"chal_score\":99999,\"chal_run_score\":100,\"chal_lives\":3,\"chal_correct\":0}")
    d0.chal_active
    and d6.chal_over
    and !d6.chal_won
    and d6.chal_correct == 3
    and Str.contains(d6.last_msg, "CHALLENGE LOSE game over grade=D")
    and Str.contains(f3.last_msg, "grade=F")
    and Str.contains(empty.last_msg, "empty_command")
    and empty.chal_round == 1
    and !exited.chal_active
    and forged.chal_score == 100
    and forged.chal_lives == 1
    and !forged.chal_over
}
